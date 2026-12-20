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

use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use cloud_hypervisor_client::apis::DefaultApi;
use cloud_hypervisor_client::socket_based_api_client;
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::volume_attachment::{detach_volume, get_volume_internal};
use ainari_common::enums::DbError;
use ainari_common::error::AinariError;

use super::migration::volume::release_migrated_volume;
use super::restore_ch_virtual_machine::finish_interrupted_restore;
use super::{vm_directory, vm_serial_log_path, vm_socket_path, vm_temp_directory};
use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::core::volume;
use crate::database::virtual_machine_table;

/// Deletes a cloud-hypervisor virtual_machine completely from this host
///
/// The cloud-hypervisor process of the virtual_machine is stopped, all of its files, like the
/// boot-disk, the cloud-init seed-image, the API-socket and the serial-log, are removed and at
/// the end it is removed from the database. The database-entry is removed last, because hanami
/// watches it to know, when the virtual_machine is really gone.
///
/// A volume, which is the root-disk, is not deleted, but closed and detached, so it can be used
/// by another virtual_machine. If the detachment fails, the database-entry stays, so the task can
/// be repeated and the volume is never left attached to a virtual_machine, which doesn't exist.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine to delete
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token to detach the volume
///
/// # Returns
/// * `Ok(())` if the virtual_machine was deleted or was already deleted before
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn delete_ch_virtual_machine(
    uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    // a virtual_machine, which is not in the database anymore, was already deleted by an earlier
    // task, so there is nothing left to do
    let virtual_machine_data = match virtual_machine_table::get_virtual_machine(uuid, context) {
        Ok(virtual_machine_data) => virtual_machine_data,
        Err(DbError::NotFound) => {
            log::warn!("VM {uuid} is already deleted, so there is nothing to delete.");
            return Ok(());
        }
        Err(e) => {
            return Err(map_db_uuid_get_delete_ainari_error(
                "virtual_machine",
                uuid,
                e,
            ));
        }
    };

    log::info!("Start deletion of VM {uuid}");

    remove_vm_from_host(uuid).await?;
    if let Some(volume_uuid) = &virtual_machine_data.volume_uuid {
        // an interrupted restore keeps the volume busy, until it is aborted
        finish_interrupted_restore(uuid, context, session).await?;
        detach_volume_of_vm(uuid, volume_uuid, context, session).await?;
    }

    virtual_machine_table::delete_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;

    log::info!("VM {uuid} deleted");

    Ok(())
}

