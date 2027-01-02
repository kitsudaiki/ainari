// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use qrcode::QrCode;
use qrcode::render::svg;
use subtle::ConstantTimeEq;
use totp_rs::{Builder, Secret as TotpSecret, Totp};

use super::{OtpKind, OtpMethod};

use ainari_api_structs::mfa_structs::OtpProvisioning;
use ainari_common::secret::Secret;

/// Duration of a time-step in seconds
const STEP_SECONDS: i64 = 30;

/// Number of time-steps before and after the current one, which are also accepted, because the
/// clocks of the server and the device of the user are not exactly the same
const ALLOWED_SKEW: i64 = 1;

/// Time-based one-time-passwords (RFC 6238) with SHA1, 6 digits and 30 seconds per step. These
/// are the defaults of all common authenticator apps.
pub struct TotpMethod {
    totp: Totp,
}

impl TotpMethod {
    /// Creates a new method with a random secret of 160 bits.
    ///
    /// # Returns
    ///
    /// The method together with its secret in base32 without padding, or an error-message.
    pub fn generate() -> Result<(Self, String), String> {
        let secret = TotpSecret::generate();
        let encoded = secret.to_base32();
        Ok((Self::new(secret)?, encoded))
    }

    /// Loads a method with its stored secret.
    ///
    /// # Arguments
    ///
    /// * `secret` - The secret in base32 without padding
    ///
    /// # Returns
    ///
    /// The method, or an error-message, if the secret is invalid.
    pub fn from_secret(secret: &str) -> Result<Self, String> {
        let secret =
            TotpSecret::try_from_base32(secret).map_err(|e| format!("Invalid TOTP-secret: {e}"))?;
        Self::new(secret)
    }

    /// Creates the method with the default parameters of the authenticator apps.
    ///
    /// # Arguments
    ///
    /// * `secret` - The secret of the method
    ///
    /// # Returns
    ///
    /// The method, or an error-message, if the secret is too short.
    fn new(secret: TotpSecret) -> Result<Self, String> {
        let totp = Self::builder(secret)
            .build()
            .map_err(|e| format!("Invalid TOTP-parameters: {e}"))?;
        Ok(TotpMethod { totp })
    }

    /// Creates a builder with the parameters of the method.
    ///
    /// # Arguments
    ///
    /// * `secret` - The secret of the method
    ///
    /// # Returns
    ///
    /// The builder.
    fn builder(secret: TotpSecret) -> Builder {
        Builder::new()
            .with_secret(secret)
            .with_digits(6)
            .with_skew(0)
            .with_step_duration(STEP_SECONDS as u64)
    }

    /// Creates the one-time-password of a time-step.
    ///
    /// # Arguments
    ///
    /// * `step` - The time-step, which is the unix-time divided by 30
    ///
    /// # Returns
    ///
    /// The one-time-password.
    pub fn code_at_step(&self, step: u64) -> String {
        self.totp.generate(step * STEP_SECONDS as u64).to_string()
    }

    /// Returns the time-step of a point in time.
    ///
    /// # Arguments
    ///
    /// * `time` - The unix-timestamp in seconds
    ///
    /// # Returns
    ///
    /// The time-step.
    pub fn step_of(time: i64) -> i64 {
        time.div_euclid(STEP_SECONDS)
    }
}

impl OtpMethod for TotpMethod {
    fn provisioning(&self, issuer: &str, account: &str) -> Result<OtpProvisioning, String> {
        // the colon separates the issuer and the account within the label of the URI, so it is
        // not allowed in both of them
        let totp = Self::builder(self.totp.secret().clone())
            .with_issuer(Some(issuer.replace(':', "_")))
            .with_account_name(account.replace(':', "_"))
            .build()
            .map_err(|e| format!("Invalid TOTP-parameters: {e}"))?;
        let otpauth_uri = totp
            .to_url()
            .map_err(|e| format!("Failed to create otpauth-URI: {e}"))?;
        let qr_code_svg = QrCode::new(otpauth_uri.as_bytes())
            .map_err(|e| format!("Failed to create QR-code: {e}"))?
            .render::<svg::Color>()
            .min_dimensions(200, 200)
            .build();

        Ok(OtpProvisioning {
            kind: OtpKind::Totp.as_str().to_string(),
            secret: Secret::from(totp.secret().to_base32()),
            otpauth_uri: Secret::from(otpauth_uri),
            qr_code_svg: Secret::from(qr_code_svg),
        })
    }

