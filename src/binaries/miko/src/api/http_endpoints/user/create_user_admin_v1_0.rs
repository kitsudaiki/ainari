// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use validator::Validate;

use crate::core::mfa_handling;
use crate::database::user_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::user_structs::*;

#[api_operation(
    tag = "user",
    summary = "Create new user",
    description = r###"Create new user. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn create_user_admin(
    body: Json<UserCreateReq>,
    context: UserContext,
) -> Result<CreatedJson<UserResp>, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let user_id = &body.id;

    // check if user-id already exist
    check_if_id_exist_in_db(
        "user",
        user_id,
        user_table::get_user(user_id, &context),
        Some(&context),
    )?;

    // add new user to database, which also creates its default-project with the quota
    user_table::add_new_user(
        user_id,
        &body.name,
        &body.passphrase,
        &body.is_admin,
        &context,
    )
    .map_err(|e| {
        map_db_write_error(
            &format!("add user with ID '{user_id}' to database"),
            e,
            Some(&context),
        )
    })?;

    // get new created user from database to get additional information
    let user = user_table::get_user(user_id, &context)
        .map_err(|e| map_db_id_get_after_add_error("user", user_id, e, Some(&context)))?;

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

    Ok(CreatedJson(resp))
}
