// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::actix::NoContent;
use apistos::api_operation;

use crate::database::session_table;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "auth",
    summary = "Revoke all Tokens",
    description = r###"End all sessions of the logins of the own user, like a logout on all devices. All their access-tokens are rejected and their refresh-tokens can't be used anymore. The sessions of jobs, like running backups, are not ended."###,
    error_code = 401,
    error_code = 500
)]
pub async fn revoke_all_tokens(context: UserContext) -> Result<NoContent, ErrorResponse> {
    let ended = session_table::revoke_user_sessions_of_user(&context.user_id).map_err(|_| {
        ainari_api::report_internal_error!(
            Some(&context),
            "Failed to end the sessions of user '{}'",
            context.user_id
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;
    log::info!("Ended {ended} sessions of user '{}'", context.user_id);

    Ok(NoContent)
}
