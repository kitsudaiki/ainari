// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use std::process;
use std::sync::{Arc, Mutex};

use crate::config;

/// All migrations of the database of the service, which are embedded into the binary at
/// compile-time from the `migrations`-directory of the crate.
pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!();

lazy_static::lazy_static! {
    pub static ref DB_CONN: Arc<Mutex<SqliteConnection>> = Arc::new(Mutex::new(establish_connection()));
}

/// Opens the connection to the sqlite-database of the service and applies all pending
/// migrations to it.
///
/// This is called once to fill the `DB_CONN`-singleton, which is shared by all tables.
///
/// # Returns
///
/// The open connection.
///
/// The process is ended, if the database-file can not be opened or the migrations can not be
/// applied, because the service can not work without its database.
pub fn establish_connection() -> SqliteConnection {
    let file_path = config::CONFIG.database.file_path.clone();
    //let database_url = ":memory:".to_string();
    let mut conn = SqliteConnection::establish(&file_path).unwrap_or_else(|e| {
        log::error!("Error connecting to database: {e}");
        process::exit(1);
    });
    if let Err(e) = conn.run_pending_migrations(MIGRATIONS) {
        log::error!("Error applying the migrations to the database: {e}");
        process::exit(1);
    }
    conn
}
