// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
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
    summary = "List users",
    description = r###"List basic information of all users from the database.

This can only be done by an admin."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_user_admin(context: UserContext) -> Result<Json<UserListResp>, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;

    let users = user_table::list_users(&context)
        .map_err(|e| map_db_list_error("users", e, Some(&context)))?;

    let user_ids: Vec<String> = users.iter().map(|user| user.id.clone()).collect();
    let with_mfa = mfa_handling::users_with_confirmed_method(&user_ids)?;

    let mut resp = UserListResp { users: Vec::new() };

    for user in users {
        let obj = UserBasicResp {
            id: user.id.clone(),
            name: user.name.clone(),
            mfa_enabled: with_mfa.contains(&user.id),
            is_admin: user.is_admin,
        };

        resp.users.push(obj);
    }

    Ok(Json(resp))
}
