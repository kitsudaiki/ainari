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

pub mod auth;
pub mod backup;
pub mod endpoints;
pub mod exports;
pub mod floating_ip;
pub mod host;
pub mod image;
pub mod imports;
pub mod izakaya;
pub mod logging;
pub mod network;
pub mod network_crypto;
pub mod network_filter;
pub mod network_interface;
pub mod project;
pub mod proxy;
pub mod public_key;
pub mod quota;
pub mod root_wrap;
pub mod route;
pub mod secret;
pub mod storage;
pub mod task;
pub mod token_session;
pub mod virtual_machine;
pub mod virtual_machine_migration;
pub mod volume;
pub mod volume_attachment;

use actix_web::dev::{Decompress, Payload};
use awc::error::SendRequestError;
use awc::http::StatusCode;
use awc::{Client, Connector};
use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode};
use std::time::Duration;

use ainari_common::error::AinariError;

/// Prepares an HTTP client with optional SSL configuration.
///
/// # Arguments
///
/// * `address` - The address to connect to, used to determine if SSL should be used.
/// * `insecure` - If true, creates an insecure SSL connection that doesn't verify certificates.
///
/// # Returns
///
/// A configured `awc::Client`, or an error, if the ssl-context can not be created.
pub fn prepare_client(address: &str, insecure: bool) -> Result<Client, AinariError> {
    prepare_client_with_timeout(address, insecure, Duration::from_secs(60))
}

/// Prepares an HTTP client like `prepare_client`, but with another timeout for the requests.
///
/// # Arguments
///
/// * `address` - The address, which is requested with the client.
/// * `insecure` - A boolean indicating whether to skip the verification of the certificate.
/// * `timeout` - The timeout of each request.
///
/// # Returns
///
/// The prepared client, or an error, if the ssl-context can not be created.
pub fn prepare_client_with_timeout(
    address: &str,
    insecure: bool,
    timeout: Duration,
) -> Result<Client, AinariError> {
    let use_ssl = address.starts_with("https://");

    if use_ssl {
        let mut ssl_builder = SslConnector::builder(SslMethod::tls())
            .map_err(|e| AinariError::internal(format!("Failed to create ssl-context: {e}")))?;

        if insecure {
            ssl_builder.set_verify(SslVerifyMode::NONE);
            ssl_builder.set_verify_callback(SslVerifyMode::NONE, |_, _| true);
        }

        let connector = Connector::new().openssl(ssl_builder.build());
        Ok(Client::builder()
            .connector(connector) // pass connector directly
            .timeout(timeout)
            .finish())
    } else {
        Ok(Client::builder().timeout(timeout).finish())
    }
}

/// Handles an API response and attempts to deserialize it into the specified type.
///
/// # Arguments
///
/// * `response` - The response from the API call.
/// * `obj` - A string describing the type of object being requested.
/// * `uuid` - An optional UUID for the object being requested.
///
/// # Returns
///
/// A `Result` containing the deserialized object or an error.
///
/// # Type Parameters
///
/// * `T` - The type to deserialize the response into, must implement `serde::de::DeserializeOwned`.
pub async fn handle_response<T>(
    response: Result<awc::ClientResponse<Decompress<Payload>>, SendRequestError>,
    obj: &str,
    uuid: &str,
) -> Result<T, AinariError>
where
    T: serde::de::DeserializeOwned,
{
    handle_response_with_limit(response, obj, uuid, DEFAULT_RESPONSE_LIMIT).await
}

/// Maximum size of the body of a response in bytes, which is accepted by `handle_response`.
pub const DEFAULT_RESPONSE_LIMIT: usize = 2 * 1024 * 1024;

