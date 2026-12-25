//! What the toolbar, the menus, the search and the keys offer. Each entry runs
//! one of the app's commands.

use egui::{Key, KeyboardShortcut, Modifiers};
use serde_json::{Value, json};

use crate::app::App;
use crate::settings::View;
use crate::tabs::Page;

/// What has to be open for something to be possible.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Needs {
    Nothing,
    Project,
    Data,
    /// Data with rows of answers.
    Answers,
    Undo,
    Redo,
}

pub(crate) struct Action {
    pub icon: &'static str,
    pub title: &'static str,
    /// Other words that people look for it by.
    also: &'static str,
    /// The keys for it, such as `Cmd+O`.
    pub keys: &'static str,
    needs: Needs,
    runs: fn(&App) -> (&'static str, Value),
    /// Whether it is switched on, for what can be switched.
    on: Option<fn(&App) -> bool>,
}

const PLAIN: Action = Action { icon: "", title: "", also: "", keys: "", needs: Needs::Nothing, runs: |_| ("app_status", json!({})), on: None };

pub(crate) const NEW_PROJECT: Action = Action { icon: "folder-plus", title: "New project", also: "create make", keys: "Cmd+N", runs: |_| dialog("new_project"), ..PLAIN };
pub(crate) const IMPORT: Action = Action { icon: "file-down", title: "Import data", also: "open file csv excel spss stata matrix load", keys: "Cmd+O", runs: |_| dialog("import_data"), ..PLAIN };
pub(crate) const EXPORT: Action = Action { icon: "file-up", title: "Export data", also: "save file csv write", keys: "Cmd+E", needs: Needs::Data, runs: |_| dialog("export_data"), ..PLAIN };
pub(crate) const EXAMPLE: Action = Action { icon: "book-open", title: "Open the example", also: "simulated survey try demo sample", runs: |_| ("open_example", json!({})), ..PLAIN };
const UNDO: Action = Action { icon: "undo-2", title: "Undo", also: "take back", keys: "Cmd+Z", needs: Needs::Undo, runs: |_| ("undo", json!({})), ..PLAIN };
const REDO: Action = Action { icon: "redo-2", title: "Redo", also: "again", keys: "Cmd+Shift+Z", needs: Needs::Redo, runs: |_| ("redo", json!({})), ..PLAIN };
pub(crate) const FILTER: Action = Action {
    icon: "funnel",
    title: "Filter rows",
    also: "select cases where conditions",
    keys: "Cmd+Shift+L",
    needs: Needs::Answers,
    runs: |_| dialog("filter_rows"),
    on: Some(|app| app.tab().is_some_and(|t| !t.filter.is_empty())),
};
pub(crate) const SORT: Action =
    Action { icon: "arrow-down-up", title: "Sort rows", also: "order", needs: Needs::Answers, runs: |_| dialog("sort_rows"), on: Some(|app| app.tab().is_some_and(|t| !t.sort.is_empty())), ..PLAIN };
pub(crate) const MAKE_GROUPS: Action = Action { icon: "users", title: "Make groups", also: "split file generate data groups", needs: Needs::Answers, runs: |_| dialog("make_groups"), ..PLAIN };
pub(crate) const ADD_GROUP: Action = Action { icon: "user-plus", title: "Add a group", also: "new data group conditions", needs: Needs::Answers, runs: |_| dialog("add_group"), ..PLAIN };
const LABELS: Action = Action {
    icon: "tag",
    title: "Show what values stand for",
    also: "value labels",
    needs: Needs::Answers,
    runs: |app| ("show_labels", json!({ "on": !app.tab().is_some_and(|t| t.labels) })),
    on: Some(|app| app.tab().is_some_and(|t| t.labels)),
    ..PLAIN
};
pub(crate) const REVERSE: Action =
    Action { icon: "flip-vertical-2", title: "Reverse variables", also: "reverse code turn around", needs: Needs::Answers, runs: |_| dialog("reverse_variables"), ..PLAIN };
pub(crate) const RECODE: Action = Action { icon: "replace", title: "Recode variables", also: "change values into", needs: Needs::Answers, runs: |_| dialog("recode_variables"), ..PLAIN };
pub(crate) const COMBINE: Action =
    Action { icon: "sigma", title: "Combine variables", also: "compute sum average mean score index difference product", needs: Needs::Answers, runs: |_| dialog("combine_variables"), ..PLAIN };
pub(crate) const DUMMIES: Action = Action { icon: "binary", title: "Make dummy variables", also: "indicator one-hot 0 1", needs: Needs::Answers, runs: |_| dialog("make_dummies"), ..PLAIN };
const CORRELATIONS: Action =
    Action { icon: "grid-3x3", title: "Correlations", also: "covariances relations", needs: Needs::Answers, runs: |_| ("open_data", json!({ "page": "correlations" })), ..PLAIN };
const VARIABLES: Action = Action {
    icon: "table-properties",
    title: "Variables and statistics",
    also: "describe mean deviation indicators",
    needs: Needs::Answers,
    runs: |_| ("open_data", json!({ "page": "variables" })),
    ..PLAIN
};
const ANSWERS: Action = Action { icon: "table-2", title: "Answers", also: "raw data rows cells", needs: Needs::Answers, runs: |_| ("open_data", json!({ "page": "answers" })), ..PLAIN };
const GROUPS: Action = Action { icon: "users", title: "Groups", also: "data groups", needs: Needs::Answers, runs: |_| ("open_data", json!({ "page": "groups" })), ..PLAIN };
pub(crate) const SAVE_ROWS: Action = Action { icon: "copy-plus", title: "Save rows as new data", also: "subset filtered group copy", needs: Needs::Answers, runs: |_| dialog("save_rows"), ..PLAIN };
pub(crate) const ALL_ROWS: Action = Action { icon: "funnel-x", title: "Show all rows", also: "clear filter", needs: Needs::Answers, runs: |_| ("filter_data", json!({ "conditions": [] })), ..PLAIN };
pub(crate) const RENAME_DATA: Action = Action { icon: "pencil", title: "Rename data", needs: Needs::Data, runs: |_| dialog("rename_data"), ..PLAIN };
const CLOSE_DATA: Action = Action { icon: "x", title: "Close data", also: "tab", keys: "Cmd+W", needs: Needs::Data, runs: |_| ("close_data", json!({})), ..PLAIN };
const RENAME_PROJECT: Action = Action { icon: "pencil", title: "Rename project", needs: Needs::Project, runs: |_| dialog("rename_project"), ..PLAIN };
const DELETE_PROJECT: Action = Action { icon: "trash-2", title: "Delete project", also: "remove trash", needs: Needs::Project, runs: |_| dialog("delete_project"), ..PLAIN };
const CLOSE_PROJECT: Action = Action { icon: "folder", title: "Close project", needs: Needs::Project, runs: |_| ("close_project", json!({})), ..PLAIN };
pub(crate) const LEFT: Action = Action {
    icon: "panel-left",
    title: "Left sidebar",
    also: "show hide fold",
    keys: "Cmd+B",
    runs: |app| ("show_sidebars", json!({ "left": !app.sides()[0] })),
    on: Some(|app| app.sides()[0]),
    ..PLAIN
};
pub(crate) const RIGHT: Action = Action {
    icon: "panel-right",
    title: "Right sidebar",
    also: "show hide fold details",
    keys: "Cmd+Alt+B",
    needs: Needs::Data,
    runs: |app| ("show_sidebars", json!({ "right": !app.sides()[1] })),
    on: Some(|app| app.sides()[1]),
};
pub(crate) const PROJECTS: Action =
    Action { icon: "folder", title: "Projects", also: "show view", keys: "Cmd+1", runs: |app| view(app, View::Projects), on: Some(|app| shows(app, View::Projects)), ..PLAIN };
pub(crate) const DATA: Action = Action { icon: "database", title: "Data", also: "show view", keys: "Cmd+2", runs: |app| view(app, View::Data), on: Some(|app| shows(app, View::Data)), ..PLAIN };
pub(crate) const MODELS: Action =
    Action { icon: "waypoints", title: "Models", also: "show view", keys: "Cmd+3", runs: |app| view(app, View::Models), on: Some(|app| shows(app, View::Models)), ..PLAIN };
pub(crate) const RESULTS: Action =
    Action { icon: "chart-column", title: "Results", also: "show view", keys: "Cmd+4", runs: |app| view(app, View::Results), on: Some(|app| shows(app, View::Results)), ..PLAIN };
pub(crate) const SETTINGS: Action = Action { icon: "settings", title: "Settings", also: "preferences theme dark light ai connect", keys: "Cmd+,", runs: |_| dialog("settings"), ..PLAIN };
pub(crate) const ABOUT: Action = Action { icon: "info", title: "About Mimamsa", also: "version licence help", runs: |_| dialog("about"), ..PLAIN };

/// The toolbar, in groups.
pub(crate) const TOOLBAR: &[&[&Action]] = &[&[&NEW_PROJECT, &IMPORT, &EXPORT], &[&UNDO, &REDO], &[&FILTER, &SORT, &MAKE_GROUPS, &LABELS], &[&REVERSE, &RECODE, &COMBINE, &DUMMIES], &[&CORRELATIONS]];

/// Everything that can be searched for, the most usual first.
pub(crate) const ALL: &[&Action] = &[
    &IMPORT,
    &EXPORT,
    &NEW_PROJECT,
    &EXAMPLE,
    &UNDO,
    &REDO,
    &FILTER,
    &ALL_ROWS,
    &SORT,
    &VARIABLES,
    &ANSWERS,
    &CORRELATIONS,
    &GROUPS,
    &MAKE_GROUPS,
    &ADD_GROUP,
    &SAVE_ROWS,
    &REVERSE,
    &RECODE,
    &COMBINE,
    &DUMMIES,
    &LABELS,
    &RENAME_DATA,
    &CLOSE_DATA,
    &RENAME_PROJECT,
    &CLOSE_PROJECT,
    &DELETE_PROJECT,
    &PROJECTS,
    &DATA,
    &MODELS,
    &RESULTS,
    &LEFT,
    &RIGHT,
    &SETTINGS,
    &ABOUT,
];

fn dialog(name: &str) -> (&'static str, Value) {
    ("open_dialog", json!({ "dialog": name }))
}

fn shows(app: &App, view: View) -> bool {
    app.sides()[0] && app.settings.view == view
}

/// Shows it in the left sidebar, or folds that away if it is there already.
fn view(app: &App, view: View) -> (&'static str, Value) {
    if shows(app, view) { ("show_sidebars", json!({ "left": false })) } else { ("show_view", json!({ "view": view })) }
}

impl Action {
    /// Its name, its keys, and why it can't be used now.
    pub fn tip(&self, lacks: Option<&str>) -> String {
        let keys = if self.keys.is_empty() { String::new() } else { format!("  {}", mimamsa_ui::icons::shortcut(self.keys)) };
        let why = lacks.map_or_else(String::new, |why| format!("\n{why}"));
        format!("{}{keys}{why}", self.title)
    }

