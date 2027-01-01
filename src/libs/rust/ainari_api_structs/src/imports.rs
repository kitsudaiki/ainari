// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;

use apistos::ApiComponent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

use crate::exports::{
    FloatingIpExport, ImageExport, MikoProjectExport, NetworkExport, NetworkFilterExport,
    ObjectExport, PublicKeyExport, SecretExport,
};
use ainari_common::secret::Secret;

/// Resource, which was imported from a backup.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct ImportedResource {
    /// UUID of the resource within the backup
    pub source_uuid: Uuid,
    /// UUID of the imported resource, which differs, if it was changed by the `id_map`
    pub uuid: Uuid,
    /// true, if an existing resource was overwritten
    pub overwritten: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct MikoProjectImportReq {
    /// project from the backup. Its ID is ignored, the project is imported under the ID of the
    /// path, so a backup can also be restored into another project.
    #[validate(nested)]
    pub project: MikoProjectExport,
    /// overwrite name and quota of an already existing project
    #[serde(default)]
    pub force: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct MikoProjectImportResp {
    pub project_id: String,
    /// true, if the project didn't exist before and was created by the import
    pub created: bool,
    /// true, if the quota of the backup was applied. The quota of an existing project is only
    /// overwritten for an admin, so a user can't raise the quota of the own project with a backup.
    pub quota_imported: bool,
}

/// Image from a backup, whose file was already copied to a normal onsen.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct RyokanImageImport {
    #[validate(nested)]
    pub image: ImageExport,
    /// address of the onsen, where the file of the image was copied to
    #[validate(length(min = 1, max = 255))]
    pub onsen_address: String,
    /// path of the file on the onsen, which must be within `images/`
    #[validate(length(min = 1, max = 1024))]
    pub file_path: String,
}

/// File or directory of the object store from a backup, whose file was already copied to a normal
/// onsen.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct RyokanObjectImport {
    #[validate(nested)]
    pub object: ObjectExport,
    /// address of the onsen, where the file was copied to, empty for directories
    #[validate(length(max = 255))]
    pub onsen_address: String,
    /// new name of the file on the onsen, the nil-UUID for directories
    pub file_uuid: Uuid,
}

/// Result of the import of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, JsonSchema, ApiComponent)]
pub struct ObjectImportResult {
    /// entries of the backup, which were added
    pub imported: u64,
    /// existing entries, which were replaced by entries of the backup (`force`)
    pub replaced: u64,
    /// entries of the backup, which were skipped, because an entry with the same path exists
    pub skipped: u64,
    /// entries of the project, which are not part of the backup and were deleted (`prune`)
    pub pruned: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct RyokanProjectImportReq {
    #[validate(nested)]
    pub images: Vec<RyokanImageImport>,
    /// files and directories of the object store, None, if the object store is not restored. The
    /// entries are matched by their path, not by their UUID.
    #[serde(default)]
    #[validate(nested)]
    pub objects: Option<Vec<RyokanObjectImport>>,
    /// secret of the object store of the backup, which becomes the secret of the project, if the
    /// project has no object store yet
    #[serde(default)]
    pub object_secret_uuid: Option<Uuid>,
    /// overwrite existing images of the project with the same UUID and existing entries of the
    /// object store with the same path
    #[serde(default)]
    pub force: bool,
    /// delete the entries of the object store, which are not part of the backup. It is only
    /// applied, if `objects` is set.
    #[serde(default)]
    pub prune: bool,
    /// new UUIDs of the resources, whose UUID was already taken. It is applied to the UUIDs of the
    /// images and to their secrets. UUIDs, which are not part of it, are kept.
    #[serde(default)]
    pub id_map: BTreeMap<Uuid, Uuid>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct RyokanProjectImportResp {
    pub project_id: String,
    pub images: Vec<ImportedResource>,
    /// result of the import of the object store, if it was imported
    pub objects: Option<ObjectImportResult>,
}

/// Import of the resources of a project from a backup into hanami. The virtual_machines are not
/// imported here, but reserved like new ones, so the networks are imported before them, the
/// packet filters and floating ip-addresses afterwards with a second request.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct HanamiProjectImportReq {
    #[serde(default)]
    #[validate(nested)]
    pub networks: Vec<NetworkExport>,
    #[serde(default)]
    #[validate(nested)]
    pub network_filters: Vec<NetworkFilterExport>,
    #[serde(default)]
    #[validate(nested)]
    pub floating_ips: Vec<FloatingIpExport>,
    /// overwrite existing resources of the project
    #[serde(default)]
    pub force: bool,
    /// new UUIDs of the resources, whose UUID was already taken. It is applied to the networks
    /// and to the virtual_machines, which the packet filters and floating ip-addresses belong
    /// to. UUIDs, which are not part of it, are kept.
    #[serde(default)]
    pub id_map: BTreeMap<Uuid, Uuid>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct HanamiProjectImportResp {
    pub project_id: String,
    pub networks: Vec<ImportedResource>,
    /// the floating ip-addresses get new UUIDs, because they are allocated again
    pub floating_ips: Vec<ImportedResource>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct OmamoriProjectImportReq {
    /// base64-encoded key with 256 bit, which was used to wrap the payloads of the secrets. It is
    /// never stored or logged by the omamori.
    pub wrap_key: Secret,
    #[validate(nested)]
    pub secrets: Vec<SecretExport>,
    #[validate(nested)]
    pub public_keys: Vec<PublicKeyExport>,
    /// overwrite existing secrets and public-keys of the project with the same UUID
    #[serde(default)]
    pub force: bool,
    /// new UUIDs of the resources, whose UUID was already taken. It is applied to the UUIDs of
    /// the secrets and public-keys and to the resources, which own the secrets. UUIDs, which are
    /// not part of it, are kept.
    #[serde(default)]
    pub id_map: BTreeMap<Uuid, Uuid>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent)]
pub struct OmamoriProjectImportResp {
    pub project_id: String,
    pub secrets: Vec<ImportedResource>,
    pub public_keys: Vec<ImportedResource>,
}
