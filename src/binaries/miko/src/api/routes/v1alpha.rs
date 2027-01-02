// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use apistos::web::{Scope, delete, get, post, put, resource, scope};

use ainari_api::endpoints::*;

use crate::api::http_endpoints::auth::*;
use crate::api::http_endpoints::endpoints::*;
use crate::api::http_endpoints::mfa::*;
use crate::api::http_endpoints::project::*;
use crate::api::http_endpoints::quota::*;
use crate::api::http_endpoints::user::*;

/// Builds the `/v1alpha`-scope with all endpoints of the miko.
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
            scope("/token")
                .service(
                    resource("")
                        .route(post().to(create_token_v1_0::create_token))
                        .route(get().to(validate_token_v1_0::validate_token))
                        .route(delete().to(revoke_token_v1_0::revoke_token)),
                )
                .service(
                    resource("/all").route(delete().to(revoke_all_tokens_v1_0::revoke_all_tokens)),
                )
                .service(
                    resource("/job/internal").route(
                        post().to(create_job_token_internal_v1_0::create_job_token_internal),
                    ),
                )
                .service(resource("/keys").route(get().to(get_token_keys_v1_0::get_token_keys)))
                .service(
                    resource("/mfa/{kind}").route(
                        post().to(start_mfa_login_enrollment_v1_0::start_mfa_login_enrollment),
                    ),
                )
                .service(resource("/mfa/{kind}/confirm").route(
                    post().to(confirm_mfa_login_enrollment_v1_0::confirm_mfa_login_enrollment),
                ))
                .service(
                    resource("/state/internal")
                        .route(get().to(get_token_state_internal_v1_0::get_token_state_internal)),
                ),
        )
        .service(
            scope("/passphrase")
                .service(resource("").route(put().to(change_passphrase_v1_0::change_passphrase)))
                .service(
                    resource("/admin")
                        .route(put().to(change_passphrase_admin_v1_0::change_passphrase_admin)),
                ),
        )
        .service(
            scope("/mfa")
                .service(
                    resource("")
                        .route(get().to(get_mfa_status_v1_0::get_mfa_status))
                        .route(delete().to(disable_mfa_v1_0::disable_mfa)),
                )
                // registered before `/{kind}`, so it is not handled as a kind
                .service(
                    resource("/recovery_codes").route(
                        post().to(regenerate_recovery_codes_v1_0::regenerate_recovery_codes),
                    ),
                )
                .service(
                    resource("/{kind}")
                        .route(post().to(start_mfa_enrollment_v1_0::start_mfa_enrollment)),
                )
                .service(
                    resource("/{kind}/confirm")
                        .route(post().to(confirm_mfa_enrollment_v1_0::confirm_mfa_enrollment)),
                ),
        )
        .service(
            scope("/endpoints")
                .service(resource("").route(get().to(get_endpoints_v1_0::get_endpoints))),
        )
        .service(
            scope("/project")
                .service(
                    resource("/admin")
                        .route(post().to(create_project_admin_v1_0::create_project_admin))
                        .route(get().to(list_project_admin_v1_0::list_project_admin)),
                )
                .service(
                    resource("/users")
                        .route(get().to(list_users_in_project_v1_0::list_users_in_project)),
                )
                .service(
                    resource("/{project_id}/users/admin").route(
                        get().to(list_users_in_project_admin_v1_0::list_users_in_project_admin),
                    ),
                )
                .service(
                    resource("/{project_id}/add_user/admin").route(
                        post().to(add_user_to_project_admin_v1_0::add_user_to_project_admin),
                    ),
                )
                .service(resource("/{project_id}/remove_user/admin").route(
                    post().to(remove_user_from_project_admin_v1_0::remove_user_from_project_admin),
                ))
                .service(
                    resource("/{project_id}/export/internal")
                        .route(get().to(export_project_internal_v1_0::export_project_internal)),
                )
                .service(
                    resource("/{project_id}/import/internal")
                        .route(post().to(import_project_internal_v1_0::import_project_internal)),
                )
                .service(
                    resource("/{project_id}/lock/internal")
                        .route(post().to(lock_project_internal_v1_0::lock_project_internal))
                        .route(delete().to(unlock_project_internal_v1_0::unlock_project_internal)),
                )
                .service(
                    resource("/{project_id}/lock/admin")
                        .route(post().to(lock_project_admin_v1_0::lock_project_admin))
                        .route(delete().to(unlock_project_admin_v1_0::unlock_project_admin)),
                )
                .service(
                    resource("/{project_id}/admin")
                        .route(get().to(get_project_admin_v1_0::get_project_admin))
                        .route(delete().to(delete_project_admin_v1_0::delete_project_admin)),
                ),
        )
        .service(
            scope("/user")
                .service(
                    resource("/admin")
                        .route(post().to(create_user_admin_v1_0::create_user_admin))
                        .route(get().to(list_user_admin_v1_0::list_user_admin)),
                )
                .service(
                    resource("/{user_id}/admin")
                        .route(get().to(get_user_admin_v1_0::get_user_admin))
                        .route(delete().to(delete_user_admin_v1_0::delete_user_admin)),
                )
                .service(
                    resource("/{user_id}/tokens/admin").route(
                        delete().to(revoke_user_tokens_admin_v1_0::revoke_user_tokens_admin),
                    ),
                )
                .service(
                    resource("/{user_id}/mfa/admin")
                        .route(delete().to(reset_user_mfa_admin_v1_0::reset_user_mfa_admin)),
                )
                .service(
                    resource("/{user_id}/set_project_role/admin")
                        .route(put().to(set_project_role_admin_v1_0::set_project_role_admin)),
                )
                .service(
                    resource("/user_projects")
                        .route(get().to(list_user_projects_v1_0::list_user_projects)),
                ),
        )
        .service(
            scope("/quota")
                .service(resource("").route(get().to(get_quota_v1_0::get_quota)))
                .service(
                    resource("/admin").route(get().to(list_quota_admin_v1_0::list_quota_admin)),
                )
                .service(
                    resource("/{project_id}/admin")
                        .route(get().to(get_quota_admin_v1_0::get_quota_admin))
                        .route(put().to(set_quota_admin_v1_0::set_quota_admin)),
                ),
        )
}
