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

use std::fs;
use std::time::Duration;

use cloud_hypervisor_client::apis::DefaultApi;
use cloud_hypervisor_client::models::VmState;
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::image_structs::ImageInternalResp;
use ainari_api_structs::storage_structs::VolumeState;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::{VolumeInternalResp, VolumeRestoreCopy, VolumeStatus};
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::get_image;
use ainari_clients::secret::get_secret_payload;
use ainari_clients::storage;
use ainari_clients::volume_attachment::{
    finish_volume_restore, get_volume_internal, restore_volume,
};
use ainari_common::config::Endpoints;
use ainari_common::error::AinariError;
use ainari_common::functions::create_directory;
use ainari_common::secret::Secret;
use ainari_files::file_encryption::decrypt_file;

use super::create_ch_virtual_machine::spawn_vmm_with_vm;
use super::delete_ch_virtual_machine::stop_vmm;
use super::{
    connect_to_vmm, mark_error_on_failure, set_vm_state, snapshot_temp_directory, vm_socket_path,
    vmm_exited,
};
use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::core::processing::tasks::RestoreSource;
use crate::core::volume;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::{VirtualMachineEntry, VirtualMachineState};

/// Interval, in which the state of the copy of a snapshot-volume is requested from ryokan
const COPY_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Resets the root-disk of an existing cloud-hypervisor virtual_machine to the state of a snapshot
///
/// A local root-disk is replaced by a snapshot-image, a volume is switched to the copy of a
/// snapshot-volume.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine to reset
/// * `source` - The snapshot, which is restored
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the root-disk was replaced by the snapshot
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn restore_ch_virtual_machine(
    uuid: &Uuid,
    source: &RestoreSource,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    match source {
        RestoreSource::Image { image_uuid } => {
            restore_snapshot_image(uuid, image_uuid, context, session).await
        }
        RestoreSource::Volume { volume_uuid } => {
            restore_snapshot_volume(uuid, volume_uuid, context, session).await
        }
    }
}

