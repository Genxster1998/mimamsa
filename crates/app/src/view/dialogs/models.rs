//! Pop-up windows for models: a new one, another name, and a picture of it.

use mimamsa_model::{Kind, by_name};
use mimamsa_ui::{self as ui, space};
use serde_json::json;

use super::super::actions::MAKE_MODEL;
use super::files::Pick;
use super::names::name_field;
use super::{arguments, heading, new_name};
use crate::app::{App, Dialog};
use crate::image::Image;
use crate::procedures::Stored;
use crate::settings::{expanded, shortened};
use crate::stages::NO_REGRESSION;

#[derive(Default)]
pub(crate) struct Drafts {
    name: String,
    kind: Kind,
    /// The data a new model is for, by its name.
    data: Option<String>,
    from_names: bool,
    /// How many constructs that would give, for each data.
    alike: Vec<(String, usize)>,
    /// The model that is renamed or drawn, or the results that become one.
    of: u64,
    new_name: String,
    pub path: String,
    pub replace: bool,
    transparent: bool,
}

impl App {
    pub(super) fn prepare_model(&mut self, dialog: Dialog) -> Result<(), String> {
        if dialog == Dialog::NewModel {
            let data = self.chosen(&None).ok().or_else(|| self.project.as_ref().and_then(|p| p.document.data.first()).map(|d| d.id));
            let data = data.and_then(|id| self.set(id).ok()).map(|d| d.name.clone());
            let project = self.project_mut()?;
            let document = project.document.clone();
            let mut alike = Vec::new();
            for set in &document.data {
                let scales = project.scales(set.id).unwrap_or_default();
                let free = scales.iter().filter(|(_, s)| !matches!(s, mimamsa_data::Scale::Text | mimamsa_data::Scale::Categorical));
                alike.push((set.name.clone(), by_name(free.map(|(name, _)| name.as_str())).len()));
            }
            let kind = self.drafts.models.kind;
            self.drafts.models = Drafts { name: document.new_model_name(None, kind.name()).unwrap_or_default(), kind, data, alike, ..Drafts::default() };
            return Ok(());
        }
        if dialog == Dialog::MakeModelOfRegression {
            let id = self.chosen_result(&None)?;
            let how = self.result(id)?.how.procedure.as_ref().and_then(Stored::regression).ok_or(NO_REGRESSION)?;
            let name = self.project_mut()?.document.new_model_name(None, &format!("Model of {}", how.dependent))?;
            let d = &mut self.drafts.models;
            (d.of, d.name) = (id, name);
            return Ok(());
        }
        let id = self.chosen_model(&None)?;
        let name = self.model(id)?.name.clone();
        let folder = self.project_mut()?.folder().to_path_buf();
        let file: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
        let d = &mut self.drafts.models;
        d.of = id;
        if dialog == Dialog::RenameModel {
            d.new_name = name;
        } else {
            (d.path, d.replace) = (shortened(&folder.join(format!("{}.png", mimamsa_data::tidy(&file)))), false);
        }
        Ok(())
    }

    pub(super) fn new_model_dialog(&mut self, ctx: &egui::Context) {
        let Some(document) = self.project.as_ref().map(|p| p.document.clone()) else { return self.close_dialog(Some(Dialog::NewModel)) };
        self.sheet(ctx, Dialog::NewModel, "workflow", "New model", ui::width::MODAL_SM, |app, ui| {
            let d = &mut app.drafts.models;
            ui.label(ui::field_label("Method"));
            let before = d.kind;
            ui::segments(ui, "Method", |s| {
                for kind in Kind::ALL {
                    if s.add(d.kind == kind, kind.name()).clicked() {
                        d.kind = kind;
                    }
                }
            });
            // The suggested name follows the method.
            let suggested = |kind: Kind| document.new_model_name(None, kind.name()).unwrap_or_default();
            if before != d.kind && d.name == suggested(before) {
                d.name = suggested(d.kind);
            }
            ui.add(egui::Label::new(ui::hint(about(d.kind))).wrap());
            heading(ui, "Name");
            name_field(ui, "Name of the model", &mut d.name);
            if !document.data.is_empty() {
                heading(ui, "Data");
                ui::select("data of a new model", "Data").selected_text(d.data.clone().unwrap_or_else(|| "None yet".into())).width(ui.available_width()).show_ui(ui, |ui| {
                    for set in &document.data {
                        ui.selectable_value(&mut d.data, Some(set.name.clone()), &set.name);
                    }
                });
                let found = d.alike.iter().find(|(name, _)| Some(name) == d.data.as_ref()).map_or(0, |(_, n)| *n);
                if found > 0 {
                    ui.add_space(space::S);
                    ui.checkbox(&mut d.from_names, format!("Make {} from variables named alike", mimamsa_data::count(found, "construct", "constructs")));
                } else {
                    d.from_names = false;
                }
            }
            let ready = match new_name(&d.name) {
                None => Err("Give the model a name.".to_string()),
                Some(name) if document.find_model(&name).is_ok() => Err("There is a model of this name.".into()),
                Some(name) => Ok(("create_model", arguments(json!({ "name": name, "kind": d.kind, "data": d.data, "from_names": d.from_names })))),
            };
            app.end("Create model", true, ready);
        });
    }

