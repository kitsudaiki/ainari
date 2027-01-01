// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::{
    body::MessageBody,
    dev::{ServiceRequest, ServiceResponse},
    http::Method,
    middleware::Next,
    web,
};

use std::sync::Arc;

use crate::errors::ErrorResponse;
use crate::omikuji_logging::{RequestInfo, send_audit_log};
use crate::token_verifier::{TokenVerifier, VerifiedToken, VerifyError};

use ainari_common::config::{Api, MikoEndpoint};
use ainari_common::functions::split_bearer_token;
use ainari_common::secret::*;

/// Configuration structure for API validation middleware
///
/// This struct contains all necessary configuration parameters for validating API requests,
/// including the verifier of the tokens, internal IP and API key.
#[derive(Debug, Clone)]
pub struct ApiValidationConfig {
    /// Verifier of the tokens of Miko
    pub token_verifier: Arc<TokenVerifier>,
    /// Internal IP address used for request validation
    pub internal_ip: String,
    /// Secret API key for internal requests
    pub internal_api_key: Secret,
    /// Port of the internal connection. If set, the internal endpoints are only reachable over
    /// the connection with this port and requests over any other connection are rejected.
    pub internal_endpoints_port: Option<u16>,
    /// The internal endpoints are authorized by the internal API-key alone, without the token of
    /// a user. For services, whose internal endpoints are also called by background-jobs of other
    /// services, which act without a user.
    pub internal_endpoints_without_token: bool,
    /// Writes to locked projects are not rejected. For services, which manage the lock of the
    /// projects themselves, so their users can still handle the job, which holds the lock.
    pub ignore_project_lock: bool,
    /// Requests, which match one of these predicates, are allowed without the token of a user,
    /// like the public downloads of the object store.
    pub token_free_requests: Vec<TokenFreeRequest>,
}

/// Predicate of a request, which is allowed without token. It gets the method and the decoded
/// path of the request.
pub type TokenFreeRequest = fn(&Method, &str) -> bool;

impl ApiValidationConfig {
    /// Creates a new ApiValidationConfig instance
    ///
    /// # Arguments
    ///
    /// * `conn` - MikoEndpoint configuration containing the address, which has to reach the
    ///   internal endpoints of Miko
    /// * `api` - Api configuration containing the internal IP
    /// * `internal_api_key` - Secret API key for internal requests
    /// * `skip_tls_verification` - Flag to skip TLS verification
    ///
    /// # Returns
    ///
    /// Newly created ApiValidationConfig instance. The verification of the tokens has to be
    /// started with `start_token_verifier`.
    pub fn new(
        conn: &MikoEndpoint,
        api: &Api,
        internal_api_key: &Secret,
        skip_tls_verification: bool,
    ) -> Self {
        ApiValidationConfig {
            token_verifier: Arc::new(TokenVerifier::new(
                &conn.address,
                internal_api_key,
                skip_tls_verification,
            )),
            internal_ip: api.internal_ip.clone(),
            internal_api_key: internal_api_key.clone(),
            internal_endpoints_port: None,
            internal_endpoints_without_token: false,
            ignore_project_lock: false,
            token_free_requests: Vec::new(),
        }
    }

    /// Starts the background-task, which requests the keys and the revocation-state from Miko,
    /// so the tokens can be verified locally. It has to be called within the runtime of the
    /// http-server.
    pub fn start_token_verifier(&self) {
        self.token_verifier.start();
    }

    /// Allows the internal endpoints only over the internal connection.
    ///
    /// The server listens on an internal and an external port, which are exposed separately, so
    /// requests from outside of the cluster only reach the external port. With this restriction
    /// the internal endpoints are not reachable over the external port, not even with a valid
    /// internal API-key.
    ///
    /// # Arguments
    ///
    /// * `internal_port` - Port of the internal connection
    ///
    /// # Returns
    ///
    /// The config with the restriction
    pub fn restrict_internal_endpoints(mut self, internal_port: u16) -> Self {
        self.internal_endpoints_port = Some(internal_port);
        self
    }

    /// Authorizes the internal endpoints by the internal API-key alone.
    ///
    /// They still need the internal API-key, and should be restricted to the internal connection
    /// with `restrict_internal_endpoints`, but no token of a user anymore. The endpoints get an
    /// empty user-context then.
    ///
    /// # Returns
    ///
    /// The config without the token-check for the internal endpoints
    pub fn authorize_internal_endpoints_by_api_key(mut self) -> Self {
        self.internal_endpoints_without_token = true;
        self
    }

