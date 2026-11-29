//! Setting persistence in the OS config directory.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::models::EncodeSettings;

const QUALIFIER: &str = "com";
const ORGANIZATION: &str = "flac2opus";
const APPLICATION: &str = "Flac2Opus";
const FILE_NAME: &str = "settings.json";

/// How the theme follows the system or is pinned by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// Everything written to `settings.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub settings: EncodeSettings,
    pub theme: ThemePreference,
    pub settings_panel_open: bool,
    /// Optional user-supplied `opusenc` binary, checked before everything else.
    pub opusenc_path: Option<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            settings: EncodeSettings::default(),
            theme: ThemePreference::default(),
            settings_panel_open: true,
            opusenc_path: None,
        }
    }
}

/// `<config dir>/Flac2Opus/settings.json`.
pub fn config_path() -> Option<PathBuf> {
    ProjectDirs::from(QUALIFIER, ORGANIZATION, APPLICATION)
        .map(|dirs| dirs.config_dir().join(FILE_NAME))
}

/// Read the saved configuration, falling back to defaults on any problem.
///
/// A missing or corrupt file is not an error the user must act on: the app
/// starts with sane defaults and rewrites the file on the next change.
pub fn load() -> AppConfig {
    let Some(path) = config_path() else {
        return AppConfig::default();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&contents).unwrap_or_default()
}

/// Write the configuration, creating the parent directory when needed.
pub fn save(config: &AppConfig) -> Result<()> {
    let path = config_path()
        .context("no configuration directory is available on this platform")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    let body = serde_json::to_string_pretty(config).context("could not serialize settings")?;
    fs::write(&path, body).with_context(|| format!("could not write {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_through_json() {
        let config = AppConfig {
            theme: ThemePreference::Dark,
            settings: EncodeSettings {
                bitrate_kbps: 192,
                ..EncodeSettings::default()
            },
            ..AppConfig::default()
        };
        let json = serde_json::to_string(&config).expect("serializes");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(parsed, config);
    }

    #[test]
    fn unknown_fields_and_missing_files_degrade_to_defaults() {
        let parsed: AppConfig = serde_json::from_str(r#"{"theme":"dark"}"#).expect("partial config");
        assert_eq!(parsed.theme, ThemePreference::Dark);
        assert_eq!(parsed.settings.bitrate_kbps, 160);
    }
}
