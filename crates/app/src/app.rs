//! The app's state.
//!
//! Nothing here depends on there being a window, so tests and AI can run the
//! whole app without one (see [`crate::control::headless`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use mimamsa_data::Data;
use mimamsa_model::Kind;
use mimamsa_ui::{self as ui, Status};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::Board;
use crate::clipboard::Clipboard;
use crate::command::{self, Object, Reply};
use crate::glance::Glances;
use crate::jobs::{Jobs, Who};
use crate::project::{DataSet, MATRIX, Project, Shelf};
use crate::results::Binder;
use crate::settings::{Home, Settings, View};
use crate::tabs::{Page, Tab};
use crate::view::Drafts;

/// The app's pop-up windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Dialog {
    Settings,
    About,
    NewProject,
    RenameProject,
    DeleteProject,
    ImportData,
    ExportData,
    RenameData,
    FilterRows,
    SortRows,
    SaveRows,
    AddGroup,
    ChangeGroup,
    MakeGroups,
    ReverseVariables,
    RecodeVariables,
    CombineVariables,
    MakeDummies,
    NewModel,
    RenameModel,
    ExportModel,
    EstimatePls,
    BootstrapPls,
    EstimateCbsem,
    BootstrapCbsem,
    PredictPls,
    CompareModels,
    PermuteGroups,
    CompareGroups,
    MapImportance,
    FimixSegments,
    PosSegments,
    TestTetrads,
    FindComponents,
    BlindfoldPls,
    AnalyzePaths,
    TestInvariance,
    CompareCbsemGroups,
    CompareCbsemModels,
    AddHigherOrder,
    MakeTwoStages,
    MakeModelOfRegression,
    AddSegments,
    RenameResults,
    ExportResults,
    ArrangeTable,
    CompareResults,
    SummarizeVariables,
    TabulateValues,
    CrossTabulate,
    TestCorrelations,
    CompareMeans,
    AnalyzeVariance,
    CompareMeasures,
    Regress,
    BootstrapRegression,
    RegressLogistic,
    RegressPanel,
    FindFactors,
    CheckReliability,
    FindNecessaryConditions,
}

impl Dialog {
    /// The kinds of models that it calculates, if it does that.
    pub(crate) fn calculates(self) -> &'static [Kind] {
        match self {
            Self::EstimateCbsem | Self::BootstrapCbsem => &[Kind::CbSem],
            other if other.is_together() => &[Kind::CbSem],
            Self::FindComponents => &[Kind::PlsSem, Kind::CbSem],
            Self::EstimatePls | Self::BootstrapPls => &[Kind::PlsSem],
            other if other.is_analysis() => &[Kind::PlsSem],
            _ => &[],
        }
    }

    /// Whether it is for a method that builds on PLS-SEM.
    pub(crate) fn is_analysis(self) -> bool {
        matches!(
            self,
            Self::PredictPls
                | Self::CompareModels
                | Self::PermuteGroups
                | Self::CompareGroups
                | Self::MapImportance
                | Self::FimixSegments
                | Self::PosSegments
                | Self::TestTetrads
                | Self::FindComponents
                | Self::BlindfoldPls
                | Self::AnalyzePaths
        )
    }

    /// Whether it is for a method that builds on CB-SEM.
    pub(crate) fn is_together(self) -> bool {
        matches!(self, Self::TestInvariance | Self::CompareCbsemGroups | Self::CompareCbsemModels)
    }

    /// Whether it is about rows of answers, which have to be open then.
    fn needs_answers(self) -> bool {
        matches!(
            self,
            Self::FilterRows
                | Self::SortRows
                | Self::SaveRows
                | Self::AddGroup
                | Self::ChangeGroup
                | Self::MakeGroups
                | Self::ReverseVariables
                | Self::RecodeVariables
                | Self::CombineVariables
                | Self::MakeDummies
        )
    }
}

/// What a tab in the middle of the window shows, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Data(u64),
    Model(u64),
    Results(u64),
}

