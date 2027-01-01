// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use ainari_api_structs::endpoints_structs::EndpointField;
use apistos::api_operation;

use crate::config;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::endpoints_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "endpoints",
    summary = "Get endpoints",
    description = r###"Get addresses and ports of all endpoints."###,
    error_code = 500
)]
pub async fn get_endpoints(_: UserContext) -> Result<Json<EndpontsResp>, ErrorResponse> {
    let enpoint_config = &config::CONFIG.endpoints;

    let response = EndpontsResp {
        hanami: EndpointField {
            public_address: enpoint_config.hanami.public_address.clone(),
            internal_address: enpoint_config.hanami.internal_address.clone(),
        },
        ryokan: EndpointField {
            public_address: enpoint_config.ryokan.public_address.clone(),
            internal_address: enpoint_config.ryokan.internal_address.clone(),
        },
        torii: EndpointField {
            public_address: enpoint_config.torii.public_address.clone(),
            internal_address: enpoint_config.torii.internal_address.clone(),
        },
        omamori: EndpointField {
            public_address: enpoint_config.omamori.public_address.clone(),
            internal_address: enpoint_config.omamori.internal_address.clone(),
        },
        izakaya: EndpointField {
            public_address: enpoint_config.izakaya.public_address.clone(),
            internal_address: enpoint_config.izakaya.internal_address.clone(),
        },
        omikuji: EndpointField {
            public_address: enpoint_config.omikuji.public_address.clone(),
            internal_address: enpoint_config.omikuji.internal_address.clone(),
        },
        isekai: EndpointField {
            public_address: enpoint_config.isekai.public_address.clone(),
            internal_address: enpoint_config.isekai.internal_address.clone(),
        },
    };

    Ok(Json(response))
}
