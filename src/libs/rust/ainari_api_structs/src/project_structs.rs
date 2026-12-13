// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::collections::BTreeMap;

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

use ainari_common::enums::ProjectRole;

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProjectCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub id: String,
    #[validate(length(min = 4, max = 127))]
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectResp {
    pub id: String,
    pub name: String,
    /// lock of the project during a backup or restore, None if the project is not locked
    #[serde(default)]
    pub lock: Option<ProjectLock>,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectBasicResp {
    pub id: String,
    pub name: String,
    /// lock of the project during a backup or restore, None if the project is not locked
    #[serde(default)]
    pub lock: Option<ProjectLock>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectListResp {
    pub projects: Vec<ProjectBasicResp>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectInvitedResp {
    pub project_id: String,
    pub project_role: ProjectRole,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectInvitedListResp {
    pub projects: Vec<ProjectInvitedResp>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectMemberResp {
    pub user_id: String,
    pub project_role: ProjectRole,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectMemberListResp {
    pub members: Vec<ProjectMemberResp>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProjectAddUserReq {
    #[validate(length(min = 4, max = 127))]
    pub user_id: String,
    pub project_role: ProjectRole,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectAddUserResp {
    pub user_id: String,
    pub project_id: String,
    pub project_role: ProjectRole,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProjectRemoveUserReq {
    #[validate(length(min = 4, max = 127))]
    pub user_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectResourceCountInternalResp {
    /// number of the existing resources of the project, by the type of the resource
    pub resource_counts: BTreeMap<String, i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProjectLockReq {
    /// job, which locks the project. Only this job can remove the lock again.
    pub job_uuid: Uuid,
    /// description, why the project is locked, like the backup or restore, which is running
    #[validate(length(min = 1, max = 4096))]
    pub reason: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ProjectLockAdminReq {
    /// description, why the admin has locked the project
    #[validate(length(min = 1, max = 4096))]
    pub reason: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectUnlockReq {
    /// job, which has locked the project
    pub job_uuid: Uuid,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct ProjectLock {
    /// job, which has locked the project
    pub locked_by_job: Uuid,
    /// description, why the project is locked
    pub lock_reason: String,
    pub locked_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct ProjectLockResp {
    pub project_id: String,
    /// lock of the project, None if the project is not locked
    pub lock: Option<ProjectLock>,
    /// Seconds, after which all components know the change of the lock. A job has to wait this
    /// time after locking, before it reads the project.
    #[serde(default)]
    pub effective_after: u64,
}
