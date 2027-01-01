// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VersionResp {
    pub version: String,
    pub commit_hash: String,
    pub timestamp: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ReadyResp {
    pub api: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct Count {
    pub number_of_items: u64,
}

/// Serde default for every `vni` field of the API: the shared tenant.
///
/// A payload that never mentions a tenant describes exactly the setup it
/// described before tenants existed, so leaving the field out has to keep
/// working everywhere it appears.
///
/// # Arguments
/// None
///
/// # Returns
/// `VNI_DEFAULT`, i.e. 0
pub fn default_vni() -> u32 {
    torii_common::VNI_DEFAULT
}
