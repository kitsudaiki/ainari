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

//! Clients of the internal endpoints of ryokan, over which a sakura-host checks, attaches and
//! detaches the volumes of its virtual_machines, and creates and restores their snapshots.

use serde::Serialize;
use uuid::Uuid;

use ainari_api_structs::volume_structs::*;
use ainari_common::config as ainari_config;
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use crate::{handle_empty_response, handle_response, prepare_client};

/// Sends a request with a json-body to an internal volume-endpoint of ryokan.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `action` - Action of the endpoint, like `attach`
/// * `body` - Body of the request
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The response of ryokan, or an `AinariError` like `Conflict`, if ryokan rejected the change.
async fn post_volume_action<B, T>(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    action: &str,
    body: &B,
    insecure_client: bool,
) -> Result<T, AinariError>
where
    B: Serialize,
    T: serde::de::DeserializeOwned,
{
    let address = ryokan_endpoint.internal_address.clone();
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/volume/{volume_uuid}/{action}/internal");

    let response = client
        .post(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send_json(body)
        .await;
    handle_response(response, "volume", &volume_uuid.to_string()).await
}

/// Retrieves a volume with the values, which a sakura-host needs to check it.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume, `NotFound`, if it doesn't exist in the project of the token, otherwise an
/// `AinariError`.
pub async fn get_volume_internal(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let address = ryokan_endpoint.internal_address.clone();
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/volume/{volume_uuid}/internal");

    let response = client
        .get(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await;
    handle_response(response, "volume", &volume_uuid.to_string()).await
}

/// Attaches a volume to a virtual_machine of this sakura-host.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which uses the volume as disk
/// * `sakura_host_uuid` - This sakura-host
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume with its connection, `Conflict`, if it is not available, otherwise an
/// `AinariError`.
pub async fn attach_volume(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    sakura_host_uuid: &Uuid,
    insecure_client: bool,
) -> Result<VolumeAttachInternalResp, AinariError> {
    let body = VolumeAttachInternalReq {
        vm_uuid: *vm_uuid,
        sakura_host_uuid: *sakura_host_uuid,
    };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "attach",
        &body,
        insecure_client,
    )
    .await
}

/// Confirms, that the volume is open and used by the virtual_machine.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which uses the volume as disk
/// * `initialized` - True, if the volume was formatted by this sakura-host
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume, or an `AinariError` like `Conflict`, if it is not attached by the
/// virtual_machine.
pub async fn confirm_volume_attached(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    initialized: bool,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let body = VolumeAttachedInternalReq {
        vm_uuid: *vm_uuid,
        initialized,
    };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "attached",
        &body,
        insecure_client,
    )
    .await
}

/// Detaches a volume from its virtual_machine, after this sakura-host closed it.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which used the volume
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume, or an `AinariError` like `Conflict`, if another virtual_machine uses it.
pub async fn detach_volume(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let body = VolumeDetachInternalReq { vm_uuid: *vm_uuid };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "detach",
        &body,
        insecure_client,
    )
    .await
}