    /// Doesn't reject the writes of users to locked projects.
    ///
    /// For services, which set and check the lock of the projects themselves, so the requests of
    /// their users must still reach them, while a project is locked, like the deletion of a
    /// backup, whose job has failed.
    ///
    /// # Returns
    ///
    /// The config without the check of the project-lock
    pub fn ignore_project_lock(mut self) -> Self {
        self.ignore_project_lock = true;
        self
    }

    /// Allows the requests, which match the given predicate, without the token of a user.
    ///
    /// For these requests the check of the token and with it the check of the project-lock is
    /// skipped. Internal endpoints still need the internal API-key and are still restricted to
    /// the internal connection. The endpoints get an empty user-context, so they must never use
    /// it, especially not its project.
    ///
    /// # Arguments
    ///
    /// * `predicate` - Function, which gets the method and the decoded path of a request and
    ///   returns true, if the request is allowed without token
    ///
    /// # Returns
    ///
    /// The config with the additional exception
    pub fn allow_without_token(mut self, predicate: TokenFreeRequest) -> Self {
        self.token_free_requests.push(predicate);
        self
    }

    /// Checks if a request is allowed without the token of a user by one of the predicates of
    /// `allow_without_token`.
    ///
    /// # Arguments
    ///
    /// * `method` - Method of the request
    /// * `path` - Decoded path of the request of `routed_path`
    ///
    /// # Returns
    ///
    /// True, if one of the predicates matches the request
    pub(crate) fn is_token_free_request(&self, method: &Method, path: &str) -> bool {
        self.token_free_requests
            .iter()
            .any(|predicate| predicate(method, path))
    }
}

/// Returns the path of a request, as it is matched against the routes.
///
/// The router matches the percent-decoded path, while `req.path()` still contains the encoded
/// characters. So every decision about the requested endpoint has to be made with this path,
/// otherwise a request against `/v1alpha/host/interna%6C` would reach the internal endpoint
/// `/v1alpha/host/internal`, without being handled as internal endpoint.
///
/// # Arguments
///
/// * `req` - The incoming service request
///
/// # Returns
///
/// The decoded path without query-string, which is used by the router
pub fn routed_path(req: &ServiceRequest) -> &str {
    req.match_info().as_str()
}

/// Checks if a path belongs to an internal endpoint, which is marked by the suffix `internal`.
///
/// Only the path is checked, so a query-string can not hide the suffix. The path has to be the
/// decoded one of `routed_path`.
pub(crate) fn is_internal_endpoint(path: &str) -> bool {
    path.to_lowercase().ends_with("internal")
}

/// Checks if a request is allowed to access the endpoint over its connection.
///
/// If the config restricts the internal endpoints, they are only allowed over the connection
/// with the internal port. The port is the one of the local socket, where the request came in, so
/// it can not be faked by the client.
///
/// # Arguments
///
/// * `req` - The incoming service request
/// * `api_validation_config` - Configuration with the port of the internal connection
///
/// # Returns
///
/// Ok(()) if the request is allowed, or a forbidden-error, if an internal endpoint was requested
/// over the external connection
pub fn check_internal_endpoint_access(
    req: &ServiceRequest,
    api_validation_config: &ApiValidationConfig,
) -> Result<(), actix_web::Error> {
    let Some(internal_port) = api_validation_config.internal_endpoints_port else {
        return Ok(());
    };

    let local_port = req.app_config().local_addr().port();
    if is_internal_endpoint(routed_path(req)) && local_port != internal_port {
        log::warn!(
            "Rejected request against internal endpoint '{}' over the external port {local_port}",
            routed_path(req)
        );
        return Err(ErrorResponse::Forbidden(
            "Internal endpoints are only reachable over the internal connection".to_string(),
        )
        .into());
    }

    Ok(())
}

