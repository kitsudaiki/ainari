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

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use uuid::Uuid;
use validator::Validate;

use crate::storage_structs::{StorageBackendType, VolumeConnection, VolumeState};

/// Maximum size of a single volume in GiB, which is also the limit of the validation of the
/// requests (it has to be a literal there)
pub const MAX_VOLUME_SIZE: u64 = 65536;

/// State of a volume in ryokan. Only a volume with the state `AVAILABLE` can be attached, resized
/// or deleted.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, JsonSchema, ApiComponent)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VolumeStatus {
    /// The volume is created in the storage-backend of the onsen
    Creating,
    /// The volume exists and is not used by a virtual_machine
    Available,
    /// The volume is attached by a sakura-host
    Attaching,
    /// The volume is the disk of a virtual_machine
    InUse,
    /// The volume is detached by a sakura-host
    Detaching,
    /// The volume is grown in the storage-backend of the onsen
    Resizing,
    /// A snapshot is restored into the volume
    Restoring,
    /// The volume is deleted. A failed deletion stays in this state and can be repeated.
    Deleting,
    /// The volume is broken and can only be deleted
    Error,
}

impl VolumeStatus {
    /// Value of the status, like it is stored in the database
    pub fn as_str(&self) -> &'static str {
        match self {
            VolumeStatus::Creating => "CREATING",
            VolumeStatus::Available => "AVAILABLE",
            VolumeStatus::Attaching => "ATTACHING",
            VolumeStatus::InUse => "IN_USE",
            VolumeStatus::Detaching => "DETACHING",
            VolumeStatus::Resizing => "RESIZING",
            VolumeStatus::Restoring => "RESTORING",
            VolumeStatus::Deleting => "DELETING",
            VolumeStatus::Error => "ERROR",
        }
    }
}

impl std::fmt::Display for VolumeStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for VolumeStatus {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "CREATING" => Ok(VolumeStatus::Creating),
            "AVAILABLE" => Ok(VolumeStatus::Available),
            "ATTACHING" => Ok(VolumeStatus::Attaching),
            "IN_USE" => Ok(VolumeStatus::InUse),
            "DETACHING" => Ok(VolumeStatus::Detaching),
            "RESIZING" => Ok(VolumeStatus::Resizing),
            "RESTORING" => Ok(VolumeStatus::Restoring),
            "DELETING" => Ok(VolumeStatus::Deleting),
            "ERROR" => Ok(VolumeStatus::Error),
            _ => Err(format!("'{value}' is not a valid volume-status")),
        }
    }
}

/// Request to create a new, empty volume
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct VolumeCreateReq {
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    /// Size of the volume in GiB
    #[validate(range(min = 1, max = 65536))]
    pub size: u64,
}

/// Request to grow a volume
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct VolumeResizeReq {
    /// New size of the volume in GiB, which must be bigger than the current size
    #[validate(range(min = 1, max = 65536))]
    pub size: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeResp {
    pub uuid: Uuid,
    pub name: String,
    /// Size of the volume in GiB
    pub size: u64,
    pub volume_status: VolumeStatus,
    /// Type of the storage-backend, which stores the volume
    pub backend_type: StorageBackendType,
    /// True, if the volume was already formatted by a sakura-host
    pub is_initialized: bool,
    /// True, if the volume is a snapshot of the root-disk of a virtual_machine
    pub is_snapshot: bool,
    /// Virtual_machine, which uses the volume as disk
    pub attached_vm_uuid: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeBasicResp {
    pub uuid: Uuid,
    pub name: String,
    /// Size of the volume in GiB
    pub size: u64,
    pub volume_status: VolumeStatus,
    pub is_snapshot: bool,
    /// Virtual_machine, which uses the volume as disk
    pub attached_vm_uuid: Option<Uuid>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeListResp {
    pub volumes: Vec<VolumeBasicResp>,
}

/// Volume with the values, which a sakura-host needs to check and attach it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct VolumeInternalResp {
    pub uuid: Uuid,
    /// Name of the volume in the storage-backend, which is part of the name of its LUKS-mapping
    pub backend_id: Uuid,
    pub name: String,
    /// Onsen-host, which stores the volume
    pub host_uuid: Uuid,
    pub backend_type: StorageBackendType,
    /// Size of the volume in GiB
    pub size: u64,
    pub volume_status: VolumeStatus,
    /// True, if the volume was already formatted by a sakura-host
    pub is_initialized: bool,
    pub is_snapshot: bool,
    /// Secret in the omamori, which is the passphrase of the LUKS-encryption
    pub secret_uuid: Uuid,
    /// Virtual_machine, which uses the volume
    pub attached_vm_uuid: Option<Uuid>,
    /// Sakura-host, which has the volume open
    pub attached_host_uuid: Option<Uuid>,
    /// Target sakura-host during a migration of the virtual_machine
    pub migration_host_uuid: Option<Uuid>,
    /// Name of the copy of a snapshot in the storage-backend during a restore, or of the
    /// replaced object, which is still removed after the restore
    pub restore_backend_id: Option<Uuid>,
    /// Onsen-host, which stores `restore_backend_id`
    pub restore_host_uuid: Option<Uuid>,
    pub project_id: String,
}

/// Request of a sakura-host to attach a volume to a virtual_machine.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeAttachInternalReq {
    /// Virtual_machine, which uses the volume as disk
    pub vm_uuid: Uuid,
    /// Sakura-host, which opens the volume
    pub sakura_host_uuid: Uuid,
}

/// Everything, which a sakura-host needs to open a volume.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct VolumeAttachInternalResp {
    pub volume: VolumeInternalResp,
    /// How the sakura-host reaches the volume in the storage-backend
    pub connection: VolumeConnection,
}