/// Handles an API response like `handle_response`, but accepts a body up to the given size.
///
/// # Arguments
///
/// * `response` - The response from the API call.
/// * `obj` - A string describing the type of object being requested.
/// * `uuid` - An optional UUID for the object being requested.
/// * `limit` - Maximum size of the body of the response in bytes.
///
/// # Returns
///
/// A `Result` containing the deserialized object or an error.
pub async fn handle_response_with_limit<T>(
    response: Result<awc::ClientResponse<Decompress<Payload>>, SendRequestError>,
    obj: &str,
    uuid: &str,
    limit: usize,
) -> Result<T, AinariError>
where
    T: serde::de::DeserializeOwned,
{
    match response {
        Ok(mut resp) => {
            let body_str = match resp.body().limit(limit).await {
                Ok(body) => String::from_utf8_lossy(&body).into_owned(),
                Err(e) => {
                    log::error!("Error while getting token-validation-body: {e}");
                    return Err(AinariError::internal(format!(
                        "Error while getting token-validation-body: {e}"
                    )));
                }
            };

            match resp.status() {
                StatusCode::UNAUTHORIZED => {
                    Err(AinariError::Unauthorized("Invalid token".to_string()))
                }
                // the called service blocked the change, for example because the user is only
                // observer of the project
                StatusCode::FORBIDDEN => Err(AinariError::Forbidden(body_str)),
                StatusCode::BAD_REQUEST => Err(AinariError::InvalidInput(body_str)),
                StatusCode::NOT_FOUND => Err(AinariError::NotFound(body_str)),
                StatusCode::CONFLICT => Err(AinariError::Conflict(body_str)),
                // the project is locked by a backup or restore, which is a conflict with the
                // current state of the project for the caller
                StatusCode::LOCKED => Err(AinariError::Conflict(body_str)),
                StatusCode::OK | StatusCode::CREATED => {
                    let deserialized: T = match serde_json::from_str(&body_str) {
                        Ok(body) => body,
                        Err(e) => {
                            if uuid.is_empty() {
                                let msg = format!("Error while converting response of {obj} : {e}");
                                return Err(AinariError::internal(msg));
                            } else {
                                let msg = format!(
                                    "Error while converting response of {obj} with uuid '{uuid}' : {e}"
                                );
                                return Err(AinariError::internal(msg));
                            }
                        }
                    };

                    Ok(deserialized)
                }
                code => {
                    if uuid.is_empty() {
                        let msg = format!("Error while creating {obj}. Got response-code: {code}");
                        Err(AinariError::internal(msg))
                    } else {
                        let msg = format!(
                            "Error while getting {obj} with uuid '{uuid}'. Got response-code: {code}"
                        );
                        Err(AinariError::internal(msg))
                    }
                }
            }
        }
        // Handle request errors
        Err(e) => {
            let msg = format!("Error while getting {obj} with uuid '{uuid}' : {e}");
            Err(AinariError::internal(msg))
        }
    }
}

/// Handles an API response that doesn't return a body.
///
/// # Arguments
///
/// * `response` - The response from the API call.
/// * `obj` - A string describing the type of object being requested.
/// * `uuid` - An optional UUID for the object being requested.
///
/// # Returns
///
/// A `Result` indicating success or an error.
pub async fn handle_empty_response(
    response: Result<awc::ClientResponse<Decompress<Payload>>, SendRequestError>,
    obj: &str,
    uuid: &str,
) -> Result<(), AinariError> {
    match response {
        Ok(mut resp) => {
            let body_str = match resp.body().await {
                Ok(body) => String::from_utf8_lossy(&body).into_owned(),
                Err(e) => {
                    log::error!("Error while getting token-validation-body: {e}");
                    return Err(AinariError::internal(format!(
                        "Error while getting token-validation-body: {e}"
                    )));
                }
            };

            match resp.status() {
                StatusCode::UNAUTHORIZED => {
                    Err(AinariError::Unauthorized("Invalid token".to_string()))
                }
                // the called service blocked the change, for example because the user is only
                // observer of the project
                StatusCode::FORBIDDEN => Err(AinariError::Forbidden(body_str)),
                StatusCode::BAD_REQUEST => Err(AinariError::InvalidInput(body_str)),
                StatusCode::NOT_FOUND => Err(AinariError::NotFound(body_str)),
                StatusCode::CONFLICT => Err(AinariError::Conflict(body_str)),
                // the project is locked by a backup or restore, which is a conflict with the
                // current state of the project for the caller
                StatusCode::LOCKED => Err(AinariError::Conflict(body_str)),
                StatusCode::NO_CONTENT => Ok(()),
                code => {
                    let msg = format!(
                        "Error while getting {obj} with uuid '{uuid}'. Got response-code: {code}"
                    );
                    Err(AinariError::internal(msg))
                }
            }
        }
        Err(e) => {
            let msg = format!("Error while getting {obj} with uuid '{uuid}' : {e}");
            Err(AinariError::internal(msg))
        }
    }
}
