// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::JsonConfig;
use apistos::web::{Scope, delete, get, post, put, resource, scope};

use ainari_api::endpoints::*;
use ainari_api_structs::backup_structs::MAX_BACKUP_FILE_MESSAGE_SIZE;

use crate::api::http_endpoints::backup::*;
use crate::api::http_endpoints::image::*;
use crate::api::http_endpoints::object::*;
use crate::api::http_endpoints::onsen_host::*;
use crate::api::http_endpoints::project::*;
use crate::api::http_endpoints::volume::*;

/// Builds the `/v1alpha`-scope with all endpoints of the ryokan.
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
            scope("/image")
                .service(
                    resource("/internal").route(post().to(init_image_internal_v1_0::init_image)),
                )
                .service(resource("/count").route(get().to(get_image_count_v1_0::get_image_count)))
                .service(
                    resource("/{image_uuid}")
                        .route(get().to(get_image_v1_0::get_image))
                        .route(delete().to(delete_image_v1_0::delete_image)),
                )
                .service(
                    resource("/{image_uuid}/internal")
                        .route(get().to(get_image_internal_v1_0::get_image_internal))
                        .route(put().to(update_image_internal_v1_0::update_image_internal)),
                )
                .service(
                    resource("")
                        .route(get().to(list_image_v1_0::list_image))
                        .route(post().to(create_image_v1_0::upload_binary)),
                ),
        )
        .service(
            scope("/object")
                .service(
                    resource("")
                        .route(get().to(get_object_v1_0::get_object))
                        .route(delete().to(delete_object_v1_0::delete_object)),
                )
                .service(resource("/move").route(post().to(move_object_v1_0::move_object)))
                .service(resource("/directory").route(
                    post().to(create_object_directory_v1_0::create_object_directory),
                ))
                .service(
                    resource("/file")
                        .route(post().to(upload_object_file_v1_0::upload_object))
                        .route(get().to(download_object_file_v1_0::download_object)),
                )
                .service(
                    resource("/usage").route(get().to(get_object_usage_v1_0::get_object_usage)),
                ),
        )
        .service(
            scope("/volume")
                .service(
                    resource("/count").route(get().to(get_volume_count_v1_0::get_volume_count)),
                )
                .service(resource("/snapshot/internal").route(post().to(
                    create_snapshot_volume_internal_v1_0::create_snapshot_volume_internal,
                )))
                .service(
                    resource("/{volume_uuid}")
                        .route(get().to(get_volume_v1_0::get_volume))
                        .route(delete().to(delete_volume_v1_0::delete_volume)),
                )
                .service(
                    resource("/{volume_uuid}/size")
                        .route(put().to(resize_volume_v1_0::resize_volume)),
                )
                .service(
                    resource("/{volume_uuid}/internal")
                        .route(get().to(get_volume_internal_v1_0::get_volume_internal)),
                )
                .service(
                    resource("/{volume_uuid}/attach/internal")
                        .route(post().to(attach_volume_internal_v1_0::attach_volume_internal)),
                )
                .service(resource("/{volume_uuid}/attached/internal").route(
                    post().to(attached_volume_internal_v1_0::attached_volume_internal),
                ))
                .service(
                    resource("/{volume_uuid}/detach/internal")
                        .route(post().to(detach_volume_internal_v1_0::detach_volume_internal)),
                )
                .service(resource("/{volume_uuid}/status/internal").route(
                    put().to(update_volume_status_internal_v1_0::update_volume_status_internal),
                ))
                .service(
                    resource("/{volume_uuid}/restore/internal")
                        .route(post().to(restore_volume_internal_v1_0::restore_volume_internal)),
                )
                .service(resource("/{volume_uuid}/migration/internal").route(
                    post().to(start_volume_migration_internal_v1_0::start_volume_migration_internal),
                ))
                .service(resource("/{volume_uuid}/migration/finish/internal").route(post().to(
                    finish_volume_migration_internal_v1_0::finish_volume_migration_internal,
                )))
                .service(resource("/{volume_uuid}/force_detach/admin").route(
                    post().to(force_detach_volume_admin_v1_0::force_detach_volume_admin),
                ))
                .service(resource("/{volume_uuid}/restore/finish/internal").route(
                    post().to(finish_restore_volume_internal_v1_0::finish_restore_volume_internal),
                ))
                .service(
                    resource("")
                        .route(get().to(list_volume_v1_0::list_volume))
                        .route(post().to(create_volume_v1_0::create_volume)),
                ),
        )
        .service(
            scope("/host")
                .service(
                    resource("/internal")
                        .route(post().to(register_host_internal_v1_0::register_host_internal)),
                )
                .service(resource("/admin").route(get().to(list_host_admin_v1_0::list_host_admin)))
                .service(
                    resource("/{host_uuid}/admin")
                        .route(get().to(get_host_admin_v1_0::get_host_admin))
                        .route(delete().to(delete_host_admin_v1_0::delete_host_admin)),
                )
                .service(
                    resource("/{host_uuid}/backup_target/admin")
                        .route(put().to(set_backup_target_admin_v1_0::set_backup_target_admin)),
                ),
        )
        .service(
            scope("/backup")
                .service(
                    resource("/internal")
                        .route(post().to(create_backup_internal_v1_0::create_backup_internal))
                        .route(get().to(list_backup_internal_v1_0::list_backup_internal)),
                )
                // registered before "/{backup_uuid}/internal", which would match it as well
                .service(
                    resource("/register/internal")
                        .route(post().to(register_backup_internal_v1_0::register_backup_internal)),
                )
                .service(
                    resource("/{backup_uuid}/file/internal")
                        .app_data(JsonConfig::default().limit(MAX_BACKUP_FILE_MESSAGE_SIZE))
                        .route(get().to(read_backup_file_internal_v1_0::read_backup_file_internal))
                        .route(
                            put().to(write_backup_file_internal_v1_0::write_backup_file_internal),
                        ),
                )
                .service(resource("/{backup_uuid}/file_info/internal").route(
                    get().to(get_backup_file_info_internal_v1_0::get_backup_file_info_internal),
                ))
                .service(
                    resource("/{backup_uuid}/copy/internal").route(
                        post().to(copy_backup_file_internal_v1_0::copy_backup_file_internal),
                    ),
                )
                .service(resource("/{backup_uuid}/disk/internal").route(
                    post().to(prepare_backup_disk_internal_v1_0::prepare_backup_disk_internal),
                ))
                .service(
                    resource("/{backup_uuid}/internal")
                        .route(get().to(get_backup_internal_v1_0::get_backup_internal))
                        .route(delete().to(delete_backup_internal_v1_0::delete_backup_internal)),
                )
                .service(
                    resource("/{backup_uuid}/finalize/internal")
                        .route(post().to(finalize_backup_internal_v1_0::finalize_backup_internal)),
                ),
        )
        .service(
            scope("/backup_target")
                .service(resource("/{host_uuid}/scan/internal").route(
                    get().to(scan_backup_target_internal_v1_0::scan_backup_target_internal),
                ))
                .service(resource("/{host_uuid}/manifest/internal").route(get().to(
                    read_unregistered_manifest_internal_v1_0::read_unregistered_manifest_internal,
                ))),
        )
        .service(
            scope("/project")
                .service(
                    resource("/{project_id}/resource_count/internal").route(get().to(
                        get_project_resource_count_internal_v1_0::get_project_resource_count_internal,
                    )),
                )
                .service(
                    resource("/{project_id}/export/internal")
                        .route(get().to(export_project_internal_v1_0::export_project_internal)),
                )
                .service(
                    resource("/{project_id}/import/internal")
                        .route(post().to(import_project_internal_v1_0::import_project_internal)),
                ),
        )
}
