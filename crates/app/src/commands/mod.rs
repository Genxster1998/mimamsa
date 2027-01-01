//! The list of commands.

mod analyses;
mod data;
mod groups;
mod models;
mod projects;
mod results;
mod variables;

pub(crate) use results::{Export, ResultsStatus, results_status};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{App, Dialog};
use crate::command::{Command, Effect};
use crate::jobs::Later;
use crate::settings::{Theme, View};
pub(crate) use data::weight;
use projects::{ProjectStatus, project_status};

pub(crate) fn list() -> Vec<Command> {
    let mut all = vec![
        Command::new(
            "app_status",
            "Status",
            Effect::Reads,
            "Says which version this is, which project and data are open, and how the window looks. Start here to find out where things stand.",
            |app, _: Nothing| status(app),
        ),
        Command::new(
            "set_theme",
            "Set theme",
            Effect::Changes,
            "Makes the app light or dark, or follows the computer's own setting. It stays that way the next time the app opens.",
            |app, a: SetTheme| {
                app.settings.theme = a.theme;
                app.apply_theme();
                app.save_settings()?;
                status(app)
            },
        ),
        Command::new("show_view", "Show in the left sidebar", Effect::Changes, "Chooses what the left sidebar shows, as the icons at the left edge do, and opens it.", |app, a: ShowView| {
            app.settings.view = a.view;
            app.show_sides(Some(true), None);
            status(app)
        }),
        Command::new(
            "show_sidebars",
            "Show or hide the sidebars",
            Effect::Changes,
            "Opens or folds away the sidebars: the left one with projects, data, models and results, and the right one with details of what is selected. A narrow window only shows the one that was opened last.",
            |app, a: ShowSidebars| {
                app.show_sides(a.left, a.right);
                status(app)
            },
        ),
        Command::new(
            "open_dialog",
            "Open a dialog",
            Effect::Changes,
            "Opens one of the app's pop-up windows for the person to fill in. To get something done yourself, use its command instead, such as `import_data`.",
            |app, a: OpenDialog| {
                app.open_dialog(a.dialog)?;
                status(app)
            },
        ),
        Command::new("close_dialog", "Close a dialog", Effect::Changes, "Closes a pop-up window. What was filled in there is forgotten. Does nothing if it isn't open.", |app, a: CloseDialog| {
            app.close_dialog(a.dialog);
            status(app)
        }),
        Command::new("dismiss_message", "Dismiss the message", Effect::Changes, "Takes away the message at the top of the window.", |app, _: Nothing| {
            app.message = None;
            status(app)
        }),
        Command::new(
            "undo",
            "Undo",
            Effect::Changes,
            "Takes back the last change to the project, such as an import, a new variable or a change to a model. Says which one it was. Sorting, filtering and what is open don't count as changes.",
            |app, _: Nothing| {
                let what = app.project_mut()?.undo()?;
                Ok(Step { what, project: project_status(app)? })
            },
        ),
        Command::new("redo", "Redo", Effect::Changes, "Makes the change again that was undone last.", |app, _: Nothing| {
            let what = app.project_mut()?.redo()?;
            Ok(Step { what, project: project_status(app)? })
        }),
        Command::long(
            "wait_for_job",
            "Wait for a job",
            Effect::Reads,
            "Waits for a job that wasn't finished when its command answered, and gives its result. Waits up to 25 seconds; if it still isn't finished then, call this again.",
            |app, a: OneJob| {
                if app.jobs.knows(a.job) { Ok(Later::<Value>::to(a.job)) } else { Err(format!("There is no job {}.", a.job)) }
            },
        ),
        Command::new("cancel_job", "Cancel a job", Effect::Changes, "Stops a job that is still running. Everything stays as it was before the job.", |app, a: OneJob| {
            app.jobs.cancel(a.job)?;
            status(app)
        }),
    ];
    all.extend(projects::list());
    all.extend(data::list());
    all.extend(variables::list());
    all.extend(groups::list());
    all.extend(models::list());
    all.extend(results::list());
    all.extend(analyses::list());
    all.extend(crate::procedures::commands());
    all.push(Command::new("quit", "Quit", Effect::Loses, "Closes the app. Only use it when the person asks, or to close a window you opened yourself.", |app, _: Nothing| {
        app.quit();
        status(app)
    }));
    all
}

