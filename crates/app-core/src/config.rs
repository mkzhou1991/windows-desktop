use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::hash::HashAlgorithm;

pub const APP_DIR_NAME: &str = "windows-desktop";
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn from_code(code: i32) -> Self {
        match code {
            1 => ThemeMode::Light,
            2 => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }

    pub fn code(self) -> i32 {
        match self {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        }
    }
}

/// Persisted application configuration. All fields have defaults so that adding
/// a field in a later version never breaks an existing config file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub theme: ThemeMode,
    pub close_to_tray: bool,
    pub autostart: bool,
    pub reduce_transparency: bool,
    pub sidebar_collapsed: bool,
    pub hash_algorithm: HashAlgorithm,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            theme: ThemeMode::System,
            close_to_tray: false,
            autostart: false,
            reduce_transparency: false,
            sidebar_collapsed: false,
            hash_algorithm: HashAlgorithm::Sha256,
        }
    }
}

impl AppConfig {
    /// Migrate older config layouts to the current schema.
    pub fn migrate(mut self) -> Self {
        if self.schema_version == 0 {
            self.schema_version = 1;
        }
        self
    }

    /// Default per-user config directory (`%APPDATA%\windows-desktop`).
    pub fn default_dir() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join(APP_DIR_NAME)
    }

    pub fn default_path() -> PathBuf {
        Self::default_dir().join("config.json")
    }

    /// Load configuration from the default location.
    pub fn load() -> AppResult<Self> {
        Self::load_from(&Self::default_path())
    }

    /// Load configuration from `path`.
    ///
    /// A missing file yields the default config. A corrupt file is backed up
    /// (`.bak`) and replaced by defaults rather than crashing the app.
    pub fn load_from(path: &Path) -> AppResult<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<AppConfig>(&text) {
                Ok(config) => Ok(config.migrate()),
                Err(err) => {
                    tracing::warn!(%err, path = %path.display(), "config file is corrupt, falling back to defaults");
                    let backup = path.with_extension("json.bak");
                    if let Err(io_err) = std::fs::copy(path, &backup) {
                        tracing::warn!(%io_err, "failed to back up corrupt config");
                    }
                    Ok(AppConfig::default())
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
            Err(err) => Err(AppError::Io(err)),
        }
    }

    /// Save configuration atomically (write temp file, then rename).
    pub fn save(&self) -> AppResult<()> {
        self.save_to(&Self::default_path())
    }

    pub fn save_to(&self, path: &Path) -> AppResult<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let mut tmp_name = path.as_os_str().to_os_string();
        tmp_name.push(".tmp");
        let tmp_path = PathBuf::from(tmp_name);
        std::fs::write(&tmp_path, json)?;
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            // On some Windows setups rename over an existing file can fail;
            // fall back to a direct write so settings are not lost.
            tracing::warn!(%err, "atomic rename failed, writing config directly");
            let _ = std::fs::remove_file(&tmp_path);
            std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        }
        Ok(())
    }
}

/// Millisecond timestamp helper used in file names / diagnostics.
pub fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nope.json");
        let cfg = AppConfig::load_from(&path).unwrap();
        assert_eq!(cfg, AppConfig::default());
    }

    #[test]
    fn roundtrip_preserves_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.json");
        let cfg = AppConfig {
            theme: ThemeMode::Dark,
            close_to_tray: true,
            hash_algorithm: HashAlgorithm::Md5,
            sidebar_collapsed: true,
            ..AppConfig::default()
        };
        cfg.save_to(&path).unwrap();
        let loaded = AppConfig::load_from(&path).unwrap();
        assert_eq!(loaded, cfg);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn corrupt_file_falls_back_and_backs_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{ not valid json").unwrap();
        let cfg = AppConfig::load_from(&path).unwrap();
        assert_eq!(cfg, AppConfig::default());
        assert!(path.with_extension("json.bak").exists());
    }

    #[test]
    fn old_schema_is_migrated() {
        let cfg = AppConfig {
            schema_version: 0,
            ..AppConfig::default()
        }
        .migrate();
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn partial_json_uses_field_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, r#"{"theme":"dark","close_to_tray":true}"#).unwrap();
        let cfg = AppConfig::load_from(&path).unwrap();
        assert_eq!(cfg.theme, ThemeMode::Dark);
        assert!(cfg.close_to_tray);
        assert_eq!(cfg.hash_algorithm, HashAlgorithm::Sha256);
        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
    }
}
