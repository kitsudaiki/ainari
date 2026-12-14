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

pub mod abort_task_v1_0;
pub mod get_task_v1_0;
pub mod list_task_v1_0;

use crate::core::processing::task_session::TaskSession;
use crate::core::processing::tasks::Task;
use crate::core::processing::worker_handler::*;
use crate::database::task_table;

use ainari_api::error_mapping::{map_ainari_error_to_api_response, map_db_write_error};
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::TaskType;
use ainari_api_structs::user_context::UserContext;

/// Adds a new task to a model and stores it in the database.
///
/// This function handles both the database storage and the model interface registration
/// of a new task. It ensures the task is properly tracked in both places.
///
/// A task, which calls other components, gets its own job-session at miko, so it doesn't depend
/// on the token of the request, while it waits in the queue or runs longer than the token.
///
/// # Arguments
/// * `task` - The task to add
/// * `task_type` - The type of the task
/// * `context` - The user context for database operations
///
/// # Returns
/// * `Result<(), ErrorResponse>` - Success or an error
pub async fn add_task(
    mut task: Task,
    task_type: &TaskType,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    if task.info.needs_session() {
        let description = format!("sakura task {}: {}", task.uuid, task.description);
        task.session = TaskSession::start(context, &description)
            .await
            .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    }

    let stored = task_table::add_new_task(
        &task.uuid,
        &task.resouce_uuid,
        &task.resource_type,
        &task.description,
        task_type,
        context,
    );
    if let Err(e) = stored {
        task.session.end().await;
        return Err(map_db_write_error(
            &format!("add task with UUID '{}' to database", task.uuid),
            e,
            Some(context),
        ));
    }

    add_task_to_queue(task);

    Ok(())
}
