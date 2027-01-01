// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct NetworkCreateReq {
    pub name: String,
    pub subnet: String,
    /// Don't encrypt the traffic between the virtual machines of the network, which run on
    /// different hosts. The network gets neither IPsec-encryption nor a MLS-group then.
    #[serde(default)]
    pub disable_encryption: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct NetworkResp {
    pub uuid: Uuid,
    pub name: String,
    pub subnet: String,
    pub disable_encryption: bool,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct NetworkBasicResp {
    pub uuid: Uuid,
    pub name: String,
    pub subnet: String,
    pub disable_encryption: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct NetworkListResp {
    pub networks: Vec<NetworkBasicResp>,
}
