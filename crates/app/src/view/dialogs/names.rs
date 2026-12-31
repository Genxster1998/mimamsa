//! Pop-up windows for new names, and the question before a project is deleted.

use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::{Subject, arguments, choose_rows, heading, new_name, or_null, picked, which_arguments};
use crate::app::{App, Dialog};
use crate::project::{folder_name, free_name};
use crate::settings::shortened;
use crate::tabs::Which;

#[derive(Default)]
pub(super) struct Drafts {
    project: String,
    /// The project that gets another name.
    of: String,
    new_name: String,
    /// The project that the question is about.
    delete: String,
    data: String,
    rows: String,
    which: Which,
    only_picked: bool,
}

impl App {
    pub(super) fn prepare_name(&mut self, dialog: Dialog) {
        let folder = self.projects_folder();
        let open = self.project.as_ref().map(|p| p.name()).unwrap_or_default();
        let id = self.drafts.on.get(&dialog).copied();
        let data = id.and_then(|id| self.set(id).ok()).map(|d| d.name.clone()).unwrap_or_default();
        let filtered = self.tab().is_some_and(|t| !t.filter.is_empty());
        let d = &mut self.drafts.names;
        match dialog {
            Dialog::NewProject => d.project = free_name(&folder, "Project"),
            Dialog::RenameProject => (d.of, d.new_name) = (open.clone(), open),
            Dialog::DeleteProject => d.delete = open,
            Dialog::RenameData => d.data = data,
            Dialog::SaveRows => (d.rows, d.which, d.only_picked) = (String::new(), Which { filtered, group: None }, false),
            _ => {}
        }
    }

    /// The same for a project that isn't open.
    pub(in crate::view) fn rename_or_delete(&mut self, dialog: Dialog, project: &str) {
        self.drafts.problem(dialog, None);
        let d = &mut self.drafts.names;
        if dialog == Dialog::DeleteProject {
            d.delete = project.into();
        } else {
            (d.of, d.new_name) = (project.into(), project.into());
        }
        self.bring_up(dialog);
    }

    pub(super) fn project_name(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let new = dialog == Dialog::NewProject;
        let title = if new { "New project".into() } else { format!("Rename {}", self.drafts.names.of) };
        self.sheet(ctx, dialog, if new { "folder-plus" } else { "pencil" }, title, ui::width::MODAL_SM, |app, ui| {
            let d = &mut app.drafts.names;
            let text = if new { &mut d.project } else { &mut d.new_name };
            name_field(ui, "Name of the project", text);
            let (text, of) = (text.clone(), d.of.clone());
            let folder = app.projects_folder();
            ui.label(ui::hint(format!("In {}", shortened(&folder))));
            let ready = folder_name(&text).and_then(|name| {
                let same = !new && name == of;
                if folder.join(&name).exists() && (new || !name.eq_ignore_ascii_case(&of)) && !same {
                    return Err("There is a project of this name.".into());
                }
                Ok(if new { ("create_project", json!({ "name": name })) } else { ("rename_project", json!({ "project": of, "new_name": name })) })
            });
            app.end(ui, dialog, if new { "Create project" } else { "Rename" }, true, ready);
        });
    }

    pub(super) fn delete_project(&mut self, ctx: &egui::Context) {
        let of = self.drafts.names.delete.clone();
        let answer = ui::confirm(ctx, "delete_project", "trash-2", &format!("Delete {of}?"), "Move to Trash", true, |ui| {
            ui.label("The project's folder goes to the Trash, with all its data. The files that were imported stay where they are.");
        });
        if let Some(yes) = answer {
            self.ask("close_dialog", json!({ "dialog": Dialog::DeleteProject }));
            if yes {
                self.ask("delete_project", json!({ "project": of }));
            }
        }
    }

    pub(super) fn rename_data(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::RenameData, "pencil", format!("Rename {}", on.name()), ui::width::MODAL_SM, |app, ui| {
            let text = &mut app.drafts.names.data;
            name_field(ui, "Name of the data", text);
            let ready = match new_name(text) {
                Some(name) => Ok(("rename_data", json!({ "data": on.name(), "new_name": name }))),
                None => Err("Give the data a name.".into()),
            };
            app.end(ui, Dialog::RenameData, "Rename", true, ready);
        });
    }

    pub(super) fn save_rows_dialog(&mut self, ctx: &egui::Context, on: &Subject) {
        self.sheet(ctx, Dialog::SaveRows, "copy-plus", format!("Save rows of {} as new data", on.name()), ui::width::MODAL_SM, |app, ui| {
            let mut which = std::mem::take(&mut app.drafts.names.which);
            heading(ui, "Rows");
            choose_rows(app, ui, "save", on.id, &mut which);
            let some = picked(app, on.id, |_| true);
            let d = &mut app.drafts.names;
            d.which = which;
            if !some.is_empty() {
                ui.checkbox(&mut d.only_picked, format!("Only the {} selected variables", some.len()));
            }
            heading(ui, "Name");
            let hint = d.which.group.clone().unwrap_or_else(|| format!("{} (rows)", on.name()));
            ui.add(ui::TextEdit::singleline(&mut d.rows).name("Name of the new data").hint_text(hint).desired_width(f32::INFINITY));
            ui.add_space(space::XS);
            let chosen = if d.only_picked && !some.is_empty() { json!(some) } else { json!(null) };
            let given = which_arguments(&d.which, json!({ "data": on.name(), "name": or_null(&d.rows), "variables": chosen }));
            app.end(ui, Dialog::SaveRows, "Save as data", true, Ok(("save_rows_as_data", arguments(given))));
        });
    }
}

/// The only field of its window, ready to type in.
pub(super) fn name_field(ui: &mut egui::Ui, name: &str, text: &mut String) {
    let id = ui.scope_id().with(name);
    let field = ui.add(ui::TextEdit::singleline(text).id(id).name(name).desired_width(f32::INFINITY));
    // Once it opens. A press elsewhere takes the focus away for good.
    let opened = ui.ctx().cumulative_pass_nr();
    let seen: u64 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    if seen + 2 < opened {
        take_keyboard(ui, &field, text);
    }
    ui.data_mut(|d| d.insert_temp(id, opened));
}

/// Has what is typed go into this field, in place of the text in it.
pub(in crate::view) fn take_keyboard(ui: &egui::Ui, field: &egui::Response, text: &str) {
    field.request_focus();
    let mut state = egui::text_edit::TextEditState::load(ui.ctx(), field.id).unwrap_or_default();
    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
    state.cursor.set_char_range(Some(all));
    state.store(ui.ctx(), field.id);
}
