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

pub mod attach_volume_internal_v1_0;
pub mod attached_volume_internal_v1_0;
pub mod create_snapshot_volume_internal_v1_0;
pub mod create_volume_v1_0;
pub mod delete_volume_v1_0;
pub mod detach_volume_internal_v1_0;
pub mod finish_restore_volume_internal_v1_0;
pub mod finish_volume_migration_internal_v1_0;
pub mod force_detach_volume_admin_v1_0;
pub mod get_volume_count_v1_0;
pub mod get_volume_internal_v1_0;
pub mod get_volume_v1_0;
pub mod list_volume_v1_0;
pub mod resize_volume_v1_0;
pub mod restore_volume_internal_v1_0;
pub mod start_volume_migration_internal_v1_0;
pub mod update_volume_status_internal_v1_0;

use uuid::Uuid;

use crate::config;
use crate::database::backup_table::StatusChange;
use crate::database::host_table;
use crate::database::volume_table::{self, VolumeAddResult, VolumeEntry, VolumeLimits};
use crate::onsen_functions::select_volume_host;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::storage_structs::StorageBackendType;
use ainari_api_structs::storage_structs::VolumeConnection;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;
use ainari_clients::quota::get_quota;
use ainari_clients::secret::{clone_secret, delete_secret, generate_secret};
use ainari_clients::volume;

/// Number of bytes of one GiB, the unit of the size of a volume in ryokan, while onsen works with
/// bytes.
const GIB: u64 = 1 << 30;

/// Converts the size of a volume from GiB into bytes, like it is used by the onsen.
///
/// # Arguments
///
/// * `size` - Size of the volume in GiB
///
/// # Returns
///
/// The size in bytes.
fn size_in_bytes(size: u64) -> u64 {
    size * GIB
}

