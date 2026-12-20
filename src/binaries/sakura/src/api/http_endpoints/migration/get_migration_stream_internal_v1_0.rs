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

use std::future::Future;
use std::pin::Pin;

use actix_web::dev::Payload;
use actix_web::web::{self, Path};
use actix_web::{FromRequest, HttpRequest, HttpResponse};
use apistos::{ApiComponent, api_operation};
use uuid::Uuid;

use crate::core::virtual_machine::cloud_hypervisor::migration::channel::{
    open_channel, receive_socket_path, take_migration_token,
};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::migration_structs::MIGRATION_TOKEN_HEADER;
use ainari_api_structs::user_context::UserContext;

/// Body of the request, which is upgraded to the websocket of the channel, so it has no schema in
/// the openapi-specification.
pub struct ChannelPayload(web::Payload);

impl FromRequest for ChannelPayload {
    type Error = actix_web::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self, Self::Error>>>>;

    fn from_request(req: &HttpRequest, payload: &mut Payload) -> Self::Future {
        let payload = web::Payload::from_request(req, payload);
        Box::pin(async move { Ok(Self(payload.await?)) })
    }
}

impl ApiComponent for ChannelPayload {
    fn child_schemas() -> Vec<(String, apistos::reference_or::ReferenceOr<apistos::Schema>)> {
        vec![]
    }

    fn schema() -> Option<(String, apistos::reference_or::ReferenceOr<apistos::Schema>)> {
        None
    }
}

#[api_operation(
    tag = "migration",
    summary = "Open channel of live migration",
    description = r###"Open the channel of the live migration of a virtual_machine to this host as websocket.

The source host forwards the stream of its cloud-hypervisor over the websocket to the
cloud-hypervisor of this host, which receives the virtual_machine. The channel is only accepted
with the one-time token of the migration in the header `X-Migration-Token`, which is used up by
it (`401` otherwise). This host has to be prepared to receive the virtual_machine (`409`
otherwise)."###,
    error_code = 400,
    error_code = 401,
    error_code = 409,
    error_code = 500
)]
pub async fn get_migration_stream_internal(
    req: HttpRequest,
    payload: ChannelPayload,
    virtual_machine_uuid: Path<Uuid>,
    _context: UserContext,
) -> Result<HttpResponse, ErrorResponse> {
    let token = req
        .headers()
        .get(MIGRATION_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !take_migration_token(&virtual_machine_uuid, token) {
        return Err(ErrorResponse::Unauthorized(format!(
            "Invalid token for the migration of virtual_machine '{}'.",
            *virtual_machine_uuid
        )));
    }

    log::info!(
        "Open channel of the live migration of virtual_machine '{}'",
        *virtual_machine_uuid
    );
    open_channel(&req, payload.0, &receive_socket_path(&virtual_machine_uuid)).await
}
