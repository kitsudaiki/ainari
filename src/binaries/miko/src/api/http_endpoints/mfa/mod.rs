// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

pub mod confirm_mfa_enrollment_v1_0;
pub mod disable_mfa_v1_0;
pub mod get_mfa_status_v1_0;
pub mod regenerate_recovery_codes_v1_0;
pub mod start_mfa_enrollment_v1_0;

use std::str::FromStr;

use crate::core::otp::OtpKind;
use crate::database::user_table::{self, UserEntry};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

/// Parses the kind of an MFA-method from the path of a request.
///
/// # Arguments
///
/// * `kind` - The kind from the path
///
/// # Returns
///
/// The kind, or `BadRequest`, if it is not supported.
pub(crate) fn parse_kind(kind: &str) -> Result<OtpKind, ErrorResponse> {
    OtpKind::from_str(kind).map_err(ErrorResponse::BadRequest)
}

/// Gets the user of the token of a request from the database.
///
/// # Arguments
///
/// * `context` - The context of the request
///
/// # Returns
///
/// The user, or an error, if the user doesn't exist anymore.
pub(crate) fn user_of_context(context: &UserContext) -> Result<UserEntry, ErrorResponse> {
    user_table::get_auth_user(&context.user_id)
        .map_err(|e| map_db_id_get_delete_error("user", &context.user_id, e, Some(context)))
}