/// Closes the volume of a deleted virtual_machine on this host and detaches it in ryokan.
///
/// A volume, which doesn't exist anymore or isn't attached by the virtual_machine anymore, was
/// already detached by an earlier try. A volume, which is attached by another virtual_machine, is
/// not touched. A migration of the volume to this host, which was not finished, like after a
/// failed receipt of a live migration, is aborted first, because a migrated volume can't be
/// detached.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `volume_uuid` - Unique identifier of the volume
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the volume is detached
/// * `Err(AinariError)` if the volume could not be closed or detached
async fn detach_volume_of_vm(
    vm_uuid: &Uuid,
    volume_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    let token = session.token(context).await?;
    let get_volume = || {
        get_volume_internal(
            &endpoints.ryokan,
            &token,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            config::CONFIG.skip_tls_verification,
        )
    };
    let mut volume = match get_volume().await {
        Ok(volume) => volume,
        Err(AinariError::NotFound(_)) => {
            log::warn!("Volume {volume_uuid} of VM {vm_uuid} doesn't exist anymore.");
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    if volume.attached_vm_uuid == Some(*vm_uuid) && volume.migration_host_uuid.is_some() {
        log::warn!("Abort the unfinished migration of volume {volume_uuid} of VM {vm_uuid}");
        release_migrated_volume(vm_uuid, volume_uuid, &token).await?;
        volume = get_volume().await?;
    }
    if volume
        .attached_vm_uuid
        .is_some_and(|attached| attached != *vm_uuid)
    {
        log::warn!("Volume {volume_uuid} is attached by another VM, so it is not detached.");
        return Ok(());
    }

    log::info!("Detach volume {volume_uuid} of VM {vm_uuid}");
    volume::close_volume(&volume.host_uuid, &volume.backend_id).await?;
    if volume.attached_vm_uuid.is_some() {
        detach_volume(
            &endpoints.ryokan,
            &token,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            vm_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await?;
    }
    Ok(())
}

/// Stops the cloud-hypervisor process of a virtual_machine and removes all of its files from
/// this host, like the boot-disk, the cloud-init seed-image, the API-socket and the serial-log
///
/// The database-entry of the virtual_machine is not changed.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
///
/// # Returns
/// * `Ok(())` if the process is stopped and all files are removed or didn't exist
/// * `Err(AinariError)` if the process could not be stopped or a file not be removed
pub(super) async fn remove_vm_from_host(uuid: &Uuid) -> Result<(), AinariError> {
    // a reserved virtual_machine, which was never created, has no running process
    let socket_path = vm_socket_path(uuid);
    if Path::new(&socket_path).exists() {
        stop_vmm(uuid, &socket_path).await?;
    }

    remove_file(&socket_path)?;
    remove_file(&vm_serial_log_path(uuid))?;
    remove_directory(&vm_directory(uuid))?;
    remove_directory(&vm_temp_directory(uuid))
}

/// Stops a virtual_machine and the cloud-hypervisor process, which runs it
///
/// The virtual_machine is shut down via the API-socket first. If the cloud-hypervisor process
/// doesn't react on its API, it is killed instead.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `socket_path` - Path of the API-socket of the cloud-hypervisor process
///
/// # Returns
/// * `Ok(())` if the cloud-hypervisor process is stopped
/// * `Err(AinariError)` if the process could not be killed
pub(super) async fn stop_vmm(uuid: &Uuid, socket_path: &str) -> Result<(), AinariError> {
    let client = socket_based_api_client(socket_path);

    // a failed shutdown of the virtual_machine is not critical, because the shutdown of the
    // cloud-hypervisor process stops the virtual_machine anyway
    if let Err(e) = client.shutdown_vm().await {
        log::warn!("Shutdown of VM {uuid} failed: {e:?}");
    }

    // the cloud-hypervisor process exits after this call
    match client.shutdown_vmm().await {
        Ok(_) => {
            log::info!("Gracefully shut down VMM of VM {uuid}");
            Ok(())
        }
        Err(e) => {
            log::warn!("API shutdown of VMM of VM {uuid} failed: {e:?}. Forcing kill...");
            kill_vmm(socket_path)
        }
    }
}

/// Kills the cloud-hypervisor process, which listens on the given API-socket
///
/// The process is found by its command-line, because the path of its API-socket is unique for
/// each virtual_machine.
///
/// # Arguments
/// * `socket_path` - Path of the API-socket of the cloud-hypervisor process
///
/// # Returns
/// * `Ok(())` if the process was killed or doesn't exist anymore
/// * `Err(AinariError)` if pkill could not be executed or failed
fn kill_vmm(socket_path: &str) -> Result<(), AinariError> {
    let pattern = format!("--api-socket {socket_path}");
    let status = Command::new("pkill")
        .args(["-KILL", "-f", "--", &pattern])
        .status()
        .map_err(|e| AinariError::internal(format!("Failed to execute pkill process: {e}")))?;

    // exit-code 1 of pkill means, that no process matched, so it is already gone
    match status.code() {
        Some(0) | Some(1) => Ok(()),
        _ => Err(AinariError::internal(format!(
            "pkill failed with exit status: {status}"
        ))),
    }
}

/// Removes a file, which is not required to exist
///
/// # Arguments
/// * `path` - Path of the file to remove
///
/// # Returns
/// * `Ok(())` if the file was removed or didn't exist
/// * `Err(AinariError)` if the file could not be removed
fn remove_file(path: &str) -> Result<(), AinariError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AinariError::internal(format!(
            "Failed to delete file {path}: {e}"
        ))),
    }
}

/// Removes a directory together with all of its content, which is not required to exist
///
/// # Arguments
/// * `path` - Path of the directory to remove
///
/// # Returns
/// * `Ok(())` if the directory was removed or didn't exist
/// * `Err(AinariError)` if the directory could not be removed
fn remove_directory(path: &str) -> Result<(), AinariError> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(AinariError::internal(format!(
            "Failed to delete directory {path}: {e}"
        ))),
    }
}