    pub fn is_on(&self, app: &App) -> Option<bool> {
        self.on.map(|on| on(app))
    }

    /// Whether all of these words, in small letters, are in its name or beside it.
    pub fn is_called(&self, words: &[&str]) -> bool {
        let title = self.title.to_lowercase();
        words.iter().all(|w| title.contains(w) || self.also.contains(w))
    }
}

/// `Cmd+Shift+Z` as egui needs it.
fn shortcut(keys: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::NONE;
    let mut key = None;
    for part in keys.split('+') {
        match part {
            "Cmd" => modifiers |= Modifiers::COMMAND,
            "Shift" => modifiers |= Modifiers::SHIFT,
            "Alt" => modifiers |= Modifiers::ALT,
            name => key = Key::from_name(name),
        }
    }
    Some(KeyboardShortcut::new(modifiers, key?))
}

impl App {
    /// Why this can't be done now.
    pub(crate) fn lacks(&self, action: &Action) -> Option<&'static str> {
        let steps = || self.project.as_ref().map(|p| p.steps()).unwrap_or_default();
        let matrix = || self.tab().and_then(|t| self.set(t.data).ok()).is_some_and(|d| d.is_matrix());
        match action.needs {
            Needs::Undo if steps().0.is_none() => Some("There is nothing to undo."),
            Needs::Redo if steps().1.is_none() => Some("There is nothing to redo."),
            Needs::Project if self.project.is_none() => Some("Open a project first."),
            Needs::Data | Needs::Answers if self.tab().is_none() => Some("Open some data first."),
            Needs::Answers if matrix() => Some("This data is a matrix without rows of answers."),
            _ => None,
        }
    }

