// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Path;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;

use crate::core::processing::tasks::TaskVariant;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "task",
    summary = "Create new stop-task",
    description = r###"Create a new task, which shuts down the virtual_machine.

The virtual_machine keeps all of its resources, like its disks and its addresses, so it can be
started again later. A virtual_machine, which is already stopped, is left untouched."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn stop_virtual_machine(
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    let resp = super::add_power_task(
        &virtual_machine_uuid,
        TaskType::VirtualMachineStop,
        "Stop",
        TaskVariant::CloudHypervisorVirtualMachineStop,
        &context,
    )
    .await?;

    Ok(CreatedJson(resp))
}
