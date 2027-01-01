// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

//! Object store of the projects: the directory tree and the metadata of the files.
//!
//! The encrypted files themselves are stored flat under their `file_uuid` on the onsen-hosts, so
//! the tree only exists in these tables. Every change of more than one row is done within one
//! transaction, so the quota can't be exceeded by parallel requests and the tree never gets
//! inconsistent.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use diesel::dsl::count_star;
use diesel::prelude::*;
use diesel::result::DatabaseErrorKind;
use uuid::Uuid;

use crate::core::object_path::join_path;
use crate::database::db_handle;
use ainari_api_structs::exports::ObjectExport;
use ainari_api_structs::imports::ObjectImportResult;
use ainari_api_structs::object_structs::ObjectKeyType;
use ainari_api_structs::user_context::UserContext;

use ainari_common::database::DbConnection;
use ainari_common::enums;
use ainari_common::objects::*;

// Define the schema
table! {
    object_stores (uuid) {
        uuid -> Varchar,
        project_id -> Varchar,
        secret_uuid -> Varchar,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
    }
}

table! {
    objects (uuid) {
        uuid -> Varchar,
        project_id -> Varchar,
        parent_uuid -> Varchar,
        name -> Varchar,
        is_directory -> Bool,
        is_public -> Bool,
        file_uuid -> Varchar,
        onsen_address -> Varchar,
        file_size -> BigInt,
        content_type -> Varchar,
        key_type -> Varchar,
        secret_uuid -> Varchar,
        owner_id -> Varchar,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
    }
}

table! {
    object_uploads (uuid) {
        uuid -> Varchar,
        project_id -> Varchar,
        file_size -> BigInt,
        onsen_address -> Varchar,
        created_at -> Varchar,
    }
}

/// Object store of a project with the secret, which encrypts its private files.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = object_stores)]
pub struct ObjectStoreEntry {
    /// UUID of the object store, which owns the secret in omamori
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub uuid: Uuid,
    /// ID of the project, which has at most one object store
    pub project_id: String,
    /// Secret of the project in omamori
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub secret_uuid: Uuid,
    /// Timestamp when the object store was created
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    /// ID of the user who created the object store
    pub created_by: String,
    /// Timestamp when the object store was last updated
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    /// ID of the user who last updated the object store
    pub updated_by: String,
}

/// File or directory of the object store.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = objects)]
pub struct ObjectEntry {
    /// UUID of the entry, which stays the same, also when the content of a file changes
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub uuid: Uuid,
    /// ID of the project this entry belongs to
    pub project_id: String,
    /// Directory of the entry, the nil-UUID for the entries in the root
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub parent_uuid: Uuid,
    /// Name of the entry within its directory
    pub name: String,
    /// True for a directory
    pub is_directory: bool,
    /// True, if the public access of this entry itself is enabled
    pub is_public: bool,
    /// Name of the file on the onsen, which changes with every new content, the nil-UUID for
    /// directories
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub file_uuid: Uuid,
    /// Onsen-host, which stores the file, empty for directories
    pub onsen_address: String,
    /// Unencrypted size of the file in bytes, 0 for directories
    pub file_size: i64,
    /// Content-type of the file, empty for directories
    pub content_type: String,
    /// Key of the encryption of the file (see `ObjectKeyType`), empty for directories
    pub key_type: String,
    /// Secret in omamori, which encrypts a file with the key-type `PROJECT`, otherwise the
    /// nil-UUID
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub secret_uuid: Uuid,
    /// ID of the user who owns this entry
    pub owner_id: String,
    /// Timestamp when the entry was created
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    /// ID of the user who created the entry
    pub created_by: String,
    /// Timestamp when the entry was last updated
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    /// ID of the user who last updated the entry
    pub updated_by: String,
}

/// File of the object store, which is uploaded or re-encrypted right now.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = object_uploads)]
pub struct ObjectUploadEntry {
    /// The new `file_uuid` of the file on the onsen
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub uuid: Uuid,
    /// ID of the project, to whose quota the upload counts
    pub project_id: String,
    /// Unencrypted size of the file in bytes
    pub file_size: i64,
    /// Onsen-host, which stores the file
    pub onsen_address: String,
    /// Timestamp when the upload started
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
}

/// Limits of the quota of a project for its object store.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectLimits {
    /// Maximum number of files and directories
    pub max_object: i64,
    /// Maximum unencrypted size of all files together in bytes
    pub max_bytes: i64,
}

/// Content of a file, which was stored on an onsen.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredFile {
    /// Name of the file on the onsen
    pub file_uuid: Uuid,
    /// Onsen-host, which stores the file
    pub onsen_address: String,
    /// Unencrypted size of the file in bytes
    pub file_size: i64,
    /// Content-type of the file
    pub content_type: String,
    /// Key of the encryption of the file
    pub key_type: ObjectKeyType,
    /// Secret in omamori for the key-type `PROJECT`
    pub secret_uuid: Option<Uuid>,
}

/// Error of a change of the object store.
#[derive(Debug)]
pub enum ObjectDbError {
    /// An entry of the change doesn't exist
    NotFound(String),
    /// The change doesn't fit to the existing entries, for example because a parent is a file
    Conflict(String),
    /// The change would exceed the quota of the project
    QuotaExceeded(String),
    /// The database failed or the user is not allowed to change the object store
    Db(diesel::result::Error),
}

impl From<diesel::result::Error> for ObjectDbError {
    fn from(e: diesel::result::Error) -> Self {
        ObjectDbError::Db(e)
    }
}

/// Usage of the object store of a project, including the running uploads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectUsage {
    /// Number of files, directories and running uploads
    pub number_of_objects: i64,
    /// Unencrypted size of all files and running uploads in bytes
    pub used_bytes: i64,
}

/// Returns the object store of a project.
///
/// # Arguments
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<Option<ObjectStoreEntry>>` - The object store, or None, if the project has none
pub fn get_object_store(project: &str) -> QueryResult<Option<ObjectStoreEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::object_stores::dsl::*;

    object_stores
        .filter(project_id.eq(project))
        .select(ObjectStoreEntry::as_select())
        .first::<ObjectStoreEntry>(&mut *conn)
        .optional()
}

/// Adds the object store of a project, if the project doesn't have one yet.
///
/// Two requests can create the object store of the same project at the same time. Only one entry
/// is stored, the other request gets the stored entry and has to delete its own secret again.
///
/// # Arguments
/// * `entry` - The new object store
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<ObjectStoreEntry>` - The stored object store, which is the given one, if the
///   project had no object store before
pub fn add_object_store(
    entry: ObjectStoreEntry,
    context: &UserContext,
) -> QueryResult<ObjectStoreEntry> {
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::object_stores::dsl::*;

    let existing = |conn: &mut DbConnection| {
        object_stores
            .filter(project_id.eq(&entry.project_id))
            .select(ObjectStoreEntry::as_select())
            .first::<ObjectStoreEntry>(conn)
    };
    if let Some(stored) = existing(&mut conn).optional()? {
        return Ok(stored);
    }
    match diesel::insert_into(object_stores)
        .values(entry.clone())
        .execute(&mut *conn)
    {
        Ok(_) => Ok(entry),
        // another ryokan-instance was faster
        Err(diesel::result::Error::DatabaseError(DatabaseErrorKind::UniqueViolation, _)) => {
            existing(&mut conn)
        }
        Err(e) => Err(e),
    }
}

/// Searches an entry by its name within a directory.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
/// * `parent` - The UUID of the directory, the nil-UUID for the root
/// * `entry_name` - The name of the entry
///
/// # Returns
/// * `QueryResult<Option<ObjectEntry>>` - The entry, or None, if the directory has no such entry
fn find_entry(
    conn: &mut DbConnection,
    project: &str,
    parent: &Uuid,
    entry_name: &str,
) -> QueryResult<Option<ObjectEntry>> {
    use self::objects::dsl::*;

    objects
        .filter(project_id.eq(project))
        .filter(parent_uuid.eq(parent.to_string()))
        .filter(name.eq(entry_name))
        .select(ObjectEntry::as_select())
        .first::<ObjectEntry>(conn)
        .optional()
}

/// Resolves a path within the object store of a project.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
/// * `segments` - The segments of the path, which must not be empty
///
/// # Returns
/// * `QueryResult<Option<ObjectEntry>>` - The entry, or None, if a segment doesn't exist or a
///   parent is a file
fn resolve(
    conn: &mut DbConnection,
    project: &str,
    segments: &[String],
) -> QueryResult<Option<ObjectEntry>> {
    let mut parent = Uuid::nil();
    let mut entry = None;
    for segment in segments {
        if entry
            .as_ref()
            .is_some_and(|e: &ObjectEntry| !e.is_directory)
        {
            return Ok(None);
        }
        match find_entry(conn, project, &parent, segment)? {
            Some(found) => {
                parent = found.uuid;
                entry = Some(found);
            }
            None => return Ok(None),
        }
    }
    Ok(entry)
}

