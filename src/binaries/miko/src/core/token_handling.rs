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

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::jwk::{self, AlgorithmParameters, EllipticCurve, ThumbprintHash};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, errors::ErrorKind};
use jsonwebtoken::{EncodingKey, Header, encode};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::fs;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config;
use crate::database::auth_tombstone_table::{self, TombstoneKind};
use crate::database::project_table;
use crate::database::session_table::{self, SessionEntry};
use crate::database::user_table::{self, UserEntry};

use ainari_api_structs::auth_structs::{Jwk, JwkSet, TokenAlgorithm, TokenClaims};
use ainari_common::secret::Secret;

/// Issuer of all tokens
const ISSUER: &str = "miko";
/// Tolerance in seconds for the expiration time, to compensate small differences of the clocks
const LEEWAY: u64 = 30;
/// Minimal size of the modulus of RSA keys in bits
const MIN_RSA_KEY_BITS: usize = 4096;

/// Validates a JSON Web Token (JWT) and extracts its claims.
///
/// The token has to be signed by one of the keys of miko (see `TokenKeys::verify`).
///
/// # Arguments
///
/// * `token` - The JWT string to validate
///
/// # Returns
///
/// * `Ok(TokenClaims)` - If the token is valid
/// * `Err(String)` - If the token is invalid or expired
pub fn validate_token(token: &str) -> Result<TokenClaims, String> {
    TOKEN_KEYS.verify(token)
}

/// Returns the public keys, with which the tokens can be verified.
///
/// # Returns
///
/// The public keys as JWKS.
pub fn get_jwks() -> &'static JwkSet {
    &TOKEN_KEYS.jwks
}

/// Reads the keys from the files of the config, so miko exits at the start, if they are missing
/// or invalid, and not at the first login.
pub fn init_token_keys() {
    Lazy::force(&TOKEN_KEYS);
}

/// Checks, that the content of a valid token still matches the current state of the database.
///
/// A token is signed and valid until it expires, so without this check, a token would keep the
/// user, the project and the role, it was created for, also when they were changed or deleted
/// in the meantime. A token is rejected, as soon as
///
/// - its session was ended,
/// - the user was deleted, also if a user with the same ID was created again,
/// - the token version of the user was increased (see `user_table::bump_token_versions`), because
///   its admin-flag or its projects or roles were changed,
/// - the project was deleted, also if a project with the same ID was created again.
///
/// # Arguments
///
/// * `claims` - The content of the token, which was already validated by `validate_token`
/// * `is_renewal` - True for the renewal of a token. It reads the project and the role again from
///   the database, so only the session and the user are checked, but not the token version and the
///   project. A user, whose role was changed, can get a new token this way without a new login.
///
/// # Returns
///
/// * `Ok(())` - If the token still matches the database
/// * `Err(String)` - The reason, why the token is not valid anymore
pub fn check_token_against_database(claims: &TokenClaims, is_renewal: bool) -> Result<(), String> {
    let ended_session_msg = "Session of the token was ended".to_string();
    let session = session_table::get_session(&claims.sid).map_err(|_| ended_session_msg.clone())?;
    if session.revoked_at.is_some() || session.user_id != claims.user_id {
        return Err(ended_session_msg);
    }

    let deleted_user_msg = "User of the token doesn't exist anymore".to_string();
    let user = user_table::get_auth_user(&claims.user_id).map_err(|_| deleted_user_msg.clone())?;
    if auth_tombstone_table::is_deleted_since(TombstoneKind::User, &claims.user_id, claims.iat)
        .unwrap_or(true)
    {
        return Err(deleted_user_msg);
    }

    if is_renewal {
        return Ok(());
    }

    if claims.tv != user.token_version {
        return Err(
            "Admin-flag, projects or roles of the user were changed, the token has to be renewed"
                .to_string(),
        );
    }

    let no_access_msg = format!(
        "User has no access to the project '{}' of the token anymore",
        claims.project_id
    );
    project_table::get_auth_project(&claims.project_id).map_err(|_| no_access_msg.clone())?;
    if auth_tombstone_table::is_deleted_since(
        TombstoneKind::Project,
        &claims.project_id,
        claims.iat,
    )
    .unwrap_or(true)
    {
        return Err(no_access_msg);
    }

    Ok(())
}

/// Deletes the sessions, whose maximal lifetime has passed, and the tombstones of deleted users
/// and projects, which are not needed anymore, because all tokens, which were created before the
/// deletion, are expired. Errors are only logged.
pub fn cleanup_expired_entries() {
    if session_table::delete_expired_sessions().is_err() {
        log::warn!("Failed to delete the expired sessions");
    }
    let max_age = config::CONFIG.auth.access_token_expire_time + LEEWAY;
    if auth_tombstone_table::prune_tombstones(max_age).is_err() {
        log::warn!("Failed to delete the old tombstones of deleted users and projects");
    }
}

