//! The right sidebar while a model is in front: what is selected in it, or
//! the model as a whole.

use std::sync::Arc;

use mimamsa_model::{Construct, Covariance, Ends, Kind, Measurement, Model, Moderation, One, Parts, Side, Weighting};
use mimamsa_ui::{self as ui, IconRow, Status, space};
use serde_json::{Value as Json, json};

use super::actions::{ALIGNMENTS, COPY_MODEL, EXPORT_MODEL, RENAME_MODEL};
use super::details::{fact, field, same};
use super::dialogs::about;
use super::fields::scale_icon;
use super::title;
use crate::app::App;
use crate::board::Checked;
use crate::project::{Document, ModelSet};

impl App {
    pub(super) fn model_details(&mut self, ui: &mut egui::Ui) {
        let Some((document, board)) = self.project.as_ref().map(|p| p.document.clone()).zip(self.board()) else { return };
        let (id, parts) = (board.model, board.picked.clone());
        let Some(set) = document.model(id) else { return };
        let checked = self.checked(id);
        if parts.len() > 1 {
            return self.about_parts(ui, &set.model, &parts);
        }
        if let Some(c) = parts.constructs.first().and_then(|name| set.model.construct(name)) {
            self.about_construct(ui, set, c, &checked);
        } else if let Some(one) = parts.indicators.first() {
            self.about_indicator(ui, &document, set, one, &checked);
        } else if let Some(path) = parts.paths.first() {
            self.about_path(ui, &set.model, path);
        } else if let Some(m) = parts.moderations.first() {
            self.about_moderation(ui, m);
        } else if let Some(c) = parts.covariances.first() {
            self.about_covariance(ui, c);
        } else if let Some(n) = parts.notes.first() {
            self.about_note(ui, set, *n);
        } else {
            self.about_model(ui, &document, set, &checked);
        }
    }

    fn select(&mut self, parts: &Parts) {
        self.ask("select_in_model", json!({ "parts": parts }));
    }

    /// The button that takes these parts away.
    fn delete_button(&mut self, ui: &mut egui::Ui, parts: &Parts, name: &str) {
        if ui::row_icon(ui, "trash-2", name).clicked() {
            self.ask("delete_from_model", json!({ "parts": parts }));
        }
    }

