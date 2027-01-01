//! Commands for projects.

use mimamsa_data::{MatrixKind, SortBy};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::models::{ModelListed, models_listed};
use super::results::{ResultsListed, results_listed};
use super::{Nothing, file};
use crate::app::App;
use crate::command::{Command, Effect};
use crate::jobs::Later;
use crate::project::{Holds, Project};
use crate::tabs::Page;

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::new("list_projects", "List projects", Effect::Reads, "Lists the person's projects, and the data, models and results in them.", |app, _: Nothing| Ok(projects(app))),
        Command::new("create_project", "New project", Effect::Changes, "Makes a new, empty project and opens it. The one that was open is closed; it is saved already.", |app, a: Named| {
            let project = Project::create(&app.projects_folder(), &a.name)?;
            app.use_project(project)?;
            project_status(app)
        }),
        Command::new("open_project", "Open a project", Effect::Changes, "Opens a project. The one that was open is closed; it is saved already.", |app, a: OneProject| {
            let folder = app.find_project(&a.project)?;
            app.use_project(Project::open(&folder)?)?;
            project_status(app)
        }),
        Command::new(
            "close_project",
            "Close the project",
            Effect::Changes,
            "Closes the open project. Everything in it is saved already, but its changes can't be undone any more.",
            |app, _: Nothing| {
                app.close_project();
                Ok(projects(app))
            },
        ),
        Command::new("rename_project", "Rename a project", Effect::Changes, "Gives a project another name. Its folder gets the same name.", |app, a: RenameProject| {
            let folder = app.find_project(&a.project)?;
            match &mut app.project {
                Some(open) if open.folder() == folder => open.rename(&a.new_name)?,
                _ => Project::open(&folder)?.rename(&a.new_name)?,
            }
            app.remember_project();
            Ok(projects(app))
        }),
        Command::new("delete_project", "Delete a project", Effect::Loses, "Moves a project with all its data to the Trash. Only use it when the person asks.", |app, a: OneProject| {
            let folder = app.find_project(&a.project)?;
            if app.project.as_ref().is_some_and(|p| p.folder() == folder) {
                app.close_project();
            }
            trash(&folder)?;
            Ok(projects(app))
        }),
        Command::new(
            "set_projects_folder",
            "Set the folder for projects",
            Effect::Changes,
            "Chooses the folder in which projects are kept. Projects that are elsewhere aren't moved. Closes the open project.",
            |app, a: SetFolder| {
                let folder = a.path.map(|p| file(&p)).transpose()?;
                if let Some(folder) = &folder
                    && !folder.is_dir()
                {
                    return Err(format!("There is no folder {}.", folder.display()));
                }
                app.close_project();
                app.settings.projects = folder;
                app.save_settings()?;
                Ok(projects(app))
            },
        ),
        Command::long(
            "open_example",
            "Open the example",
            Effect::Changes,
            "Opens the example: a project with a simulated survey of 500 customers and a model for it, whose right results are known. Good for trying things out. It is made at first, and from then on opened as it was left.",
            |app, _: Nothing| -> Result<Later<ProjectStatus>, String> { app.open_example() },
        ),
    ]
}

fn trash(folder: &std::path::Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut to = trash::TrashContext::default();
    // The other way has the Finder do it, for which macOS asks the person first.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(&mut to, trash::macos::DeleteMethod::NsFileManager);
    to.delete(folder).map_err(|e| format!("The project couldn't be moved to the Trash: {e}"))
}

