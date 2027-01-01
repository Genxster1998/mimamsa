//! The pop-up windows. Several can be open, and the app can be used behind
//! them. Each one runs a command, stays open until that is done, and says what
//! went wrong if it fails.

mod analyses;
mod arrange;
mod derive;
mod files;
mod models;
mod names;
mod procedures;
mod results;
mod rows;
mod settings;
mod together;
mod which;

use std::collections::HashMap;
use std::sync::Arc;

use mimamsa_data::Data;
use mimamsa_ui::{self as ui, Status, space};
use serde_json::{Value, json};

use super::search::Search;
use crate::app::{App, Dialog};
use crate::procedures::offer_of;
use crate::project::Document;

pub(crate) use files::Pick;
pub(super) use models::about;
pub(super) use names::take_keyboard;

/// What is filled in in the pop-up windows and the search field.
#[derive(Default)]
pub(crate) struct Drafts {
    pub search: Search,
    /// The pop-up windows that wait for a job.
    pub waiting: Vec<(Dialog, u64)>,
    /// What went wrong in each of them.
    problems: HashMap<Dialog, String>,
    /// The data each one is for: that may not be what is open any more.
    on: HashMap<Dialog, u64>,
    /// It has to come in front of the others.
    pub raise: Option<Dialog>,
    /// The buttons of the window that is being drawn.
    ending: Option<Ending>,
    pub connect: settings::Connect,
    pub files: files::Drafts,
    names: names::Drafts,
    pub models: models::Drafts,
    pub results: results::Drafts,
    arrange: arrange::Drafts,
    analyses: HashMap<Dialog, analyses::Draft>,
    together: HashMap<Dialog, together::Draft>,
    procedures: HashMap<Dialog, procedures::Draft>,
    rows: rows::Drafts,
    derive: derive::Drafts,
}

impl Drafts {
    pub fn problem(&mut self, dialog: Dialog, problem: Option<String>) {
        match problem {
            Some(problem) => drop(self.problems.insert(dialog, problem)),
            None => drop(self.problems.remove(&dialog)),
        }
    }
}

/// What a pop-up window works on.
pub(super) struct Subject {
    pub id: u64,
    pub document: Arc<Document>,
}

impl Subject {
    pub fn set(&self) -> &crate::project::DataSet {
        self.document.get(self.id).expect("looked for before")
    }

    pub fn name(&self) -> &str {
        &self.set().name
    }
}

