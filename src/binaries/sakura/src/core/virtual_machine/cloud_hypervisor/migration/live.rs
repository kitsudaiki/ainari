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

//! Live migration of a running cloud-hypervisor virtual_machine, whose root-disk is a volume.
//!
//! The volume is not transferred, because the target opens the same volume, and the memory of the
//! running virtual_machine is sent by cloud-hypervisor over the channel of `super::channel`. The
//! steps run as tasks of the virtual_machine and are orchestrated by hanami:
//!
//! 1. `prepare_live` (source): the virtual_machine is frozen in the state `MIGRATING`, but keeps
//!    running.
//! 2. `receive_live` (target): the seed-image is pulled, the volume is opened and a new
//!    cloud-hypervisor process waits for the virtual_machine on a local socket.
//! 3. `send_live` (source): cloud-hypervisor sends the virtual_machine to the target, which
//!    continues it. The source stops its process and closes the volume afterwards. A failed
//!    send keeps the virtual_machine running on the source.
//! 4. `finish_live` (target): the virtual_machine is taken over and the volume confirmed in ryokan.
//!
//! A failed migration is rolled back like a cold one: the target removes its copy and aborts the
//! migration of the volume, the source is unfrozen.
//!
//! cloud-hypervisor writes the paths of the disks and the serial-log of the source into the
//! received configuration, so all sakura-hosts need the same `local_vm_storage_path`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::pin::pin;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use cloud_hypervisor_client::apis::DefaultApi;
use cloud_hypervisor_client::models::{ReceiveMigrationData, SendMigrationData, VmState};
use cloud_hypervisor_client::socket_based_api_client;
use futures::future::{Either, select};
use tokio::net::UnixListener;
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::migration_structs::MigrationFile;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::virtual_machine_migration::forward_migration_stream;
use ainari_common::error::AinariError;
use ainari_common::functions::create_directory;

use super::super::create_ch_virtual_machine::spawn_empty_vmm;
use super::super::delete_ch_virtual_machine::stop_vmm;
use super::super::{
    connect_to_vmm, mark_error_on_failure, set_vm_state, vm_directory, vm_socket_path, vmm_exited,
};
use super::channel::{
    forget_migration_token, receive_socket_path, register_migration_token, send_socket_path,
};
use super::transfer::receive_file;
use super::volume::{close_local_volume, confirm_volume_migration, open_migrated_volume};
use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::{VirtualMachineEntry, VirtualMachineState};

/// Time, which cloud-hypervisor of the target gets to listen on its socket
const LISTEN_TIMEOUT: Duration = Duration::from_secs(10);

/// Time, which the target waits for the end of the receipt, after the source finished sending
const RECEIVE_TIMEOUT: Duration = Duration::from_secs(120);

/// Time, which the channel gets to finish, after cloud-hypervisor of the source finished sending
const CHANNEL_TIMEOUT: Duration = Duration::from_secs(10);

/// Time, which cloud-hypervisor of the source gets to exit by itself after a successful send
const VMM_EXIT_TIMEOUT: Duration = Duration::from_secs(5);

/// Interval, in which the target checks the socket and the receipt
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// Result of the receipt of a virtual_machine by cloud-hypervisor, by the virtual_machine.
/// `None` while the receipt still runs.
type ReceiveResults = HashMap<Uuid, Option<Result<(), String>>>;

/// Results of the receipts of the live migrations to this host
static RECEIVE_RESULTS: LazyLock<Mutex<ReceiveResults>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Stores the state of the receipt of a virtual_machine.
fn set_receive_result(uuid: &Uuid, result: Option<Result<(), String>>) {
    let mut results = RECEIVE_RESULTS.lock().unwrap_or_else(|e| e.into_inner());
    results.insert(*uuid, result);
}

/// Reads the state of the receipt of a virtual_machine.
///
/// # Returns
/// `None`, if no receipt was started, `Some(None)` while it runs, otherwise its result.
fn receive_result(uuid: &Uuid) -> Option<Option<Result<(), String>>> {
    let results = RECEIVE_RESULTS.lock().unwrap_or_else(|e| e.into_inner());
    results.get(uuid).cloned()
}

/// Forgets the receipt of a virtual_machine.
fn forget_receive_result(uuid: &Uuid) {
    let mut results = RECEIVE_RESULTS.lock().unwrap_or_else(|e| e.into_inner());
    results.remove(uuid);
}

/// Reads a virtual_machine from the database.
fn get_vm(uuid: &Uuid, context: &UserContext) -> Result<VirtualMachineEntry, AinariError> {
    virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))
}

