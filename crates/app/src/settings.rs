//! What a person chose, kept between runs in one small file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

/// What the strip on the left can show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// All projects.
    #[default]
    Projects,
    /// The data of the open project, and its variables.
    Data,
    /// The models of the open project, and the variables to build them with.
    Models,
    /// What was calculated in the open project, and the parts of the results in front.
    Results,
}

/// A sidebar as the person left it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Side {
    pub open: bool,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// AI may join windows that a person opened.
    pub ai_may_join: bool,
    /// The folder for projects, if it isn't the usual one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projects: Option<PathBuf>,
    /// The project that was open last. A new window opens it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_project: Option<PathBuf>,
    pub view: View,
    /// How many decimals results are shown with.
    pub decimals: u8,
    pub left: Side,
    pub right: Side,
    /// Which parts of the sidebars and pop-up windows were folded up or open.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub folds: BTreeMap<String, bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            ai_may_join: false,
            projects: None,
            last_project: None,
            view: View::default(),
            decimals: 3,
            left: Side { open: true, width: 220.0 },
            right: Side { open: true, width: 270.0 },
            folds: BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Takes over what counts for all windows. Each has its own sidebars and project.
    pub fn follow(&mut self, theirs: Self) -> bool {
        let same = (self.theme, self.ai_may_join, &self.projects) == (theirs.theme, theirs.ai_may_join, &theirs.projects);
        (self.theme, self.ai_may_join, self.projects) = (theirs.theme, theirs.ai_may_join, theirs.projects);
        !same
    }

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

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn user() -> PathBuf {
    var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_else(std::env::temp_dir)
}

/// A path as people write it, in which `~` is their own folder.
pub fn expanded(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => user(),
        Some(rest) if rest.starts_with(['/', std::path::MAIN_SEPARATOR]) => user().join(&rest[1..]),
        _ => path.into(),
    }
}

/// A path as people write it.
pub fn shortened(path: &Path) -> String {
    match path.strip_prefix(user()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The folder for the app's own files. `MIMAMSA_HOME` puts it elsewhere.
pub fn home() -> PathBuf {
    if let Some(dir) = var("MIMAMSA_HOME") {
        return dir;
    }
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

/// Where an app keeps what it has to remember.
#[derive(Clone, Debug)]
pub struct Home {
    /// Its settings; `None` forgets them.
    pub settings: Option<PathBuf>,
    /// The usual folder for projects.
    pub projects: PathBuf,
    _passing: Option<Arc<Passing>>,
}

/// A folder that goes when nobody needs it any more.
#[derive(Debug)]
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Home {
    /// The person's own. Projects are in plain sight, as they are theirs, and
    /// not in Documents: many computers copy that to the internet at once.
    pub fn usual() -> Self {
        let projects = if let Some(dir) = var("MIMAMSA_HOME") { dir.join("projects") } else { user().join("Mimamsa") };
        Self { settings: Some(file()), projects, _passing: None }
    }

    /// One that is forgotten when the app closes, for trying things out.
    pub fn passing() -> Self {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mimamsa-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self { settings: None, projects: dir.join("Projects"), _passing: Some(Arc::new(Passing(dir))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_saved_and_a_broken_file_does_no_harm() {
        let dir = std::env::temp_dir().join(format!("mimamsa-settings-{}", std::process::id()));
        let file = dir.join("deep/settings.json");
        assert_eq!(Settings::load(&file), Settings::default(), "none saved yet");
        let mine = Settings { theme: Theme::Dark, ai_may_join: true, left: Side { open: false, width: 300.0 }, projects: Some("/elsewhere".into()), ..Settings::default() };
        mine.save(&file).unwrap();
        assert_eq!(Settings::load(&file), mine);
        std::fs::write(&file, r#"{"theme":"light","from_a_later_version":1}"#).unwrap();
        assert_eq!(Settings::load(&file), Settings { theme: Theme::Light, ..Settings::default() });
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_persons_folder_has_a_short_name() {
        assert_eq!(expanded("~/a b.csv"), user().join("a b.csv"));
        assert_eq!((expanded("~"), expanded("~x"), expanded("/a/~")), (user(), "~x".into(), "/a/~".into()));
        assert_eq!((shortened(&user().join("x").join("y")), shortened(Path::new("/etc"))), (format!("~{0}x{0}y", std::path::MAIN_SEPARATOR), "/etc".into()));
    }

    #[test]
    fn windows_share_only_some_settings() {
        let mut mine = Settings { left: Side { open: false, width: 300.0 }, ..Settings::default() };
        assert!(mine.follow(Settings { theme: Theme::Dark, view: View::Data, ..Settings::default() }));
        assert_eq!((mine.theme, mine.left.open, mine.view), (Theme::Dark, false, View::Projects));
        assert!(!mine.follow(mine.clone()));
    }
}
