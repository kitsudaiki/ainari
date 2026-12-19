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
pub mod create_volume_v1_0;
pub mod delete_volume_v1_0;
pub mod detach_volume_internal_v1_0;
pub mod get_volume_count_v1_0;
pub mod get_volume_internal_v1_0;
pub mod get_volume_v1_0;
pub mod list_volume_v1_0;
pub mod resize_volume_v1_0;

use uuid::Uuid;

use crate::config;
use crate::database::backup_table::StatusChange;
use crate::database::host_table;
use crate::database::volume_table::{self, VolumeEntry, VolumeLimits};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::storage_structs::StorageBackendType;
use ainari_api_structs::storage_structs::VolumeConnection;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;
use ainari_clients::quota::get_quota;
use ainari_clients::secret::delete_secret;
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
    let host = host_table::get_host(&volume.host_uuid, context).map_err(|e| {
        map_db_uuid_get_delete_error("onsen-host", &volume.host_uuid, e, Some(context))
    })?;
    volume::get_volume_connection(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &volume.backend_id,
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
        &config::CONFIG.miko,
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

/// Removes a volume, whose state is `DELETING`, from the onsen, the omamori and the database.
///
/// The volume is removed from the database at last, so a failed deletion stays `DELETING` and can
/// be repeated. Onsen accepts the deletion of a volume, which doesn't exist anymore.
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
    // the host of a volume can't be deleted, while the volume exists
    let host = host_table::get_host(&volume.host_uuid, context).map_err(|e| {
        map_db_uuid_get_delete_error("onsen-host", &volume.host_uuid, e, Some(context))
    })?;
    volume::delete_volume(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &volume.backend_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    delete_volume_secret(&volume.secret_uuid, context).await?;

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
