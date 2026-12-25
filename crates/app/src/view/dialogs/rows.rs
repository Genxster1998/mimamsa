//! Pop-up windows for filtering and sorting rows, and for groups.

use std::sync::Arc;

use mimamsa_data::{Data, Scale, SortBy};
use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::{Subject, arguments, heading, new_name, picked};
use crate::app::{App, Dialog};
use crate::view::fields::{self, Draft, choose_variables, pick_variable, typed_number};

#[derive(Default)]
pub(super) struct Drafts {
    filter: Vec<Draft>,
    sort: Vec<SortBy>,
    /// For adding a group, and for changing one.
    new: Group,
    old: Group,
    groups_from: Vec<String>,
    at_least: String,
}

#[derive(Default)]
struct Group {
    /// The name it has.
    of: String,
    name: String,
    conditions: Vec<Draft>,
}

impl App {
    pub(super) fn prepare_rows(&mut self, dialog: Dialog) -> Result<(), String> {
        let id = self.chosen(&None)?;
        // Starts with the variables that are selected.
        let (some, few) = (picked(self, id, |_| true), picked(self, id, |v| v.scale != Scale::Metric));
        let start = || some.first().map_or_else(Draft::default, |name| Draft::new(name));
        let tab = self.tab_for(id)?;
        let (filter, sort) = (tab.filter.iter().map(Draft::of).collect::<Vec<_>>(), tab.sort.clone());
        let group = tab.group.rows().next();
        let group = group.and_then(|at| self.set(id).ok()?.groups().get(at).cloned());
        let d = &mut self.drafts.rows;
        match dialog {
            Dialog::FilterRows => d.filter = if filter.is_empty() { vec![start()] } else { filter },
            Dialog::SortRows => d.sort = if sort.is_empty() { vec![SortBy { variable: some.first().cloned().unwrap_or_default(), descending: false }] } else { sort },
            Dialog::AddGroup => d.new = Group { conditions: vec![start()], ..Group::default() },
            Dialog::ChangeGroup => {
                let group = group.ok_or("Select a group on the page with the groups first.")?;
                d.old = Group { of: group.name.clone(), name: group.name.clone(), conditions: fields::drafts_of(&group) };
            }
            _ => (d.groups_from, d.at_least) = (few, String::new()),
        }
        Ok(())
    }

    pub(super) fn filter_dialog(&mut self, ctx: &egui::Context, on: &Subject, data: &Arc<Data>) {
        self.sheet(ctx, Dialog::FilterRows, "funnel", format!("Filter rows of {}", on.name()), ui::width::MODAL_LG, |app, ui| {
            ui.label("Show only rows for which all of this is true:");
            ui.add_space(space::S);
            let mut drafts = std::mem::take(&mut app.drafts.rows.filter);
            let conditions = app.edit_conditions(ui, on.id, data, on.set().variables(), &mut drafts);
            app.drafts.rows.filter = drafts;
            let ready = conditions.map(|c| ("filter_data", json!({ "data": on.name(), "conditions": c })));
            app.end_with(ui, Dialog::FilterRows, "Show these rows", false, ready, |app, ui| {
                let filtered = app.tabs.iter().any(|t| t.data == on.id && !t.filter.is_empty());
                if filtered && ui.button("Show all rows").clicked() {
                    app.ask_from(Some(Dialog::FilterRows), "filter_data", json!({ "data": on.name(), "conditions": [] }));
                }
            });
        });
    }