/// Creates a new JSON Web Token (JWT) for a user.
///
/// This function generates a signed JWT containing the user's claims. The token
/// will expire after the time specified in the configuration, but not after the end of its
/// session.
///
/// The user has to be read from the database before the role, so a token never gets the current
/// token version of the user together with an older role.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `project_id` - The unique identifier for the project
/// * `project_role` - Role of the user in the selected project
/// * `session` - The session, to which the token belongs
///
/// # Returns
///
/// * `Ok((String, u64))` - The generated JWT string and its lifetime in seconds
/// * `Err(())` - If token creation fails
pub fn create_token(
    user: &UserEntry,
    project_id: &str,
    project_role: &str,
    session: &SessionEntry,
) -> Result<(String, u64), ()> {
    // current time in seconds since UNIX epoch
    let current = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let session_end = u64::try_from(session.expires_at).unwrap_or(0);
    let expiration = (current + config::CONFIG.auth.access_token_expire_time).min(session_end);

    let claims = TokenClaims {
        user_id: user.id.clone(),
        project_id: project_id.to_string(),
        is_admin: user.is_admin.clone(),
        project_role: project_role.to_string(),
        exp: expiration,
        iat: current,
        iss: ISSUER.to_string(),
        tv: user.token_version,
        jti: uuid::Uuid::new_v4().to_string(),
        sid: session.id.clone(),
    };

    match TOKEN_KEYS.sign(&claims) {
        Ok(token) => {
            log::debug!(
                "Successfully created token '{}' of session '{}' for user-id '{}' and project-id \
                 '{project_id}'",
                claims.jti,
                session.id,
                user.id
            );
            Ok((token, expiration.saturating_sub(current)))
        }
        Err(e) => {
            log::error!("Failed to create user-token: {e}");
            Err(())
        }
    }
}

/// Converts the algorithm of the config into the one of `jsonwebtoken`.
///
/// # Arguments
///
/// * `algorithm` - The algorithm of the config
///
/// # Returns
///
/// The algorithm of `jsonwebtoken`.
fn jwt_algorithm(algorithm: TokenAlgorithm) -> Algorithm {
    match algorithm {
        TokenAlgorithm::ES384 => Algorithm::ES384,
        TokenAlgorithm::EdDSA => Algorithm::EdDSA,
        TokenAlgorithm::RS512 => Algorithm::RS512,
    }
}

/// Calculates the size of an RSA key.
///
/// # Arguments
///
/// * `modulus` - The modulus of the key, base64url-encoded without padding, like in a JWK
///
/// # Returns
///
/// * `Ok(usize)` - The size of the key in bits
/// * `Err(String)` - If the modulus is not valid base64url
fn rsa_key_bits(modulus: &str) -> Result<usize, String> {
    let modulus = URL_SAFE_NO_PAD
        .decode(modulus)
        .map_err(|_| "Invalid modulus of the RSA key".to_string())?;
    let Some(first) = modulus.iter().position(|byte| *byte != 0) else {
        return Ok(0);
    };
    Ok((modulus.len() - first) * 8 - modulus[first].leading_zeros() as usize)
}

/// Keys, with which the tokens are signed and verified.
pub struct TokenKeys {
    /// Private key, with which new tokens are signed
    signing_key: EncodingKey,
    /// Algorithm of the new tokens
    signing_algorithm: Algorithm,
    /// ID of the signing key, which is written into the header of every new token
    signing_kid: String,
    /// All keys, with which tokens are accepted, by their ID, together with the only algorithm,
    /// which is accepted for the key
    decoding_keys: HashMap<String, (Algorithm, DecodingKey)>,
    /// Public keys of `decoding_keys`, as they are published
    jwks: JwkSet,
}