/// The command that a pop-up window will run, or what is still missing.
type Ready = Result<(&'static str, Value), String>;

/// The buttons at the end of a pop-up window.
struct Ending {
    action: String,
    /// The Enter key presses the last one.
    enter: bool,
    ready: Ready,
    /// One more button, and what it runs.
    also: Option<(&'static str, &'static str, Value)>,
}

impl App {
    /// Fills a pop-up window in as far as that is possible.
    pub(crate) fn prepare(&mut self, dialog: Dialog) -> Result<(), String> {
        self.drafts.problem(dialog, None);
        if let Ok(id) = self.chosen(&None) {
            self.drafts.on.insert(dialog, id);
        }
        match dialog {
            Dialog::Settings | Dialog::About => {}
            Dialog::ImportData | Dialog::ExportData => self.prepare_file(dialog),
            Dialog::NewProject | Dialog::RenameProject | Dialog::DeleteProject | Dialog::RenameData | Dialog::SaveRows => self.prepare_name(dialog),
            Dialog::FilterRows | Dialog::SortRows | Dialog::AddGroup | Dialog::ChangeGroup | Dialog::MakeGroups => self.prepare_rows(dialog)?,
            Dialog::ReverseVariables | Dialog::RecodeVariables | Dialog::CombineVariables | Dialog::MakeDummies => self.prepare_derive(dialog),
            Dialog::NewModel | Dialog::RenameModel | Dialog::ExportModel | Dialog::MakeModelOfRegression => self.prepare_model(dialog)?,
            Dialog::EstimatePls | Dialog::BootstrapPls | Dialog::EstimateCbsem | Dialog::BootstrapCbsem | Dialog::RenameResults | Dialog::ExportResults => self.prepare_results(dialog)?,
            Dialog::ArrangeTable => self.prepare_arrange()?,
            Dialog::CompareResults => self.prepare_compare()?,
            _ if dialog.is_together() => self.prepare_together(dialog)?,
            _ => match offer_of(dialog) {
                Some(offer) => self.prepare_procedure(dialog, offer)?,
                None => self.prepare_analysis(dialog)?,
            },
        }
        Ok(())
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        for dialog in self.dialogs.clone() {
            match dialog {
                Dialog::Settings => self.settings_dialog(ctx),
                Dialog::About => self.about_dialog(ctx),
                Dialog::DeleteProject => self.delete_project(ctx),
                Dialog::ImportData => self.import_dialog(ctx),
                Dialog::NewProject | Dialog::RenameProject => self.project_name(ctx, dialog),
                Dialog::NewModel => self.new_model_dialog(ctx),
                Dialog::RenameModel => self.rename_model_dialog(ctx),
                Dialog::ExportModel => self.export_model_dialog(ctx),
                Dialog::MakeModelOfRegression => self.regression_model_dialog(ctx),
                Dialog::EstimatePls | Dialog::BootstrapPls | Dialog::EstimateCbsem | Dialog::BootstrapCbsem => self.calculate_dialog(ctx, dialog),
                Dialog::RenameResults => self.rename_results_dialog(ctx),
                Dialog::ExportResults => self.export_results_dialog(ctx),
                Dialog::ArrangeTable => self.arrange_dialog(ctx),
                Dialog::CompareResults => self.compare_dialog(ctx),
                Dialog::AddHigherOrder => self.higher_order_dialog(ctx),
                Dialog::MakeTwoStages => self.two_stages_dialog(ctx),
                Dialog::AddSegments => self.segments_dialog(ctx),
                _ if dialog.is_analysis() => self.analysis_dialog(ctx, dialog),
                _ if dialog.is_together() => self.together_dialog(ctx, dialog),
                _ if offer_of(dialog).is_some() => self.procedure_dialog(ctx, dialog),
                _ => self.data_dialog(ctx, dialog),
            }
        }
    }

    /// The pop-up windows that are about some data.
    fn data_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let document = self.project.as_ref().map(|p| p.document.clone());
        let on = self.drafts.on.get(&dialog).copied();
        let subject = document.zip(on).filter(|(d, id)| d.get(*id).is_some()).map(|(document, id)| Subject { id, document });
        let Some(subject) = subject else {
            // Its data is gone.
            self.close_dialog(Some(dialog));
            return;
        };
        match dialog {
            Dialog::ExportData => return self.export_dialog(ctx, &subject),
            Dialog::RenameData => return self.rename_data(ctx, &subject),
            _ => {}
        }
        let data = match self.answers(subject.id) {
            Ok(data) => data,
            Err(problem) => {
                self.close_dialog(Some(dialog));
                return self.report(problem);
            }
        };
        match dialog {
            Dialog::FilterRows => self.filter_dialog(ctx, &subject, &data),
            Dialog::SortRows => self.sort_dialog(ctx, &subject),
            Dialog::AddGroup | Dialog::ChangeGroup => self.group_dialog(ctx, dialog, &subject, &data),
            Dialog::MakeGroups => self.make_groups_dialog(ctx, &subject),
            Dialog::SaveRows => self.save_rows_dialog(ctx, &subject),
            Dialog::ReverseVariables => self.reverse_dialog(ctx, &subject),
            Dialog::RecodeVariables => self.recode_dialog(ctx, &subject),
            Dialog::CombineVariables => self.combine_dialog(ctx, &subject),
            Dialog::MakeDummies => self.dummies_dialog(ctx, &subject),
            _ => {}
        }
    }

    /// A pop-up window with this inside.
    fn sheet(&mut self, ctx: &egui::Context, dialog: Dialog, icon: &str, title: impl Into<String>, width: f32, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let id = egui::Id::unique(("dialog", dialog));
        if self.drafts.raise == Some(dialog) {
            self.drafts.raise = None;
            ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
        }
        let mut open = true;
        // In a small window, what doesn't fit is scrolled to. The buttons stay.
        let room = ctx.content_rect().size() - egui::vec2(3.0 * space::L, ui::control::ROW_TALL + 4.0 * space::L);
        let width = width.min(room.x);
        ui::window(ctx, icon, title, id).open(&mut open).resizable(false).default_size([width, room.y]).show(ctx, |ui| {
            ui.set_width(width);
            let known = id.with("ending");
            let below = ui.data(|d| d.get_temp::<f32>(known)).unwrap_or_default();
            self.drafts.ending = None;
            ui::Scroll::vertical().max_height(room.y - below).show(ui, |ui| add(self, ui));
            if let Some(ending) = self.drafts.ending.take() {
                let needs = ui.scope(|ui| self.ending(ui, dialog, ending)).response.rect.height() + ui.spacing().item_spacing.y;
                if (needs - below).abs() > 0.5 {
                    ui.data_mut(|d| d.insert_temp(known, needs));
                    ui.ctx().request_discard("the buttons of a window measured");
                }
            }
        });
        if !open {
            self.ask("close_dialog", json!({ "dialog": dialog }));
        }
    }

    /// Gives the pop-up window that is being drawn its last button, and one to
    /// cancel. `enter` lets the Enter key press the last one.
    fn end(&mut self, action: &str, enter: bool, ready: Ready) {
        self.drafts.ending = Some(Ending { action: action.into(), enter, ready, also: None });
    }

    /// The end of a pop-up window: what went wrong last time, how far its job
    /// is, and its buttons.
    fn ending(&mut self, ui: &mut egui::Ui, dialog: Dialog, Ending { action, enter, ready, also }: Ending) {
        if let Some(problem) = self.drafts.problems.get(&dialog) {
            ui.add_space(space::S);
            ui::notice(ui, Status::Error, problem);
        }
        let job = self.drafts.waiting.iter().find(|(d, _)| *d == dialog).and_then(|(_, id)| self.jobs.running.iter().find(|j| j.id == *id));
        if let Some(job) = job {
            let (id, title, part) = (job.id, job.title.clone(), job.progress.part());
            ui.add_space(space::M);
            ui.separator();
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.ask("cancel_job", json!({ "job": id }));
                }
                super::status::progress(ui, &title, part, 160.0);
                ui.add(egui::Label::new(title).truncate());
            });
            return;
        }
        let front = self.dialogs.last() == Some(&dialog) && ui.ctx().memory(|m| m.top_modal_layer().is_none());
        let entered = front && ready.is_ok() && ui.input(|i| i.key_pressed(egui::Key::Enter) && (i.modifiers.command || enter));
        let mut pressed = false;
        let cancelled = ui::dialog_buttons(
            ui,
            |ui| ui.button("Cancel").clicked(),
            |ui| {
                let button = ui::primary_button_if(ui, ready.is_ok(), action);
                pressed = button.clicked() || entered;
                if let Some((name, command, arguments)) = also
                    && ui.button(name).clicked()
                {
                    self.ask_from(Some(dialog), command, arguments);
                }
                if let Err(lacks) = &ready
                    && !lacks.is_empty()
                {
                    ui.add(egui::Label::new(ui::hint(lacks)).truncate());
                }
            },
        );
        if cancelled {
            self.ask("close_dialog", json!({ "dialog": dialog }));
        } else if let (true, Ok((name, arguments))) = (pressed, ready) {
            self.drafts.problem(dialog, None);
            self.ask_from(Some(dialog), name, arguments);
        }
    }
}