/// Middleware for authorizing incoming API requests
///
/// This middleware checks for valid authentication tokens and verifies internal requests.
/// It handles various special cases where authentication might be skipped.
///
/// # Arguments
///
/// * `req` - The incoming service request
/// * `next` - The next middleware or handler in the chain
///
/// # Returns
///
/// Either the service response or an error if authorization fails
pub async fn authorization_middleware(
    req: ServiceRequest,
    next: Next<impl MessageBody>,
) -> Result<ServiceResponse<impl MessageBody>, actix_web::Error> {
    let mut skip_internal_endpoint_check = false;
    let mut skip_token_check = false;
    let uri = req.uri();
    let api_validation_config = req
        .app_data::<web::Data<ApiValidationConfig>>()
        .ok_or_else(|| {
            log::error!("Api-validation-config missing!");
            actix_web::Error::from(ErrorResponse::InternalError("Internal Error".to_string()))
        })?;

    log::debug!("call uri: '{uri}' for method: '{}'", *req.method());

    // done before anything else, so an internal endpoint is never reachable over the external
    // connection, also not for the requests, which skip the other checks below
    check_internal_endpoint_access(&req, api_validation_config)?;

    // the exceptions are checked against the decoded path, which is also used by the router
    let path = routed_path(&req);
    // request of ready-status can be done without token
    skip_token_check |= path == "/v1alpha/is_ready" && *req.method() == Method::GET;
    // request of openapi-specs can be done without token
    skip_token_check |= path == "/openapi.json";
    // sakura-hosts can call a registration without token, because it is triggered by themself
    // without user-interaction, but this call is saved by the internal-key and registration-key,
    // which are provided by the sakura-hosts and validated in the endpoint
    skip_token_check |= path == "/v1alpha/host/internal" && *req.method() == Method::POST;
    // internal endpoints, which are called by background-jobs without a user, are protected by
    // the internal API-key alone, which is checked below
    skip_token_check |=
        api_validation_config.internal_endpoints_without_token && is_internal_endpoint(path);
    // requests, which the service explicitly allows without token, like public downloads
    skip_token_check |= api_validation_config.is_token_free_request(req.method(), path);
    // options-request used by browsers also need no checks to be done
    skip_token_check |= *req.method() == Method::OPTIONS;
    skip_internal_endpoint_check |= *req.method() == Method::OPTIONS;

    if !skip_internal_endpoint_check {
        check_internal_request(&req, api_validation_config)?;
    }
    if !skip_token_check {
        let verified = check_auth_header(&req, api_validation_config)?;
        if !api_validation_config.ignore_project_lock {
            check_project_lock(&req, api_validation_config, &verified)?;
        }
    }
    //else {
    //    log::debug!("skip token-check");
    //}

    log::info!("Api-call against URI: {uri}");
    send_audit_log(&RequestInfo::from_request(&req).await);

    let resp = next.call(req).await;

    match resp {
        Ok(_) => {}
        Err(ref e) => {
            log::info!("{e}");
        }
    };

    resp
}

/// Checks if the method of a request only reads, so it is allowed for a locked project.
fn is_read_request(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// Checks if a request carries the valid internal API-key, so it comes from another component and
/// not directly from a user.
///
/// # Arguments
///
/// * `req` - The incoming service request
/// * `api_validation_config` - Configuration containing the valid internal API key
///
/// # Returns
///
/// True, if the header `X-Internal-API-Key` contains the valid key
fn has_valid_internal_api_key(
    req: &ServiceRequest,
    api_validation_config: &ApiValidationConfig,
) -> bool {
    req.headers()
        .get("X-Internal-API-Key")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|key| Secret::from(key) == api_validation_config.internal_api_key)
}

/// Rejects all requests of a user to a locked project, which don't only read.
///
/// A project is locked during a backup or restore, so its resources don't change in the meantime.
/// The lock is checked here centrally for all components, so it doesn't have to be implemented in
/// every endpoint. Requests with the internal API-key come from the backup or restore itself or
/// from other components, which act on its behalf, so they are not blocked.
///
/// The lock is part of the revocation-state of Miko. If the state couldn't be synced for a while,
/// a new lock may be unknown, so all writes of users are rejected with `503` then.
///
/// # Arguments
///
/// * `req` - The incoming service request
/// * `api_validation_config` - Configuration containing the valid internal API key
/// * `verified` - The verified token of the request with the lock of its project
///
/// # Returns
///
/// Ok(()) if the request is allowed, or the error `423 Locked` or `503 Service Unavailable`
pub fn check_project_lock(
    req: &ServiceRequest,
    api_validation_config: &ApiValidationConfig,
    verified: &VerifiedToken,
) -> Result<(), actix_web::Error> {
    if is_read_request(req.method()) || has_valid_internal_api_key(req, api_validation_config) {
        return Ok(());
    }

    if verified.state_outdated {
        log::warn!(
            "Rejected '{}'-request against '{}', because the token-state of Miko is outdated",
            req.method(),
            req.path()
        );
        return Err(ErrorResponse::ServiceUnavailable(
            "The service can't reach Miko at the moment, so only reading requests are allowed."
                .to_string(),
        )
        .into());
    }

    if verified.project_locked {
        log::debug!(
            "Rejected '{}'-request against '{}', because the project is locked",
            req.method(),
            req.path()
        );
        return Err(ErrorResponse::Locked(
            "The project is locked by a backup or restore and can only be read at the moment."
                .to_string(),
        )
        .into());
    }

    Ok(())
}

