// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;

use crate::core::mfa_handling;
use crate::database::user_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::user_structs::*;

#[api_operation(
    tag = "user",
    summary = "Get user",
    description = r###"Get information of a user from the database. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_user_admin(
    user_id: Path<String>,
    context: UserContext,
) -> Result<Json<UserResp>, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;

    // get user from database
    let user = user_table::get_user(&user_id, &context)
        .map_err(|e| map_db_id_get_delete_error("user", &user_id, e, Some(&context)))?;

    let mfa_enabled = mfa_handling::has_confirmed_method(&user.id)?;
    let resp = UserResp {
        id: user.id,
        name: user.name,
        is_admin: user.is_admin,
        mfa_enabled,
        created_by: user.created_by,
        created_at: user.created_at,
        updated_by: user.updated_by,
        updated_at: user.updated_at,
    };

    Ok(Json(resp))
}
