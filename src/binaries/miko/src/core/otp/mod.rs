// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

pub mod recovery_codes;
pub mod totp;

use std::str::FromStr;

use ainari_api_structs::mfa_structs::OtpProvisioning;

/// Kind of a one-time-password method of the multi-factor authentication.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OtpKind {
    /// Time-based one-time-passwords (RFC 6238)
    Totp,
}

impl OtpKind {
    /// Returns the value of the kind within the database and the API.
    ///
    /// # Returns
    ///
    /// The kind as string.
    pub fn as_str(&self) -> &'static str {
        match self {
            OtpKind::Totp => "totp",
        }
    }
}

impl FromStr for OtpKind {
    type Err = String;

    /// Parses the kind from the value of the database or the API.
    ///
    /// # Arguments
    ///
    /// * `value` - The kind as string
    ///
    /// # Returns
    ///
    /// The kind, or an error-message, if the kind is not supported.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "totp" => Ok(OtpKind::Totp),
            other => Err(format!(
                "MFA-method '{other}' is not supported. Supported methods: [ totp ]"
            )),
        }
    }
}

/// Common interface of the one-time-password methods, so methods like HOTP (RFC 4226) can be
/// added later without changes of the API or the database.
pub trait OtpMethod {
    /// Creates the data for the setup of the method in an authenticator app.
    ///
    /// # Arguments
    ///
    /// * `issuer` - Name of the service, which is shown in the authenticator app
    /// * `account` - Name of the account within the authenticator app, like the ID of the user
    ///
    /// # Returns
    ///
    /// The secret, the `otpauth://`-URI and its QR-code, or an error-message.
    fn provisioning(&self, issuer: &str, account: &str) -> Result<OtpProvisioning, String>;

    /// Verifies a one-time-password.
    ///
    /// # Arguments
    ///
    /// * `code` - The one-time-password of the user
    /// * `last_used` - The stored state of the last accepted password. For TOTP it is the last
    ///   accepted time-step, for HOTP it would be the counter.
    /// * `now` - The current time as unix-timestamp in seconds
    ///
    /// # Returns
    ///
    /// The new value of `last_used`, if the password is valid and was not used before, else None.
    fn verify(&self, code: &str, last_used: i64, now: i64) -> Option<i64>;
}

/// Creates a new method of the given kind with a new random secret.
///
/// # Arguments
///
/// * `kind` - The kind of the method
///
/// # Returns
///
/// The method together with its secret, which has to be stored, or an error-message.
pub fn new_method(kind: OtpKind) -> Result<(Box<dyn OtpMethod>, String), String> {
    match kind {
        OtpKind::Totp => {
            let (method, secret) = totp::TotpMethod::generate()?;
            Ok((Box::new(method), secret))
        }
    }
}

/// Loads a method with its stored secret.
///
/// # Arguments
///
/// * `kind` - The kind of the method
/// * `secret` - The stored secret of the method
///
/// # Returns
///
/// The method, or an error-message, if the secret is invalid.
pub fn load_method(kind: OtpKind, secret: &str) -> Result<Box<dyn OtpMethod>, String> {
    match kind {
        OtpKind::Totp => Ok(Box::new(totp::TotpMethod::from_secret(secret)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kind_conversion() {
        assert_eq!(OtpKind::from_str("totp"), Ok(OtpKind::Totp));
        assert_eq!(OtpKind::Totp.as_str(), "totp");
        assert!(OtpKind::from_str("hotp").is_err());
        assert!(OtpKind::from_str("TOTP").is_err());
    }

    #[test]
    fn test_new_and_load_method() {
        let (method, secret) = new_method(OtpKind::Totp).unwrap();
        let loaded = load_method(OtpKind::Totp, &secret).unwrap();
        let provisioning = method.provisioning("ainari", "user").unwrap();
        assert_eq!(provisioning.secret.reveal(), secret);
        assert_eq!(
            loaded.provisioning("ainari", "user").unwrap().otpauth_uri,
            provisioning.otpauth_uri
        );
        assert!(load_method(OtpKind::Totp, "not base32!").is_err());
    }
}
