// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;
use once_cell::sync::Lazy;

use crate::errors::ErrorResponse;
use ainari_api_structs::common_structs::VersionResp;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "version",
    summary = "Get version",
    description = r###"Get the version of the binary consisting of Tag or Branch-name together with the commit-hash."###,
    error_code = 401,
    error_code = 500
)]
pub async fn get_version(_: UserContext) -> Result<Json<VersionResp>, ErrorResponse> {
    // Create a new VersionResp struct with the version information
    let resp = VersionResp {
        version: GIT_VERSION.clone(), // Get the Git version from the static variable
        commit_hash: COMMIT_HASH.clone(), // Get the commit hash from the static variable
        timestamp: COMPILE_TIMESTAMP.clone(), // Get the compilation timestamp from the static variable
    };

    // Return the response as JSON
    Ok(Json(resp))
}

/// Static string containing the Git version of the binary.
/// This is populated from the `GIT_VERSION` environment variable during compilation.
pub static GIT_VERSION: Lazy<String> = Lazy::new(|| {
    let git_version = option_env!("GIT_VERSION").unwrap_or("unknown");
    git_version.to_string()
});

/// Static string containing the commit hash of the binary.
/// This is populated from the `COMMIT_HASH` environment variable during compilation.
pub static COMMIT_HASH: Lazy<String> = Lazy::new(|| {
    let commit_hash = option_env!("COMMIT_HASH").unwrap_or("unknown");
    commit_hash.to_string()
});

/// Static string containing the compilation timestamp of the binary.
/// This is populated from the `COMPILE_TIMESTAMP` environment variable during compilation.
pub static COMPILE_TIMESTAMP: Lazy<String> = Lazy::new(|| {
    let compile_timestamp = option_env!("COMPILE_TIMESTAMP").unwrap_or("unknown");
    compile_timestamp.to_string()
});