impl TokenKeys {
    /// Creates the keys for the signing and the verification of tokens.
    ///
    /// # Arguments
    ///
    /// * `signing_key_pem` - Private key in PKCS#8 PEM format, with which the tokens are signed.
    ///   Its public key is also used for the verification.
    /// * `signing_algorithm` - Algorithm of the tokens, which has to match the type of the
    ///   signing-key
    /// * `verification_keys` - Additional public keys in PEM format with their algorithm, which
    ///   are only used for the verification
    ///
    /// # Returns
    ///
    /// * `Ok(TokenKeys)` - The keys
    /// * `Err(String)` - If one of the keys is invalid or doesn't match its algorithm
    pub fn new(
        signing_key_pem: &[u8],
        signing_algorithm: TokenAlgorithm,
        verification_keys: &[(Vec<u8>, TokenAlgorithm)],
    ) -> Result<Self, String> {
        let invalid_signing_key = |e| format!("Invalid {signing_algorithm:?} signing-key: {e}");
        let signing_key = match signing_algorithm {
            TokenAlgorithm::ES384 => EncodingKey::from_ec_pem(signing_key_pem),
            TokenAlgorithm::EdDSA => EncodingKey::from_ed_pem(signing_key_pem),
            TokenAlgorithm::RS512 => EncodingKey::from_rsa_pem(signing_key_pem),
        }
        .map_err(invalid_signing_key)?;
        // fails also, if the key doesn't match the algorithm, e.g. a P-256 key for ES384
        let signing_jwk =
            jwk::Jwk::from_encoding_key(&signing_key, jwt_algorithm(signing_algorithm))
                .map_err(invalid_signing_key)?;

        let mut keys = TokenKeys {
            signing_key,
            signing_algorithm: jwt_algorithm(signing_algorithm),
            signing_kid: String::new(),
            decoding_keys: HashMap::new(),
            jwks: JwkSet { keys: Vec::new() },
        };
        keys.signing_kid = keys.add_public_key(&signing_jwk, signing_algorithm)?;

        for (pem, algorithm) in verification_keys {
            let algorithm = *algorithm;
            let jwk = match algorithm {
                TokenAlgorithm::ES384 => DecodingKey::from_ec_pem(pem),
                TokenAlgorithm::EdDSA => DecodingKey::from_ed_pem(pem),
                TokenAlgorithm::RS512 => DecodingKey::from_rsa_pem(pem),
            }
            .and_then(|key| jwk::Jwk::from_decoding_key(&key, Some(jwt_algorithm(algorithm))))
            .map_err(|e| format!("Invalid {algorithm:?} verification-key: {e}"))?;
            keys.add_public_key(&jwk, algorithm)?;
        }

        Ok(keys)
    }

    /// Adds a public key to the keys, which are accepted for the verification and published.
    ///
    /// # Arguments
    ///
    /// * `jwk` - The public key
    /// * `algorithm` - The algorithm, which is accepted for the key
    ///
    /// # Returns
    ///
    /// * `Ok(String)` - The ID of the key, which is its RFC 7638 thumbprint
    /// * `Err(String)` - If the type, the curve or the size of the key doesn't match the
    ///   algorithm
    fn add_public_key(
        &mut self,
        jwk: &jwk::Jwk,
        algorithm: TokenAlgorithm,
    ) -> Result<String, String> {
        let mut public_jwk = Jwk {
            kty: String::new(),
            crv: None,
            x: None,
            y: None,
            n: None,
            e: None,
            kid: String::new(),
            alg: algorithm,
            key_use: "sig".to_string(),
        };
        match (&jwk.algorithm, algorithm) {
            (AlgorithmParameters::EllipticCurve(params), TokenAlgorithm::ES384)
                if params.curve == EllipticCurve::P384 =>
            {
                public_jwk.kty = "EC".to_string();
                public_jwk.crv = Some("P-384".to_string());
                public_jwk.x = Some(params.x.clone());
                public_jwk.y = Some(params.y.clone());
            }
            (AlgorithmParameters::OctetKeyPair(params), TokenAlgorithm::EdDSA)
                if params.curve == EllipticCurve::Ed25519 =>
            {
                public_jwk.kty = "OKP".to_string();
                public_jwk.crv = Some("Ed25519".to_string());
                public_jwk.x = Some(params.x.clone());
            }
            (AlgorithmParameters::RSA(params), TokenAlgorithm::RS512) => {
                if rsa_key_bits(&params.n)? < MIN_RSA_KEY_BITS {
                    return Err(format!(
                        "RSA key has less than {MIN_RSA_KEY_BITS} bits, which are required for \
                         {algorithm:?}"
                    ));
                }
                public_jwk.kty = "RSA".to_string();
                public_jwk.n = Some(params.n.clone());
                public_jwk.e = Some(params.e.clone());
            }
            _ => return Err(format!("Key doesn't match the algorithm {algorithm:?}")),
        }
        let kid = jwk
            .thumbprint(ThumbprintHash::SHA256)
            .map_err(|e| format!("Failed to create the ID of the key: {e}"))?;

        // the same key can be given twice, e.g. as signing-key and as verification-key. As the
        // curve of a key belongs to exactly one algorithm, its algorithm is the same.
        if self.decoding_keys.contains_key(&kid) {
            return Ok(kid);
        }

        let decoding_key =
            DecodingKey::from_jwk(jwk).map_err(|e| format!("Invalid public key: {e}"))?;
        self.decoding_keys
            .insert(kid.clone(), (jwt_algorithm(algorithm), decoding_key));
        public_jwk.kid = kid.clone();
        self.jwks.keys.push(public_jwk);

        Ok(kid)
    }

