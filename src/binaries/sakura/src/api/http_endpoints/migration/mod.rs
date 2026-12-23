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

//! Internal endpoints for the cold and the live migration of a virtual_machine to another
//! sakura-host.
//!
//! They are only called by hanami, which orchestrates the migration, and by the target host,
//! which pulls the description and the files of the virtual_machine from the source host. See
//! `core::virtual_machine::cloud_hypervisor::migration` for the steps.

pub mod cancel_migration_internal_v1_0;
pub mod finish_live_migration_internal_v1_0;
pub mod get_migration_file_internal_v1_0;
pub mod get_migration_internal_v1_0;
pub mod get_migration_stream_internal_v1_0;
pub mod import_virtual_machine_internal_v1_0;
pub mod prepare_live_migration_internal_v1_0;
pub mod prepare_migration_internal_v1_0;
pub mod receive_live_migration_internal_v1_0;
pub mod remove_migrated_virtual_machine_internal_v1_0;
pub mod send_live_migration_internal_v1_0;

use uuid::Uuid;

use crate::config;
use crate::core::processing::tasks::{Task, TaskMeta, TaskVariant};
use crate::database::task_table;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::{VirtualMachineEntry, VirtualMachineState};
use crate::hanami_interaction::host_uuid;

use ainari_api::common_functions::check_project_access;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::migration_structs::MigrationDescriptionResp;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::virtual_machine::get_virtual_machine_host;
use ainari_clients::virtual_machine_migration::get_migration_description;

/// Queues a task, which runs a step of the migration of a virtual_machine
///
/// The task is processed by the same worker-thread as all other tasks of the virtual_machine, so
/// the steps of the migration are serialized with them.
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine
/// * `task_type` - Type of the new task
/// * `description` - Human-readable description of the task
/// * `variant` - The step of the migration together with everything it needs
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(TaskResp)` with the new task on success
/// * `Err(ErrorResponse)` if the task could not be created
async fn add_migration_task(
    virtual_machine_uuid: &Uuid,
    task_type: TaskType,
    description: String,
    variant: TaskVariant,
    context: &UserContext,
) -> Result<TaskResp, ErrorResponse> {
    let task_uuid = Uuid::new_v4();
    let task = Task {
        uuid: task_uuid,
        resouce_uuid: *virtual_machine_uuid,
        resource_type: TaskResourceType::VirtualMachine,
        description,
        info: variant,
        session: crate::core::processing::task_session::TaskSession::default(),
        meta: TaskMeta::new(),
    };
    super::task::add_task(task, &task_type, context)
        .await
        .inspect_err(|e| log::error!("Creating a {task_type} failed with error: {e}"))?;

    let task_data = task_table::get_task(&task_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("task", &task_uuid, e, Some(context)))?;

    Ok(TaskResp {
        uuid: task_uuid,
        description: task_data.description,
        task_type: task_data.task_type,
        state: task_data.task_state,
        queued_at: task_data.queued_at,
        started_at: task_data.started_at,
        finished_at: task_data.finished_at,
        messages: task_data.messages,
        created_by: task_data.created_by,
    })
}

/// Reads a virtual_machine, which is frozen on this host for its migration
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(VirtualMachineEntry)` with the prepared virtual_machine
/// * `Err(ErrorResponse)` with `Conflict`, if the virtual_machine is not prepared, otherwise an
///   appropriate error on failure
fn get_prepared_virtual_machine(
    virtual_machine_uuid: &Uuid,
    context: &UserContext,
) -> Result<VirtualMachineEntry, ErrorResponse> {
    let virtual_machine_data =
        virtual_machine_table::get_virtual_machine(virtual_machine_uuid, context).map_err(|e| {
            map_db_uuid_get_delete_error("virtual_machine", virtual_machine_uuid, e, Some(context))
        })?;

    if virtual_machine_data.vm_state != VirtualMachineState::Migrating.as_str() {
        return Err(ErrorResponse::Conflict(format!(
            "Virtual_machine '{virtual_machine_uuid}' is not prepared for a migration."
        )));
    }
    Ok(virtual_machine_data)
}