/// What the window knows about AI connected to it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ai {
    pub connected: usize,
    /// AI is pressing or typing in this very frame.
    pub pressing: bool,
}

/// Something to tell the person, shown until it is dismissed.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub status: Status,
    pub text: String,
}

pub struct App {
    pub settings: Settings,
    pub home: Home,
    pub project: Option<Project>,
    pub shelf: Shelf,
    /// The data that is open.
    pub tabs: Vec<Tab>,
    /// The models that are open.
    pub boards: Vec<Board>,
    /// The results that are open.
    pub binders: Vec<Binder>,
    /// All of them in the order of the tabs.
    pub row: Vec<Front>,
    /// The one that is shown.
    pub front: Option<Front>,
    /// The pop-up windows that are open, the one in front last.
    pub dialogs: Vec<Dialog>,
    /// What was filled in there.
    pub(crate) drafts: Drafts,
    pub jobs: Jobs,
    /// Whom the command is for that is running now.
    pub(crate) who: Who,
    pub(crate) glances: Glances,
    pub ai: Ai,
    pub quitting: bool,
    pub message: Option<Message>,
    pub clipboard: Clipboard,
    /// The toolbar is the window's title bar too, as on a Mac.
    pub(crate) in_title_bar: bool,
    /// Where there is only room for one sidebar, it is the right one.
    pub(crate) right_first: bool,
    pub(crate) ctx: egui::Context,
    /// How long it took to calculate results, by their number, since the app was opened.
    pub(crate) took: std::collections::HashMap<u64, std::time::Duration>,
    /// When the settings read last were saved.
    saved: Option<SystemTime>,
    /// Commands from this frame's buttons, run once it is drawn.
    asked: Vec<Asked>,
}

struct Asked {
    name: &'static str,
    arguments: Object,
    /// The pop-up window that closes when this is done.
    from: Option<Dialog>,
}

impl App {
    pub fn new(ctx: &egui::Context, home: Home) -> Self {
        ui::apply(ctx);
        let settings = home.settings.as_deref().map(Settings::load).unwrap_or_default();
        let mut app = Self {
            settings,
            home,
            project: None,
            shelf: Shelf::default(),
            tabs: Vec::new(),
            boards: Vec::new(),
            binders: Vec::new(),
            row: Vec::new(),
            front: None,
            dialogs: Vec::new(),
            drafts: Drafts::default(),
            jobs: Jobs::default(),
            who: Who::default(),
            glances: Glances::default(),
            ai: Ai::default(),
            quitting: false,
            message: None,
            clipboard: Clipboard::default(),
            in_title_bar: false,
            right_first: false,
            ctx: ctx.clone(),
            took: Default::default(),
            saved: None,
            asked: Vec::new(),
        };
        app.reload_settings();
        app.apply_theme();
        ui::load_folds(app.settings.folds.clone());
        app
    }

    /// Opens the project again that was open last, if it is still there.
    pub fn open_last(&mut self) {
        if let Some(folder) = self.settings.last_project.clone().filter(|f| f.is_dir())
            && let Err(problem) = Project::open(&folder).and_then(|p| self.use_project(p))
        {
            self.report(problem);
        }
    }

    /// Takes over what was changed in another window. Called on every frame,
    /// so that taking a permission away counts everywhere at once.
    pub fn reload_settings(&mut self) {
        let Some(file) = &self.home.settings else { return };
        let saved = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if saved != self.saved {
            self.saved = saved;
            let theirs = Settings::load(file);
            if self.settings.follow(theirs) {
                self.apply_theme();
            }
        }
    }

    pub fn quit(&mut self) {
        self.quitting = true;
        self.ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }

