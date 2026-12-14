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

use actix_web::web::Json;
use apistos::api_operation;
use validator::Validate;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "auth",
    summary = "Create job-token",
    description = r###"Start a new job-session for the user of the token, like for a backup, which runs longer than the access-tokens. Returns the same response as the login, with an access-token and a refresh-token, which is renewed with the refresh-grant of `POST /v1alpha/token`. The job-session is not ended by a logout or a logout everywhere of the user, but only with `DELETE /v1alpha/token` at the end of the job, at its maximal lifetime, or when its user or project is deleted. The token of the request can also belong to another job-session.

`project_id` is the project of the job, which must be assigned to the user, or can be any project for global admins. Without `project_id` the project of the token is used."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn create_job_token_internal(
    body: Json<JobSessionReq>,
    context: UserContext,
) -> Result<Json<UserTokenResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let body = body.into_inner();

    let response =
        super::sessions::start_job_session(&context, body.project_id, &body.description)?;

    Ok(Json(response))
}
