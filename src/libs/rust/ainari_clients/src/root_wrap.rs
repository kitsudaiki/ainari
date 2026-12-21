// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use hyper_util::rt::TokioIo;
use tokio::net::UnixStream;
use tonic::transport::{Channel, Endpoint, Uri};
use tower::service_fn;

pub mod root_wrapper {
    tonic::include_proto!("root_wrapper");
}

use root_wrapper::CommandRequest;
use root_wrapper::neko_root_wrapper_client::NekoRootWrapperClient;

use ainari_common::error::*;

/// Opens a connection to the neko-root-wrapper.
///
/// The neko runs as separate daemon with root-privileges and is only reachable over its
/// unix-socket, whose file-permissions define, which services are allowed to use it. So the
/// services themselves do not have to run privileged in order to execute the few commands, which
/// need it.
///
/// # Arguments
///
/// * `socket_path` - Path of the unix-socket of the neko
///
/// # Returns
///
/// * `Ok(NekoRootWrapperClient)` - The connected client.
/// * `Err(AinariError::InternalError)` - The neko could not be reached.
pub async fn init_neko_root_wrapper_client(
    socket_path: &str,
) -> Result<NekoRootWrapperClient<Channel>, AinariError> {
    let socket_path = socket_path.to_owned();
    // the uri is required by tonic, but not used, because the connector always opens the socket
    let channel = Endpoint::try_from("http://neko.local")
        .map_err(|e| AinariError::internal(format!("Invalid endpoint of the Neko: {e}")))?
        .connect_with_connector(service_fn(move |_: Uri| {
            let socket_path = socket_path.clone();
            async move {
                let stream = UnixStream::connect(socket_path).await?;
                Ok::<_, std::io::Error>(TokioIo::new(stream))
            }
        }))
        .await
        .map_err(|e| {
            AinariError::internal(format!("Connection to Neko-root-wrapper failed: {e}"))
        })?;
    Ok(NekoRootWrapperClient::new(channel))
}

/// Runs a single command with root-privileges over the neko-root-wrapper.
///
/// The command and its arguments are checked against the allow-list of the neko before they are
/// executed, so only the known-good commands can be run this way. The command is executed without
/// a shell, so the arguments are not expanded.
///
/// # Arguments
///
/// * `client` - Connected client of the neko-root-wrapper
/// * `cmd` - Command to execute
/// * `args` - Arguments of the command
///
/// # Returns
///
/// * `Ok(())` - The command was executed and returned successfully.
/// * `Err(AinariError::InternalError)` - The neko was not reachable, rejected the command or the
///   command itself failed. The message contains stderr of the command, if it has written
///   something, else its exit-code.
pub async fn run_root_cmd(
    client: &mut NekoRootWrapperClient<Channel>,
    cmd: &str,
    args: &[&str],
) -> Result<(), AinariError> {
    run_root_cmd_with_output(client, cmd, args, None).await?;
    Ok(())
}

/// Result of a command, which was executed by the neko-root-wrapper.
#[derive(Debug, Clone, PartialEq)]
pub struct RootCmdOutput {
    /// True, if the command exited with 0
    pub success: bool,
    /// Standard-output of the command
    pub stdout: String,
    /// Standard-error of the command
    pub stderr: String,
    /// Exit-code of the command, -1 if it was killed by a signal
    pub exit_code: i32,
}

/// Runs a single command with root-privileges over the neko-root-wrapper and returns its
/// output.
///
/// # Arguments
///
/// * `client` - Connected client of the neko-root-wrapper
/// * `cmd` - Command to execute
/// * `args` - Arguments of the command
/// * `stdin` - Data for the standard-input of the command, like a key, which must never be given
///   as argument
///
/// # Returns
///
/// * `Ok(String)` - The standard-output of the successful command.
/// * `Err(AinariError::InternalError)` - Like `run_root_cmd`.
pub async fn run_root_cmd_with_output(
    client: &mut NekoRootWrapperClient<Channel>,
    cmd: &str,
    args: &[&str],
    stdin: Option<&[u8]>,
) -> Result<String, AinariError> {
    let output = execute_root_cmd(client, cmd, args, stdin).await?;
    if output.success {
        Ok(output.stdout)
    } else {
        Err(AinariError::internal(command_error(cmd, &output)))
    }
}

/// Runs a single command with root-privileges over the neko-root-wrapper, without treating a
/// failed command as error.
///
/// This is used for the commands, whose exit-code is the answer, like `cryptsetup isLuks`.
///
/// # Arguments
///
/// * `client` - Connected client of the neko-root-wrapper
/// * `cmd` - Command to execute
/// * `args` - Arguments of the command
/// * `stdin` - Data for the standard-input of the command
///
/// # Returns
///
/// * `Ok(RootCmdOutput)` - The result of the executed command.
/// * `Err(AinariError::InternalError)` - The neko was not reachable or rejected the command.
pub async fn execute_root_cmd(
    client: &mut NekoRootWrapperClient<Channel>,
    cmd: &str,
    args: &[&str],
    stdin: Option<&[u8]>,
) -> Result<RootCmdOutput, AinariError> {
    let request = tonic::Request::new(CommandRequest {
        command: cmd.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
        stdin: stdin.map(<[u8]>::to_vec).unwrap_or_default(),
    });

    let response = client
        .execute(request)
        .await
        .map_err(|e| AinariError::internal(format!("gRPC Error from Neko: {}", e.message())))?
        .into_inner();

    if !response.error_message.is_empty() {
        return Err(AinariError::internal(format!(
            "{cmd} could not be executed by the Neko: {}",
            response.error_message
        )));
    }
    Ok(RootCmdOutput {
        success: response.success,
        stdout: response.stdout,
        stderr: response.stderr,
        exit_code: response.exit_code,
    })
}

/// Builds the message of a failed command.
///
/// # Arguments
///
/// * `cmd` - The command
/// * `output` - The result of the command
///
/// # Returns
///
/// The stderr of the command, if it has written something, else its exit-code.
fn command_error(cmd: &str, output: &RootCmdOutput) -> String {
    if !output.stderr.trim().is_empty() {
        format!("{cmd} failed: {}", output.stderr.trim())
    } else {
        format!("{cmd} failed with exit code {}", output.exit_code)
    }
}
