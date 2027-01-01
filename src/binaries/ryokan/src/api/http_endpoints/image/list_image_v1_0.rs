// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::image_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::image_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "image",
    summary = "List images",
    description = r###"List basic information of all images from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_image(context: UserContext) -> Result<Json<ImageListResp>, ErrorResponse> {
    let images = image_table::list_images(&context)
        .map_err(|e| map_db_list_error("images", e, Some(&context)))?;

    let mut resp = ImageListResp { images: Vec::new() };

    for image in images {
        let uuid = image.uuid;
        let obj = ImageBasicResp {
            uuid,
            name: image.name.clone(),
            file_type: image.file_type.clone(),
            file_size: image.file_size as u64,
            image_status: super::image_status_of(&image)?,
            is_snapshot: image.is_snapshot,
        };

        resp.images.push(obj);
    }

    Ok(Json(resp))
}
