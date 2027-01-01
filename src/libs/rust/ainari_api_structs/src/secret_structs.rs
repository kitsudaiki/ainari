// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

use ainari_common::secret::Secret;

/// Kind of owner of the secrets, which encrypt the disks within a backup. They belong to the
/// backup and not to the project, so they don't count to the quota of the project, don't block
/// the deletion of the project and can't be deleted by the users.
pub const SECRET_OWNER_BACKUP: &str = "backup";

/// Kind of owner of the secret, which encrypts the private files of the object store of a project.
/// There is at most one per project, it is created by ryokan with the first private file and
/// deleted with the last one.
pub const SECRET_OWNER_OBJECT_STORE: &str = "object_store";

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct SecretCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    #[validate(length(min = 8, max = 4096))]
    pub secret_payload: Secret,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct SecretCloneInternalReq {
    pub secret_uuid: Uuid,
    pub owned_by: String,
    pub resource_uuid: Uuid,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct SecretGenerateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct SecretGenerateInternalReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    pub owned_by: String,
    pub resource_uuid: Uuid,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct SecretResp {
    pub uuid: Uuid,
    pub name: String,
    pub owned_by: String,
    pub resource_uuid: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct SecretWithPayloadResp {
    pub secret_payload: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct SecretBasicResp {
    pub uuid: Uuid,
    pub name: String,
    pub owned_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct SecretListResp {
    pub secrets: Vec<SecretBasicResp>,
}
