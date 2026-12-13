//! Where restgeld keeps its database and settings (app-shell: Data location).

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Environment variable that overrides the data directory.
pub const DATA_DIR_ENV: &str = "RESTGELD_DATA_DIR";
/// File name of the database inside the data directory.
pub const DB_FILE: &str = "restgeld.sqlite";
/// File name of the settings inside the config directory.
pub const SETTINGS_FILE: &str = "settings.toml";

fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "restgeld")
}

/// Resolves the data directory: `--data-dir` wins over `RESTGELD_DATA_DIR`,
/// which wins over the platform default (`$XDG_DATA_HOME/restgeld` on Linux).
pub fn resolve_data_dir(cli: Option<&Path>, env: Option<OsString>) -> Option<PathBuf> {
    if let Some(dir) = cli {
        return Some(dir.to_path_buf());
    }
    if let Some(dir) = env.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    project_dirs().map(|d| d.data_dir().to_path_buf())
}

/// The platform config directory (`$XDG_CONFIG_HOME/restgeld` on Linux).
pub fn default_config_dir() -> Option<PathBuf> {
    project_dirs().map(|d| d.config_dir().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_wins_over_env() {
        let dir = resolve_data_dir(Some(Path::new("/tmp/rg-cli")), Some("/tmp/rg-env".into()));
        assert_eq!(dir, Some(PathBuf::from("/tmp/rg-cli")));
    }

    #[test]
    fn env_wins_over_default() {
        let dir = resolve_data_dir(None, Some("/tmp/rg-env".into()));
        assert_eq!(dir, Some(PathBuf::from("/tmp/rg-env")));
    }

    #[test]
    fn empty_env_is_ignored() {
        let dir = resolve_data_dir(None, Some(OsString::new()));
        assert_ne!(dir, Some(PathBuf::new()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn default_ends_in_restgeld() {
        let dir = resolve_data_dir(None, None).expect("home directory available in tests");
        assert!(dir.ends_with("restgeld"), "{}", dir.display());
    }
}
