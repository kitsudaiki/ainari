// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::public_key_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::public_key_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "public_key",
    summary = "Get public-key (internal)",
    description = r###"Get information of a public-key from the database together with the public-key itself."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_public_key_internal(
    public_key_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<PublicKeyInternalResp>, ErrorResponse> {
    let public_key_data =
        public_key_table::get_public_key(&public_key_uuid, &context).map_err(|e| {
            map_db_uuid_get_delete_error("public_key", &public_key_uuid, e, Some(&context))
        })?;

    let key_type = super::key_type_of(&public_key_data, &context)?;
    let resp = PublicKeyInternalResp {
        uuid: public_key_data.uuid,
        name: public_key_data.name,
        key_type,
        public_key: public_key_data.public_key,
        fingerprint: public_key_data.fingerprint,
        created_by: public_key_data.created_by,
        created_at: public_key_data.created_at,
        updated_by: public_key_data.updated_by,
        updated_at: public_key_data.updated_at,
    };

    Ok(Json(resp))
}
