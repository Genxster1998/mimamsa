//! What the middle shows while nothing is open.

use mimamsa_data::count;
use mimamsa_ui::{self as ui, IconRow, space};
use serde_json::json;

use super::actions::{Action, EXAMPLE, IMPORT, NEW_MODEL, NEW_PROJECT};
use super::results::results_icon;
use crate::app::App;
use crate::when;

/// How many projects are offered.
const FEW: usize = 8;

impl App {
    /// The first page: how to begin, and what was done before.
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui) {
        let folder = self.projects_folder();
        self.shelf.look(&folder);
        let mut recent: Vec<_> = self.shelf.list.iter().map(|p| (p.changed, p.name.clone(), p.data.len())).collect();
        recent.sort_by_key(|p| std::cmp::Reverse(p.0));
        recent.truncate(FEW);
        column(ui, |ui| {
            ui.label(ui::strong("Mimamsa", 22.0));
            ui.label(ui::hint("Path models and statistics, free and open source."));
            ui.add_space(space::L);
            for action in [&IMPORT, &NEW_PROJECT, &EXAMPLE] {
                self.large(ui, action);
            }
            if !recent.is_empty() {
                ui.add_space(space::L);
                ui.label(ui::field_label("Recent projects"));
                ui.add_space(space::S);
                for (changed, name, sets) in recent {
                    let note = if sets == 0 { when::ago(changed) } else { format!("{} · {}", count(sets, "data file", "data files"), when::ago(changed)) };
                    if ui::icon_row(ui, IconRow { icon: "folder", text: &name, note: &note, ..Default::default() }).clicked() {
                        self.ask("open_project", json!({ "project": name }));
                    }
                }
            }
        });
    }

    /// The project is open, but nothing in it.
    pub(super) fn no_data(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &self.project else { return };
        let (name, document) = (project.name(), project.document.clone());
        column(ui, |ui| {
            ui.add(egui::Label::new(ui::strong(name, ui::size::TITLE)).truncate());
            if document.data.is_empty() {
                ui.label(ui::hint("There is no data in this project yet. You can also drop a file here."));
                ui.add_space(space::L);
                self.large(ui, &IMPORT);
                self.large(ui, &NEW_MODEL);
            }
            ui.add_space(space::M);
            for set in document.data.iter().take(FEW) {
                let icon = if set.is_matrix() { "grid-3x3" } else { "table-2" };
                if ui::icon_row(ui, IconRow { icon, text: &set.name, note: &set.source, ..Default::default() }).clicked() {
                    self.ask("open_data", json!({ "data": set.name }));
                }
            }
            for set in document.models.iter().take(FEW) {
                if ui::icon_row(ui, IconRow { icon: "waypoints", text: &set.name, note: set.model.kind.name(), ..Default::default() }).clicked() {
                    self.ask("open_model", json!({ "model": set.name }));
                }
            }
            for set in document.results.iter().rev().take(FEW) {
                if ui::icon_row(ui, IconRow { icon: results_icon(set), text: &set.name, note: &when::ago(set.when()), ..Default::default() }).clicked() {
                    self.ask("open_results", json!({ "results": set.name }));
                }
            }
        });
    }

    pub(super) fn large(&mut self, ui: &mut egui::Ui, action: &'static Action) {
        self.large_as(ui, action, action.title);
    }

    /// The same with words of its own.
    pub(super) fn large_as(&mut self, ui: &mut egui::Ui, action: &'static Action, title: &str) {
        let keys = if action.keys.is_empty() { String::new() } else { ui::icons::shortcut(action.keys) };
        let button = egui::Button::new(ui::icons::with(action.icon, title)).shortcut_text(keys).min_size(egui::vec2(ui.available_width(), ui::control::ROW_TALL));
        let lacks = self.lacks(action);
        if ui.add_enabled(lacks.is_none(), button).on_disabled_hover_text(lacks.unwrap_or_default()).clicked() {
            self.press(action);
        }
        ui.add_space(space::S);
    }
}

/// A narrow column in the middle, a little above the centre.
fn column(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let room = ui.available_rect_before_wrap();
    let width = ui::width::INPUT_LG.min(room.width() - 2.0 * space::L).max(0.0);
    let top = room.top() + (room.height() * 0.16).max(space::L);
    let at = egui::Rect::from_min_max(egui::pos2(room.center().x - width / 2.0, top), egui::pos2(room.center().x + width / 2.0, room.bottom()));
    let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("column").max_rect(at).layout(egui::Layout::top_down(egui::Align::Min)));
    ui::Scroll::vertical().show(&mut inner, |ui| {
        ui.spacing_mut().item_spacing.y = space::XS;
        add(ui);
    });
    ui.allocate_rect(room, egui::Sense::hover());
}
