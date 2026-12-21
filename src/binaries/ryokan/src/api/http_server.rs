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

use actix_web::dev::Server;
use actix_web::middleware::{Logger, from_fn};
use actix_web::web::{self, PayloadConfig};
use actix_web::{App, HttpServer};
use apistos::app::OpenApiWrapper;
use apistos::info::Info;
use apistos::info::{Contact, License};
use apistos::paths::ExternalDocumentation;
use apistos::spec::Spec;
use std::error::Error;
use std::net::TcpListener;

use ainari_api::auth_middleware::*;
use ainari_api::cors_middleware::cors_middleware;
use ainari_api::endpoints::get_version_v1_0::GIT_VERSION;

use crate::config;

use super::routes::v1alpha::v1alpha_routes;

#[actix_web::main]
/// Starts the http-server of the ryokan.
///
/// The server is bound to a public and an internal address, so the internal endpoints can be
/// kept away from the public interface. Beside the endpoints themselves, it also serves the
/// generated openapi-specification and wraps all requests into the authorization- and
/// cors-middleware.
///
/// # Returns
///
/// `Ok(())` after the server was stopped, or the error, which made the server fail to start.
pub async fn run_server() -> Result<(), impl Error> {
    log::debug!("initialize server");

    // get server-address from config
    let public_ip = config::CONFIG.api.public_ip.clone();
    let public_port = config::CONFIG.api.public_port;
    log::info!("HTTP-server listen public on {public_ip}:{public_port}");
    let internal_ip = config::CONFIG.api.internal_ip.clone();
    let internal_port = config::CONFIG.api.internal_port;
    log::info!("HTTP-server listen internally on {internal_ip}:{internal_port}");

    let api_validation_config = ApiValidationConfig::new(
        &config::CONFIG.miko,
        &config::CONFIG.api,
        &config::INTERNAL_API_KEY,
        config::CONFIG.skip_tls_verification,
    )
    // the internal endpoints are only reachable over the internal port
    .restrict_internal_endpoints(internal_port);
    // the tokens are verified locally with the keys and the revocation-state of miko, which are
    // synced in the background
    api_validation_config.start_token_verifier();

    let public = TcpListener::bind((public_ip.as_str(), public_port))?;
    let internal = TcpListener::bind((internal_ip.as_str(), internal_port))?;
    create_server(public, internal, api_validation_config)?.await
}

/// Creates the http-server of the ryokan on already bound sockets.
///
/// # Arguments
///
/// * `public` - Socket of the public address
/// * `internal` - Socket of the internal address
/// * `api_validation_config` - Settings of the authorization of the requests
///
/// # Returns
///
/// The server, which runs, until it is awaited and stopped, or the error, if the sockets can't be
/// used.
pub fn create_server(
    public: TcpListener,
    internal: TcpListener,
    api_validation_config: ApiValidationConfig,
) -> std::io::Result<Server> {
    // init server with openapi-docu-generator
    let server = HttpServer::new(move || {
        let spec = Spec {
            info: Info {
                title: "Ryokan-API-Documentation".to_string(),
                contact: Some(Contact {
                    email: Some("tobias.anker@kitsunemimi.moe".to_string()),
                    ..Default::default()
                }),
                license: Some(License {
                    name: "Apache 2.0".to_string(),
                    url: Some("http://www.apache.org/licenses/LICENSE-2.0.html".to_string()),
                    ..Default::default()
                }),
                version: GIT_VERSION.clone(),
                ..Default::default()
            },
            external_docs: Some(ExternalDocumentation {
                description: Some("Find out more about Swagger".to_string()),
                url: "http://swagger.io".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        };

        App::new()
            .document(spec)
            .app_data(web::Data::new(api_validation_config.clone())) // provide validation configs to the middleware
            .wrap(from_fn(authorization_middleware))
            .wrap(from_fn(cors_middleware))
            .wrap(Logger::default())
            .app_data(PayloadConfig::new(1 << 30)) // 1GB max payload-size
            .service(v1alpha_routes())
            .build("/openapi.json")
    })
    .listen(public)?
    .listen(internal)?
    .run();

    Ok(server)
}