#[derive(Deserialize, JsonSchema)]
struct Nothing {}

#[derive(Deserialize, JsonSchema)]
struct SetTheme {
    /// `system` follows the computer's own setting.
    theme: Theme,
}

#[derive(Deserialize, JsonSchema)]
struct ShowView {
    /// What to show.
    view: View,
}

#[derive(Deserialize, JsonSchema)]
struct ShowSidebars {
    /// Whether the left one is open. It stays as it is if left out.
    #[serde(default)]
    left: Option<bool>,
    /// Whether the right one is open. It stays as it is if left out.
    #[serde(default)]
    right: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct OpenDialog {
    /// Which one to open.
    dialog: Dialog,
}

#[derive(Deserialize, JsonSchema)]
struct CloseDialog {
    /// Which one to close. The one in front, if left out.
    #[serde(default)]
    dialog: Option<Dialog>,
}

#[derive(Deserialize, JsonSchema)]
struct OneJob {
    /// The job's number.
    job: u64,
}

/// How the app stands.
#[derive(Serialize, JsonSchema)]
struct Status {
    version: &'static str,
    /// The open project, if there is one.
    project: Option<ProjectStatus>,
    /// The folder that projects are in.
    projects_folder: String,
    /// What the left sidebar shows.
    view: View,
    left_sidebar: bool,
    right_sidebar: bool,
    /// The pop-up windows that are open, the one in front last.
    dialogs: Vec<Dialog>,
    theme: Theme,
    /// How many decimals the window shows results with.
    decimals: u8,
    /// Jobs that are still running.
    jobs: Vec<JobStatus>,
    /// Whether AI may join windows that a person opened. Only a person can change it, in Settings.
    ai_may_join: bool,
    /// How many AI apps are connected to this window.
    ai_connected: usize,
    /// What the app is telling the person at the top of the window, such as what went wrong.
    message: Option<String>,
    /// The app is about to close.
    quitting: bool,
}

#[derive(Serialize, JsonSchema)]
struct JobStatus {
    job: u64,
    title: String,
    /// How much is done, in percent, if that is known.
    percent: Option<u8>,
}

#[derive(Serialize, JsonSchema)]
struct Step {
    /// The change that was undone or made again.
    what: String,
    project: ProjectStatus,
}

fn status(app: &mut App) -> Result<Status, String> {
    let project = if app.project.is_some() { Some(project_status(app)?) } else { None };
    Ok(Status {
        version: env!("CARGO_PKG_VERSION"),
        project,
        projects_folder: app.projects_folder().display().to_string(),
        view: app.settings.view,
        left_sidebar: app.sides()[0],
        right_sidebar: app.sides()[1],
        dialogs: app.dialogs.clone(),
        theme: app.settings.theme,
        decimals: app.settings.decimals,
        jobs: app.jobs.running.iter().map(|j| JobStatus { job: j.id, title: j.title.clone(), percent: j.progress.part().map(|p| (p * 100.0) as u8) }).collect(),
        ai_may_join: app.settings.ai_may_join,
        ai_connected: app.ai.connected,
        message: app.message.as_ref().map(|m| m.text.clone()),
        quitting: app.quitting,
    })
}

/// A number as short as it can be without losing anything that matters.
/// Computed values end in digits that only say how computers count.
fn short(value: f64) -> f64 {
    if value == 0.0 || !value.is_finite() { value } else { format!("{value:.8e}").parse().unwrap_or(value) }
}

/// An argument that can also be `null`, which is something else than leaving it out.
fn given<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(from).map(Some)
}

/// A file as people and AI write it: `~` is the person's own folder.
fn file(path: &str) -> Result<std::path::PathBuf, String> {
    let path = crate::settings::expanded(path.trim());
    if path.is_absolute() { Ok(path) } else { Err("Give the whole path of the file, starting with / or ~.".into()) }
}