/// Resets the local root-disk of an existing cloud-hypervisor virtual_machine to the state of a
/// snapshot-image
///
/// Only images, which are marked as snapshot, are accepted. A running virtual_machine is shut down
/// first and marked as restoring. Then the image is downloaded from the onsen into the
/// temp-directory, decrypted with its secret from omamori and converted into a new raw-disk, which
/// replaces the root-disk. At the end the virtual_machine is booted and marked as running, also if
/// the restore failed, so it doesn't stay down. If the boot fails, it is marked as error. In case
/// of a failure the old root-disk is kept, because it is only replaced after the new disk was
/// completely written.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine to reset
/// * `image_uuid` - Unique identifier of the image, which is a snapshot, to restore
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the root-disk was replaced by the snapshot
/// * `Err(AinariError)` with an appropriate error on failure
async fn restore_snapshot_image(
    uuid: &Uuid,
    image_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let virtual_machine_data = virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;
    let root_disk_path = virtual_machine_data.root_disk_path.ok_or_else(|| {
        AinariError::InvalidInput(format!(
            "VM {uuid} has no root-disk, which can be restored."
        ))
    })?;

    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;

    // get storage-location and secret of the image, before the virtual_machine is stopped, so an
    // invalid image doesn't stop it at all
    let image_resp = get_image(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        image_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    if !image_resp.is_snapshot {
        return Err(AinariError::InvalidInput(format!(
            "Image {image_uuid} is not a snapshot and can not be restored."
        )));
    }

    let secret = get_secret_payload(
        &endpoints.omamori,
        &session.token(context).await?,
        &image_resp.secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    log::info!("Start restore of snapshot-image {image_uuid} into VM {uuid}");

    // the cloud-hypervisor process is required to boot the virtual_machine after the restore
    let (client, state) = match connect_to_vmm(uuid, context).await {
        Ok(vmm) => vmm,
        Err(e) => return mark_error_on_failure(uuid, context, Err(e)),
    };

    // a failed shutdown doesn't change the state, because the virtual_machine still runs then
    if matches!(state, VmState::Running | VmState::Paused) {
        client
            .shutdown_vm()
            .await
            .map_err(|e| AinariError::internal(format!("Shutdown VM {uuid} failed: {e:?}")))?;
    }
    // the virtual_machine is already shut down, so a failure here must not skip its boot below
    if let Err(e) = set_vm_state(uuid, VirtualMachineState::Restoring, context) {
        log::error!("Failed to mark VM {uuid} as restoring: {e}");
    }

    let restore_result = replace_root_disk(
        image_uuid,
        &image_resp,
        &secret,
        &root_disk_path,
        &session.token(context).await?,
    )
    .await;

    // the cloud-hypervisor process keeps the configuration of the virtual_machine while it is
    // shut down and opens the disk again at boot, so the virtual_machine starts with the new disk
    let boot_result = client
        .boot_vm()
        .await
        .map_err(|e| AinariError::internal(format!("Boot VM {uuid} failed: {e:?}")));
    mark_error_on_failure(uuid, context, boot_result)?;
    set_vm_state(uuid, VirtualMachineState::Running, context)?;
    restore_result?;

    log::info!("Snapshot-image {image_uuid} restored into VM {uuid}");

    Ok(())
}

/// Resets the volume of an existing cloud-hypervisor virtual_machine to the state of a
/// snapshot-volume
///
/// The content of the snapshot is not copied into the volume. Instead ryokan copies the snapshot
/// within its onsen-host, while the virtual_machine still runs, so a rejected restore doesn't
/// touch the virtual_machine at all. Afterwards the virtual_machine is shut down, the copy is
/// opened next to the old content, and the virtual_machine is booted with the copy in a new
/// cloud-hypervisor process. Only after a successful boot, ryokan switches the volume to the copy
/// and removes the old content. On every failure before, the copy is closed and removed again and
/// the virtual_machine is booted with its old content, which was never changed.
///
/// The old content stays open, until the switch is confirmed, and the root-disk in the database is
/// changed together with the confirmation. So a restore, which was interrupted by a restart of
/// sakura, is finished by the next task of the virtual_machine without any key.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine to reset
/// * `snapshot_uuid` - Unique identifier of the snapshot-volume to restore
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the volume was switched to the copy of the snapshot
/// * `Err(AinariError)` with an appropriate error on failure
async fn restore_snapshot_volume(
    uuid: &Uuid,
    snapshot_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;

    // a restore, which was interrupted before, is finished first
    finish_interrupted_restore(uuid, context, session).await?;
    let virtual_machine_data = get_vm(uuid, context)?;
    let (Some(volume_uuid), Some(old_root_disk_path)) = (
        virtual_machine_data.volume_uuid,
        virtual_machine_data.root_disk_path.clone(),
    ) else {
        return Err(AinariError::InvalidInput(format!(
            "VM {uuid} has no volume, which can be restored."
        )));
    };

    // the old location is read before, because ryokan only knows the new one after the switch
    let old_volume = get_volume_internal(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        &volume_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    log::info!("Start restore of snapshot-volume {snapshot_uuid} into VM {uuid}");
    let copy = match wait_for_copy(
        &endpoints,
        &volume_uuid,
        uuid,
        snapshot_uuid,
        context,
        session,
    )
    .await
    {
        Ok(copy) => copy,
        Err(e) => {
            abort_volume_restore(&endpoints, &volume_uuid, uuid, context, session).await;
            return Err(e);
        }
    };

    // the virtual_machine is only shut down now, so it runs during the copy
    if !vmm_exited(uuid) {
        stop_vmm(uuid, &vm_socket_path(uuid)).await?;
    }
    if let Err(e) = set_vm_state(uuid, VirtualMachineState::Restoring, context) {
        log::error!("Failed to mark VM {uuid} as restoring: {e}");
    }

    let copy_path = volume::mapper_path(&copy.backend_id);
    let switched = async {
        boot_with_copy(&endpoints, &virtual_machine_data, &copy, context, session).await?;
        // the root-disk is changed before the confirmation, so an interrupted restore is still
        // RESTORING in ryokan, which brings the old root-disk back
        set_root_disk(&virtual_machine_data, &copy_path, context)?;
        confirm_switch(&endpoints, &volume_uuid, uuid, &copy, context, session).await
    }
    .await;

    if let Err(e) = switched {
        log::error!("Restore of snapshot-volume {snapshot_uuid} into VM {uuid} failed: {e}");
        rollback_volume_restore(
            &endpoints,
            &virtual_machine_data,
            &old_root_disk_path,
            &copy,
            context,
            session,
        )
        .await;
        return Err(e);
    }

    // the old content is not used anymore and is removed by ryokan. The NFS-client keeps the
    // removed file, until its loop-device is closed here.
    if let Err(e) = volume::close_volume(&old_volume.host_uuid, &old_volume.backend_id).await {
        log::error!("Failed to close the old content of volume {volume_uuid}: {e}");
    }
    set_vm_state(uuid, VirtualMachineState::Running, context)?;

    log::info!("Snapshot-volume {snapshot_uuid} restored into VM {uuid}");
    Ok(())
}

/// Starts the restore in ryokan and waits, until the copy of the snapshot is ready.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `volume_uuid` - The volume of the virtual_machine
/// * `vm_uuid` - The virtual_machine
/// * `snapshot_uuid` - The snapshot-volume, which is restored
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(VolumeRestoreCopy)` with the copy, as soon as it is ready
/// * `Err(AinariError)` if the restore was rejected or the copy failed
async fn wait_for_copy(
    endpoints: &Endpoints,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    snapshot_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<VolumeRestoreCopy, AinariError> {
    loop {
        let state = restore_volume(
            &endpoints.ryokan,
            &session.token(context).await?,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            vm_uuid,
            snapshot_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await?;
        match (state.state, state.copy) {
            (VolumeState::Ready, Some(copy)) => return Ok(copy),
            (VolumeState::Copying, _) => tokio::time::sleep(COPY_POLL_INTERVAL).await,
            (state, _) => {
                return Err(AinariError::internal(format!(
                    "Copy of snapshot-volume {snapshot_uuid} for volume {volume_uuid} is {state:?}"
                )));
            }
        }
    }
}

/// Opens the copy of the snapshot and boots the virtual_machine with it in a new
/// cloud-hypervisor process.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `virtual_machine_data` - Database-entry of the virtual_machine
/// * `copy` - The copy of the snapshot
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the virtual_machine runs with the copy
/// * `Err(AinariError)` with an appropriate error on failure
async fn boot_with_copy(
    endpoints: &Endpoints,
    virtual_machine_data: &VirtualMachineEntry,
    copy: &VolumeRestoreCopy,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let uuid = &virtual_machine_data.uuid;
    // the key is only kept in memory and given to the neko over stdin
    let key = get_secret_payload(
        &endpoints.omamori,
        &session.token(context).await?,
        &copy.secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    // the snapshot was formatted at its creation, so the copy is never formatted again
    let opened = volume::open_object(
        &copy.connection,
        &copy.host_uuid,
        &copy.backend_id,
        true,
        &key,
    )
    .await?;

    let (client, _) = spawn_vmm_with_vm(
        uuid,
        virtual_machine_data,
        &opened.device_path,
        &virtual_machine_data.seed_path,
    )
    .await?;
    client
        .boot_vm()
        .await
        .map_err(|e| AinariError::internal(format!("Boot VM {uuid} failed: {e:?}")))
}

/// Confirms the switch to the copy in ryokan.
///
/// The response of a confirmation can get lost, so a failed confirmation is checked by the
/// location of the volume in ryokan.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `volume_uuid` - The volume of the virtual_machine
/// * `vm_uuid` - The virtual_machine
/// * `copy` - The copy of the snapshot
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the volume is switched to the copy
/// * `Err(AinariError)` if it is not switched
async fn confirm_switch(
    endpoints: &Endpoints,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    copy: &VolumeRestoreCopy,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let token = session.token(context).await?;
    let Err(e) = finish_volume_restore(
        &endpoints.ryokan,
        &token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        vm_uuid,
        true,
        config::CONFIG.skip_tls_verification,
    )
    .await
    else {
        return Ok(());
    };

    let volume = get_volume_internal(
        &endpoints.ryokan,
        &token,
        &config::INTERNAL_API_KEY,
        volume_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    if volume.backend_id == copy.backend_id {
        return Ok(());
    }
    Err(e)
}

/// Brings a virtual_machine back to its old content after a failed restore and removes the copy.
///
/// This is used for cleanup, so failures are only logged: the restore already has its own error.
/// A virtual_machine, which can't be booted again, is marked as error.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `virtual_machine_data` - Database-entry of the virtual_machine before the restore
/// * `old_root_disk_path` - Path of the LUKS-mapping of the old content, which is still open
/// * `copy` - The copy of the snapshot
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
async fn rollback_volume_restore(
    endpoints: &Endpoints,
    virtual_machine_data: &VirtualMachineEntry,
    old_root_disk_path: &str,
    copy: &VolumeRestoreCopy,
    context: &UserContext,
    session: &TaskSession,
) {
    let uuid = &virtual_machine_data.uuid;
    if !vmm_exited(uuid)
        && let Err(e) = stop_vmm(uuid, &vm_socket_path(uuid)).await
    {
        log::error!("Failed to stop VM {uuid} with the copy of the snapshot: {e}");
    }
    if let Err(e) = volume::close_volume(&copy.host_uuid, &copy.backend_id).await {
        log::error!("Failed to close the copy of the snapshot of VM {uuid}: {e}");
    }
    if let Err(e) = set_root_disk(virtual_machine_data, old_root_disk_path, context) {
        log::error!("Failed to set the old root-disk of VM {uuid}: {e}");
    }

    let booted = async {
        let (client, _) = spawn_vmm_with_vm(
            uuid,
            virtual_machine_data,
            old_root_disk_path,
            &virtual_machine_data.seed_path,
        )
        .await?;
        client
            .boot_vm()
            .await
            .map_err(|e| AinariError::internal(format!("Boot VM {uuid} failed: {e:?}")))?;
        set_vm_state(uuid, VirtualMachineState::Running, context)
    }
    .await;
    if let Err(e) = mark_error_on_failure(uuid, context, booted) {
        log::error!("Failed to boot VM {uuid} with its old content again: {e}");
    }

    if let Some(volume_uuid) = &virtual_machine_data.volume_uuid {
        abort_volume_restore(endpoints, volume_uuid, uuid, context, session).await;
    }
}

/// Aborts the restore of a volume in ryokan, which removes the copy of the snapshot. A failure is
/// only logged, the restore is aborted again by the next task of the virtual_machine.
///
/// # Arguments
/// * `endpoints` - Endpoints of the other components
/// * `volume_uuid` - The volume of the virtual_machine
/// * `vm_uuid` - The virtual_machine
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
async fn abort_volume_restore(
    endpoints: &Endpoints,
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) {
    let result = async {
        finish_volume_restore(
            &endpoints.ryokan,
            &session.token(context).await?,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            vm_uuid,
            false,
            config::CONFIG.skip_tls_verification,
        )
        .await
    }
    .await;
    if let Err(e) = result {
        log::error!("Failed to abort the restore of volume {volume_uuid}: {e}");
    }
}

/// Finishes a restore of the volume of a virtual_machine, which was interrupted, like by a
/// restart of sakura.
///
/// A restore, which is still `RESTORING` in ryokan, was never confirmed, so the virtual_machine
/// keeps its old content: the copy is closed, the root-disk is set back to the old content and
/// the restore is aborted in ryokan. The cloud-hypervisor process, which could still use the
/// copy, is stopped before. A virtual_machine without such a restore is not touched.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if no restore of the virtual_machine is interrupted anymore
/// * `Err(AinariError)` if the restore could not be finished
pub(super) async fn finish_interrupted_restore(
    uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let virtual_machine_data = get_vm(uuid, context)?;
    let Some(volume_uuid) = virtual_machine_data.volume_uuid else {
        return Ok(());
    };
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    let token = session.token(context).await?;
    let volume = match get_volume_internal(
        &endpoints.ryokan,
        &token,
        &config::INTERNAL_API_KEY,
        &volume_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    {
        Ok(volume) => volume,
        Err(AinariError::NotFound(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    if !is_interrupted_restore(&volume, uuid) {
        return Ok(());
    }

    log::warn!("Restore of volume {volume_uuid} of VM {uuid} was interrupted, so it is aborted");
    if !vmm_exited(uuid) {
        stop_vmm(uuid, &vm_socket_path(uuid)).await?;
    }
    if let (Some(copy_host), Some(copy_backend)) =
        (volume.restore_host_uuid, volume.restore_backend_id)
    {
        volume::close_volume(&copy_host, &copy_backend).await?;
    }
    set_root_disk(
        &virtual_machine_data,
        &volume::mapper_path(&volume.backend_id),
        context,
    )?;
    finish_volume_restore(
        &endpoints.ryokan,
        &token,
        &config::INTERNAL_API_KEY,
        &volume_uuid,
        uuid,
        false,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    Ok(())
}

/// Checks, if a volume is restored for a virtual_machine.
///
/// # Arguments
/// * `volume` - The volume from ryokan
/// * `vm_uuid` - The virtual_machine
///
/// # Returns
/// True, if the volume is `RESTORING` for the virtual_machine.
fn is_interrupted_restore(volume: &VolumeInternalResp, vm_uuid: &Uuid) -> bool {
    volume.volume_status == VolumeStatus::Restoring && volume.attached_vm_uuid == Some(*vm_uuid)
}

/// Reads a virtual_machine from the database.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// The virtual_machine, or the error of the database.
fn get_vm(uuid: &Uuid, context: &UserContext) -> Result<VirtualMachineEntry, AinariError> {
    virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))
}

/// Stores a new root-disk of a virtual_machine, which keeps all its other values.
///
/// # Arguments
/// * `virtual_machine_data` - Database-entry of the virtual_machine
/// * `root_disk_path` - Path of the new root-disk
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` if the root-disk was stored
/// * `Err(AinariError)` if the database failed
fn set_root_disk(
    virtual_machine_data: &VirtualMachineEntry,
    root_disk_path: &str,
    context: &UserContext,
) -> Result<(), AinariError> {
    let uuid = &virtual_machine_data.uuid;
    virtual_machine_table::update_virtual_machine(
        uuid,
        &virtual_machine_data.image_uuid,
        &virtual_machine_data.public_key_uuid,
        &virtual_machine_data.seed_path,
        Some(root_disk_path.to_string()),
        context,
    )
    .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))
}

/// Replaces the root-disk of a stopped virtual_machine by the content of a snapshot
///
/// The snapshot is downloaded, decrypted and converted into a new raw-disk next to the
/// root-disk, which replaces the root-disk by a rename at the end.
///
/// # Arguments
/// * `image_uuid` - Unique identifier of the image to restore
/// * `image_resp` - Storage-location of the image from ryokan
/// * `secret` - Secret to decrypt the snapshot
/// * `root_disk_path` - Path of the root-disk, which is replaced
/// * `token` - Token of the user, on whose behalf the snapshot is downloaded from onsen
///
/// # Returns
/// * `Ok(())` if the root-disk was replaced
/// * `Err(AinariError)` with an appropriate error on failure
async fn replace_root_disk(
    image_uuid: &Uuid,
    image_resp: &ImageInternalResp,
    secret: &Secret,
    root_disk_path: &str,
    token: &str,
) -> Result<(), AinariError> {
    // the same snapshot can be restored into multiple virtual_machines at the same time, so each
    // restore gets its own temp-directory
    let temp_dir = snapshot_temp_directory(&Uuid::new_v4());
    create_directory(&temp_dir).await?;
    let local_file_path = format!("{temp_dir}/{image_uuid}");
    let local_encrypted_file_path = format!("{local_file_path}_encrypted");

    // the new disk is placed next to the root-disk, so it can replace the root-disk by a rename
    let new_root_disk_path = format!("{root_disk_path}.restore");

    let result = async {
        storage::download_file(
            &image_resp.onsen_address,
            token,
            &config::INTERNAL_API_KEY,
            &image_resp.file_path,
            &local_encrypted_file_path,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| {
            AinariError::internal(format!("Failed to download snapshot-file from onsen: {e}"))
        })?;
        decrypt_file(&local_encrypted_file_path, &local_file_path, secret).await?;
        super::run_command(
            "qemu-img",
            &[
                "convert",
                "-f",
                "qcow2",
                "-O",
                "raw",
                &local_file_path,
                &new_root_disk_path,
            ],
        )?;
        rename_disk(&new_root_disk_path, root_disk_path)
    }
    .await;

    // the temporary files are not required anymore, even if the restore failed
    let _ = std::fs::remove_dir_all(&temp_dir).map_err(|e| {
        log::error!("Failed to delete temp-dir {temp_dir} from disk with error {e}.");
    });
    if result.is_err() {
        let _ = fs::remove_file(&new_root_disk_path);
    }

    result
}

/// Moves a disk to a new path and overwrites the file, which is already there
///
/// # Arguments
/// * `source_path` - Current path of the disk
/// * `target_path` - New path of the disk
///
/// # Returns
/// * `Ok(())` if the disk was moved
/// * `Err(AinariError)` if the disk could not be moved
fn rename_disk(source_path: &str, target_path: &str) -> Result<(), AinariError> {
    fs::rename(source_path, target_path).map_err(|e| {
        AinariError::internal(format!(
            "Failed to move disk {source_path} to {target_path}: {e}"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_api_structs::storage_structs::StorageBackendType;

    #[test]
    fn test_is_interrupted_restore() {
        let vm_uuid = Uuid::new_v4();
        let mut volume = VolumeInternalResp {
            uuid: Uuid::new_v4(),
            backend_id: Uuid::new_v4(),
            name: "volume".to_string(),
            host_uuid: Uuid::new_v4(),
            backend_type: StorageBackendType::Local,
            size: 10,
            volume_status: VolumeStatus::Restoring,
            is_initialized: true,
            is_snapshot: false,
            secret_uuid: Uuid::new_v4(),
            attached_vm_uuid: Some(vm_uuid),
            attached_host_uuid: None,
            migration_host_uuid: None,
            restore_backend_id: Some(Uuid::new_v4()),
            restore_host_uuid: Some(Uuid::new_v4()),
            project_id: "project".to_string(),
        };
        assert!(is_interrupted_restore(&volume, &vm_uuid));
        assert!(!is_interrupted_restore(&volume, &Uuid::new_v4()));

        // the object of a finished restore is no interrupted restore
        volume.volume_status = VolumeStatus::InUse;
        assert!(!is_interrupted_restore(&volume, &vm_uuid));
    }
}