/// Freezes a running virtual_machine on the source host for its live migration.
///
/// The virtual_machine keeps running, but every other operation on it is blocked by the state
/// `MIGRATING`. A virtual_machine, which is already prepared, is left as it is.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` if the virtual_machine is frozen
/// * `Err(AinariError::InvalidInput)` if the virtual_machine can't be migrated live
pub async fn prepare_live_ch_migration(
    uuid: &Uuid,
    context: &UserContext,
) -> Result<(), AinariError> {
    let virtual_machine_data = get_vm(uuid, context)?;
    let state = virtual_machine_data.vm_state.as_str();
    if state == VirtualMachineState::Migrating.as_str() {
        log::warn!("VM {uuid} is already prepared for its migration.");
        return Ok(());
    }
    if state != VirtualMachineState::Running.as_str() || vmm_exited(uuid) {
        return Err(AinariError::InvalidInput(format!(
            "VM {uuid} is in state {state}, but only a running VM can be migrated live."
        )));
    }
    if virtual_machine_data.volume_uuid.is_none() {
        return Err(AinariError::InvalidInput(format!(
            "VM {uuid} has a local disk and can only be migrated cold."
        )));
    }

    set_vm_state(uuid, VirtualMachineState::Migrating, context)?;
    log::info!("VM {uuid} prepared for its live migration");
    Ok(())
}

/// Prepares the target host to receive a running virtual_machine.
///
/// The database-entry of the virtual_machine was already created with the same identity as on
/// the source by the endpoint. The seed-image is pulled from the source and the volume is opened
/// with the same mapping as on the source. A new cloud-hypervisor process receives the
/// virtual_machine on a local socket in the background, which the channel of the migration
/// forwards to. The virtual_machine is marked as error, if the preparation failed, so hanami
/// removes it again.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `source_address` - Internal address of the source host
/// * `migration_token` - One-time token, which the source presents for the channel
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if cloud-hypervisor listens for the virtual_machine
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn receive_live_ch_virtual_machine(
    uuid: &Uuid,
    source_address: &str,
    migration_token: &str,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let result = receive(uuid, source_address, migration_token, context, session).await;
    if result.is_err() {
        forget_migration_token(uuid);
    }
    mark_error_on_failure(uuid, context, result)
}

/// Pulls the seed-image, opens the volume and starts the receipt of the virtual_machine.
async fn receive(
    uuid: &Uuid,
    source_address: &str,
    migration_token: &str,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let virtual_machine_data = get_vm(uuid, context)?;
    let volume_uuid = virtual_machine_data.volume_uuid.ok_or_else(|| {
        AinariError::InvalidInput(format!(
            "VM {uuid} has no volume and can't be migrated live."
        ))
    })?;

    let vm_dir = vm_directory(uuid);
    create_directory(&vm_dir).await?;
    // the same path like on the source, which is part of the received configuration
    let seed_path = format!("{vm_dir}/seed.iso");

    log::info!("Prepare the receipt of VM {uuid} from {source_address}");
    receive_file(
        source_address,
        &session.token(context).await?,
        uuid,
        MigrationFile::Seed,
        &seed_path,
    )
    .await?;
    let root_disk_path =
        open_migrated_volume(uuid, &volume_uuid, &session.token(context).await?).await?;
    virtual_machine_table::update_virtual_machine(
        uuid,
        &virtual_machine_data.image_uuid,
        &virtual_machine_data.public_key_uuid,
        &seed_path,
        Some(root_disk_path),
        context,
    )
    .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;

    register_migration_token(uuid, migration_token);
    let socket_path = receive_socket_path(uuid);
    let _ = fs::remove_file(&socket_path);
    spawn_empty_vmm(uuid).await?;

    // the call returns only after the whole virtual_machine was received, so it runs in the
    // background and its result is picked up by `finish_live`
    set_receive_result(uuid, None);
    let vm_uuid = *uuid;
    let receiver_url = format!("unix:{socket_path}");
    actix_rt::spawn(async move {
        let client = socket_based_api_client(vm_socket_path(&vm_uuid));
        let result = client
            .vm_receive_migration_put(ReceiveMigrationData::new(receiver_url))
            .await
            .map_err(|e| format!("{e:?}"));
        match &result {
            Ok(()) => log::info!("VM {vm_uuid} received"),
            Err(e) => log::error!("Receipt of VM {vm_uuid} failed: {e}"),
        }
        set_receive_result(&vm_uuid, Some(result));
    });

    wait_for_listener(uuid, &socket_path).await?;
    log::info!("VM {uuid} is ready to be received");
    Ok(())
}

