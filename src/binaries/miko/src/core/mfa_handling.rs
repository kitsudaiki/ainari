// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use rand::RngExt;
use std::str::FromStr;

use crate::config::{self, MfaRequired};
use crate::core::otp::{self, OtpKind, recovery_codes};
use crate::database::mfa_challenge_table::{self, MfaChallengeEntry};
use crate::database::mfa_method_table::{self, MfaMethodEntry};
use crate::database::mfa_recovery_code_table;
use crate::database::user_table::UserEntry;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::MfaChallengeResp;
use ainari_api_structs::mfa_structs::{MfaStatusResp, OtpProvisioning};
use ainari_common::functions::sha256_hash;
use ainari_common::secret::Secret;

/// Number of random bytes of an mfa-token
const MFA_TOKEN_BYTES: usize = 32;

/// Name of the recovery-codes in the list of the accepted second factors of a login
const RECOVERY_CODE_METHOD: &str = "recovery_code";

/// Limits against the guessing of codes. They are parameters instead of being read from the
/// config, so the tests can use other values.
#[derive(Debug, Clone, Copy)]
pub struct MfaLimits {
    /// Number of wrong codes per challenge and per method, before the challenge is deleted and
    /// the method is locked
    pub max_failed_attempts: u32,
    /// Seconds, which a method stays locked after too many wrong codes
    pub lockout_time: u64,
}

impl MfaLimits {
    /// Reads the limits from the config.
    ///
    /// # Returns
    ///
    /// The limits of the config.
    pub fn from_config() -> Self {
        MfaLimits {
            max_failed_attempts: config::CONFIG.auth.mfa_max_failed_attempts,
            lockout_time: config::CONFIG.auth.mfa_lockout_time,
        }
    }
}

/// Purpose of a challenge of a login.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChallengePurpose {
    /// The user has a confirmed method and has to enter a code
    Login,
    /// The user has no method, but the multi-factor authentication is required, so the user has
    /// to enroll a method first
    Enroll,
}

impl ChallengePurpose {
    /// Returns the value of the purpose within the database.
    ///
    /// # Returns
    ///
    /// The purpose as string.
    pub fn as_str(&self) -> &'static str {
        match self {
            ChallengePurpose::Login => "login",
            ChallengePurpose::Enroll => "enroll",
        }
    }
}

