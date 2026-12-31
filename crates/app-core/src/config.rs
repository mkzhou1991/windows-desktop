//! Persistent configuration for the desktop shell (`shell.json`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::ShellResult;

pub const APP_DIR_NAME: &str = "windows-desktop";
pub const CONFIG_FILE_NAME: &str = "shell.json";
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Built-in wallpaper palettes shared by the desktop layer and Launchpad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Wallpaper {
    /// Warm sunset over deep blue (default).
    #[default]
    Sonoma,
    /// Violet and pink dusk.
    Monterey,
    /// Cool blue and teal night.
    BigSur,
}

impl Wallpaper {
    pub const ALL: [Wallpaper; 3] = [Wallpaper::Sonoma, Wallpaper::Monterey, Wallpaper::BigSur];

    pub fn label(self) -> &'static str {
        match self {
            Wallpaper::Sonoma => "索诺玛",
            Wallpaper::Monterey => "蒙特雷",
            Wallpaper::BigSur => "大苏尔",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Wallpaper::Sonoma => "暖橙日落",
            Wallpaper::Monterey => "紫粉暮色",
            Wallpaper::BigSur => "深海蓝调",
        }
    }

    pub fn id(self) -> i32 {
        match self {
            Wallpaper::Sonoma => 0,
            Wallpaper::Monterey => 1,
            Wallpaper::BigSur => 2,
        }
    }

    pub fn from_id(id: i32) -> Wallpaper {
        match id {
            1 => Wallpaper::Monterey,
            2 => Wallpaper::BigSur,
            _ => Wallpaper::Sonoma,
        }
    }
}

/// User-visible shell preferences. Unknown fields are ignored for forward
/// compatibility; missing fields fall back to defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    pub schema_version: u32,
    pub autostart: bool,
    pub hide_taskbar: bool,
    pub show_desktop_icons: bool,
    pub wallpaper: Wallpaper,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            autostart: false,
            hide_taskbar: true,
            show_desktop_icons: true,
            wallpaper: Wallpaper::Sonoma,
        }
    }
}

impl ShellConfig {
    /// Default configuration file location:
    /// `%APPDATA%\windows-desktop\shell.json`.
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join(APP_DIR_NAME).join(CONFIG_FILE_NAME)
    }

    /// Load configuration from `path`. A missing file returns defaults; an
    /// unreadable or malformed file falls back to defaults with a warning so
    /// that a corrupt config can never prevent the shell from starting.
    pub fn load(path: &Path) -> ShellConfig {
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<ShellConfig>(&text) {
                Ok(mut config) => {
                    config.schema_version = CURRENT_SCHEMA_VERSION;
                    config
                }
                Err(err) => {
                    tracing::warn!(%err, path = %path.display(), "invalid shell config; using defaults");
                    ShellConfig::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => ShellConfig::default(),
            Err(err) => {
                tracing::warn!(%err, path = %path.display(), "cannot read shell config; using defaults");
                ShellConfig::default()
            }
        }
    }

    /// Atomically save configuration: write to a sibling temp file, then
    /// rename over the destination.
    pub fn save(&self, path: &Path) -> ShellResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_desktop_shell_defaults() {
        let config = ShellConfig::default();
        assert_eq!(config.schema_version, 1);
        assert!(config.hide_taskbar);
        assert!(config.show_desktop_icons);
        assert!(!config.autostart);
        assert_eq!(config.wallpaper, Wallpaper::Sonoma);
    }

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let config = ShellConfig::load(&dir.path().join("missing.json"));
        assert_eq!(config, ShellConfig::default());
    }

    #[test]
    fn malformed_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shell.json");
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(ShellConfig::load(&path), ShellConfig::default());
    }

    #[test]
    fn partial_json_uses_field_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shell.json");
        fs::write(&path, r#"{"wallpaper":"monterey","hide_taskbar":false}"#).unwrap();
        let config = ShellConfig::load(&path);
        assert_eq!(config.wallpaper, Wallpaper::Monterey);
        assert!(!config.hide_taskbar);
        assert!(config.show_desktop_icons);
        assert_eq!(config.schema_version, 1);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("shell.json");
        let config = ShellConfig {
            autostart: true,
            hide_taskbar: false,
            show_desktop_icons: false,
            wallpaper: Wallpaper::BigSur,
            ..ShellConfig::default()
        };
        config.save(&path).unwrap();
        assert_eq!(ShellConfig::load(&path), config);
    }

    #[test]
    fn wallpaper_ids_roundtrip() {
        for wallpaper in Wallpaper::ALL {
            assert_eq!(Wallpaper::from_id(wallpaper.id()), wallpaper);
        }
    }
}
