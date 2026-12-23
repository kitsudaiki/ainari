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

use actix_web::web::Json;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use diesel::result::{DatabaseErrorKind, Error as DieselError};
use validator::Validate;

use crate::core::processing::tasks::{CloudHypervisorVirtualMachineLiveReceiveInfo, TaskVariant};
use crate::database::virtual_machine_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::migration_structs::*;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;

#[api_operation(
    tag = "migration",
    summary = "Receive virtual_machine live",
    description = r###"Prepare this host to receive a running virtual_machine, which was prepared by another host for its live migration.

The source host is read from hanami, which still knows it as host of the virtual_machine. The
description of the virtual_machine is read from the source host and the virtual_machine is
created on this host with the same identity, owner and project, in the state `MIGRATING`. The
virtual_machine must belong to the project of the user, unless the user is an admin (`403`). A task
pulls its seed-image, opens its volume and starts cloud-hypervisor, which waits for the
virtual_machine. The channel of the migration is only accepted with `migration_token`. Only a
virtual_machine with a volume as root-disk can be received (`400`). The TAP-device of the
virtual_machine has to exist on this host already."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn receive_live_migration_internal(
    body: Json<MigrationLiveReceiveReq>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    if context.is_read_only() {
        return Err(permission_denied_response());
    }

    let virtual_machine_uuid = body.virtual_machine_uuid;

    // the source host is read from hanami, so the internal API-key is only sent to a registered
    // host, and the description is checked against the virtual_machine and the user
    let (source_address, description) =
        super::get_source_description(&virtual_machine_uuid, &context).await?;
    if description.disk_type != DiskType::Volume {
        return Err(ErrorResponse::BadRequest(format!(
            "Invalid input: virtual_machine '{virtual_machine_uuid}' has a local disk and can only \
             be migrated cold."
        )));
    }

    let entry = super::import_virtual_machine_internal_v1_0::imported_entry(description, &context);
    virtual_machine_table::add_virtual_machine(entry).map_err(|e| match e {
        DieselError::DatabaseError(DatabaseErrorKind::UniqueViolation, _) => {
            ErrorResponse::Conflict(format!(
                "Virtual_machine '{virtual_machine_uuid}' already exists on this host."
            ))
        }
        e => map_db_write_error(
            &format!("add received virtual_machine '{virtual_machine_uuid}' to database"),
            e,
            Some(&context),
        ),
    })?;

    let task_description = format!(
        "Receive virtual machine with UUID {virtual_machine_uuid} live from {}",
        source_address
    );
    let info = CloudHypervisorVirtualMachineLiveReceiveInfo {
        vm_uuid: virtual_machine_uuid,
        source_address,
        migration_token: body.migration_token.clone(),
        description: task_description.clone(),
        context: context.clone(),
    };

    let resp = super::add_migration_task(
        &virtual_machine_uuid,
        TaskType::MigrationLiveReceive,
        task_description,
        TaskVariant::CloudHypervisorVirtualMachineLiveReceive(info),
        &context,
    )
    .await?;

    Ok(CreatedJson(resp))
}
