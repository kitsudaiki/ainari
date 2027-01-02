// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use validator::Validate;

use crate::user_context::UserContext;

use ainari_common::secret::Secret;

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct UserTokenResp {
    pub access_token: String,
    pub token_type: String,
    /// Lifetime of the access-token in seconds
    pub expires: u64,
    /// New refresh-token of the session, which replaces the one before
    pub refresh_token: String,
    /// Seconds until the end of the session, after which a new login is required
    pub session_expires: u64,
}

/// Response of `POST /v1alpha/token`: the tokens of a new session, or the challenge of the second
/// step of a login with multi-factor authentication. Clients distinguish both by `mfa_token`.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
#[serde(untagged)]
pub enum CreateTokenResp {
    Tokens(UserTokenResp),
    MfaChallenge(MfaChallengeResp),
}

/// Second step of a login of a user with multi-factor authentication, which is returned instead
/// of the tokens, after the passphrase was verified.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct MfaChallengeResp {
    /// Token for the second step, which is only valid for this login
    pub mfa_token: Secret,
    /// Accepted second factors: the kind of the method, like `totp`, and `recovery_code`. Empty,
    /// if an enrollment is required.
    pub mfa_methods: Vec<String>,
    /// true, if the user has no method yet, but the multi-factor authentication is required, so
    /// the enrollment has to be done with `/v1alpha/token/mfa/{kind}` first
    pub mfa_enrollment_required: bool,
    /// Lifetime of the mfa-token in seconds
    pub expires: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct MfaLoginEnrollReq {
    /// mfa-token of the login, which requires the enrollment
    #[validate(length(min = 1, max = 512))]
    pub mfa_token: Secret,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct MfaLoginConfirmReq {
    /// mfa-token of the login, which requires the enrollment
    #[validate(length(min = 1, max = 512))]
    pub mfa_token: Secret,
    /// First one-time-password of the authenticator app
    #[validate(length(min = 6, max = 10))]
    pub otp: Secret,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct MfaLoginEnrollResp {
    /// Recovery-codes, which are only shown once and each of them can be used once instead of a
    /// one-time-password
    pub recovery_codes: Vec<Secret>,
    /// Tokens of the new session of the login
    pub tokens: UserTokenResp,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct JobSessionReq {
    /// Project of the job. If not set, the project of the token of the request is used.
    #[validate(length(min = 4, max = 127))]
    pub project_id: Option<String>,
    /// Description of the job, like the component and the ID of the job
    #[validate(length(min = 1, max = 1024))]
    pub description: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct TokenRevokeReq {
    /// Refresh-token of the session, which should be ended
    #[validate(length(min = 1, max = 512))]
    pub refresh_token: String,
}

#[derive(Debug, Deserialize, Validate)]
pub struct OAuth2Request {
    pub token_format: String,
    /// `client_credentials` for a login, `refresh_token` for a refresh, `mfa_otp` and
    /// `mfa_recovery_code` for the second step of a login with multi-factor authentication
    pub grant_type: String,
    /// ID of the user, only for a login
    #[validate(length(min = 4, max = 127))]
    pub client_id: Option<String>,
    /// Passphrase of the user, only for a login
    #[validate(length(min = 8, max = 4096))]
    pub client_secret: Option<String>,
    /// Refresh-token of the session, only for a refresh
    #[validate(length(min = 1, max = 512))]
    pub refresh_token: Option<String>,
    /// Project, for which the token is created. If not set, the default-project of the user is
    /// used for a login and the current project of the session for a refresh.
    #[validate(length(min = 4, max = 127))]
    pub project_id: Option<String>,
    /// mfa-token of the first step of the login, only for `mfa_otp` and `mfa_recovery_code`
    #[validate(length(min = 1, max = 512))]
    pub mfa_token: Option<String>,
    /// One-time-password of the authenticator app, only for `mfa_otp`
    #[validate(length(min = 6, max = 10))]
    pub otp: Option<String>,
    /// One of the unused recovery-codes, only for `mfa_recovery_code`
    #[validate(length(min = 1, max = 64))]
    pub recovery_code: Option<String>,
    // pub username: Option<String>,
    // pub password: Option<String>,
    // pub scope: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct UserTokenValidateResp {
    pub context: UserContext,
    /// true, if the project of the token is locked by a backup or restore, so the user can only
    /// read its resources. It is not part of the token itself, because the lock changes, while the
    /// token is valid.
    #[serde(default)]
    pub project_locked: bool,
}

/// Content of the access-tokens of miko (JWT claims).
///
/// The endpoints read only the fields of `UserContext` from the token. The other claims are only
/// needed for the validation of the token.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TokenClaims {
    pub user_id: String,
    pub project_id: String,
    pub is_admin: String,
    pub project_role: String,
    /// Expiration time (as UTC timestamp in seconds)
    pub exp: u64,
    /// Issued at time (as UTC timestamp in seconds)
    pub iat: u64,
    /// Issuer of the token, always `miko`
    pub iss: String,
    /// Token version of the user at the creation of the token. Tokens with an older version than
    /// the current one of the user are rejected.
    pub tv: i64,
    /// Random ID of the token, only for the correlation of logs
    pub jti: String,
    /// ID of the session, to which the token belongs. The token is rejected, when the session is
    /// ended.
    pub sid: String,
}

/// Revocation-state of miko, with which the other components verify the tokens themselves.
///
/// All timestamps are unix-timestamps in seconds. The maps and lists are sorted, so the same state
/// always gives the same `revision`.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, JsonSchema, ApiComponent,
)]
pub struct TokenStateResp {
    /// Hash over the state, which changes with every change of the state. It is the same on all
    /// replicas of miko.
    pub revision: String,
    /// Seconds between two requests of the state by the components
    pub sync_interval: u64,
    /// Token versions of the users, only for users with a version > 0. Tokens with an older
    /// `tv` are rejected.
    pub token_versions: BTreeMap<String, i64>,
    /// IDs of the ended sessions, until their maximal lifetime has passed
    pub revoked_sessions: Vec<String>,
    /// Deleted users with the time of their deletion. Tokens with `iat` <= this time are rejected.
    pub deleted_users: BTreeMap<String, i64>,
    /// Deleted projects with the time of their deletion. Tokens with `iat` <= this time are
    /// rejected.
    pub deleted_projects: BTreeMap<String, i64>,
    /// IDs of the locked projects, whose users can only read
    pub locked_projects: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct TokenStateQuery {
    /// Revision, which the component already has. If the state is still the same, the response
    /// is `304` without body.
    pub revision: Option<String>,
}

/// Algorithm, with which miko signs the tokens. Only asymmetric algorithms are supported, so the
/// components can verify the tokens without being able to create them.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, JsonSchema, Default)]
pub enum TokenAlgorithm {
    /// ECDSA with P-384 and SHA-384
    #[default]
    ES384,
    /// EdDSA with Ed25519
    EdDSA,
    /// RSASSA-PKCS1-v1_5 with SHA-512, only with keys of at least 4096 bits
    RS512,
}

/// Public key, with which the tokens of miko can be verified, as JSON Web Key (RFC 7517). The
/// key-specific fields depend on `kty`: `crv`, `x` and `y` for `EC` and `n` and `e` for `RSA`
/// (RFC 7518), `crv` and `x` for `OKP` (RFC 8037).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, JsonSchema, ApiComponent)]
pub struct Jwk {
    /// Key type, `EC`, `OKP` or `RSA`
    pub kty: String,
    /// Curve of an `EC` or `OKP` key, `P-384` or `Ed25519`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crv: Option<String>,
    /// x-coordinate (`EC`) or public key (`OKP`), base64url-encoded without padding
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    /// y-coordinate of an `EC` key, base64url-encoded without padding
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<String>,
    /// Modulus of an `RSA` key, base64url-encoded without padding
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<String>,
    /// Exponent of an `RSA` key, base64url-encoded without padding
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e: Option<String>,
    /// ID of the key, which is the RFC 7638 thumbprint of the public key. It is also in the header
    /// of every token, which was signed with the key.
    pub kid: String,
    /// Algorithm of the tokens, which are signed with this key. A token with another algorithm in
    /// its header is never accepted with this key.
    pub alg: TokenAlgorithm,
    /// Usage of the key, always `sig`
    #[serde(rename = "use")]
    pub key_use: String,
}

/// All public keys, with which the tokens of miko can be verified (JWKS).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, JsonSchema, ApiComponent)]
pub struct JwkSet {
    pub keys: Vec<Jwk>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct PassphraseChangeReq {
    #[validate(length(min = 8, max = 4096))]
    pub old_passphrase: Secret,
    #[validate(length(min = 8, max = 4096))]
    pub new_passphrase: Secret,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct PassphraseChangeAdminReq {
    #[validate(length(min = 4, max = 127))]
    pub user_id: String,
    #[validate(length(min = 8, max = 4096))]
    pub new_passphrase: Secret,
}
