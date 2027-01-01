// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;

use crate::database::image_table;
use crate::database::object_table;
use crate::database::volume_table;

use ainari_api::common_functions::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::project_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "project",
    summary = "Count resources of project (internal)",
    description = r###"Count the images, volumes and objects of the object store of a project, which still exist. It is used by miko to check, if a project is empty, before it is deleted. This can only be done by an admin."###,
    error_code = 401,
    error_code = 500
)]
pub async fn get_project_resource_count_internal(
    project_id: Path<String>,
    context: UserContext,
) -> Result<Json<ProjectResourceCountInternalResp>, ErrorResponse> {
    check_admin_context(&context)?;

    let mut resource_counts = BTreeMap::new();

    let number = image_table::count_images_of_project(&project_id).map_err(|e| {
        ainari_api::report_internal_error!(
            Some(&context),
            "Failed to count the images of project '{project_id}' in database: {e}"
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;
    resource_counts.insert("image".to_string(), number);

    let number = volume_table::count_volumes_of_project(&project_id).map_err(|e| {
        ainari_api::report_internal_error!(
            Some(&context),
            "Failed to count the volumes of project '{project_id}' in database: {e}"
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;
    resource_counts.insert("volume".to_string(), number);

    let number = object_table::count_objects_of_project(&project_id).map_err(|e| {
        ainari_api::report_internal_error!(
            Some(&context),
            "Failed to count the objects of project '{project_id}' in database: {e}"
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;
    resource_counts.insert("object".to_string(), number);

    Ok(Json(ProjectResourceCountInternalResp { resource_counts }))
}
