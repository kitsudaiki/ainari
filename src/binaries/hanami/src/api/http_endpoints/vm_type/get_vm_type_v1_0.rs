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
use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::vm_type_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::vm_type_structs::*;

#[api_operation(
    tag = "vm_type",
    summary = "Get vm-type",
    description = r###"Get information of a vm-type from the database.

The amount of memory is given in MiB."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_vm_type(
    vm_type_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<VmTypeResp>, ErrorResponse> {
    let vm_type_data = vm_type_table::get_vm_type(&vm_type_uuid)
        .map_err(|e| map_db_uuid_get_delete_error("vm-type", &vm_type_uuid, e, Some(&context)))?;

    let resp = VmTypeResp {
        uuid: vm_type_data.uuid,
        name: vm_type_data.name,
        number_of_cores: vm_type_data.number_of_cores,
        amount_of_memory: vm_type_data.amount_of_memory,
        disk_size: vm_type_data.disk_size,
        created_by: vm_type_data.created_by,
        created_at: vm_type_data.created_at,
        updated_by: vm_type_data.updated_by,
        updated_at: vm_type_data.updated_at,
    };

    Ok(Json(resp))
}
