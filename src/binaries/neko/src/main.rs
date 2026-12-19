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

mod command_rules;
mod regex_rules;

use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;

use log::LevelFilter;

use tokio::io::AsyncWriteExt;
use tokio::net::UnixListener;
use tokio::process::Command;
use tokio_stream::wrappers::UnixListenerStream;
use tonic::{Request, Response, Status, transport::Server};

#[allow(clippy::result_large_err)]
pub mod root_wrapper {
    tonic::include_proto!("root_wrapper");
}

use root_wrapper::neko_root_wrapper_server::{NekoRootWrapper, NekoRootWrapperServer};
use root_wrapper::{CommandRequest, CommandResponse};

use crate::command_rules::COMMAND_RULES;

/// Implementation of the root-wrapper-service, which checks every request against the allow-list
/// before it is executed.
#[derive(Debug, Default)]
pub struct Checker;

impl Checker {
    /// Checks a requested command against the allow-list.
    ///
    /// # Arguments
    ///
    /// * `cmd` - Command of the request
    /// * `args` - Arguments of the request
    ///
    /// # Returns
    ///
    /// True, if at least one rule of the allow-list matches, else false.
    fn is_allowed(&self, cmd: &str, args: &[String]) -> bool {
        COMMAND_RULES.iter().any(|rule| rule.matches(cmd, args))
    }
}

#[tonic::async_trait]
impl NekoRootWrapper for Checker {
    /// Executes a command with root-privileges, if it is allowed by the policy.
    ///
    /// A rejected command is answered with a `permission_denied`-status. A command, which was
    /// allowed but failed, is not an error of the call itself, so its exit-code and output are
    /// returned within the response instead.
    async fn execute(
        &self,
        request: Request<CommandRequest>,
    ) -> Result<Response<CommandResponse>, Status> {
        let req = request.into_inner();

        if !self.is_allowed(&req.command, &req.args) {
            log::error!(
                "[REJECTED] Unauthorized command pattern: {} {:?}",
                req.command,
                req.args
            );
            return Err(Status::permission_denied(
                "Command or argument pattern not permitted by policy",
            ));
        }

        log::info!(
            "[EXECUTING] Allowed command: {} {:?}",
            req.command,
            req.args
        );

        // Execute via Tokio async Command (bypasses shell expansion)
        match run_command(&req.command, &req.args, &req.stdin).await {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
                let exit_code = output.status.code().unwrap_or(-1);

                Ok(Response::new(CommandResponse {
                    success: output.status.success(),
                    stdout,
                    stderr,
                    exit_code,
                    error_message: String::new(),
                }))
            }
            Err(e) => Ok(Response::new(CommandResponse {
                success: false,
                stdout: String::new(),
                stderr: String::new(),
                exit_code: -1,
                error_message: format!("Command execution failed: {}", e),
            })),
        }
    }
}

/// Runs a command and writes the given data into its standard-input.
///
/// cryptsetup waits for udev to create the device-nodes of a new mapping, but there is no udev
/// within a container, so it creates the nodes itself.
///
/// # Arguments
///
/// * `cmd` - Command to execute
/// * `args` - Arguments of the command
/// * `stdin` - Data for the standard-input of the command, which can be empty
///
/// # Returns
///
/// The output of the finished command, or the error, if it could not be executed.
async fn run_command(
    cmd: &str,
    args: &[String],
    stdin: &[u8],
) -> std::io::Result<std::process::Output> {
    let mut command = Command::new(cmd);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if cmd == "cryptsetup" {
        command.env("DM_DISABLE_UDEV", "1");
    }

    let mut child = command.spawn()?;
    if let Some(mut child_stdin) = child.stdin.take() {
        child_stdin.write_all(stdin).await?;
        // closing the pipe ends the input, like `--key-file=-` of cryptsetup expects it
        drop(child_stdin);
    }
    child.wait_with_output().await
}

/// Default path of the unix-socket of the neko
const DEFAULT_SOCKET_PATH: &str = "/run/ainari/neko/neko.sock";

/// Creates the unix-socket of the neko, which only the owner and its group can use.
///
/// The path is read from `NEKO_SOCKET_PATH`. With `NEKO_SOCKET_GID` the socket is given to this
/// group, like the one of the user of sakura, so this service can use it, but no other one.
///
/// # Returns
///
/// The listener on the socket, or the error, if it could not be created.
fn bind_socket() -> Result<UnixListener, Box<dyn std::error::Error>> {
    let socket_path =
        std::env::var("NEKO_SOCKET_PATH").unwrap_or_else(|_| DEFAULT_SOCKET_PATH.to_string());
    if let Some(parent) = std::path::Path::new(&socket_path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    // a socket of an earlier run would block the new one
    let _ = std::fs::remove_file(&socket_path);

    let listener = UnixListener::bind(&socket_path)?;
    std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o660))?;
    if let Ok(gid) = std::env::var("NEKO_SOCKET_GID") {
        std::os::unix::fs::chown(&socket_path, None, Some(gid.parse()?))?;
    }

    log::info!("Root wrapper daemon active on {socket_path}");
    Ok(listener)
}

/// Entrypoint of the neko.
///
/// Small daemon, which runs with root-privileges and executes a fixed set of commands on behalf of
/// the other services, so those do not have to run privileged themselves. It only listens on a
/// unix-socket, so only the processes, which are allowed to open the socket-file, can use it.
///
/// # Returns
///
/// `Ok(())` after a clean shutdown, or the error, which made the server fail to start.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();
    log::set_max_level(LevelFilter::Info);

    let listener = bind_socket()?;
    let daemon = Checker;

    Server::builder()
        .add_service(NekoRootWrapperServer::new(daemon))
        .serve_with_incoming(UnixListenerStream::new(listener))
        .await?;

    Ok(())
}
