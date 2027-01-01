// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::virtual_machine_table;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::*;

#[api_operation(
    tag = "virtual_machine",
    summary = "List virtual_machines",
    description = r###"List basic information of all virtual_machines from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_virtual_machine_internal(
    context: UserContext,
) -> Result<Json<VirtualMachineListResp>, ErrorResponse> {
    let virtual_machines = match virtual_machine_table::list_virtual_machines(&context) {
        Ok(virtual_machines) => virtual_machines,
        Err(e) => {
            ainari_api::report_internal_error!(
                Some(&context),
                "Failed to get list of virtual_machines form database: '{e}'"
            );
            return Err(ErrorResponse::InternalError("Internal Error".to_string()));
        }
    };

    let mut resp = VirtualMachineListResp {
        virtual_machines: Vec::new(),
    };

    for virtual_machine in virtual_machines {
        let disk_type = super::disk_type_of(&virtual_machine, &context)?;
        let obj = VirtualMachineBasicResp {
            uuid: virtual_machine.uuid,
            name: virtual_machine.name,
            proxy_address: String::new(),
            number_of_cores: virtual_machine.number_of_cores,
            memory_size: virtual_machine.memory_size,
            disk_type,
            disk_size: virtual_machine.disk_size,
        };

        resp.virtual_machines.push(obj);
    }

    Ok(Json(resp))
}
