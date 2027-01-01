//! The left sidebar while it shows models: the project's models, and the
//! variables that can be dragged into the one in front.

use std::collections::HashMap;

use mimamsa_data::Scale;
use mimamsa_model::Kind;
use mimamsa_ui::{self as ui, GRID_ROW, IconRow, space};
use serde_json::json;

use super::actions::{COPY_MODEL, EXPORT_MODEL, FROM_NAMES, NEW_MODEL, RENAME_MODEL};
use super::canvas::Carried;
use super::fields::scale_icon;
use super::sidebar::{MANY, heading};
use super::title;
use crate::app::App;
use crate::project::ModelSet;

enum Line {
    Heading { id: &'static str, title: &'static str, count: usize },
    Model(usize),
    Search,
    Variable(usize),
}

/// A variable that can become an indicator.
struct Free {
    name: String,
    scale: Scale,
    /// What it asks, or the construct that has it already.
    note: String,
    used: bool,
}

impl App {
    pub(super) fn models_list(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &self.project else {
            title(ui, "", "Models", |_| {});
            ui.add_space(space::S);
            ui.label(ui::hint("Open a project, or import a file to start one."));
            return;
        };
        let (name, document) = (project.name(), project.document.clone());
        let open = self.board().map(|b| b.model);
        title(ui, "", &name, |ui| {
            let actions = if open.is_some() { [Some(&NEW_MODEL), Some(&FROM_NAMES)] } else { [Some(&NEW_MODEL), None] };
            for action in actions.into_iter().flatten() {
                if ui::row_icon(ui, action.icon, action.title).clicked() {
                    self.press(action);
                }
            }
        });
        let words_id = ui.scope_id().with("words");
        let mut words: String = ui.data(|d| d.get_temp(words_id)).unwrap_or_default();
        let model = open.and_then(|id| document.model(id));
        let data = model.and_then(|m| m.data).filter(|id| document.get(*id).is_some());
        let free = model.zip(data).map(|(m, data)| self.free_variables(m, data)).unwrap_or_default();

        let mut lines = vec![Line::Heading { id: "list-models", title: "Models", count: document.models.len() }];
        if ui::is_open("list-models", true) {
            lines.extend((0..document.models.len()).map(Line::Model));
        }
        if !free.is_empty() {
            lines.push(Line::Heading { id: "list-indicators", title: "Indicators", count: free.len() });
            if ui::is_open("list-indicators", true) {
                if free.len() > MANY {
                    lines.push(Line::Search);
                }
                let wanted = words.to_lowercase();
                let has = |v: &Free| wanted.split_whitespace().all(|w| v.name.to_lowercase().contains(w) || v.note.to_lowercase().contains(w));
                lines.extend(free.iter().enumerate().filter(|(_, v)| wanted.is_empty() || has(v)).map(|(at, _)| Line::Variable(at)));
            }
        }
        if document.models.is_empty() {
            ui.add_space(space::S);
            ui.add(egui::Label::new(ui::hint("A model says which variables measure what, and what leads to what.")).wrap());
            ui.add_space(space::S);
            self.large(ui, &NEW_MODEL);
            return;
        }
        ui::Scroll::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui::virtual_rows(ui, GRID_ROW, lines.len(), |ui, i| match &lines[i] {
                Line::Heading { id, title, count } => heading(ui, id, title, *count),
                Line::Search => drop(ui::search_field(ui, &mut words, "Search indicators", f32::INFINITY)),
                Line::Model(at) => self.model_row(ui, &document.models[*at]),
                Line::Variable(at) => self.free_row(ui, &free, *at),
            });
        });
        ui.data_mut(|d| d.insert_temp(words_id, words));
    }

    /// The variables of a model's data, in their order.
    fn free_variables(&mut self, model: &ModelSet, data: u64) -> Vec<Free> {
        let mut homes: HashMap<&str, &str> = HashMap::new();
        for c in &model.model.constructs {
            for i in &c.indicators {
                homes.entry(&i.name).or_insert(&c.name);
            }
        }
        let one = |name: &str, scale: Scale, label: &str| {
            let home = homes.get(name);
            Free { name: name.into(), scale, note: home.map_or(label, |h| *h).into(), used: home.is_some() }
        };
        let Some(document) = self.project.as_ref().map(|p| p.document.clone()) else { return Vec::new() };
        let Some(set) = document.get(data) else { return Vec::new() };
        if set.is_matrix() {
            let Ok(matrix) = self.project_mut().and_then(|p| p.matrix(data)) else { return Vec::new() };
            return matrix.names.iter().map(|n| one(n, Scale::Metric, "")).collect();
        }
        set.variables().iter().map(|v| one(&v.variable.name, v.variable.scale, &v.variable.label)).collect()
    }

    fn model_row(&mut self, ui: &mut egui::Ui, set: &ModelSet) {
        let open = self.board().is_some_and(|b| b.model == set.id);
        let row = ui::icon_row(ui, IconRow { icon: "waypoints", text: &set.name, note: set.model.kind.name(), selected: open, ..Default::default() });
        if row.clicked() {
            self.ask("open_model", json!({ "model": set.name }));
            if open {
                // Pressed again: back to what is known about the model as a whole.
                self.ask("select_in_model", json!({ "parts": {} }));
            }
        }
        row.context_menu(|ui| {
            if !open && ui.button(ui::icons::with("folder-open", "Open")).clicked() {
                self.ask("open_model", json!({ "model": set.name }));
            }
            if open {
                self.menu(ui, &[&RENAME_MODEL, &EXPORT_MODEL, &COPY_MODEL]);
            }
            let other = if set.model.kind == Kind::PlsSem { Kind::CbSem } else { Kind::PlsSem };
            if ui.button(ui::icons::with("copy", &format!("Copy for {}", other.name()))).clicked() {
                self.ask("copy_model", json!({ "model": set.name, "name": self.copy_name(set, other), "kind": other }));
            }
            if ui.button(ui::icons::with("trash-2", "Delete")).clicked() {
                self.ask("delete_model", json!({ "model": set.name }));
            }
        });
    }

    /// "Loyalty (CB-SEM)", unless that is taken.
    fn copy_name(&self, set: &ModelSet, kind: Kind) -> String {
        let wanted = format!("{} ({})", set.name, kind.name());
        self.project.as_ref().and_then(|p| p.document.new_model_name(None, &wanted).ok()).unwrap_or(wanted)
    }

    fn free_row(&mut self, ui: &mut egui::Ui, free: &[Free], at: usize) {
        let v = &free[at];
        let Some(board) = self.board_mut() else { return };
        let text = v.scale == Scale::Text;
        let row = ui::icon_row(ui, IconRow { icon: scale_icon(v.scale), text: &v.name, note: &v.note, selected: board.variables.has(at), weak: v.used || text, drags: true, ..Default::default() });
        if row.clicked() {
            board.variables.press(at, ui.input(|i| i.modifiers));
        }
        if (row.drag_started() || row.secondary_clicked()) && !board.variables.has(at) {
            board.variables = ui::Picked::one(at);
        }
        let names = || -> Vec<String> { board.variables.rows().filter_map(|n| free.get(n)).map(|v| v.name.clone()).collect() };
        if row.drag_started() {
            row.dnd_set_drag_payload(Carried(names()));
        }
        let (names, picked) = (if row.context_menu_opened() { names() } else { Vec::new() }, board.picked.constructs.clone());
        row.context_menu(|ui| {
            if ui.button(ui::icons::with("circle-plus", "Make a construct")).clicked() {
                self.ask("add_constructs", json!({ "constructs": [{ "indicators": names }] }));
            }
            if let [construct] = picked.as_slice()
                && ui.button(ui::icons::with("plus", &format!("Add to {construct}"))).clicked()
            {
                self.ask("add_indicators", json!({ "construct": construct, "indicators": names }));
            }
        });
    }
}