/// Confirmation of a sakura-host, that a volume is open and used by the virtual_machine.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeAttachedInternalReq {
    pub vm_uuid: Uuid,
    /// True, if the sakura-host has formatted the volume with LUKS
    pub initialized: bool,
}

/// Request of a sakura-host to detach a volume from a virtual_machine, after it closed it.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeDetachInternalReq {
    pub vm_uuid: Uuid,
}

/// Request of the target sakura-host of a migration to open the volume of the virtual_machine.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeMigrationInternalReq {
    /// Virtual_machine, which uses the volume
    pub vm_uuid: Uuid,
    /// Sakura-host, which runs the virtual_machine after the migration
    pub target_host_uuid: Uuid,
}

/// Request to finish the migration of the virtual_machine of a volume.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeMigrationFinishInternalReq {
    /// Virtual_machine, which uses the volume
    pub vm_uuid: Uuid,
    /// Target sakura-host of the migration
    pub target_host_uuid: Uuid,
    /// True, if the virtual_machine runs on the target now, otherwise it stays on the source
    pub success: bool,
}

/// Request of a sakura-host to register a new snapshot-volume, into which it copies the
/// root-disk of a virtual_machine.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct VolumeSnapshotInternalReq {
    /// UUID of the new snapshot-volume
    pub uuid: Uuid,
    #[validate(length(min = 4, max = 127))]
    pub name: String,
    /// Size of the snapshot in GiB, which is the size of the source-volume
    #[validate(range(min = 1, max = 65536))]
    pub size: u64,
    /// Already existing secret in the omamori, which is cloned for the snapshot. Without it, a
    /// new secret is generated for the snapshot.
    #[serde(default)]
    pub secret_uuid: Option<Uuid>,
}

/// Request of a sakura-host to set the state of a snapshot-volume at the end of its creation.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeStatusInternalReq {
    /// New state, only `AVAILABLE` or `ERROR`
    pub volume_status: VolumeStatus,
}

/// Request of a sakura-host to restore a snapshot-volume into the volume of a virtual_machine.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeRestoreInternalReq {
    /// Virtual_machine, which uses the volume
    pub vm_uuid: Uuid,
    /// Snapshot-volume, which is restored
    pub snapshot_uuid: Uuid,
}

/// Copy of a snapshot, which replaces the content of a volume at the end of a restore.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct VolumeRestoreCopy {
    /// Name of the copy in the storage-backend, which is part of the name of its LUKS-mapping
    pub backend_id: Uuid,
    /// Onsen-host, which stores the copy
    pub host_uuid: Uuid,
    /// Secret in the omamori, which is the passphrase of the LUKS-encryption of the copy
    pub secret_uuid: Uuid,
    /// How the sakura-host reaches the copy in the storage-backend
    pub connection: VolumeConnection,
}

/// State of the copy of a snapshot during a restore.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct VolumeRestoreInternalResp {
    /// State of the copy. A failed copy is removed by `restore/finish/internal`.
    pub state: VolumeState,
    /// The copy, as soon as it is `READY`
    pub copy: Option<VolumeRestoreCopy>,
}

/// Request of a sakura-host to finish the restore of a volume.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct VolumeRestoreFinishInternalReq {
    /// Virtual_machine, which uses the volume
    pub vm_uuid: Uuid,
    /// True, if the virtual_machine was booted with the copy, which replaces the old content
    /// then. Otherwise the copy is removed and the volume keeps its old content.
    pub success: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_status_roundtrip() {
        for volume_status in [
            VolumeStatus::Creating,
            VolumeStatus::Available,
            VolumeStatus::Attaching,
            VolumeStatus::InUse,
            VolumeStatus::Detaching,
            VolumeStatus::Resizing,
            VolumeStatus::Restoring,
            VolumeStatus::Deleting,
            VolumeStatus::Error,
        ] {
            // the value in the database and in the api have to be the same
            let json = serde_json::to_string(&volume_status).unwrap();
            assert_eq!(json, format!("\"{}\"", volume_status.as_str()));
            assert_eq!(
                volume_status.as_str().parse::<VolumeStatus>(),
                Ok(volume_status)
            );
        }
        assert!("READY".parse::<VolumeStatus>().is_err());
    }

    #[test]
    fn volume_create_req_validation() {
        let req = |size| VolumeCreateReq {
            name: "volume".to_string(),
            size,
        };
        assert!(req(1).validate().is_ok());
        assert!(req(MAX_VOLUME_SIZE).validate().is_ok());
        assert!(req(0).validate().is_err());
        assert!(req(MAX_VOLUME_SIZE + 1).validate().is_err());
    }

    #[test]
    fn volume_snapshot_req_defaults() {
        // the secret is optional
        let req: VolumeSnapshotInternalReq = serde_json::from_str(&format!(
            r#"{{"uuid":"{}","name":"snapshot","size":10}}"#,
            Uuid::new_v4()
        ))
        .unwrap();
        assert_eq!(req.secret_uuid, None);
        assert!(req.validate().is_ok());
    }
}
