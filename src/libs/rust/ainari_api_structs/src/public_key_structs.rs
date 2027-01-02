// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use uuid::Uuid;
use validator::Validate;

/// Kind of a public-key.
#[derive(
    Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq, JsonSchema, ApiComponent,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PublicKeyType {
    /// An ssh-public-key, which is injected into virtual_machines
    #[default]
    Ssh,
    /// A WireGuard-public-key, which is a peer of a VPN server
    Wireguard,
}

impl PublicKeyType {
    /// Value of the key-type, like it is stored in the database
    pub fn as_str(&self) -> &'static str {
        match self {
            PublicKeyType::Ssh => "SSH",
            PublicKeyType::Wireguard => "WIREGUARD",
        }
    }
}

impl std::fmt::Display for PublicKeyType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for PublicKeyType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "SSH" => Ok(PublicKeyType::Ssh),
            "WIREGUARD" => Ok(PublicKeyType::Wireguard),
            _ => Err(format!("'{value}' is not a valid key-type")),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct PublicKeyUploadReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    /// Kind of the key, `SSH` if not given
    #[serde(default)]
    pub key_type: PublicKeyType,
    /// The key itself: an ssh-public-key in its one-line openssh-representation, or a
    /// WireGuard-public-key in its base64-representation of `wg pubkey`. The fingerprint is not
    /// provided here, but calculated from this key by the server.
    #[validate(length(min = 8, max = 4096))]
    pub public_key: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct PublicKeyListQuery {
    /// Kind of the keys to list. Without it, the keys of all kinds are listed.
    pub key_type: Option<PublicKeyType>,
}

/// Public representation of a public-key, which only contains the fingerprint of the key. The
/// fingerprint of a WireGuard-key is the key itself, like WireGuard shows its peers.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct PublicKeyResp {
    pub uuid: Uuid,
    pub name: String,
    pub key_type: PublicKeyType,
    pub fingerprint: String,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct PublicKeyBasicResp {
    pub uuid: Uuid,
    pub name: String,
    pub key_type: PublicKeyType,
    pub fingerprint: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct PublicKeyListResp {
    pub public_keys: Vec<PublicKeyBasicResp>,
}

/// Internal representation of a public-key for other components of the backend, which also
/// contains the key itself.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct PublicKeyInternalResp {
    pub uuid: Uuid,
    pub name: String,
    pub key_type: PublicKeyType,
    pub public_key: String,
    pub fingerprint: String,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}
