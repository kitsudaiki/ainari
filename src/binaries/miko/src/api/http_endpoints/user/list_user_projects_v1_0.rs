// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::user_project_mapping_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::project_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "user",
    summary = "List invited projects",
    description = r###"List all projects, to which the user of the token is assigned, together with the role of the user within each of these projects.

The default-project of the user is part of the list as well."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_user_projects(
    context: UserContext,
) -> Result<Json<ProjectInvitedListResp>, ErrorResponse> {
    // get all assignments of the user of the token from database
    let mappings = user_project_mapping_table::list_mappings_of_user(&context.user_id)
        .map_err(|e| map_db_list_error("invited projects", e, Some(&context)))?;

    let mut resp = ProjectInvitedListResp {
        projects: Vec::new(),
    };

    // convert database-output
    for mapping in mappings {
        let obj = ProjectInvitedResp {
            project_id: mapping.project_id,
            project_role: mapping.role,
        };

        resp.projects.push(obj);
    }

    Ok(Json(resp))
}
