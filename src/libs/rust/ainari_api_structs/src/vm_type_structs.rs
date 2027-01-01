// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct VmTypeCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    #[validate(range(min = 1))]
    pub number_of_cores: i32,
    /// memory of the vm-type in MiB
    #[validate(range(min = 1))]
    pub amount_of_memory: i64,
    /// size of the local root-disk of the virtual_machines of the vm-type in GiB
    #[validate(range(min = 1))]
    pub disk_size: i64,
}

/// Only the values, which are set, are updated.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct VmTypeUpdateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: Option<String>,
    #[validate(range(min = 1))]
    pub number_of_cores: Option<i32>,
    /// memory of the vm-type in MiB
    #[validate(range(min = 1))]
    pub amount_of_memory: Option<i64>,
    /// size of the local root-disk of the virtual_machines of the vm-type in GiB
    #[validate(range(min = 1))]
    pub disk_size: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VmTypeResp {
    pub uuid: Uuid,
    pub name: String,
    pub number_of_cores: i32,
    /// memory of the vm-type in MiB
    pub amount_of_memory: i64,
    /// size of the local root-disk of the virtual_machines of the vm-type in GiB
    pub disk_size: i64,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VmTypeBasicResp {
    pub uuid: Uuid,
    pub name: String,
    pub number_of_cores: i32,
    /// memory of the vm-type in MiB
    pub amount_of_memory: i64,
    /// size of the local root-disk of the virtual_machines of the vm-type in GiB
    pub disk_size: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VmTypeListResp {
    pub vm_types: Vec<VmTypeBasicResp>,
}
