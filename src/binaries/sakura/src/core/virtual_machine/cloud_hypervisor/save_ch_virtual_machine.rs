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

use std::path::Path;

use cloud_hypervisor_client::apis::DefaultApi;
use cloud_hypervisor_client::models::VmState;
use cloud_hypervisor_client::socket_based_api_client;
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::image_structs::ImageStatus;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::backup::prepare_backup_disk;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::{get_image, update_image_status};
use ainari_clients::secret::get_secret_payload;
use ainari_clients::storage;
use ainari_common::error::AinariError;
use ainari_common::functions::create_directory;
use ainari_files::file_encryption::encrypt_file;
use ainari_files::file_info::{FileInfo, get_disk_image_info};

use super::{snapshot_temp_directory, vm_socket_path};
use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::database::virtual_machine_table;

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
        copy_root_disk(uuid, &root_disk_path, &local_file_path).await?;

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

/// Copies the root-disk of a virtual_machine into a qcow2-image
///
/// A running virtual_machine is paused during the copy and resumed afterwards, also if the copy
/// failed, so the virtual_machine doesn't stay paused. A stopped virtual_machine is copied as it is.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `root_disk_path` - Path of the raw root-disk of the virtual_machine
/// * `target_path` - Path of the new qcow2-image
///
/// # Returns
/// * `Ok(())` if the root-disk was copied
/// * `Err(AinariError)` with an appropriate error on failure
async fn copy_root_disk(
    uuid: &Uuid,
    root_disk_path: &str,
    target_path: &str,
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

    // qcow2 skips the unused parts of the raw-disk, so the snapshot is much smaller. It is not
    // compressed, because this would keep the virtual_machine paused for much longer.
    // cloud-hypervisor holds a lock on the whole root-disk as long as its process runs, also while
    // the virtual_machine is paused. qemu-img would fail to lock the disk for reading, even with
    // `-U`, so the locking of qemu-img is disabled for the root-disk. This is safe, because the
    // paused virtual_machine doesn't write to the disk during the copy. Commas are the separator
    // of the image-options, so they are escaped in the path.
    let source_opts = format!(
        "driver=raw,file.driver=file,file.filename={},file.locking=off",
        root_disk_path.replace(',', ",,")
    );
    let convert_result = super::run_command(
        "qemu-img",
        &[
            "convert",
            "--image-opts",
            &source_opts,
            "-O",
            "qcow2",
            target_path,
        ],
    );

    if let Some(client) = client {
        client
            .resume_vm()
            .await
            .map_err(|e| AinariError::internal(format!("Resume VM {uuid} failed: {e:?}")))?;
    }

    convert_result
}
