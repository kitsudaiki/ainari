// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::meta_virtual_machine_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::common_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "virtual_machine",
    summary = "Get number of virtual_machines of the user",
    description = r###"Get number of virtual_machines of the user from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn get_virtual_machine_count(context: UserContext) -> Result<Json<Count>, ErrorResponse> {
    let number_of_virtual_machine =
        meta_virtual_machine_table::count_meta_virtual_machines(&context)
            .map_err(|e| map_db_count_error("virtual_machine-meta", e, Some(&context)))?;

    let virtual_machine_resp = Count {
        number_of_items: number_of_virtual_machine as u64,
    };

    Ok(Json(virtual_machine_resp))
}