    /// Signs the claims of a new token with the signing-key.
    ///
    /// # Arguments
    ///
    /// * `claims` - The claims of the token
    ///
    /// # Returns
    ///
    /// * `Ok(String)` - The signed token
    /// * `Err(String)` - If the signing failed
    pub fn sign(&self, claims: &TokenClaims) -> Result<String, String> {
        let mut header = Header::new(self.signing_algorithm);
        header.kid = Some(self.signing_kid.clone());
        encode(&header, claims, &self.signing_key).map_err(|e| format!("{e:?}"))
    }

    /// Verifies a token and extracts its claims.
    ///
    /// The token has to be signed by the key, whose `kid` is in its header, with the algorithm of
    /// this key. It also has to be issued by miko and must not be expired.
    ///
    /// # Arguments
    ///
    /// * `token` - The token to verify
    ///
    /// # Returns
    ///
    /// * `Ok(TokenClaims)` - The content of the token
    /// * `Err(String)` - If the token is invalid or expired
    pub fn verify(&self, token: &str) -> Result<TokenClaims, String> {
        let invalid = || "Invalid token".to_string();

        // the algorithm is taken from the key and only compared with the header, so a token can't
        // select another algorithm for a key by itself
        let header = decode_header(token).map_err(|_| invalid())?;
        let (algorithm, key) = header
            .kid
            .as_ref()
            .and_then(|kid| self.decoding_keys.get(kid))
            .ok_or_else(invalid)?;
        if header.alg != *algorithm {
            return Err(invalid());
        }

        let mut validation = Validation::new(*algorithm);
        validation.leeway = LEEWAY;
        validation.set_issuer(&[ISSUER]);
        validation.set_required_spec_claims(&["exp", "iss"]);

        match decode::<TokenClaims>(token, key, &validation) {
            Ok(data) => Ok(data.claims),
            Err(e) => match *e.kind() {
                ErrorKind::ExpiredSignature => Err("Token expired".to_string()),
                _ => Err(invalid()),
            },
        }
    }
}

/// Reads a key-file of the config and exits, if it can't be read.
///
/// # Arguments
///
/// * `file_path` - Path to the key-file
///
/// # Returns
///
/// The content of the file.
fn read_key_file(file_path: &str) -> Secret {
    log::debug!("read key-file '{file_path}'");
    match fs::read_to_string(file_path) {
        Ok(content) => Secret::from(content),
        Err(e) => {
            log::error!("Failed to read key-file '{file_path}': {e}");
            process::exit(1);
        }
    }
}

/// Keys of miko, which are read from the files of the config when first accessed.
static TOKEN_KEYS: Lazy<TokenKeys> = Lazy::new(|| {
    let auth = &config::CONFIG.auth;
    let signing_key = read_key_file(&auth.signing_key_path);
    let verification_keys: Vec<(Vec<u8>, TokenAlgorithm)> = auth
        .verification_keys
        .iter()
        .map(|key| {
            let pem = read_key_file(&key.path).reveal().as_bytes().to_vec();
            (pem, key.algorithm)
        })
        .collect();

    match TokenKeys::new(
        signing_key.reveal().as_bytes(),
        auth.signing_algorithm,
        &verification_keys,
    ) {
        Ok(keys) => {
            log::info!(
                "Tokens are signed with {:?} and the key '{}'",
                auth.signing_algorithm,
                keys.signing_kid
            );
            keys
        }
        Err(e) => {
            log::error!("Failed to load the token-keys: {e}");
            process::exit(1);
        }
    }
});

#[cfg(test)]
mod tests {
    use super::*;

    use chrono::Utc;
    use serial_test::serial;

    use crate::database::quota_table;
    use crate::database::user_project_mapping_table;
    use ainari_api_structs::user_context::UserContext;
    use ainari_common::enums::ProjectRole;

