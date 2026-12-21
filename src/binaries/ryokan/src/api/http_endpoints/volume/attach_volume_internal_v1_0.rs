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
    summary = "Attach volume (internal)",
    description = r###"Attach a volume to a virtual machine of a sakura-host.

Only an `AVAILABLE` volume of the project of the token, which is no snapshot, can be attached
(`409` otherwise), so a volume is used by at most one virtual machine. The volume is
`ATTACHING` afterwards, until the sakura-host confirms with `attached/internal`, that it has
opened it. A snapshot-volume can only be attached as target of the copy of the root-disk, while
it is `CREATING`, and stays `CREATING`. A repeated request of the same virtual machine and host is answered again, so a failed
task can be repeated. The response contains the connection to the storage-backend and the
secret, which is the passphrase of the LUKS-encryption."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn attach_volume_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeAttachInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeAttachInternalResp>, ErrorResponse> {
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    // the connection is requested first, so an unreachable onsen doesn't leave the volume in
    // the state ATTACHING
    let connection = super::volume_connection(&volume, &context).await?;

    // a snapshot is only attached by the task, which copies the root-disk into it
    let try_attach = if volume.is_snapshot {
        volume_table::try_attach_snapshot_target
    } else {
        volume_table::try_attach
    };
    let change = try_attach(
        &volume_uuid,
        &body.vm_uuid,
        &body.sakura_host_uuid,
        &context,
    )
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    if change == StatusChange::WrongStatus && !is_attached_by(&volume, &body) {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is not available. It is used by another virtual machine, \
             busy with another operation or a snapshot, which is already created.",
            *volume_uuid
        )));
    }

    Ok(Json(VolumeAttachInternalResp {
        volume: super::volume_internal_resp(volume)?,
        connection,
    }))
}

/// Checks, if a volume is already attached by the virtual_machine and the host of the request,
/// so a repeated request of a failed task is accepted again.
///
/// # Arguments
///
/// * `volume` - The volume from the database
/// * `request` - The request of the attachment
///
/// # Returns
///
/// True, if the volume is attached or attaching by the same virtual_machine on the same host, or a
/// snapshot, which is created, is attached by them.
fn is_attached_by(volume: &VolumeEntry, request: &VolumeAttachInternalReq) -> bool {
    let attaching_or_in_use = if volume.is_snapshot {
        volume.volume_status == VolumeStatus::Creating.as_str()
    } else {
        volume.volume_status == VolumeStatus::Attaching.as_str()
            || volume.volume_status == VolumeStatus::InUse.as_str()
    };
    attaching_or_in_use
        && volume.attached_vm_uuid == Some(request.vm_uuid)
        && volume.attached_host_uuid == Some(request.sakura_host_uuid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;

    #[test]
    fn test_is_attached_by() {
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
        let request = VolumeAttachInternalReq {
            vm_uuid: Uuid::new_v4(),
            sakura_host_uuid: Uuid::new_v4(),
        };

        // a not attached volume is no repetition
        volume.volume_status = VolumeStatus::Available.to_string();
        assert!(!is_attached_by(&volume, &request));

        // the same virtual_machine on the same host repeats its request
        volume.attached_vm_uuid = Some(request.vm_uuid);
        volume.attached_host_uuid = Some(request.sakura_host_uuid);
        for status in [VolumeStatus::Attaching, VolumeStatus::InUse] {
            volume.volume_status = status.to_string();
            assert!(is_attached_by(&volume, &request));
        }

        // another virtual_machine or another host is rejected
        volume.attached_vm_uuid = Some(Uuid::new_v4());
        assert!(!is_attached_by(&volume, &request));
        volume.attached_vm_uuid = Some(request.vm_uuid);
        volume.attached_host_uuid = Some(Uuid::new_v4());
        assert!(!is_attached_by(&volume, &request));

        // a volume, which is detached right now, is no repetition
        volume.attached_host_uuid = Some(request.sakura_host_uuid);
        volume.volume_status = VolumeStatus::Detaching.to_string();
        assert!(!is_attached_by(&volume, &request));

        // a snapshot is only attached, while it is created
        volume.is_snapshot = true;
        volume.volume_status = VolumeStatus::Creating.to_string();
        assert!(is_attached_by(&volume, &request));
        for status in [VolumeStatus::Available, VolumeStatus::InUse] {
            volume.volume_status = status.to_string();
            assert!(!is_attached_by(&volume, &request));
        }
    }
}
