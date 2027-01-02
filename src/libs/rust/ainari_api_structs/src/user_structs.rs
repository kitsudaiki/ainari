// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use validator::Validate;

use ainari_common::enums::ProjectRole;
use ainari_common::secret::Secret;

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct UserCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub id: String,
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    #[validate(length(min = 8, max = 4096))]
    pub passphrase: Secret,
    pub is_admin: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct UserResp {
    pub id: String,
    pub name: String,
    pub is_admin: String,
    /// true, if the user has a confirmed method of the multi-factor authentication
    pub mfa_enabled: bool,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct UserBasicResp {
    pub id: String,
    pub name: String,
    pub is_admin: String,
    /// true, if the user has a confirmed method of the multi-factor authentication
    pub mfa_enabled: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct UserListResp {
    pub users: Vec<UserBasicResp>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct UserSetProjectRoleReq {
    #[validate(length(min = 4, max = 127))]
    pub project_id: String,
    pub project_role: ProjectRole,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct UserSetProjectRoleResp {
    pub user_id: String,
    pub project_id: String,
    pub project_role: ProjectRole,
}
