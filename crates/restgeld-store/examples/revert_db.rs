//! Takes a restgeld database back to an earlier schema version with the migrations' `.down.sql`
//! (`Store::revert`). For a development database before its branch's migration changes
//! (AGENTS.md: one migration per branch), or to open a database with an older release. Close
//! restgeld first. A copy of the database as it was is kept next to it.
//!
//! `cargo run -p restgeld-store --example revert_db -- [<data-dir>] <version>`
//!
//! `<version>` is the number of migrations to keep: 1 is the schema of 0.1.0. Without
//! `<data-dir>` it takes the app's own database (`RESTGELD_DATA_DIR`, else the platform's data
//! directory). Asks for the password of an encrypted database without showing it.

use std::{path::PathBuf, process::ExitCode};

use restgeld_store::{
    DbState, Passphrase, Store,
    paths::{DATA_DIR_ENV, resolve_data_dir},
};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, version) = match args.as_slice() {
        [dir, version] => (PathBuf::from(dir), version),
        // Without a directory: the app's own database, where the app looks for it.
        [version] => {
            let Some(dir) = resolve_data_dir(None, std::env::var_os(DATA_DIR_ENV)) else {
                eprintln!("revert_db: no home directory for the default data directory; give <data-dir>");
                return ExitCode::FAILURE;
            };
            (dir, version)
        }
        _ => {
            eprintln!("usage: revert_db [<data-dir>] <version>");
            return ExitCode::FAILURE;
        }
    };
    let Ok(target) = version.parse::<usize>() else {
        eprintln!("revert_db: the version must be a number, not {version:?}");
        return ExitCode::FAILURE;
    };
    let key = match Store::probe(&dir) {
        Ok(DbState::NoDatabase) => {
            eprintln!("revert_db: no restgeld database in {}", dir.display());
            return ExitCode::FAILURE;
        }
        Ok(DbState::Plain) => None,
        Ok(DbState::Encrypted) => match rpassword::prompt_password("database password (not shown): ") {
            Ok(pass) => Some(Passphrase::new(pass)),
            Err(e) => {
                eprintln!("revert_db: cannot read the password: {e}");
                return ExitCode::FAILURE;
            }
        },
        Err(e) => {
            eprintln!("revert_db: {e}");
            return ExitCode::FAILURE;
        }
    };
    match Store::revert(&dir, key.as_ref(), target) {
        Ok(done) => {
            println!("reverted {} from schema version {} to {target}", dir.display(), done.from);
            println!("the database as it was: {}", done.backup.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("revert_db: {e}");
            ExitCode::FAILURE
        }
    }
}
