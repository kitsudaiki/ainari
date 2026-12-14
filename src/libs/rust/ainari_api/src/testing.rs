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

//! Fake miko for the tests of the components, which serves the keys and the revocation-state of
//! miko and creates valid tokens.

use actix_web::dev::ServerHandle;
use actix_web::{App, HttpRequest, HttpResponse, HttpServer, web};
use jsonwebtoken::jwk::{self, AlgorithmParameters, ThumbprintHash};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use ainari_api_structs::auth_structs::{Jwk, JwkSet, TokenAlgorithm, TokenClaims, TokenStateResp};

/// Private key of the fake miko
const SIGNING_KEY: &str = include_str!("test_keys/p384.pem");
/// Another private key, whose public key is not published by the fake miko
const OTHER_KEY: &str = include_str!("test_keys/p384_other.pem");

/// Fake miko on a free local port.
pub struct FakeMiko {
    /// Address of the fake miko
    pub address: String,
    key: EncodingKey,
    kid: String,
    state: Arc<Mutex<TokenStateResp>>,
    handle: ServerHandle,
}

/// Keys and state, which are served by the fake miko.
struct Served {
    jwks: JwkSet,
    state: Arc<Mutex<TokenStateResp>>,
    internal_api_key: String,
}

/// Returns the current time as unix-timestamp in seconds.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Returns the public key of a private key as JWK, like miko publishes it.
fn public_jwk(key: &EncodingKey) -> Jwk {
    let jwk = jwk::Jwk::from_encoding_key(key, Algorithm::ES384).unwrap();
    let kid = jwk.thumbprint(ThumbprintHash::SHA256).unwrap();
    let AlgorithmParameters::EllipticCurve(params) = jwk.algorithm else {
        panic!("not an EC key");
    };
    Jwk {
        kty: "EC".to_string(),
        crv: Some("P-384".to_string()),
        x: Some(params.x),
        y: Some(params.y),
        n: None,
        e: None,
        kid,
        alg: TokenAlgorithm::ES384,
        key_use: "sig".to_string(),
    }
}

/// Serves the keys of the fake miko.
async fn get_keys(served: web::Data<Served>) -> HttpResponse {
    HttpResponse::Ok().json(&served.jwks)
}

/// Serves the revocation-state of the fake miko, which is protected by the internal API-key.
async fn get_state(req: HttpRequest, served: web::Data<Served>) -> HttpResponse {
    let api_key = req
        .headers()
        .get("X-Internal-API-Key")
        .and_then(|value| value.to_str().ok());
    if api_key != Some(served.internal_api_key.as_str()) {
        return HttpResponse::Unauthorized().finish();
    }

    let state = served.state.lock().unwrap().clone();
    let known_revision =
        web::Query::<std::collections::HashMap<String, String>>::from_query(req.query_string())
            .ok()
            .and_then(|query| query.get("revision").cloned());
    if known_revision.as_deref() == Some(state.revision.as_str()) {
        return HttpResponse::NotModified().finish();
    }
    HttpResponse::Ok().json(state)
}

impl FakeMiko {
    /// Starts a fake miko, which syncs every second. It has to be called within an actix-runtime.
    ///
    /// # Arguments
    ///
    /// * `internal_api_key` - The internal API-key, which the fake miko expects
    ///
    /// # Returns
    ///
    /// The running fake miko.
    pub fn start(internal_api_key: &str) -> Self {
        let key = EncodingKey::from_ec_pem(SIGNING_KEY.as_bytes()).unwrap();
        let jwk = public_jwk(&key);
        let state = Arc::new(Mutex::new(TokenStateResp {
            revision: "0".to_string(),
            sync_interval: 1,
            ..Default::default()
        }));
        let served = web::Data::new(Served {
            jwks: JwkSet {
                keys: vec![jwk.clone()],
            },
            state: state.clone(),
            internal_api_key: internal_api_key.to_string(),
        });

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = HttpServer::new(move || {
            App::new()
                .app_data(served.clone())
                .route("/v1alpha/token/keys", web::get().to(get_keys))
                .route("/v1alpha/token/state/internal", web::get().to(get_state))
        })
        .workers(1)
        .listen(listener)
        .unwrap()
        .run();
        let handle = server.handle();
        actix_rt::spawn(server);

        FakeMiko {
            address,
            key,
            kid: jwk.kid,
            state,
            handle,
        }
    }

    /// Stops the fake miko, like a miko, which is not reachable anymore.
    pub async fn stop(&self) {
        self.handle.stop(true).await;
    }

    /// Returns the claims of a valid token of a member of a project, which expires in a minute.
    ///
    /// # Arguments
    ///
    /// * `user_id` - The user of the token
    /// * `project_id` - The project of the token
    ///
    /// # Returns
    ///
    /// The claims.
    pub fn claims(&self, user_id: &str, project_id: &str) -> TokenClaims {
        TokenClaims {
            user_id: user_id.to_string(),
            project_id: project_id.to_string(),
            is_admin: false.to_string(),
            project_role: "member".to_string(),
            exp: now() + 60,
            iat: now(),
            iss: "miko".to_string(),
            tv: 0,
            jti: "test-token".to_string(),
            sid: "test-session".to_string(),
        }
    }

    /// Signs a token with the key of the fake miko.
    ///
    /// # Arguments
    ///
    /// * `claims` - The claims of the token
    ///
    /// # Returns
    ///
    /// The token.
    pub fn sign(&self, claims: &TokenClaims) -> String {
        let mut header = Header::new(Algorithm::ES384);
        header.kid = Some(self.kid.clone());
        encode(&header, claims, &self.key).unwrap()
    }

    /// Signs a token with a key, which is not published by the fake miko, but with the ID of its
    /// own key.
    ///
    /// # Arguments
    ///
    /// * `claims` - The claims of the token
    ///
    /// # Returns
    ///
    /// The token.
    pub fn sign_with_other_key(&self, claims: &TokenClaims) -> String {
        let other_key = EncodingKey::from_ec_pem(OTHER_KEY.as_bytes()).unwrap();
        let mut header = Header::new(Algorithm::ES384);
        header.kid = Some(self.kid.clone());
        encode(&header, claims, &other_key).unwrap()
    }

    /// Returns a valid token of a member of a project.
    ///
    /// # Arguments
    ///
    /// * `user_id` - The user of the token
    /// * `project_id` - The project of the token
    ///
    /// # Returns
    ///
    /// The token.
    pub fn token(&self, user_id: &str, project_id: &str) -> String {
        self.sign(&self.claims(user_id, project_id))
    }

    /// Changes the revocation-state of the fake miko, which gets a new revision.
    ///
    /// # Arguments
    ///
    /// * `change` - The change of the state
    pub fn change_state(&self, change: impl FnOnce(&mut TokenStateResp)) {
        let mut state = self.state.lock().unwrap();
        change(&mut state);
        let revision: u64 = state.revision.parse().unwrap_or(0);
        state.revision = (revision + 1).to_string();
    }
}