/// Reads the description of a virtual_machine, which is prepared for its migration, from its
/// source host.
///
/// The source host is not taken from the request, but read from hanami, which keeps the source
/// host as host of the virtual_machine, until the migration is taken over. So the internal API-key
/// of this host is only sent to a registered sakura-host and never to an address of the request.
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok((String, MigrationDescriptionResp))` with the internal address of the source host and
///   the checked description of the virtual_machine
/// * `Err(ErrorResponse)` if the source host or the description can't be read, or the description
///   doesn't belong to the virtual_machine or to a project of the user
async fn get_source_description(
    virtual_machine_uuid: &Uuid,
    context: &UserContext,
) -> Result<(String, MigrationDescriptionResp), ErrorResponse> {
    let skip_tls = config::CONFIG.skip_tls_verification;
    let endpoints = get_endpoints(&config::CONFIG.miko, skip_tls)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    let source = get_virtual_machine_host(
        &endpoints.hanami,
        &context.token,
        &config::INTERNAL_API_KEY,
        virtual_machine_uuid,
        skip_tls,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    let own_uuid = host_uuid().map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    if source.host_uuid == own_uuid {
        return Err(ErrorResponse::Conflict(format!(
            "Virtual_machine '{virtual_machine_uuid}' already belongs to this host."
        )));
    }

    // fails, if the virtual_machine is not prepared on the source host
    let description = get_migration_description(
        &source.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        virtual_machine_uuid,
        skip_tls,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    check_description(&description, virtual_machine_uuid, context)?;

    Ok((source.address, description))
}

/// Checks, that the description of the source host belongs to the requested virtual_machine and
/// to a project of the user, so a source host can't create a virtual_machine with another
/// identity or within a foreign project on this host.
///
/// # Arguments
/// * `description` - Description of the virtual_machine from the source host
/// * `virtual_machine_uuid` - The requested virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` if the description can be imported
/// * `Err(ErrorResponse)` with `BadRequest` for another virtual_machine and `Forbidden` for a
///   foreign project
fn check_description(
    description: &MigrationDescriptionResp,
    virtual_machine_uuid: &Uuid,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    if description.uuid != *virtual_machine_uuid {
        return Err(ErrorResponse::BadRequest(format!(
            "The source host described virtual_machine '{}' instead of '{virtual_machine_uuid}'.",
            description.uuid
        )));
    }
    check_project_access(&description.project_id, context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_api_structs::virtual_machine_structs::DiskType;
    use chrono::Utc;
    use std::net::Ipv4Addr;

    fn description(uuid: Uuid, project_id: &str) -> MigrationDescriptionResp {
        MigrationDescriptionResp {
            uuid,
            name: "vm".to_string(),
            number_of_cores: 1,
            memory_size: 1024,
            disk_size: 1,
            disk_type: DiskType::default(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(10, 0, 0, 2),
            tap_name: "tap0".to_string(),
            mac_address: "02:00:00:00:00:01".to_string(),
            owner_id: "owner".to_string(),
            project_id: project_id.to_string(),
            created_at: Utc::now(),
            created_by: "owner".to_string(),
        }
    }

    fn context(project_id: &str, is_admin: bool) -> UserContext {
        UserContext {
            token: String::new(),
            user_id: "user".to_string(),
            project_id: project_id.to_string(),
            is_admin: is_admin.to_string(),
            project_role: "member".to_string(),
        }
    }

    #[test]
    fn test_check_description() {
        let uuid = Uuid::new_v4();

        // the virtual_machine of the own project, or of every project for an admin
        assert!(
            check_description(
                &description(uuid, "project"),
                &uuid,
                &context("project", false)
            )
            .is_ok()
        );
        assert!(
            check_description(
                &description(uuid, "other"),
                &uuid,
                &context("project", true)
            )
            .is_ok()
        );

        // a foreign project
        assert!(matches!(
            check_description(
                &description(uuid, "other"),
                &uuid,
                &context("project", false)
            ),
            Err(ErrorResponse::Forbidden(_))
        ));
        // another virtual_machine than the requested one, also for an admin
        assert!(matches!(
            check_description(
                &description(Uuid::new_v4(), "project"),
                &uuid,
                &context("project", true)
            ),
            Err(ErrorResponse::BadRequest(_))
        ));
    }
}
