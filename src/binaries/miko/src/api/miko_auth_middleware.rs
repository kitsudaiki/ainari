// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use actix_web::{
    body::MessageBody,
    dev::{ServiceRequest, ServiceResponse},
    http::Method,
    middleware::Next,
    web,
};

use crate::core::token_handling;

use ainari_api::auth_middleware::{
    ApiValidationConfig, check_internal_endpoint_access, check_internal_request,
};
use ainari_api::errors::ErrorResponse;
use ainari_api::omikuji_logging::{RequestInfo, send_audit_log};
use ainari_common::functions::split_bearer_token;

/// Middleware for handling authorization and authentication of incoming API requests.
///
/// This middleware checks for valid authorization tokens in the request headers
/// and verifies them against the configured validation rules. It skips validation
/// for specific endpoints and HTTP methods as configured.
pub async fn authorization_middleware(
    req: ServiceRequest,
    next: Next<impl MessageBody>,
) -> Result<ServiceResponse<impl MessageBody>, actix_web::Error> {
    let mut skip_check = false;
    let uri = req.uri();
    let api_validation_config = req
        .app_data::<web::Data<ApiValidationConfig>>()
        .expect("Api-validation-config missing!");

    log::debug!("call uri: '{uri}' for method: '{}'", *req.method());

    // done before anything else, so an internal endpoint is never reachable over the external
    // connection, also not for the requests, which skip the other checks below
    check_internal_endpoint_access(&req, api_validation_config)?;

    // skip check for specific endpoints
    skip_check |= uri == "/v1alpha/is_ready" && *req.method() == Method::GET;
    skip_check |= uri == "/v1alpha/token" && *req.method() == Method::POST;
    // the logout is authenticated by the refresh-token in the body, so it also works with an
    // expired access-token
    skip_check |= uri == "/v1alpha/token" && *req.method() == Method::DELETE;
    skip_check |= uri == "/v1alpha/token/keys" && *req.method() == Method::GET;
    skip_check |= uri == "/openapi.json" && *req.method() == Method::GET;
    skip_check |= uri == "/v1alpha/endpoints" && *req.method() == Method::GET;
    skip_check |= *req.method() == Method::OPTIONS;

    // the other components request the token-state without a user, so it is only protected by
    // the internal api-key
    let api_key_only =
        req.path() == "/v1alpha/token/state/internal" && *req.method() == Method::GET;

    if !skip_check {
        // Verify internal requests using the configured validation rules
        check_internal_request(&req, api_validation_config)?;
        // Check the authorization header for valid token
        if !api_key_only {
            check_auth_header(&req).await?;
        }
    }
    //else {
    //    log::debug!("skip token-check");
    //}

    log::info!("Api-call against URI: {uri}");
    send_audit_log(&RequestInfo::from_request(&req).await);

    let resp = next.call(req).await;

    match resp {
        Ok(_) => {}
        Err(ref e) => {
            log::info!("{e}");
        }
    };

    resp
}

/// Validates the Authorization header of an incoming request.
///
/// This function extracts the token from the Authorization header,
/// verifies its format, and checks its validity using the token handling module.
///
/// # Arguments
///
/// * `req` - The incoming request containing the Authorization header
///
/// # Returns
///
/// * `Ok(())` if the token is valid
/// * `Err` with appropriate error response if the token is missing, malformed, or invalid
async fn check_auth_header(req: &ServiceRequest) -> Result<(), actix_web::Error> {
    let uri = req.uri();

    log::debug!("Check token for request against {uri}");
    // get token from header
    let auth_header = match req.headers().get("Authorization") {
        Some(value) => value,
        _ => {
            return Err(
                ErrorResponse::Unauthorized("Authorization-header not set".to_string()).into(),
            );
        }
    };

    // convert into string
    let auth_header_str = match auth_header.to_str() {
        Ok(auth_header_str) => auth_header_str,
        Err(_) => {
            return Err(ErrorResponse::Unauthorized("Bad auth-header".to_string()).into());
        }
    };

    // parse token from the auth-header
    let token = match split_bearer_token(auth_header_str) {
        Some(token) => token,
        None => {
            println!("Invalid token format");
            return Err(ErrorResponse::Unauthorized("Missing token in header".to_string()).into());
        }
    };

    // check token
    let claims = match token_handling::validate_token(token) {
        Ok(claims) => claims,
        Err(e) => {
            log::debug!("{e}");
            return Err(ErrorResponse::Unauthorized(e).into());
        }
    };

    // The renewals of a token read the project and the role again from the database, so they are
    // still allowed, after they were changed. All other requests need a token, which matches the
    // current state of the database.
    let is_renewal = (uri == "/v1alpha/token" || uri == "/v1alpha/token/project/admin")
        && *req.method() == Method::PUT;
    if let Err(e) = token_handling::check_token_against_database(&claims, is_renewal) {
        log::debug!("{e}");
        return Err(ErrorResponse::Unauthorized(e).into());
    }

    Ok(())
}
