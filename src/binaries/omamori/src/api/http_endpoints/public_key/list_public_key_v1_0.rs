// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::{Json, Query};
use apistos::api_operation;

use crate::database::public_key_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::public_key_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "public_key",
    summary = "List public-keys",
    description = r###"List basic information of all public-keys from the database.

The list can be restricted to one kind of keys with the query-parameter `key_type`."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_public_key(
    query: Query<PublicKeyListQuery>,
    context: UserContext,
) -> Result<Json<PublicKeyListResp>, ErrorResponse> {
    // get public-keys from db
    let public_keys = public_key_table::list_public_keys(&context, query.key_type)
        .map_err(|e| map_db_list_error("public_keys", e, Some(&context)))?;

    // prepare response
    let mut resp = PublicKeyListResp {
        public_keys: Vec::new(),
    };

    // fill reponse
    for public_key in public_keys {
        // add single object to the reponse-list
        let key_type = super::key_type_of(&public_key, &context)?;
        let obj = PublicKeyBasicResp {
            uuid: public_key.uuid,
            name: public_key.name,
            key_type,
            fingerprint: public_key.fingerprint,
        };

        resp.public_keys.push(obj);
    }

    Ok(Json(resp))
}
