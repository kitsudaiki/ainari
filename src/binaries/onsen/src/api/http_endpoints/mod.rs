// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

pub mod backend;
pub mod directory;
pub mod file;
pub mod object;
pub mod volume;

use validator::Validate;

use ainari_api::error_mapping::map_ainari_error_to_api_response;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::storage_structs::StoragePathQuery;
use ainari_api_structs::user_context::UserContext;
use ainari_common::error::AinariError;

/// Validates the query with the path of a file or directory.
pub(crate) fn validate_query(query: &StoragePathQuery) -> Result<(), ErrorResponse> {
    query
        .validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))
}

/// Maps the error of a file-operation to the response. The internal errors are only reported for
/// the user of the request, but not returned to the caller.
pub(crate) fn map_storage_error(e: AinariError, context: &UserContext) -> ErrorResponse {
    map_ainari_error_to_api_response(e, Some(context))
}
