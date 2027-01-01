//! Which rows a pop-up window calculates from: all, the filtered ones, a group,
//! or several groups one by one.

use mimamsa_data::Group;
use mimamsa_ui::{self as ui, space};
use serde_json::{Value, json};

use super::{which_arguments, which_text};
use crate::app::App;
use crate::project::Calculation;
use crate::tabs::{ALL_ROWS, Each, Which};

const ABOUT: &str = "All of them, a group, or those that the filter leaves. Several groups are calculated one by one, and their results stand side by side.";
const SEVERAL: &str = "Several groups";

/// What is filled in about rows.
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    each: Each,
    several: bool,
}

impl Draft {
    /// As other results were made, as far as their groups are still there.
    pub(super) fn like(how: &Calculation, groups: &[Group]) -> Self {
        let there = |name: &String| groups.iter().any(|g| g.name == *name);
        if !how.groups.is_empty() {
            let named: Vec<String> = how.groups.iter().map(|g| g.name.clone()).filter(there).collect();
            let several = named.len() + usize::from(how.with_all) > 1;
            return if several { Self { each: Each { groups: named, with_all: how.with_all, ..Each::default() }, several } } else { Self::default() };
        }
        Self::only(Some(how.which.clone()).filter(|w| !w.filtered && w.group.as_ref().is_none_or(there)).unwrap_or_default())
    }

    /// For methods that can't go through several groups.
    pub(super) fn single(self) -> Self {
        Self::only(self.each.which)
    }

    fn only(which: Which) -> Self {
        Self { each: Each { which, ..Each::default() }, several: false }
    }

    /// The row of settings. `able` says whether the method can go through several groups.
    pub(super) fn choose(&mut self, app: &App, ui: &mut egui::Ui, salt: &str, data: u64, able: bool) {
        let groups: Vec<String> = app.set(data).map(|s| s.groups().iter().map(|g| g.name.clone()).collect()).unwrap_or_default();
        ui::setting_row(ui, "Rows", Some(if able { ABOUT } else { "All of them, a group, or those that the filter leaves." }), |ui| {
            let filtered = app.tabs.iter().any(|t| t.data == data && !t.filter.is_empty());
            let now = if self.several { SEVERAL.into() } else { which_text(app, data, &self.each.which) };
            ui::select(ui.scope_id().with(("rows", salt)), "Rows").selected_text(now).width(ui::width::INPUT_SM).truncate().show_ui(ui, |ui| {
                let whole = Which::default();
                let some = Which { filtered: true, group: None };
                let all = std::iter::once(whole).chain((filtered || self.each.which.filtered).then_some(some)).chain(groups.iter().map(|g| Which { group: Some(g.clone()), filtered: false }));
                for which in all {
                    if ui.selectable_label(!self.several && self.each.which == which, which_text(app, data, &which)).clicked() {
                        *self = Self::only(which);
                    }
                }
                if able && !groups.is_empty() && ui.selectable_label(self.several, SEVERAL).clicked() && !self.several {
                    let first = groups.iter().take(2).cloned().collect::<Vec<_>>();
                    *self = Self { each: Each { with_all: first.len() < 2, groups: first, ..Each::default() }, several: true };
                }
            });
        });
        if self.several {
            self.each.groups.retain(|g| groups.contains(g));
            ui::flow(ui, &format!("several groups {salt}"), |line| {
                line.piece(|ui| ui.checkbox(&mut self.each.with_all, ALL_ROWS));
                for name in &groups {
                    let mut on = self.each.groups.contains(name);
                    if line.piece(|ui| ui.checkbox(&mut on, name.as_str()).changed()) {
                        // They stay in the order of the data.
                        let chosen = |g: &&String| if *g == name { on } else { self.each.groups.contains(g) };
                        self.each.groups = groups.iter().filter(chosen).cloned().collect();
                    }
                }
            });
            ui.add_space(space::S);
        }
    }

    /// What is still missing.
    pub(super) fn lacks(&self) -> Option<String> {
        let few = self.several && self.each.groups.len() + usize::from(self.each.with_all) < 2;
        if few {
            return Some("Choose two or more groups, or one and all rows.".into());
        }
        (self.several && self.each.groups.is_empty()).then(|| "Choose a group.".into())
    }

    /// As arguments of a command, beside others.
    pub(super) fn arguments(&self, arguments: Value) -> Value {
        let mut all = which_arguments(&self.each.which, arguments);
        if self.several {
            all["groups"] = json!(self.each.groups);
            if self.each.with_all {
                all["with_all"] = json!(true);
            }
        }
        all
    }
}
