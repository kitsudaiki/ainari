// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::database::public_key_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::public_key_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "public_key",
    summary = "Upload new public-key",
    description = r###"Upload a new ssh- or WireGuard-public-key.

The fingerprint is calculated by the server. The one of a WireGuard-key is the key itself."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn upload_public_key(
    body: Json<PublicKeyUploadReq>,
    context: UserContext,
) -> Result<CreatedJson<PublicKeyResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    // the fingerprint is not provided by the user, but calculated from the public-key itself,
    // which also validates the key for its kind
    let fingerprint = super::create_public_key_fingerprint(body.key_type, &body.public_key)
        .ok_or_else(|| {
            let kind = match body.key_type {
                PublicKeyType::Ssh => "ssh-public-key",
                PublicKeyType::Wireguard => "WireGuard-public-key",
            };
            ErrorResponse::BadRequest(format!(
                "Invalid input: 'public_key' is not a valid {kind}."
            ))
        })?;

    let public_key_uuid = Uuid::new_v4();

    // add new public-key to database
    public_key_table::add_new_public_key(
        &public_key_uuid,
        &body.name,
        body.key_type,
        &body.public_key,
        &fingerprint,
        &context,
    )
    .map_err(|e| {
        map_db_write_error(
            &format!("add public-key with UUID '{public_key_uuid}' to database"),
            e,
            Some(&context),
        )
    })?;

    // get new created public-key from database to get additional information
    let public_key_entry =
        public_key_table::get_public_key(&public_key_uuid, &context).map_err(|e| {
            map_db_uuid_get_after_add_error("public_key", &public_key_uuid, e, Some(&context))
        })?;

    let key_type = super::key_type_of(&public_key_entry, &context)?;
    let resp = PublicKeyResp {
        uuid: public_key_entry.uuid,
        name: public_key_entry.name,
        key_type,
        fingerprint: public_key_entry.fingerprint,
        created_by: public_key_entry.created_by,
        created_at: public_key_entry.created_at,
        updated_by: public_key_entry.updated_by,
        updated_at: public_key_entry.updated_at,
    };

    Ok(CreatedJson(resp))
}