    pub fn set_ai(&mut self, ai: Ai) {
        if (ai.connected > 0) != (self.ai.connected > 0) {
            // AI sees the outcome sooner without things fading or gliding in.
            let usual = egui::Style::default();
            let (time, scrolling) = if ai.connected > 0 { (0.0, egui::style::ScrollAnimation::none()) } else { (usual.animation_time, usual.scroll_animation) };
            self.ctx.all_styles_mut(|style| (style.animation_time, style.scroll_animation) = (time, scrolling));
        }
        self.ai = ai;
    }

    pub fn apply_theme(&self) {
        ui::set_theme(&self.ctx, self.settings.theme.name());
    }

    pub fn save_settings(&self) -> Result<(), String> {
        self.home.settings.as_deref().map_or(Ok(()), |file| self.settings.save(file))
    }

    /// Shows the person what went wrong.
    pub fn report(&mut self, problem: String) {
        self.message = Some(Message { status: Status::Error, text: problem });
    }

    /// Has a button run a command, once this frame is drawn.
    pub(crate) fn ask(&mut self, name: &'static str, arguments: Value) {
        self.ask_from(None, name, arguments);
    }

    /// The same for a button of a pop-up window, which closes when all went
    /// well, and otherwise says what didn't.
    pub(crate) fn ask_from(&mut self, from: Option<Dialog>, name: &'static str, arguments: Value) {
        let Value::Object(arguments) = arguments else { unreachable!("arguments have names") };
        self.asked.push(Asked { name, arguments, from });
    }

    /// Runs what this frame's buttons asked for.
    pub(crate) fn run_asked(&mut self) {
        if !self.asked.is_empty() {
            self.ctx.request_repaint();
        }
        for Asked { name, arguments, from } in std::mem::take(&mut self.asked) {
            self.who = Who::Person;
            let reply = command::start(self, name, arguments);
            self.who = Who::default();
            match (reply, from) {
                (Ok(Reply::Later(job)), Some(dialog)) => self.drafts.waiting.push((dialog, job)),
                (Ok(_), Some(dialog)) => self.answered(dialog, Ok(())),
                (Err(problem), Some(dialog)) => self.answered(dialog, Err(problem)),
                (Err(problem), None) => self.report(problem),
                (Ok(_), None) => {}
            }
        }
        self.finish_dialogs();
    }

    /// Whether a pop-up window shows what comes of this job.
    pub(crate) fn is_awaited(&self, job: u64) -> bool {
        self.drafts.waiting.iter().any(|(_, j)| *j == job)
    }

    fn finish_dialogs(&mut self) {
        for (dialog, job) in std::mem::take(&mut self.drafts.waiting) {
            match self.jobs.outcome(job) {
                Some(outcome) => self.answered(dialog, outcome.map(|_| ())),
                None if self.jobs.knows(job) => self.drafts.waiting.push((dialog, job)),
                None => {}
            }
        }
    }

    /// What a pop-up window asked for is done, or failed.
    fn answered(&mut self, dialog: Dialog, result: Result<(), String>) {
        match result {
            Ok(()) if self.go_on(dialog) => {}
            Ok(()) => self.close_dialog(Some(dialog)),
            Err(problem) if self.dialogs.contains(&dialog) => self.drafts.problem(dialog, Some(problem)),
            Err(problem) => self.report(problem),
        }
    }

    // Projects

    pub fn projects_folder(&self) -> PathBuf {
        self.settings.projects.clone().unwrap_or_else(|| self.home.projects.clone())
    }

    pub(crate) fn project_mut(&mut self) -> Result<&mut Project, String> {
        self.project.as_mut().ok_or_else(|| "No project is open. Open or make one first.".into())
    }

    /// The open project, if it is still the one in this folder. For jobs that
    /// were started for it.
    pub(crate) fn project_in(&mut self, folder: &Path) -> Result<&mut Project, String> {
        self.project.as_mut().filter(|p| p.folder() == folder).ok_or_else(|| "The project was closed before this was done.".into())
    }

    pub(crate) fn find_project(&mut self, name: &str) -> Result<PathBuf, String> {
        let folder = self.projects_folder();
        self.shelf.look(&folder);
        self.shelf.find(name).map(|p| p.folder.clone())
    }

