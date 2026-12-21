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

//! Channel of a live migration, over which cloud-hypervisor sends the memory of a running
//! virtual_machine from the source to the target sakura-host.
//!
//! The stream of cloud-hypervisor contains the plain memory of the guest and is not encrypted, so
//! it never leaves a host directly. Both processes of cloud-hypervisor use a local unix-socket,
//! and sakura forwards it over a websocket of its internal api, which is protected by the same TLS
//! like all internal requests:
//!
//! ```text
//! cloud-hypervisor (source) -> unix-socket -> sakura (source) -> websocket -> sakura (target)
//!     -> unix-socket -> cloud-hypervisor (target)
//! ```
//!
//! Besides the token and the internal api-key, the target only accepts the channel with the
//! one-time token, which hanami gave to both hosts for this migration.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use actix_web::web::Bytes;
use actix_web::{HttpRequest, HttpResponse, web};
use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use uuid::Uuid;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::migration_structs::MIGRATION_STREAM_FRAME_SIZE;

use super::super::vm_directory;

/// Time, which the cloud-hypervisor process of the target gets to listen on its socket
const SOCKET_TIMEOUT: Duration = Duration::from_secs(10);

/// Interval, in which the socket of the target is tried
const SOCKET_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// One-time tokens of the live migrations, which this host receives, by the virtual_machine
static MIGRATION_TOKENS: LazyLock<Mutex<HashMap<Uuid, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Path of the socket, on which cloud-hypervisor of the target receives a virtual_machine
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
///
/// # Returns
/// The path of the socket.
pub fn receive_socket_path(vm_uuid: &Uuid) -> String {
    format!("{}/migration-receive.sock", vm_directory(vm_uuid))
}

/// Path of the socket, to which cloud-hypervisor of the source sends a virtual_machine
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
///
/// # Returns
/// The path of the socket.
pub fn send_socket_path(vm_uuid: &Uuid) -> String {
    format!("{}/migration-send.sock", vm_directory(vm_uuid))
}

/// Allows the channel of the live migration of a virtual_machine to this host with a token.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `token` - One-time token of the migration
pub fn register_migration_token(vm_uuid: &Uuid, token: &str) {
    let mut tokens = MIGRATION_TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    tokens.insert(*vm_uuid, token.to_string());
}

/// Forgets the token of the live migration of a virtual_machine, like after a failed migration.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
pub fn forget_migration_token(vm_uuid: &Uuid) {
    let mut tokens = MIGRATION_TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    tokens.remove(vm_uuid);
}

/// Checks the token of a channel and uses it up, so it can only open a single channel.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `token` - Token of the request
///
/// # Returns
/// True, if the token was registered for the virtual_machine.
pub fn take_migration_token(vm_uuid: &Uuid, token: &str) -> bool {
    let mut tokens = MIGRATION_TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    if tokens
        .get(vm_uuid)
        .is_some_and(|expected| expected == token)
    {
        tokens.remove(vm_uuid);
        return true;
    }
    false
}

/// Opens the channel of a live migration on the target and forwards it to the local socket of
/// cloud-hypervisor in the background.
///
/// # Arguments
/// * `req` - The request, which is upgraded to a websocket
/// * `payload` - The payload of the request
/// * `socket_path` - Path of the socket of cloud-hypervisor
///
/// # Returns
/// * `Ok(HttpResponse)` with the response of the upgrade
/// * `Err(ErrorResponse)` if cloud-hypervisor doesn't listen or the upgrade failed
pub async fn open_channel(
    req: &HttpRequest,
    payload: web::Payload,
    socket_path: &str,
) -> Result<HttpResponse, ErrorResponse> {
    let socket = connect_socket(socket_path).await.ok_or_else(|| {
        ErrorResponse::Conflict(format!(
            "Nothing receives the migration on '{socket_path}' on this host."
        ))
    })?;

    let (response, session, messages) = actix_ws::handle(req, payload)
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid websocket-request: {e}")))?;
    let messages = messages.max_frame_size(2 * MIGRATION_STREAM_FRAME_SIZE);
    let socket_path = socket_path.to_string();
    actix_web::rt::spawn(async move {
        pipe(session, messages, socket).await;
        log::info!("Channel of the migration on '{socket_path}' closed");
    });
    Ok(response)
}

/// Connects to the socket of cloud-hypervisor, which can take a moment to listen.
///
/// # Arguments
/// * `socket_path` - Path of the socket
///
/// # Returns
/// The connection, or None, if nothing listens within `SOCKET_TIMEOUT`.
async fn connect_socket(socket_path: &str) -> Option<UnixStream> {
    let deadline = Instant::now() + SOCKET_TIMEOUT;
    loop {
        match UnixStream::connect(socket_path).await {
            Ok(socket) => return Some(socket),
            Err(e) if Instant::now() >= deadline => {
                log::error!("Failed to connect to '{socket_path}': {e}");
                return None;
            }
            Err(_) => tokio::time::sleep(SOCKET_POLL_INTERVAL).await,
        }
    }
}