/// A label above a field.
fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(space::S);
    ui.label(ui::field_label(text));
}

/// The names of the variables that are selected in the window.
fn picked(app: &App, id: u64, fits: impl Fn(&mimamsa_data::Variable) -> bool) -> Vec<String> {
    let Ok(set) = app.set(id) else { return Vec::new() };
    let variables = set.variables();
    let tab = app.tabs.iter().find(|t| t.data == id);
    tab.into_iter().flat_map(|t| t.picked.rows()).filter_map(|v| variables.get(v)).filter(|v| fits(&v.variable)).map(|v| v.variable.name.clone()).collect()
}

/// Whether two variables, or new ones, may have the same name.
fn new_name(text: &str) -> Option<String> {
    Some(mimamsa_data::tidy(text)).filter(|t| !t.is_empty())
}

/// What to pass on for a field that may stay empty.
fn or_null(text: &str) -> Value {
    new_name(text).map_or(Value::Null, Value::String)
}

/// Arguments without the ones that are `null`: those are left out.
fn arguments(value: Value) -> Value {
    let Value::Object(mut fields) = value else { return value };
    fields.retain(|_, v| !v.is_null());
    Value::Object(fields)
}

/// Where rows are chosen from: all, the filtered ones, or a group.
pub(super) fn which_text(app: &App, id: u64, which: &crate::tabs::Which) -> String {
    match (&which.group, which.filtered) {
        (Some(group), _) => group.clone(),
        (None, true) => format!("Filtered rows ({})", app.tabs.iter().find(|t| t.data == id).map_or(0, |t| t.rows.len())),
        (None, false) => "All rows".into(),
    }
}

/// Chooses which rows count. True if that changed.
pub(super) fn choose_rows(app: &App, ui: &mut egui::Ui, salt: &str, id: u64, which: &mut crate::tabs::Which) -> bool {
    use crate::tabs::Which;
    let before = which.clone();
    let filtered = app.tabs.iter().any(|t| t.data == id && !t.filter.is_empty());
    let groups: Vec<String> = app.set(id).map(|s| s.groups().iter().map(|g| g.name.clone()).collect()).unwrap_or_default();
    ui::select(ui.scope_id().with(("rows", salt)), "Rows").selected_text(which_text(app, id, which)).width(ui::width::INPUT_SM).truncate().show_ui(ui, |ui| {
        ui.selectable_value(which, Which::default(), "All rows");
        if filtered || which.filtered {
            let these = Which { filtered: true, group: None };
            let text = which_text(app, id, &these);
            ui.selectable_value(which, these, text);
        }
        for group in groups {
            ui.selectable_value(which, Which { group: Some(group.clone()), filtered: false }, group);
        }
    });
    *which != before
}

/// `which` as the arguments of a command.
pub(super) fn which_arguments(which: &crate::tabs::Which, mut arguments: Value) -> Value {
    if let Some(group) = &which.group {
        arguments["group"] = json!(group);
    }
    if which.filtered {
        arguments["filtered"] = json!(true);
    }
    arguments
}

/// What the window's data is, for the drafts that need it.
fn subject_data(app: &mut App, dialog: Dialog) -> Option<(u64, Arc<Data>)> {
    let id = *app.drafts.on.get(&dialog)?;
    Some((id, app.answers(id).ok()?))
}
