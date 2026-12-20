use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use formatune_core::PlaybackConfig;
use serde::{Deserialize, Serialize};

use crate::theme::ThemePreset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLanguage {
    Ja,
    En,
}

impl Default for UiLanguage {
    fn default() -> Self {
        Self::Ja
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspacePreset {
    Standard,
    Visualizer,
    Compact,
}

impl Default for WorkspacePreset {
    fn default() -> Self {
        Self::Standard
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: UiLanguage,
    pub theme: ThemePreset,
    pub workspace: WorkspacePreset,
    pub master_volume: f32,
    pub last_folder: Option<PathBuf>,
    pub soundfont_path: Option<PathBuf>,
    pub psf_bios_path: Option<PathBuf>,
    pub playback: PlaybackConfig,
    pub scope_columns: usize,
    pub piano_min_midi: u8,
    pub piano_max_midi: u8,
    pub single_click_play: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: UiLanguage::Ja,
            theme: ThemePreset::FormatuneDark,
            workspace: WorkspacePreset::Standard,
            master_volume: 0.9,
            last_folder: None,
            soundfont_path: None,
            psf_bios_path: None,
            playback: PlaybackConfig::default(),
            scope_columns: 2,
            piano_min_midi: 24, // C1
            piano_max_midi: 96, // C7
            single_click_play: false,
        }
    }
}

impl AppConfig {
    fn config_path() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("com", "formatune", "Formatune")?;
        Some(dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
