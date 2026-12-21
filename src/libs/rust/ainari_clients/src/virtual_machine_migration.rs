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

//! Clients of the sakura-endpoints for the migration of a virtual_machine.
//!
//! The steps, which change something, are processed as tasks on the sakura-host, so they answer
//! with the task, which can be followed with `task::get_task`.

use std::io::Write;

use actix_web::web::Bytes;
use awc::http::StatusCode;
use awc::ws;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use uuid::Uuid;

use ainari_api_structs::migration_structs::*;
use ainari_api_structs::task_structs::TaskResp;
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use crate::handle_response;
use crate::prepare_client;

/// Asks the source sakura-host to prepare a virtual_machine for its migration.
///
/// The virtual_machine is shut down and frozen in the state `MIGRATING`, so it can not be
/// started on the source anymore, while its files are pulled by the target.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the source sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the virtual_machine to prepare.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the preparation, or an `AinariError` on failure.
pub async fn prepare_migration(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/prepare/internal"
    );
    post_task(url, token, internal_api_key, None::<&()>, insecure_client).await
}

/// Asks the source sakura-host to unfreeze a virtual_machine, whose migration failed.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the source sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the prepared virtual_machine.
/// * `boot` - Boot the virtual_machine again, because it was running before the migration.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the cancellation, or an `AinariError` on failure.
pub async fn cancel_migration(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    boot: bool,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/cancel/internal"
    );
    let body = MigrationCancelReq { boot };
    post_task(url, token, internal_api_key, Some(&body), insecure_client).await
}

/// Asks the target sakura-host to take over a virtual_machine, which was prepared by the source.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the target sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `req` - The virtual_machine, its source and if it is booted afterwards.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the import, or an `AinariError` on failure.
pub async fn import_virtual_machine(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    req: &MigrationImportReq,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!("{sakura_address}/v1alpha/virtual_machine/migration/internal");
    post_task(url, token, internal_api_key, Some(req), insecure_client).await
}

/// Asks the source sakura-host to freeze a running virtual_machine for its live migration, which
/// keeps running.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the source sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the virtual_machine to prepare.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the preparation, or an `AinariError` on failure.
pub async fn prepare_live_migration(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/live/prepare/internal"
    );
    post_task(url, token, internal_api_key, None::<&()>, insecure_client).await
}

/// Asks the target sakura-host to prepare the receipt of a running virtual_machine.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the target sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `req` - The virtual_machine, its source and the one-time token of the migration.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the preparation, or an `AinariError` on failure.
pub async fn receive_live_migration(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    req: &MigrationLiveReceiveReq,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!("{sakura_address}/v1alpha/virtual_machine/migration/live/receive/internal");
    post_task(url, token, internal_api_key, Some(req), insecure_client).await
}

/// Asks the source sakura-host to send a running virtual_machine to the target.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the source sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the virtual_machine to send.
/// * `req` - The target and the one-time token of the migration.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the send, or an `AinariError` on failure.
pub async fn send_live_migration(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    req: &MigrationLiveSendReq,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/live/send/internal"
    );
    post_task(url, token, internal_api_key, Some(req), insecure_client).await
}

/// Asks the target sakura-host to take over a virtual_machine, which it received.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the target sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the received virtual_machine.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the takeover, or an `AinariError` on failure.
pub async fn finish_live_migration(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/live/finish/internal"
    );
    post_task(url, token, internal_api_key, None::<&()>, insecure_client).await
}

/// Removes the copy of a migrated virtual_machine from a sakura-host.
///
/// This is called for the source after a successful migration and for the target after a failed
/// one. Unlike a normal deletion, no trace of the virtual_machine is kept on the host, because
/// the virtual_machine itself still exists on the other host.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the virtual_machine.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the task of the removal, or an `AinariError` on failure.
pub async fn remove_migrated_virtual_machine(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let client = prepare_client(sakura_address, insecure_client)?;
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/internal"
    );

    let response = client
        .delete(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await;

    handle_response(response, "migration", &virtual_machine_uuid.to_string()).await
}

/// Reads the description of a prepared virtual_machine from the source sakura-host.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the source sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the prepared virtual_machine.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the description, or an `AinariError` on failure.
pub async fn get_migration_description(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    insecure_client: bool,
) -> Result<MigrationDescriptionResp, AinariError> {
    let client = prepare_client(sakura_address, insecure_client)?;
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/internal"
    );

    let response = client
        .get(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await;

    handle_response(response, "migration", &virtual_machine_uuid.to_string()).await
}

