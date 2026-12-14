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

//! Local verification of the access-tokens of miko.
//!
//! The components don't ask miko for every request anymore. They verify the signature of the
//! tokens with the public keys of miko and check them against the revocation-state of miko,
//! which a background-task requests every `sync_interval` seconds.

use futures::future::{Either, select};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use std::collections::{HashMap, HashSet};
use std::fmt::{Debug, Formatter};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

use ainari_api_structs::auth_structs::{Jwk, JwkSet, TokenAlgorithm, TokenClaims, TokenStateResp};
use ainari_api_structs::user_context::UserContext;
use ainari_clients::auth::{get_token_keys, get_token_state};
use ainari_common::secret::Secret;

/// Issuer of all tokens
const ISSUER: &str = "miko";
/// Tolerance in seconds for the expiration time, like in miko
const LEEWAY: u64 = 30;
/// Interval, in which the public keys are requested again
const KEYS_REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Minimal time between two requests of the keys because of a token with an unknown key
const MIN_KEYS_REFETCH_INTERVAL: Duration = Duration::from_secs(30);
/// Interval of the retries, while the keys or the state are not available yet
const RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// The state is outdated, when it wasn't synced for this number of sync-intervals
const OUTDATED_AFTER_INTERVALS: u32 = 3;

/// Result of a successful verification of a token.
#[derive(Debug, Clone)]
pub struct VerifiedToken {
    /// Content of the token together with the token itself
    pub context: UserContext,
    /// True, if the project of the token is locked
    pub project_locked: bool,
    /// True, if the revocation-state couldn't be synced for a while, so new locks and revocations
    /// may be unknown
    pub state_outdated: bool,
}

/// Reason, why a token was not accepted.
#[derive(Debug, Clone, PartialEq)]
pub enum VerifyError {
    /// The token is invalid, expired or revoked
    Unauthorized(String),
    /// The token can't be verified at the moment, because the keys or the state of miko are not
    /// available yet
    Unavailable(String),
}

/// State of the verifier, which is replaced by the background-task.
#[derive(Default)]
struct VerifierState {
    /// Public keys of miko by their ID, together with the only algorithm, which is accepted for
    /// the key
    keys: HashMap<String, (Algorithm, DecodingKey)>,
    /// Time of the last successful request of the keys
    keys_fetched_at: Option<Instant>,
    /// Revocation-state of miko
    state: Option<TokenStateResp>,
    /// IDs of the ended sessions of `state`, for a fast lookup
    revoked_sessions: HashSet<String>,
    /// IDs of the locked projects of `state`, for a fast lookup
    locked_projects: HashSet<String>,
    /// Time of the last successful request of the state, also if it was unchanged
    state_synced_at: Option<Instant>,
}

/// Verifies the access-tokens of miko locally.
pub struct TokenVerifier {
    /// Address of miko, which has to reach its internal endpoints
    miko_address: String,
    /// Internal API-key for the request of the state
    internal_api_key: Secret,
    /// Skip the verification of the certificate of miko
    skip_tls_verification: bool,
    /// Keys and state, which are read by the requests and replaced by the background-task
    state: RwLock<VerifierState>,
    /// Set, when a token with an unknown key was seen, so the keys are requested again
    keys_requested: AtomicBool,
    /// Wakes up the background-task for a new request of the keys
    wake_up: Notify,
}

impl Debug for TokenVerifier {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenVerifier")
            .field("miko_address", &self.miko_address)
            .finish_non_exhaustive()
    }
}