/// Validates that an internal request is coming from a trusted source
///
/// This function checks the X-Internal-API-Key header against the configured internal API key.
/// It's used to verify requests to internal endpoints.
///
/// # Arguments
///
/// * `req` - The incoming service request to validate
/// * `api_validation_config` - Configuration containing the valid internal API key
///
/// # Returns
///
/// Ok(()) if the request is valid, or an error if authorization fails
pub fn check_internal_request(
    req: &ServiceRequest,
    api_validation_config: &ApiValidationConfig,
) -> Result<(), actix_web::Error> {
    let uri = req.uri();

    // get interface-address, where the request came in
    let peer_addr = match req.connection_info().peer_addr() {
        Some(peer_addr) => peer_addr.to_owned(),
        _ => "unknown_peer".to_owned(),
    };
    let host_info = req.connection_info().host().to_owned();
    log::debug!(
        "call uri: '{uri}' over host '{}' and peer '{}' for method: '{}'",
        host_info,
        peer_addr,
        *req.method()
    );

    if is_internal_endpoint(routed_path(req)) {
        // get token from header
        let api_key_header = match req.headers().get("X-Internal-API-Key") {
            Some(value) => value,
            _ => {
                log::debug!(
                    "API-Key-header not set, even it is required for the internal API-call"
                );
                return Err(ErrorResponse::Unauthorized(
                    "API-Key-header not set, even it is required for the internal API-call"
                        .to_string(),
                )
                .into());
            }
        };

        // convert into string
        let api_key_str = match api_key_header.to_str() {
            Ok(api_key_str) => Secret::from(api_key_str),
            Err(_) => {
                log::debug!("Bad api-key-header");
                return Err(ErrorResponse::Unauthorized("Bad api-key-header".to_string()).into());
            }
        };

        // check key
        if api_key_str != api_validation_config.internal_api_key {
            return Err(ErrorResponse::Unauthorized("Invalid internal API-key".to_string()).into());
        }
    }

    Ok(())
}

