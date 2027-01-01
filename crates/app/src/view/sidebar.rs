//! The strip of icons at the left edge, and the sidebar next to it.

use mimamsa_data::{count, grouped};
use mimamsa_ui::{self as ui, GRID_ROW, IconRow, control::BTN_TOOLBAR, space};
use serde_json::json;

use super::actions::{ABOUT, ADD_GROUP, DATA, IMPORT, MODELS, NEW_PROJECT, PROJECTS, RENAME_DATA, RESULTS, SAVE_ROWS, SETTINGS};
use super::fields::{scale_icon, search};
use super::{side_frame, title};
use crate::app::{App, Dialog};
use crate::settings::View;
use crate::when;

const STRIP: f32 = BTN_TOOLBAR + 2.0 * space::S + space::XS;
const NARROWEST: f32 = 150.0;
/// More variables than this get a search field.
pub(super) const MANY: usize = 15;

/// A line in the list of a project's data.
enum Line {
    Heading { id: &'static str, title: &'static str, count: usize },
    Data(usize),
    Group(usize),
    Variable(usize),
    Search,
}

impl App {
    pub(super) fn strip(&mut self, ui: &mut egui::Ui) {
        let frame = ui::top_bar_frame(ui.style()).inner_margin(egui::Margin::symmetric(space::S as i8 + 1, space::S as i8));
        ui::left_panel("strip").frame(frame).resizable(false).default_size(STRIP).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S;
            for action in [&PROJECTS, &DATA, &MODELS, &RESULTS] {
                let r = self.tool(ui, action);
                if action.is_on(self) == Some(true) {
                    let edge = ui.max_rect().left() - space::S;
                    ui.painter().rect_filled(egui::Rect::from_x_y_ranges(edge..=edge + 2.0, r.rect.y_range()), 1.0, ui::color::accent_indicator(ui));
                }
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                self.tool(ui, &SETTINGS);
                self.tool(ui, &ABOUT);
            });
        });
    }

    pub(super) fn left(&mut self, ui: &mut egui::Ui) {
        if !self.sides()[0] {
            return;
        }
        let frame = side_frame(ui);
        let panel = ui::left_panel("left").frame(frame).default_size(self.settings.left.width).min_size(NARROWEST);
        let shown = panel.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            match self.settings.view {
                View::Projects => self.projects_list(ui),
                View::Data => self.data_list(ui),
                View::Models => self.models_list(ui),
                View::Results => self.results_list(ui),
            }
        });
        self.widened(ui.ctx(), |s| &mut s.left, shown.response.rect.width());
    }

    fn projects_list(&mut self, ui: &mut egui::Ui) {
        title(ui, "", "Projects", |ui| {
            if ui::row_icon(ui, NEW_PROJECT.icon, NEW_PROJECT.title).clicked() {
                self.press(&NEW_PROJECT);
            }
        });
        let folder = self.projects_folder();
        self.shelf.look(&folder);
        // Others may add projects in the meantime.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(3));
        if self.shelf.list.is_empty() {
            ui.add_space(space::S);
            ui.label(ui::hint("No projects yet."));
            return;
        }
        let open = self.project.as_ref().map(|p| p.folder().to_path_buf());
        let list: Vec<(String, String, String, bool)> = self.shelf.list.iter().map(|p| (p.name.clone(), when::ago(p.changed), p.data.join(", "), open.as_ref() == Some(&p.folder))).collect();
        ui::Scroll::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui::virtual_rows(ui, GRID_ROW, list.len(), |ui, i| {
                let (name, changed, data, open) = &list[i];
                let row = ui::icon_row(ui, IconRow { icon: if *open { "folder-open" } else { "folder" }, text: name, note: changed, selected: *open, ..Default::default() });
                let row = if data.is_empty() { row } else { row.on_hover_text(data) };
                if row.clicked() && !open {
                    self.ask("open_project", json!({ "project": name }));
                }
                row.context_menu(|ui| {
                    if !open && ui.button(ui::icons::with("folder-open", "Open")).clicked() {
                        self.ask("open_project", json!({ "project": name }));
                    }
                    if ui.button(ui::icons::with("pencil", "Rename…")).clicked() {
                        self.rename_or_delete(Dialog::RenameProject, name);
                    }
                    if ui.button(ui::icons::with("trash-2", "Delete…")).clicked() {
                        self.rename_or_delete(Dialog::DeleteProject, name);
                    }
                    if *open && ui.button(ui::icons::with("x", "Close")).clicked() {
                        self.ask("close_project", json!({}));
                    }
                });
            });
        });
    }

    /// The open project's data, and the groups and variables of the data in front.
    fn data_list(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &self.project else {
            title(ui, "", "Data", |_| {});
            ui.add_space(space::S);
            ui.label(ui::hint("Open a project, or import a file to start one."));
            return;
        };
        let (name, document) = (project.name(), project.document.clone());
        title(ui, "", &name, |ui| {
            if ui::row_icon(ui, IMPORT.icon, IMPORT.title).clicked() {
                self.press(&IMPORT);
            }
        });
        let open = self.tab().map(|t| t.data);
        let set = open.and_then(|id| document.get(id));
        let (groups, variables) = set.map_or((&[][..], &[][..]), |s| (s.groups(), s.variables()));
        let words_id = ui.scope_id().with("words");
        let mut words: String = ui.data(|d| d.get_temp(words_id)).unwrap_or_default();
        let mut lines = Vec::new();
        let mut section = |id: &'static str, title: &'static str, count: usize, add: &mut dyn FnMut(&mut Vec<Line>)| {
            lines.push(Line::Heading { id, title, count });
            if ui::is_open(id, true) {
                add(&mut lines);
            }
        };
        section("list-data", "Data", document.data.len(), &mut |l| l.extend((0..document.data.len()).map(Line::Data)));
        if !groups.is_empty() {
            section("list-groups", "Groups", groups.len(), &mut |l| l.extend((0..groups.len()).map(Line::Group)));
        }
        if !variables.is_empty() {
            section("list-variables", "Variables", variables.len(), &mut |l| {
                if variables.len() > MANY {
                    l.push(Line::Search);
                }
                l.extend(search(variables, &words, |_| true).into_iter().map(Line::Variable));
            });
        }
        let data = set.map(|s| s.name.clone()).unwrap_or_default();
        ui::Scroll::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui::virtual_rows(ui, GRID_ROW, lines.len(), |ui, i| match &lines[i] {
                Line::Heading { id, title, count } => heading(ui, id, title, *count),
                Line::Search => drop(ui::search_field(ui, &mut words, "Search variables", f32::INFINITY)),
                Line::Data(at) => self.data_row(ui, &document.data[*at]),
                Line::Group(at) => {
                    let group = &groups[*at];
                    let picked = self.tab().is_some_and(|t| t.page == crate::tabs::Page::Groups && t.group.has(*at));
                    let rows = self.tab().and_then(|t| t.counts.get(&group.name)).map_or_else(String::new, |(_, _, n)| grouped(*n));
                    let row = ui::icon_row(ui, IconRow { icon: "users", text: &group.name, note: &rows, selected: picked, ..Default::default() });
                    let (asked, mut change) = (super::pages::Asked::default(), false);
                    row.context_menu(|ui| change = super::pages::offered_of_group(ui, &asked, &data, group));
                    self.ask_all(asked);
                    if row.clicked() || change {
                        self.ask("open_data", json!({ "data": data, "page": "groups" }));
                        if let Some(tab) = self.tabs.iter_mut().find(|t| Some(t.data) == open) {
                            tab.group = ui::Picked::one(*at);
                            tab.groups.reveal(Some(*at), None);
                        }
                    }
                    if change {
                        self.ask("open_dialog", json!({ "dialog": Dialog::ChangeGroup }));
                    }
                }
                Line::Variable(at) => self.variable_row(ui, *at, &variables[*at].variable),
            });
        });
        ui.data_mut(|d| d.insert_temp(words_id, words));
    }

    fn data_row(&mut self, ui: &mut egui::Ui, set: &crate::project::DataSet) {
        let open = self.tab().is_some_and(|t| t.data == set.id);
        let (icon, note) = match &set.holds {
            crate::project::Holds::Answers { rows, .. } => ("table-2", grouped(*rows)),
            crate::project::Holds::Matrix { .. } => ("grid-3x3", "Matrix".into()),
        };
        let row = ui::icon_row(ui, IconRow { icon, text: &set.name, note: &note, selected: open, ..Default::default() }).on_hover_text(&set.source);
        if row.clicked() {
            self.ask("open_data", json!({ "data": set.name }));
            if open {
                // Pressed again: back to what is known about the data as a whole.
                self.ask("select_variables", json!({ "data": set.name, "variables": [] }));
            }
        }
        row.context_menu(|ui| {
            if ui.button(ui::icons::with("folder-open", "Open")).clicked() {
                self.ask("open_data", json!({ "data": set.name }));
            }
            if open {
                self.menu(ui, if set.is_matrix() { &[&RENAME_DATA] } else { &[&RENAME_DATA, &SAVE_ROWS, &ADD_GROUP] });
            }
            if ui.button(ui::icons::with("trash-2", "Delete")).clicked() {
                self.ask("delete_data", json!({ "data": set.name }));
            }
        });
    }

    fn variable_row(&mut self, ui: &mut egui::Ui, at: usize, v: &mimamsa_data::Variable) {
        // On the page of the groups, what is selected are groups.
        let picked = self.tab().is_some_and(|t| t.page != crate::tabs::Page::Groups && t.picked.has(at));
        let row = ui::icon_row(ui, IconRow { icon: scale_icon(v.scale), text: &v.name, note: &v.label, selected: picked, ..Default::default() });
        if row.clicked() {
            let keys = ui.input(|i| i.modifiers);
            if let Some(tab) = self.tab_mut() {
                tab.picked.press(at, keys);
                tab.cells.select_none();
                tab.list.reveal(Some(at), None);
                tab.cells.reveal(None, Some(at + 1));
            }
            ui.ctx().request_repaint();
        }
        row.context_menu(|ui| self.variable_menu(ui, at));
    }

    /// What can be done with a variable, and with those selected with it.
    pub(super) fn variable_menu(&mut self, ui: &mut egui::Ui, at: usize) {
        use super::actions::{COMBINE, DUMMIES, RECODE, REVERSE};
        if let Some(tab) = self.tab_mut()
            && !tab.picked.has(at)
        {
            tab.picked = ui::Picked::one(at);
            tab.cells.select_none();
        }
        self.menu(ui, &[&REVERSE, &RECODE, &COMBINE, &DUMMIES]);
        ui.separator();
        let names = self.picked_names();
        let text = if names.len() == 1 { "Delete".into() } else { format!("Delete {}", count(names.len(), "variable", "variables")) };
        if ui.button(ui::icons::with("trash-2", &text)).clicked() {
            self.ask("delete_variables", json!({ "variables": names }));
        }
    }

    /// The names of the selected variables of the data in front.
    pub(super) fn picked_names(&self) -> Vec<String> {
        let Some(tab) = self.tab() else { return Vec::new() };
        let Ok(set) = self.set(tab.data) else { return Vec::new() };
        tab.picked.rows().filter_map(|v| set.variables().get(v)).map(|v| v.variable.name.clone()).collect()
    }
}

/// A heading that folds what is below it.
pub(super) fn heading(ui: &mut egui::Ui, id: &str, title: &str, count: usize) {
    let open = ui::is_open(id, true);
    let row = ui::icon_row(ui, IconRow { icon: if open { "chevron-down" } else { "chevron-right" }, text: title, note: &grouped(count), weak: true, ..Default::default() });
    ui::names::name_fold(ui, &row, open, title);
    if row.clicked() {
        ui::set_open(id, !open);
    }
}