/// Registers a new snapshot-volume, into which the root-disk of a virtual_machine is copied.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `request` - UUID, name, size and optional secret of the snapshot
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The new snapshot, which is still `CREATING`, or an `AinariError` like `Conflict`, if the
/// quota is exceeded.
pub async fn register_snapshot_volume(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    request: &VolumeSnapshotInternalReq,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let address = ryokan_endpoint.internal_address.clone();
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/volume/snapshot/internal");

    let response = client
        .post(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send_json(request)
        .await;
    handle_response(response, "volume", &request.uuid.to_string()).await
}

/// Sets the state of a snapshot-volume at the end of its creation.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the snapshot-volume
/// * `volume_status` - `AVAILABLE` for a complete snapshot, `ERROR` for a failed one
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The snapshot, or an `AinariError` like `Conflict`, if it is still attached.
pub async fn set_snapshot_volume_status(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    volume_status: VolumeStatus,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let address = ryokan_endpoint.internal_address.clone();
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/volume/{volume_uuid}/status/internal");

    let response = client
        .put(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send_json(&VolumeStatusInternalReq { volume_status })
        .await;
    handle_response(response, "volume", &volume_uuid.to_string()).await
}

/// Creates a new, empty volume over the user-API of ryokan, which waits, until it is available.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `name` - Name of the volume
/// * `size` - Size of the volume in GiB
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The new volume, or an `AinariError` like `Conflict`, if the quota is exceeded.
pub async fn create_volume_in_ryokan(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    name: &str,
    size: u64,
    insecure_client: bool,
) -> Result<VolumeResp, AinariError> {
    let address = ryokan_endpoint.internal_address.clone();
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/volume");

    let response = client
        .post(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send_json(&VolumeCreateReq {
            name: name.to_string(),
            size,
        })
        .await;
    handle_response(response, "volume", name).await
}

/// Deletes a volume over the user-API of ryokan, like a failed snapshot-volume.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// `Ok(())`, if the volume was deleted, or an `AinariError` like `Conflict`, if it is in use.
pub async fn delete_volume_in_ryokan(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    insecure_client: bool,
) -> Result<(), AinariError> {
    let address = ryokan_endpoint.internal_address.clone();
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/volume/{volume_uuid}");

    let response = client
        .delete(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await;
    handle_empty_response(response, "volume", &volume_uuid.to_string()).await
}

/// Starts the restore of a snapshot-volume into the volume of a virtual_machine, or asks for the
/// state of the copy of a running restore.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume, which is restored
/// * `vm_uuid` - The virtual_machine, which uses the volume
/// * `snapshot_uuid` - The snapshot-volume, which is restored
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The state of the copy of the snapshot, or an `AinariError` like `Conflict`, if the restore
/// can't be started.
pub async fn restore_volume(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    snapshot_uuid: &Uuid,
    insecure_client: bool,
) -> Result<VolumeRestoreInternalResp, AinariError> {
    let body = VolumeRestoreInternalReq {
        vm_uuid: *vm_uuid,
        snapshot_uuid: *snapshot_uuid,
    };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "restore",
        &body,
        insecure_client,
    )
    .await
}

/// Finishes the restore of a volume, which is switched to the copy of the snapshot or keeps its
/// old content.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume, which is restored
/// * `vm_uuid` - The virtual_machine, which uses the volume
/// * `success` - True, if the virtual_machine was booted with the copy
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume, or an `AinariError` like `Conflict`, if it is not restored for the
/// virtual_machine.
pub async fn finish_volume_restore(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    success: bool,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let body = VolumeRestoreFinishInternalReq {
        vm_uuid: *vm_uuid,
        success,
    };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "restore/finish",
        &body,
        insecure_client,
    )
    .await
}

/// Allows this sakura-host, which is the target of a migration, to open the volume of the
/// virtual_machine.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The migrated virtual_machine
/// * `target_host_uuid` - This sakura-host, which runs the virtual_machine afterwards
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume with its connection, or an `AinariError` like `Conflict`, if it can't be migrated.
pub async fn start_volume_migration(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    target_host_uuid: &Uuid,
    insecure_client: bool,
) -> Result<VolumeAttachInternalResp, AinariError> {
    let body = VolumeMigrationInternalReq {
        vm_uuid: *vm_uuid,
        target_host_uuid: *target_host_uuid,
    };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "migration",
        &body,
        insecure_client,
    )
    .await
}

/// Finishes the migration of the virtual_machine of a volume.
///
/// # Arguments
///
/// * `ryokan_endpoint` - The endpoint configuration for the Ryokan service
/// * `token` - The authentication token for the API
/// * `internal_api_key` - The internal API key for accessing protected endpoints
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The migrated virtual_machine
/// * `target_host_uuid` - Target sakura-host of the migration
/// * `success` - True, if the virtual_machine runs on the target now
/// * `insecure_client` - Whether to use an insecure (HTTP) client instead of HTTPS
///
/// # Returns
///
/// The volume, or an `AinariError` like `Conflict`, if it is not migrated by the
/// virtual_machine.
#[allow(clippy::too_many_arguments)]
pub async fn finish_volume_migration(
    ryokan_endpoint: &ainari_config::Endpoint,
    token: &str,
    internal_api_key: &Secret,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    target_host_uuid: &Uuid,
    success: bool,
    insecure_client: bool,
) -> Result<VolumeInternalResp, AinariError> {
    let body = VolumeMigrationFinishInternalReq {
        vm_uuid: *vm_uuid,
        target_host_uuid: *target_host_uuid,
        success,
    };
    post_volume_action(
        ryokan_endpoint,
        token,
        internal_api_key,
        volume_uuid,
        "migration/finish",
        &body,
        insecure_client,
    )
    .await
}