/// Validates the authentication token in the Authorization header
///
/// This function extracts the token from the Authorization header and verifies it locally with
/// the keys and the revocation-state of Miko.
///
/// # Arguments
///
/// * `req` - The incoming service request to validate
/// * `api_validation_config` - Configuration containing the verifier of the tokens
///
/// # Returns
///
/// The verified token with the lock of its project, or an error if authorization fails
fn check_auth_header(
    req: &ServiceRequest,
    api_validation_config: &ApiValidationConfig,
) -> Result<VerifiedToken, actix_web::Error> {
    let uri = req.uri();

    log::debug!("Check token for request against {uri}");

    // get token from header
    let auth_header = match req.headers().get("Authorization") {
        Some(value) => value,
        _ => {
            return Err(
                ErrorResponse::Unauthorized("Authorization-header not set".to_string()).into(),
            );
        }
    };

    // convert into string
    let auth_header_str = match auth_header.to_str() {
        Ok(auth_header_str) => auth_header_str,
        Err(_) => {
            return Err(ErrorResponse::Unauthorized("Bad auth-header".to_string()).into());
        }
    };

    // parse token from the auth-header
    let token = match split_bearer_token(auth_header_str) {
        Some(token) => token,
        None => {
            log::debug!("Invalid token format");
            return Err(ErrorResponse::Unauthorized("Missing token in header".to_string()).into());
        }
    };

    api_validation_config
        .token_verifier
        .verify(token)
        .map_err(|e| match e {
            VerifyError::Unauthorized(msg) => {
                log::debug!("{msg}");
                ErrorResponse::Unauthorized(msg).into()
            }
            VerifyError::Unavailable(msg) => {
                log::warn!("{msg}");
                ErrorResponse::ServiceUnavailable(msg).into()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, FakeMiko};
    use actix_web::dev::ServerHandle;
    use actix_web::middleware::from_fn;
    use actix_web::{App, HttpResponse, HttpServer};
    use ainari_api_structs::auth_structs::TokenClaims;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;

    #[test]
    fn test_is_internal_endpoint() {
        assert!(is_internal_endpoint("/v1alpha/host/internal"));
        assert!(is_internal_endpoint("/v1alpha/image/abc/Internal"));
        assert!(!is_internal_endpoint("/v1alpha/host"));
        assert!(!is_internal_endpoint("/v1alpha/internal/host"));
    }

    /// Middleware, which only runs the check of the connection, so the test needs no miko.
    async fn connection_check_middleware(
        req: ServiceRequest,
        next: Next<impl MessageBody>,
    ) -> Result<ServiceResponse<impl MessageBody>, actix_web::Error> {
        let config = req
            .app_data::<web::Data<ApiValidationConfig>>()
            .expect("config missing")
            .clone();
        check_internal_endpoint_access(&req, &config)?;
        next.call(req).await
    }

    /// Sends a GET-request over a plain TCP-connection and returns the status-code.
    fn get_status(port: u16, path: &str) -> u16 {
        get_status_with_headers(port, path, "")
    }

    /// Sends a GET-request with additional header-lines and returns the status-code.
    fn get_status_with_headers(port: u16, path: &str, headers: &str) -> u16 {
        request_status(port, "GET", path, headers)
    }

    /// Sends a request without body with additional header-lines and returns the status-code.
    fn request_status(port: u16, method: &str, path: &str, headers: &str) -> u16 {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("failed to connect");
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{headers}Content-Length: 0\r\n\
             Connection: close\r\n\r\n"
        )
        .expect("failed to send request");
        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .expect("failed to read response");
        response
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("invalid response")
    }

    #[actix_web::test]
    async fn test_internal_endpoints_only_over_internal_port() {
        let public = TcpListener::bind("127.0.0.1:0").unwrap();
        let internal = TcpListener::bind("127.0.0.1:0").unwrap();
        let public_port = public.local_addr().unwrap().port();
        let internal_port = internal.local_addr().unwrap().port();

        let config = test_config("http://127.0.0.1:1").restrict_internal_endpoints(internal_port);

        let server = HttpServer::new(move || {
            App::new()
                .app_data(web::Data::new(config.clone()))
                .wrap(from_fn(connection_check_middleware))
                .route("/v1alpha/host", web::get().to(HttpResponse::Ok))
                .route("/v1alpha/host/internal", web::get().to(HttpResponse::Ok))
        })
        .workers(1)
        .listen(public)
        .unwrap()
        .listen(internal)
        .unwrap()
        .run();
        let handle = server.handle();
        actix_rt::spawn(server);

        let results = actix_web::rt::task::spawn_blocking(move || {
            (
                get_status(public_port, "/v1alpha/host"),
                get_status(internal_port, "/v1alpha/host"),
                get_status(public_port, "/v1alpha/host/internal"),
                get_status(public_port, "/v1alpha/host/internal?x=1"),
                get_status(internal_port, "/v1alpha/host/internal"),
                get_status(public_port, "/v1alpha/host/interna%6C"),
                get_status(public_port, "/v1alpha/host/%69nternal"),
                get_status(internal_port, "/v1alpha/host/interna%6C"),
            )
        })
        .await
        .unwrap();
        handle.stop(true).await;

        // normal endpoints are reachable over both connections
        assert_eq!(results.0, 200);
        assert_eq!(results.1, 200);
        // internal endpoints only over the internal connection, also with a query-string
        assert_eq!(results.2, 403);
        assert_eq!(results.3, 403);
        assert_eq!(results.4, 200);
        // percent-encoded paths are routed to the internal endpoint, so they are rejected as well
        assert_eq!(results.5, 403);
        assert_eq!(results.6, 403);
        assert_eq!(results.7, 200);
    }

    #[test]
    fn test_routed_path_is_decoded() {
        let req = actix_web::test::TestRequest::get()
            .uri("/v1alpha/host/interna%6C?x=1")
            .to_srv_request();
        assert_eq!(req.path(), "/v1alpha/host/interna%6C");
        assert_eq!(routed_path(&req), "/v1alpha/host/internal");
    }

    #[actix_web::test]
    async fn test_internal_endpoints_by_api_key_alone() {
        let internal = TcpListener::bind("127.0.0.1:0").unwrap();
        let internal_port = internal.local_addr().unwrap().port();

        let config = test_config("http://127.0.0.1:1")
            .restrict_internal_endpoints(internal_port)
            .authorize_internal_endpoints_by_api_key();

        let server = HttpServer::new(move || {
            App::new()
                .app_data(web::Data::new(config.clone()))
                .wrap(from_fn(authorization_middleware))
                .route("/v1alpha/host", web::get().to(HttpResponse::Ok))
                .route("/v1alpha/host/internal", web::get().to(HttpResponse::Ok))
        })
        .workers(1)
        .listen(internal)
        .unwrap()
        .run();
        let handle = server.handle();
        actix_rt::spawn(server);

        let results = actix_web::rt::task::spawn_blocking(move || {
            (
                get_status_with_headers(
                    internal_port,
                    "/v1alpha/host/internal",
                    "X-Internal-API-Key: key\r\n",
                ),
                get_status_with_headers(
                    internal_port,
                    "/v1alpha/host/internal",
                    "X-Internal-API-Key: wrong\r\n",
                ),
                get_status(internal_port, "/v1alpha/host/internal"),
                get_status_with_headers(
                    internal_port,
                    "/v1alpha/host",
                    "X-Internal-API-Key: key\r\n",
                ),
            )
        })
        .await
        .unwrap();
        handle.stop(true).await;

        // an internal endpoint needs the internal API-key, but no token
        assert_eq!(results.0, 200);
        assert_ne!(results.1, 200);
        assert_ne!(results.2, 200);
        // every other endpoint still needs the token of a user
        assert_ne!(results.3, 200);
    }

    /// Predicate for the tests, which allows the reads below `/v1alpha/public/` and of one
    /// internal endpoint without token.
    fn token_free(method: &Method, path: &str) -> bool {
        *method == Method::GET
            && (path.starts_with("/v1alpha/public/") || path == "/v1alpha/object/internal")
    }

    #[test]
    fn test_is_token_free_request() {
        let config = test_config("http://127.0.0.1:1");
        assert!(!config.is_token_free_request(&Method::GET, "/v1alpha/public/file"));

        let config = config.allow_without_token(token_free);
        assert!(config.is_token_free_request(&Method::GET, "/v1alpha/public/file"));
        assert!(config.is_token_free_request(&Method::GET, "/v1alpha/object/internal"));
        assert!(!config.is_token_free_request(&Method::POST, "/v1alpha/public/file"));
        assert!(!config.is_token_free_request(&Method::GET, "/v1alpha/publicfile"));
        assert!(!config.is_token_free_request(&Method::GET, "/v1alpha/vm"));
    }

    #[actix_web::test]
    async fn test_requests_allowed_without_token() {
        let internal = TcpListener::bind("127.0.0.1:0").unwrap();
        let public = TcpListener::bind("127.0.0.1:0").unwrap();
        let internal_port = internal.local_addr().unwrap().port();
        let public_port = public.local_addr().unwrap().port();

        // the verifier is not started, so every request, which needs a token, is rejected
        let config = test_config("http://127.0.0.1:1")
            .restrict_internal_endpoints(internal_port)
            .allow_without_token(token_free);

        let server = HttpServer::new(move || {
            App::new()
                .app_data(web::Data::new(config.clone()))
                .wrap(from_fn(authorization_middleware))
                .route("/v1alpha/public/{path:.*}", web::get().to(HttpResponse::Ok))
                .route(
                    "/v1alpha/public/{path:.*}",
                    web::post().to(HttpResponse::Ok),
                )
                .route("/v1alpha/object/internal", web::get().to(HttpResponse::Ok))
                .route("/v1alpha/vm", web::get().to(HttpResponse::Ok))
        })
        .workers(1)
        .listen(internal)
        .unwrap()
        .listen(public)
        .unwrap()
        .run();
        let handle = server.handle();
        actix_rt::spawn(server);

        let key = "X-Internal-API-Key: key\r\n";
        let results = actix_web::rt::task::spawn_blocking(move || {
            vec![
                get_status(public_port, "/v1alpha/public/dir/file"),
                get_status(public_port, "/v1alpha/public/dir%2Ffile"),
                request_status(public_port, "POST", "/v1alpha/public/dir/file", ""),
                get_status(public_port, "/v1alpha/vm"),
                get_status_with_headers(internal_port, "/v1alpha/object/internal", key),
                get_status(internal_port, "/v1alpha/object/internal"),
                get_status_with_headers(
                    internal_port,
                    "/v1alpha/object/internal",
                    "X-Internal-API-Key: wrong\r\n",
                ),
                get_status_with_headers(public_port, "/v1alpha/object/internal", key),
            ]
        })
        .await
        .unwrap();
        handle.stop(true).await;

        // matching requests are allowed without token, also with an encoded path
        assert_eq!(results[0], 200);
        assert_eq!(results[1], 200);
        // other methods and paths still need a token
        assert_ne!(results[2], 200);
        assert_ne!(results[3], 200);
        // a matching internal endpoint still needs the internal API-key and the internal port
        assert_eq!(results[4], 200);
        assert_eq!(results[5], 401);
        assert_eq!(results[6], 401);
        assert_eq!(results[7], 403);
    }

    #[test]
    fn test_is_read_request() {
        assert!(is_read_request(&Method::GET));
        assert!(is_read_request(&Method::HEAD));
        assert!(is_read_request(&Method::OPTIONS));
        assert!(!is_read_request(&Method::POST));
        assert!(!is_read_request(&Method::PUT));
        assert!(!is_read_request(&Method::DELETE));
        assert!(!is_read_request(&Method::PATCH));
    }

    /// Config of a service, which verifies the tokens with the keys of the given miko.
    fn test_config(miko_address: &str) -> ApiValidationConfig {
        let api = Api {
            public_ip: "127.0.0.1".to_string(),
            public_port: 0,
            internal_ip: "127.0.0.1".to_string(),
            internal_port: 0,
        };
        let miko = MikoEndpoint {
            address: miko_address.to_string(),
        };
        ApiValidationConfig::new(&miko, &api, &Secret::from("key"), false)
    }

    /// Starts a fake miko and a config, whose verifier has synced the keys and the state of it.
    async fn start_verified_config() -> (FakeMiko, ApiValidationConfig) {
        let miko = FakeMiko::start("key");
        let config = test_config(&miko.address);
        config.start_token_verifier();
        let token = miko.token("user", "project");
        for _ in 0..50 {
            if config.token_verifier.verify(&token).is_ok() {
                return (miko, config);
            }
            actix_rt::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the verifier didn't sync with the fake miko");
    }

    /// Starts a service with the middleware on a free port, which accepts reads and writes.
    fn start_service(config: ApiValidationConfig) -> (u16, ServerHandle) {
        let service = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = service.local_addr().unwrap().port();
        let server = HttpServer::new(move || {
            App::new()
                .app_data(web::Data::new(config.clone()))
                .wrap(from_fn(authorization_middleware))
                .route("/v1alpha/vm", web::get().to(HttpResponse::Ok))
                .route("/v1alpha/vm", web::post().to(HttpResponse::Ok))
                .route("/v1alpha/vm", web::delete().to(HttpResponse::Ok))
        })
        .workers(1)
        .listen(service)
        .unwrap()
        .run();
        let handle = server.handle();
        actix_rt::spawn(server);
        (port, handle)
    }

    /// Sends requests with the given method and token to a service and returns the status-codes.
    async fn statuses(port: u16, requests: Vec<(&'static str, String)>) -> Vec<u16> {
        actix_web::rt::task::spawn_blocking(move || {
            requests
                .into_iter()
                .map(|(method, headers)| request_status(port, method, "/v1alpha/vm", &headers))
                .collect()
        })
        .await
        .unwrap()
    }

    fn bearer(token: &str) -> String {
        format!("Authorization: Bearer {token}\r\n")
    }

    #[actix_web::test]
    async fn test_writes_to_locked_project_are_rejected() {
        let (miko, config) = start_verified_config().await;
        miko.change_state(|state| state.locked_projects = vec!["locked".to_string()]);
        // wait for the next sync
        actix_rt::time::sleep(Duration::from_millis(2500)).await;

        let ignoring_config = config.clone().ignore_project_lock();
        let (port, handle) = start_service(config);
        let (ignoring_port, ignoring_handle) = start_service(ignoring_config);

        let locked = bearer(&miko.token("user", "locked"));
        let unlocked = bearer(&miko.token("user", "unlocked"));
        let with_key = format!("{locked}X-Internal-API-Key: key\r\n");
        let wrong_key = format!("{locked}X-Internal-API-Key: wrong\r\n");
        let invalid = bearer("x");
        let results = statuses(
            port,
            vec![
                ("GET", locked.clone()),
                ("POST", locked.clone()),
                ("DELETE", locked.clone()),
                ("POST", with_key),
                ("POST", wrong_key),
                ("POST", unlocked),
                ("POST", invalid.clone()),
            ],
        )
        .await;
        let ignoring_results =
            statuses(ignoring_port, vec![("POST", locked), ("POST", invalid)]).await;
        handle.stop(true).await;
        ignoring_handle.stop(true).await;
        miko.stop().await;

        // a locked project can still be read
        assert_eq!(results[0], 200);
        // all other requests of the user are rejected
        assert_eq!(results[1], 423);
        assert_eq!(results[2], 423);
        // requests of other components with the internal API-key are not blocked
        assert_eq!(results[3], 200);
        assert_eq!(results[4], 423);
        // a project, which is not locked, can be changed
        assert_eq!(results[5], 200);
        // an invalid token is still rejected first
        assert_eq!(results[6], 401);
        // a service, which handles the lock itself, gets the writes to a locked project, but
        // still checks the token
        assert_eq!(ignoring_results[0], 200);
        assert_eq!(ignoring_results[1], 401);
    }

    #[actix_web::test]
    async fn test_token_verification() {
        let (miko, config) = start_verified_config().await;
        let (port, handle) = start_service(config);
        let claims = miko.claims("user", "project");

        // tokens, which are rejected by their signature or claims
        let expired = TokenClaims {
            exp: testing::now() - 120,
            ..claims.clone()
        };
        let other_issuer = TokenClaims {
            iss: "other".to_string(),
            ..claims.clone()
        };
        let results = statuses(
            port,
            vec![
                ("GET", bearer(&miko.sign(&claims))),
                ("GET", bearer(&miko.sign_with_other_key(&claims))),
                ("GET", bearer(&miko.sign(&expired))),
                ("GET", bearer(&miko.sign(&other_issuer))),
                ("GET", String::new()),
            ],
        )
        .await;
        assert_eq!(results, [200, 401, 401, 401, 401]);

        // revocations are applied with the next sync
        let deleted_at = testing::now() as i64;
        let before_deletion = (deleted_at - 10) as u64;
        let revoked = TokenClaims {
            sid: "revoked-session".to_string(),
            ..claims.clone()
        };
        let accepted_before = statuses(port, vec![("GET", bearer(&miko.sign(&revoked)))]).await;
        assert_eq!(accepted_before, [200]);
        miko.change_state(|state| {
            state.revoked_sessions = vec!["revoked-session".to_string()];
            state.token_versions.insert("user".to_string(), 2);
            state
                .deleted_users
                .insert("deleted-user".to_string(), deleted_at);
            state
                .deleted_projects
                .insert("deleted-project".to_string(), deleted_at);
        });
        actix_rt::time::sleep(Duration::from_millis(2500)).await;

        let version = |tv| TokenClaims {
            tv,
            ..claims.clone()
        };
        let created = |user: &str, project: &str, iat| TokenClaims {
            iat,
            tv: 2,
            ..miko.claims(user, project)
        };
        let results = statuses(
            port,
            vec![
                // ended session
                ("GET", bearer(&miko.sign(&TokenClaims { tv: 2, ..revoked }))),
                // older, current and newer token version
                ("GET", bearer(&miko.sign(&version(1)))),
                ("GET", bearer(&miko.sign(&version(2)))),
                ("GET", bearer(&miko.sign(&version(3)))),
                // deleted user and project, which are only rejected for older tokens
                (
                    "GET",
                    bearer(&miko.sign(&created("deleted-user", "project", before_deletion))),
                ),
                (
                    "GET",
                    bearer(&miko.sign(&created("deleted-user", "project", testing::now() + 1))),
                ),
                (
                    "GET",
                    bearer(&miko.sign(&created("user", "deleted-project", before_deletion))),
                ),
                (
                    "GET",
                    bearer(&miko.sign(&created("user", "deleted-project", testing::now() + 1))),
                ),
            ],
        )
        .await;
        assert_eq!(results, [401, 401, 200, 200, 401, 200, 401, 200]);

        // without miko, the tokens are still accepted for reads, and for writes, until the state
        // is outdated after 3 sync-intervals
        miko.stop().await;
        let valid = bearer(&miko.sign(&version(2)));
        let with_key = format!("{valid}X-Internal-API-Key: key\r\n");
        let results = statuses(port, vec![("GET", valid.clone()), ("POST", valid.clone())]).await;
        assert_eq!(results, [200, 200]);
        actix_rt::time::sleep(Duration::from_millis(4000)).await;
        let results = statuses(
            port,
            vec![("GET", valid.clone()), ("POST", valid), ("POST", with_key)],
        )
        .await;
        assert_eq!(results, [200, 503, 200]);

        handle.stop(true).await;
    }

    #[actix_web::test]
    async fn test_internal_endpoints_need_api_key_with_encoded_path() {
        let (miko, config) = start_verified_config().await;
        let service = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = service.local_addr().unwrap().port();
        let server = HttpServer::new(move || {
            App::new()
                .app_data(web::Data::new(config.clone()))
                .wrap(from_fn(authorization_middleware))
                .route("/v1alpha/host/internal", web::get().to(HttpResponse::Ok))
        })
        .workers(1)
        .listen(service)
        .unwrap()
        .run();
        let handle = server.handle();
        actix_rt::spawn(server);

        let token = bearer(&miko.token("user", "project"));
        let with_key = format!("{token}X-Internal-API-Key: key\r\n");
        let results = actix_web::rt::task::spawn_blocking(move || {
            [
                "/v1alpha/host/internal",
                "/v1alpha/host/interna%6C",
                "/v1alpha/host/%69nternal",
            ]
            .iter()
            .flat_map(|path| {
                [
                    get_status_with_headers(port, path, &token),
                    get_status_with_headers(port, path, &with_key),
                ]
            })
            .collect::<Vec<u16>>()
        })
        .await
        .unwrap();
        handle.stop(true).await;
        miko.stop().await;

        // the token of a user alone is not enough for an internal endpoint, also not with a
        // percent-encoded path
        assert_eq!(results, [401, 200, 401, 200, 401, 200]);
    }

    #[actix_web::test]
    async fn test_no_keys_without_miko() {
        // the verifier can't reach miko, so it has no keys and can't verify any token
        let miko = FakeMiko::start("key");
        let token = miko.token("user", "project");
        let config = test_config("http://127.0.0.1:1");
        config.start_token_verifier();
        let (port, handle) = start_service(config);

        let results = statuses(port, vec![("GET", bearer(&token))]).await;
        handle.stop(true).await;
        miko.stop().await;
        assert_eq!(results, [503]);
    }
}
