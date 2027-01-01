// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::{Json, Query};
use apistos::api_operation;

use crate::database::task_table;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "task",
    summary = "List tasks",
    description = r###"List all tasks. With the query-parameter `resource_uuid`, only the tasks of
this resource, like a virtual_machine, are listed."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn list_task(
    query: Query<TaskListQuery>,
    context: UserContext,
) -> Result<Json<TaskListResp>, ErrorResponse> {
    let tasks = match task_table::list_tasks(&context, query.resource_uuid.as_ref()) {
        Ok(tasks) => tasks,
        Err(e) => {
            ainari_api::report_internal_error!(
                Some(&context),
                "Failed to get list of tasks form database: '{e}'"
            );
            return Err(ErrorResponse::InternalError("Internal Error".to_string()));
        }
    };

    let mut resp = TaskListResp { tasks: Vec::new() };

    for task in tasks {
        let obj = TaskBasicResp {
            uuid: task.uuid,
            description: task.description,
            task_type: task.task_type,
            state: task.task_state,
            queued_at: task.queued_at,
            started_at: task.started_at,
            finished_at: task.finished_at,
        };

        resp.tasks.push(obj);
    }

    Ok(Json(resp))
}
