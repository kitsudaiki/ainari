// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;

use crate::core::mfa_handling;
use crate::database::user_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "user",
    summary = "Reset MFA of user",
    description = r###"Reset the multi-factor authentication of a user, who lost the device or the recovery-codes. The method, the recovery-codes and the pending logins of the user are deleted. If the config of miko requires the multi-factor authentication for the user, a new method has to be enrolled at the next login. Existing sessions are not ended. This can only be done by an admin."###,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn reset_user_mfa_admin(
    user_id: Path<String>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    check_admin_context(&context)?;

    // check if user exist
    user_table::get_user(&user_id, &context)
        .map_err(|e| map_db_id_get_delete_error("user", &user_id, e, Some(&context)))?;

    mfa_handling::reset(&user_id)?;
    log::info!("Reset MFA of user '{user_id}'");

    Ok(NoContent)
}
