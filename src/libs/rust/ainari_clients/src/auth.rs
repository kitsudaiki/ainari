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

use std::time::Duration;

use crate::{
    handle_response, handle_response_with_limit, prepare_client, prepare_client_with_timeout,
};
use ainari_api_structs::auth_structs::{
    Jwk, JwkSet, TokenProjectAdminReq, TokenRenewReq, TokenStateResp, UserTokenResp,
};
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;
use awc::http::StatusCode;

/// Timeout of the requests of the token-keys and the token-state, which are repeated
/// periodically, so a hanging request must not block the next one for long.
const TOKEN_SYNC_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum size of the token-state in bytes. It contains the token-versions of nearly all users,
/// so it is larger than the other responses.
const TOKEN_STATE_LIMIT: usize = 64 * 1024 * 1024;

/// Requests the public keys of Miko, with which the tokens are verified.
///
/// Keys, which can't be read, like keys of a newer algorithm, are skipped with a warning, so Miko
/// can publish keys of a new algorithm, before all components support it.
///
/// # Arguments
///
/// * `address` - The base URL of the Miko server.
/// * `insecure_client` - A boolean indicating whether to use an insecure client (for testing purposes).
///
/// # Returns
///
/// * `Result<JwkSet, AinariError>` - The public keys as JWKS.
pub async fn get_token_keys(address: &str, insecure_client: bool) -> Result<JwkSet, AinariError> {
    let client = prepare_client_with_timeout(address, insecure_client, TOKEN_SYNC_TIMEOUT);
    let url = format!("{address}/v1alpha/token/keys");

    let response = client.get(url).send().await;

    let raw: RawJwkSet = handle_response(response, "token-keys", "").await?;
    let keys = raw
        .keys
        .into_iter()
        .filter_map(|key| match serde_json::from_value::<Jwk>(key.clone()) {
            Ok(jwk) => Some(jwk),
            Err(e) => {
                log::warn!("Skipped unsupported token-key of Miko '{key}': {e}");
                None
            }
        })
        .collect();
    Ok(JwkSet { keys })
}

/// JWKS, whose keys are not read yet, so a single unsupported key doesn't fail the whole set.
#[derive(serde::Deserialize)]
struct RawJwkSet {
    keys: Vec<serde_json::Value>,
}

/// Requests the revocation-state of Miko, with which the tokens are verified.
///
/// # Arguments
///
/// * `address` - The base URL of the internal connection of the Miko server.
/// * `internal_api_key` - The internal API-key, which protects the internal endpoint.
/// * `revision` - The revision of the state, which the caller already has, if any.
/// * `insecure_client` - A boolean indicating whether to use an insecure client (for testing purposes).
///
/// # Returns
///
/// * `Ok(Some(TokenStateResp))` - The current state.
/// * `Ok(None)` - The state is still the one of the given revision.
/// * `Err(AinariError)` - The state could not be requested.
pub async fn get_token_state(
    address: &str,
    internal_api_key: &Secret,
    revision: Option<&str>,
    insecure_client: bool,
) -> Result<Option<TokenStateResp>, AinariError> {
    let client = prepare_client_with_timeout(address, insecure_client, TOKEN_SYNC_TIMEOUT);
    // the revision is a hex-string, so it needs no encoding
    let url = match revision {
        Some(revision) => format!("{address}/v1alpha/token/state/internal?revision={revision}"),
        None => format!("{address}/v1alpha/token/state/internal"),
    };

    let response = client
        .get(url)
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await;

    if matches!(&response, Ok(resp) if resp.status() == StatusCode::NOT_MODIFIED) {
        return Ok(None);
    }
    handle_response_with_limit(response, "token-state", "", TOKEN_STATE_LIMIT)
        .await
        .map(Some)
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
    let client = prepare_client(address, insecure_client);
    let url = format!("{address}/v1alpha/token");

    let body = TokenRenewReq { project_id: None };
    let json_str = serde_json::to_string(&body).unwrap();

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
    let client = prepare_client(address, insecure_client);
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
