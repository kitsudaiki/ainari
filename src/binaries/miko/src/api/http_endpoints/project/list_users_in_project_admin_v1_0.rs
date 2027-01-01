// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;

use crate::database::user_project_mapping_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::project_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "project",
    summary = "List users in project",
    description = r###"List all users within a project, together with the role of each user within this project. This can only be done by an admin."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_users_in_project_admin(
    project_id: Path<String>,
    context: UserContext,
) -> Result<Json<ProjectMemberListResp>, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;

    // get all assignments of the project from database
    let mappings = user_project_mapping_table::list_mappings_of_project(&project_id)
        .map_err(|e| map_db_list_error("project members", e, Some(&context)))?;

    let mut resp = ProjectMemberListResp {
        members: Vec::new(),
    };

    // convert database-output
    for mapping in mappings {
        let obj = ProjectMemberResp {
            user_id: mapping.user_id,
            project_role: mapping.role,
        };

        resp.members.push(obj);
    }

    Ok(Json(resp))
}
