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

use uuid::Uuid;

use ainari_api::omikuji_logging::report_internal_error;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::VolumeStatus;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::delete_image;
use ainari_clients::volume_attachment::{delete_volume_in_ryokan, set_snapshot_volume_status};
use ainari_common::error::AinariError;

use crate::config;
use crate::core::processing::task_session::TaskSession;
use crate::core::virtual_machine::cloud_hypervisor::create_ch_virtual_machine::create_ch_virtual_machine;
use crate::core::virtual_machine::cloud_hypervisor::delete_ch_virtual_machine::delete_ch_virtual_machine;
use crate::core::virtual_machine::cloud_hypervisor::migration::ensure_not_migrating;
use crate::core::virtual_machine::cloud_hypervisor::migration::import::import_ch_virtual_machine;
use crate::core::virtual_machine::cloud_hypervisor::migration::live::{
    finish_live_ch_virtual_machine, prepare_live_ch_migration, receive_live_ch_virtual_machine,
    send_live_ch_virtual_machine,
};
use crate::core::virtual_machine::cloud_hypervisor::migration::prepare::{
    cancel_ch_migration, prepare_ch_migration,
};
use crate::core::virtual_machine::cloud_hypervisor::migration::remove::remove_migrated_ch_virtual_machine;
use crate::core::virtual_machine::cloud_hypervisor::reboot_ch_virtual_machine::reboot_ch_virtual_machine;
use crate::core::virtual_machine::cloud_hypervisor::restore_ch_virtual_machine::restore_ch_virtual_machine;
use crate::core::virtual_machine::cloud_hypervisor::save_ch_virtual_machine::{
    save_backup_disk, save_snapshot_image, save_snapshot_volume,
};
use crate::core::virtual_machine::cloud_hypervisor::start_ch_virtual_machine::{
    start_ch_virtual_machine, start_ch_virtual_machine_in_session,
};
use crate::core::virtual_machine::cloud_hypervisor::stop_ch_virtual_machine::stop_ch_virtual_machine;
use crate::database::task_table;
use crate::database::virtual_machine_table::{self, VirtualMachineState};

#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineCreateInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineDeleteInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

/// Information of the tasks, which only change the power-state of a virtual_machine, like
/// start, stop and reboot
#[derive(Debug)]
pub struct CloudHypervisorVirtualMachinePowerInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

/// Target of the saved root-disk of a virtual_machine.
#[derive(Debug, Clone, Copy)]
pub enum SnapshotKind {
    /// Image, which was already registered in ryokan as snapshot and gets the root-disk as content
    Image { image_uuid: Uuid },
    /// Snapshot-volume, which was already registered in ryokan and gets the content of the volume,
    /// which is the root-disk
    Volume { volume_uuid: Uuid },
    /// Backup, which gets the root-disk as one of its disks
    BackupDisk { backup_uuid: Uuid },
}

#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineSnapshotInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    /// Where the root-disk is saved
    pub kind: SnapshotKind,
    /// Secret to encrypt the root-disk with, which was either provided by the caller or generated
    /// for the snapshot by ryokan
    pub secret_uuid: Uuid,
    /// Shut a running virtual_machine down before the root-disk is saved and start it again
    /// afterwards, so the saved root-disk is consistent
    pub stop_vm: bool,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

/// Snapshot, which replaces the content of the root-disk of a virtual_machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RestoreSource {
    /// Image, which is a snapshot and replaces the local root-disk
    Image { image_uuid: Uuid },
    /// Snapshot-volume, whose copy replaces the content of the volume, which is the root-disk
    Volume { volume_uuid: Uuid },
}

#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineRestoreInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    /// Snapshot, which replaces the root-disk of the virtual_machine
    pub source: RestoreSource,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

/// An enumeration of different task variants that a Task can have.
/// Each variant contains different information relevant to that type of task.
#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineMigrationInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineMigrationCancelInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    /// Boot the virtual_machine again, because it was running before the migration
    pub boot: bool,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineMigrationImportInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    /// Internal address of the source host, where the files of the virtual_machine are pulled
    /// from
    pub source_address: String,
    /// Boot the virtual_machine after the import, because it was running before the migration
    pub boot: bool,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