/// Returns the status of a volume from the database as value of the api.
///
/// # Arguments
///
/// * `volume` - The volume from the database
///
/// # Returns
///
/// * `Ok(VolumeStatus)` - The status of the volume
/// * `Err(ErrorResponse::InternalError)` - If the database contains an unknown status
fn volume_status_of(volume: &VolumeEntry) -> Result<VolumeStatus, ErrorResponse> {
    volume.volume_status.parse().map_err(|e| {
        ainari_api::report_internal_error!(
            None,
            "Invalid status of volume '{}' in database: {e}",
            volume.uuid
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })
}

/// Converts a volume from the database into the response of the api.
///
/// # Arguments
///
/// * `volume` - The volume from the database
///
/// # Returns
///
/// * `Ok(VolumeResp)` - The volume as response
/// * `Err(ErrorResponse::InternalError)` - If the database contains an unknown status or type
fn volume_resp(volume: VolumeEntry) -> Result<VolumeResp, ErrorResponse> {
    let backend_type: StorageBackendType = volume.backend_type.parse().map_err(|e| {
        ainari_api::report_internal_error!(
            None,
            "Invalid storage-backend of volume '{}' in database: {e}",
            volume.uuid
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;

    Ok(VolumeResp {
        volume_status: volume_status_of(&volume)?,
        backend_type,
        uuid: volume.uuid,
        name: volume.name,
        size: volume.size as u64,
        is_initialized: volume.is_initialized,
        is_snapshot: volume.is_snapshot,
        attached_vm_uuid: volume.attached_vm_uuid,
        created_at: volume.created_at,
        created_by: volume.created_by,
        updated_at: volume.updated_at,
        updated_by: volume.updated_by,
    })
}

/// Converts a volume from the database into the internal response for the sakura-hosts.
///
/// # Arguments
///
/// * `volume` - The volume from the database
///
/// # Returns
///
/// * `Ok(VolumeInternalResp)` - The volume as internal response
/// * `Err(ErrorResponse::InternalError)` - If the database contains an unknown status or type
fn volume_internal_resp(volume: VolumeEntry) -> Result<VolumeInternalResp, ErrorResponse> {
    let resp = volume_resp(volume.clone())?;
    Ok(VolumeInternalResp {
        uuid: volume.uuid,
        backend_id: volume.backend_id,
        name: volume.name,
        host_uuid: volume.host_uuid,
        backend_type: resp.backend_type,
        size: resp.size,
        volume_status: resp.volume_status,
        is_initialized: volume.is_initialized,
        is_snapshot: volume.is_snapshot,
        secret_uuid: volume.secret_uuid,
        attached_vm_uuid: volume.attached_vm_uuid,
        attached_host_uuid: volume.attached_host_uuid,
        migration_host_uuid: volume.migration_host_uuid,
        restore_backend_id: volume.restore_backend_id,
        restore_host_uuid: volume.restore_host_uuid,
        project_id: volume.project_id,
    })
}

/// Reads a volume from the database and converts it into the response of the api.
///
/// # Arguments
///
/// * `volume_uuid` - The UUID of the volume
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(VolumeResp)` - The volume as response
/// * `Err(ErrorResponse)` - If the volume doesn't exist or can't be read
fn get_volume_resp(volume_uuid: &Uuid, context: &UserContext) -> Result<VolumeResp, ErrorResponse> {
    let volume = volume_table::get_volume(volume_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", volume_uuid, e, Some(context)))?;
    volume_resp(volume)
}

/// Requests from the onsen-host of a volume, how a sakura-host connects to it.
///
/// # Arguments
///
/// * `volume` - The volume
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(VolumeConnection)` - The connection-information of the volume
/// * `Err(ErrorResponse)` - If the host or the onsen failed
async fn volume_connection(
    volume: &VolumeEntry,
    context: &UserContext,
) -> Result<VolumeConnection, ErrorResponse> {
    object_connection(&volume.host_uuid, &volume.backend_id, context).await
}

/// Requests from an onsen-host, how a sakura-host connects to an object in its storage-backend,
/// like the copy of a snapshot during a restore.
///
/// # Arguments
///
/// * `host_uuid` - Onsen-host, which stores the object
/// * `backend_id` - Name of the object in the storage-backend
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(VolumeConnection)` - The connection-information of the object
/// * `Err(ErrorResponse)` - If the host or the onsen failed
async fn object_connection(
    host_uuid: &Uuid,
    backend_id: &Uuid,
    context: &UserContext,
) -> Result<VolumeConnection, ErrorResponse> {
    let host = host_table::get_host(host_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("onsen-host", host_uuid, e, Some(context)))?;
    volume::get_volume_connection(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        backend_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))
}

/// Requests the limits of the quota for the volumes of the project of the context from the miko.
///
/// # Arguments
///
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(VolumeLimits)` - The limits of the quota
/// * `Err(ErrorResponse)` - If the miko can't be asked
async fn volume_limits(context: &UserContext) -> Result<VolumeLimits, ErrorResponse> {
    let quota = get_quota(
        &config::miko_endpoint(),
        &context.token,
        &context.project_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    Ok(VolumeLimits {
        max_volume: quota.max_volume as i64,
        max_volume_size: quota.max_volume_size as i64,
    })
}

/// Deletes the secret of a volume from the omamori.
///
/// # Arguments
///
/// * `secret_uuid` - The UUID of the secret
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(())` - If the secret was deleted
/// * `Err(ErrorResponse)` - If the omamori can't be reached or the deletion failed
async fn delete_volume_secret(
    secret_uuid: &Uuid,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    let omamori_endpoint = super::get_omamori_endpoint().await?;
    delete_secret(
        &omamori_endpoint,
        &context.token,
        &config::INTERNAL_API_KEY,
        secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))
}

/// Registers a new volume in the state `CREATING` and creates it in the storage-backend of a
/// random onsen-host, which supports volumes.
///
/// The volume gets a new secret, or a clone of an existing secret, and counts to the quota of
/// its project. A volume, which is rejected or can't be created in the onsen, is removed again
/// together with its secret.
///
/// # Arguments
///
/// * `volume_uuid` - The UUID of the new volume
/// * `name` - The name of the volume
/// * `size` - Size of the volume in GiB
/// * `is_snapshot` - True, if the volume is a snapshot of the root-disk of a virtual_machine
/// * `secret_uuid` - Existing secret, which is cloned for the volume, instead of a new secret
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(VolumeEntry)` - The new volume, which is still `CREATING`
/// * `Err(ErrorResponse)` - `Conflict`, if the quota is exceeded or no onsen-host supports
///   volumes, otherwise the error of the failed step
async fn register_volume(
    volume_uuid: &Uuid,
    name: &str,
    size: u64,
    is_snapshot: bool,
    secret_uuid: Option<&Uuid>,
    context: &UserContext,
) -> Result<VolumeEntry, ErrorResponse> {
    let limits = volume_limits(context).await?;
    let host = select_volume_host(context)?;
    let backend_id = Uuid::new_v4();

    // the secret is only prepared here, the sakura-host reads it, when it attaches the volume
    let omamori_endpoint = super::get_omamori_endpoint().await?;
    let secret = match secret_uuid {
        Some(secret_uuid) => {
            clone_secret(
                &omamori_endpoint,
                &context.token,
                &config::INTERNAL_API_KEY,
                secret_uuid,
                "volume",
                volume_uuid,
                config::CONFIG.skip_tls_verification,
            )
            .await
        }
        None => {
            generate_secret(
                &omamori_endpoint,
                &context.token,
                &config::INTERNAL_API_KEY,
                &format!("autogenerated secret for volume {volume_uuid}"),
                "volume",
                volume_uuid,
                config::CONFIG.skip_tls_verification,
            )
            .await
        }
    }
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    let mut volume = volume_table::new_volume_entry(
        volume_uuid,
        &backend_id,
        name,
        &host.uuid,
        &host.backend_type,
        size as i64,
        &secret.uuid,
        context,
    );
    volume.is_snapshot = is_snapshot;
    let rejection = match volume_table::add_volume(volume.clone(), &limits, context)
        .map_err(|e| map_db_write_error("add volume to database", e, Some(context)))
    {
        Ok(VolumeAddResult::Added) => None,
        Ok(VolumeAddResult::NoVolumeHost) => Some(ErrorResponse::Conflict(
            "No onsen-host can store volumes.".to_string(),
        )),
        Ok(VolumeAddResult::TooManyVolumes) => Some(ErrorResponse::Conflict(
            "Maximum number of volumes exceeded.".to_string(),
        )),
        Ok(VolumeAddResult::SizeExceeded) => Some(ErrorResponse::Conflict(
            "Maximum size of all volumes exceeded.".to_string(),
        )),
        Err(e) => Some(e),
    };
    if let Some(rejection) = rejection {
        if let Err(e) = delete_volume_secret(&secret.uuid, context).await {
            log::error!(
                "Failed to delete secret {} of rejected volume {volume_uuid}: {e:?}",
                secret.uuid
            );
        }
        return Err(rejection);
    }

    let created = volume::create_volume(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &backend_id,
        size_in_bytes(size),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)));
    if let Err(e) = created {
        remove_failed_volume(&volume, context).await;
        return Err(e);
    }

    Ok(volume)
}

/// Removes a volume, whose creation in the onsen failed, together with its secret.
///
/// This is used for cleanup, so failures are only logged and not reported back: the creation
/// already has its own error, which must not be masked by an error of the cleanup itself. A
/// volume, which can't be removed, stays `DELETING`, so the user can delete it again.
///
/// # Arguments
///
/// * `volume` - The failed volume
/// * `context` - The user context of the creation
async fn remove_failed_volume(volume: &VolumeEntry, context: &UserContext) {
    let marked = volume_table::change_volume_status(
        &volume.uuid,
        &[VolumeStatus::Creating],
        VolumeStatus::Deleting,
        context,
    );
    if marked.is_err() {
        log::error!("Failed to mark failed volume {} as deleting.", volume.uuid);
        return;
    }
    if let Err(e) = remove_volume(volume, context).await {
        log::error!("Failed to remove failed volume {}: {e:?}", volume.uuid);
    }
}

/// Removes an object of a volume from the onsen and its secret from the omamori.
///
/// Onsen accepts the deletion of an object, which doesn't exist anymore.
///
/// # Arguments
///
/// * `host_uuid` - Onsen-host, which stores the object
/// * `backend_id` - Name of the object in the storage-backend
/// * `secret_uuid` - Secret of the object
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(())` - If the object and its secret were removed
/// * `Err(ErrorResponse)` - If one of the steps failed
async fn remove_volume_object(
    host_uuid: &Uuid,
    backend_id: &Uuid,
    secret_uuid: &Uuid,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    // the host of a volume can't be deleted, while the volume exists
    let host = host_table::get_host(host_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("onsen-host", host_uuid, e, Some(context)))?;
    volume::delete_volume(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        backend_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    delete_volume_secret(secret_uuid, context).await
}

/// Removes the object of a finished restore, which is either the replaced old content or the copy
/// of the snapshot of a failed restore, and forgets it afterwards. A volume without such an
/// object is no error.
///
/// # Arguments
///
/// * `volume` - The volume
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(())` - If the volume has no object of a restore anymore
/// * `Err(ErrorResponse)` - If the object could not be removed, so it is tried again later
async fn remove_restore_object(
    volume: &VolumeEntry,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    let (Some(host_uuid), Some(backend_id), Some(secret_uuid)) = (
        volume.restore_host_uuid,
        volume.restore_backend_id,
        volume.restore_secret_uuid,
    ) else {
        return Ok(());
    };
    remove_volume_object(&host_uuid, &backend_id, &secret_uuid, context).await?;
    volume_table::clear_restore_object(&volume.uuid, &backend_id, context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume.uuid, e, Some(context)))?;
    Ok(())
}

/// Removes a volume, whose state is `DELETING`, from the onsen, the omamori and the database.
///
/// The volume is removed from the database at last, so a failed deletion stays `DELETING` and can
/// be repeated. Onsen accepts the deletion of a volume, which doesn't exist anymore. An object of a
/// restore, which was not removed yet, is removed as well.
///
/// # Arguments
///
/// * `volume` - The volume to remove
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(())` - If the volume was removed
/// * `Err(ErrorResponse)` - If one of the steps failed
async fn remove_volume(volume: &VolumeEntry, context: &UserContext) -> Result<(), ErrorResponse> {
    remove_restore_object(volume, context).await?;
    remove_volume_object(
        &volume.host_uuid,
        &volume.backend_id,
        &volume.secret_uuid,
        context,
    )
    .await?;

    // a volume, which was already removed by a parallel deletion, is no error
    match volume_table::delete_volume(&volume.uuid, context) {
        Ok(StatusChange::Changed) | Ok(StatusChange::WrongStatus) => Ok(()),
        Err(e) => Err(map_db_uuid_get_delete_error(
            "volume",
            &volume.uuid,
            e,
            Some(context),
        )),
    }
}
