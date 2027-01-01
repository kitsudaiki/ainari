// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web;
use actix_web::web::Json;
use apistos::actix::NoContent;
use apistos::api_operation;
use validator::Validate;

use crate::database::user_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "auth",
    summary = "Change passphrase",
    description = r###"Change the passphrase of the user of the token for all future logins. The old passphrase has to be provided as well. Already existing tokens stay valid."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn change_passphrase(
    body: Json<PassphraseChangeReq>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    // validate request
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    // the user can only change its own passphrase, so the user-id always comes from the token
    let user_id = &context.user_id;

    // get user from database
    let user = user_table::get_auth_user(user_id)
        .map_err(|e| map_db_id_get_delete_error("user", user_id, e, Some(&context)))?;

    // check old passphrase. Argon2 is expensive by design, so it runs on the blocking thread-pool
    // instead of blocking the worker-thread of the web-server.
    let old_passphrase = body.old_passphrase.clone();
    let is_valid = web::block(move || user_table::verify_passphrase(&user, &old_passphrase))
        .await
        .map_err(|e| {
            ainari_api::report_internal_error!(Some(&context), "Failed to verify passphrase: {e}");
            ErrorResponse::InternalError("Internal Error".to_string())
        })?;
    if !is_valid {
        return Err(ErrorResponse::Unauthorized(
            "Invalid old passphrase".to_string(),
        ));
    }

    // write new passphrase to database
    user_table::update_passphrase(user_id, &body.new_passphrase, &context)
        .map_err(|e| map_db_id_get_delete_error("user", user_id, e, Some(&context)))?;

    Ok(NoContent)
}