    const P384_KEY: &str = include_str!("test_keys/p384.pem");
    const P384_PUBLIC_KEY: &str = include_str!("test_keys/p384.pub.pem");
    const OTHER_P384_KEY: &str = include_str!("test_keys/p384_other.pem");
    /// P-256 is not supported, only used to check, that it is refused
    const P256_KEY: &str = include_str!("test_keys/p256.pem");
    const P256_PUBLIC_KEY: &str = include_str!("test_keys/p256.pub.pem");
    const RSA_4096_KEY: &str = include_str!("test_keys/rsa4096.pem");
    const RSA_4096_PUBLIC_KEY: &str = include_str!("test_keys/rsa4096.pub.pem");
    /// too small for RS512, only used to check, that it is refused
    const RSA_2048_KEY: &str = include_str!("test_keys/rsa2048.pem");
    const RSA_2048_PUBLIC_KEY: &str = include_str!("test_keys/rsa2048.pub.pem");
    /// Private key of the example in RFC 8037, appendix A.1
    const ED25519_KEY_RFC_8037: &str = include_str!("test_keys/ed25519_rfc8037.pem");
    /// Public key of the example in RFC 8037, appendix A.2
    const ED25519_PUBLIC_KEY_RFC_8037: &str = include_str!("test_keys/ed25519_rfc8037.pub.pem");
    /// Public key of the example in RFC 8037, appendix A.2, as JWK-value
    const ED25519_X_RFC_8037: &str = "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo";
    /// Thumbprint of the key of RFC 8037, appendix A.3
    const ED25519_KID_RFC_8037: &str = "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k";

    fn keys(
        signing_key: &str,
        algorithm: TokenAlgorithm,
        verification_keys: &[(&str, TokenAlgorithm)],
    ) -> Result<TokenKeys, String> {
        let verification_keys: Vec<(Vec<u8>, TokenAlgorithm)> = verification_keys
            .iter()
            .map(|(key, algorithm)| (key.as_bytes().to_vec(), *algorithm))
            .collect();
        TokenKeys::new(signing_key.as_bytes(), algorithm, &verification_keys)
    }

    fn claims(exp_offset: i64, iss: &str) -> TokenClaims {
        let now = auth_tombstone_table::now_timestamp();
        TokenClaims {
            user_id: "user".to_string(),
            project_id: "project".to_string(),
            is_admin: "false".to_string(),
            project_role: "member".to_string(),
            exp: (now + exp_offset) as u64,
            iat: now as u64,
            iss: iss.to_string(),
            tv: 3,
            jti: "jti".to_string(),
            sid: "sid".to_string(),
        }
    }

    #[test]
    fn test_sign_and_verify() {
        for (key, algorithm, kty) in [
            (P384_KEY, TokenAlgorithm::ES384, "EC"),
            (ED25519_KEY_RFC_8037, TokenAlgorithm::EdDSA, "OKP"),
            (RSA_4096_KEY, TokenAlgorithm::RS512, "RSA"),
        ] {
            let keys = keys(key, algorithm, &[]).unwrap();
            assert_eq!(keys.jwks.keys.len(), 1);
            let jwk = &keys.jwks.keys[0];
            assert_eq!(jwk.kty, kty);
            assert_eq!(jwk.alg, algorithm);
            assert_eq!(jwk.key_use, "sig");
            match kty {
                "EC" => {
                    assert_eq!(jwk.crv.as_deref(), Some("P-384"));
                    assert!(jwk.x.is_some() && jwk.y.is_some());
                    assert!(jwk.n.is_none() && jwk.e.is_none());
                }
                "OKP" => {
                    assert_eq!(jwk.crv.as_deref(), Some("Ed25519"));
                    assert!(jwk.x.is_some() && jwk.y.is_none());
                    assert!(jwk.n.is_none() && jwk.e.is_none());
                }
                _ => {
                    assert!(jwk.crv.is_none() && jwk.x.is_none() && jwk.y.is_none());
                    assert_eq!(rsa_key_bits(jwk.n.as_ref().unwrap()), Ok(4096));
                    assert_eq!(jwk.e.as_deref(), Some("AQAB"));
                }
            }

            let token = keys.sign(&claims(60, ISSUER)).unwrap();
            let header = decode_header(&token).unwrap();
            assert_eq!(header.alg, jwt_algorithm(algorithm));
            assert_eq!(header.kid.as_ref(), Some(&jwk.kid));

            let claims = keys.verify(&token).unwrap();
            assert_eq!(claims.user_id, "user");
            assert_eq!(claims.project_id, "project");
            assert_eq!(claims.project_role, "member");
            assert_eq!(claims.tv, 3);
        }
    }

    #[test]
    fn test_kid_is_thumbprint() {
        let keys = keys(ED25519_KEY_RFC_8037, TokenAlgorithm::EdDSA, &[]).unwrap();
        assert_eq!(keys.signing_kid, ED25519_KID_RFC_8037);
        assert_eq!(keys.jwks.keys[0].x.as_deref(), Some(ED25519_X_RFC_8037));
    }

