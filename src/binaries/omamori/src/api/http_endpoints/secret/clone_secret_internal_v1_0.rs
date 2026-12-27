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

use actix_web::web::Json;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::core::crypto_trait::CryptoModule;
use crate::core::simple_crypto::SimpleCrypto;
use crate::database::secret_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::secret_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "secret",
    summary = "Clone secret (internal)",
    description = r###"Create a new secret as copy of an existing secret with the same payload,

which is owned by the given resource. A secret of the user can be cloned for every resource except
volumes. A secret, which is owned by a resource, can only be cloned for a resource of the same kind,
like the secret of a snapshot-volume for the copy of the snapshot during a restore, so it never
becomes a secret of the user. Volumes only get clones of secrets of other volumes, because their
secrets are the LUKS-keys and must be random keys of the omamori (`401` otherwise)."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn clone_secret_internal(
    body: Json<SecretCloneInternalReq>,
    context: UserContext,
) -> Result<CreatedJson<SecretResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    super::check_quota_for_owner(&body.owned_by, &context).await?;

    // check if the source-secret exist and is accessible with the given context
    let source_uuid = body.secret_uuid;
    let source_secret = secret_table::get_secret(&source_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("secret", &source_uuid, e, Some(&context)))?;

    if !may_clone(&source_secret.owned_by, &body.owned_by) {
        return Err(ErrorResponse::Unauthorized(
            "Secret is owned by another kind of resource and can not be cloned".to_string(),
        ));
    }

    let secret_uuid = Uuid::new_v4();

    // copy the payload of the source-secret within the simple-crypto-module
    let simple_crypto = SimpleCrypto::new();
    simple_crypto
        .clone_payload(&source_uuid, &secret_uuid)
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // add new secret to database
    if let Err(e) = secret_table::add_new_secret(
        &secret_uuid,
        &source_secret.name,
        &body.owned_by,
        Some(body.resource_uuid),
        &context,
    ) {
        // remove the already copied payload again, so it doesn't stay without secret
        let _ = simple_crypto.delete(&secret_uuid);
        return Err(map_db_write_error(
            &format!("add secret with UUID '{secret_uuid}' to database"),
            e,
            Some(&context),
        ));
    }

    // get new created secret from database to get additional information
    let secret = secret_table::get_secret(&secret_uuid, &context)
        .map_err(|e| map_db_uuid_get_after_add_error("secret", &secret_uuid, e, Some(&context)))?;

    let resp = SecretResp {
        uuid: secret_uuid,
        name: secret.name,
        owned_by: secret.owned_by,
        resource_uuid: secret.resource_uuid,
        created_by: secret.created_by,
        created_at: secret.created_at,
        updated_by: secret.updated_by,
        updated_at: secret.updated_at,
    };

    Ok(CreatedJson(resp))
}

/// Checks, if a secret can be cloned for an owner.
///
/// # Arguments
///
/// * `source_owner` - Owner of the existing secret, `user` or the kind of a resource
/// * `clone_owner` - Owner of the new secret
///
/// # Returns
///
/// True for the secret of a resource, which is cloned for a resource of the same kind, and for a
/// secret of the user, which is not cloned for a volume. The secret of a volume is its LUKS-key,
/// which is used with only a few pbkdf2-iterations, so it must be a random key of the omamori and
/// never a secret, which was uploaded by the user.
fn may_clone(source_owner: &str, clone_owner: &str) -> bool {
    if clone_owner == "volume" {
        return source_owner == "volume";
    }
    source_owner == "user" || source_owner == clone_owner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_may_clone() {
        // a secret of the user can be used for every resource except volumes
        assert!(may_clone("user", "image"));
        assert!(may_clone("user", "user"));
        assert!(!may_clone("user", "volume"));

        // the secret of a resource never becomes the secret of the user or another resource
        assert!(may_clone("volume", "volume"));
        assert!(!may_clone("volume", "user"));
        assert!(!may_clone("volume", "image"));
        assert!(!may_clone("image", "volume"));
        assert!(!may_clone("backup", "volume"));
    }
}
