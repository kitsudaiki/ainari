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
    summary = "Finish migration of volume (internal)",
    description = r###"Finish the migration of the virtual machine of a volume.

With `success`, the virtual machine runs on the target host, which is the only host with the
volume afterwards. Without `success`, the migration failed and the volume stays on the source
host. A repeated request is accepted, so a failed task can be repeated, a volume, which is not
migrated by the virtual machine, is rejected with `409`.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn finish_volume_migration_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeMigrationFinishInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let change = if body.success {
        volume_table::finish_migration(&volume_uuid, &body.vm_uuid, &context)
    } else {
        volume_table::abort_migration(&volume_uuid, &body.vm_uuid, &context)
    }
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    if change == StatusChange::WrongStatus && !is_finished(&volume, &body) {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is not migrated by virtual machine '{}'.",
            *volume_uuid, body.vm_uuid
        )));
    }

    Ok(Json(super::volume_internal_resp(volume)?))
}

/// Checks, if the migration of a volume is already finished like requested, so a repeated
/// request of a failed task is accepted again.
///
/// # Arguments
///
/// * `volume` - The volume from the database
/// * `request` - The request to finish the migration
///
/// # Returns
///
/// True, if the volume is in use by the virtual_machine without migration, on the target after a
/// successful migration or on another host after a failed one.
fn is_finished(volume: &VolumeEntry, request: &VolumeMigrationFinishInternalReq) -> bool {
    let on_target = volume.attached_host_uuid == Some(request.target_host_uuid);
    volume.volume_status == VolumeStatus::InUse.as_str()
        && volume.attached_vm_uuid == Some(request.vm_uuid)
        && volume.migration_host_uuid.is_none()
        && on_target == request.success
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;

    #[test]
    fn test_is_finished() {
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
        let mut request = VolumeMigrationFinishInternalReq {
            vm_uuid: Uuid::new_v4(),
            target_host_uuid: Uuid::new_v4(),
            success: true,
        };
        volume.volume_status = VolumeStatus::InUse.to_string();
        volume.attached_vm_uuid = Some(request.vm_uuid);

        // a successful migration moved the volume to the target
        volume.attached_host_uuid = Some(request.target_host_uuid);
        assert!(is_finished(&volume, &request));
        request.success = false;
        assert!(!is_finished(&volume, &request));

        // a failed migration kept the volume on the source
        volume.attached_host_uuid = Some(Uuid::new_v4());
        assert!(is_finished(&volume, &request));
        request.success = true;
        assert!(!is_finished(&volume, &request));

        // a migration, which still runs, is not finished
        volume.migration_host_uuid = Some(request.target_host_uuid);
        assert!(!is_finished(&volume, &request));
    }
}
