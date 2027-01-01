//! The pop-up windows of the methods that work on data. All of them are made
//! from the fields that a method lists.

use std::collections::HashMap;

use mimamsa_data::{Value as Answer, Variable};
use mimamsa_ui::{self as ui, space};
use serde_json::{Value, json};

use super::results::stop_at;
use super::{arguments, choose_rows, heading, picked, which_arguments};
use crate::app::{App, Dialog};
use crate::command::Object;
use crate::glance::Shape;
use crate::procedures::{Field, Kind, Offer, offer_of};
use crate::project::{Kept, ResultSet};
use crate::tabs::Which;
use crate::view::fields::{choose_variables, pick_variable_or, pick_variables, value_name};

/// What is filled in in one of them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    data: u64,
    which: Which,
    /// The arguments of the command.
    settings: Object,
    /// What is typed in fields that aren't right or complete while typing.
    typed: HashMap<&'static str, String>,
}

impl Draft {
    fn text(&self, key: &str) -> String {
        self.settings.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
    }

    fn list(&self, key: &str) -> Vec<String> {
        self.settings.get(key).and_then(Value::as_array).map(|all| all.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default()
    }

    fn number(&self, key: &str) -> f64 {
        self.settings.get(key).and_then(Value::as_f64).unwrap_or_default()
    }

    fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.settings.insert(key.into(), value.into());
    }

    fn shows(&self, field: &Field) -> bool {
        field.when.is_none_or(|(key, values)| match self.settings.get(key) {
            Some(Value::String(now)) => values.contains(&now.as_str()),
            Some(Value::Bool(now)) => values.contains(&if *now { "true" } else { "false" }),
            _ => false,
        })
    }

    /// Takes out variables that aren't there any more.
    fn keep(&mut self, fields: &[Field], variables: &[Kept]) {
        let has = |name: &str| variables.iter().any(|v| v.variable.name == name);
        for field in fields {
            match field.kind {
                Kind::Variable(..) if !has(&self.text(field.key)) => self.set(field.key, ""),
                Kind::Variables(_) | Kind::Others(_) | Kind::Among(_) => {
                    let all: Vec<String> = self.list(field.key).into_iter().filter(|name| has(name)).collect();
                    self.set(field.key, all);
                }
                _ => {}
            }
        }
    }
}

impl App {
    /// As the results in front were made, or the last ones of this kind.
    pub(super) fn prepare_procedure(&mut self, dialog: Dialog, offer: &Offer) -> Result<(), String> {
        let data = self.to_analyze(&None)?;
        let front = self.binder().map(|b| b.result);
        let document = self.project_mut()?.document.clone();
        let set = self.set(data)?;
        let of_data = || document.results.iter().rev().filter(|r| r.data == data && r.how.procedure.is_some());
        let same = |r: &&ResultSet| r.how.procedure.as_ref().is_some_and(|p| p.name == offer.name);
        let last = of_data().find(|r| Some(r.id) == front).or_else(|| of_data().find(same));
        let mut d = Draft { data, settings: (offer.defaults)(), ..Draft::default() };
        // What another method was told about the same things holds for this one, too.
        if let Some(r) = last {
            let known = r.how.procedure.iter().flat_map(|p| &p.settings).filter(|(key, _)| offer.fields.iter().any(|f| f.key == *key));
            let mut settings = d.settings.clone();
            settings.extend(known.map(|(key, value)| (key.clone(), value.clone())));
            if (offer.check)(&settings).is_ok() {
                d.settings = settings;
            }
            let there = |w: &Which| !w.filtered && w.group.as_ref().is_none_or(|g| set.groups().iter().any(|one| one.name == *g));
            d.which = Some(r.how.which.clone()).filter(there).unwrap_or_default();
        } else if let Some((field, fits)) = offer.fields.iter().find_map(|f| if let Kind::Variables(fits) = f.kind { Some((f, fits)) } else { None }) {
            d.set(field.key, picked(self, data, |v| fits.has(v)));
        }
        d.keep(offer.fields, set.variables());
        if let Some(seed) = d.settings.get("seed").and_then(Value::as_u64) {
            d.typed.insert("seed", seed.to_string());
        }
        self.drafts.procedures.insert(dialog, d);
        Ok(())
    }