    pub(super) fn regression_model_dialog(&mut self, ctx: &egui::Context) {
        let dialog = Dialog::MakeModelOfRegression;
        let set = self.result(self.drafts.models.of).ok().and_then(|r| Some((r.name.clone(), r.how.procedure.as_ref()?.regression()?)));
        let (Some((results, how)), Some(document)) = (set, self.project.as_ref().map(|p| p.document.clone())) else { return self.close_dialog(Some(dialog)) };
        self.sheet(ctx, dialog, MAKE_MODEL.icon, format!("Make a model: {results}"), ui::width::MODAL_MD, |app, ui| {
            let d = &mut app.drafts.models;
            let hint = |ui: &mut egui::Ui, text: &str| {
                ui.add(egui::Label::new(ui::hint(text)).wrap());
                ui.add_space(space::S);
            };
            hint(ui, &format!("Each variable becomes a construct with one indicator, and paths lead to {}. Then add mediators, moderators or more indicators.", how.dependent));
            if !how.categories.is_empty() {
                hint(ui, &format!("The data gets dummy variables for {}, one for each value except the first.", mimamsa_data::listed(&how.categories)));
            }
            ui.label(ui::field_label("Method"));
            ui::segments(ui, "Method", |s| {
                for kind in Kind::ALL {
                    if s.add(d.kind == kind, kind.name()).clicked() {
                        d.kind = kind;
                    }
                }
            });
            hint(ui, about(d.kind));
            if d.kind == Kind::CbSem && !how.copulas.is_empty() {
                ui::notice_small(ui, ui::Status::Warning, "CB-SEM has no Gaussian copulas, so the model won't have them.");
                ui.add_space(space::S);
            }
            heading(ui, "Name");
            name_field(ui, "Name of the model", &mut d.name);
            let ready = match new_name(&d.name) {
                None => Err("Give the model a name.".to_string()),
                Some(name) if document.find_model(&name).is_ok() => Err("There is a model of this name.".into()),
                Some(name) => Ok(("make_model_of_regression", json!({ "results": results, "name": name, "kind": d.kind }))),
            };
            app.end("Make model", true, ready);
        });
    }

    pub(super) fn rename_model_dialog(&mut self, ctx: &egui::Context) {
        let Ok(old) = self.model(self.drafts.models.of).map(|m| m.name.clone()) else { return self.close_dialog(Some(Dialog::RenameModel)) };
        self.sheet(ctx, Dialog::RenameModel, "pencil", format!("Rename {old}"), ui::width::MODAL_SM, |app, ui| {
            let text = &mut app.drafts.models.new_name;
            name_field(ui, "Name of the model", text);
            let ready = new_name(text).map(|name| ("rename_model", json!({ "model": old, "new_name": name }))).ok_or("Give the model a name.".into());
            app.end("Rename", true, ready);
        });
    }

    pub(super) fn export_model_dialog(&mut self, ctx: &egui::Context) {
        let Ok(name) = self.model(self.drafts.models.of).map(|m| m.name.clone()) else { return self.close_dialog(Some(Dialog::ExportModel)) };
        self.sheet(ctx, Dialog::ExportModel, "image-down", format!("Export {name} as image"), ui::width::MODAL_LG, |app, ui| {
            let kind = Image::of(&expanded(app.drafts.models.path.trim())).ok();
            ui::segments(ui, "Format", |s| {
                for one in Image::ALL {
                    if s.add(kind == Some(one), one.ending().to_uppercase()).clicked() {
                        let d = &mut app.drafts.models;
                        let path = std::path::PathBuf::from(d.path.trim());
                        (d.path, d.replace) = (path.with_extension(one.ending()).to_string_lossy().into_owned(), false);
                    }
                }
            });
            let text = match kind {
                Some(Image::Svg) => "Stays sharp at any size. For web pages, Word and drawing programs.",
                Some(Image::Pdf) => "Stays sharp at any size. For print and LaTeX.",
                _ => "Opens everywhere, and is large enough for print.",
            };
            ui.label(ui::hint(text));
            ui.add_space(space::M);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Browse…").clicked() {
                        app.browse(Pick::Image);
                    }
                    let d = &mut app.drafts.models;
                    if ui.add(ui::TextEdit::singleline(&mut d.path).name("File").desired_width(f32::INFINITY)).changed() {
                        d.replace = false;
                    }
                });
            });
            ui.add_space(space::S);
            let d = &mut app.drafts.models;
            let mut white = !d.transparent;
            ui.checkbox(&mut white, "White background");
            d.transparent = !white;
            let path = expanded(d.path.trim());
            if path.is_file() {
                ui.checkbox(&mut d.replace, "Replace the file that is there");
            }
            let ready = if d.path.trim().is_empty() {
                Err("Choose a file.".into())
            } else if let Err(problem) = Image::of(&path) {
                Err(problem)
            } else if path.is_file() && !d.replace {
                Err("There is a file of this name.".into())
            } else {
                Ok(("export_model", json!({ "model": name, "path": d.path.trim(), "replace": d.replace, "transparent": d.transparent })))
            };
            app.end("Export", true, ready);
        });
    }
}

/// What a method is good for.
pub(in crate::view) fn about(kind: Kind) -> &'static str {
    match kind {
        Kind::PlsSem => "Partial least squares: predicts and explains constructs. Also for formative constructs and small samples.",
        Kind::CbSem => "Covariance-based: tests how well a theory fits the data as a whole.",
    }
}