/// Returns the entry of a path within the object store of the project of the user.
///
/// # Arguments
/// * `segments` - The segments of the path, which must not be empty
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<Option<ObjectEntry>>` - The entry, or None, if the path doesn't exist
pub fn get_object_by_path(
    segments: &[String],
    context: &UserContext,
) -> QueryResult<Option<ObjectEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    resolve(&mut conn, &context.project_id, segments)
}

/// Lists the direct entries of a directory of the object store of the project of the user.
///
/// # Arguments
/// * `directory` - The UUID of the directory, the nil-UUID for the root
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<Vec<ObjectEntry>>` - The entries, directories first and then sorted by name
pub fn list_entries(directory: &Uuid, context: &UserContext) -> QueryResult<Vec<ObjectEntry>> {
    list_entries_of_project(&context.project_id, directory)
}

/// Lists the direct entries of a directory of the object store of a project.
///
/// It is used by the public access, which has no user.
///
/// # Arguments
/// * `project` - The ID of the project
/// * `directory` - The UUID of the directory, the nil-UUID for the root
///
/// # Returns
/// * `QueryResult<Vec<ObjectEntry>>` - The entries, directories first and then sorted by name
pub fn list_entries_of_project(project: &str, directory: &Uuid) -> QueryResult<Vec<ObjectEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::objects::dsl::*;

    let mut entries = objects
        .filter(project_id.eq(project))
        .filter(parent_uuid.eq(directory.to_string()))
        .select(ObjectEntry::as_select())
        .load::<ObjectEntry>(&mut *conn)?;
    entries.sort_by(|a, b| {
        b.is_directory
            .cmp(&a.is_directory)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

/// Calculates the usage of the object store of a project, which counts to its quota.
///
/// The sizes are summed up here, because the type of the sum differs between the databases.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<ObjectUsage>` - The number of objects and the used bytes, incl. the uploads
fn usage_of_project(conn: &mut DbConnection, project: &str) -> QueryResult<ObjectUsage> {
    let object_sizes = {
        use self::objects::dsl::*;
        objects
            .filter(project_id.eq(project))
            .select(file_size)
            .load::<i64>(conn)?
    };
    let upload_sizes = {
        use self::object_uploads::dsl::*;
        object_uploads
            .filter(project_id.eq(project))
            .select(file_size)
            .load::<i64>(conn)?
    };
    Ok(ObjectUsage {
        number_of_objects: (object_sizes.len() + upload_sizes.len()) as i64,
        used_bytes: object_sizes.iter().chain(upload_sizes.iter()).sum(),
    })
}

/// Returns the usage of the object store of a project, which counts to its quota.
///
/// # Arguments
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<ObjectUsage>` - The number of objects and the used bytes, incl. the uploads
pub fn get_usage(project: &str) -> QueryResult<ObjectUsage> {
    let mut conn = db_handle::DB_CONN.lock();
    usage_of_project(&mut conn, project)
}

/// Creates a new directory entry.
///
/// # Arguments
/// * `project` - The ID of the project
/// * `parent` - The UUID of the parent-directory
/// * `dir_name` - The name of the directory
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `ObjectEntry` - The new entry, which is not stored yet
fn new_directory_entry(
    project: &str,
    parent: &Uuid,
    dir_name: &str,
    context: &UserContext,
) -> ObjectEntry {
    ObjectEntry {
        uuid: Uuid::new_v4(),
        project_id: project.to_owned(),
        parent_uuid: *parent,
        name: dir_name.to_owned(),
        is_directory: true,
        is_public: false,
        file_uuid: Uuid::nil(),
        onsen_address: String::new(),
        file_size: 0,
        content_type: String::new(),
        key_type: String::new(),
        secret_uuid: Uuid::nil(),
        owner_id: context.user_id.clone(),
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    }
}

/// Makes sure, that all directories of a path exist, and creates the missing ones.
///
/// The new directories count to the quota of the project, so they are only created, if they fit
/// into it.
///
/// # Arguments
/// * `conn` - The locked database-connection within a transaction
/// * `project` - The ID of the project
/// * `segments` - The segments of the path of the directory, empty for the root
/// * `limits` - The limits of the quota of the project
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<Option<ObjectEntry>, ObjectDbError>` - The directory, None for the root, or a
///   `Conflict`, if a segment is a file, or `QuotaExceeded`
fn ensure_directories(
    conn: &mut DbConnection,
    project: &str,
    segments: &[String],
    limits: &ObjectLimits,
    context: &UserContext,
) -> Result<Option<ObjectEntry>, ObjectDbError> {
    // walk along the existing directories
    let mut directory: Option<ObjectEntry> = None;
    let mut existing = 0;
    for segment in segments {
        let parent = directory.as_ref().map_or(Uuid::nil(), |d| d.uuid);
        match find_entry(conn, project, &parent, segment)? {
            Some(entry) if entry.is_directory => {
                directory = Some(entry);
                existing += 1;
            }
            Some(_) => {
                return Err(ObjectDbError::Conflict(format!(
                    "'{}' is a file and not a directory.",
                    join_path(&segments[..=existing])
                )));
            }
            None => break,
        }
    }

    // create the missing ones
    let missing = &segments[existing..];
    if missing.is_empty() {
        return Ok(directory);
    }
    let usage = usage_of_project(conn, project)?;
    if usage.number_of_objects + missing.len() as i64 > limits.max_object {
        return Err(ObjectDbError::QuotaExceeded(
            "Maximum number of objects exceeded.".to_string(),
        ));
    }
    for segment in missing {
        let parent = directory.as_ref().map_or(Uuid::nil(), |d| d.uuid);
        let entry = new_directory_entry(project, &parent, segment, context);
        diesel::insert_into(objects::table)
            .values(entry.clone())
            .execute(conn)?;
        directory = Some(entry);
    }
    Ok(directory)
}

/// Creates a directory together with its missing parents in the object store of the project of
/// the user. An existing directory is no error.
///
/// # Arguments
/// * `segments` - The segments of the path of the directory, which must not be empty
/// * `limits` - The limits of the quota of the project
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<ObjectEntry, ObjectDbError>` - The directory, or a `Conflict`, if the path or a
///   parent is a file, or `QuotaExceeded`
pub fn create_directories(
    segments: &[String],
    limits: &ObjectLimits,
    context: &UserContext,
) -> Result<ObjectEntry, ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }

    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        ensure_directories(conn, &context.project_id, segments, limits, context)?
            .ok_or_else(|| ObjectDbError::Conflict("The root always exists.".to_string()))
    })
}

/// Registers a new upload, if it fits into the quota of its project.
///
/// The upload counts as one object with its size, until it is finished or removed, so parallel
/// uploads can't exceed the quota together.
///
/// # Arguments
/// * `upload` - The new upload
/// * `limits` - The limits of the quota of the project
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<(), ObjectDbError>` - Ok, if the upload was registered, otherwise `QuotaExceeded`
pub fn add_upload(
    upload: ObjectUploadEntry,
    limits: &ObjectLimits,
    context: &UserContext,
) -> Result<(), ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }

    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        let usage = usage_of_project(conn, &upload.project_id)?;
        if usage.number_of_objects + 1 > limits.max_object {
            return Err(ObjectDbError::QuotaExceeded(
                "Maximum number of objects exceeded.".to_string(),
            ));
        }
        if usage.used_bytes + upload.file_size > limits.max_bytes {
            return Err(ObjectDbError::QuotaExceeded(
                "Maximum size of all files of the object store exceeded.".to_string(),
            ));
        }
        diesel::insert_into(object_uploads::table)
            .values(upload)
            .execute(conn)?;
        Ok(())
    })
}

/// Removes an upload, which was finished or failed.
///
/// # Arguments
/// * `upload_uuid` - The UUID of the upload
///
/// # Returns
/// * `QueryResult<usize>` - The number of removed rows
pub fn remove_upload(upload_uuid: &Uuid) -> QueryResult<usize> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::object_uploads::dsl::*;
    diesel::delete(object_uploads.filter(uuid.eq(upload_uuid.to_string()))).execute(&mut *conn)
}