impl TokenVerifier {
    /// Creates a new verifier without keys and state. They are requested by the background-task,
    /// which is started with `start`.
    ///
    /// # Arguments
    ///
    /// * `miko_address` - Address of miko, which has to reach its internal endpoints
    /// * `internal_api_key` - Internal API-key for the request of the state
    /// * `skip_tls_verification` - Skip the verification of the certificate of miko
    ///
    /// # Returns
    ///
    /// The new verifier.
    pub fn new(miko_address: &str, internal_api_key: &Secret, skip_tls_verification: bool) -> Self {
        TokenVerifier {
            miko_address: miko_address.to_string(),
            internal_api_key: internal_api_key.clone(),
            skip_tls_verification,
            state: RwLock::new(VerifierState::default()),
            keys_requested: AtomicBool::new(false),
            wake_up: Notify::new(),
        }
    }

    /// Starts the background-task, which requests the keys and the state from miko. It has to be
    /// called within the runtime of the http-server and runs, until the runtime is stopped.
    pub fn start(self: &Arc<Self>) {
        let verifier = self.clone();
        actix_rt::spawn(async move { verifier.run().await });
    }

    /// Loop of the background-task.
    async fn run(&self) {
        log::info!(
            "Start token-verification with the keys of miko '{}'",
            self.miko_address
        );
        loop {
            self.sync_keys_if_needed().await;
            self.sync_state().await;

            let interval = self.next_sync_interval();
            let sleep = pin!(actix_rt::time::sleep(interval));
            let wake_up = pin!(self.wake_up.notified());
            if let Either::Right(_) = select(sleep, wake_up).await {
                log::debug!("Request the keys of miko again, because of an unknown key");
            }
        }
    }

    /// Returns the time until the next sync, which is the `sync_interval` of miko, or a short
    /// retry-interval, as long as the keys or the state are missing.
    fn next_sync_interval(&self) -> Duration {
        let state = self.state.read().expect("lock poisoned");
        match &state.state {
            Some(token_state) if !state.keys.is_empty() => {
                Duration::from_secs(token_state.sync_interval.max(1))
            }
            _ => RETRY_INTERVAL,
        }
    }

    /// Requests the keys of miko, if there are none yet, if they are old, or if a token with an
    /// unknown key was seen.
    async fn sync_keys_if_needed(&self) {
        let fetched_at = self.state.read().expect("lock poisoned").keys_fetched_at;
        let needed = match fetched_at {
            None => true,
            Some(fetched_at) => {
                fetched_at.elapsed() >= KEYS_REFRESH_INTERVAL
                    || (self.keys_requested.load(Ordering::Relaxed)
                        && fetched_at.elapsed() >= MIN_KEYS_REFETCH_INTERVAL)
            }
        };
        if !needed {
            return;
        }

        match get_token_keys(&self.miko_address, self.skip_tls_verification).await {
            Ok(jwks) => {
                let keys = decoding_keys(&jwks);
                let mut state = self.state.write().expect("lock poisoned");
                if keys.is_empty() {
                    log::error!("Miko published no usable token-keys");
                } else {
                    state.keys = keys;
                }
                state.keys_fetched_at = Some(Instant::now());
                self.keys_requested.store(false, Ordering::Relaxed);
            }
            Err(e) => log::warn!("Failed to get the token-keys of miko: {e}"),
        }
    }

    /// Requests the revocation-state of miko. If miko can't be reached, the last state is kept.
    async fn sync_state(&self) {
        let revision = self
            .state
            .read()
            .expect("lock poisoned")
            .state
            .as_ref()
            .map(|state| state.revision.clone());

        let result = get_token_state(
            &self.miko_address,
            &self.internal_api_key,
            revision.as_deref(),
            self.skip_tls_verification,
        )
        .await;

        let mut state = self.state.write().expect("lock poisoned");
        match result {
            Ok(Some(token_state)) => {
                log::debug!("Got new token-state '{}' of miko", token_state.revision);
                state.revoked_sessions = token_state.revoked_sessions.iter().cloned().collect();
                state.locked_projects = token_state.locked_projects.iter().cloned().collect();
                state.state = Some(token_state);
                state.state_synced_at = Some(Instant::now());
            }
            Ok(None) => state.state_synced_at = Some(Instant::now()),
            Err(e) => {
                if state.is_outdated() {
                    log::warn!(
                        "Failed to get the token-state of miko, which is outdated now, so the \
                         writes of users are rejected: {e}"
                    );
                } else {
                    log::warn!("Failed to get the token-state of miko: {e}");
                }
            }
        }
    }

