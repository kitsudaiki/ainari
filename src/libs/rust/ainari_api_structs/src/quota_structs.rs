// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct QuotaResp {
    pub project_id: String,
    pub max_virtual_machine: i32,
    pub max_image: i32,
    pub max_secret: i32,
    pub max_network: i32,
    pub max_floating_ip: i32,
    /// maximum number of volumes, including the snapshot-volumes
    pub max_volume: i32,
    /// maximum size of all volumes together in GiB
    pub max_volume_size: i32,
    /// maximum number of objects (files and directories) in the object store
    pub max_object: i32,
    /// maximum size of all files of the object store together in GiB
    pub max_object_size: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct QuotaSetReq {
    pub max_virtual_machine: i32,
    pub max_image: i32,
    pub max_secret: i32,
    pub max_network: i32,
    pub max_floating_ip: i32,
    /// maximum number of volumes, including the snapshot-volumes
    pub max_volume: i32,
    /// maximum size of all volumes together in GiB
    pub max_volume_size: i32,
    /// maximum number of objects (files and directories) in the object store
    pub max_object: i32,
    /// maximum size of all files of the object store together in GiB
    pub max_object_size: i32,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct QuotaBasicResp {
    pub project_id: String,
    pub max_virtual_machine: i32,
    pub max_image: i32,
    pub max_secret: i32,
    pub max_network: i32,
    pub max_floating_ip: i32,
    /// maximum number of volumes, including the snapshot-volumes
    pub max_volume: i32,
    /// maximum size of all volumes together in GiB
    pub max_volume_size: i32,
    /// maximum number of objects (files and directories) in the object store
    pub max_object: i32,
    /// maximum size of all files of the object store together in GiB
    pub max_object_size: i32,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct QuotaListResp {
    pub quotas: Vec<QuotaBasicResp>,
}
