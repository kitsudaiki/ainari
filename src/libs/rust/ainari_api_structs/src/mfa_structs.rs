// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use validator::Validate;

use ainari_common::secret::Secret;

/// Data for the setup of a new one-time-password method in an authenticator app. It is only
/// returned at the start of the enrollment.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct OtpProvisioning {
    /// Kind of the method, like `totp`
    pub kind: String,
    /// Secret of the method in base32, for a manual input into the authenticator app
    pub secret: Secret,
    /// `otpauth://`-URI of the method, which is also the content of the QR-code
    pub otpauth_uri: Secret,
    /// QR-code of the `otpauth://`-URI as SVG
    pub qr_code_svg: Secret,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct MfaConfirmReq {
    /// Current one-time-password of the authenticator app
    #[validate(length(min = 6, max = 10))]
    pub otp: Secret,
}

/// Second factor to confirm a change of the multi-factor authentication. Exactly one of both
/// fields has to be set.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct MfaCodeReq {
    /// Current one-time-password of the authenticator app
    #[validate(length(min = 6, max = 10))]
    pub otp: Option<Secret>,
    /// One of the unused recovery-codes
    #[validate(length(min = 1, max = 64))]
    pub recovery_code: Option<Secret>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct MfaStatusResp {
    /// true, if the user has a confirmed method, so the login requires a second factor
    pub enabled: bool,
    /// Kind of the confirmed method, like `totp`
    pub kind: Option<String>,
    /// Time of the confirmation of the method as unix-timestamp in seconds
    pub confirmed_at: Option<i64>,
    /// Number of the recovery-codes, which are not used yet
    pub remaining_recovery_codes: u64,
    /// true, if the config of miko requires the multi-factor authentication for the user, so it
    /// can't be disabled
    pub required: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct RecoveryCodesResp {
    /// New recovery-codes, which replace all older ones. They are only shown once and each of them
    /// can be used once instead of a one-time-password.
    pub recovery_codes: Vec<Secret>,
}
