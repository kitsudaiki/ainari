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
use apistos::actix::AcceptedJson;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::config;
use crate::core::migration::job::{Migration, MigrationGuard, spawn_migration};
use crate::database::address_table;
use crate::database::host_table::{self, HostResources};
use crate::database::meta_virtual_machine_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::migration_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;
use ainari_clients::token_session::TokenSession;
use ainari_common::enums::DbError;

#[api_operation(
    tag = "virtual_machine",
    summary = "Migrate virtual_machine",
    description = r###"Move a virtual_machine to another sakura-host. This can only be done by an admin.

The migration runs in the background after the request was accepted. The virtual_machine keeps its
UUID, its address, its proxy-address and its packet-filters. While it is migrated, it can not be
started, stopped, deleted or get new packet-filters.

- cold migration: the virtual_machine is shut down gracefully on its current host, its local disk
  is transferred directly to the target host and it is booted there again, if it was running
  before. A volume is not transferred, but opened by the target host.
- live migration (`live`): a running virtual_machine with a volume as root-disk is moved without
  stopping it. Its memory is sent over an encrypted channel between the hosts, it is only paused
  for the last part of the transfer. Without `live`, a running virtual_machine with a volume is
  migrated live, `live` set to `false` forces a cold migration. A virtual_machine with a local disk
  can't be migrated live (`409`), a stopped one is always migrated cold.

The target host must have enough free resources for the virtual_machine. A virtual_machine on an
isolated host can only be moved to another isolated host, which is free or isolated for its
project. A virtual_machine on a shared host can only be moved to another shared host. If the
migration fails, the virtual_machine is started on its current host again."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn migrate_virtual_machine_admin(
    virtual_machine_uuid: Path<Uuid>,
    body: Json<VirtualMachineMigrateReq>,
    context: UserContext,
) -> Result<AcceptedJson<VirtualMachineMigrateResp>, ErrorResponse> {
    check_admin_context(&context)?;
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let virtual_machine_uuid = virtual_machine_uuid.into_inner();
    let virtual_machine_data =
        meta_virtual_machine_table::get_meta_virtual_machine(&virtual_machine_uuid, &context)
            .map_err(|e| {
                map_db_uuid_get_delete_error(
                    "virtual_machine",
                    &virtual_machine_uuid,
                    e,
                    Some(&context),
                )
            })?;

    let is_volume = virtual_machine_data.disk_type == DiskType::Volume.to_string();
    if body.live == Some(true) && !is_volume {
        return Err(ErrorResponse::Conflict(format!(
            "Virtual_machine '{virtual_machine_uuid}' has a local disk and can only be migrated \
             cold."
        )));
    }
    let live = body.live.unwrap_or(is_volume);

    let source_uuid = virtual_machine_data.sakura_host_uuid;
    let target_uuid = body.target_host_uuid;
    if source_uuid == target_uuid {
        return Err(ErrorResponse::BadRequest(format!(
            "Virtual_machine '{virtual_machine_uuid}' already runs on host '{target_uuid}'."
        )));
    }
    let source = host_table::get_host(&source_uuid, &context).map_err(|e| {
        map_db_uuid_get_delete_error("sakura-host", &source_uuid, e, Some(&context))
    })?;
    let target = host_table::get_host(&target_uuid, &context).map_err(|e| {
        map_db_uuid_get_delete_error("sakura-host", &target_uuid, e, Some(&context))
    })?;

    let address =
        address_table::get_address_of_virtual_machine(&virtual_machine_uuid).map_err(|e| {
            map_db_uuid_get_delete_error(
                "address of virtual_machine",
                &virtual_machine_uuid,
                e,
                Some(&context),
            )
        })?;
    // entries of a database, which was created before the host-address was stored with the
    // addresses, have no torii, whose routes could be moved
    if address.host_address.is_empty() {
        return Err(ErrorResponse::Conflict(format!(
            "Virtual_machine '{virtual_machine_uuid}' has no host-address and can not be migrated."
        )));
    }

    let guard = MigrationGuard::acquire(virtual_machine_uuid)
        .map_err(|e| map_db_write_error("mark the migration", e, Some(&context)))?
        .ok_or_else(|| {
            ErrorResponse::Conflict(format!(
                "Virtual_machine '{virtual_machine_uuid}' is already migrated."
            ))
        })?;

    // the migration runs with its own job-session, because it can take longer than the lifetime
    // of the token of the request. This fails before anything was changed, if miko refuses it.
    let mut session = TokenSession::start(
        &config::CONFIG.miko.address,
        &config::INTERNAL_API_KEY,
        &context,
        None,
        &format!("hanami migration of virtual_machine {virtual_machine_uuid}"),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // the virtual_machine stays in the kind of host, which it was placed on
    let resources = HostResources {
        number_of_cores: virtual_machine_data.number_of_cores,
        memory_size: virtual_machine_data.memory_size,
        disk_space: virtual_machine_data.disk_size,
        project_id: source
            .is_host_isolated
            .then(|| virtual_machine_data.project_id.clone()),
    };
    let allocated =
        host_table::allocate_resources_on_host(&target_uuid, &resources).map_err(|e| match e {
            DbError::NotFound => ErrorResponse::Conflict(format!(
                "Host '{target_uuid}' has not enough free resources for virtual_machine \
                 '{virtual_machine_uuid}' or doesn't match the isolation of its current host."
            )),
            e => map_db_uuid_get_delete_error("sakura-host", &target_uuid, e, Some(&context)),
        });
    if let Err(e) = allocated {
        // the migration doesn't start, so its session isn't needed anymore
        let _ = session.end().await;
        return Err(e);
    }

    spawn_migration(
        Migration {
            virtual_machine_uuid,
            proxy_uuid: virtual_machine_data.proxy_uuid,
            source,
            target,
            address,
            resources,
            live,
        },
        session,
        guard,
    );

    Ok(AcceptedJson(VirtualMachineMigrateResp {
        virtual_machine_uuid,
        source_host_uuid: source_uuid,
        target_host_uuid: target_uuid,
    }))
}
