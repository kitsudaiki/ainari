// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

pub mod delete_public_key_v1_0;
pub mod get_public_key_internal_v1_0;
pub mod get_public_key_v1_0;
pub mod list_public_key_v1_0;
pub mod upload_public_key_v1_0;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::public_key_structs::PublicKeyType;
use ainari_api_structs::user_context::UserContext;
use ainari_common::functions::{
    create_ssh_key_fingerprint, is_valid_ssh_public_key, is_valid_wireguard_public_key,
};

use crate::database::public_key_table::PublicKeyEntry;

/// Validates a public-key of the given kind and calculates its fingerprint.
///
/// The fingerprint of an ssh-key is the one of `ssh-keygen -l`. The fingerprint of a
/// WireGuard-key is the key itself, because the WireGuard-tools show the peers by their
/// public-key.
///
/// # Arguments
/// * `key_type` - The kind of the public-key
/// * `public_key` - The public-key itself
///
/// # Returns
/// The fingerprint of the key, or None, if the key is not valid for its kind.
pub fn create_public_key_fingerprint(key_type: PublicKeyType, public_key: &str) -> Option<String> {
    match key_type {
        PublicKeyType::Ssh => {
            if !is_valid_ssh_public_key(public_key) {
                return None;
            }
            create_ssh_key_fingerprint(public_key)
        }
        PublicKeyType::Wireguard => {
            if !is_valid_wireguard_public_key(public_key) {
                return None;
            }
            Some(public_key.to_string())
        }
    }
}

/// Returns the kind of a public-key of the database.
///
/// # Arguments
/// * `public_key_data` - The public-key of the database
/// * `context` - The user context of the request
///
/// # Returns
/// * `Ok(PublicKeyType)` - The kind of the public-key
/// * `Err(ErrorResponse::InternalError)` - The database contains an unknown value
fn key_type_of(
    public_key_data: &PublicKeyEntry,
    context: &UserContext,
) -> Result<PublicKeyType, ErrorResponse> {
    public_key_data.key_type().map_err(|e| {
        ainari_api::report_internal_error!(
            Some(context),
            "Invalid key-type of public-key with UUID '{}' in database: {e}",
            public_key_data.uuid
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIKjMONeVqsXz3KbidQwmPCY9pwZYiS/HutS6+DLhv1Cd test@ainari";
    const WIREGUARD_KEY: &str = "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=";

    #[test]
    fn test_create_public_key_fingerprint() {
        assert_eq!(
            create_public_key_fingerprint(PublicKeyType::Ssh, SSH_KEY),
            Some("SHA256:L7ZRuLJJOC5pGhcNx9VLHNz8wFzLGET3pK/Oynybmyk".to_string())
        );
        assert_eq!(
            create_public_key_fingerprint(PublicKeyType::Wireguard, WIREGUARD_KEY),
            Some(WIREGUARD_KEY.to_string())
        );

        // a key is only accepted for its own kind
        assert_eq!(
            create_public_key_fingerprint(PublicKeyType::Ssh, WIREGUARD_KEY),
            None
        );
        assert_eq!(
            create_public_key_fingerprint(PublicKeyType::Wireguard, SSH_KEY),
            None
        );
    }
}
