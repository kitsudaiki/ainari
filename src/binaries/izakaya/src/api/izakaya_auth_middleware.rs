// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

//! Authorization of the requests against the izakaya.
//!
//! Only services talk to the izakaya: the gateways from their background-loop, which has no user,
//! and hanami. So the requests are authorized by the internal API-key alone, instead of the token
//! of a user, and the internal endpoints are only reachable over the internal port. The decision,
//! who may be member of which group, doesn't rely on this: it is signed by hanami and checked by
//! the gateways themselves.

use actix_web::{
    body::MessageBody,
    dev::{ServiceRequest, ServiceResponse},
    http::Method,
    middleware::Next,
    web,
};

use ainari_api::auth_middleware::{
    ApiValidationConfig, check_internal_endpoint_access, check_internal_request,
};
use ainari_api::errors::ErrorResponse;

/// Checks the internal API-key of every request against an internal endpoint.
///
/// # Arguments
/// * `req` - The incoming request
/// * `next` - The rest of the middleware-chain
///
/// # Returns
/// The response of the endpoint, or an error, if the request is not authorized
pub async fn izakaya_auth_middleware(
    req: ServiceRequest,
    next: Next<impl MessageBody>,
) -> Result<ServiceResponse<impl MessageBody>, actix_web::Error> {
    let api_validation_config = req
        .app_data::<web::Data<ApiValidationConfig>>()
        .ok_or_else(|| {
            log::error!("Api-validation-config missing!");
            actix_web::Error::from(ErrorResponse::InternalError("Internal Error".to_string()))
        })?;

    check_internal_endpoint_access(&req, api_validation_config)?;
    if *req.method() != Method::OPTIONS {
        check_internal_request(&req, api_validation_config)?;
    }

    next.call(req).await
}
