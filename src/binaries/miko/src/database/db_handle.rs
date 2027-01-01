// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use diesel_migrations::{EmbeddedMigrations, embed_migrations};
use std::process;

use ainari_common::config::DatabaseConfig;
use ainari_common::database::{DbHandle, DbMigrations};

use crate::config;

/// All migrations of the sqlite-database of the service, which are embedded into the binary at
/// compile-time from the `migrations/sqlite`-directory of the crate.
const SQLITE_MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/sqlite");

/// All migrations of the mysql-database of the service, which are embedded into the binary at
/// compile-time from the `migrations/mysql`-directory of the crate.
const MYSQL_MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations/mysql");

lazy_static::lazy_static! {
    pub static ref DB_CONN: DbHandle = establish_connection();
}

/// Opens the connection to the database, which is selected by the `database_type` of the config,
/// and applies all pending migrations to it.
///
/// This is called once to fill the `DB_CONN`-singleton, which is shared by all tables.
///
/// # Returns
///
/// The handle of the open connection.
///
/// The process is ended, if the config of the database is incomplete, the database can not be
/// opened or the migrations can not be applied, because the service can not work without its
/// database.
fn establish_connection() -> DbHandle {
    let migrations = DbMigrations {
        sqlite: &SQLITE_MIGRATIONS,
        mysql: &MYSQL_MIGRATIONS,
    };

    DatabaseConfig::select(
        config::CONFIG.database_type,
        &config::CONFIG.sqlite,
        &config::CONFIG.mysql,
    )
    .and_then(|database_config| DbHandle::new(database_config, migrations))
    .unwrap_or_else(|e| {
        log::error!("Failed to open the database: {e}");
        process::exit(1);
    })
}