#[derive(Deserialize, JsonSchema)]
struct Named {
    /// The project's name.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
struct OneProject {
    /// The project's name.
    project: String,
}

#[derive(Deserialize, JsonSchema)]
struct RenameProject {
    /// Its name now.
    project: String,
    /// The name it gets.
    new_name: String,
}

#[derive(Deserialize, JsonSchema)]
struct SetFolder {
    /// The folder's whole path. The usual folder, if left out.
    #[serde(default)]
    path: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct Projects {
    /// The folder they are in.
    folder: String,
    projects: Vec<ProjectListed>,
}

#[derive(Serialize, JsonSchema)]
struct ProjectListed {
    name: String,
    /// The names of its data.
    data: Vec<String>,
    /// The names of its models.
    models: Vec<String>,
    /// The names of its results.
    results: Vec<String>,
    /// When it was last changed.
    changed: String,
    /// It is the one that is open.
    open: bool,
}

fn projects(app: &mut App) -> Projects {
    let folder = app.projects_folder();
    app.shelf.look(&folder);
    let open = app.project.as_ref().map(|p| p.folder().to_path_buf());
    let projects = app.shelf.list.iter().map(|p| ProjectListed {
        name: p.name.clone(),
        data: p.data.clone(),
        models: p.models.clone(),
        results: p.results.clone(),
        changed: crate::when::exact(p.changed),
        open: open.as_ref() == Some(&p.folder),
    });
    Projects { projects: projects.collect(), folder: folder.display().to_string() }
}

/// What is in the open project.
#[derive(Serialize, JsonSchema)]
pub(super) struct ProjectStatus {
    pub name: String,
    pub folder: String,
    pub data: Vec<DataStatus>,
    /// The data that the window shows. Commands use it unless they are told another. While a model is shown, they use the model's data.
    pub open_data: Option<String>,
    /// The page of it that is shown.
    pub page: Option<Page>,
    pub models: Vec<ModelListed>,
    /// The model that the window shows. Commands use it unless they are told another.
    pub open_model: Option<String>,
    /// What was calculated.
    pub results: Vec<ResultsListed>,
    /// The results that the window shows. Commands use them unless they are told others.
    pub open_results: Option<String>,
    /// What `undo` would take back.
    pub undo: Option<String>,
    /// What `redo` would make again.
    pub redo: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum HoldsStatus {
    Answers,
    Covariances,
    Correlations,
}

/// Some data in a project.
#[derive(Serialize, JsonSchema)]
pub(super) struct DataStatus {
    pub name: String,
    pub holds: HoldsStatus,
    /// How many rows of answers it has. For a matrix, how many it comes from.
    pub rows: u64,
    pub variables: usize,
    /// The names of its groups.
    pub groups: Vec<String>,
    /// Where it came from.
    pub source: String,
    /// What had to be changed or left out when it was imported. Tell the person about it.
    pub notes: Vec<String>,
    /// How many rows the filter leaves, if one is set.
    pub shown: Option<usize>,
    pub sorted_by: Vec<SortBy>,
}

pub(super) fn data_status(app: &mut App, id: u64) -> Result<DataStatus, String> {
    let set = app.set(id)?.clone();
    let (holds, rows, variables) = match &set.holds {
        Holds::Answers { rows, variables, .. } => (HoldsStatus::Answers, *rows as u64, variables.len()),
        Holds::Matrix { .. } => {
            let m = app.project_mut()?.matrix(id)?;
            (if m.kind == MatrixKind::Covariance { HoldsStatus::Covariances } else { HoldsStatus::Correlations }, m.cases, m.names.len())
        }
    };
    let tab = app.tabs.iter().find(|t| t.data == id);
    Ok(DataStatus {
        groups: set.groups().iter().map(|g| g.name.clone()).collect(),
        name: set.name,
        holds,
        rows,
        variables,
        source: set.source,
        notes: set.notes,
        shown: tab.filter(|t| !t.filter.is_empty()).map(|t| t.rows.len()),
        sorted_by: tab.map(|t| t.sort.clone()).unwrap_or_default(),
    })
}

pub(super) fn project_status(app: &mut App) -> Result<ProjectStatus, String> {
    let project = app.project_mut()?;
    let ids: Vec<u64> = project.document.data.iter().map(|d| d.id).collect();
    let (undo, redo) = project.steps();
    let (undo, redo) = (undo.map(String::from), redo.map(String::from));
    let (name, folder) = (project.name(), project.folder().display().to_string());
    let data = ids.into_iter().map(|id| data_status(app, id)).collect::<Result<_, _>>()?;
    let models = models_listed(app)?;
    let open_model = app.board().and_then(|b| app.model(b.model).ok()).map(|m| m.name.clone());
    let results = results_listed(app);
    let open_results = app.binder().and_then(|s| app.result(s.result).ok()).map(|r| r.name.clone());
    let open = app.tab().map(|t| (t.data, t.page));
    let open_data = open.and_then(|(id, _)| app.set(id).ok()).map(|d| d.name.clone());
    Ok(ProjectStatus { name, folder, data, page: open_data.is_some().then(|| open.map(|(_, page)| page)).flatten(), open_data, models, open_model, results, open_results, undo, redo })
}