    fn about_model(&mut self, ui: &mut egui::Ui, document: &Arc<Document>, set: &ModelSet, checked: &Checked) {
        title(ui, "waypoints", &set.name, |ui| {
            if ui::row_icon(ui, "trash-2", "Delete this model").clicked() {
                self.ask("delete_model", json!({ "model": set.name }));
            }
            for action in [&EXPORT_MODEL, &COPY_MODEL, &RENAME_MODEL] {
                let lacks = self.lacks(action);
                if ui::row_icon_if(ui, lacks.is_none(), action.icon, action.title).clicked() {
                    self.press(action);
                }
            }
        });
        field(ui, "Method", |ui| {
            ui::segments(ui, "Method", |s| {
                for kind in Kind::ALL {
                    if s.add(set.model.kind == kind, kind.name()).on_hover_text(about(kind)).clicked() && set.model.kind != kind {
                        self.ask("change_model", json!({ "kind": kind }));
                    }
                }
            });
        });
        field(ui, "Data", |ui| {
            let now = set.data.and_then(|id| document.get(id));
            ui::select(("data of", set.id), "Data").selected_text(now.map_or("None yet", |d| d.name.as_str())).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                for data in &document.data {
                    if ui.selectable_label(now.is_some_and(|d| d.id == data.id), &data.name).clicked() {
                        self.ask("change_model", json!({ "data": data.name }));
                    }
                }
            });
        });
        let m = &set.model;
        ui.add_space(space::S);
        fact(ui, "Holds", &format!("{}, {}", mimamsa_data::count(m.constructs.len(), "construct", "constructs"), mimamsa_data::count(m.variables(), "indicator", "indicators")));
        if checked.problems.is_empty() {
            ui.add_space(space::M);
            ui::notice_small(ui, Status::Good, "Complete: nothing is missing.");
        } else {
            ui::section_title(ui, "To fix", Some(checked.problems.len()), |_| {});
            for problem in &checked.problems {
                let r = ui::notice_small(ui, Status::Warning, &problem.text);
                if let Some(name) = &problem.construct {
                    let r = r.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui::names::name(&r, &problem.text);
                    if r.clicked() {
                        self.select(&Parts { constructs: vec![name.clone()], ..Parts::default() });
                    }
                }
            }
        }
        if !m.constructs.is_empty() {
            ui::section_title(ui, "Constructs", None, |_| {});
            for c in &m.constructs {
                let note = mimamsa_data::count(c.indicators.len(), "indicator", "indicators");
                if ui::icon_row(ui, IconRow { icon: "circle", text: &c.name, note: &note, ..Default::default() }).clicked() {
                    self.select(&Parts { constructs: vec![c.name.clone()], ..Parts::default() });
                }
            }
        }
    }

    fn change_some(&mut self, names: &[&str], mut what: Json) {
        what["constructs"] = json!(names);
        self.ask("change_constructs", json!({ "changes": [what] }));
    }

    fn about_construct(&mut self, ui: &mut egui::Ui, set: &ModelSet, c: &Construct, checked: &Checked) {
        let me = Parts { constructs: vec![c.name.clone()], ..Parts::default() };
        title(ui, "circle", &c.name, |ui| self.delete_button(ui, &me, "Delete construct"));
        field(ui, "Name", |ui| {
            let id = egui::Id::unique(("construct", set.id, &c.name));
            let new = ui::commit_field(ui, id, &c.name, |ui, text| ui.add(ui::TextEdit::singleline(text).name("Name of the construct").desired_width(f32::INFINITY)));
            if let Some(new) = new {
                self.change_some(&[&c.name], json!({ "name": new }));
            }
        });
        self.common_to_constructs(ui, set.model.kind, &[c]);
        for problem in checked.problems.iter().filter(|p| p.construct.as_ref() == Some(&c.name)) {
            ui.add_space(space::S);
            ui::notice_small(ui, Status::Warning, &problem.text);
        }
        ui::section_title(ui, "Indicators", Some(c.indicators.len()), |_| {});
        if c.indicators.is_empty() {
            ui.add(egui::Label::new(ui::hint("Drag variables from the list on the left onto the construct.")).wrap());
        }
        let names: Vec<&String> = c.indicators.iter().map(|i| &i.name).collect();
        for (at, name) in names.iter().enumerate() {
            let moved = |to: usize| {
                let mut new = names.clone();
                new.swap(at, to);
                new
            };
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    if ui::row_icon(ui, "x", &format!("Remove {name}")).clicked() {
                        self.ask("delete_from_model", json!({ "parts": { "indicators": [{ "construct": c.name, "indicator": name }] } }));
                    }
                    if ui::row_icon_if(ui, at + 1 < names.len(), "arrow-down", &format!("Move {name} down")).clicked() {
                        self.change_some(&[&c.name], json!({ "indicators": moved(at + 1) }));
                    }
                    if ui::row_icon_if(ui, at > 0, "arrow-up", &format!("Move {name} up")).clicked() {
                        self.change_some(&[&c.name], json!({ "indicators": moved(at - 1) }));
                    }
                    let icon = if checked.wrong.contains(*name) { "triangle-alert" } else { "" };
                    if ui::icon_row(ui, IconRow { icon, text: name, ..Default::default() }).clicked() {
                        self.select(&Parts { indicators: vec![One { construct: c.name.clone(), indicator: (*name).clone() }], ..Parts::default() });
                    }
                });
            });
        }
        let m = &set.model;
        for (heading, here) in [("Depends on", false), ("Has an effect on", true)] {
            let paths: Vec<_> = m.paths.iter().filter(|p| if here { p.from == c.name } else { p.to == c.name }).collect();
            if paths.is_empty() {
                continue;
            }
            ui::section_title(ui, heading, None, |_| {});
            for p in paths {
                if ui::icon_row(ui, IconRow { icon: "move-right", text: if here { &p.to } else { &p.from }, ..Default::default() }).clicked() {
                    self.select(&Parts { paths: vec![Ends { from: p.from.clone(), to: p.to.clone() }], ..Parts::default() });
                }
            }
        }
    }

    /// What one or several constructs have, to change it for all of them.
    fn common_to_constructs(&mut self, ui: &mut egui::Ui, kind: Kind, some: &[&Construct]) {
        let names: Vec<&str> = some.iter().map(|c| c.name.as_str()).collect();
        field(ui, "Type", |ui| {
            let now = same(some.iter().map(|c| c.measurement));
            ui::segments(ui, "Type", |s| {
                for one in Measurement::ALL {
                    let tip = match one {
                        Measurement::Reflective => "The construct shows in its indicators: if it changes, they all do.",
                        Measurement::Formative => "The indicators make up the construct: each adds something of its own.",
                    };
                    if s.add(now == Some(one), one.name()).on_hover_text(tip).clicked() && now != Some(one) {
                        self.change_some(&names, json!({ "measurement": one }));
                    }
                }
            });
        });
        if kind == Kind::PlsSem {
            field(ui, "Weights", |ui| {
                let now = same(some.iter().map(|c| c.weighting));
                ui::select(("weights", names[0], names.len()), "Weights").selected_text(now.map_or("Different", Weighting::name)).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                    for one in Weighting::ALL {
                        if ui.selectable_label(now == Some(one), one.name()).clicked() && now != Some(one) {
                            self.change_some(&names, json!({ "weighting": one }));
                        }
                    }
                });
            });
        }
        field(ui, "Side", |ui| {
            let now = same(some.iter().map(|c| c.side));
            let width = (ui.available_width() - 2.0 * ui::ROW).max(60.0);
            ui::select(("side", names[0], names.len()), "Side of the indicators").selected_text(now.map_or("Different", Side::name)).width(width).show_ui(ui, |ui| {
                for one in Side::ALL {
                    if ui.selectable_label(now == Some(one), one.name()).clicked() {
                        self.change_some(&names, json!({ "side": one }));
                    }
                }
            });
            let folded = some.iter().all(|c| c.folded);
            let (icon, tip) = if folded { ("eye-off", "Show indicators") } else { ("eye", "Hide indicators") };
            if ui::row_icon(ui, icon, tip).clicked() {
                self.change_some(&names, json!({ "show_indicators": folded }));
            }
        });
    }

    fn about_indicator(&mut self, ui: &mut egui::Ui, document: &Arc<Document>, set: &ModelSet, one: &One, checked: &Checked) {
        let data = set.data.and_then(|id| document.get(id));
        let variable = data.and_then(|d| d.variables().iter().find(|v| v.variable.name == one.indicator)).map(|v| &v.variable);
        let me = Parts { indicators: vec![one.clone()], ..Parts::default() };
        title(ui, variable.map_or("square", |v| scale_icon(v.scale)), &one.indicator, |ui| self.delete_button(ui, &me, "Remove indicator"));
        field(ui, "Of", |ui| {
            ui::select(("construct of", &one.construct, &one.indicator), "Construct").selected_text(&one.construct).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                for c in &set.model.constructs {
                    if ui.selectable_label(c.name == one.construct, &c.name).clicked() && c.name != one.construct {
                        self.ask("move_indicators", json!({ "indicators": [one], "to": c.name }));
                    }
                }
            });
        });
        if checked.wrong.contains(&one.indicator) {
            let text = checked.problems.iter().find(|p| p.text.starts_with(&one.indicator)).map_or("This variable can't be calculated with.", |p| p.text.as_str());
            ui.add_space(space::S);
            ui::notice_small(ui, Status::Warning, text);
        }
        if let Some((v, data)) = variable.zip(data) {
            if !v.label.is_empty() {
                fact(ui, "Label", &v.label);
            }
            fact(ui, "Scale", v.scale.name());
            ui.add_space(space::S);
            if ui.button(ui::icons::with("table-2", "Show in the data")).clicked() {
                self.ask("open_data", json!({ "data": data.name, "page": "variables" }));
                self.ask("select_variables", json!({ "data": data.name, "variables": [v.name] }));
            }
        }
    }

    fn about_path(&mut self, ui: &mut egui::Ui, m: &Model, path: &Ends) {
        let me = Parts { paths: vec![path.clone()], ..Parts::default() };
        title(ui, "move-right", &format!("{} → {}", path.from, path.to), |ui| {
            self.delete_button(ui, &me, "Delete path");
            if ui::row_icon(ui, "arrow-left-right", "Turn around").clicked() {
                self.ask("reverse_paths", json!({ "paths": [path] }));
            }
            if m.path(&path.from, &path.to).is_some_and(|p| !p.bends.is_empty()) && ui::row_icon(ui, "minus", "Make straight").clicked() {
                self.ask("place_in_model", json!({ "paths": [{ "from": path.from, "to": path.to, "bends": [] }] }));
            }
        });
        ui.add(egui::Label::new(format!("{} has an effect on {}.", path.from, path.to)).wrap());
        let here: Vec<&Moderation> = m.moderations.iter().filter(|a| a.from == path.from && a.to == path.to).collect();
        ui::section_title(ui, "Moderators", Some(here.len()).filter(|n| *n > 0), |_| {});
        for one in &here {
            if ui::icon_row(ui, IconRow { icon: "circle-dot", text: &one.name(), ..Default::default() }).clicked() {
                self.select(&Parts { moderations: vec![(*one).clone()], ..Parts::default() });
            }
        }
        let has = |name: &str| here.iter().any(|a| a.moderators == [name]);
        ui.add_space(space::S);
        ui::select(("moderator of", &path.from, &path.to), "Add a moderator").selected_text("Add…").width(ui.available_width()).show_ui(ui, |ui| {
            for c in m.constructs.iter().filter(|c| c.name != path.to && !has(&c.name)) {
                let text = if c.name == path.from { format!("{} itself (quadratic)", c.name) } else { c.name.clone() };
                if ui.selectable_label(false, text).clicked() {
                    self.ask("add_moderators", json!({ "moderations": [{ "from": path.from, "to": path.to, "moderators": [c.name] }] }));
                }
            }
        });
        ui.add_space(space::S);
        ui.add(egui::Label::new(ui::hint("A moderator changes how strong this effect is.")).wrap());
    }

    fn about_moderation(&mut self, ui: &mut egui::Ui, m: &Moderation) {
        let me = Parts { moderations: vec![m.clone()], ..Parts::default() };
        title(ui, "circle-dot", &m.name(), |ui| self.delete_button(ui, &me, "Delete"));
        let text = if m.is_square() {
            format!("The effect of {} on {} isn't a straight line: it grows or shrinks with {} itself.", m.from, m.to, m.from)
        } else {
            format!("How strong the effect of {} on {} is depends on {}.", m.from, m.to, mimamsa_data::listed(&m.moderators))
        };
        ui.add(egui::Label::new(text).wrap());
        ui.add_space(space::S);
        if ui.button(ui::icons::with("move-right", &format!("{} → {}", m.from, m.to))).clicked() {
            self.select(&Parts { paths: vec![Ends { from: m.from.clone(), to: m.to.clone() }], ..Parts::default() });
        }
    }

    fn about_covariance(&mut self, ui: &mut egui::Ui, c: &Covariance) {
        let me = Parts { covariances: vec![c.clone()], ..Parts::default() };
        title(ui, "spline", &format!("{} ↔ {}", c.a, c.b), |ui| self.delete_button(ui, &me, "Delete covariance"));
        ui.add(egui::Label::new(format!("{} and {} vary together, without saying which causes which.", c.a, c.b)).wrap());
    }

    fn about_note(&mut self, ui: &mut egui::Ui, set: &ModelSet, n: usize) {
        let Some(note) = n.checked_sub(1).and_then(|n| set.model.notes.get(n)) else { return };
        let me = Parts { notes: vec![n], ..Parts::default() };
        title(ui, "sticky-note", "Note", |ui| self.delete_button(ui, &me, "Delete note"));
        let id = egui::Id::unique(("note", set.id, n));
        let new = ui::commit_field(ui, id, &note.text, |ui, text| ui.add(ui::TextEdit::multiline(text).name("Text of the note").desired_rows(5).desired_width(f32::INFINITY)));
        if let Some(text) = new.filter(|t| !t.is_empty()) {
            self.ask("write_note", json!({ "note": n, "text": text }));
        }
    }

    fn about_parts(&mut self, ui: &mut egui::Ui, m: &Model, parts: &Parts) {
        let some: Vec<&Construct> = m.constructs.iter().filter(|c| parts.constructs.contains(&c.name)).collect();
        let what = if some.len() == parts.len() { mimamsa_data::count(some.len(), "construct", "constructs") } else { format!("{} parts", parts.len()) };
        title(ui, "layers", &what, |ui| self.delete_button(ui, parts, "Delete what is selected"));
        if !some.is_empty() {
            let names: Vec<&str> = some.iter().map(|c| c.name.as_str()).collect();
            ui.add(egui::Label::new(ui::hint(mimamsa_data::listed(&names))).wrap());
            ui.add_space(space::S);
            self.common_to_constructs(ui, m.kind, &some);
        } else {
            ui.add(egui::Label::new(ui::hint(parts.in_words())).wrap());
        }
        if some.len() > 1 {
            ui::section_title(ui, "Align", None, |_| {});
            for row in ALIGNMENTS.chunks(4) {
                ui.horizontal(|ui| {
                    for action in row {
                        self.tool(ui, action);
                    }
                });
            }
        }
    }
}
