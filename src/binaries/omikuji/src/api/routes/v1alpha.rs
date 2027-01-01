// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::web::{Scope, get, post, resource, scope};

use ainari_api::endpoints::*;

use crate::api::http_endpoints::audit_log::*;
use crate::api::http_endpoints::error_log::*;

/// Builds the `/v1alpha`-scope with all endpoints of the omikuji.
///
/// The entries are only added by the other components over the internal endpoints and only
/// read by admins. They can neither be changed nor deleted over the API.
///
/// # Returns
///
/// The scope, which is registered on the http-server.
pub fn v1alpha_routes() -> Scope {
    scope("/v1alpha")
        .service(
            scope("/version").service(resource("").route(get().to(get_version_v1_0::get_version))),
        )
        .service(
            scope("/is_ready")
                .service(resource("").route(get().to(is_ready_v1_0::get_ready_status))),
        )
        .service(
            scope("/error_log")
                .service(
                    resource("/internal")
                        .route(post().to(add_error_log_internal_v1_0::add_error_log_internal)),
                )
                .service(
                    resource("/admin")
                        .route(get().to(list_error_log_admin_v1_0::list_error_log_admin)),
                )
                .service(
                    resource("/{error_log_uuid}/admin")
                        .route(get().to(get_error_log_admin_v1_0::get_error_log_admin)),
                ),
        )
        .service(
            scope("/audit_log")
                .service(
                    resource("/internal")
                        .route(post().to(add_audit_log_internal_v1_0::add_audit_log_internal)),
                )
                .service(
                    resource("/admin")
                        .route(get().to(list_audit_log_admin_v1_0::list_audit_log_admin)),
                )
                .service(
                    resource("/{audit_log_uuid}/admin")
                        .route(get().to(get_audit_log_admin_v1_0::get_audit_log_admin)),
                ),
        )
}
