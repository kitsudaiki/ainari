// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::HttpResponse;
use actix_web::web::Query;
use apistos::api_operation;

use crate::core::token_state;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;

#[api_operation(
    tag = "auth",
    summary = "Get token-state",
    description = r###"Get the revocation-state, with which the other components verify the access-tokens themselves: the token versions of the users, the ended sessions, the deleted users and projects and the locked projects. The response has the type `TokenStateResp`.

`revision` is a hash over the state. If the query-parameter `revision` is still the current one, the response is `304` without body. The components request the state every `sync_interval` seconds.

This is an internal call, which is protected by the internal api-key alone, without an access-token."###,
    error_code = 401,
    error_code = 500
)]
pub async fn get_token_state_internal(
    query: Query<TokenStateQuery>,
) -> Result<HttpResponse, ErrorResponse> {
    let state = token_state::get_token_state().map_err(|_| {
        ainari_api::report_internal_error!(None, "Failed to read the token-state from database");
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;

    Ok(state_response(state, query.revision.as_deref()))
}

/// Builds the response with the state, or `304`, if the component already has this revision.
///
/// # Arguments
///
/// * `state` - The current state
/// * `known_revision` - The revision, which the component already has
///
/// # Returns
///
/// The response.
fn state_response(state: TokenStateResp, known_revision: Option<&str>) -> HttpResponse {
    if known_revision == Some(state.revision.as_str()) {
        return HttpResponse::NotModified().finish();
    }
    HttpResponse::Ok().json(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    use actix_web::http::StatusCode;

    #[test]
    fn test_state_response() {
        let state = TokenStateResp {
            revision: "abc".to_string(),
            ..Default::default()
        };
        assert_eq!(state_response(state.clone(), None).status(), StatusCode::OK);
        assert_eq!(
            state_response(state.clone(), Some("old")).status(),
            StatusCode::OK
        );
        assert_eq!(
            state_response(state, Some("abc")).status(),
            StatusCode::NOT_MODIFIED
        );
    }
}
