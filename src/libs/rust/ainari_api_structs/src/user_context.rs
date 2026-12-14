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

use actix_web::dev::Payload;
use actix_web::http::Error;
use actix_web::{FromRequest, HttpRequest};
use apistos::ApiSecurity;
use base64::{Engine as _, engine::general_purpose};
use futures::future::{Ready, ready};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use ainari_common::enums::ProjectRole;
use ainari_common::functions::split_bearer_token;

#[derive(ApiSecurity, Debug, Serialize, Deserialize, Clone, JsonSchema)]
#[openapi_security(scheme(security_type(http(scheme = "bearer", bearer_format = "JWT"))))]
pub struct UserContext {
    #[serde(default = "default_token")]
    pub token: String,
    pub user_id: String,
    pub project_id: String,
    pub is_admin: String,
    pub project_role: String,
}

impl UserContext {
    /// Reads the payload of a token of miko into a context, like the endpoints get it.
    ///
    /// The signature is not checked, so this must only be used for tokens, which come directly
    /// from miko, like the tokens of a job-session.
    ///
    /// # Arguments
    ///
    /// * `token` - The token
    ///
    /// # Returns
    ///
    /// The context together with the token, or an error, if the token can't be read.
    pub fn from_token(token: &str) -> Result<UserContext, String> {
        decode_jwt_payload(token).map_err(|e| format!("Invalid token: {e}"))
    }

    /// Checks if the context is only allowed to read entries.
    ///
    /// Observers of a project can only read, as long as they are not admins of the whole system.
    ///
    /// # Returns
    ///
    /// True, if any adding, updating or deleting of entries has to be blocked, else false.
    pub fn is_read_only(&self) -> bool {
        self.is_admin != true.to_string() && self.project_role == ProjectRole::Observer.as_str()
    }
}

/// Default for the token-field, which is not part of the payload of the jwt itself, but filled
/// in afterwards.
fn default_token() -> String {
    "".to_owned()
}

/// Reads the payload of a jwt into a `UserContext`.
///
/// The signature is deliberately not checked here: that is already done by the middleware, before
/// the request reaches an endpoint, so this only unpacks the values again.
///
/// # Arguments
///
/// * `token` - The raw jwt in its `header.payload.signature`-form
///
/// # Returns
///
/// * `Ok(UserContext)` - The decoded payload together with the token itself.
/// * `Err(...)` - The token has not three parts, or its payload is no valid base64 or json.
fn decode_jwt_payload(token: &str) -> Result<UserContext, Box<dyn std::error::Error>> {
    // split into parts: header.payload.signature
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err("Invalid token format".into());
    }

    // decode the payload (2nd part)
    let decoded = general_purpose::URL_SAFE_NO_PAD.decode(parts[1])?;
    let mut context: UserContext = serde_json::from_slice(&decoded)?;
    context.token = token.to_owned();

    Ok(context)
}

impl FromRequest for UserContext {
    type Error = Error;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _payload: &mut Payload) -> Self::Future {
        let mut token: &str = "";
        match req.headers().get("Authorization") {
            Some(value) => match split_bearer_token(value.to_str().unwrap_or("")) {
                Some(val) => token = val,
                None => {
                    log::debug!("Invalid token format");
                }
            },
            _ => {
                log::debug!("Invalid or missing Authorization-header.");
            }
        }

        match decode_jwt_payload(token) {
            Ok(context) => ready(Ok(context)),
            Err(_) => {
                // requests without a jwt are only let through by the middleware for the internal
                // endpoints, which are protected by the internal api-key instead. Their context must
                // not be read-only, because they have to write into the database.
                ready(Ok(UserContext {
                    token: "".to_string(),
                    user_id: "".to_string(),
                    project_id: "".to_string(),
                    is_admin: false.to_string(),
                    project_role: ProjectRole::Member.to_string(),
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_context(is_admin: bool, project_role: ProjectRole) -> UserContext {
        UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            is_admin: is_admin.to_string(),
            project_role: project_role.to_string(),
        }
    }

    #[test]
    fn test_is_read_only() {
        // only an observer, who is not admin, is restricted to reading
        assert!(new_context(false, ProjectRole::Observer).is_read_only());

        assert!(!new_context(true, ProjectRole::Observer).is_read_only());
        assert!(!new_context(false, ProjectRole::Member).is_read_only());
        assert!(!new_context(false, ProjectRole::Admin).is_read_only());
        assert!(!new_context(true, ProjectRole::Admin).is_read_only());
    }
}
