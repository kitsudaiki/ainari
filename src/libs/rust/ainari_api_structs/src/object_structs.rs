// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

//! Structs of the object store of ryokan, which stores files and directories of a project.

use apistos::ApiComponent;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use uuid::Uuid;
use validator::Validate;

/// Maximum length of a path of the object store in bytes (32 segments with 255 bytes each)
pub const MAX_OBJECT_PATH_LENGTH: u64 = 32 * 256;

/// Key, with which a file of the object store is encrypted.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, JsonSchema, ApiComponent)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObjectKeyType {
    /// The secret of the project in omamori, for the private files
    Project,
    /// The key of the config of ryokan, for the public files
    Public,
}

impl ObjectKeyType {
    /// Value of the key-type, like it is stored in the database
    pub fn as_str(&self) -> &'static str {
        match self {
            ObjectKeyType::Project => "PROJECT",
            ObjectKeyType::Public => "PUBLIC",
        }
    }
}

impl std::fmt::Display for ObjectKeyType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for ObjectKeyType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "PROJECT" => Ok(ObjectKeyType::Project),
            "PUBLIC" => Ok(ObjectKeyType::Public),
            _ => Err(format!("'{value}' is not a valid key-type")),
        }
    }
}

/// Path of a file or directory of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ObjectPathQuery {
    /// Absolute path like `/dir/file.txt`, the root is `/`
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub path: String,
}

/// New directory of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ObjectDirectoryCreateReq {
    /// Absolute path of the directory, missing parent-directories are created as well
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub path: String,
}

/// Move and/or rename of a file or directory of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ObjectMoveReq {
    /// Absolute path of the entry
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub source_path: String,
    /// New absolute path of the entry, whose parent-directory must exist
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub target_path: String,
}

/// File or directory of the object store, which is deleted.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ObjectDeleteQuery {
    /// Absolute path of the entry
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub path: String,
    /// Deletes a directory together with its content. Without it, only an empty directory can be
    /// deleted.
    #[serde(default)]
    pub recursive: bool,
}

/// New state of the public access of a file or directory of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, ApiComponent, Validate)]
pub struct ObjectPublicReq {
    /// Absolute path of the entry, the root can't be public
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub path: String,
    /// Enables or disables the public access. A public directory makes its whole content public.
    pub is_public: bool,
}

/// Fields of the multipart-form, which are uploaded together with a file of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, Default, JsonSchema, ApiComponent, Validate)]
pub struct ObjectUploadReq {
    /// Absolute path of the new file, missing parent-directories are created as well
    #[validate(length(min = 1, max = "MAX_OBJECT_PATH_LENGTH"))]
    pub path: String,
    /// Replaces an existing file with the same path. Without it, an existing file is a conflict.
    #[serde(default)]
    pub overwrite: bool,
}

/// Direct entry of a directory of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct ObjectBasicResp {
    pub uuid: Uuid,
    pub name: String,
    /// Absolute path of the entry
    pub path: String,
    pub is_directory: bool,
    /// True, if the public access of this entry itself is enabled
    pub is_public: bool,
    /// Address of the public access without an account, if this entry or one of its parents is
    /// public
    pub public_url: Option<String>,
    /// Unencrypted size of a file in bytes, 0 for directories
    pub file_size: u64,
    /// Content-type of a file, empty for directories
    pub content_type: String,
    pub updated_at: DateTime<Utc>,
}

/// File or directory of the object store.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct ObjectResp {
    /// UUID of the entry, the nil-UUID for the root
    pub uuid: Uuid,
    /// Name of the entry, empty for the root
    pub name: String,
    /// Absolute path of the entry
    pub path: String,
    pub is_directory: bool,
    /// True, if the public access of this entry itself is enabled
    pub is_public: bool,
    /// Address of the public access without an account, if this entry or one of its parents is
    /// public
    pub public_url: Option<String>,
    /// Unencrypted size of a file in bytes, 0 for directories
    pub file_size: u64,
    /// Content-type of a file, empty for directories
    pub content_type: String,
    /// Direct entries of a directory, directories first and then sorted by name. Empty for files.
    pub entries: Vec<ObjectBasicResp>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

/// Usage of the object store of a project, which counts to its quota.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct ObjectUsageResp {
    /// Number of files and directories, including the running uploads
    pub number_of_objects: u64,
    /// Unencrypted size of all files in bytes, including the running uploads
    pub used_bytes: u64,
}

/// Entry of a public directory, like it is shown to users without account.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct PublicObjectEntry {
    pub name: String,
    pub is_directory: bool,
    /// Unencrypted size of a file in bytes, 0 for directories
    pub file_size: u64,
    /// Content-type of a file, empty for directories
    pub content_type: String,
    /// Public address of the entry
    pub public_url: String,
    pub updated_at: DateTime<Utc>,
}

/// Public directory, like it is shown to users without account.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, JsonSchema, ApiComponent)]
pub struct PublicDirectoryResp {
    /// Absolute path of the directory within the object store
    pub path: String,
    /// Direct entries, directories first and then sorted by name
    pub entries: Vec<PublicObjectEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_type() {
        for key_type in [ObjectKeyType::Project, ObjectKeyType::Public] {
            assert_eq!(key_type.as_str().parse::<ObjectKeyType>(), Ok(key_type));
        }
        assert!("project".parse::<ObjectKeyType>().is_err());
    }

    #[test]
    fn test_validate_path() {
        let query = |path: String| ObjectPathQuery { path };
        assert!(query("/dir".to_string()).validate().is_ok());
        assert!(query(String::new()).validate().is_err());
        let too_long = "x".repeat(MAX_OBJECT_PATH_LENGTH as usize + 1);
        assert!(query(too_long).validate().is_err());
    }
}
