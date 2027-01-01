// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;
use validator::Validate;

use crate::database::project_table;
use crate::database::user_project_mapping_table;
use crate::database::user_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::project_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_common::enums::DbError;

#[api_operation(
    tag = "project",
    summary = "Remove user from project",
    description = r###"Remove a user from a project. A user can not be removed from its own default-project. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn remove_user_from_project_admin(
    project_id: Path<String>,
    body: Json<ProjectRemoveUserReq>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let user_id = &body.user_id;

    // every user always keeps the access to its own default-project
    if *project_id == project_table::default_project_id(user_id) {
        return Err(ErrorResponse::Conflict(format!(
            "User '{user_id}' can not be removed from its own default-project."
        )));
    }

    // check if user exist
    user_table::get_user(user_id, &context)
        .map_err(|e| map_db_id_get_delete_error("user", user_id, e, Some(&context)))?;

    // delete mapping from database
    user_project_mapping_table::delete_mapping(&project_id, user_id, &context).map_err(
        |e| match e {
            DbError::NotFound => ErrorResponse::NotFound(format!(
                "User '{user_id}' is not member of project '{project_id}'."
            )),
            DbError::PermissionDenied => permission_denied_response(),
            DbError::InternalError => {
                ainari_api::report_internal_error!(
                    Some(&context),
                    "Failed to remove user '{user_id}' from project '{project_id}' in database."
                );
                ErrorResponse::InternalError("Internal Error".to_string())
            }
        },
    )?;

    Ok(NoContent)
}