/// Lists the uploads of a project, which were started before the given time. They broke off,
/// so their files on the onsen and their rows have to be removed.
///
/// # Arguments
/// * `project` - The ID of the project
/// * `started_before` - Uploads, which started before this time, are returned
///
/// # Returns
/// * `QueryResult<Vec<ObjectUploadEntry>>` - The broken uploads
pub fn list_stale_uploads(
    project: &str,
    started_before: DateTime<Utc>,
) -> QueryResult<Vec<ObjectUploadEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::object_uploads::dsl::*;

    // the timestamps are strings in the database, so they are compared here
    Ok(object_uploads
        .filter(project_id.eq(project))
        .select(ObjectUploadEntry::as_select())
        .load::<ObjectUploadEntry>(&mut *conn)?
        .into_iter()
        .filter(|upload| upload.created_at < started_before)
        .collect())
}

/// Adds an uploaded file to the object store and removes its upload.
///
/// Missing parent-directories are created. An existing file is only replaced, if `overwrite` is
/// set; it keeps its UUID and gets the new content.
///
/// # Arguments
/// * `upload_uuid` - The UUID of the upload, which is the `file_uuid` of the stored file
/// * `segments` - The segments of the path of the file, which must not be empty
/// * `overwrite` - Replaces an existing file
/// * `file` - The stored file
/// * `limits` - The limits of the quota of the project
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<(ObjectEntry, Option<StoredFile>), ObjectDbError>` - The entry of the file together
///   with the replaced file on the onsen, which has to be deleted, or a `Conflict`, if the path is
///   a directory, already exists or a parent is a file, or `QuotaExceeded` for the new parents
pub fn finish_upload(
    segments: &[String],
    overwrite: bool,
    file: &StoredFile,
    limits: &ObjectLimits,
    context: &UserContext,
) -> Result<(ObjectEntry, Option<StoredFile>), ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }
    let Some((file_name, parents)) = segments.split_last() else {
        return Err(ObjectDbError::Conflict(
            "The root is a directory.".to_string(),
        ));
    };

    let project = &context.project_id;
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        // the upload itself already counts as object, so only the new parents are checked
        let parent = ensure_directories(conn, project, parents, limits, context)?
            .map_or(Uuid::nil(), |d| d.uuid);
        let key = file.key_type.to_string();
        let secret = file.secret_uuid.unwrap_or_else(Uuid::nil).to_string();

        let existing = find_entry(conn, project, &parent, file_name)?;

        // the key was selected before the upload, so the public access of the directory or of
        // the replaced file must not have changed in the meantime
        let is_public = has_public_ancestor(conn, project, &parent)?
            || existing
                .as_ref()
                .is_some_and(|e| e.is_public && !e.is_directory);
        if is_public != (file.key_type == ObjectKeyType::Public) {
            return Err(ObjectDbError::Conflict(
                "The public access changed during the upload, please try again.".to_string(),
            ));
        }

        let result = match existing {
            Some(existing) if existing.is_directory => {
                return Err(ObjectDbError::Conflict(format!(
                    "'{}' is a directory.",
                    join_path(segments)
                )));
            }
            Some(_) if !overwrite => {
                return Err(ObjectDbError::Conflict(format!(
                    "'{}' already exists.",
                    join_path(segments)
                )));
            }
            Some(existing) => {
                use self::objects::dsl::*;
                diesel::update(objects.filter(uuid.eq(existing.uuid.to_string())))
                    .set((
                        file_uuid.eq(file.file_uuid.to_string()),
                        onsen_address.eq(&file.onsen_address),
                        file_size.eq(file.file_size),
                        content_type.eq(&file.content_type),
                        key_type.eq(&key),
                        secret_uuid.eq(&secret),
                        updated_at.eq(Utc::now().to_rfc3339()),
                        updated_by.eq(&context.user_id),
                    ))
                    .execute(conn)?;
                let replaced = stored_file_of(&existing);
                let entry = objects
                    .filter(uuid.eq(existing.uuid.to_string()))
                    .select(ObjectEntry::as_select())
                    .first::<ObjectEntry>(conn)?;
                (entry, replaced)
            }
            None => {
                let entry = ObjectEntry {
                    uuid: Uuid::new_v4(),
                    project_id: project.clone(),
                    parent_uuid: parent,
                    name: file_name.clone(),
                    is_directory: false,
                    is_public: false,
                    file_uuid: file.file_uuid,
                    onsen_address: file.onsen_address.clone(),
                    file_size: file.file_size,
                    content_type: file.content_type.clone(),
                    key_type: key,
                    secret_uuid: file.secret_uuid.unwrap_or_else(Uuid::nil),
                    owner_id: context.user_id.clone(),
                    created_at: Utc::now(),
                    created_by: context.user_id.clone(),
                    updated_at: Utc::now(),
                    updated_by: context.user_id.clone(),
                };
                diesel::insert_into(objects::table)
                    .values(entry.clone())
                    .execute(conn)?;
                (entry, None)
            }
        };

        use self::object_uploads::dsl::*;
        diesel::delete(object_uploads.filter(uuid.eq(file.file_uuid.to_string()))).execute(conn)?;
        Ok(result)
    })
}

/// Returns the file on the onsen of an entry.
///
/// # Arguments
/// * `entry` - A file of the object store
///
/// # Returns
/// * `Option<StoredFile>` - The file, or None for a directory or an unknown key-type
pub fn stored_file_of(entry: &ObjectEntry) -> Option<StoredFile> {
    if entry.is_directory {
        return None;
    }
    let key_type = entry.key_type.parse().ok()?;
    Some(StoredFile {
        file_uuid: entry.file_uuid,
        onsen_address: entry.onsen_address.clone(),
        file_size: entry.file_size,
        content_type: entry.content_type.clone(),
        key_type,
        secret_uuid: (key_type == ObjectKeyType::Project).then_some(entry.secret_uuid),
    })
}

/// Checks if a directory or one of its parents is public.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
/// * `directory` - The UUID of the directory, the nil-UUID for the root, which is never public
///
/// # Returns
/// * `QueryResult<bool>` - True, if the public access of the directory or a parent is enabled
fn has_public_ancestor(
    conn: &mut DbConnection,
    project: &str,
    directory: &Uuid,
) -> QueryResult<bool> {
    let mut current = get_entry(conn, project, directory)?;
    while let Some(entry) = current {
        if entry.is_public {
            return Ok(true);
        }
        current = get_entry(conn, project, &entry.parent_uuid)?;
    }
    Ok(false)
}

/// Checks if an entry of the object store of the project of the user is in a public directory.
///
/// # Arguments
/// * `entry` - The entry
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<bool>` - True, if the public access of a parent of the entry is enabled
pub fn is_in_public_directory(entry: &ObjectEntry, context: &UserContext) -> QueryResult<bool> {
    let mut conn = db_handle::DB_CONN.lock();
    has_public_ancestor(&mut conn, &context.project_id, &entry.parent_uuid)
}

/// Checks if a new file under the given path becomes public, because one of its existing parents
/// is public or it replaces a public file.
///
/// # Arguments
/// * `segments` - The segments of the path of the file
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<bool>` - True, if the file has to be encrypted with the public key
pub fn is_public_target(segments: &[String], context: &UserContext) -> QueryResult<bool> {
    let mut conn = db_handle::DB_CONN.lock();
    let mut parent = Uuid::nil();
    for (index, segment) in segments.iter().enumerate() {
        let Some(entry) = find_entry(&mut conn, &context.project_id, &parent, segment)? else {
            return Ok(false);
        };
        let is_target = index + 1 == segments.len();
        if entry.is_public && (entry.is_directory || is_target) {
            return Ok(true);
        }
        if !entry.is_directory {
            return Ok(false);
        }
        parent = entry.uuid;
    }
    Ok(false)
}

/// Enables or disables the public access of a file or directory of the object store of the
/// project of the user.
///
/// # Arguments
/// * `segments` - The segments of the path of the entry, which must not be empty
/// * `public` - The new state of the public access
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<ObjectEntry, ObjectDbError>` - The changed entry, or `NotFound`
pub fn set_public(
    segments: &[String],
    public: bool,
    context: &UserContext,
) -> Result<ObjectEntry, ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }

    let project = &context.project_id;
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        let entry = resolve(conn, project, segments)?.ok_or_else(|| {
            ObjectDbError::NotFound(format!("'{}' not found.", join_path(segments)))
        })?;

        use self::objects::dsl::*;
        diesel::update(objects.filter(uuid.eq(entry.uuid.to_string())))
            .set((
                is_public.eq(public),
                updated_at.eq(Utc::now().to_rfc3339()),
                updated_by.eq(&context.user_id),
            ))
            .execute(conn)?;
        Ok(ObjectEntry {
            is_public: public,
            ..entry
        })
    })
}

