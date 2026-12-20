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

//! Steps of the migration of a virtual_machine, whose root-disk is a volume.
//!
//! The volume is not transferred, because the target opens the same volume in the storage-backend.
//! Ryokan stores the target as `migration_host_uuid` during the migration, so the volume never
//! becomes `AVAILABLE` and can't be attached by another virtual_machine in between.

use uuid::Uuid;

use ainari_api_structs::volume_structs::VolumeInternalResp;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::secret::get_secret_payload;
use ainari_clients::volume_attachment::{
    finish_volume_migration, get_volume_internal, start_volume_migration,
};
use ainari_common::error::AinariError;

use crate::config;
use crate::core::volume;
use crate::hanami_interaction::host_uuid;

/// Reads a volume from ryokan.
///
/// # Arguments
/// * `volume_uuid` - Unique identifier of the volume
/// * `token` - Token of the migration
///
/// # Returns
/// * `Ok(Some(VolumeInternalResp))` with the volume
/// * `Ok(None)` if the volume doesn't exist anymore
/// * `Err(AinariError)` if ryokan couldn't be asked
async fn get_volume(
    volume_uuid: &Uuid,
    token: &str,
) -> Result<Option<VolumeInternalResp>, AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    match get_volume_internal(
        &endpoints.ryokan,
        token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    {
        Ok(volume) => Ok(Some(volume)),
        Err(AinariError::NotFound(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Closes the volume of a virtual_machine on this host, so the target of its migration can open
/// it. A volume, which is not open, is no error.
///
/// # Arguments
/// * `volume_uuid` - Unique identifier of the volume
/// * `token` - Token of the migration
///
/// # Returns
/// * `Ok(())` if the volume is closed on this host
/// * `Err(AinariError)` if it could not be closed
pub async fn close_local_volume(volume_uuid: &Uuid, token: &str) -> Result<(), AinariError> {
    match get_volume(volume_uuid, token).await? {
        Some(volume) => volume::close_volume(&volume.host_uuid, &volume.backend_id).await,
        None => Ok(()),
    }
}

/// Opens the volume of a migrated virtual_machine on this host, which is the target of the
/// migration.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `volume_uuid` - Unique identifier of the volume
/// * `token` - Token of the migration
///
/// # Returns
/// * `Ok(String)` with the path of the device of the opened volume
/// * `Err(AinariError)` if ryokan rejected the migration or the volume could not be opened
pub async fn open_migrated_volume(
    vm_uuid: &Uuid,
    volume_uuid: &Uuid,
    token: &str,
) -> Result<String, AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    let attachment = start_volume_migration(
        &endpoints.ryokan,
        token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        vm_uuid,
        &host_uuid()?,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    // the key is only kept in memory and given to the neko over stdin
    let key = get_secret_payload(
        &endpoints.omamori,
        &token.to_string(),
        &attachment.volume.secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    Ok(volume::open_volume(&attachment, &key).await?.device_path)
}

/// Confirms in ryokan, that the migrated virtual_machine runs on this host, which is the only
/// host with the volume afterwards.
///
/// The response of a confirmation can get lost, so a failed confirmation is checked by the host
/// of the volume in ryokan.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `volume_uuid` - Unique identifier of the volume
/// * `token` - Token of the migration
///
/// # Returns
/// * `Ok(())` if the volume belongs to this host
/// * `Err(AinariError)` if the migration could not be confirmed
pub async fn confirm_volume_migration(
    vm_uuid: &Uuid,
    volume_uuid: &Uuid,
    token: &str,
) -> Result<(), AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    let this_host = host_uuid()?;
    let Err(e) = finish_volume_migration(
        &endpoints.ryokan,
        token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        vm_uuid,
        &this_host,
        true,
        config::CONFIG.skip_tls_verification,
    )
    .await
    else {
        return Ok(());
    };

    match get_volume(volume_uuid, token).await? {
        Some(volume) if is_moved_to(&volume, vm_uuid, &this_host) => Ok(()),
        _ => Err(e),
    }
}

/// Removes the volume of a migrated virtual_machine from this host.
///
/// On the target after a failed migration, the volume is closed and the migration is aborted in
/// ryokan, so the volume stays on the source. On the source after a successful migration, the
/// volume belongs to the target and was already closed by the preparation, so it is not touched:
/// closing it again would hit the mapping of the target, if both share the kernel, like in the
/// local docker-compose setup.
///
/// # Arguments
/// * `vm_uuid` - Unique identifier of the virtual_machine
/// * `volume_uuid` - Unique identifier of the volume
/// * `token` - Token of the migration
///
/// # Returns
/// * `Ok(())` if the volume is not used by this host anymore
/// * `Err(AinariError)` if it could not be closed or the migration not be aborted
pub async fn release_migrated_volume(
    vm_uuid: &Uuid,
    volume_uuid: &Uuid,
    token: &str,
) -> Result<(), AinariError> {
    let Some(volume) = get_volume(volume_uuid, token).await? else {
        return Ok(());
    };
    let this_host = host_uuid()?;
    if !is_migrated_to(&volume, vm_uuid, &this_host) {
        if volume.attached_host_uuid == Some(this_host) {
            volume::close_volume(&volume.host_uuid, &volume.backend_id).await?;
        }
        return Ok(());
    }

    // the process of this host was already stopped. A host, which shares its kernel with the
    // source, like the docker-compose setup, can't close the mapping, which the virtual_machine
    // of a failed live migration still uses on the source.
    if let Err(e) = volume::close_volume(&volume.host_uuid, &volume.backend_id).await {
        log::warn!("Failed to close volume {volume_uuid} of the failed migration: {e}");
    }
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    finish_volume_migration(
        &endpoints.ryokan,
        token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        vm_uuid,
        &this_host,
        false,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map(|_| ())
}

/// Checks, if a volume is migrated to a host right now.
///
/// # Arguments
/// * `volume` - The volume from ryokan
/// * `vm_uuid` - The migrated virtual_machine
/// * `target` - The host
///
/// # Returns
/// True, if the host is the target of the running migration of the virtual_machine.
fn is_migrated_to(volume: &VolumeInternalResp, vm_uuid: &Uuid, target: &Uuid) -> bool {
    volume.attached_vm_uuid == Some(*vm_uuid) && volume.migration_host_uuid == Some(*target)
}

/// Checks, if the migration of a volume to a host is finished.
///
/// # Arguments
/// * `volume` - The volume from ryokan
/// * `vm_uuid` - The migrated virtual_machine
/// * `target` - The host
///
/// # Returns
/// True, if the volume belongs to the host and no migration runs anymore.
fn is_moved_to(volume: &VolumeInternalResp, vm_uuid: &Uuid, target: &Uuid) -> bool {
    volume.attached_vm_uuid == Some(*vm_uuid)
        && volume.attached_host_uuid == Some(*target)
        && volume.migration_host_uuid.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_api_structs::storage_structs::StorageBackendType;
    use ainari_api_structs::volume_structs::VolumeStatus;

    fn volume(vm_uuid: Uuid, source: Uuid) -> VolumeInternalResp {
        VolumeInternalResp {
            uuid: Uuid::new_v4(),
            backend_id: Uuid::new_v4(),
            name: "volume".to_string(),
            host_uuid: Uuid::new_v4(),
            backend_type: StorageBackendType::Local,
            size: 10,
            volume_status: VolumeStatus::InUse,
            is_initialized: true,
            is_snapshot: false,
            secret_uuid: Uuid::new_v4(),
            attached_vm_uuid: Some(vm_uuid),
            attached_host_uuid: Some(source),
            migration_host_uuid: None,
            restore_backend_id: None,
            restore_host_uuid: None,
            project_id: "project".to_string(),
        }
    }

    #[test]
    fn test_migration_states() {
        let vm_uuid = Uuid::new_v4();
        let source = Uuid::new_v4();
        let target = Uuid::new_v4();
        let mut volume = volume(vm_uuid, source);
        assert!(!is_migrated_to(&volume, &vm_uuid, &target));
        assert!(!is_moved_to(&volume, &vm_uuid, &target));

        // during the migration the target can still abort it
        volume.migration_host_uuid = Some(target);
        assert!(is_migrated_to(&volume, &vm_uuid, &target));
        assert!(!is_migrated_to(&volume, &Uuid::new_v4(), &target));
        assert!(!is_moved_to(&volume, &vm_uuid, &target));

        // after the migration the volume belongs to the target
        volume.migration_host_uuid = None;
        volume.attached_host_uuid = Some(target);
        assert!(!is_migrated_to(&volume, &vm_uuid, &target));
        assert!(is_moved_to(&volume, &vm_uuid, &target));
        assert!(!is_moved_to(&volume, &vm_uuid, &source));
    }
}