    pub(crate) fn press(&mut self, action: &Action) {
        if self.lacks(action).is_none() {
            let (name, arguments) = (action.runs)(self);
            self.ask(name, arguments);
        }
    }

    /// Runs what a person asks for with the keyboard.
    pub(super) fn keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        let mut all: Vec<(&Action, KeyboardShortcut)> = ALL.iter().filter_map(|a| Some((*a, shortcut(a.keys)?))).collect();
        // `Cmd+Shift+Z` is not `Cmd+Z`.
        all.sort_by_key(|(_, s)| !(s.modifiers.shift || s.modifiers.alt));
        for (action, keys) in all {
            // While typing, taking back means the last words.
            if typing && matches!(action.needs, Needs::Undo | Needs::Redo) {
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&keys)) {
                self.press(action);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::K))) {
            self.drafts.search.begin();
        }
    }

    /// What the page that is open can do, for menus.
    pub(super) fn menu(&mut self, ui: &mut egui::Ui, actions: &[&'static Action]) {
        for action in actions {
            let lacks = self.lacks(action);
            let keys = if action.keys.is_empty() { String::new() } else { mimamsa_ui::icons::shortcut(action.keys) };
            let button = egui::Button::new(mimamsa_ui::icons::with(action.icon, action.title)).shortcut_text(keys);
            let r = ui.add_enabled(lacks.is_none(), button);
            if r.on_disabled_hover_text(lacks.unwrap_or_default()).clicked() {
                self.press(action);
                ui.close();
            }
        }
    }
}