    pub(super) fn sort_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::SortRows, "arrow-down-up", format!("Sort rows of {}", on.name()), ui::width::MODAL_MD, |app, ui| {
            let keys = &mut app.drafts.rows.sort;
            let (mut gone, mut up) = (None, None);
            let several = keys.len() > 1;
            for (i, by) in keys.iter_mut().enumerate() {
                let n = i + 1;
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(52.0, ui::ROW), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(52.0);
                        ui.label(ui::field_label(if i == 0 { "By" } else { "Then by" }));
                    });
                    let id = ui.scope_id().with(("sort", i));
                    pick_variable(ui, id, &format!("Sort by, {n}"), 170.0, on.set().variables(), &mut by.variable, |_| true);
                    ui::segmented(ui, &format!("Order {n}"), &mut by.descending, &[(false, "Lowest first"), (true, "Highest first")]);
                    if several && ui::row_icon_if(ui, i > 0, "arrow-up", &format!("Move {n} up")).clicked() {
                        up = Some(i);
                    }
                    if ui::row_icon(ui, "x", &format!("Remove {n}")).clicked() {
                        gone = Some(i);
                    }
                });
            }
            if let Some(i) = up {
                keys.swap(i, i - 1);
            }
            if let Some(i) = gone {
                keys.remove(i);
            }
            if ui.button(ui::icons::with("plus", "Add variable")).clicked() {
                keys.push(SortBy::default());
            }
            let ready = if keys.iter().any(|k| k.variable.is_empty()) { Err("Choose a variable.".into()) } else { Ok(("sort_data", json!({ "data": on.name(), "by": keys }))) };
            let action = if keys.is_empty() { "Use the file's order" } else { "Sort" };
            app.end(ui, Dialog::SortRows, action, false, ready);
        });
    }

    pub(super) fn group_dialog(&mut self, ctx: &egui::Context, dialog: Dialog, on: &Subject, data: &Arc<Data>) {
        let new = dialog == Dialog::AddGroup;
        let title = if new { format!("Add a group to {}", on.name()) } else { format!("Change {}", self.drafts.rows.old.of) };
        self.sheet(ctx, dialog, if new { "user-plus" } else { "pencil" }, title, ui::width::MODAL_LG, |app, ui| {
            let mut group = std::mem::take(if new { &mut app.drafts.rows.new } else { &mut app.drafts.rows.old });
            ui.add(ui::TextEdit::singleline(&mut group.name).name("Name of the group").hint_text("Name of the group").desired_width(f32::INFINITY));
            heading(ui, "Rows belong to it if all of this is true:");
            let conditions = app.edit_conditions(ui, on.id, data, on.set().variables(), &mut group.conditions);
            let ready = conditions.and_then(|conditions| {
                let name = new_name(&group.name).ok_or("Give the group a name.")?;
                if conditions.is_empty() {
                    return Err("Add a condition.".into());
                }
                Ok(match new {
                    true => ("add_group", json!({ "data": on.name(), "name": name, "conditions": conditions })),
                    false => ("change_group", json!({ "data": on.name(), "group": group.of, "new_name": name, "conditions": conditions })),
                })
            });
            *(if new { &mut app.drafts.rows.new } else { &mut app.drafts.rows.old }) = group;
            app.end(ui, dialog, if new { "Add group" } else { "Save group" }, false, ready);
        });
    }

    pub(super) fn make_groups_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::MakeGroups, "users", format!("Make groups in {}", on.name()), ui::width::MODAL_MD, |app, ui| {
            let d = &mut app.drafts.rows;
            ui.label("Makes a group for each answer. With several variables, for each combination of their answers.");
            ui.add_space(space::S);
            choose_variables(ui, "groups", on.set().variables(), &mut d.groups_from, |_| true);
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                ui.label(ui::field_label("Only groups with at least this many rows"));
                fields::number_field(ui, "Fewest rows of a group", &mut d.at_least, "1");
            });
            let ready = typed_number("The number of rows", &d.at_least).and_then(|least| {
                if d.groups_from.is_empty() {
                    return Err("Choose at least one variable.".into());
                }
                let least = least.map(|n| n.max(1.0) as usize);
                Ok(("make_groups", arguments(json!({ "data": on.name(), "variables": d.groups_from, "at_least": least }))))
            });
            app.end(ui, Dialog::MakeGroups, "Make groups", false, ready);
        });
    }
}
