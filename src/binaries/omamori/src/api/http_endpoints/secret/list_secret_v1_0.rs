// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::secret_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::secret_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "secret",
    summary = "List secrets",
    description = r###"List basic information of all secrets from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_secret(context: UserContext) -> Result<Json<SecretListResp>, ErrorResponse> {
    let secrets = secret_table::list_secrets(&context)
        .map_err(|e| map_db_list_error("secrets", e, Some(&context)))?;

    let mut resp = SecretListResp {
        secrets: Vec::new(),
    };

    for secret in secrets {
        let uuid = secret.uuid;
        let obj = SecretBasicResp {
            uuid,
            name: secret.name.clone(),
            owned_by: secret.owned_by,
        };

        resp.secrets.push(obj);
    }

    Ok(Json(resp))
}