/// Second factor of a login or a change of the multi-factor authentication.
pub enum MfaCode<'a> {
    /// One-time-password of the authenticator app
    Otp(&'a Secret),
    /// One of the unused recovery-codes
    RecoveryCode(&'a Secret),
}

impl<'a> MfaCode<'a> {
    /// Selects the second factor out of the optional fields of a request.
    ///
    /// # Arguments
    ///
    /// * `otp` - The optional one-time-password
    /// * `recovery_code` - The optional recovery-code
    ///
    /// # Returns
    ///
    /// The second factor, or `BadRequest`, if not exactly one of both is set.
    pub fn from_request(
        otp: Option<&'a Secret>,
        recovery_code: Option<&'a Secret>,
    ) -> Result<Self, ErrorResponse> {
        match (otp, recovery_code) {
            (Some(otp), None) => Ok(MfaCode::Otp(otp)),
            (None, Some(recovery_code)) => Ok(MfaCode::RecoveryCode(recovery_code)),
            _ => Err(ErrorResponse::BadRequest(
                "Exactly one of 'otp' and 'recovery_code' is required".to_string(),
            )),
        }
    }
}

/// Returns the response for an internal error, which is reported before.
///
/// # Arguments
///
/// * `message` - Description of the failed action for the report
///
/// # Returns
///
/// The error-response with a generic message.
fn internal_error(message: &str) -> ErrorResponse {
    ainari_api::report_internal_error!(None, "{message}");
    ErrorResponse::InternalError("Internal Error".to_string())
}

/// Returns the error of all failures of the second step of a login, so the response doesn't
/// reveal, whether the token, the code or a lock was the reason.
///
/// # Returns
///
/// The error-response.
fn invalid_mfa() -> ErrorResponse {
    ErrorResponse::Unauthorized("Invalid MFA-token or code".to_string())
}

/// Returns the current time as unix-timestamp in seconds.
///
/// # Returns
///
/// The current time.
fn now() -> i64 {
    Utc::now().timestamp()
}

/// Checks, if the multi-factor authentication is mandatory for a user.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `policy` - The policy of the config (`auth.mfa_required`)
///
/// # Returns
///
/// True, if the user must have a confirmed method.
pub fn mfa_required_for(user: &UserEntry, policy: MfaRequired) -> bool {
    match policy {
        MfaRequired::None => false,
        MfaRequired::Admins => user.is_admin == true.to_string(),
        MfaRequired::All => true,
    }
}

/// Gets the confirmed method of a user.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
///
/// # Returns
///
/// The method, None if the user has no confirmed method, or an internal error.
fn confirmed_method(user_id: &str) -> Result<Option<MfaMethodEntry>, ErrorResponse> {
    mfa_method_table::get_confirmed_method(user_id).map_err(|_| {
        internal_error(&format!(
            "Failed to get the MFA-method of user '{user_id}' from DB"
        ))
    })
}

/// Checks, if a user has a confirmed method.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
///
/// # Returns
///
/// True, if the user has a confirmed method, or an internal error.
pub fn has_confirmed_method(user_id: &str) -> Result<bool, ErrorResponse> {
    Ok(confirmed_method(user_id)?.is_some())
}

/// Lists the users with a confirmed method.
///
/// # Arguments
///
/// * `user_ids` - The IDs of the users to check
///
/// # Returns
///
/// The IDs of the users out of the given ones with a confirmed method, or an internal error.
pub fn users_with_confirmed_method(user_ids: &[String]) -> Result<Vec<String>, ErrorResponse> {
    mfa_method_table::list_users_with_confirmed_method(user_ids)
        .map_err(|_| internal_error("Failed to list the users with MFA from DB"))
}

/// Verifies a one-time-password against a method. A wrong code is counted and locks the method
/// after too many wrong codes. While the method is locked, every code is rejected.
///
/// # Arguments
///
/// * `method` - The method from the database
/// * `otp` - The one-time-password of the user
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// The new state of the method (`last_used`), if the code is valid, None if it is invalid, or an
/// internal error.
fn verify_otp(
    method: &MfaMethodEntry,
    otp: &Secret,
    limits: MfaLimits,
) -> Result<Option<i64>, ErrorResponse> {
    let now = now();
    if is_locked(method, now) {
        return Ok(None);
    }
    let loaded = OtpKind::from_str(&method.kind)
        .and_then(|kind| otp::load_method(kind, &method.secret))
        .map_err(|e| {
            internal_error(&format!(
                "Failed to load the MFA-method of user '{}': {e}",
                method.user_id
            ))
        })?;
    match loaded.verify(otp.reveal(), method.last_used, now) {
        Some(new_last_used) => Ok(Some(new_last_used)),
        None => {
            count_failed_attempt(method, limits)?;
            Ok(None)
        }
    }
}

/// Checks, if a method is locked because of too many wrong codes.
///
/// # Arguments
///
/// * `method` - The method from the database
/// * `now` - The current time
///
/// # Returns
///
/// True, if the method is locked.
fn is_locked(method: &MfaMethodEntry, now: i64) -> bool {
    let locked = method.locked_until.is_some_and(|until| until > now);
    if locked {
        log::warn!(
            "Rejected code for the locked MFA-method of user '{}'",
            method.user_id
        );
    }
    locked
}

/// Counts a wrong code of a method and locks it, when the maximal number is reached.
///
/// # Arguments
///
/// * `method` - The method from the database
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// Ok(()) if the attempt was counted, or an internal error.
fn count_failed_attempt(method: &MfaMethodEntry, limits: MfaLimits) -> Result<(), ErrorResponse> {
    let lock_until = now() + limits.lockout_time as i64;
    let locked =
        mfa_method_table::add_failed_attempt(&method.id, limits.max_failed_attempts, lock_until)
            .map_err(|_| {
                internal_error(&format!(
                    "Failed to count a wrong code of user '{}'",
                    method.user_id
                ))
            })?;
    if locked {
        log::warn!(
            "Locked the MFA-method of user '{}' for {} seconds after too many wrong codes",
            method.user_id,
            limits.lockout_time
        );
    }
    Ok(())
}

/// Checks a one-time-password of the confirmed method of a user. A valid code can't be used again.
///
/// # Arguments
///
/// * `method` - The confirmed method of the user
/// * `otp` - The one-time-password of the user
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// True, if the code is valid, or an internal error.
fn check_otp(
    method: &MfaMethodEntry,
    otp: &Secret,
    limits: MfaLimits,
) -> Result<bool, ErrorResponse> {
    let Some(new_last_used) = verify_otp(method, otp, limits)? else {
        return Ok(false);
    };
    // false, if another request with the same code was faster
    mfa_method_table::set_last_used(&method.id, new_last_used).map_err(|_| {
        internal_error(&format!(
            "Failed to update the MFA-method of user '{}'",
            method.user_id
        ))
    })
}

/// Checks a recovery-code of a user and marks it as used. Wrong codes are counted like wrong
/// one-time-passwords.
///
/// # Arguments
///
/// * `method` - The confirmed method of the user
/// * `code` - The recovery-code of the user
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// True, if the code is valid, or an internal error.
fn check_recovery_code(
    method: &MfaMethodEntry,
    code: &Secret,
    limits: MfaLimits,
) -> Result<bool, ErrorResponse> {
    let now = now();
    if is_locked(method, now) {
        return Ok(false);
    }
    let user_id = &method.user_id;
    let codes = mfa_recovery_code_table::list_unused_codes(user_id).map_err(|_| {
        internal_error(&format!(
            "Failed to get the recovery-codes of user '{user_id}' from DB"
        ))
    })?;
    // all codes are compared, so the duration doesn't reveal, which one matched
    let mut matching = None;
    for entry in &codes {
        if recovery_codes::verify(code.reveal(), &entry.code_hash) && matching.is_none() {
            matching = Some(entry);
        }
    }
    let Some(matching) = matching else {
        count_failed_attempt(method, limits)?;
        return Ok(false);
    };

    let internal = |_| {
        internal_error(&format!(
            "Failed to use the recovery-code of user '{user_id}'"
        ))
    };
    // false, if another request with the same code was faster
    if !mfa_recovery_code_table::mark_code_used(&matching.id, now).map_err(internal)? {
        return Ok(false);
    }
    mfa_method_table::reset_failed_attempts(&method.id).map_err(internal)?;
    log::info!("User '{user_id}' used a recovery-code");
    Ok(true)
}

/// Checks a second factor of a user against the confirmed method and the recovery-codes.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
/// * `code` - The second factor
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// True, if the code is valid, false, if it is invalid or the user has no confirmed method, or an
/// internal error.
pub fn check_code(user_id: &str, code: MfaCode, limits: MfaLimits) -> Result<bool, ErrorResponse> {
    let Some(method) = confirmed_method(user_id)? else {
        return Ok(false);
    };
    match code {
        MfaCode::Otp(otp) => check_otp(&method, otp, limits),
        MfaCode::RecoveryCode(code) => check_recovery_code(&method, code, limits),
    }
}

/// Starts the enrollment of a new method for a user. An older unconfirmed method of the user is
/// replaced.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
/// * `kind` - The kind of the new method
/// * `issuer` - Name of the service in the authenticator app (`auth.mfa_issuer`)
///
/// # Returns
///
/// The data for the setup in the authenticator app, `Conflict`, if the user already has a
/// confirmed method, or an internal error.
pub fn start_enrollment(
    user_id: &str,
    kind: OtpKind,
    issuer: &str,
) -> Result<OtpProvisioning, ErrorResponse> {
    let (method, secret) = otp::new_method(kind)
        .map_err(|e| internal_error(&format!("Failed to create MFA-method: {e}")))?;
    let provisioning = method
        .provisioning(issuer, user_id)
        .map_err(|e| internal_error(&format!("Failed to create MFA-provisioning: {e}")))?;

    let entry = MfaMethodEntry {
        id: uuid::Uuid::new_v4().to_string(),
        user_id: user_id.to_string(),
        kind: kind.as_str().to_string(),
        secret,
        last_used: 0,
        failed_attempts: 0,
        locked_until: None,
        confirmed_at: None,
        created_at: now(),
    };
    let added = mfa_method_table::add_unconfirmed_method(entry).map_err(|_| {
        internal_error(&format!(
            "Failed to add the MFA-method of user '{user_id}' to DB"
        ))
    })?;
    if !added {
        return Err(ErrorResponse::Conflict(
            "MFA is already enabled for the user".to_string(),
        ));
    }
    log::info!(
        "Started enrollment of MFA-method '{}' for user '{user_id}'",
        kind.as_str()
    );
    Ok(provisioning)
}

/// Confirms the enrollment of a method with its first code. This creates new recovery-codes,
/// which replace older ones.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
/// * `kind` - The kind of the method
/// * `otp` - The first one-time-password of the authenticator app
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// The new recovery-codes, `BadRequest`, if no enrollment was started, `Unauthorized`, if the code
/// is invalid, or an internal error.
pub fn confirm_enrollment(
    user_id: &str,
    kind: OtpKind,
    otp: &Secret,
    limits: MfaLimits,
) -> Result<Vec<Secret>, ErrorResponse> {
    let not_started = || {
        ErrorResponse::BadRequest(format!(
            "No enrollment of MFA-method '{}' was started",
            kind.as_str()
        ))
    };
    let method = mfa_method_table::get_unconfirmed_method(user_id, kind.as_str())
        .map_err(|_| {
            internal_error(&format!(
                "Failed to get the MFA-method of user '{user_id}' from DB"
            ))
        })?
        .ok_or_else(not_started)?;

    let Some(new_last_used) = verify_otp(&method, otp, limits)? else {
        return Err(ErrorResponse::Unauthorized("Invalid code".to_string()));
    };

    let codes = recovery_codes::generate();
    let hashes: Vec<String> = codes.iter().map(|(_, hash)| hash.clone()).collect();
    let confirmed = mfa_method_table::confirm_method(&method.id, new_last_used, now(), &hashes)
        .map_err(|_| {
            internal_error(&format!(
                "Failed to confirm the MFA-method of user '{user_id}'"
            ))
        })?;
    if !confirmed {
        return Err(not_started());
    }
    log::info!("Enabled MFA for user '{user_id}'");
    Ok(codes.into_iter().map(|(code, _)| code).collect())
}

/// Disables the multi-factor authentication of a user, which has to be confirmed with a second
/// factor.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `code` - The second factor
/// * `policy` - The policy of the config (`auth.mfa_required`)
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// Ok(()) if the multi-factor authentication was disabled, `Forbidden`, if it is required for the
/// user, `BadRequest`, if it is not enabled, `Unauthorized`, if the code is invalid, or an
/// internal error.
pub fn disable(
    user: &UserEntry,
    code: MfaCode,
    policy: MfaRequired,
    limits: MfaLimits,
) -> Result<(), ErrorResponse> {
    if mfa_required_for(user, policy) {
        return Err(ErrorResponse::Forbidden(
            "MFA is required for the user and can't be disabled".to_string(),
        ));
    }
    if !has_confirmed_method(&user.id)? {
        return Err(ErrorResponse::BadRequest(
            "MFA is not enabled for the user".to_string(),
        ));
    }
    if !check_code(&user.id, code, limits)? {
        return Err(ErrorResponse::Unauthorized("Invalid code".to_string()));
    }
    reset(&user.id)?;
    log::info!("Disabled MFA for user '{}'", user.id);
    Ok(())
}

/// Creates new recovery-codes for a user, which replace all older ones. This has to be confirmed
/// with a one-time-password.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
/// * `otp` - The one-time-password of the authenticator app
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// The new recovery-codes, `BadRequest`, if the multi-factor authentication is not enabled,
/// `Unauthorized`, if the code is invalid, or an internal error.
pub fn regenerate_recovery_codes(
    user_id: &str,
    otp: &Secret,
    limits: MfaLimits,
) -> Result<Vec<Secret>, ErrorResponse> {
    let Some(method) = confirmed_method(user_id)? else {
        return Err(ErrorResponse::BadRequest(
            "MFA is not enabled for the user".to_string(),
        ));
    };
    if !check_otp(&method, otp, limits)? {
        return Err(ErrorResponse::Unauthorized("Invalid code".to_string()));
    }

    let codes = recovery_codes::generate();
    let hashes: Vec<String> = codes.iter().map(|(_, hash)| hash.clone()).collect();
    mfa_recovery_code_table::replace_recovery_codes(user_id, &hashes, now()).map_err(|_| {
        internal_error(&format!(
            "Failed to replace the recovery-codes of user '{user_id}'"
        ))
    })?;
    log::info!("Created new recovery-codes for user '{user_id}'");
    Ok(codes.into_iter().map(|(code, _)| code).collect())
}

/// Returns the state of the multi-factor authentication of a user.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `policy` - The policy of the config (`auth.mfa_required`)
///
/// # Returns
///
/// The state, or an internal error.
pub fn status(user: &UserEntry, policy: MfaRequired) -> Result<MfaStatusResp, ErrorResponse> {
    let method = confirmed_method(&user.id)?;
    let remaining_recovery_codes = match method {
        Some(_) => mfa_recovery_code_table::count_unused_codes(&user.id).map_err(|_| {
            internal_error(&format!(
                "Failed to count the recovery-codes of user '{}'",
                user.id
            ))
        })?,
        None => 0,
    };
    Ok(MfaStatusResp {
        enabled: method.is_some(),
        kind: method.as_ref().map(|m| m.kind.clone()),
        confirmed_at: method.as_ref().and_then(|m| m.confirmed_at),
        remaining_recovery_codes,
        required: mfa_required_for(user, policy),
    })
}

/// Deletes the whole multi-factor authentication of a user: the methods, the recovery-codes and
/// the pending challenges.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
///
/// # Returns
///
/// Ok(()) if it was deleted, or an internal error.
pub fn reset(user_id: &str) -> Result<(), ErrorResponse> {
    mfa_method_table::delete_mfa_of_user(user_id)
        .map(|_| ())
        .map_err(|_| internal_error(&format!("Failed to delete the MFA of user '{user_id}'")))
}

/// Creates a new challenge for the second step of a login.
///
/// # Arguments
///
/// * `user_id` - The ID of the user
/// * `project_id` - The requested project of the login, or None for the default-project
/// * `purpose` - The purpose of the challenge
/// * `lifetime` - Lifetime of the challenge in seconds (`auth.mfa_challenge_lifetime`)
///
/// # Returns
///
/// The mfa-token, which is only returned to the client, or an internal error.
fn create_challenge(
    user_id: &str,
    project_id: Option<String>,
    purpose: ChallengePurpose,
    lifetime: u64,
) -> Result<Secret, ErrorResponse> {
    let mut token_bytes = [0u8; MFA_TOKEN_BYTES];
    rand::rng().fill(&mut token_bytes);
    let mfa_token = Secret::from(URL_SAFE_NO_PAD.encode(token_bytes));

    let now = now();
    let challenge = MfaChallengeEntry {
        id: sha256_hash(mfa_token.reveal()),
        user_id: user_id.to_string(),
        project_id,
        purpose: purpose.as_str().to_string(),
        attempts: 0,
        created_at: now,
        expires_at: now + lifetime as i64,
    };
    mfa_challenge_table::add_challenge(challenge).map_err(|_| {
        internal_error(&format!(
            "Failed to add the MFA-challenge of user '{user_id}' to DB"
        ))
    })?;
    Ok(mfa_token)
}

/// Creates the challenge of the second step of a login, if the user needs one. This is called
/// after the passphrase and the access to the project were checked.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `project_id` - The requested project of the login, or None for the default-project
/// * `policy` - The policy of the config (`auth.mfa_required`)
/// * `lifetime` - Lifetime of the challenge in seconds (`auth.mfa_challenge_lifetime`)
///
/// # Returns
///
/// The challenge, None if the user has no confirmed method and doesn't need one, so the session
/// can be started directly, or an internal error.
pub fn login_challenge(
    user: &UserEntry,
    project_id: Option<String>,
    policy: MfaRequired,
    lifetime: u64,
) -> Result<Option<MfaChallengeResp>, ErrorResponse> {
    let method = confirmed_method(&user.id)?;
    let (purpose, mfa_methods) = match method {
        Some(method) => (
            ChallengePurpose::Login,
            vec![method.kind, RECOVERY_CODE_METHOD.to_string()],
        ),
        None if mfa_required_for(user, policy) => (ChallengePurpose::Enroll, Vec::new()),
        None => return Ok(None),
    };
    let mfa_token = create_challenge(&user.id, project_id, purpose, lifetime)?;
    Ok(Some(MfaChallengeResp {
        mfa_token,
        mfa_methods,
        mfa_enrollment_required: purpose == ChallengePurpose::Enroll,
        expires: lifetime,
    }))
}

/// Gets a valid challenge by its mfa-token.
///
/// # Arguments
///
/// * `mfa_token` - The mfa-token of the client
/// * `purpose` - The expected purpose of the challenge
///
/// # Returns
///
/// The challenge, `Unauthorized`, if the token is unknown, expired or has another purpose, or an
/// internal error.
fn get_challenge(
    mfa_token: &Secret,
    purpose: ChallengePurpose,
) -> Result<MfaChallengeEntry, ErrorResponse> {
    let challenge_id = sha256_hash(mfa_token.reveal());
    let challenge = match mfa_challenge_table::get_challenge(&challenge_id) {
        Ok(challenge) => challenge,
        Err(ainari_common::enums::DbError::InternalError) => {
            return Err(internal_error("Failed to get MFA-challenge from DB"));
        }
        Err(_) => return Err(invalid_mfa()),
    };
    if challenge.purpose != purpose.as_str() || challenge.expires_at <= now() {
        return Err(invalid_mfa());
    }
    Ok(challenge)
}

/// Counts a wrong code of a challenge, which deletes it, when the maximal number is reached.
///
/// # Arguments
///
/// * `challenge` - The challenge
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// Ok(()) if the attempt was counted, or an internal error.
fn fail_challenge(challenge: &MfaChallengeEntry, limits: MfaLimits) -> Result<(), ErrorResponse> {
    let deleted =
        mfa_challenge_table::add_failed_attempt(&challenge.id, limits.max_failed_attempts)
            .map_err(|_| {
                internal_error(&format!(
                    "Failed to count a wrong code of user '{}'",
                    challenge.user_id
                ))
            })?;
    if deleted {
        log::warn!(
            "Deleted MFA-challenge of user '{}' after too many wrong codes",
            challenge.user_id
        );
    }
    Ok(())
}

/// Deletes a challenge after its successful use, so its mfa-token can't be used again.
///
/// # Arguments
///
/// * `challenge` - The challenge
///
/// # Returns
///
/// Ok(()) if this call deleted the challenge, `Unauthorized`, if another request was faster, or
/// an internal error.
fn finish_challenge(challenge: &MfaChallengeEntry) -> Result<(), ErrorResponse> {
    let deleted = mfa_challenge_table::delete_challenge(&challenge.id).map_err(|_| {
        internal_error(&format!(
            "Failed to delete the MFA-challenge of user '{}'",
            challenge.user_id
        ))
    })?;
    if !deleted {
        return Err(invalid_mfa());
    }
    Ok(())
}

/// Completes the second step of a login with a code. The challenge is deleted afterwards, so the
/// session can be started.
///
/// # Arguments
///
/// * `mfa_token` - The mfa-token of the first step
/// * `code` - The second factor
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// The completed challenge with the user and the project of the login, `Unauthorized` for all
/// invalid tokens and codes, or an internal error.
pub fn complete_login(
    mfa_token: &Secret,
    code: MfaCode,
    limits: MfaLimits,
) -> Result<MfaChallengeEntry, ErrorResponse> {
    let challenge = get_challenge(mfa_token, ChallengePurpose::Login)?;
    if !check_code(&challenge.user_id, code, limits)? {
        fail_challenge(&challenge, limits)?;
        return Err(invalid_mfa());
    }
    finish_challenge(&challenge)?;
    Ok(challenge)
}

/// Starts the enrollment of a method during a login, which requires it.
///
/// # Arguments
///
/// * `mfa_token` - The mfa-token of the first step with the purpose `enroll`
/// * `kind` - The kind of the new method
/// * `issuer` - Name of the service in the authenticator app (`auth.mfa_issuer`)
///
/// # Returns
///
/// The data for the setup in the authenticator app, `Unauthorized`, if the mfa-token is invalid,
/// or an error like `start_enrollment`.
pub fn start_login_enrollment(
    mfa_token: &Secret,
    kind: OtpKind,
    issuer: &str,
) -> Result<OtpProvisioning, ErrorResponse> {
    let challenge = get_challenge(mfa_token, ChallengePurpose::Enroll)?;
    start_enrollment(&challenge.user_id, kind, issuer)
}

/// Confirms the enrollment of a method during a login. The challenge is deleted afterwards, so the
/// session can be started without a second code.
///
/// # Arguments
///
/// * `mfa_token` - The mfa-token of the first step with the purpose `enroll`
/// * `kind` - The kind of the method
/// * `otp` - The first one-time-password of the authenticator app
/// * `limits` - The limits against the guessing of codes
///
/// # Returns
///
/// The completed challenge together with the new recovery-codes, `Unauthorized` for invalid
/// tokens and codes, `BadRequest`, if no enrollment was started, or an internal error.
pub fn confirm_login_enrollment(
    mfa_token: &Secret,
    kind: OtpKind,
    otp: &Secret,
    limits: MfaLimits,
) -> Result<(MfaChallengeEntry, Vec<Secret>), ErrorResponse> {
    let challenge = get_challenge(mfa_token, ChallengePurpose::Enroll)?;
    let codes = match confirm_enrollment(&challenge.user_id, kind, otp, limits) {
        Ok(codes) => codes,
        Err(ErrorResponse::Unauthorized(_)) => {
            fail_challenge(&challenge, limits)?;
            return Err(invalid_mfa());
        }
        Err(e) => return Err(e),
    };
    finish_challenge(&challenge)?;
    Ok((challenge, codes))
}

/// Deletes the expired challenges.
pub fn cleanup_expired_challenges() {
    if mfa_challenge_table::delete_expired_challenges().is_err() {
        log::warn!("Failed to delete the expired MFA-challenges");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use serial_test::serial;

    use crate::core::otp::totp::TotpMethod;
    use crate::database::user_table;

    pub(crate) const LIMITS: MfaLimits = MfaLimits {
        max_failed_attempts: 3,
        lockout_time: 300,
    };

    /// User for a test, which is deleted with its multi-factor authentication at the end.
    pub(crate) struct TestUser {
        pub(crate) user: UserEntry,
    }

    impl TestUser {
        pub(crate) fn new(is_admin: bool) -> Self {
            let user = UserEntry {
                id: format!("test-mfa-{}", uuid::Uuid::new_v4()),
                name: "mfa".to_string(),
                is_admin: is_admin.to_string(),
                token_version: 0,
                pw_hash: String::new(),
                salt: String::new(),
                created_at: Utc::now(),
                created_by: "admin".to_string(),
                updated_at: Utc::now(),
                updated_by: "admin".to_string(),
            };
            user_table::add_user(user.clone()).unwrap();
            TestUser { user }
        }

        pub(crate) fn id(&self) -> &str {
            &self.user.id
        }

        /// Enrolls a TOTP-method and returns the recovery-codes.
        pub(crate) fn enroll(&self) -> Vec<Secret> {
            enroll(self.id())
        }

        /// Returns a valid code of the confirmed method.
        pub(crate) fn code(&self) -> Secret {
            current_code(self.id())
        }
    }

    /// Enrolls a TOTP-method for a user and returns the recovery-codes.
    pub(crate) fn enroll(user_id: &str) -> Vec<Secret> {
        start_enrollment(user_id, OtpKind::Totp, "ainari").unwrap();
        let otp = unconfirmed_code(user_id, 0);
        confirm_enrollment(user_id, OtpKind::Totp, &otp, LIMITS).unwrap()
    }

    /// Returns a valid code of the confirmed method of a user, which is also accepted, if the
    /// code of the current time-step was already used before.
    pub(crate) fn current_code(user_id: &str) -> Secret {
        let method = confirmed_method(user_id).unwrap().unwrap();
        mfa_method_table::force_last_used(&method.id, 0);
        code_of(&method.secret, 0)
    }

    impl Drop for TestUser {
        fn drop(&mut self) {
            let _ = reset(self.id());
            let mut conn = crate::database::db_handle::DB_CONN.lock();
            use diesel::prelude::*;
            use user_table::users::dsl::*;
            let _ = diesel::delete(users.filter(id.eq(&self.user.id))).execute(&mut *conn);
        }
    }

    /// Code of a secret for the current time-step with an offset in steps.
    pub(crate) fn code_of(secret: &str, offset: i64) -> Secret {
        let method = TotpMethod::from_secret(secret).unwrap();
        let step = TotpMethod::step_of(now()) + offset;
        Secret::from(method.code_at_step(step as u64))
    }

    /// Code of the unconfirmed method of a user.
    pub(crate) fn unconfirmed_code(user_id: &str, offset: i64) -> Secret {
        let method = mfa_method_table::get_unconfirmed_method(user_id, "totp")
            .ok()
            .flatten()
            .unwrap();
        code_of(&method.secret, offset)
    }

    /// A code of the right format, which is not valid for the current time.
    pub(crate) fn wrong_code(valid: &Secret) -> Secret {
        let digit = (valid.reveal().as_bytes()[0] - b'0' + 1) % 10;
        Secret::from(format!("{digit}{}", &valid.reveal()[1..]))
    }

    fn is_err<T>(result: Result<T, ErrorResponse>, check: fn(&ErrorResponse) -> bool) -> bool {
        matches!(result, Err(ref e) if check(e))
    }

    #[test]
    fn test_mfa_required_for() {
        let mut user = UserEntry {
            id: "user".to_string(),
            name: "user".to_string(),
            is_admin: false.to_string(),
            token_version: 0,
            pw_hash: String::new(),
            salt: String::new(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };
        assert!(!mfa_required_for(&user, MfaRequired::None));
        assert!(!mfa_required_for(&user, MfaRequired::Admins));
        assert!(mfa_required_for(&user, MfaRequired::All));
        user.is_admin = true.to_string();
        assert!(!mfa_required_for(&user, MfaRequired::None));
        assert!(mfa_required_for(&user, MfaRequired::Admins));
        assert!(mfa_required_for(&user, MfaRequired::All));
    }

    #[test]
    #[serial]
    fn test_enrollment_round_trip() {
        let user = TestUser::new(false);
        let initial = status(&user.user, MfaRequired::None).unwrap();
        assert!(!initial.enabled);
        assert_eq!(initial.remaining_recovery_codes, 0);

        // confirm without a started enrollment
        let any_code = Secret::from("123456");
        assert!(is_err(
            confirm_enrollment(user.id(), OtpKind::Totp, &any_code, LIMITS),
            |e| matches!(e, ErrorResponse::BadRequest(_))
        ));

        let provisioning = start_enrollment(user.id(), OtpKind::Totp, "ainari").unwrap();
        assert_eq!(provisioning.kind, "totp");
        assert!(provisioning.otpauth_uri.reveal().contains(user.id()));
        assert!(!status(&user.user, MfaRequired::None).unwrap().enabled);

        // a wrong code doesn't confirm the method
        let otp = unconfirmed_code(user.id(), 0);
        assert!(is_err(
            confirm_enrollment(user.id(), OtpKind::Totp, &wrong_code(&otp), LIMITS),
            |e| matches!(e, ErrorResponse::Unauthorized(_))
        ));

        let codes = confirm_enrollment(user.id(), OtpKind::Totp, &otp, LIMITS).unwrap();
        assert_eq!(codes.len(), 10);
        let enabled = status(&user.user, MfaRequired::Admins).unwrap();
        assert!(enabled.enabled);
        assert_eq!(enabled.kind.as_deref(), Some("totp"));
        assert!(enabled.confirmed_at.is_some());
        assert_eq!(enabled.remaining_recovery_codes, 10);
        assert!(!enabled.required);
        assert!(has_confirmed_method(user.id()).unwrap());

        // no second enrollment, while a confirmed method exists
        assert!(is_err(
            start_enrollment(user.id(), OtpKind::Totp, "ainari"),
            |e| matches!(e, ErrorResponse::Conflict(_))
        ));
    }

    #[test]
    #[serial]
    fn test_disable_and_regenerate() {
        let user = TestUser::new(false);
        let codes = user.enroll();

        // disable requires exactly one code
        assert!(MfaCode::from_request(None, None).is_err());
        assert!(MfaCode::from_request(Some(&codes[0]), Some(&codes[1])).is_err());

        // new recovery-codes replace the old ones
        let wrong = wrong_code(&user.code());
        assert!(is_err(
            regenerate_recovery_codes(user.id(), &wrong, LIMITS),
            |e| matches!(e, ErrorResponse::Unauthorized(_))
        ));
        let new_codes = regenerate_recovery_codes(user.id(), &user.code(), LIMITS).unwrap();
        assert_eq!(new_codes.len(), 10);
        let old_code = MfaCode::RecoveryCode(&codes[0]);
        assert!(is_err(
            disable(&user.user, old_code, MfaRequired::None, LIMITS),
            |e| matches!(e, ErrorResponse::Unauthorized(_))
        ));

        // not, while it is required
        let otp = user.code();
        assert!(is_err(
            disable(&user.user, MfaCode::Otp(&otp), MfaRequired::All, LIMITS),
            |e| matches!(e, ErrorResponse::Forbidden(_))
        ));

        // with a recovery-code
        let recovery_code = MfaCode::RecoveryCode(&new_codes[0]);
        assert!(disable(&user.user, recovery_code, MfaRequired::None, LIMITS).is_ok());
        assert!(!has_confirmed_method(user.id()).unwrap());
        assert!(is_err(
            disable(&user.user, MfaCode::Otp(&otp), MfaRequired::None, LIMITS),
            |e| matches!(e, ErrorResponse::BadRequest(_))
        ));

        // with a one-time-password
        user.enroll();
        let otp = user.code();
        assert!(disable(&user.user, MfaCode::Otp(&otp), MfaRequired::Admins, LIMITS).is_ok());
        assert!(!status(&user.user, MfaRequired::None).unwrap().enabled);
    }

    #[test]
    #[serial]
    fn test_admin_reset() {
        let user = TestUser::new(false);
        user.enroll();
        let challenge = login_challenge(&user.user, None, MfaRequired::None, 60)
            .unwrap()
            .unwrap();
        assert!(reset(user.id()).is_ok());
        assert!(!has_confirmed_method(user.id()).unwrap());
        assert_eq!(
            mfa_recovery_code_table::count_unused_codes(user.id()).ok(),
            Some(0)
        );
        // the pending challenges are deleted as well
        let otp = Secret::from("123456");
        assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&otp), LIMITS).is_err());
        assert_eq!(mfa_challenge_table::count_challenges_of_user(user.id()), 0);
    }

    #[test]
    #[serial]
    fn test_lock_after_failed_attempts() {
        let user = TestUser::new(false);
        user.enroll();
        let otp = user.code();
        let wrong = wrong_code(&otp);

        for _ in 0..LIMITS.max_failed_attempts {
            assert!(!check_code(user.id(), MfaCode::Otp(&wrong), LIMITS).unwrap());
        }
        // also the valid code and the recovery-codes are rejected while the method is locked
        assert!(!check_code(user.id(), MfaCode::Otp(&otp), LIMITS).unwrap());
        let codes = regenerate_recovery_codes(user.id(), &otp, LIMITS);
        assert!(codes.is_err());

        // after the lock the valid code works again and resets the counter
        let method = confirmed_method(user.id()).unwrap().unwrap();
        assert!(method.locked_until.is_some());
        assert_eq!(method.failed_attempts, 0);
        {
            let mut conn = crate::database::db_handle::DB_CONN.lock();
            use crate::database::mfa_method_table::mfa_methods::dsl::*;
            use diesel::prelude::*;
            diesel::update(mfa_methods.filter(id.eq(&method.id)))
                .set(locked_until.eq(Some(now() - 1)))
                .execute(&mut *conn)
                .unwrap();
        }
        assert!(!check_code(user.id(), MfaCode::Otp(&wrong), LIMITS).unwrap());
        assert!(check_code(user.id(), MfaCode::Otp(&user.code()), LIMITS).unwrap());
        let method = confirmed_method(user.id()).unwrap().unwrap();
        assert_eq!(method.failed_attempts, 0);
    }

    /// Starts a login of a user, which requires a challenge.
    fn challenge_of(user: &TestUser, policy: MfaRequired, lifetime: u64) -> MfaChallengeResp {
        login_challenge(&user.user, Some("project".to_string()), policy, lifetime)
            .unwrap()
            .unwrap()
    }

    #[test]
    #[serial]
    fn test_login_challenge() {
        let user = TestUser::new(false);
        assert!(
            login_challenge(&user.user, None, MfaRequired::Admins, 60)
                .unwrap()
                .is_none()
        );

        user.enroll();
        let challenge = challenge_of(&user, MfaRequired::None, 60);
        assert_eq!(challenge.mfa_methods, vec!["totp", "recovery_code"]);
        assert!(!challenge.mfa_enrollment_required);
        assert_eq!(challenge.expires, 60);

        let otp = user.code();
        let completed = complete_login(&challenge.mfa_token, MfaCode::Otp(&otp), LIMITS).unwrap();
        assert_eq!(completed.user_id, user.id());
        assert_eq!(completed.project_id.as_deref(), Some("project"));

        // the same code can't be used for another login
        let next = challenge_of(&user, MfaRequired::None, 60);
        assert!(complete_login(&next.mfa_token, MfaCode::Otp(&otp), LIMITS).is_err());

        // the mfa-token can only be used once
        assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&user.code()), LIMITS).is_err());
        assert!(complete_login(&next.mfa_token, MfaCode::Otp(&user.code()), LIMITS).is_ok());

        // expired and unknown mfa-tokens
        let expired = challenge_of(&user, MfaRequired::None, 0);
        assert!(is_err(
            complete_login(&expired.mfa_token, MfaCode::Otp(&user.code()), LIMITS),
            |e| matches!(e, ErrorResponse::Unauthorized(_))
        ));
        let unknown = Secret::from("unknown");
        assert!(complete_login(&unknown, MfaCode::Otp(&user.code()), LIMITS).is_err());
    }

    #[test]
    #[serial]
    fn test_login_with_recovery_code() {
        let user = TestUser::new(false);
        let codes = user.enroll();

        let challenge = challenge_of(&user, MfaRequired::None, 60);
        let code = MfaCode::RecoveryCode(&codes[0]);
        assert!(complete_login(&challenge.mfa_token, code, LIMITS).is_ok());
        assert_eq!(
            status(&user.user, MfaRequired::None)
                .unwrap()
                .remaining_recovery_codes,
            9
        );

        // each code can only be used once
        let challenge = challenge_of(&user, MfaRequired::None, 60);
        let code = MfaCode::RecoveryCode(&codes[0]);
        assert!(complete_login(&challenge.mfa_token, code, LIMITS).is_err());
        let code = MfaCode::RecoveryCode(&codes[1]);
        assert!(complete_login(&challenge.mfa_token, code, LIMITS).is_ok());
    }

    #[test]
    #[serial]
    fn test_login_failed_attempts() {
        let user = TestUser::new(false);
        user.enroll();
        let wrong = wrong_code(&user.code());

        // the challenge is deleted after the maximal number of wrong codes
        let challenge = challenge_of(&user, MfaRequired::None, 60);
        for _ in 0..LIMITS.max_failed_attempts {
            assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&wrong), LIMITS).is_err());
        }
        assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&user.code()), LIMITS).is_err());

        // a valid code resets the counter of the method
        reset(user.id()).unwrap();
        user.enroll();
        let challenge = challenge_of(&user, MfaRequired::None, 60);
        for _ in 0..LIMITS.max_failed_attempts - 1 {
            assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&wrong), LIMITS).is_err());
        }
        assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&user.code()), LIMITS).is_ok());

        // the wrong codes of multiple challenges are counted together and lock the method
        let first = challenge_of(&user, MfaRequired::None, 60);
        for _ in 0..LIMITS.max_failed_attempts - 1 {
            assert!(complete_login(&first.mfa_token, MfaCode::Otp(&wrong), LIMITS).is_err());
        }
        let second = challenge_of(&user, MfaRequired::None, 60);
        assert!(complete_login(&second.mfa_token, MfaCode::Otp(&wrong), LIMITS).is_err());
        assert!(complete_login(&second.mfa_token, MfaCode::Otp(&user.code()), LIMITS).is_err());
        let third = challenge_of(&user, MfaRequired::None, 60);
        let code = MfaCode::RecoveryCode(&wrong);
        assert!(complete_login(&third.mfa_token, code, LIMITS).is_err());
    }

    #[test]
    #[serial]
    fn test_enforced_enrollment() {
        let user = TestUser::new(false);
        let admin = TestUser::new(true);

        // only for admins or all users
        assert!(
            login_challenge(&user.user, None, MfaRequired::Admins, 60)
                .unwrap()
                .is_none()
        );
        let challenge = challenge_of(&admin, MfaRequired::Admins, 60);
        assert!(challenge.mfa_enrollment_required);
        assert!(challenge.mfa_methods.is_empty());
        let challenge = challenge_of(&user, MfaRequired::All, 60);
        assert!(challenge.mfa_enrollment_required);

        // the mfa-token of an enrollment can't be used for the second step of a login and the
        // other way around
        let otp = Secret::from("123456");
        assert!(complete_login(&challenge.mfa_token, MfaCode::Otp(&otp), LIMITS).is_err());
        admin.enroll();
        let login = challenge_of(&admin, MfaRequired::Admins, 60);
        assert!(start_login_enrollment(&login.mfa_token, OtpKind::Totp, "ainari").is_err());

        // enrollment and confirmation with the mfa-token
        let token = &challenge.mfa_token;
        let provisioning = start_login_enrollment(token, OtpKind::Totp, "ainari").unwrap();
        assert!(provisioning.otpauth_uri.reveal().contains(user.id()));
        let otp = unconfirmed_code(user.id(), 0);
        assert!(is_err(
            confirm_login_enrollment(token, OtpKind::Totp, &wrong_code(&otp), LIMITS),
            |e| matches!(e, ErrorResponse::Unauthorized(_))
        ));
        let (completed, codes) =
            confirm_login_enrollment(token, OtpKind::Totp, &otp, LIMITS).unwrap();
        assert_eq!(completed.user_id, user.id());
        assert_eq!(codes.len(), 10);
        assert!(has_confirmed_method(user.id()).unwrap());

        // the mfa-token is used up, the next login requires the code
        assert!(start_login_enrollment(token, OtpKind::Totp, "ainari").is_err());
        let next = challenge_of(&user, MfaRequired::All, 60);
        assert!(!next.mfa_enrollment_required);
    }
}
