// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::actix::CreatedJson;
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
    summary = "Create directory",
    description = r###"Create a directory in the object store of the project together with its
missing parent-directories. An already existing directory is no error. Every new directory counts
to the quota `max_object` of the project (`409`, if the quota is exceeded). If the path or one of
its parents is a file, the response is `409`."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 409,
    error_code = 500
)]
pub async fn create_object_directory(
    body: Json<ObjectDirectoryCreateReq>,
    context: UserContext,
) -> Result<CreatedJson<ObjectResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    if context.is_read_only() {
        return Err(permission_denied_response());
    }
    let segments = parse_path(&body.path)?;
    if segments.is_empty() {
        return Ok(CreatedJson(super::object_resp(None, "/", &context)?));
    }

    let limits = super::get_object_limits(&context).await?;
    let directory = object_table::create_directories(&segments, &limits, &context)
        .map_err(|e| super::map_object_db_error("create directory", e, &context))?;

    Ok(CreatedJson(super::object_resp(
        Some(&directory),
        &join_path(&segments),
        &context,
    )?))
}