/// Lists the files of an entry and below it, whose encryption doesn't match their public access:
/// a file is encrypted with the public key exactly, when it or one of its parents is public.
///
/// # Arguments
/// * `entry_uuid` - The UUID of the entry
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<Vec<(ObjectEntry, ObjectKeyType)>>` - The files together with the key, with
///   which they have to be encrypted
pub fn files_with_wrong_key(
    entry_uuid: &Uuid,
    context: &UserContext,
) -> QueryResult<Vec<(ObjectEntry, ObjectKeyType)>> {
    let project = &context.project_id;
    let mut conn = db_handle::DB_CONN.lock();
    let Some(entry) = get_entry(&mut conn, project, entry_uuid)? else {
        return Ok(Vec::new());
    };
    let parent_public = has_public_ancestor(&mut conn, project, &entry.parent_uuid)?;

    // breadth-first, every entry inherits the public access of its directory
    let mut result = Vec::new();
    let mut level = vec![(entry, parent_public)];
    while !level.is_empty() {
        let mut next = Vec::new();
        for (entry, parent_public) in level {
            let public = parent_public || entry.is_public;
            if entry.is_directory {
                use self::objects::dsl::*;
                let children = objects
                    .filter(project_id.eq(project))
                    .filter(parent_uuid.eq(entry.uuid.to_string()))
                    .select(ObjectEntry::as_select())
                    .load::<ObjectEntry>(&mut *conn)?;
                next.extend(children.into_iter().map(|child| (child, public)));
                continue;
            }
            let wanted = if public {
                ObjectKeyType::Public
            } else {
                ObjectKeyType::Project
            };
            if entry.key_type != wanted.as_str() {
                result.push((entry, wanted));
            }
        }
        level = next;
    }
    Ok(result)
}

/// Registers the new file of a re-encryption. It doesn't count to the quota, because the file
/// only gets a new encryption, so it is added without a check.
///
/// # Arguments
/// * `upload` - The new file
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<usize>` - The number of added rows
pub fn add_reencryption(upload: ObjectUploadEntry, context: &UserContext) -> QueryResult<usize> {
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }
    let mut conn = db_handle::DB_CONN.lock();
    diesel::insert_into(object_uploads::table)
        .values(upload)
        .execute(&mut *conn)
}

/// Switches a file to its re-encrypted content and removes the registration of the new file.
///
/// # Arguments
/// * `object_uuid` - The UUID of the file
/// * `old_file_uuid` - The `file_uuid` of the content, which was re-encrypted
/// * `file` - The re-encrypted file on the onsen
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<(), ObjectDbError>` - Ok, or a `Conflict`, if the file was deleted or got another
///   content in the meantime
pub fn switch_file(
    object_uuid: &Uuid,
    old_file_uuid: &Uuid,
    file: &StoredFile,
    context: &UserContext,
) -> Result<(), ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }

    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        let changed = {
            use self::objects::dsl::*;
            diesel::update(
                objects
                    .filter(project_id.eq(&context.project_id))
                    .filter(uuid.eq(object_uuid.to_string()))
                    .filter(file_uuid.eq(old_file_uuid.to_string())),
            )
            .set((
                file_uuid.eq(file.file_uuid.to_string()),
                onsen_address.eq(&file.onsen_address),
                key_type.eq(file.key_type.as_str()),
                secret_uuid.eq(file.secret_uuid.unwrap_or_else(Uuid::nil).to_string()),
            ))
            .execute(conn)?
        };
        if changed == 0 {
            return Err(ObjectDbError::Conflict(
                "The file changed during the re-encryption, please try again.".to_string(),
            ));
        }

        use self::object_uploads::dsl::*;
        diesel::delete(object_uploads.filter(uuid.eq(file.file_uuid.to_string()))).execute(conn)?;
        Ok(())
    })
}

/// Resolves a path of the public access.
///
/// # Arguments
/// * `project` - The ID of the project
/// * `segments` - The segments of the path, which must not be empty
///
/// # Returns
/// * `QueryResult<Option<ObjectEntry>>` - The entry, or None, if it doesn't exist or neither it
///   nor one of its parents is public
pub fn get_public_entry(project: &str, segments: &[String]) -> QueryResult<Option<ObjectEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    let mut parent = Uuid::nil();
    let mut public = false;
    let mut entry = None;
    for segment in segments {
        if entry
            .as_ref()
            .is_some_and(|e: &ObjectEntry| !e.is_directory)
        {
            return Ok(None);
        }
        let Some(found) = find_entry(&mut conn, project, &parent, segment)? else {
            return Ok(None);
        };
        public |= found.is_public;
        parent = found.uuid;
        entry = Some(found);
    }
    Ok(entry.filter(|_| public))
}

/// Maximum number of UUIDs within one `IN`-clause, which is below the limit of the variables of
/// a statement of sqlite
const MAX_UUIDS_PER_QUERY: usize = 500;

/// Moves and/or renames a file or directory of the object store of the project of the user.
///
/// Only the parent and the name of the entry change, the content of a directory moves with it.
///
/// # Arguments
/// * `source` - The segments of the path of the entry, which must not be empty
/// * `target` - The segments of the new path, which must not be empty
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<ObjectEntry, ObjectDbError>` - The moved entry, `NotFound`, if the entry or the new
///   parent doesn't exist, or a `Conflict`, if the target exists, its parent is a file or a
///   directory is moved into itself
pub fn move_object(
    source: &[String],
    target: &[String],
    context: &UserContext,
) -> Result<ObjectEntry, ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }
    let Some((target_name, target_parents)) = target.split_last() else {
        return Err(ObjectDbError::Conflict(
            "The root can't be a target.".to_string(),
        ));
    };

    let project = &context.project_id;
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        let entry = resolve(conn, project, source)?.ok_or_else(|| {
            ObjectDbError::NotFound(format!("'{}' not found.", join_path(source)))
        })?;

        let parent = if target_parents.is_empty() {
            None
        } else {
            let parent = resolve(conn, project, target_parents)?.ok_or_else(|| {
                ObjectDbError::NotFound(format!("'{}' not found.", join_path(target_parents)))
            })?;
            if !parent.is_directory {
                return Err(ObjectDbError::Conflict(format!(
                    "'{}' is a file and not a directory.",
                    join_path(target_parents)
                )));
            }
            Some(parent)
        };
        let parent_uuid_of_target = parent.as_ref().map_or(Uuid::nil(), |p| p.uuid);
        if find_entry(conn, project, &parent_uuid_of_target, target_name)?.is_some() {
            return Err(ObjectDbError::Conflict(format!(
                "'{}' already exists.",
                join_path(target)
            )));
        }

        // a directory can't become a part of its own subtree, so the parents of the target are
        // walked up to the root
        let mut ancestor = parent;
        while let Some(current) = ancestor {
            if current.uuid == entry.uuid {
                return Err(ObjectDbError::Conflict(format!(
                    "'{}' can't be moved into itself.",
                    join_path(source)
                )));
            }
            ancestor = get_entry(conn, project, &current.parent_uuid)?;
        }

        use self::objects::dsl::*;
        diesel::update(objects.filter(uuid.eq(entry.uuid.to_string())))
            .set((
                parent_uuid.eq(parent_uuid_of_target.to_string()),
                name.eq(target_name),
                updated_at.eq(Utc::now().to_rfc3339()),
                updated_by.eq(&context.user_id),
            ))
            .execute(conn)?;
        Ok(objects
            .filter(uuid.eq(entry.uuid.to_string()))
            .select(ObjectEntry::as_select())
            .first::<ObjectEntry>(conn)?)
    })
}

/// Returns an entry by its UUID.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
/// * `entry_uuid` - The UUID of the entry, the nil-UUID for the root
///
/// # Returns
/// * `QueryResult<Option<ObjectEntry>>` - The entry, or None for the root or a missing entry
fn get_entry(
    conn: &mut DbConnection,
    project: &str,
    entry_uuid: &Uuid,
) -> QueryResult<Option<ObjectEntry>> {
    if entry_uuid.is_nil() {
        return Ok(None);
    }
    use self::objects::dsl::*;

    objects
        .filter(project_id.eq(project))
        .filter(uuid.eq(entry_uuid.to_string()))
        .select(ObjectEntry::as_select())
        .first::<ObjectEntry>(conn)
        .optional()
}

