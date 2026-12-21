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

use actix_web::web::{Json, Path};
use apistos::api_operation;
use uuid::Uuid;

use crate::database::backup_table::StatusChange;
use crate::database::volume_table::{self, VolumeEntry};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "Start migration of volume (internal)",
    description = r###"Allow the target sakura-host of a migration to open the volume of the virtual
machine.

The volume must be `IN_USE` by the virtual machine on another host and not migrated already
(`409` otherwise). The target is stored as `migration_host_uuid`, so the volume is open on two
hosts only during the migration and never becomes `AVAILABLE` in between. A repeated request with
the same target is answered again, so a failed task can be repeated. The response contains the
connection to the storage-backend and the secret of the LUKS-encryption.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn start_volume_migration_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeMigrationInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeAttachInternalResp>, ErrorResponse> {
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    // the connection is requested first, so an unreachable onsen doesn't start the migration
    let connection = super::volume_connection(&volume, &context).await?;

    let change = volume_table::start_migration(
        &volume_uuid,
        &body.vm_uuid,
        &body.target_host_uuid,
        &context,
    )
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    if change == StatusChange::WrongStatus && !is_migrated_to(&volume, &body) {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is not in use by virtual machine '{}' on another host or \
             already migrated.",
            *volume_uuid, body.vm_uuid
        )));
    }

    Ok(Json(VolumeAttachInternalResp {
        volume: super::volume_internal_resp(volume)?,
        connection,
    }))
}

/// Checks, if the virtual_machine of a volume is already migrated to the target of the request,
/// so a repeated request of a failed task is accepted again.
///
/// # Arguments
///
/// * `volume` - The volume from the database
/// * `request` - The request of the migration
///
/// # Returns
///
/// True, if the volume is in use by the virtual_machine and migrated to the same target.
fn is_migrated_to(volume: &VolumeEntry, request: &VolumeMigrationInternalReq) -> bool {
    volume.volume_status == VolumeStatus::InUse.as_str()
        && volume.attached_vm_uuid == Some(request.vm_uuid)
        && volume.migration_host_uuid == Some(request.target_host_uuid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;

    #[test]
    fn test_is_migrated_to() {
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let mut volume = volume_table::new_volume_entry(
            &Uuid::new_v4(),
            &Uuid::new_v4(),
            "volume",
            &Uuid::new_v4(),
            "LOCAL",
            1,
            &Uuid::new_v4(),
            &context,
        );
        let request = VolumeMigrationInternalReq {
            vm_uuid: Uuid::new_v4(),
            target_host_uuid: Uuid::new_v4(),
        };
        volume.volume_status = VolumeStatus::InUse.to_string();
        volume.attached_vm_uuid = Some(request.vm_uuid);
        assert!(!is_migrated_to(&volume, &request));

        volume.migration_host_uuid = Some(request.target_host_uuid);
        assert!(is_migrated_to(&volume, &request));

        // another target or another virtual_machine is no repetition
        volume.migration_host_uuid = Some(Uuid::new_v4());
        assert!(!is_migrated_to(&volume, &request));
        volume.migration_host_uuid = Some(request.target_host_uuid);
        volume.attached_vm_uuid = Some(Uuid::new_v4());
        assert!(!is_migrated_to(&volume, &request));
    }
}
