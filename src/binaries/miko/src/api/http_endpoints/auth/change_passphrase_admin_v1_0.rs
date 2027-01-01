// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::actix::NoContent;
use apistos::api_operation;
use validator::Validate;

use crate::database::user_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "auth",
    summary = "Change passphrase of user",
    description = r###"Set a new passphrase for any user for all future logins, without the need of the old passphrase. Already existing tokens of the user stay valid. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn change_passphrase_admin(
    body: Json<PassphraseChangeAdminReq>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let user_id = &body.user_id;

    // write new passphrase to database, which also checks, if the user exist
    user_table::update_passphrase(user_id, &body.new_passphrase, &context)
        .map_err(|e| map_db_id_get_delete_error("user", user_id, e, Some(&context)))?;

    Ok(NoContent)
}
