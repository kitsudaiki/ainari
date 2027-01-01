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
    summary = "Create new start-task",
    description = r###"Create a new task, which boots a stopped virtual_machine again.

A virtual_machine, which already runs, is left untouched. A paused virtual_machine is resumed."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn start_virtual_machine(
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    let resp = super::add_power_task(
        &virtual_machine_uuid,
        TaskType::VirtualMachineStart,
        "Start",
        TaskVariant::CloudHypervisorVirtualMachineStart,
        &context,
    )
    .await?;

    Ok(CreatedJson(resp))
}