/// Streams a file of a prepared virtual_machine from the source sakura-host into a sink.
///
/// The body is written into the sink as it is received, so files of any size can be transferred
/// without holding them in memory. The encoding of the body is up to the caller.
///
/// # Arguments
///
/// * `sakura_address` - The base URL of the source sakura-host.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `virtual_machine_uuid` - UUID of the prepared virtual_machine.
/// * `file` - The file to transfer.
/// * `sink` - Receives the body of the response.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// A `Result` containing the size of the original file in bytes, which the source announced in
/// the header `MIGRATION_FILE_SIZE_HEADER`, or an `AinariError` on failure.
pub async fn download_migration_file<W: Write>(
    sakura_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    file: MigrationFile,
    sink: &mut W,
    insecure_client: bool,
) -> Result<u64, AinariError> {
    let client = prepare_client(sakura_address, insecure_client)?;
    let url = format!(
        "{sakura_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/file/{file}/internal"
    );

    // the timeout of the client only covers the time until the header arrived, the body is
    // streamed as long as it takes
    let mut response = client
        .get(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await
        .map_err(|e| {
            AinariError::internal(format!(
                "Failed to request {file} of virtual_machine '{virtual_machine_uuid}': {e}"
            ))
        })?;

    if response.status() != StatusCode::OK {
        let body = response.body().await.unwrap_or_default();
        let msg = format!(
            "Failed to download {file} of virtual_machine '{virtual_machine_uuid}': {} {}",
            response.status(),
            String::from_utf8_lossy(&body)
        );
        return Err(match response.status() {
            StatusCode::UNAUTHORIZED => AinariError::Unauthorized(msg),
            StatusCode::NOT_FOUND => AinariError::NotFound(msg),
            StatusCode::CONFLICT => AinariError::Conflict(msg),
            _ => AinariError::internal(msg),
        });
    }

    let file_size = response
        .headers()
        .get(MIGRATION_FILE_SIZE_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| {
            AinariError::internal(format!(
                "Response for {file} of virtual_machine '{virtual_machine_uuid}' has no valid \
                 header '{MIGRATION_FILE_SIZE_HEADER}'"
            ))
        })?;

    while let Some(chunk) = response.next().await {
        let chunk = chunk.map_err(|e| {
            AinariError::internal(format!(
                "Transfer of {file} of virtual_machine '{virtual_machine_uuid}' broke off: {e}"
            ))
        })?;
        sink.write_all(&chunk).map_err(|e| {
            AinariError::internal(format!(
                "Failed to write {file} of virtual_machine '{virtual_machine_uuid}': {e}"
            ))
        })?;
    }

    Ok(file_size)
}

/// Sends a POST-request with an optional json-body to an endpoint, which answers with a task.
async fn post_task<T: Serialize>(
    url: String,
    token: &str,
    internal_api_key: &Secret,
    body: Option<&T>,
    insecure_client: bool,
) -> Result<TaskResp, AinariError> {
    let client = prepare_client(&url, insecure_client)?;
    let request = client
        .post(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()));

    let response = match body {
        Some(body) => {
            let json_str = serde_json::to_string(body)
                .map_err(|e| AinariError::internal(format!("Failed to serialize request: {e}")))?;
            request
                .insert_header(("Content-Type", "application/json"))
                .send_body(json_str)
                .await
        }
        None => request.send().await,
    };

    handle_response(response, "migration-task", "").await
}

/// Forwards a local stream, like the connection of the cloud-hypervisor process, which sends the
/// memory of a virtual_machine, over the channel of a live migration to the target sakura-host.
///
/// The channel is a websocket over the internal api of the target, so it is protected by the same
/// TLS like all internal requests. Both directions are forwarded, until both ends are closed.
///
/// # Arguments
///
/// * `local` - The local stream
/// * `target_address` - Internal address of the target sakura-host
/// * `token` - Authentication token for the API
/// * `internal_api_key` - Internal API key for authorization
/// * `virtual_machine_uuid` - UUID of the migrated virtual_machine
/// * `migration_token` - One-time token of the migration, which the target expects
/// * `insecure_client` - Whether to use an insecure client (no TLS verification)
///
/// # Returns
///
/// `Ok(())`, if both directions were forwarded completely, or an `AinariError`, if the target
/// rejected the channel or a direction broke off.
#[allow(clippy::too_many_arguments)]
pub async fn forward_migration_stream<S>(
    local: S,
    target_address: &str,
    token: &str,
    internal_api_key: &Secret,
    virtual_machine_uuid: &Uuid,
    migration_token: &str,
    insecure_client: bool,
) -> Result<(), AinariError>
where
    S: AsyncRead + AsyncWrite,
{
    let client = prepare_client(target_address, insecure_client)?;
    let url = format!(
        "{target_address}/v1alpha/virtual_machine/{virtual_machine_uuid}/migration/stream/internal"
    );
    let (_, channel) = client
        .ws(url)
        .max_frame_size(2 * MIGRATION_STREAM_FRAME_SIZE)
        .bearer_auth(token)
        .header("X-Internal-API-Key", internal_api_key.reveal())
        .header(MIGRATION_TOKEN_HEADER, migration_token)
        .connect()
        .await
        .map_err(|e| {
            AinariError::internal(format!(
                "Failed to open the channel of the migration of '{virtual_machine_uuid}': {e}"
            ))
        })?;

    let (mut sender, mut receiver) = channel.split();
    let (mut reader, mut writer) = tokio::io::split(local);
    let broken = |direction: &str, e: &dyn std::fmt::Display| {
        AinariError::internal(format!(
            "Channel of the migration of '{virtual_machine_uuid}' broke off {direction}: {e}"
        ))
    };

    let upstream = async {
        let mut buffer = vec![0u8; MIGRATION_STREAM_FRAME_SIZE];
        loop {
            let read = reader
                .read(&mut buffer)
                .await
                .map_err(|e| broken("while reading locally", &e))?;
            if read == 0 {
                break;
            }
            sender
                .send(ws::Message::Binary(Bytes::copy_from_slice(&buffer[..read])))
                .await
                .map_err(|e| broken("towards the target", &e))?;
        }
        sender
            .send(ws::Message::Close(None))
            .await
            .map_err(|e| broken("while closing", &e))
    };
    let downstream = async {
        while let Some(frame) = receiver.next().await {
            match frame.map_err(|e| broken("from the target", &e))? {
                ws::Frame::Binary(data) => writer
                    .write_all(&data)
                    .await
                    .map_err(|e| broken("while writing locally", &e))?,
                ws::Frame::Close(_) => break,
                // the target only sends whole binary-messages
                _ => {}
            }
        }
        writer
            .shutdown()
            .await
            .map_err(|e| broken("while closing locally", &e))
    };

    futures::try_join!(upstream, downstream).map(|_| ())
}