/// Information of the task, which prepares the target of a live migration
#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineLiveReceiveInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    /// Internal address of the source host, where the seed-image is pulled from
    pub source_address: String,
    /// One-time token, which the source presents for the channel of the migration
    pub migration_token: String,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

/// Information of the task, which sends a running virtual_machine to the target of its live
/// migration
#[derive(Debug)]
pub struct CloudHypervisorVirtualMachineLiveSendInfo {
    #[allow(dead_code)]
    pub vm_uuid: Uuid,
    /// Internal address of the target host
    pub target_address: String,
    /// One-time token, which the target expects for the channel of the migration
    pub migration_token: String,
    #[allow(dead_code)]
    pub description: String,
    pub context: UserContext,
}

#[derive(Debug)]
#[allow(clippy::enum_variant_names)]
pub enum TaskVariant {
    CloudHypervisorVirtualMachineCreate(CloudHypervisorVirtualMachineCreateInfo),
    CloudHypervisorVirtualMachineDelete(CloudHypervisorVirtualMachineDeleteInfo),
    CloudHypervisorVirtualMachineSnapshot(CloudHypervisorVirtualMachineSnapshotInfo),
    CloudHypervisorVirtualMachineRestore(CloudHypervisorVirtualMachineRestoreInfo),
    CloudHypervisorVirtualMachineStart(CloudHypervisorVirtualMachinePowerInfo),
    CloudHypervisorVirtualMachineStop(CloudHypervisorVirtualMachinePowerInfo),
    CloudHypervisorVirtualMachineReboot(CloudHypervisorVirtualMachinePowerInfo),
    CloudHypervisorVirtualMachineMigrationPrepare(CloudHypervisorVirtualMachineMigrationInfo),
    CloudHypervisorVirtualMachineMigrationCancel(CloudHypervisorVirtualMachineMigrationCancelInfo),
    CloudHypervisorVirtualMachineMigrationImport(CloudHypervisorVirtualMachineMigrationImportInfo),
    CloudHypervisorVirtualMachineMigrationRemove(CloudHypervisorVirtualMachineMigrationInfo),
    CloudHypervisorVirtualMachineLivePrepare(CloudHypervisorVirtualMachineMigrationInfo),
    CloudHypervisorVirtualMachineLiveReceive(CloudHypervisorVirtualMachineLiveReceiveInfo),
    CloudHypervisorVirtualMachineLiveSend(CloudHypervisorVirtualMachineLiveSendInfo),
    CloudHypervisorVirtualMachineLiveFinish(CloudHypervisorVirtualMachineMigrationInfo),
}

