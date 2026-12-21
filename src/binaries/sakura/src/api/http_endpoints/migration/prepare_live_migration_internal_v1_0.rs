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

use actix_web::web::Path;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;

use crate::core::processing::tasks::{CloudHypervisorVirtualMachineMigrationInfo, TaskVariant};
use crate::database::virtual_machine_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "migration",
    summary = "Prepare live migration",
    description = r###"Create a new task, which prepares a running virtual_machine on this host for its live migration to another host.

The virtual_machine keeps running, but is frozen in the state `MIGRATING`, so it can not be
stopped or changed anymore. Only a running virtual_machine with a volume as root-disk can be
prepared."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn prepare_live_migration_internal(
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    // check that the virtual_machine exists, before a task for it is created
    virtual_machine_table::get_virtual_machine(&virtual_machine_uuid, &context).map_err(|e| {
        map_db_uuid_get_delete_error("virtual_machine", &virtual_machine_uuid, e, Some(&context))
    })?;

    let description =
        format!("Prepare live migration of virtual machine with UUID {virtual_machine_uuid}");
    let info = CloudHypervisorVirtualMachineMigrationInfo {
        vm_uuid: *virtual_machine_uuid,
        description: description.clone(),
        context: context.clone(),
    };

    let resp = super::add_migration_task(
        &virtual_machine_uuid,
        TaskType::MigrationLivePrepare,
        description,
        TaskVariant::CloudHypervisorVirtualMachineLivePrepare(info),
        &context,
    )
    .await?;

    Ok(CreatedJson(resp))
}
