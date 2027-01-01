// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProxyCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub target_address: String,
    pub virtual_machine_uuid: Uuid,
}

/// Points an existing proxy at another target, while it keeps its address, for example after its
/// virtual_machine was migrated to another sakura-host
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProxyUpdateReq {
    #[validate(length(min = 4, max = 127))]
    pub target_address: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProxyResp {
    pub uuid: Uuid,
    /// Address, under which the clients reach the target over the proxy, like
    /// `https://<vm-uuid>.<domain>:<port>`
    pub address: String,
    pub target_address: String,
    pub virtual_machine_uuid: Uuid,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProxyBasicResp {
    pub uuid: Uuid,
    /// Address, under which the clients reach the target over the proxy
    pub address: String,
    pub target_address: String,
    pub virtual_machine_uuid: Uuid,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProxyListResp {
    pub proxys: Vec<ProxyBasicResp>,
}