impl TaskVariant {
    /// Returns the context of the user, who has created the task.
    ///
    /// # Returns
    ///
    /// The context of the task
    pub fn context(&self) -> &UserContext {
        match self {
            TaskVariant::CloudHypervisorVirtualMachineCreate(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineDelete(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineSnapshot(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineRestore(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineStart(info)
            | TaskVariant::CloudHypervisorVirtualMachineStop(info)
            | TaskVariant::CloudHypervisorVirtualMachineReboot(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineMigrationPrepare(info)
            | TaskVariant::CloudHypervisorVirtualMachineMigrationRemove(info)
            | TaskVariant::CloudHypervisorVirtualMachineLivePrepare(info)
            | TaskVariant::CloudHypervisorVirtualMachineLiveFinish(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineLiveReceive(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineLiveSend(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineMigrationCancel(info) => &info.context,
            TaskVariant::CloudHypervisorVirtualMachineMigrationImport(info) => &info.context,
        }
    }

    /// Checks, if the task calls other components with the token of its user, so it needs its
    /// own job-session, which keeps the token valid, while the task waits in the queue or runs.
    ///
    /// # Returns
    ///
    /// True, if the task needs a job-session.
    pub fn needs_session(&self) -> bool {
        matches!(
            self,
            TaskVariant::CloudHypervisorVirtualMachineCreate(_)
                | TaskVariant::CloudHypervisorVirtualMachineDelete(_)
                | TaskVariant::CloudHypervisorVirtualMachineStart(_)
                | TaskVariant::CloudHypervisorVirtualMachineSnapshot(_)
                | TaskVariant::CloudHypervisorVirtualMachineRestore(_)
                | TaskVariant::CloudHypervisorVirtualMachineMigrationImport(_)
                | TaskVariant::CloudHypervisorVirtualMachineLiveReceive(_)
                | TaskVariant::CloudHypervisorVirtualMachineLiveSend(_)
                | TaskVariant::CloudHypervisorVirtualMachineLiveFinish(_)
        )
    }

    /// Returns the context of a task, which must not run, while its virtual_machine is migrated,
    /// because it would start or change the frozen virtual_machine.
    ///
    /// The creation is not affected, because a virtual_machine is only migrated after it was
    /// created, and the deletion is still possible to clean up a stuck migration by hand. The
    /// snapshot is checked by its handler, which also removes its image from ryokan again.
    ///
    /// # Returns
    ///
    /// The context of the task, if it is blocked by a migration, otherwise `None`.
    fn context_if_blocked_by_migration(&self) -> Option<&UserContext> {
        match self {
            TaskVariant::CloudHypervisorVirtualMachineRestore(info) => Some(&info.context),
            TaskVariant::CloudHypervisorVirtualMachineStart(info)
            | TaskVariant::CloudHypervisorVirtualMachineStop(info)
            | TaskVariant::CloudHypervisorVirtualMachineReboot(info) => Some(&info.context),
            TaskVariant::CloudHypervisorVirtualMachineCreate(_)
            | TaskVariant::CloudHypervisorVirtualMachineDelete(_)
            | TaskVariant::CloudHypervisorVirtualMachineSnapshot(_)
            | TaskVariant::CloudHypervisorVirtualMachineMigrationPrepare(_)
            | TaskVariant::CloudHypervisorVirtualMachineMigrationCancel(_)
            | TaskVariant::CloudHypervisorVirtualMachineMigrationImport(_)
            | TaskVariant::CloudHypervisorVirtualMachineMigrationRemove(_)
            | TaskVariant::CloudHypervisorVirtualMachineLivePrepare(_)
            | TaskVariant::CloudHypervisorVirtualMachineLiveReceive(_)
            | TaskVariant::CloudHypervisorVirtualMachineLiveSend(_)
            | TaskVariant::CloudHypervisorVirtualMachineLiveFinish(_) => None,
        }
    }
}

/// Metadata for tracking the state of a task.
#[derive(Debug)]
pub struct TaskMeta {
    /// True, as soon as the task was processed to its end.
    pub is_finished: bool,
}

impl TaskMeta {
    /// Creates a new TaskMeta for a task, which was not started yet.
    ///
    /// # Returns
    ///
    /// A new TaskMeta, which is marked as unfinished.
    pub fn new() -> Self {
        Self { is_finished: false }
    }
}

/// Represents a task that can be executed by the system.
#[derive(Debug)]
pub struct Task {
    /// Unique identifier of the task itself.
    pub uuid: Uuid,
    /// Identifier of the resource, which the task acts on. It also decides, which worker-thread
    /// processes the task, so all tasks of the same resource are serialized.
    pub resouce_uuid: Uuid,
    /// Type of the resource, which the task acts on.
    pub resource_type: TaskResourceType,
    /// Human-readable description of the task.
    pub description: String,

    /// The concrete work of the task together with everything it needs for it.
    pub info: TaskVariant,
    /// Job-session of the task, whose token is used for the calls to the other components
    pub session: TaskSession,
    /// State of the task while it is processed.
    pub meta: TaskMeta,
}

/// Processes a worker task.
///
/// Runs the task and finalizes it afterwards, which updates its state in the database. The
/// concrete work depends on the variant of the task. A failed task is marked as error and gets
/// the error as message, so the failure is visible to the user. It doesn't stop the processing of
/// the following tasks.
///
/// # Arguments
/// * `task` - A reference to the worker task to be processed
///
/// # Returns
/// * `Result<(), AinariError>` - Ok(()) if processing succeeds, Err(AinariError) if an error occurs
pub async fn process_task(task: &mut Task) -> Result<(), AinariError> {
    match task.start_task().await {
        Ok(()) => {
            let _ = task_table::update_task_state(&task.uuid, &TaskState::Finished);
        }
        Err(e) => {
            let message = e.to_string();
            // the messages are returned by the REST-API, so they must not contain internal details
            let user_message = e.user_message();
            match e {
                // the task is processed in the background, so its error is never converted into
                // a response and has to be reported here
                AinariError::InternalError(details) => {
                    let details = if details.user_id.is_empty() {
                        let context = task.info.context();
                        details.with_ids(&context.user_id, &context.project_id)
                    } else {
                        details
                    };
                    report_internal_error(details.with_message_prefix(&format!(
                        "Task {} ({}) failed: ",
                        task.uuid, task.description
                    )));
                }
                _ => log::error!(
                    "Task {} ({}) failed: {message}",
                    task.uuid,
                    task.description
                ),
            }
            let _ = task_table::add_message_to_task(&task.uuid, &user_message);
            let _ = task_table::update_task_state(&task.uuid, &TaskState::Error);
        }
    }
    // also after a failure, so the session doesn't stay open until its maximal lifetime
    task.session.end().await;

    Ok(())
}

impl Task {
    // ==================================================================================================

    /// Starts the execution of the task.
    ///
    /// # Returns
    ///
    /// `true` if the task should continue execution, `false` if it should pause or stop.
    pub async fn start_task(&mut self) -> Result<(), AinariError> {
        // check if task was aborted
        if task_table::is_aborted(&self.uuid) {
            return Ok(());
        }

        let _ = task_table::update_task_state(&self.uuid, &TaskState::Active);

        // checked only now and not when the task was queued, because a migration, which was
        // queued before, could have frozen the virtual_machine in the meantime
        if let Some(context) = self.info.context_if_blocked_by_migration() {
            ensure_not_migrating(&self.resouce_uuid, context)?;
        }

        let session = &self.session;
        match &mut self.info {
            TaskVariant::CloudHypervisorVirtualMachineCreate(task_info) => {
                handle_vm_creation(&self.resouce_uuid, task_info, session).await
            }
            TaskVariant::CloudHypervisorVirtualMachineDelete(task_info) => {
                handle_vm_deletion(&self.resouce_uuid, task_info, session).await
            }
            TaskVariant::CloudHypervisorVirtualMachineSnapshot(task_info) => {
                handle_vm_snapshot(&self.resouce_uuid, task_info, session).await
            }
            TaskVariant::CloudHypervisorVirtualMachineRestore(task_info) => {
                handle_vm_restore(&self.resouce_uuid, task_info, session).await
            }
            TaskVariant::CloudHypervisorVirtualMachineStart(task_info) => {
                handle_vm_start(&self.resouce_uuid, task_info, session).await
            }
            TaskVariant::CloudHypervisorVirtualMachineStop(task_info) => {
                handle_vm_stop(&self.uuid, &self.resouce_uuid, &mut self.meta, task_info).await
            }
            TaskVariant::CloudHypervisorVirtualMachineReboot(task_info) => {
                handle_vm_reboot(&self.uuid, &self.resouce_uuid, &mut self.meta, task_info).await
            }
            TaskVariant::CloudHypervisorVirtualMachineMigrationPrepare(task_info) => {
                prepare_ch_migration(&self.resouce_uuid, &task_info.context).await
            }
            TaskVariant::CloudHypervisorVirtualMachineMigrationCancel(task_info) => {
                cancel_ch_migration(&self.resouce_uuid, task_info.boot, &task_info.context).await
            }
            TaskVariant::CloudHypervisorVirtualMachineMigrationImport(task_info) => {
                import_ch_virtual_machine(
                    &self.resouce_uuid,
                    &task_info.source_address,
                    task_info.boot,
                    &task_info.context,
                    session,
                )
                .await
            }
            TaskVariant::CloudHypervisorVirtualMachineMigrationRemove(task_info) => {
                remove_migrated_ch_virtual_machine(&self.resouce_uuid, &task_info.context).await
            }
            TaskVariant::CloudHypervisorVirtualMachineLivePrepare(task_info) => {
                prepare_live_ch_migration(&self.resouce_uuid, &task_info.context).await
            }
            TaskVariant::CloudHypervisorVirtualMachineLiveReceive(task_info) => {
                receive_live_ch_virtual_machine(
                    &self.resouce_uuid,
                    &task_info.source_address,
                    &task_info.migration_token,
                    &task_info.context,
                    session,
                )
                .await
            }
            TaskVariant::CloudHypervisorVirtualMachineLiveSend(task_info) => {
                send_live_ch_virtual_machine(
                    &self.resouce_uuid,
                    &task_info.target_address,
                    &task_info.migration_token,
                    &task_info.context,
                    session,
                )
                .await
            }
            TaskVariant::CloudHypervisorVirtualMachineLiveFinish(task_info) => {
                finish_live_ch_virtual_machine(&self.resouce_uuid, &task_info.context, session)
                    .await
            }
        }
    }

    /// Checks if the task has been completed.
    ///
    /// # Returns
    ///
    /// `true` if the task is finished, `false` otherwise.
    #[allow(dead_code)]
    pub fn is_task_finished(&self) -> bool {
        self.meta.is_finished
    }
}

/// Handles the task, which creates the virtual machine on this host.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to create
/// * `task_info` - Information, which is needed to create the virtual machine
/// * `session` - Job-session of the task, which provides a valid token
async fn handle_vm_creation(
    virtual_machine_uuid: &Uuid,
    task_info: &CloudHypervisorVirtualMachineCreateInfo,
    session: &TaskSession,
) -> Result<(), AinariError> {
    create_ch_virtual_machine(virtual_machine_uuid, &task_info.context, session)
        .await
        .map(|_| ())
}

/// Handles the task, which deletes the virtual machine completely from this host.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to delete
/// * `task_info` - Information, which is needed to delete the virtual machine
/// * `session` - Job-session of the task, which provides a valid token to detach the volume
async fn handle_vm_deletion(
    virtual_machine_uuid: &Uuid,
    task_info: &mut CloudHypervisorVirtualMachineDeleteInfo,
    session: &TaskSession,
) -> Result<(), AinariError> {
    delete_ch_virtual_machine(virtual_machine_uuid, &task_info.context, session).await
}

/// Handles the task, which saves the root-disk of the virtual_machine as snapshot or as disk of a
/// backup.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to save
/// * `task_info` - Information, which is needed to save the root-disk
/// * `session` - Job-session of the task, which provides a valid token
async fn handle_vm_snapshot(
    virtual_machine_uuid: &Uuid,
    task_info: &CloudHypervisorVirtualMachineSnapshotInfo,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let result = match ensure_not_migrating(virtual_machine_uuid, &task_info.context) {
        Ok(()) => save_root_disk(virtual_machine_uuid, task_info, session).await,
        Err(e) => Err(e),
    };

    // the image or the volume was registered in ryokan before the task was queued, so a failed
    // snapshot would leave an incomplete snapshot behind. A failed disk of a backup is removed
    // together with the whole backup by its creator.
    if result.is_err() {
        match task_info.kind {
            SnapshotKind::Image { image_uuid } => {
                remove_failed_snapshot_image(&image_uuid, &task_info.context, session).await;
            }
            SnapshotKind::Volume { volume_uuid } => {
                remove_failed_snapshot_volume(&volume_uuid, &task_info.context, session).await;
            }
            SnapshotKind::BackupDisk { .. } => {}
        }
    }

    result
}

/// Saves the root-disk of the virtual_machine into the target of the task.
///
/// With `stop_vm` a running virtual_machine is shut down before and started again afterwards,
/// also if the saving failed. A virtual_machine, which was not running, is not started.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to save
/// * `task_info` - Information, which is needed to save the root-disk
/// * `session` - Job-session of the task, which provides a valid token
///
/// # Returns
///
/// * `Ok(())` if the root-disk was saved and the virtual_machine runs again, if it was stopped
/// * `Err(AinariError)` with an appropriate error on failure
async fn save_root_disk(
    virtual_machine_uuid: &Uuid,
    task_info: &CloudHypervisorVirtualMachineSnapshotInfo,
    session: &TaskSession,
) -> Result<(), AinariError> {
    let context = &task_info.context;
    let restart = task_info.stop_vm && is_running(virtual_machine_uuid, context)?;
    if restart {
        stop_ch_virtual_machine(virtual_machine_uuid, context).await?;
    }

    let result = match task_info.kind {
        SnapshotKind::Image { image_uuid } => {
            save_snapshot_image(
                virtual_machine_uuid,
                &image_uuid,
                &task_info.secret_uuid,
                context,
                session,
            )
            .await
        }
        SnapshotKind::Volume { volume_uuid } => {
            save_snapshot_volume(virtual_machine_uuid, &volume_uuid, context, session).await
        }
        SnapshotKind::BackupDisk { backup_uuid } => {
            save_backup_disk(
                virtual_machine_uuid,
                &backup_uuid,
                &task_info.secret_uuid,
                context,
                session,
            )
            .await
        }
    };

    if restart && let Err(e) = start_ch_virtual_machine(virtual_machine_uuid, context).await {
        log::error!("Failed to start VM {virtual_machine_uuid} again after saving its disk: {e}");
        // the error of the saving is more important, if both failed
        return result.and(Err(e));
    }
    result
}

/// Checks, if a virtual_machine is running.
fn is_running(virtual_machine_uuid: &Uuid, context: &UserContext) -> Result<bool, AinariError> {
    let virtual_machine = virtual_machine_table::get_virtual_machine(virtual_machine_uuid, context)
        .map_err(|e| {
            ainari_api::error_mapping::map_db_uuid_get_delete_ainari_error(
                "virtual_machine",
                virtual_machine_uuid,
                e,
            )
        })?;
    Ok(virtual_machine.vm_state == VirtualMachineState::Running.to_string())
}

/// Removes the image of a failed snapshot from ryokan. A failure is only logged, because the
/// error of the snapshot itself is more important for the task.
///
/// # Arguments
///
/// * `image_uuid` - Unique identifier of the image, which was registered for the snapshot
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
async fn remove_failed_snapshot_image(
    image_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) {
    let result = async {
        let endpoints =
            get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
        delete_image(
            &endpoints.ryokan,
            &session.token(context).await?,
            &config::INTERNAL_API_KEY,
            image_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
    }
    .await;

    if let Err(e) = result {
        log::error!("Failed to delete image {image_uuid} of failed snapshot: {e}");
    }
}

/// Marks the snapshot-volume of a failed snapshot as failed and deletes it. A failure is only
/// logged, because the error of the snapshot itself is more important for the task. A
/// snapshot-volume, which can't be deleted, stays `ERROR` and can be deleted by the user.
///
/// # Arguments
///
/// * `volume_uuid` - Unique identifier of the snapshot-volume, which was registered for the
///   snapshot
/// * `context` - User context containing authentication information
/// * `session` - Job-session of the task, which provides a valid token
async fn remove_failed_snapshot_volume(
    volume_uuid: &Uuid,
    context: &UserContext,
    session: &TaskSession,
) {
    let result = async {
        let endpoints =
            get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification).await?;
        let token = session.token(context).await?;
        set_snapshot_volume_status(
            &endpoints.ryokan,
            &token,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            VolumeStatus::Error,
            config::CONFIG.skip_tls_verification,
        )
        .await?;
        delete_volume_in_ryokan(
            &endpoints.ryokan,
            &token,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
    }
    .await;

    if let Err(e) = result {
        log::error!("Failed to delete snapshot-volume {volume_uuid} of failed snapshot: {e}");
    }
}

/// Handles the task, which resets the root-disk of the virtual_machine to a snapshot.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to reset
/// * `task_info` - Information, which is needed to restore the snapshot
/// * `session` - Job-session of the task, which provides a valid token
async fn handle_vm_restore(
    virtual_machine_uuid: &Uuid,
    task_info: &CloudHypervisorVirtualMachineRestoreInfo,
    session: &TaskSession,
) -> Result<(), AinariError> {
    restore_ch_virtual_machine(
        virtual_machine_uuid,
        &task_info.source,
        &task_info.context,
        session,
    )
    .await
}

/// Handles the task, which boots the virtual_machine.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to start
/// * `task_info` - Information, which is needed to start the virtual machine
/// * `session` - Job-session of the task, which provides a valid token to open the volume again
async fn handle_vm_start(
    virtual_machine_uuid: &Uuid,
    task_info: &mut CloudHypervisorVirtualMachinePowerInfo,
    session: &TaskSession,
) -> Result<(), AinariError> {
    start_ch_virtual_machine_in_session(virtual_machine_uuid, &task_info.context, session).await
}

/// Handles the task, which shuts down the virtual_machine.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `_task_uuid` - Unique identifier for the task
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to stop
/// * `_` - Unused TaskMeta parameter (kept for interface consistency)
/// * `task_info` - Information, which is needed to stop the virtual machine
async fn handle_vm_stop(
    _task_uuid: &Uuid,
    virtual_machine_uuid: &Uuid,
    _: &mut TaskMeta,
    task_info: &mut CloudHypervisorVirtualMachinePowerInfo,
) -> Result<(), AinariError> {
    stop_ch_virtual_machine(virtual_machine_uuid, &task_info.context).await
}

/// Handles the task, which reboots the virtual_machine.
///
/// A failure is returned, so the task is marked as failed.
///
/// # Arguments
///
/// * `_task_uuid` - Unique identifier for the task
/// * `virtual_machine_uuid` - Unique identifier for the virtual machine to reboot
/// * `_` - Unused TaskMeta parameter (kept for interface consistency)
/// * `task_info` - Information, which is needed to reboot the virtual machine
async fn handle_vm_reboot(
    _task_uuid: &Uuid,
    virtual_machine_uuid: &Uuid,
    _: &mut TaskMeta,
    task_info: &mut CloudHypervisorVirtualMachinePowerInfo,
) -> Result<(), AinariError> {
    reboot_ch_virtual_machine(virtual_machine_uuid, &task_info.context).await
}

/// Removes a directory and all its contents from the filesystem.
///
/// This function attempts to delete a directory and all files within it. If the operation fails,
/// it logs an error message but does not propagate the error.
///
/// # Arguments
///
/// * `target_dir_path` - Path to the directory to be removed
#[allow(dead_code)]
fn remove_dir_all(target_dir_path: &String) {
    // delete all temporary files
    let _ = std::fs::remove_dir_all(target_dir_path).map_err(|e| {
        log::error!("Failed to delete temp-dir {target_dir_path} from disk with error {e}.");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> UserContext {
        UserContext {
            token: String::new(),
            user_id: "user".to_string(),
            project_id: "project".to_string(),
            is_admin: false.to_string(),
            project_role: "member".to_string(),
        }
    }

    #[test]
    fn test_needs_session() {
        let vm_uuid = Uuid::new_v4();
        let description = String::new();

        // tasks, which call other components with the token, get a job-session
        let create = TaskVariant::CloudHypervisorVirtualMachineCreate(
            CloudHypervisorVirtualMachineCreateInfo {
                vm_uuid,
                description: description.clone(),
                context: context(),
            },
        );
        let snapshot = TaskVariant::CloudHypervisorVirtualMachineSnapshot(
            CloudHypervisorVirtualMachineSnapshotInfo {
                vm_uuid,
                kind: SnapshotKind::BackupDisk {
                    backup_uuid: Uuid::new_v4(),
                },
                secret_uuid: Uuid::new_v4(),
                stop_vm: false,
                description: description.clone(),
                context: context(),
            },
        );
        let import = TaskVariant::CloudHypervisorVirtualMachineMigrationImport(
            CloudHypervisorVirtualMachineMigrationImportInfo {
                vm_uuid,
                source_address: String::new(),
                boot: false,
                description: description.clone(),
                context: context(),
            },
        );
        // start and delete open and detach the volume of a virtual_machine over ryokan
        let start = TaskVariant::CloudHypervisorVirtualMachineStart(
            CloudHypervisorVirtualMachinePowerInfo {
                vm_uuid,
                description: description.clone(),
                context: context(),
            },
        );
        let delete = TaskVariant::CloudHypervisorVirtualMachineDelete(
            CloudHypervisorVirtualMachineDeleteInfo {
                vm_uuid,
                description: description.clone(),
                context: context(),
            },
        );
        assert!(create.needs_session());
        assert!(snapshot.needs_session());
        assert!(import.needs_session());
        assert!(start.needs_session());
        assert!(delete.needs_session());

        // tasks, which only act locally, don't
        let stop = TaskVariant::CloudHypervisorVirtualMachineStop(
            CloudHypervisorVirtualMachinePowerInfo {
                vm_uuid,
                description,
                context: context(),
            },
        );
        assert!(!stop.needs_session());
    }
}