    #[test]
    fn test_rsa_key_bits() {
        // 0x01 0x00 0x01
        assert_eq!(rsa_key_bits("AQAB"), Ok(17));
        // leading zero-bytes are not counted
        assert_eq!(rsa_key_bits("AACA"), Ok(8));
        assert_eq!(rsa_key_bits(""), Ok(0));
        assert!(rsa_key_bits("!!").is_err());
    }

    #[test]
    fn test_reject_foreign_keys() {
        let keys = keys(P384_KEY, TokenAlgorithm::ES384, &[]).unwrap();
        let other_keys = self::keys(OTHER_P384_KEY, TokenAlgorithm::ES384, &[]).unwrap();

        // signed by a key, which is not in the JWKS
        let token = other_keys.sign(&claims(60, ISSUER)).unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Invalid token");

        // signed by another key, but with the kid of the known key
        let mut header = Header::new(Algorithm::ES384);
        header.kid = Some(keys.signing_kid.clone());
        let token = encode(&header, &claims(60, ISSUER), &other_keys.signing_key).unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Invalid token");

        // without kid
        let token = encode(
            &Header::new(Algorithm::ES384),
            &claims(60, ISSUER),
            &keys.signing_key,
        )
        .unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Invalid token");

        // another algorithm than the one of the key
        let rsa_keys = self::keys(RSA_4096_KEY, TokenAlgorithm::RS512, &[]).unwrap();
        let mut header = Header::new(Algorithm::RS512);
        header.kid = Some(keys.signing_kid.clone());
        let token = encode(&header, &claims(60, ISSUER), &rsa_keys.signing_key).unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Invalid token");

        // another algorithm of the same key type
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(rsa_keys.signing_kid.clone());
        let token = encode(&header, &claims(60, ISSUER), &rsa_keys.signing_key).unwrap();
        assert_eq!(rsa_keys.verify(&token).unwrap_err(), "Invalid token");

        // symmetric algorithm with the public key as secret
        let mut header = Header::new(Algorithm::HS256);
        header.kid = Some(keys.signing_kid.clone());
        let public_key = keys.jwks.keys[0].x.clone().unwrap();
        let secret = EncodingKey::from_secret(public_key.as_bytes()).unwrap();
        let token = encode(&header, &claims(60, ISSUER), &secret).unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Invalid token");
    }

    #[test]
    fn test_reject_invalid_claims() {
        let keys = keys(P384_KEY, TokenAlgorithm::ES384, &[]).unwrap();

        let token = keys.sign(&claims(-120, ISSUER)).unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Token expired");

        // still accepted within the leeway
        let token = keys.sign(&claims(-10, ISSUER)).unwrap();
        assert!(keys.verify(&token).is_ok());

        let token = keys.sign(&claims(60, "other")).unwrap();
        assert_eq!(keys.verify(&token).unwrap_err(), "Invalid token");
    }

    #[test]
    fn test_verification_keys() {
        // keys of other algorithms can be used for the verification, e.g. while switching the
        // algorithm
        let keys = keys(
            P384_KEY,
            TokenAlgorithm::ES384,
            &[
                (RSA_4096_PUBLIC_KEY, TokenAlgorithm::RS512),
                (ED25519_PUBLIC_KEY_RFC_8037, TokenAlgorithm::EdDSA),
            ],
        )
        .unwrap();
        assert_eq!(keys.jwks.keys.len(), 3);

        for (key, algorithm) in [
            (RSA_4096_KEY, TokenAlgorithm::RS512),
            (ED25519_KEY_RFC_8037, TokenAlgorithm::EdDSA),
        ] {
            let other_keys = self::keys(key, algorithm, &[]).unwrap();
            assert!(keys.jwks.keys.contains(&other_keys.jwks.keys[0]));
            let token = other_keys.sign(&claims(60, ISSUER)).unwrap();
            assert!(keys.verify(&token).is_ok());
        }

        // new tokens are still signed with the signing-key
        let token = keys.sign(&claims(60, ISSUER)).unwrap();
        assert_eq!(decode_header(&token).unwrap().alg, Algorithm::ES384);
        assert_eq!(decode_header(&token).unwrap().kid, Some(keys.signing_kid));

        // the signing-key again as verification-key is published only once
        let keys = self::keys(
            P384_KEY,
            TokenAlgorithm::ES384,
            &[(P384_PUBLIC_KEY, TokenAlgorithm::ES384)],
        )
        .unwrap();
        assert_eq!(keys.jwks.keys.len(), 1);
    }