/// Collects an entry together with all entries below it, breadth-first over the directories.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
/// * `entry` - The entry, whose subtree is collected
///
/// # Returns
/// * `QueryResult<Vec<ObjectEntry>>` - The entry itself as first element and all entries below it
fn collect_subtree(
    conn: &mut DbConnection,
    project: &str,
    entry: ObjectEntry,
) -> QueryResult<Vec<ObjectEntry>> {
    use self::objects::dsl::*;

    let mut directories = vec![entry.uuid.to_string()];
    let mut subtree = vec![entry];
    while !directories.is_empty() {
        let mut children = Vec::new();
        for chunk in directories.chunks(MAX_UUIDS_PER_QUERY) {
            children.extend(
                objects
                    .filter(project_id.eq(project))
                    .filter(parent_uuid.eq_any(chunk))
                    .select(ObjectEntry::as_select())
                    .load::<ObjectEntry>(conn)?,
            );
        }
        directories = children
            .iter()
            .filter(|child| child.is_directory)
            .map(|child| child.uuid.to_string())
            .collect();
        subtree.extend(children);
    }
    Ok(subtree)
}

/// Returns an entry of the object store of the project of the user together with all entries
/// below it.
///
/// # Arguments
/// * `segments` - The segments of the path of the entry, which must not be empty
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<Vec<ObjectEntry>, ObjectDbError>` - The entry itself as first element and all entries
///   below it, or `NotFound`
pub fn get_subtree(
    segments: &[String],
    context: &UserContext,
) -> Result<Vec<ObjectEntry>, ObjectDbError> {
    let mut conn = db_handle::DB_CONN.lock();
    let entry = resolve(&mut conn, &context.project_id, segments)?
        .ok_or_else(|| ObjectDbError::NotFound(format!("'{}' not found.", join_path(segments))))?;
    Ok(collect_subtree(&mut conn, &context.project_id, entry)?)
}

/// Deletes an entry together with all entries below it.
///
/// The files on the onsen have to be deleted before, so the subtree is collected again within
/// the transaction. If it changed in the meantime, for example by an upload into a deleted
/// directory, nothing is deleted.
///
/// # Arguments
/// * `subtree` - The entry and all entries below it, like returned by `get_subtree`
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<Vec<Uuid>, ObjectDbError>` - The secrets of the deleted files, which are not used by
///   any other file anymore and have to be deleted in omamori, or a `Conflict`, if the subtree
///   changed
pub fn delete_subtree(
    subtree: &[ObjectEntry],
    context: &UserContext,
) -> Result<Vec<Uuid>, ObjectDbError> {
    if context.is_read_only() {
        return Err(ObjectDbError::Db(enums::permission_denied_error()));
    }
    let Some(root) = subtree.first() else {
        return Ok(Vec::new());
    };

    let project = &context.project_id;
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        let Some(current_root) = get_entry(conn, project, &root.uuid)? else {
            return Err(ObjectDbError::NotFound(format!(
                "'{}' not found.",
                root.name
            )));
        };
        let current: HashSet<Uuid> = collect_subtree(conn, project, current_root)?
            .iter()
            .map(|entry| entry.uuid)
            .collect();
        let expected: HashSet<Uuid> = subtree.iter().map(|entry| entry.uuid).collect();
        if current != expected {
            return Err(ObjectDbError::Conflict(
                "The content changed during the delete, please try again.".to_string(),
            ));
        }

        let uuids: Vec<String> = subtree.iter().map(|entry| entry.uuid.to_string()).collect();
        for chunk in uuids.chunks(MAX_UUIDS_PER_QUERY) {
            use self::objects::dsl::*;
            diesel::delete(
                objects
                    .filter(project_id.eq(project))
                    .filter(uuid.eq_any(chunk)),
            )
            .execute(conn)?;
        }

        let secrets: HashSet<Uuid> = subtree
            .iter()
            .filter_map(|entry| stored_file_of(entry)?.secret_uuid)
            .collect();
        let mut unused = unused_secrets(conn, project, secrets)?;
        // the secret of the project is only released together with its object store, which is
        // kept, while an upload could still use it
        let store = object_stores::table
            .filter(object_stores::project_id.eq(project))
            .select(ObjectStoreEntry::as_select())
            .first::<ObjectStoreEntry>(conn)
            .optional()?;
        if let Some(store) = store {
            unused.remove(&store.secret_uuid);
        }
        if let Some(secret) = remove_unused_object_store(conn, project)? {
            unused.insert(secret);
        }
        Ok(unused.into_iter().collect())
    })
}

/// Filters the secrets, which are not used by any file of a project anymore.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
/// * `secrets` - The secrets to check
///
/// # Returns
/// * `QueryResult<HashSet<Uuid>>` - The secrets, which no file references
fn unused_secrets(
    conn: &mut DbConnection,
    project: &str,
    mut secrets: HashSet<Uuid>,
) -> QueryResult<HashSet<Uuid>> {
    use self::objects::dsl::*;

    let candidates: Vec<String> = secrets.iter().map(Uuid::to_string).collect();
    for chunk in candidates.chunks(MAX_UUIDS_PER_QUERY) {
        let used = objects
            .filter(project_id.eq(project))
            .filter(key_type.eq(ObjectKeyType::Project.as_str()))
            .filter(secret_uuid.eq_any(chunk))
            .select(secret_uuid)
            .distinct()
            .load::<String>(conn)?;
        for secret in used {
            if let Ok(secret) = Uuid::parse_str(&secret) {
                secrets.remove(&secret);
            }
        }
    }
    Ok(secrets)
}

/// Removes the object store of a project, if no file is encrypted with its secret anymore and no
/// upload runs, which could use the secret.
///
/// # Arguments
/// * `conn` - The locked database-connection within a transaction
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<Option<Uuid>>` - The secret of the removed object store, which has to be deleted
///   in omamori, or None, if the object store is still used or doesn't exist
fn remove_unused_object_store(conn: &mut DbConnection, project: &str) -> QueryResult<Option<Uuid>> {
    let store = object_stores::table
        .filter(object_stores::project_id.eq(project))
        .select(ObjectStoreEntry::as_select())
        .first::<ObjectStoreEntry>(conn)
        .optional()?;
    let Some(store) = store else {
        return Ok(None);
    };

    let uploads = object_uploads::table
        .filter(object_uploads::project_id.eq(project))
        .select(count_star())
        .first::<i64>(conn)?;
    if uploads > 0 {
        return Ok(None);
    }
    let unused = unused_secrets(conn, project, HashSet::from([store.secret_uuid]))?;
    if unused.is_empty() {
        return Ok(None);
    }

    diesel::delete(object_stores::table.filter(object_stores::uuid.eq(store.uuid.to_string())))
        .execute(conn)?;
    Ok(Some(store.secret_uuid))
}

/// Removes the object store of the project of the user, if no file is encrypted with its secret
/// anymore and no upload runs. It is used after a failed upload, which may have created the
/// object store.
///
/// # Arguments
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<Option<Uuid>>` - The secret of the removed object store, which has to be deleted
///   in omamori
pub fn remove_unused_project_key(context: &UserContext) -> QueryResult<Option<Uuid>> {
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| remove_unused_object_store(conn, &context.project_id))
}