    pub(super) fn procedure_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let (Some(offer), Some(mut d)) = (offer_of(dialog), self.drafts.procedures.get(&dialog).cloned()) else { return self.close_dialog(Some(dialog)) };
        let Ok(set) = self.set(d.data).cloned() else { return self.close_dialog(Some(dialog)) };
        self.sheet(ctx, dialog, offer.icon, format!("{}: {}", offer.title, set.name), ui::width::MODAL_MD, |app, ui| {
            ui.add(egui::Label::new(ui::hint(offer.hint)).wrap());
            ui.add_space(space::S);
            let mut lacks = None;
            for field in offer.fields.iter().filter(|f| !f.fine) {
                if d.shows(field) {
                    lacks = lacks.or(app.procedure_field(ui, field, set.variables(), &mut d).err());
                }
            }
            ui::setting_row(ui, "Rows", Some("All of them, a group, or those that the filter leaves."), |ui| choose_rows(app, ui, "procedure", d.data, &mut d.which));
            ui.add_space(space::S);
            if offer.fields.iter().any(|f| f.fine) {
                ui::fold(ui, &format!("more-{}", offer.name), "More settings", |ui| {
                    for field in offer.fields.iter().filter(|f| f.fine) {
                        if d.shows(field) {
                            lacks = lacks.take().or(app.procedure_field(ui, field, set.variables(), &mut d).err());
                        }
                    }
                });
            }
            let ready = match lacks {
                Some(lacks) => Err(lacks),
                None => (offer.check)(&d.settings).map(|settings| {
                    let mut all = which_arguments(&d.which, Value::Object(settings));
                    all["data"] = json!(set.name);
                    (offer.name, arguments(all))
                }),
            };
            app.drafts.procedures.insert(dialog, d);
            app.end("Calculate", true, ready);
        });
    }

    /// One field. The error is what is wrong with what was typed.
    fn procedure_field(&mut self, ui: &mut egui::Ui, field: &Field, variables: &[Kept], d: &mut Draft) -> Result<(), String> {
        let Field { key, title, about, .. } = *field;
        let about = Some(about).filter(|a| !a.is_empty());
        match field.kind {
            Kind::Variables(fits) => {
                heading(ui, title);
                let mut all = d.list(key);
                choose_variables(ui, key, variables, &mut all, |v| fits.has(v));
                d.set(key, all);
                ui.add_space(space::S);
            }
            Kind::Variable(fits, none) => ui::setting_row(ui, title, about, |ui| {
                let mut name = d.text(key);
                let id = ui.scope_id().with(("field", key));
                if none.is_some() && !name.is_empty() && ui::row_icon(ui, "x", &format!("{title}: choose none")).clicked() {
                    name.clear();
                }
                pick_variable_or(ui, id, title, ui::width::INPUT_MD, variables, &mut name, none.unwrap_or("Choose a variable"), |v| fits.has(v));
                d.set(key, name);
            }),
            Kind::Others(fits) => ui::setting_row(ui, title, about, |ui| {
                let mut all = d.list(key);
                let id = ui.scope_id().with(("field", key));
                pick_variables(ui, id, title, ui::width::INPUT_MD, variables, &mut all, |v| fits.has(v));
                d.set(key, all);
            }),
            Kind::Among(of) => {
                let those = d.list(of);
                let mut all = d.list(key);
                all.retain(|name| those.contains(name));
                ui::setting_row(ui, title, about, |ui| {
                    let id = ui.scope_id().with(("field", key));
                    pick_variables(ui, id, title, ui::width::INPUT_MD, variables, &mut all, |v| those.contains(&v.name));
                });
                d.set(key, all);
            }
            Kind::Value(of, none) => {
                let name = d.text(of);
                let variable = variables.iter().find(|v| v.variable.name == name).map(|v| &v.variable);
                ui::setting_row(ui, title, about, |ui| self.choose_value(ui, key, title, none, variable, d));
            }
            Kind::Number { from, to, step } => ui::setting_row(ui, title, about, |ui| {
                let mut now = d.number(key);
                ui.add(ui::Number::new(&mut now).range(from..=to).step(step).width(ui::width::NUM_MD).name(title));
                d.set(key, now);
            }),
            Kind::Whole { from, to, step } => ui::setting_row(ui, title, about, |ui| {
                let mut now = d.number(key) as u32;
                ui.add(ui::Number::new(&mut now).range(from..=to).step(step).width(ui::width::NUM_MD).name(title));
                d.set(key, now);
            }),
            Kind::Power(from, to) => {
                let mut now = d.number(key) as u32;
                stop_at(ui, title, &mut now, from..=to, field.about);
                d.set(key, now);
            }
            Kind::Choice(all) => ui::setting_row(ui, title, about, |ui| {
                let now = d.text(key);
                let called = |value: &str| all.iter().find(|(v, _)| *v == value).map_or("", |(_, name)| name);
                // A few short words can stand side by side.
                let short = all.len() <= 3 && all.iter().map(|(_, name)| name.chars().count()).sum::<usize>() <= 36;
                if short {
                    ui::segments(ui, title, |s| {
                        for (value, name) in all {
                            if s.add(now == *value, *name).clicked() {
                                d.set(key, *value);
                            }
                        }
                    });
                    return;
                }
                ui::select(("choice", key), title).selected_text(called(&now)).width(ui::width::INPUT_MD).truncate().show_ui(ui, |ui| {
                    for (value, name) in all {
                        if ui.selectable_label(now == *value, *name).clicked() {
                            d.set(key, *value);
                        }
                    }
                });
            }),
            Kind::Either(off, on) => ui::setting_row(ui, title, about, |ui| {
                let mut now = d.settings.get(key).and_then(Value::as_bool).unwrap_or_default();
                ui::segmented(ui, title, &mut now, &[(false, off), (true, on)]);
                d.set(key, now);
            }),
            Kind::Seed => {
                let found = super::results::seed_row(ui, d.typed.entry(key).or_default())?;
                d.set(key, found);
            }
        }
        Ok(())
    }

    /// Chooses one of the values that a variable has.
    fn choose_value(&mut self, ui: &mut egui::Ui, key: &'static str, title: &str, none: &str, variable: Option<&Variable>, d: &mut Draft) {
        let now: Option<Answer> = d.settings.get(key).and_then(|v| serde_json::from_value(v.clone()).ok());
        let shape = variable.and_then(|v| self.shape(d.data, &v.name, &Which::default()));
        let values: Vec<Answer> = match shape.as_deref() {
            Some(Shape::Values(tally)) => tally.values.iter().map(|c| c.value.clone()).collect(),
            _ => Vec::new(),
        };
        // That of another variable, which was chosen before.
        if shape.is_some() && now.as_ref().is_some_and(|now| !values.contains(now)) {
            d.set(key, Value::Null);
        }
        let called = |value: &Answer| variable.map_or_else(|| value.exact(), |v| value_name(v, value));
        let shown = now.as_ref().map_or_else(|| none.to_string(), called);
        ui::select(("value", key), title).selected_text(shown).width(ui::width::INPUT_MD).truncate().show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), none).clicked() {
                d.set(key, Value::Null);
            }
            for value in &values {
                if ui.selectable_label(now.as_ref() == Some(value), called(value)).clicked() {
                    d.set(key, json!(value));
                }
            }
        });
    }
}