/// Forwards the messages of the websocket into the socket and back, until one side is closed.
///
/// # Arguments
/// * `session` - Sending side of the websocket
/// * `messages` - Receiving side of the websocket
/// * `socket` - Connection to cloud-hypervisor
async fn pipe(
    mut session: actix_ws::Session,
    mut messages: actix_ws::MessageStream,
    socket: UnixStream,
) {
    let (mut reader, mut writer) = socket.into_split();
    let mut buffer = vec![0u8; MIGRATION_STREAM_FRAME_SIZE];
    loop {
        tokio::select! {
            read = reader.read(&mut buffer) => match read {
                Ok(0) => break,
                Ok(read) => {
                    if session.binary(Bytes::copy_from_slice(&buffer[..read])).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    log::error!("Failed to read from the migration-socket: {e}");
                    break;
                }
            },
            message = messages.next() => match message {
                Some(Ok(actix_ws::Message::Binary(data))) => {
                    if let Err(e) = writer.write_all(&data).await {
                        log::error!("Failed to write into the migration-socket: {e}");
                        break;
                    }
                }
                Some(Ok(actix_ws::Message::Ping(data))) => {
                    let _ = session.pong(&data).await;
                }
                Some(Ok(actix_ws::Message::Close(_))) | None => break,
                Some(Ok(_)) => {}
                Some(Err(e)) => {
                    log::error!("Channel of the migration broke off: {e}");
                    break;
                }
            },
        }
    }
    let _ = writer.shutdown().await;
    let _ = session.close(None).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::secret::Secret;
    use tokio::net::UnixListener;

    #[test]
    fn test_migration_token_is_used_once() {
        let vm_uuid = Uuid::new_v4();
        assert!(!take_migration_token(&vm_uuid, "token"));

        register_migration_token(&vm_uuid, "token");
        // a wrong token or another virtual_machine doesn't use it up
        assert!(!take_migration_token(&vm_uuid, "wrong"));
        assert!(!take_migration_token(&Uuid::new_v4(), "token"));
        assert!(take_migration_token(&vm_uuid, "token"));
        assert!(!take_migration_token(&vm_uuid, "token"));

        register_migration_token(&vm_uuid, "token");
        forget_migration_token(&vm_uuid);
        assert!(!take_migration_token(&vm_uuid, "token"));
    }

    /// Target of the test: checks the token like the endpoint and opens the channel
    async fn stream(
        req: HttpRequest,
        payload: web::Payload,
        path: web::Path<Uuid>,
        socket_path: web::Data<String>,
    ) -> Result<HttpResponse, ErrorResponse> {
        let token = req
            .headers()
            .get(ainari_api_structs::migration_structs::MIGRATION_TOKEN_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        if !take_migration_token(&path, &token) {
            return Err(ErrorResponse::Unauthorized(
                "Invalid migration-token".to_string(),
            ));
        }
        open_channel(&req, payload, &socket_path).await
    }

    #[actix_web::test]
    async fn test_channel_forwards_both_directions() {
        let dir = std::env::temp_dir().join(format!("sakura_channel_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket_path = dir.join("receive.sock").to_string_lossy().to_string();

        // the cloud-hypervisor of the target answers every request with its upper-case version
        let listener = UnixListener::bind(&socket_path).unwrap();
        actix_web::rt::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0u8; 4096];
            loop {
                let read = socket.read(&mut buffer).await.unwrap();
                if read == 0 {
                    break;
                }
                socket
                    .write_all(&buffer[..read].to_ascii_uppercase())
                    .await
                    .unwrap();
            }
        });

        let data = web::Data::new(socket_path.clone());
        let server = actix_test::start(move || {
            actix_web::App::new().app_data(data.clone()).route(
                "/v1alpha/virtual_machine/{uuid}/migration/stream/internal",
                web::get().to(stream),
            )
        });
        let address = server.url("").trim_end_matches('/').to_string();
        let vm_uuid = Uuid::new_v4();
        let key = Secret::from("key");

        // without the token of the migration, the channel is rejected
        let (source, _) = UnixStream::pair().unwrap();
        let rejected = ainari_clients::virtual_machine_migration::forward_migration_stream(
            source, &address, "token", &key, &vm_uuid, "wrong", true,
        )
        .await;
        assert!(rejected.is_err());

        // the cloud-hypervisor of the source sends its data and reads the answers
        register_migration_token(&vm_uuid, "migration-token");
        let (source, mut hypervisor) = UnixStream::pair().unwrap();
        let forward = ainari_clients::virtual_machine_migration::forward_migration_stream(
            source,
            &address,
            "token",
            &key,
            &vm_uuid,
            "migration-token",
            true,
        );
        let exchange = async {
            hypervisor.write_all(b"memory of the guest").await.unwrap();
            let mut answer = vec![0u8; 19];
            hypervisor.read_exact(&mut answer).await.unwrap();
            hypervisor.shutdown().await.unwrap();
            answer
        };
        let (forwarded, answer) = futures::join!(forward, exchange);
        assert!(forwarded.is_ok(), "{forwarded:?}");
        assert_eq!(answer, b"MEMORY OF THE GUEST");

        // the token was used up by the channel
        assert!(!take_migration_token(&vm_uuid, "migration-token"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
