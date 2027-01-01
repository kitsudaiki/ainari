// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::image_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::common_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "image",
    summary = "Get number of images of the user",
    description = r###"Get number of images of the user from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn get_image_count(context: UserContext) -> Result<Json<Count>, ErrorResponse> {
    let number_of_image = image_table::count_images(&context)
        .map_err(|e| map_db_count_error("image-meta", e, Some(&context)))?;

    let image_resp = Count {
        number_of_items: number_of_image as u64,
    };

    Ok(Json(image_resp))
}
