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
use apistos::actix::NoContent;
use apistos::api_operation;

use crate::database::session_table;
use crate::database::user_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "user",
    summary = "Revoke tokens of user",
    description = r###"End all sessions of the logins of a user, so the user has to log in again on all devices. All their access-tokens are rejected and their refresh-tokens can't be used anymore. The sessions of jobs, like running backups, are not ended. This can only be done by an admin."###,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn revoke_user_tokens_admin(
    user_id: Path<String>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    check_admin_context(&context)?;

    // check if user exist
    user_table::get_user(&user_id, &context)
        .map_err(|e| map_db_id_get_delete_error("user", &user_id, e, Some(&context)))?;

    let ended = session_table::revoke_user_sessions_of_user(&user_id).map_err(|_| {
        ainari_api::report_internal_error!(
            Some(&context),
            "Failed to end the sessions of user '{user_id}'"
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;
    log::info!("Ended {ended} sessions of user '{user_id}'");

    Ok(NoContent)
}