    fn verify(&self, code: &str, last_used: i64, now: i64) -> Option<i64> {
        let current = Self::step_of(now);
        let mut accepted = None;
        // all steps of the window are checked, also after a match, so the duration doesn't
        // reveal which step matched. Only steps after the last accepted one are valid, so a
        // password can't be used twice.
        for step in (current - ALLOWED_SKEW)..=(current + ALLOWED_SKEW) {
            if step < 0 {
                continue;
            }
            let matches: bool = self
                .code_at_step(step as u64)
                .as_bytes()
                .ct_eq(code.as_bytes())
                .into();
            if matches && step > last_used && accepted.is_none() {
                accepted = Some(step);
            }
        }
        accepted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Secret of the test-vectors of RFC 6238 for SHA1
    const RFC_SECRET: &[u8] = b"12345678901234567890";

    fn rfc_method() -> TotpMethod {
        TotpMethod::from_secret(&TotpSecret::from(RFC_SECRET.to_vec()).to_base32()).unwrap()
    }

    #[test]
    fn test_rfc6238_vectors() {
        // the RFC uses 8 digits, the method 6 digits, which are the last 6 of the 8
        let vectors = [
            (59, "94287082"),
            (1111111109, "07081804"),
            (1111111111, "14050471"),
            (1234567890, "89005924"),
            (2000000000, "69279037"),
            (20000000000, "65353130"),
        ];
        let generator = Builder::new()
            .with_secret(RFC_SECRET.to_vec())
            .with_digits(8)
            .build()
            .unwrap();
        let method = rfc_method();
        for (time, expected) in vectors {
            assert_eq!(generator.generate(time).to_string(), expected);
            let step = TotpMethod::step_of(time as i64) as u64;
            assert_eq!(method.code_at_step(step), expected[2..]);
        }
    }

    #[test]
    fn test_verify_window_and_replay() {
        let method = rfc_method();
        let now = 1111111111;
        let step = TotpMethod::step_of(now);
        let code = |offset: i64| method.code_at_step((step + offset) as u64);

        // the steps directly before and after are accepted for the skew of the clocks
        assert_eq!(method.verify(&code(0), 0, now), Some(step));
        assert_eq!(method.verify(&code(-1), 0, now), Some(step - 1));
        assert_eq!(method.verify(&code(1), 0, now), Some(step + 1));
        // two steps are too far away
        assert_eq!(method.verify(&code(-2), 0, now), None);
        assert_eq!(method.verify(&code(2), 0, now), None);

        // a used step and older steps are rejected
        assert_eq!(method.verify(&code(0), step, now), None);
        assert_eq!(method.verify(&code(-1), step, now), None);
        assert_eq!(method.verify(&code(1), step, now), Some(step + 1));

        // wrong codes
        assert_eq!(method.verify("000000x", 0, now), None);
        assert_eq!(method.verify("", 0, now), None);
    }

    #[test]
    fn test_provisioning() {
        let (method, secret) = TotpMethod::generate().unwrap();
        // 160 bits are 32 characters in base32
        assert_eq!(secret.len(), 32);

        let provisioning = method.provisioning("ainari", "test:user").unwrap();
        assert_eq!(provisioning.kind, "totp");
        assert_eq!(provisioning.secret.reveal(), secret);
        let uri = provisioning.otpauth_uri.reveal();
        assert!(uri.starts_with("otpauth://totp/ainari:test_user?"));
        assert!(uri.contains(&format!("secret={secret}")));
        assert!(uri.contains("issuer=ainari"));
        let svg = provisioning.qr_code_svg.reveal();
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
    }
}