/// Waits, until cloud-hypervisor listens on its socket for the virtual_machine.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `socket_path` - Path of the socket
///
/// # Returns
/// * `Ok(())` if the socket exists
/// * `Err(AinariError)` if the receipt failed or the socket doesn't exist within the timeout
async fn wait_for_listener(uuid: &Uuid, socket_path: &str) -> Result<(), AinariError> {
    let deadline = Instant::now() + LISTEN_TIMEOUT;
    loop {
        if let Some(Some(Err(e))) = receive_result(uuid) {
            return Err(AinariError::internal(format!(
                "Receipt of VM {uuid} failed: {e}"
            )));
        }
        if Path::new(socket_path).exists() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(AinariError::internal(format!(
                "cloud-hypervisor didn't listen for VM {uuid} on '{socket_path}' within {}s",
                LISTEN_TIMEOUT.as_secs()
            )));
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Sends a running virtual_machine from this source host to the target.
///
/// cloud-hypervisor sends the virtual_machine to a local socket, which is forwarded over the
/// channel to the target. It copies the memory, while the virtual_machine runs, and pauses it
/// only for the last part, after which the target continues it. Afterwards the process on this
/// host is stopped and the volume closed. A failed send keeps the virtual_machine running here.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `target_address` - Internal address of the target host
/// * `migration_token` - One-time token, which the target expects for the channel
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the virtual_machine runs on the target
/// * `Err(AinariError)` if the send failed
pub async fn send_live_ch_virtual_machine(
    uuid: &Uuid,
    target_address: &str,
    migration_token: &str,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let virtual_machine_data = get_vm(uuid, context)?;
    if virtual_machine_data.vm_state != VirtualMachineState::Migrating.as_str() || vmm_exited(uuid)
    {
        return Err(AinariError::InvalidInput(format!(
            "VM {uuid} is not prepared for its live migration or doesn't run."
        )));
    }

    let socket_path = send_socket_path(uuid);
    let _ = fs::remove_file(&socket_path);
    let listener = UnixListener::bind(&socket_path)
        .map_err(|e| AinariError::internal(format!("Failed to listen on '{socket_path}': {e}")))?;

    log::info!("Send VM {uuid} to {target_address}");
    let token = session.token(context).await?;
    let forward = async {
        let (connection, _) = listener.accept().await.map_err(|e| {
            AinariError::internal(format!("Failed to accept on '{socket_path}': {e}"))
        })?;
        forward_migration_stream(
            connection,
            target_address,
            &token,
            &config::INTERNAL_API_KEY,
            uuid,
            migration_token,
            config::CONFIG.skip_tls_verification,
        )
        .await
    };
    let client = socket_based_api_client(vm_socket_path(uuid));
    let mut send_data = SendMigrationData::new(format!("unix:{socket_path}"));
    send_data.local = Some(false);
    let send = async {
        client
            .vm_send_migration_put(send_data)
            .await
            .map_err(|e| AinariError::internal(format!("Send of VM {uuid} failed: {e:?}")))
    };
    let result = run_send(send, forward).await;
    let _ = fs::remove_file(&socket_path);

    if let Err(e) = result {
        // cloud-hypervisor continues the virtual_machine after a failed send, which is only
        // ensured here
        if let Ok((client, VmState::Paused)) = connect_to_vmm(uuid, context).await
            && let Err(resume_error) = client.resume_vm().await
        {
            log::error!("Failed to resume VM {uuid} after its failed send: {resume_error:?}");
        }
        return Err(e);
    }
    log::info!("VM {uuid} was sent to {target_address}");

    // the virtual_machine runs on the target now, so a failure here leaves only something
    // behind, which is removed with the virtual_machine. cloud-hypervisor exits by itself after
    // a successful send, which is only waited for.
    let deadline = Instant::now() + VMM_EXIT_TIMEOUT;
    while !vmm_exited(uuid) && Instant::now() < deadline {
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    if !vmm_exited(uuid)
        && let Err(e) = stop_vmm(uuid, &vm_socket_path(uuid)).await
    {
        log::error!("Failed to stop the process of the sent VM {uuid}: {e}");
    }
    if let Some(volume_uuid) = &virtual_machine_data.volume_uuid
        && let Err(e) = close_local_volume(volume_uuid, &session.token(context).await?).await
    {
        // a host, which shares its kernel with the target, like the docker-compose setup, can't
        // close the mapping, which is used by the target
        log::warn!("Failed to close the volume of the sent VM {uuid}: {e}");
    }
    Ok(())
}

/// Runs the send of cloud-hypervisor together with the channel.
///
/// The result of cloud-hypervisor decides, if the virtual_machine was sent. The channel only
/// waits for a connection of cloud-hypervisor, which never comes, if the send fails early, so it
/// is dropped then. After a successful send, the channel gets a moment to finish.
///
/// # Arguments
/// * `send` - The send of cloud-hypervisor
/// * `forward` - The channel to the target
///
/// # Returns
/// The result of the send.
async fn run_send<S, F>(send: S, forward: F) -> Result<(), AinariError>
where
    S: Future<Output = Result<(), AinariError>>,
    F: Future<Output = Result<(), AinariError>>,
{
    match select(pin!(send), pin!(forward)).await {
        Either::Left((send_result, forward)) => {
            if send_result.is_ok() {
                match tokio::time::timeout(CHANNEL_TIMEOUT, forward).await {
                    Ok(Err(e)) => log::warn!("Channel of the migration ended with: {e}"),
                    Err(_) => log::warn!("Channel of the migration didn't end after the send"),
                    Ok(Ok(())) => {}
                }
            }
            send_result
        }
        Either::Right((forward_result, send)) => {
            if let Err(e) = forward_result {
                log::warn!("Channel of the migration ended with: {e}");
            }
            send.await
        }
    }
}

/// Takes over a virtual_machine, which was received by this target host.
///
/// It waits for the end of the receipt, continues a paused virtual_machine and confirms in
/// ryokan, that the volume belongs to this host now. The virtual_machine is marked as error, if
/// it was not received.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the virtual_machine runs on this host
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn finish_live_ch_virtual_machine(
    uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let result = finish(uuid, context, session).await;
    forget_migration_token(uuid);
    forget_receive_result(uuid);
    let _ = fs::remove_file(receive_socket_path(uuid));
    mark_error_on_failure(uuid, context, result)
}

/// Waits for the receipt and takes the virtual_machine over.
async fn finish(
    uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let virtual_machine_data = get_vm(uuid, context)?;
    wait_for_receipt(uuid).await?;

    let (client, state) = connect_to_vmm(uuid, context).await?;
    if state == VmState::Paused {
        client
            .resume_vm()
            .await
            .map_err(|e| AinariError::internal(format!("Resume VM {uuid} failed: {e:?}")))?;
    }
    if let Some(volume_uuid) = &virtual_machine_data.volume_uuid {
        confirm_volume_migration(uuid, volume_uuid, &session.token(context).await?).await?;
    }
    set_vm_state(uuid, VirtualMachineState::Running, context)?;

    log::info!("VM {uuid} taken over after its live migration");
    Ok(())
}

/// Waits for the end of the receipt of a virtual_machine.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
///
/// # Returns
/// * `Ok(())` if the virtual_machine was received
/// * `Err(AinariError)` if no receipt was started, it failed or it didn't end within the timeout
async fn wait_for_receipt(uuid: &Uuid) -> Result<(), AinariError> {
    let deadline = Instant::now() + RECEIVE_TIMEOUT;
    loop {
        match receive_result(uuid) {
            None => {
                return Err(AinariError::InvalidInput(format!(
                    "No receipt of VM {uuid} was started on this host."
                )));
            }
            Some(Some(Ok(()))) => return Ok(()),
            Some(Some(Err(e))) => {
                return Err(AinariError::internal(format!(
                    "Receipt of VM {uuid} failed: {e}"
                )));
            }
            Some(None) if Instant::now() >= deadline => {
                return Err(AinariError::internal(format!(
                    "Receipt of VM {uuid} didn't end within {}s",
                    RECEIVE_TIMEOUT.as_secs()
                )));
            }
            Some(None) => tokio::time::sleep(POLL_INTERVAL).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_receive_results() {
        let uuid = Uuid::new_v4();
        assert_eq!(receive_result(&uuid), None);
        set_receive_result(&uuid, None);
        assert_eq!(receive_result(&uuid), Some(None));
        set_receive_result(&uuid, Some(Err("failed".to_string())));
        assert_eq!(receive_result(&uuid), Some(Some(Err("failed".to_string()))));
        forget_receive_result(&uuid);
        assert_eq!(receive_result(&uuid), None);
    }

    #[actix_web::test]
    async fn test_run_send() {
        let failed = || async { Err(AinariError::internal("failed".to_string())) };

        // a failed send is not hidden by a channel, which never ends
        let result = run_send(failed(), futures::future::pending()).await;
        assert!(result.is_err());

        // a channel, which failed, doesn't decide the result
        assert!(run_send(async { Ok(()) }, failed()).await.is_ok());
        assert!(run_send(failed(), async { Ok(()) }).await.is_err());
    }

    #[actix_web::test]
    async fn test_wait_for_receipt() {
        let uuid = Uuid::new_v4();
        assert!(matches!(
            wait_for_receipt(&uuid).await,
            Err(AinariError::InvalidInput(_))
        ));
        set_receive_result(&uuid, Some(Ok(())));
        assert!(wait_for_receipt(&uuid).await.is_ok());
        set_receive_result(&uuid, Some(Err("failed".to_string())));
        assert!(wait_for_receipt(&uuid).await.is_err());
        forget_receive_result(&uuid);
    }
}