    #[test]
    fn test_invalid_keys() {
        assert!(keys("asdf", TokenAlgorithm::ES384, &[]).is_err());
        // a public key is not a signing-key
        assert!(keys(P384_PUBLIC_KEY, TokenAlgorithm::ES384, &[]).is_err());
        assert!(keys(RSA_4096_PUBLIC_KEY, TokenAlgorithm::RS512, &[]).is_err());

        // RSA keys need at least 4096 bits
        let error = keys(RSA_2048_KEY, TokenAlgorithm::RS512, &[])
            .err()
            .unwrap();
        assert!(error.contains("4096"), "{error}");
        let error = keys(
            P384_KEY,
            TokenAlgorithm::ES384,
            &[(RSA_2048_PUBLIC_KEY, TokenAlgorithm::RS512)],
        )
        .err()
        .unwrap();
        assert!(error.contains("4096"), "{error}");

        // keys, which don't match the algorithm or are not supported
        for (key, algorithm) in [
            (P256_KEY, TokenAlgorithm::ES384),
            (RSA_2048_KEY, TokenAlgorithm::RS512),
            (P384_KEY, TokenAlgorithm::EdDSA),
            (P384_KEY, TokenAlgorithm::RS512),
            (ED25519_KEY_RFC_8037, TokenAlgorithm::ES384),
            (RSA_4096_KEY, TokenAlgorithm::ES384),
        ] {
            assert!(keys(key, algorithm, &[]).is_err());
        }
        for (key, algorithm) in [
            (P256_PUBLIC_KEY, TokenAlgorithm::ES384),
            (RSA_2048_PUBLIC_KEY, TokenAlgorithm::RS512),
            (P384_PUBLIC_KEY, TokenAlgorithm::EdDSA),
            (ED25519_PUBLIC_KEY_RFC_8037, TokenAlgorithm::RS512),
            ("asdf", TokenAlgorithm::ES384),
        ] {
            assert!(keys(P384_KEY, TokenAlgorithm::ES384, &[(key, algorithm)]).is_err());
        }
    }

