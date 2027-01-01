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
    summary = "Create new reboot-task",
    description = r###"Create a new task, which reboots the virtual_machine.

Only a running virtual_machine can be rebooted. A stopped virtual_machine has to be started
instead."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn reboot_virtual_machine(
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    let resp = super::add_power_task(
        &virtual_machine_uuid,
        TaskType::VirtualMachineReboot,
        "Reboot",
        TaskVariant::CloudHypervisorVirtualMachineReboot,
        &context,
    )
    .await?;

    Ok(CreatedJson(resp))
}