/// The pages of some data, with their names.
pub(super) const PAGES: [(Page, &str); 4] = [(Page::Variables, "Variables"), (Page::Answers, "Answers"), (Page::Correlations, "Correlations"), (Page::Groups, "Groups")];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_can_be_found_and_shown() {
        let mut keys = std::collections::HashSet::new();
        for action in ALL {
            assert!(!action.title.is_empty() && !mimamsa_ui::icons::icon(action.icon).is_empty(), "{} has no picture called {}", action.title, action.icon);
            assert_eq!(action.also, action.also.to_lowercase(), "words to search by are in small letters");
            if !action.keys.is_empty() {
                assert!(shortcut(action.keys).is_some(), "{}", action.keys);
                assert!(keys.insert(action.keys), "{} is there twice", action.keys);
            }
        }
        for action in TOOLBAR.iter().copied().flatten() {
            assert!(ALL.iter().any(|a| a.title == action.title), "{} can't be searched for", action.title);
        }
        assert!(FILTER.is_called(&["cases"]) && FILTER.is_called(&["filter", "ro"]) && !FILTER.is_called(&["export"]));
    }

    #[test]
    fn every_action_runs_a_command_that_exists() {
        let app = App::new(&egui::Context::default(), crate::settings::Home::passing());
        for action in ALL {
            let (name, arguments) = (action.runs)(&app);
            let command = crate::command::find(name).unwrap_or_else(|| panic!("{} runs {name}", action.title));
            egui_inspection_tools::check_arguments(&command.input, arguments.as_object().unwrap()).unwrap_or_else(|e| panic!("{}: {e}", action.title));
            if let Some(dialog) = arguments.get("dialog") {
                serde_json::from_value::<crate::app::Dialog>(dialog.clone()).unwrap_or_else(|e| panic!("{}: {e}", action.title));
            }
        }
    }
}
