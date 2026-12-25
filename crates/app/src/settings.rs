//! What a person chose, kept between runs in one small file.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn name(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// AI may join windows that a person opened.
    pub ai_may_join: bool,
}

impl Settings {
    /// The saved settings, or the usual ones if there are none or they can't be read.
    pub fn load(file: &Path) -> Self {
        match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log::warn!("The settings in {} can't be read, so the usual ones are used: {e}", file.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let write = || {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Written beside it first, so a crash can't leave half a file.
            let new = file.with_extension("new");
            std::fs::write(&new, text)?;
            std::fs::rename(&new, file)
        };
        write().map_err(|e| format!("The settings couldn't be saved in {}: {e}", file.display()))
    }
}

/// The folder for the app's own files. `MIMAMSA_HOME` puts it elsewhere.
pub fn home() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("MIMAMSA_HOME") {
        return dir;
    }
    let user = || var("HOME").unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        user().join("Library/Application Support/Mimamsa")
    } else if cfg!(windows) {
        var("APPDATA").unwrap_or_else(std::env::temp_dir).join("Mimamsa")
    } else {
        var("XDG_CONFIG_HOME").unwrap_or_else(|| user().join(".config")).join("mimamsa")
    }
}

pub fn file() -> PathBuf {
    home().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_saved_and_a_broken_file_does_no_harm() {
        let dir = std::env::temp_dir().join(format!("mimamsa-settings-{}", std::process::id()));
        let file = dir.join("deep/settings.json");
        assert_eq!(Settings::load(&file), Settings::default(), "none saved yet");
        let mine = Settings { theme: Theme::Dark, ai_may_join: true };
        mine.save(&file).unwrap();
        assert_eq!(Settings::load(&file), mine);
        std::fs::write(&file, r#"{"theme":"light","from_a_later_version":1}"#).unwrap();
        assert_eq!(Settings::load(&file), Settings { theme: Theme::Light, ai_may_join: false });
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
