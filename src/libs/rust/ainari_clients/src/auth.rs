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

use crate::{handle_response, prepare_client};
use ainari_api_structs::auth_structs::{TokenProjectAdminReq, TokenRenewReq, UserTokenResp};
use ainari_common::error::AinariError;
use awc::http::StatusCode;

/// Asynchronously checks the validity of a token against a Miko server.
///
/// This function makes an HTTP GET request to the Miko server's token validation endpoint.
/// The request includes the provided token in the Authorization header.
///
/// # Arguments
///
/// * `address` - The base URL of the Miko server.
/// * `token` - The token to be validated.
/// * `insecure_client` - A boolean indicating whether to use an insecure client (for testing purposes).
///
/// # Returns
///
/// * `Result<String, AinariError>` - On success, returns the response body as a String.
///   On failure, returns an `AinariError` with appropriate error details.
pub async fn check_token(
    address: String,
    token: String,
    insecure_client: bool,
) -> Result<String, AinariError> {
    let client = prepare_client(&address, insecure_client)?;
    let url = format!("{address}/v1alpha/token");

    let response = client
        .get(url)
        .insert_header(("Authorization", format!("Bearer {}", token)))
        .send()
        .await;

    match response {
        Ok(mut resp) => {
            match resp.status() {
                StatusCode::UNAUTHORIZED => {
                    log::debug!("Invalid token with 401-error");
                    return Err(AinariError::InvalidInput("Invalid token".to_string()));
                }
                StatusCode::FORBIDDEN => {
                    log::debug!("Invalid token with 403-error");
                    return Err(AinariError::InvalidInput("Invalid token".to_string()));
                }
                StatusCode::OK => {
                    log::debug!("Successfully checked token against Miko");
                }
                code => {
                    log::error!(
                        "Error while sending request for token-validation. Got response-code: {code}"
                    );
                    return Err(AinariError::internal(format!(
                        "Error while sending request for token-validation. Got response-code: {code}"
                    )));
                }
            }

            let body_str = match resp.body().await {
                Ok(body) => String::from_utf8_lossy(&body).into_owned(),
                Err(e) => {
                    log::error!("Error while getting token-validation-body: {e}");
                    return Err(AinariError::internal(format!(
                        "Error while getting token-validation-body: {e}"
                    )));
                }
            };
            Ok(body_str)
            // println!("Success: {body_str}");
        }
        Err(e) => {
            log::error!("Error while sending request for token-validation: {e}");
            Err(AinariError::internal(format!(
                "Error while sending request for token-validation: {e}"
            )))
        }
    }
}

/// Renews a token at the Miko server, so a long running operation can go on after the lifetime
/// of the token, which started it.
///
/// The new token belongs to the same user and project as the current one. Miko reads the role of
/// the user again, so a user, who lost the access in the meantime, gets no new token.
///
/// # Arguments
///
/// * `address` - The base URL of the Miko server.
/// * `token` - The current token, which must still be valid.
/// * `insecure_client` - A boolean indicating whether to use an insecure client (for testing purposes).
///
/// # Returns
///
/// * `Result<UserTokenResp, AinariError>` - The new token together with its lifetime in seconds.
pub async fn renew_token(
    address: &str,
    token: &str,
    insecure_client: bool,
) -> Result<UserTokenResp, AinariError> {
    let client = prepare_client(address, insecure_client)?;
    let url = format!("{address}/v1alpha/token");

    let body = TokenRenewReq { project_id: None };
    let json_str = serde_json::to_string(&body)
        .map_err(|e| AinariError::internal(format!("Failed to serialize request: {e}")))?;

    let response = client
        .put(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("Content-Type", "application/json"))
        .send_body(json_str)
        .await;

    handle_response(response, "token", "").await
}

/// Creates a new token of an admin for any existing project, so another component can act on
/// the resources of this project on behalf of the admin.
///
/// It uses the admin-endpoint of miko, which also works for projects, to which the admin is not
/// assigned. A user, who is no admin, is rejected by miko.
///
/// # Arguments
///
/// * `address` - The base URL of the Miko server.
/// * `token` - The current token of the admin, which must still be valid.
/// * `project_id` - The project of the new token.
/// * `insecure_client` - A boolean indicating whether to use an insecure client.
///
/// # Returns
///
/// * `Result<UserTokenResp, AinariError>` - The new token together with its lifetime in seconds.
pub async fn renew_token_for_project_admin(
    address: &str,
    token: &str,
    project_id: &str,
    insecure_client: bool,
) -> Result<UserTokenResp, AinariError> {
    let client = prepare_client(address, insecure_client)?;
    let url = format!("{address}/v1alpha/token/project/admin");

    let body = TokenProjectAdminReq {
        project_id: project_id.to_owned(),
    };

    let response = client
        .put(url)
        .insert_header(("Authorization", format!("Bearer {token}")))
        .send_json(&body)
        .await;

    handle_response(response, "token", project_id).await
}