    /// Opens a project in place of the one that is open.
    pub(crate) fn use_project(&mut self, project: Project) -> Result<(), String> {
        self.close_project();
        let first = project.document.data.first().map(|d| d.id);
        let model = project.document.models.first().map(|m| m.id);
        self.project = Some(project);
        self.settings.view = View::Data;
        self.remember_project();
        match (first, model) {
            (Some(id), _) => self.show_data(id, None),
            (None, Some(id)) => self.show_model(id),
            (None, None) => Ok(()),
        }
    }

    pub(crate) fn close_project(&mut self) {
        self.jobs.cancel_all();
        self.glances = Glances::default();
        self.took.clear();
        self.project = None;
        (self.tabs, self.boards, self.binders, self.row, self.front) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), None);
        self.dialogs.retain(|d| matches!(d, Dialog::Settings | Dialog::About | Dialog::ImportData | Dialog::NewProject));
        self.settings.view = View::Projects;
        self.remember_project();
    }

    /// Lets the next window open the same project.
    pub(crate) fn remember_project(&mut self) {
        self.settings.last_project = self.project.as_ref().map(|p| p.folder().to_path_buf());
        self.write_settings();
    }

    /// Saves what this window looks like. That it can't isn't worth a message.
    pub(crate) fn write_settings(&mut self) {
        if let Err(problem) = self.save_settings() {
            log::warn!("{problem}");
        }
    }

    /// Takes over what another window did to the project.
    pub fn reload_project(&mut self) {
        let Some(project) = &mut self.project else { return };
        match project.refresh() {
            Ok(false) => {}
            Ok(true) => self.drop_old_tabs(),
            Err(problem) => {
                self.close_project();
                self.report(problem);
            }
        }
    }

    // Data

    pub fn set(&self, id: u64) -> Result<&DataSet, String> {
        self.project.as_ref().and_then(|p| p.document.get(id)).ok_or_else(|| "This data isn't in the project any more.".into())
    }

    /// The answers with their variables.
    pub(crate) fn answers(&mut self, id: u64) -> Result<Arc<Data>, String> {
        self.project_mut()?.data(id)
    }

    /// The data of this name, or else the one that is open.
    pub(crate) fn chosen(&self, name: &Option<String>) -> Result<u64, String> {
        let project = self.project.as_ref().ok_or("No project is open. Open or make one first.")?;
        match name {
            Some(name) => project.document.find(name).map(|d| d.id),
            // Behind a model is the data that it is for.
            None => {
                let of_model = || self.board().and_then(|b| self.model(b.model).ok()?.data).filter(|id| self.set(*id).is_ok());
                self.tab().map(|t| t.data).or_else(of_model).ok_or_else(|| "No data is open. Open some first, or say which one you mean.".into())
            }
        }
    }

    /// The data in front.
    pub fn tab(&self) -> Option<&Tab> {
        let Front::Data(id) = self.front? else { return None };
        self.tabs.iter().find(|t| t.data == id)
    }

    pub(crate) fn tab_mut(&mut self) -> Option<&mut Tab> {
        let Front::Data(id) = self.front? else { return None };
        self.tabs.iter_mut().find(|t| t.data == id)
    }

    /// Gives it a place in the row of tabs, if it has none.
    pub(crate) fn add_to_row(&mut self, new: Front) {
        if !self.row.contains(&new) {
            self.row.push(new);
        }
        self.front = self.front.or(Some(new));
    }

    /// The tab of this data, which is opened if it isn't.
    pub(crate) fn tab_for(&mut self, id: u64) -> Result<&mut Tab, String> {
        self.set(id)?;
        let at = self.tabs.iter().position(|t| t.data == id).unwrap_or_else(|| {
            self.tabs.push(Tab::new(id));
            self.tabs.len() - 1
        });
        self.add_to_row(Front::Data(id));
        Ok(&mut self.tabs[at])
    }

    /// Brings data to the front.
    pub(crate) fn show_data(&mut self, id: u64, page: Option<Page>) -> Result<(), String> {
        if page.is_some_and(|p| p != Page::Variables) && self.set(id)?.is_matrix() {
            return Err(MATRIX.into());
        }
        let tab = self.tab_for(id)?;
        tab.page = page.unwrap_or(tab.page);
        self.front = Some(Front::Data(id));
        if matches!(self.settings.view, View::Models | View::Results) {
            self.settings.view = View::Data;
            self.write_settings();
        }
        self.keep_up();
        Ok(())
    }

    /// Closes a tab. The one next to it comes to the front.
    pub(crate) fn close_tab(&mut self, tab: Front) {
        match tab {
            Front::Data(id) => self.tabs.retain(|t| t.data != id),
            Front::Model(id) => self.boards.retain(|b| b.model != id),
            Front::Results(id) => self.binders.retain(|s| s.result != id),
        }
        let Some(at) = self.row.iter().position(|t| *t == tab) else { return };
        self.row.remove(at);
        if self.front == Some(tab) {
            self.front = self.row.get(at).or(self.row.last()).copied();
        }
    }

    /// Closes the tabs of what is gone.
    pub(crate) fn drop_old_tabs(&mut self) {
        let here = |tab: &Front| match tab {
            Front::Data(id) => self.set(*id).is_ok(),
            Front::Model(id) => self.model(*id).is_ok(),
            Front::Results(id) => self.result(*id).is_ok(),
        };
        let gone: Vec<Front> = self.row.iter().filter(|t| !here(t)).copied().collect();
        gone.into_iter().for_each(|tab| self.close_tab(tab));
        self.keep_picked();
    }

    // Pop-up windows

    pub(crate) fn open_dialog(&mut self, dialog: Dialog) -> Result<(), String> {
        if dialog.needs_answers() {
            let id = self.chosen(&None)?;
            self.answers(id)?;
        } else if dialog == Dialog::ExportData || dialog == Dialog::RenameData {
            self.chosen(&None)?;
        } else if matches!(dialog, Dialog::RenameModel | Dialog::ExportModel | Dialog::AddHigherOrder) {
            self.chosen_model(&None)?;
        } else if !dialog.calculates().is_empty() || dialog == Dialog::MakeTwoStages {
            self.to_calculate(&None)?;
        } else if matches!(dialog, Dialog::RenameResults | Dialog::ExportResults | Dialog::ArrangeTable | Dialog::AddSegments | Dialog::MakeModelOfRegression) {
            self.chosen_result(&None)?;
        } else if matches!(dialog, Dialog::RenameProject | Dialog::DeleteProject | Dialog::NewModel | Dialog::CompareResults) {
            self.project_mut()?;
        }
        if !self.dialogs.contains(&dialog) {
            self.prepare(dialog)?;
        }
        self.bring_up(dialog);
        Ok(())
    }

    /// Shows a pop-up window in front of the others.
    pub(crate) fn bring_up(&mut self, dialog: Dialog) {
        self.dialogs.retain(|d| *d != dialog);
        self.dialogs.push(dialog);
        self.drafts.raise = Some(dialog);
    }

    /// Closes this one, or the one in front.
    pub(crate) fn close_dialog(&mut self, dialog: Option<Dialog>) {
        match dialog {
            Some(dialog) => self.dialogs.retain(|d| *d != dialog),
            None => drop(self.dialogs.pop()),
        }
    }

    /// Everything that happens on a frame besides drawing it.
    pub fn tick(&mut self) {
        self.reload_settings();
        self.reload_project();
        self.finish_jobs();
        self.finish_dialogs();
        self.finish_picking();
        self.drop_old_tabs();
        self.keep_up();
    }

    /// Whether something the window shows is still being worked out.
    pub fn is_busy(&self) -> bool {
        self.jobs.running.iter().any(|j| j.who == Who::Window)
    }
}
