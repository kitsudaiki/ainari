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

use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;
use uuid::Uuid;

use crate::config;
use crate::database::image_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::secret::delete_secret;
use ainari_clients::storage;

#[api_operation(
    tag = "image",
    summary = "Delete image",
    description = r###"Delete an image from the database and files from the storage."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn delete_image(
    image_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    let image_data = image_table::get_image(&image_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("image", &image_uuid, e, Some(&context)))?;

    // delete image from database
    image_table::delete_image(&image_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("image", &image_uuid, e, Some(&context)))?;

    // delete image-payload from onsen
    storage::delete_file(
        &image_data.onsen_address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &image_data.file_path,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // delete secret from omamori
    let miko_endpoint = &config::miko_endpoint();
    let endpoints = get_endpoints(miko_endpoint, config::CONFIG.skip_tls_verification)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
    let secret_uuid = image_data.secret_uuid;
    delete_secret(
        &endpoints.omamori,
        &context.token,
        &config::INTERNAL_API_KEY,
        &secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    Ok(NoContent)
}
