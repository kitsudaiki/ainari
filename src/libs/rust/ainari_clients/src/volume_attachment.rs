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
//! detaches the volumes of its virtual_machines.

use serde::Serialize;
use uuid::Uuid;

use ainari_api_structs::volume_structs::*;
use ainari_common::config as ainari_config;
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use crate::{handle_response, prepare_client};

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