    /// Verifies an access-token of miko.
    ///
    /// The token has to be signed by a known key of miko with the algorithm of this key, has to
    /// be issued by miko and must not be expired. Its session must not be ended, its token
    /// version must not be older than the one of the user, and its user and project must not be
    /// deleted after the token was created.
    ///
    /// # Arguments
    ///
    /// * `token` - The access-token
    ///
    /// # Returns
    ///
    /// The content of the token together with the lock of its project, or the reason, why the
    /// token is not accepted.
    pub fn verify(&self, token: &str) -> Result<VerifiedToken, VerifyError> {
        let invalid = || VerifyError::Unauthorized("Invalid token".to_string());
        let state = self.state.read().expect("lock poisoned");

        if state.keys.is_empty() {
            return Err(VerifyError::Unavailable(
                "The keys of miko are not available yet, so tokens can't be verified".to_string(),
            ));
        }

        // the algorithm is taken from the key and only compared with the header, so a token can't
        // select another algorithm for a key by itself
        let header = decode_header(token).map_err(|_| invalid())?;
        let Some((algorithm, key)) = header.kid.as_ref().and_then(|kid| state.keys.get(kid)) else {
            self.request_keys(&state);
            return Err(invalid());
        };
        if header.alg != *algorithm {
            return Err(invalid());
        }

        let mut validation = Validation::new(*algorithm);
        validation.leeway = LEEWAY;
        validation.set_issuer(&[ISSUER]);
        validation.set_required_spec_claims(&["exp", "iss"]);
        let claims = decode::<TokenClaims>(token, key, &validation)
            .map_err(|e| match e.kind() {
                jsonwebtoken::errors::ErrorKind::ExpiredSignature => {
                    VerifyError::Unauthorized("Token expired".to_string())
                }
                _ => invalid(),
            })?
            .claims;

        let Some(token_state) = &state.state else {
            return Err(VerifyError::Unavailable(
                "The token-state of miko is not available yet, so tokens can't be verified"
                    .to_string(),
            ));
        };
        check_against_state(&claims, token_state, &state.revoked_sessions)?;

        Ok(VerifiedToken {
            project_locked: state.locked_projects.contains(&claims.project_id),
            state_outdated: state.is_outdated(),
            context: UserContext {
                token: token.to_string(),
                user_id: claims.user_id,
                project_id: claims.project_id,
                is_admin: claims.is_admin,
                project_role: claims.project_role,
            },
        })
    }

    /// Wakes up the background-task to request the keys again, because a token with an unknown
    /// key was seen, which can be signed by a new key of miko. This is done at most once per
    /// `MIN_KEYS_REFETCH_INTERVAL`, so tokens with made-up keys don't cause more requests.
    fn request_keys(&self, state: &VerifierState) {
        let refetch_allowed = state
            .keys_fetched_at
            .is_some_and(|fetched_at| fetched_at.elapsed() >= MIN_KEYS_REFETCH_INTERVAL);
        if refetch_allowed && !self.keys_requested.swap(true, Ordering::Relaxed) {
            self.wake_up.notify_one();
        }
    }
}

impl VerifierState {
    /// Checks, if the state couldn't be synced for more than `OUTDATED_AFTER_INTERVALS`
    /// sync-intervals, so new locks and revocations may be missing.
    fn is_outdated(&self) -> bool {
        match (&self.state, self.state_synced_at) {
            (Some(state), Some(synced_at)) => {
                let interval = Duration::from_secs(state.sync_interval.max(1));
                synced_at.elapsed() > interval * OUTDATED_AFTER_INTERVALS
            }
            _ => true,
        }
    }
}

