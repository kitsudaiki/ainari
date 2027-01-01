// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;
use validator::Validate;

use crate::core::object_path::{join_path, parse_path};
use crate::database::object_table;

use ainari_api::error_mapping::permission_denied_response;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Enable or disable public access",
    description = r###"Enable or disable the public access of a file or directory of the object store
of the project. A public entry can be read by everyone without account over its `public_url`. A
public directory makes its whole content public, also the files, which are added later. The root
can't be public (`400`). Without the key of the public files in the config of ryokan, the public
access can't be enabled (`409`).

The public files are encrypted with the key of the config of ryokan instead of the secret of the
project, so all files, whose public access changes, are re-encrypted. When the public access is
enabled, the files are only reachable after their re-encryption. When it is disabled, they are not
reachable anymore immediately. If a re-encryption fails, the response is `500` and a repeated
request re-encrypts the remaining files."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn set_object_public(
    body: Json<ObjectPublicReq>,
    context: UserContext,
) -> Result<Json<ObjectResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    if context.is_read_only() {
        return Err(permission_denied_response());
    }
    let segments = parse_path(&body.path)?;
    if segments.is_empty() {
        return Err(ErrorResponse::BadRequest(
            "The root can't be public.".to_string(),
        ));
    }
    if body.is_public {
        super::public_key()?;
    }

    // the flag is changed first: a new public file is only served after its re-encryption and a
    // file, which is not public anymore, isn't served at all
    let entry = object_table::set_public(&segments, body.is_public, &context)
        .map_err(|e| super::map_object_db_error("change public access", e, &context))?;
    super::sync_encryption(&entry.uuid, &context).await?;

    Ok(Json(
        super::object_resp(Some(&entry), &join_path(&segments), &context).await?,
    ))
}
