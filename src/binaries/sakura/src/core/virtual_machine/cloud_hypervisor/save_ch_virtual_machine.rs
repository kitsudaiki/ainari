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

use std::os::unix::fs::FileTypeExt;
use std::path::Path;

use cloud_hypervisor_client::apis::DefaultApi;
use cloud_hypervisor_client::models::VmState;
use cloud_hypervisor_client::socket_based_api_client;
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::image_structs::ImageStatus;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::VolumeStatus;
use ainari_clients::backup::prepare_backup_disk;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::{get_image, update_image_status};
use ainari_clients::secret::get_secret_payload;
use ainari_clients::storage;
use ainari_clients::volume_attachment::{
    attach_volume, confirm_volume_attached, detach_volume, set_snapshot_volume_status,
};
use ainari_common::error::AinariError;
use ainari_common::functions::create_directory;
use ainari_files::file_encryption::encrypt_file;
use ainari_files::file_info::{FileInfo, get_disk_image_info};

use super::{snapshot_temp_directory, vm_socket_path};
use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::core::volume;
use crate::database::virtual_machine_table;
use crate::hanami_interaction::host_uuid;

/// Saves the root-disk of a cloud-hypervisor virtual_machine as encrypted file.
///
/// The root-disk is copied into a qcow2-image in the temp-directory, while the virtual_machine is
/// paused, so the disk doesn't change during the copy. Afterwards the image is encrypted with the
/// given secret and handed over to `upload`, which stores it, for example as snapshot-image in an
/// onsen or as disk within a backup. The temp-directory is removed again afterwards, also if a
/// step failed.
///
/// The copy is only crash-consistent: pausing doesn't flush the page-cache of the guest, so
/// data, which the guest didn't write to the disk yet, is missing in the copy (e.g. empty
/// files, which were created shortly before). A clean shutdown or a guest-agent would avoid this,
/// but it was decided to keep the virtual_machine running and to tell the user to run `sync`
/// inside the virtual_machine before the snapshot instead. A backup can shut the virtual_machine
/// down before instead.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `temp_name` - Unique name of the temp-directory, like the UUID of the new snapshot
/// * `secret_uuid` - Unique identifier of the secret, which is used to encrypt the root-disk
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
/// * `upload` - Stores the encrypted file, gets its local path and the type and size of the
///   unencrypted file
///
/// # Returns
/// * `Ok(())` if the root-disk was saved
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn save_ch_virtual_machine<F>(
    uuid: &Uuid,
    temp_name: &Uuid,
    secret_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
    upload: F,
) -> Result<(), AinariError>
where
    F: AsyncFnOnce(&str, &FileInfo) -> Result<(), AinariError>,
{
    let virtual_machine_data = virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;
    let root_disk_path = virtual_machine_data.root_disk_path.ok_or_else(|| {
        AinariError::InvalidInput(format!("VM {uuid} has no root-disk, which can be saved."))
    })?;

    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
    let secret = get_secret_payload(
        &endpoints.omamori,
        &session.token(context).await?,
        secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    let temp_dir = snapshot_temp_directory(temp_name);
    create_directory(&temp_dir).await?;
    let local_file_path = format!("{temp_dir}/{temp_name}");
    let local_encrypted_file_path = format!("{local_file_path}_encrypted");

    let result = async {
        // qcow2 skips the unused parts of the raw-disk, so the snapshot is much smaller. It is not
        // compressed, because this would keep the virtual_machine paused for much longer.
        copy_root_disk(
            uuid,
            &root_disk_path,
            &local_file_path,
            CopyTarget::Qcow2File,
        )
        .await?;

        // the type and size can only be measured on the unencrypted file
        let file_info = get_disk_image_info(&local_file_path).await?;
        encrypt_file(&local_file_path, &local_encrypted_file_path, &secret).await?;

        upload(&local_encrypted_file_path, &file_info).await
    }
    .await;

    // the temporary files are not required anymore, even if the saving failed
    let _ = std::fs::remove_dir_all(&temp_dir).map_err(|e| {
        log::error!("Failed to delete temp-dir {temp_dir} from disk with error {e}.");
    });

    result
}

/// Saves the root-disk of a virtual_machine as snapshot-image.
///
/// The snapshot must already be registered in ryokan as image, which is marked as snapshot.
/// Ryokan also generated the secret for it in omamori, if the user didn't provide an existing
/// one. The image is registered with the status `ENCRYPTING`, which is changed to `UPLOADING`
/// before the encrypted file is uploaded into the onsen, which was selected by ryokan, and to
/// `READY` at the end.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `image_uuid` - Unique identifier of the image, which was registered in ryokan as snapshot
/// * `secret_uuid` - Unique identifier of the secret, which is used to encrypt the snapshot
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the snapshot was uploaded
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn save_snapshot_image(
    uuid: &Uuid,
    image_uuid: &Uuid,
    secret_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;

    // get storage-location of the image, which was prepared by ryokan
    let image_resp = get_image(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        image_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    log::info!("Start snapshot-image {image_uuid} of VM {uuid}");
    save_ch_virtual_machine(
        uuid,
        image_uuid,
        secret_uuid,
        context,
        session,
        async |local_path: &str, file_info: &FileInfo| {
            update_image_status(
                &endpoints.ryokan,
                &session.token(context).await?,
                &config::INTERNAL_API_KEY,
                image_uuid,
                ImageStatus::Uploading,
                Some((&file_info.file_type, file_info.file_size)),
                config::CONFIG.skip_tls_verification,
            )
            .await?;

            storage::upload_file(
                &image_resp.onsen_address,
                &session.token(context).await?,
                &config::INTERNAL_API_KEY,
                &image_resp.file_path,
                local_path,
                config::CONFIG.skip_tls_verification,
            )
            .await
            .map_err(|e| {
                AinariError::internal(format!("Failed to upload snapshot-file to onsen: {e}"))
            })?;

            // only now the snapshot is complete and can be restored
            update_image_status(
                &endpoints.ryokan,
                &session.token(context).await?,
                &config::INTERNAL_API_KEY,
                image_uuid,
                ImageStatus::Ready,
                None,
                config::CONFIG.skip_tls_verification,
            )
            .await
            .map(|_| ())
        },
    )
    .await?;

    log::info!("Snapshot-image {image_uuid} of VM {uuid} uploaded");
    Ok(())
}

/// Saves the root-disk of a virtual_machine, which is a volume, as snapshot-volume.
///
/// The snapshot must already be registered in ryokan as snapshot-volume, which is `CREATING`. It
/// is attached as target of the copy, formatted with its own secret and opened on this host. The
/// content of the volume of the virtual_machine is copied from its LUKS-mapping into the one of
/// the snapshot, so the plain data only exists on this host and both stay encrypted in the
/// storage. The snapshot is closed and detached again, also if the copy failed, and only marked
/// as `AVAILABLE`, when it is complete.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `snapshot_uuid` - Unique identifier of the snapshot-volume, which was registered in ryokan
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the snapshot is complete
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn save_snapshot_volume(
    uuid: &Uuid,
    snapshot_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let virtual_machine_data = virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;
    let root_disk_path = virtual_machine_data.root_disk_path.ok_or_else(|| {
        AinariError::InvalidInput(format!("VM {uuid} has no root-disk, which can be saved."))
    })?;
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;

    log::info!("Start snapshot-volume {snapshot_uuid} of VM {uuid}");
    let attachment = attach_volume(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        snapshot_uuid,
        uuid,
        &host_uuid()?,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    let snapshot = &attachment.volume;

    let result = async {
        // the key is only kept in memory and given to the neko over stdin
        let key = get_secret_payload(
            &endpoints.omamori,
            &session.token(context).await?,
            &snapshot.secret_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await?;
        let opened = volume::open_volume(&attachment, &key).await?;
        confirm_volume_attached(
            &endpoints.ryokan,
            &session.token(context).await?,
            &config::INTERNAL_API_KEY,
            snapshot_uuid,
            uuid,
            true,
            config::CONFIG.skip_tls_verification,
        )
        .await?;

        copy_root_disk(
            uuid,
            &root_disk_path,
            &opened.device_path,
            CopyTarget::Device,
        )
        .await
    }
    .await;

    // the snapshot is never used by this host again
    let closed = volume::close_volume(&snapshot.host_uuid, &snapshot.backend_id).await;
    result?;
    closed?;

    detach_volume(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        snapshot_uuid,
        uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;
    // only now the snapshot is complete and can be restored
    set_snapshot_volume_status(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        snapshot_uuid,
        VolumeStatus::Available,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    log::info!("Snapshot-volume {snapshot_uuid} of VM {uuid} created");
    Ok(())
}

/// Saves the root-disk of a virtual_machine as disk within a backup.
///
/// The disk is no image, so it is not registered in ryokan. Ryokan only provides the location
/// within the package of the backup, which must still be created, on the backup-target, where
/// the encrypted disk is uploaded to.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `backup_uuid` - Unique identifier of the backup, which gets the disk
/// * `secret_uuid` - Unique identifier of the secret, which is used to encrypt the disk
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the disk was uploaded into the backup
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn save_backup_disk(
    uuid: &Uuid,
    backup_uuid: &Uuid,
    secret_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let endpoints =
        get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;

    let target = prepare_backup_disk(
        &endpoints.ryokan,
        &session.token(context).await?,
        &config::INTERNAL_API_KEY,
        backup_uuid,
        uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await?;

    log::info!("Start disk of VM {uuid} for backup {backup_uuid}");
    // the temp-directory gets a new name for every disk. A backup contains all virtual_machines of
    // the project, which are saved in parallel and can run on the same host, so neither the uuid
    // of the backup nor the one of the virtual_machine is unique on its own.
    save_ch_virtual_machine(
        uuid,
        &Uuid::new_v4(),
        secret_uuid,
        context,
        session,
        async |local_path: &str, _: &FileInfo| {
            storage::upload_file(
                &target.onsen_address,
                &session.token(context).await?,
                &config::INTERNAL_API_KEY,
                &target.file_path,
                local_path,
                config::CONFIG.skip_tls_verification,
            )
            .await
            .map_err(|e| AinariError::internal(format!("Failed to upload disk into backup: {e}")))
        },
    )
    .await?;

    log::info!("Disk of VM {uuid} uploaded into backup {backup_uuid}");
    Ok(())
}

/// Target of the copy of a root-disk
#[derive(Debug, Clone, Copy, PartialEq)]
enum CopyTarget {
    /// New qcow2-image, which only contains the used parts of the root-disk
    Qcow2File,
    /// Existing block-device, like the LUKS-mapping of a snapshot-volume, which gets a raw copy
    Device,
}

/// Builds the arguments of `qemu-img`, which copies a root-disk.
///
/// cloud-hypervisor holds a lock on the whole root-disk as long as its process runs, also while
/// the virtual_machine is paused. qemu-img would fail to lock the disk for reading, even with
/// `-U`, so the locking of qemu-img is disabled for the root-disk. This is safe, because the
/// paused virtual_machine doesn't write to the disk during the copy. Commas are the separator of
/// the image-options, so they are escaped in the path. A root-disk, which is the device of a
/// volume, needs the driver for devices. An existing device must not be created by qemu-img.
///
/// # Arguments
/// * `root_disk_path` - Path of the raw root-disk of the virtual_machine
/// * `source_is_device` - True, if the root-disk is a block-device
/// * `target_path` - Path of the target of the copy
/// * `target` - Type of the target
///
/// # Returns
/// The arguments of `qemu-img`.
fn copy_args(
    root_disk_path: &str,
    source_is_device: bool,
    target_path: &str,
    target: CopyTarget,
) -> Vec<String> {
    let source_driver = if source_is_device {
        "host_device"
    } else {
        "file"
    };
    let source_opts = format!(
        "driver=raw,file.driver={source_driver},file.filename={},file.locking=off",
        root_disk_path.replace(',', ",,")
    );
    let mut args = vec!["convert".to_string()];
    let format = match target {
        CopyTarget::Qcow2File => "qcow2",
        CopyTarget::Device => {
            args.push("-n".to_string());
            "raw"
        }
    };
    args.extend(["--image-opts", &source_opts, "-O", format, target_path].map(str::to_string));
    args
}

/// Copies the root-disk of a virtual_machine into a qcow2-image or a block-device
///
/// A running virtual_machine is paused during the copy and resumed afterwards, also if the copy
/// failed, so the virtual_machine doesn't stay paused. A stopped virtual_machine is copied as it is.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `root_disk_path` - Path of the raw root-disk of the virtual_machine
/// * `target_path` - Path of the new qcow2-image or of the existing device
/// * `target` - Type of the target
///
/// # Returns
/// * `Ok(())` if the root-disk was copied
/// * `Err(AinariError)` with an appropriate error on failure
async fn copy_root_disk(
    uuid: &Uuid,
    root_disk_path: &str,
    target_path: &str,
    target: CopyTarget,
) -> Result<(), AinariError> {
    // Only a running virtual_machine writes to its disk and has to be paused. The
    // cloud-hypervisor process of a stopped virtual_machine keeps running, so its socket exists
    // as well, but the shut down virtual_machine can not be paused.
    let socket_path = vm_socket_path(uuid);
    let client = if Path::new(&socket_path).exists() {
        let client = socket_based_api_client(&socket_path);
        let vm_info = client
            .vm_info_get()
            .await
            .map_err(|e| AinariError::internal(format!("Get info of VM {uuid} failed: {e:?}")))?;
        if vm_info.state == VmState::Running {
            client
                .pause_vm()
                .await
                .map_err(|e| AinariError::internal(format!("Pause VM {uuid} failed: {e:?}")))?;
            Some(client)
        } else {
            None
        }
    } else {
        None
    };

    let source_is_device = std::fs::metadata(root_disk_path)
        .map(|metadata| metadata.file_type().is_block_device())
        .unwrap_or(false);
    let args = copy_args(root_disk_path, source_is_device, target_path, target);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let convert_result = super::run_command("qemu-img", &args);

    if let Some(client) = client {
        client
            .resume_vm()
            .await
            .map_err(|e| AinariError::internal(format!("Resume VM {uuid} failed: {e:?}")))?;
    }

    convert_result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copy_args() {
        assert_eq!(
            copy_args(
                "/vm/disk,1.img",
                false,
                "/tmp/snapshot",
                CopyTarget::Qcow2File
            ),
            vec![
                "convert",
                "--image-opts",
                "driver=raw,file.driver=file,file.filename=/vm/disk,,1.img,file.locking=off",
                "-O",
                "qcow2",
                "/tmp/snapshot",
            ]
        );

        // the device of a snapshot-volume exists already and gets a raw copy
        assert_eq!(
            copy_args(
                "/dev/mapper/ainari-vol-a",
                true,
                "/dev/mapper/ainari-vol-b",
                CopyTarget::Device
            ),
            vec![
                "convert",
                "-n",
                "--image-opts",
                "driver=raw,file.driver=host_device,file.filename=/dev/mapper/ainari-vol-a,\
                 file.locking=off",
                "-O",
                "raw",
                "/dev/mapper/ainari-vol-b",
            ]
        );
    }
}