/// Checks the claims of a token against the revocation-state of miko.
///
/// # Arguments
///
/// * `claims` - The claims of the token, whose signature was already verified
/// * `state` - The revocation-state
/// * `revoked_sessions` - The ended sessions of the state
///
/// # Returns
///
/// Ok(()) if the token is not revoked, or the reason, why it is revoked.
fn check_against_state(
    claims: &TokenClaims,
    state: &TokenStateResp,
    revoked_sessions: &HashSet<String>,
) -> Result<(), VerifyError> {
    let rejected = |msg: &str| Err(VerifyError::Unauthorized(msg.to_string()));

    if revoked_sessions.contains(&claims.sid) {
        return rejected("Session of the token was ended");
    }
    // a token with a newer version than the state is accepted, because the state can be older
    // than a token, which was refreshed directly after a change
    let current_version = state
        .token_versions
        .get(&claims.user_id)
        .copied()
        .unwrap_or(0);
    if claims.tv < current_version {
        return rejected(
            "Admin-flag, projects or roles of the user were changed, the token has to be refreshed",
        );
    }
    let deleted_since = |deleted_at: Option<&i64>| {
        deleted_at.is_some_and(|deleted_at| claims.iat as i64 <= *deleted_at)
    };
    if deleted_since(state.deleted_users.get(&claims.user_id)) {
        return rejected("User of the token doesn't exist anymore");
    }
    if deleted_since(state.deleted_projects.get(&claims.project_id)) {
        return rejected("Project of the token doesn't exist anymore");
    }

    Ok(())
}

/// Builds the keys for the verification from the JWKS of miko.
///
/// Every key is bound to the algorithm of its JWK, and the type and curve of the key have to
/// match it. Other keys are skipped with a warning.
///
/// # Arguments
///
/// * `jwks` - The JWKS of miko
///
/// # Returns
///
/// The keys by their ID together with their algorithm.
fn decoding_keys(jwks: &JwkSet) -> HashMap<String, (Algorithm, DecodingKey)> {
    jwks.keys
        .iter()
        .filter_map(|jwk| match decoding_key(jwk) {
            Ok(key) => Some((jwk.kid.clone(), key)),
            Err(e) => {
                log::warn!("Skipped token-key '{}' of miko: {e}", jwk.kid);
                None
            }
        })
        .collect()
}

/// Builds the key for the verification of a single JWK.
///
/// # Arguments
///
/// * `jwk` - The public key
///
/// # Returns
///
/// The key together with its algorithm, or the reason, why it can't be used.
fn decoding_key(jwk: &Jwk) -> Result<(Algorithm, DecodingKey), String> {
    let mismatch = || format!("Key doesn't match the algorithm {:?}", jwk.alg);
    let key = match jwk.alg {
        TokenAlgorithm::ES384 => match (jwk.kty.as_str(), jwk.crv.as_deref(), &jwk.x, &jwk.y) {
            ("EC", Some("P-384"), Some(x), Some(y)) => DecodingKey::from_ec_components(x, y),
            _ => return Err(mismatch()),
        },
        TokenAlgorithm::EdDSA => match (jwk.kty.as_str(), jwk.crv.as_deref(), &jwk.x) {
            ("OKP", Some("Ed25519"), Some(x)) => DecodingKey::from_ed_components(x),
            _ => return Err(mismatch()),
        },
        TokenAlgorithm::RS512 => match (jwk.kty.as_str(), &jwk.n, &jwk.e) {
            ("RSA", Some(n), Some(e)) => DecodingKey::from_rsa_components(n, e),
            _ => return Err(mismatch()),
        },
    }
    .map_err(|e| format!("Invalid key: {e}"))?;

    let algorithm = match jwk.alg {
        TokenAlgorithm::ES384 => Algorithm::ES384,
        TokenAlgorithm::EdDSA => Algorithm::EdDSA,
        TokenAlgorithm::RS512 => Algorithm::RS512,
    };
    Ok((algorithm, key))
}
