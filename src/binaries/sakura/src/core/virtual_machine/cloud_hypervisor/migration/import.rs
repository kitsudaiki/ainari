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

use cloud_hypervisor_client::apis::DefaultApi;
use uuid::Uuid;

use ainari_api::error_mapping::*;
use ainari_api_structs::migration_structs::MigrationFile;
use ainari_api_structs::user_context::UserContext;
use ainari_common::error::AinariError;
use ainari_common::functions::create_directory;

use super::super::create_ch_virtual_machine::spawn_vmm_with_vm;
use super::super::{mark_error_on_failure, set_vm_state, vm_directory};
use super::transfer::receive_file;
use super::volume::{confirm_volume_migration, open_migrated_volume};
use crate::core::processing::task_session::TaskSession;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::VirtualMachineState;

/// Takes over a virtual_machine, which was prepared by the source host
///
/// The database-entry of the virtual_machine was already created with the same identity as on
/// the source by the import-endpoint. Its seed-image and its root-disk are pulled from the source
/// and it is booted afterwards, if it was running before the migration. A volume, which is the
/// root-disk, is not transferred, but opened on this host and confirmed in ryokan at the end. The seed-image is copied
/// instead of being built again, so the public-key of the virtual_machine is not required here.
///
/// The virtual_machine is marked as error, if the import failed, so hanami removes it again.
///
/// # Arguments
/// * `uuid` - Unique identifier of the virtual_machine
/// * `source_address` - Internal address of the source host
/// * `boot` - Boot the virtual_machine after the import
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
/// * `Ok(())` if the virtual_machine was taken over
/// * `Err(AinariError)` with an appropriate error on failure
pub async fn import_ch_virtual_machine(
    uuid: &Uuid,
    source_address: &str,
    boot: bool,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let result = import(uuid, source_address, boot, context, session).await;
    mark_error_on_failure(uuid, context, result)
}

/// Pulls the files of the virtual_machine and starts it, if requested
async fn import(
    uuid: &Uuid,
    source_address: &str,
    boot: bool,
    context: &UserContext,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let vm_dir = vm_directory(uuid);
    create_directory(&vm_dir).await?;

    let virtual_machine_data = virtual_machine_table::get_virtual_machine(uuid, context)
        .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;

    // the same paths, which a newly created virtual_machine gets
    let seed_path = format!("{vm_dir}/seed.iso");

    log::info!("Import VM {uuid} from {source_address}");
    receive_file(
        source_address,
        &session.token(context).await?,
        uuid,
        MigrationFile::Seed,
        &seed_path,
    )
    .await?;
    let root_disk_path = match virtual_machine_data.volume_uuid {
        Some(volume_uuid) => {
            open_migrated_volume(uuid, &volume_uuid, &session.token(context).await?).await?
        }
        None => {
            let root_disk_path = format!("{vm_dir}/boot_disk");
            receive_file(
                source_address,
                &session.token(context).await?,
                uuid,
                MigrationFile::RootDisk,
                &root_disk_path,
            )
            .await?;
            root_disk_path
        }
    };
    log::info!("Received the files of VM {uuid}");

    virtual_machine_table::update_virtual_machine(
        uuid,
        &virtual_machine_data.image_uuid,
        &virtual_machine_data.public_key_uuid,
        &seed_path,
        Some(root_disk_path.clone()),
        context,
    )
    .map_err(|e| map_db_uuid_get_delete_ainari_error("virtual_machine", uuid, e))?;

    if boot {
        let (client, _) =
            spawn_vmm_with_vm(uuid, &virtual_machine_data, &root_disk_path, &seed_path).await?;
        client
            .boot_vm()
            .await
            .map_err(|e| AinariError::internal(format!("Boot VM {uuid} failed: {e:?}")))?;
    }

    // only now the volume belongs to this host, a failure before keeps it on the source
    if let Some(volume_uuid) = &virtual_machine_data.volume_uuid {
        confirm_volume_migration(uuid, volume_uuid, &session.token(context).await?).await?;
    }

    if boot {
        set_vm_state(uuid, VirtualMachineState::Running, context)?;
        log::info!("VM {uuid} imported and started");
    } else {
        set_vm_state(uuid, VirtualMachineState::Stopped, context)?;
        log::info!("VM {uuid} imported, it stays stopped like on the source");
    }
    Ok(())
}
