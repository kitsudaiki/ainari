// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "Get volume",
    description = r###"Get information of a volume from the database."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_volume(
    volume_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<VolumeResp>, ErrorResponse> {
    Ok(Json(super::get_volume_resp(&volume_uuid, &context)?))
}
