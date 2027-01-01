// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Default, Clone, JsonSchema, ApiComponent)]
pub struct EndpointField {
    pub public_address: String,
    pub internal_address: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct EndpontsResp {
    pub hanami: EndpointField,
    pub ryokan: EndpointField,
    pub torii: EndpointField,
    pub omamori: EndpointField,
    #[serde(default)]
    pub izakaya: EndpointField,
    #[serde(default)]
    pub omikuji: EndpointField,
    /// Orchestrator of the backups and restores. It is optional, so the clients still understand
    /// a miko, which doesn't know isekai yet.
    #[serde(default)]
    pub isekai: EndpointField,
}