    fn admin_context() -> UserContext {
        UserContext {
            token: String::new(),
            user_id: "admin".to_string(),
            project_id: "admin-project".to_string(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Admin.to_string(),
        }
    }

    fn add_test_user(user_id: &str) {
        user_table::add_user(UserEntry {
            id: user_id.to_string(),
            name: user_id.to_string(),
            is_admin: false.to_string(),
            token_version: 0,
            pw_hash: String::new(),
            salt: String::new(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        })
        .unwrap();
    }

    /// Starts a new session for a user.
    ///
    /// # Returns
    ///
    /// The session.
    fn new_session(user_id: &str, project_id: &str) -> SessionEntry {
        let now = auth_tombstone_table::now_timestamp();
        let session = SessionEntry {
            id: uuid::Uuid::new_v4().to_string(),
            kind: session_table::SessionKind::User.as_str().to_string(),
            user_id: user_id.to_string(),
            project_id: project_id.to_string(),
            refresh_hash: "hash".to_string(),
            previous_refresh_hash: None,
            description: String::new(),
            created_at: now,
            expires_at: now + 3600,
            revoked_at: None,
        };
        assert!(session_table::add_session(session.clone()).is_ok());
        session
    }

    /// Claims of a token, which would be created now for the user and the project, like by a
    /// login or a renewal, within a new session. The issue-time is in the next second, so the
    /// token is newer than all deletions of the test.
    fn new_claims(user_id: &str, project_id: &str) -> TokenClaims {
        let user = user_table::get_auth_user(&user_id.to_string())
            .ok()
            .expect("user not found");
        TokenClaims {
            user_id: user_id.to_string(),
            project_id: project_id.to_string(),
            iat: auth_tombstone_table::now_timestamp() as u64 + 1,
            tv: user.token_version,
            sid: new_session(user_id, project_id).id,
            ..claims(60, ISSUER)
        }
    }

    /// Checks, that the old token is rejected after a change, that the renewal still accepts it,
    /// and that a new token is accepted again.
    fn assert_outdated(old: &TokenClaims, project_id: &str) {
        assert!(check_token_against_database(old, false).is_err());
        assert!(check_token_against_database(old, true).is_ok());
        let new = new_claims(&old.user_id, project_id);
        assert!(check_token_against_database(&new, false).is_ok());
    }

    #[test]
    #[serial]
    fn test_token_invalidation() {
        let suffix = uuid::Uuid::new_v4();
        let user_id = format!("test-token-user-{suffix}");
        let project_id = format!("test-token-project-{suffix}");
        let other_project_id = format!("test-token-other-{suffix}");
        let context = admin_context();

        add_test_user(&user_id);
        project_table::add_new_project(&project_id, "test", &context).unwrap();
        project_table::add_new_project(&other_project_id, "test", &context).unwrap();

        // adding the user to a project
        let old = new_claims(&user_id, &project_id);
        assert!(check_token_against_database(&old, false).is_ok());
        user_project_mapping_table::add_new_mapping(
            &project_id,
            &user_id,
            ProjectRole::Member,
            &context,
        )
        .unwrap();
        assert_outdated(&old, &project_id);

        // changing the role
        let old = new_claims(&user_id, &project_id);
        assert!(
            user_project_mapping_table::set_mapping_role(
                &project_id,
                &user_id,
                ProjectRole::Observer,
                &context,
            )
            .is_ok()
        );
        assert_outdated(&old, &project_id);

        // removing the user from a project, which also affects the tokens of the other projects
        user_project_mapping_table::add_new_mapping(
            &other_project_id,
            &user_id,
            ProjectRole::Member,
            &context,
        )
        .unwrap();
        let old = new_claims(&user_id, &project_id);
        assert!(
            user_project_mapping_table::delete_mapping(&other_project_id, &user_id, &context)
                .is_ok()
        );
        assert_outdated(&old, &project_id);

        // removing all users from a project
        user_project_mapping_table::add_new_mapping(
            &other_project_id,
            &user_id,
            ProjectRole::Member,
            &context,
        )
        .unwrap();
        let old = new_claims(&user_id, &project_id);
        assert!(user_project_mapping_table::delete_mappings_of_project(&other_project_id).is_ok());
        assert_outdated(&old, &project_id);

        // deleting a project of the user
        user_project_mapping_table::add_new_mapping(
            &other_project_id,
            &user_id,
            ProjectRole::Member,
            &context,
        )
        .unwrap();
        let old = new_claims(&user_id, &project_id);
        let old_of_project = new_claims(&user_id, &other_project_id);
        assert!(project_table::delete_project(&other_project_id, &context).is_ok());
        assert!(user_project_mapping_table::delete_mappings_of_project(&other_project_id).is_ok());
        quota_table::hard_delete_quota(&other_project_id, &context);
        assert_outdated(&old, &project_id);
        assert!(
            check_token_against_database(&new_claims(&user_id, &other_project_id), false).is_err()
        );

        // the session in the deleted project was ended
        assert!(check_token_against_database(&old_of_project, true).is_err());

        // a new project with the same ID doesn't accept the tokens of the deleted one. The token
        // gets an active session, so only the tombstone rejects it.
        project_table::add_new_project(&other_project_id, "test", &context).unwrap();
        let old_of_project = TokenClaims {
            iat: old_of_project.iat - 1,
            ..new_claims(&user_id, &other_project_id)
        };
        assert!(check_token_against_database(&old_of_project, false).is_err());
        let new = new_claims(&user_id, &other_project_id);
        assert!(check_token_against_database(&new, false).is_ok());

        // deleting the user
        let old = TokenClaims {
            iat: auth_tombstone_table::now_timestamp() as u64,
            ..new_claims(&user_id, &project_id)
        };
        assert!(user_table::delete_user(&user_id, &context).is_ok());
        assert!(check_token_against_database(&old, false).is_err());
        assert!(check_token_against_database(&old, true).is_err());

        // a new user with the same ID doesn't accept the tokens of the deleted one, also if the
        // token version is the same. The token gets an active session, so only the tombstone
        // rejects it.
        add_test_user(&user_id);
        let old = TokenClaims {
            tv: 0,
            sid: new_session(&user_id, &project_id).id,
            ..old
        };
        assert!(check_token_against_database(&old, false).is_err());
        assert!(check_token_against_database(&old, true).is_err());
        let new = new_claims(&user_id, &project_id);
        assert_eq!(new.tv, 0);
        assert!(check_token_against_database(&new, false).is_ok());

        let _ = user_table::delete_user(&user_id, &context);
        let _ = user_project_mapping_table::delete_mappings_of_user(&user_id);
        for id in [&project_id, &other_project_id] {
            let _ = project_table::delete_project(id, &context);
            quota_table::hard_delete_quota(id, &context);
            auth_tombstone_table::hard_delete_tombstone(id);
        }
        auth_tombstone_table::hard_delete_tombstone(&user_id);
        session_table::hard_delete_sessions_of_user(&user_id);
    }
}