/// Lists all files and directories of the object store of a project for its export.
///
/// # Arguments
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<Vec<ObjectEntry>>` - The entries without the running uploads
pub fn list_objects_of_project(project: &str) -> QueryResult<Vec<ObjectEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::objects::dsl::*;

    objects
        .filter(project_id.eq(project))
        .select(ObjectEntry::as_select())
        .load::<ObjectEntry>(&mut *conn)
}

/// Searches a file of the object store by the name of its file on the onsen.
///
/// Users only get the files of their own project, admins get all files.
///
/// # Arguments
/// * `entry_file_uuid` - The `file_uuid` of the file
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<ObjectEntry, enums::DbError>` - The file, or `NotFound`
pub fn find_object_by_file_uuid(
    entry_file_uuid: &Uuid,
    context: &UserContext,
) -> Result<ObjectEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::objects::dsl::*;

    let mut query = objects
        .filter(file_uuid.eq(entry_file_uuid.to_string()))
        .filter(is_directory.eq(false))
        .into_boxed();
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }
    match query
        .select(ObjectEntry::as_select())
        .first::<ObjectEntry>(&mut *conn)
    {
        Ok(entry) => Ok(entry),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Checks if a `file_uuid` is already used by a file or a running upload of any project.
///
/// # Arguments
/// * `entry_file_uuid` - The `file_uuid`
///
/// # Returns
/// * `QueryResult<bool>` - True, if the UUID is used
pub fn is_file_uuid_taken(entry_file_uuid: &Uuid) -> QueryResult<bool> {
    let mut conn = db_handle::DB_CONN.lock();
    let uuid_string = entry_file_uuid.to_string();
    let files = objects::table
        .filter(objects::file_uuid.eq(&uuid_string))
        .select(count_star())
        .first::<i64>(&mut *conn)?;
    let uploads = object_uploads::table
        .filter(object_uploads::uuid.eq(&uuid_string))
        .select(count_star())
        .first::<i64>(&mut *conn)?;
    Ok(files + uploads > 0)
}

/// Entry of a backup, which is imported into the object store.
#[derive(Debug, Clone)]
pub struct ObjectImportEntry {
    /// The entry of the backup, whose secret is already mapped to its restored UUID
    pub object: ObjectExport,
    /// Onsen, where the file was copied to, empty for directories
    pub onsen_address: String,
    /// New name of the copied file on the onsen, the nil-UUID for directories
    pub file_uuid: Uuid,
}

/// Outcome of the import of the object store.
#[derive(Debug, Default)]
pub struct ObjectImportOutcome {
    /// Numbers of the imported, replaced, skipped and pruned entries
    pub result: ObjectImportResult,
    /// Files on the onsens, which are not used anymore and have to be deleted: the old content of
    /// replaced and pruned files and the copies of the skipped files of the backup
    pub unused_files: Vec<(String, Uuid)>,
    /// Secrets, which are not used by any file anymore and have to be deleted in omamori
    pub unused_secrets: Vec<Uuid>,
}

/// Imports the entries of a backup into the object store of a project by their paths.
///
/// Every imported entry gets a new UUID. A directory of the backup is merged with an existing
/// directory of the same path. Without `force` an existing entry with the same path is kept and
/// the entry of the backup, together with its content, is skipped; with `force` it is replaced.
/// With `prune` all entries of the project, which are not part of the backup, are deleted. If the
/// project has no object store yet, the secret of the backup becomes its secret. Everything is
/// done in one transaction.
///
/// # Arguments
/// * `project` - The ID of the project
/// * `entries` - The entries of the backup, the parents before their content
/// * `object_secret` - The secret of the object store of the backup
/// * `force` - Replaces existing entries with the same path
/// * `prune` - Deletes the entries, which are not part of the backup
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<ObjectImportOutcome>` - What was imported and what has to be cleaned up
pub fn import_objects(
    project: &str,
    entries: &[ObjectImportEntry],
    object_secret: Option<Uuid>,
    force: bool,
    prune: bool,
    context: &UserContext,
) -> QueryResult<ObjectImportOutcome> {
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }

    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| {
        let mut outcome = ObjectImportOutcome::default();
        // directories of the backup and the directories of the project, they were imported into
        let mut directories: HashMap<Uuid, Uuid> = HashMap::from([(Uuid::nil(), Uuid::nil())]);
        // entries of the project, which are part of the backup afterwards
        let mut kept: HashSet<Uuid> = HashSet::new();
        let mut removed: Vec<ObjectEntry> = Vec::new();
        let mut secrets: HashSet<Uuid> = HashSet::new();

        for entry in entries {
            let object = &entry.object;
            secrets.extend(object.secret_uuid);
            let skip_copy = |outcome: &mut ObjectImportOutcome| {
                if !object.is_directory {
                    outcome
                        .unused_files
                        .push((entry.onsen_address.clone(), entry.file_uuid));
                }
            };

            // the content of a skipped directory is skipped as well
            let Some(parent) = directories.get(&object.parent_uuid).copied() else {
                outcome.result.skipped += 1;
                skip_copy(&mut outcome);
                continue;
            };
            let existing = find_entry(conn, project, &parent, &object.name)?;

            match existing {
                // directories are merged
                Some(existing) if existing.is_directory && object.is_directory => {
                    if force && existing.is_public != object.is_public {
                        use self::objects::dsl::*;
                        diesel::update(objects.filter(uuid.eq(existing.uuid.to_string())))
                            .set(is_public.eq(object.is_public))
                            .execute(conn)?;
                    }
                    directories.insert(object.uuid, existing.uuid);
                    kept.insert(existing.uuid);
                }
                Some(existing) if !force => {
                    outcome.result.skipped += 1;
                    kept.insert(existing.uuid);
                    skip_copy(&mut outcome);
                }
                Some(existing) => {
                    // the replaced entry is removed together with its content
                    let subtree = collect_subtree(conn, project, existing)?;
                    delete_entries(conn, project, &subtree)?;
                    removed.extend(subtree);
                    let inserted = insert_imported(conn, project, parent, entry, context)?;
                    if object.is_directory {
                        directories.insert(object.uuid, inserted);
                    }
                    kept.insert(inserted);
                    outcome.result.replaced += 1;
                }
                None => {
                    let inserted = insert_imported(conn, project, parent, entry, context)?;
                    if object.is_directory {
                        directories.insert(object.uuid, inserted);
                    }
                    kept.insert(inserted);
                    outcome.result.imported += 1;
                }
            }
        }

        if prune {
            let pruned: Vec<ObjectEntry> = objects::table
                .filter(objects::project_id.eq(project))
                .select(ObjectEntry::as_select())
                .load::<ObjectEntry>(conn)?
                .into_iter()
                .filter(|entry| !kept.contains(&entry.uuid))
                .collect();
            delete_entries(conn, project, &pruned)?;
            outcome.result.pruned = pruned.len() as u64;
            removed.extend(pruned);
        }

        for entry in &removed {
            if let Some(file) = stored_file_of(entry) {
                secrets.extend(file.secret_uuid);
                outcome
                    .unused_files
                    .push((file.onsen_address, file.file_uuid));
            }
        }

        // a project without object store gets the one of the backup
        let store = object_stores::table
            .filter(object_stores::project_id.eq(project))
            .select(ObjectStoreEntry::as_select())
            .first::<ObjectStoreEntry>(conn)
            .optional()?;
        let store_secret = match (store, object_secret) {
            (Some(store), _) => Some(store.secret_uuid),
            (None, Some(secret)) => {
                diesel::insert_into(object_stores::table)
                    .values(ObjectStoreEntry {
                        uuid: Uuid::new_v4(),
                        project_id: project.to_owned(),
                        secret_uuid: secret,
                        created_at: Utc::now(),
                        created_by: context.user_id.clone(),
                        updated_at: Utc::now(),
                        updated_by: context.user_id.clone(),
                    })
                    .execute(conn)?;
                Some(secret)
            }
            (None, None) => None,
        };
        if let Some(secret) = object_secret {
            secrets.insert(secret);
        }

        // the secret of the object store is only released together with it
        let mut unused = unused_secrets(conn, project, secrets)?;
        if let Some(store_secret) = store_secret {
            unused.remove(&store_secret);
        }
        if let Some(secret) = remove_unused_object_store(conn, project)? {
            unused.insert(secret);
        }
        outcome.unused_secrets = unused.into_iter().collect();
        Ok(outcome)
    })
}

/// Deletes entries without any checks.
///
/// # Arguments
/// * `conn` - The locked database-connection within a transaction
/// * `project` - The ID of the project
/// * `entries` - The entries to delete
///
/// # Returns
/// * `QueryResult<()>` - Ok, if all entries are deleted
fn delete_entries(
    conn: &mut DbConnection,
    project: &str,
    entries: &[ObjectEntry],
) -> QueryResult<()> {
    use self::objects::dsl::*;

    let uuids: Vec<String> = entries.iter().map(|entry| entry.uuid.to_string()).collect();
    for chunk in uuids.chunks(MAX_UUIDS_PER_QUERY) {
        diesel::delete(
            objects
                .filter(project_id.eq(project))
                .filter(uuid.eq_any(chunk)),
        )
        .execute(conn)?;
    }
    Ok(())
}

/// Inserts an entry of a backup with a new UUID.
///
/// # Arguments
/// * `conn` - The locked database-connection within a transaction
/// * `project` - The ID of the project
/// * `parent` - The directory of the project, into which the entry is imported
/// * `entry` - The entry of the backup
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<Uuid>` - The UUID of the new entry
fn insert_imported(
    conn: &mut DbConnection,
    project: &str,
    parent: Uuid,
    entry: &ObjectImportEntry,
    context: &UserContext,
) -> QueryResult<Uuid> {
    let object = &entry.object;
    let new_entry = ObjectEntry {
        uuid: Uuid::new_v4(),
        project_id: project.to_owned(),
        parent_uuid: parent,
        name: object.name.clone(),
        is_directory: object.is_directory,
        is_public: object.is_public,
        file_uuid: entry.file_uuid,
        onsen_address: entry.onsen_address.clone(),
        file_size: i64::try_from(object.file_size).unwrap_or(i64::MAX),
        content_type: object.content_type.clone(),
        key_type: object
            .key_type
            .map(|key| key.to_string())
            .unwrap_or_default(),
        secret_uuid: object.secret_uuid.unwrap_or_else(Uuid::nil),
        owner_id: context.user_id.clone(),
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    };
    let uuid = new_entry.uuid;
    diesel::insert_into(objects::table)
        .values(new_entry)
        .execute(conn)?;
    Ok(uuid)
}

/// Counts the files and directories of a whole project.
///
/// # Arguments
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<i64>` - The number of objects of the project
pub fn count_objects_of_project(project: &str) -> QueryResult<i64> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::objects::dsl::*;

    objects
        .filter(project_id.eq(project))
        .select(count_star())
        .first::<i64>(&mut *conn)
}

/// Removes all entries of the object store of a project without any checks, so the tests leave
/// nothing behind.
///
/// # Arguments
/// * `project` - The ID of the project
#[cfg(test)]
pub fn remove_object_store_of_project(project: &str) {
    let mut conn = db_handle::DB_CONN.lock();
    let _ =
        diesel::delete(objects::table.filter(objects::project_id.eq(project))).execute(&mut *conn);
    let _ = diesel::delete(object_uploads::table.filter(object_uploads::project_id.eq(project)))
        .execute(&mut *conn);
    let _ = diesel::delete(object_stores::table.filter(object_stores::project_id.eq(project)))
        .execute(&mut *conn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;
    use serial_test::serial;

    const LIMITS: ObjectLimits = ObjectLimits {
        max_object: 10,
        max_bytes: 1000,
    };

    fn context(project: &str, role: ProjectRole) -> UserContext {
        UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: project.to_string(),
            is_admin: false.to_string(),
            project_role: role.to_string(),
        }
    }

    fn new_project() -> UserContext {
        context(
            &format!("object-test-{}", Uuid::new_v4()),
            ProjectRole::Member,
        )
    }

    fn segments(path: &str) -> Vec<String> {
        crate::core::object_path::parse_path(path).unwrap()
    }

    fn upload(context: &UserContext, size: i64) -> ObjectUploadEntry {
        ObjectUploadEntry {
            uuid: Uuid::new_v4(),
            project_id: context.project_id.clone(),
            file_size: size,
            onsen_address: "http://onsen".to_string(),
            created_at: Utc::now(),
        }
    }

    fn stored_file(file_uuid: Uuid, size: i64) -> StoredFile {
        StoredFile {
            file_uuid,
            onsen_address: "http://onsen".to_string(),
            file_size: size,
            content_type: "text/plain".to_string(),
            key_type: ObjectKeyType::Project,
            secret_uuid: Some(Uuid::new_v4()),
        }
    }

    /// Uploads a file like the endpoint, without the onsen.
    fn add_file(
        context: &UserContext,
        path: &str,
        size: i64,
        overwrite: bool,
    ) -> Result<(ObjectEntry, Option<StoredFile>), ObjectDbError> {
        let upload = upload(context, size);
        let file_uuid = upload.uuid;
        add_upload(upload, &LIMITS, context)?;
        let result = finish_upload(
            &segments(path),
            overwrite,
            &stored_file(file_uuid, size),
            &LIMITS,
            context,
        );
        let _ = remove_upload(&file_uuid);
        result
    }

    #[test]
    #[serial]
    fn test_directories_and_files() {
        let context = new_project();

        let directory = create_directories(&segments("/a/b"), &LIMITS, &context).unwrap();
        assert_eq!(directory.name, "b");
        // an existing directory is returned again
        let again = create_directories(&segments("/a/b"), &LIMITS, &context).unwrap();
        assert_eq!(again.uuid, directory.uuid);

        let (file, replaced) = add_file(&context, "/a/b/file", 10, false).unwrap();
        assert!(replaced.is_none());
        assert_eq!(file.parent_uuid, directory.uuid);
        assert_eq!(file.key_type, "PROJECT");
        let found = get_object_by_path(&segments("/a/b/file"), &context).unwrap();
        assert_eq!(found.map(|f| f.uuid), Some(file.uuid));
        assert!(
            get_object_by_path(&segments("/a/b/file/x"), &context)
                .unwrap()
                .is_none()
        );
        assert!(
            get_object_by_path(&segments("/A"), &context)
                .unwrap()
                .is_none()
        );

        // directories first, then sorted by name
        add_file(&context, "/a/0", 1, false).unwrap();
        create_directories(&segments("/a/z"), &LIMITS, &context).unwrap();
        let root_dir = get_object_by_path(&segments("/a"), &context)
            .unwrap()
            .unwrap();
        let names: Vec<String> = list_entries(&root_dir.uuid, &context)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["b", "z", "0"]);

        // other projects don't see the entries
        let other = new_project();
        assert!(
            get_object_by_path(&segments("/a"), &other)
                .unwrap()
                .is_none()
        );
        assert!(list_entries(&Uuid::nil(), &other).unwrap().is_empty());
        assert_eq!(count_objects_of_project(&context.project_id).unwrap(), 5);

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_conflicts_and_overwrite() {
        let context = new_project();
        let (file, _) = add_file(&context, "/dir/file", 10, false).unwrap();

        assert!(matches!(
            add_file(&context, "/dir/file", 10, false),
            Err(ObjectDbError::Conflict(_))
        ));
        assert!(matches!(
            add_file(&context, "/dir", 10, true),
            Err(ObjectDbError::Conflict(_))
        ));
        assert!(matches!(
            add_file(&context, "/dir/file/x", 10, true),
            Err(ObjectDbError::Conflict(_))
        ));
        assert!(matches!(
            create_directories(&segments("/dir/file"), &LIMITS, &context),
            Err(ObjectDbError::Conflict(_))
        ));

        // the replaced file keeps its UUID and returns the old content
        let (replaced, old) = add_file(&context, "/dir/file", 20, true).unwrap();
        assert_eq!(replaced.uuid, file.uuid);
        assert_eq!(replaced.file_size, 20);
        assert_ne!(replaced.file_uuid, file.file_uuid);
        assert_eq!(old.map(|o| o.file_uuid), Some(file.file_uuid));

        // nothing of the rejected uploads stays behind
        let usage = get_usage(&context.project_id).unwrap();
        assert_eq!(usage.number_of_objects, 2);
        assert_eq!(usage.used_bytes, 20);

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_quota() {
        let context = new_project();

        // the running uploads count to the quota
        let first = upload(&context, 600);
        add_upload(first.clone(), &LIMITS, &context).unwrap();
        assert!(matches!(
            add_upload(upload(&context, 401), &LIMITS, &context),
            Err(ObjectDbError::QuotaExceeded(_))
        ));
        remove_upload(&first.uuid).unwrap();
        add_upload(upload(&context, 1000), &LIMITS, &context).unwrap();
        remove_object_store_of_project(&context.project_id);

        // new parent-directories count as well
        create_directories(&segments("/1/2/3/4/5/6/7/8"), &LIMITS, &context).unwrap();
        assert!(matches!(
            create_directories(&segments("/a/b/c"), &LIMITS, &context),
            Err(ObjectDbError::QuotaExceeded(_))
        ));
        // the new parent and the file fit exactly into the quota
        add_file(&context, "/x/file", 1, false).unwrap();
        assert!(matches!(
            add_file(&context, "/1/other", 1, false),
            Err(ObjectDbError::QuotaExceeded(_))
        ));
        assert_eq!(
            get_usage(&context.project_id).unwrap().number_of_objects,
            10
        );

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_stale_uploads() {
        let context = new_project();
        let mut old = upload(&context, 1);
        old.created_at = Utc::now() - chrono::TimeDelta::hours(25);
        add_upload(old.clone(), &LIMITS, &context).unwrap();
        add_upload(upload(&context, 1), &LIMITS, &context).unwrap();

        let stale = list_stale_uploads(
            &context.project_id,
            Utc::now() - chrono::TimeDelta::hours(24),
        )
        .unwrap();
        assert_eq!(stale, [old]);

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_object_store_is_added_once() {
        let context = new_project();
        let entry = |secret: Uuid| ObjectStoreEntry {
            uuid: Uuid::new_v4(),
            project_id: context.project_id.clone(),
            secret_uuid: secret,
            created_at: Utc::now(),
            created_by: "test-user".to_string(),
            updated_at: Utc::now(),
            updated_by: "test-user".to_string(),
        };
        assert!(get_object_store(&context.project_id).unwrap().is_none());

        let first = add_object_store(entry(Uuid::new_v4()), &context).unwrap();
        // the second request gets the stored object store
        let second = add_object_store(entry(Uuid::new_v4()), &context).unwrap();
        assert_eq!(second, first);
        assert_eq!(get_object_store(&context.project_id).unwrap(), Some(first));

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_observers_are_read_only() {
        let member = new_project();
        let observer = context(&member.project_id, ProjectRole::Observer);

        assert!(matches!(
            create_directories(&segments("/dir"), &LIMITS, &observer),
            Err(ObjectDbError::Db(_))
        ));
        assert!(matches!(
            add_upload(upload(&observer, 1), &LIMITS, &observer),
            Err(ObjectDbError::Db(_))
        ));
        assert_eq!(get_usage(&member.project_id).unwrap().number_of_objects, 0);
    }

    /// Names of the entries of a subtree
    fn names(subtree: &[ObjectEntry]) -> Vec<&str> {
        subtree.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    #[serial]
    fn test_move_object() {
        let context = new_project();
        create_directories(&segments("/a/b/c"), &LIMITS, &context).unwrap();
        create_directories(&segments("/other"), &LIMITS, &context).unwrap();
        let (file, _) = add_file(&context, "/a/file", 1, false).unwrap();

        // move and rename in one step, the UUID stays the same
        let moved =
            move_object(&segments("/a/file"), &segments("/other/renamed"), &context).unwrap();
        assert_eq!(moved.uuid, file.uuid);
        assert_eq!(moved.name, "renamed");
        assert!(
            get_object_by_path(&segments("/a/file"), &context)
                .unwrap()
                .is_none()
        );

        // rename in place, the names are case-sensitive
        move_object(
            &segments("/other/renamed"),
            &segments("/other/Renamed"),
            &context,
        )
        .unwrap();

        // a directory moves with its content, also into the root
        move_object(&segments("/a/b"), &segments("/b"), &context).unwrap();
        assert!(
            get_object_by_path(&segments("/b/c"), &context)
                .unwrap()
                .is_some()
        );

        for (source, target) in [
            // into itself or its own subtree
            ("/b", "/b/c/b"),
            ("/b", "/b/x"),
            // the target exists
            ("/b", "/other"),
            ("/b", "/b"),
            // the parent of the target is a file
            ("/b", "/other/Renamed/b"),
        ] {
            assert!(
                matches!(
                    move_object(&segments(source), &segments(target), &context),
                    Err(ObjectDbError::Conflict(_))
                ),
                "{source} -> {target}"
            );
        }
        for (source, target) in [("/missing", "/x"), ("/b", "/missing/b")] {
            assert!(
                matches!(
                    move_object(&segments(source), &segments(target), &context),
                    Err(ObjectDbError::NotFound(_))
                ),
                "{source} -> {target}"
            );
        }

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_delete_subtree() {
        let context = new_project();
        add_file(&context, "/a/b/file", 1, false).unwrap();
        add_file(&context, "/a/other", 1, false).unwrap();
        add_file(&context, "/keep", 1, false).unwrap();

        let subtree = get_subtree(&segments("/a"), &context).unwrap();
        assert_eq!(names(&subtree)[0], "a");
        let mut sorted = names(&subtree);
        sorted.sort();
        assert_eq!(sorted, ["a", "b", "file", "other"]);
        assert!(matches!(
            get_subtree(&segments("/missing"), &context),
            Err(ObjectDbError::NotFound(_))
        ));

        // an entry, which was added in the meantime, stops the delete
        add_file(&context, "/a/b/new", 1, false).unwrap();
        assert!(matches!(
            delete_subtree(&subtree, &context),
            Err(ObjectDbError::Conflict(_))
        ));

        let subtree = get_subtree(&segments("/a"), &context).unwrap();
        delete_subtree(&subtree, &context).unwrap();
        assert!(
            get_object_by_path(&segments("/a"), &context)
                .unwrap()
                .is_none()
        );
        assert_eq!(count_objects_of_project(&context.project_id).unwrap(), 1);

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_unused_secrets_are_returned() {
        let context = new_project();
        let project_secret = Uuid::new_v4();
        add_object_store(
            ObjectStoreEntry {
                uuid: Uuid::new_v4(),
                project_id: context.project_id.clone(),
                secret_uuid: project_secret,
                created_at: Utc::now(),
                created_by: "test-user".to_string(),
                updated_at: Utc::now(),
                updated_by: "test-user".to_string(),
            },
            &context,
        )
        .unwrap();

        // two files with the secret of the project and one with a restored secret
        let add = |path: &str, secret: Uuid| {
            let upload = upload(&context, 1);
            let mut file = stored_file(upload.uuid, 1);
            file.secret_uuid = Some(secret);
            add_upload(upload, &LIMITS, &context).unwrap();
            finish_upload(&segments(path), false, &file, &LIMITS, &context).unwrap();
        };
        let restored_secret = Uuid::new_v4();
        add("/first", project_secret);
        add("/second", project_secret);
        add("/restored", restored_secret);

        let delete = |path: &str| {
            let subtree = get_subtree(&segments(path), &context).unwrap();
            delete_subtree(&subtree, &context).unwrap()
        };
        assert!(delete("/first").is_empty());
        assert_eq!(delete("/restored"), [restored_secret]);

        // the object store is kept, while an upload runs, which could use its secret
        let running = upload(&context, 1);
        add_upload(running.clone(), &LIMITS, &context).unwrap();
        assert!(delete("/second").is_empty());
        assert!(get_object_store(&context.project_id).unwrap().is_some());

        // afterwards it is removed, like after a failed upload
        remove_upload(&running.uuid).unwrap();
        assert_eq!(
            remove_unused_project_key(&context).unwrap(),
            Some(project_secret)
        );
        assert!(get_object_store(&context.project_id).unwrap().is_none());
        assert_eq!(remove_unused_project_key(&context).unwrap(), None);

        remove_object_store_of_project(&context.project_id);
    }

    #[test]
    #[serial]
    fn test_public_access() {
        let context = new_project();
        let project = context.project_id.clone();
        let (file, _) = add_file(&context, "/pub/sub/file", 1, false).unwrap();
        add_file(&context, "/private", 1, false).unwrap();

        assert!(
            get_public_entry(&project, &segments("/pub/sub/file"))
                .unwrap()
                .is_none()
        );
        assert!(!is_public_target(&segments("/pub/sub/new"), &context).unwrap());

        let directory = set_public(&segments("/pub"), true, &context).unwrap();
        assert!(directory.is_public);
        assert!(
            get_public_entry(&project, &segments("/pub/sub/file"))
                .unwrap()
                .is_some()
        );
        assert!(
            get_public_entry(&project, &segments("/private"))
                .unwrap()
                .is_none()
        );
        assert!(
            get_public_entry("other", &segments("/pub"))
                .unwrap()
                .is_none()
        );
        assert!(is_public_target(&segments("/pub/sub/new"), &context).unwrap());
        assert!(is_public_target(&segments("/pub/new/deeper"), &context).unwrap());
        assert!(!is_public_target(&segments("/private/x"), &context).unwrap());
        assert!(is_in_public_directory(&file, &context).unwrap());

        // the file in the public directory has the wrong key
        let wrong = files_with_wrong_key(&directory.uuid, &context).unwrap();
        assert_eq!(wrong.len(), 1);
        assert_eq!(wrong[0].0.uuid, file.uuid);
        assert_eq!(wrong[0].1, ObjectKeyType::Public);

        // an upload with the wrong key for its directory is rejected
        assert!(matches!(
            add_file(&context, "/pub/new", 1, false),
            Err(ObjectDbError::Conflict(_))
        ));

        // the switch only applies to the expected old content
        let mut new_file = stored_file(Uuid::new_v4(), 1);
        new_file.key_type = ObjectKeyType::Public;
        new_file.secret_uuid = None;
        assert!(matches!(
            switch_file(&file.uuid, &Uuid::new_v4(), &new_file, &context),
            Err(ObjectDbError::Conflict(_))
        ));
        switch_file(&file.uuid, &file.file_uuid, &new_file, &context).unwrap();
        assert!(
            files_with_wrong_key(&directory.uuid, &context)
                .unwrap()
                .is_empty()
        );
        let switched = get_object_by_path(&segments("/pub/sub/file"), &context)
            .unwrap()
            .unwrap();
        assert_eq!(switched.file_uuid, new_file.file_uuid);
        assert_eq!(switched.secret_uuid, Uuid::nil());

        // after the revoke it has the wrong key again
        set_public(&segments("/pub"), false, &context).unwrap();
        let wrong = files_with_wrong_key(&directory.uuid, &context).unwrap();
        assert_eq!(wrong[0].1, ObjectKeyType::Project);

        remove_object_store_of_project(&context.project_id);
    }
}
