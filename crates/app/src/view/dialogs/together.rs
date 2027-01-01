//! Pop-up windows for the methods that build on a CB-SEM model: groups,
//! measurement invariance, and another model to compare with.

use mimamsa_data::Gaps;
use mimamsa_model::{Measurement, Model, Param};
use mimamsa_stats::{Alike, CbSem, Level, Scale};
use mimamsa_ui::{self as ui, space};
use serde_json::{Value, json};

use super::analyses::window_of;
use super::results::{add, choice, estimator, how_much, list_problems, more_cbsem};
use super::{arguments, choose_rows, which_arguments};
use crate::analysis::Analysis;
use crate::app::{App, Dialog};
use crate::project::{ModelSet, ResultSet};
use crate::tabs::Which;
use crate::view::actions::{self, Action};
use crate::view::pages::gaps_name;

/// What is filled in in one of them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    model: u64,
    which: Which,
    cbsem: CbSem,
    /// The names of groups, the first one to compare with first.
    groups: Vec<String>,
    alike: Alike,
    strict: bool,
    /// The name of the model to compare with.
    with: String,
}

/// How it is offered, and what it does in a few words.
fn words(dialog: Dialog) -> (&'static Action, &'static str) {
    match dialog {
        Dialog::TestInvariance => (&actions::INVARIANCE, "Whether groups understand the questions in the same way, as they have to before you compare them. Each step makes more equal in all groups."),
        Dialog::CompareCbsemGroups => (&actions::MULTIGROUP, "Estimates all groups at once and tests how they differ. Measurement invariance says first whether they may be compared."),
        _ => (&actions::COMPARE_MODELS, "Which of two models fits better, and whether by more than chance if one of them is the other with something left out."),
    }
}

impl App {
    /// As the last results of this kind were made, or the last ones of this model.
    pub(super) fn prepare_together(&mut self, dialog: Dialog) -> Result<(), String> {
        let model = self.to_calculate(&None)?;
        let set = self.model(model)?.clone();
        if !dialog.calculates().contains(&set.model.kind) {
            return Err(format!("{} is a {} model. This is only for CB-SEM models.", set.name, set.model.kind.name()));
        }
        let front = self.binder().map(|b| b.result);
        let document = self.project_mut()?.document.clone();
        let of_model = || document.results.iter().rev().filter(|r| r.model == model);
        let same_kind = |r: &&ResultSet| r.how.analysis.as_ref().is_some_and(|a| window_of(a) == dialog);
        let last = of_model().filter(same_kind).find(|r| Some(r.id) == front).or_else(|| of_model().find(same_kind));
        let like = last.or_else(|| of_model().next()).map(|r| &r.how);
        let names: Vec<String> = set.data.and_then(|d| document.get(d)).map(|d| d.groups()).unwrap_or_default().iter().map(|g| g.name.clone()).collect();
        let mut d = Draft { model, cbsem: like.and_then(|h| h.cbsem.clone()).unwrap_or_default(), ..Draft::default() };
        if dialog == Dialog::CompareCbsemModels {
            d.which = like.map(|h| h.which.clone()).filter(|w| !w.filtered && w.group.as_ref().is_none_or(|g| names.contains(g))).unwrap_or_default();
        }
        match last.and_then(|r| r.how.analysis.clone()) {
            Some(Analysis::Groups { groups, alike }) => (d.groups, d.alike) = (groups.into_iter().map(|g| g.name).collect(), alike),
            Some(Analysis::Invariance { groups, strict, except }) => {
                (d.groups, d.strict, d.alike.except) = (groups.into_iter().map(|g| g.name).collect(), strict, except);
            }
            Some(Analysis::Fit { with }) => d.with = with,
            _ => {
                // Who tested invariance goes on with the same groups.
                let tested = of_model().find_map(|r| r.how.analysis.as_ref().filter(|a| a.is_covariance_based()).map(Analysis::groups).filter(|g| !g.is_empty()));
                d.groups = tested.unwrap_or_default().iter().map(|g| g.name.clone()).collect();
                d.alike.level = Level::Weak;
                d.cbsem.measurement_only = dialog == Dialog::TestInvariance && !set.model.paths.is_empty();
            }
        }
        // What is gone can't be chosen any more.
        d.groups.retain(|g| names.contains(g));
        if d.groups.len() < 2 {
            d.groups = names.into_iter().take(2).collect();
        }
        self.drafts.together.insert(dialog, d);
        Ok(())
    }

    pub(super) fn together_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let draft = self.drafts.together.get(&dialog).cloned();
        let Some((mut d, set)) = draft.and_then(|d| Some((d.clone(), self.model(d.model).ok()?.clone()))) else { return self.close_dialog(Some(dialog)) };
        let problems = self.checked(d.model).problems.clone();
        let (action, about) = words(dialog);
        self.sheet(ctx, dialog, action.icon, format!("{}: {}", action.title, set.name), ui::width::MODAL_LG, |app, ui| {
            list_problems(ui, &problems);
            ui.add(egui::Label::new(ui::hint(about)).wrap());
            ui.add_space(space::S);
            let lacks = match dialog {
                Dialog::CompareCbsemModels => app.rival(ui, &set, &mut d.with, "A model of the same data, with the same indicators."),
                _ => app.some_groups(ui, &set, &mut d.groups),
            };
            ui.add_space(space::S);
            let about = how_much(ui, &mut d.cbsem, &set.model);
            ui.add(egui::Label::new(ui::hint(about)).wrap());
            match dialog {
                Dialog::TestInvariance => {
                    let about = if d.strict {
                        "Loadings, then intercepts, then error variances, then the means of constructs."
                    } else {
                        "Loadings, then intercepts, then the means of constructs. Enough for nearly all studies."
                    };
                    ui::setting_row(ui, "Steps", Some(about), |ui| {
                        ui::segmented(ui, "Steps", &mut d.strict, &[(false, "Basic"), (true, "Strict")]);
                    });
                    let level = if d.strict { Level::Strict } else { Level::Strong };
                    let able = shared(&set.model, &d.cbsem, &Alike { level, ..Alike::default() });
                    numbers(ui, "Differ all the same", "Numbers that stay free in all steps (partial invariance).", &mut d.alike.except, &able);
                }
                Dialog::CompareCbsemGroups => {
                    ui::setting_row(
                        ui,
                        "Equal in all groups",
                        Some("The highest level of invariance that holds. Paths can be compared from equal loadings on, means from equal intercepts on."),
                        |ui| {
                            ui::select("level", "Equal in all groups").selected_text(level_name(d.alike.level)).width(ui::width::INPUT_MD).truncate().show_ui(ui, |ui| {
                                for one in Level::ALL {
                                    ui.selectable_value(&mut d.alike.level, one, level_name(one));
                                }
                            });
                        },
                    );
                    let paths = !set.model.paths.is_empty() && !d.cbsem.measurement_only;
                    if paths {
                        ui::setting_toggle(ui, &mut d.alike.paths, "Paths are equal as well", Some("Estimates one strength of each path for all groups, if they don't differ."));
                    }
                    d.alike.paths &= paths;
                    let all: Vec<Param> = if paths && !d.alike.paths { set.model.paths.iter().map(|p| Param::Path { from: p.from.clone(), to: p.to.clone() }).collect() } else { Vec::new() };
                    let able = shared(&set.model, &d.cbsem, &d.alike);
                    numbers(ui, "Differ all the same", "Numbers that each group has its own of, although others like them are equal.", &mut d.alike.except, &able);
                    numbers(ui, "Single paths that are equal", "Estimated as one number for all groups.", &mut d.alike.also, &all);
                }
                _ => {}
            }
            estimator(ui, &mut d.cbsem);
            if let Some(data) = set.data.filter(|d| app.set(*d).is_ok_and(|d| !d.is_matrix())) {
                if dialog == Dialog::CompareCbsemModels {
                    ui::setting_row(ui, "Rows", Some("All of them, a group, or those that the filter leaves."), |ui| choose_rows(app, ui, "together", data, &mut d.which));
                }
                let about = "Mean replacement uses all rows. Casewise deletion leaves out rows that lack an answer to any indicator of the model.";
                choice(ui, "Missing answers", about, &mut d.cbsem.missing, &Gaps::ALL, gaps_name);
            }
            ui.add_space(space::S);
            ui::fold(ui, &format!("more-{dialog:?}"), "More settings", |ui| more_cbsem(ui, &mut d.cbsem, &set.model));
            let ready = match lacks {
                _ if !problems.is_empty() => Err("The model isn't complete yet.".into()),
                Some(lacks) => Err(lacks),
                None => {
                    let (command, own) = asked(dialog, &d);
                    let mut all = which_arguments(&d.which, json!({ "model": set.name }));
                    add(&mut all, json!(d.cbsem));
                    add(&mut all, own);
                    Ok((command, arguments(all)))
                }
            };
            app.drafts.together.insert(dialog, d);
            app.end(ui, dialog, "Calculate", true, ready);
        });
    }

    /// Chooses two or more groups of the model's data. Says what is still missing.
    fn some_groups(&mut self, ui: &mut egui::Ui, set: &ModelSet, chosen: &mut Vec<String>) -> Option<String> {
        let names = match self.groups_to_compare(ui, set) {
            Ok(names) => names,
            Err(lacks) => return Some(lacks),
        };
        chosen.retain(|g| names.contains(g));
        ui::section_title(ui, "Groups", Some(chosen.len()), |_| {});
        ui::flow(ui, "groups", |line| {
            for name in &names {
                let mut on = chosen.contains(name);
                if line.piece(|ui| ui.checkbox(&mut on, name.as_str()).changed()) {
                    if on {
                        chosen.push(name.clone());
                    } else {
                        chosen.retain(|g| g != name);
                    }
                }
            }
        });
        let about =
            chosen.first().filter(|_| chosen.len() > 1).map_or_else(|| "Nobody may be in two of them.".into(), |first| format!("Others are compared with {first}. Nobody may be in two groups."));
        ui.add(egui::Label::new(ui::hint(about)).wrap());
        (chosen.len() < 2).then(|| "Choose two or more groups.".into())
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Configural => "Nothing (configural)",
        Level::Weak => "Loadings (weak)",
        Level::Strong => "Loadings, intercepts (strong)",
        Level::StrongMeans => "The same and construct means",
        Level::Strict => "And error variances (strict)",
        Level::StrictMeans => "All of these",
    }
}

/// The numbers that groups share at this level.
fn shared(model: &Model, how: &CbSem, alike: &Alike) -> Vec<Param> {
    let mut all = Vec::new();
    let reflective = || model.constructs.iter().filter(|c| c.measurement == Measurement::Reflective);
    let level = alike.level;
    if level != Level::Configural {
        // The first loading is 1 in all groups anyway.
        let first = usize::from(how.scale == Scale::Indicator);
        all.extend(reflective().flat_map(|c| c.indicators.iter().skip(first).map(|i| Param::Loading { construct: c.name.clone(), indicator: i.name.clone() })));
    }
    if !matches!(level, Level::Configural | Level::Weak) {
        all.extend(reflective().flat_map(|c| &c.indicators).map(|i| Param::Intercept { indicator: i.name.clone() }));
    }
    if matches!(level, Level::Strict | Level::StrictMeans) {
        all.extend(reflective().flat_map(|c| &c.indicators).map(|i| Param::ErrorVariance { indicator: i.name.clone() }));
    }
    if alike.paths {
        all.extend(model.paths.iter().map(|p| Param::Path { from: p.from.clone(), to: p.to.clone() }));
    }
    all
}

/// Chooses some of these numbers of a model.
fn numbers(ui: &mut egui::Ui, name: &str, about: &str, chosen: &mut Vec<Param>, able: &[Param]) {
    chosen.retain(|p| able.contains(p));
    if able.is_empty() {
        return;
    }
    ui::setting_row(ui, name, Some(about), |ui| {
        ui::select(("numbers", name), name).selected_text("Add…").width(ui::width::INPUT_SM).show_ui(ui, |ui| {
            for one in able.iter().filter(|p| !chosen.contains(p)).cloned().collect::<Vec<_>>() {
                if ui.selectable_label(false, one.text(false)).clicked() {
                    chosen.push(one);
                }
            }
        });
    });
    if chosen.is_empty() {
        return;
    }
    ui::flow(ui, &format!("chosen {name}"), |line| chosen.retain(|one| !line.piece(|ui| ui::chip_button(ui, ui::icons::with("x", &one.text(false))).clicked())));
}

/// The command for a method, with the arguments that only it has.
fn asked(dialog: Dialog, d: &Draft) -> (&'static str, Value) {
    match dialog {
        Dialog::TestInvariance => ("test_invariance", json!({ "groups": d.groups, "strict": d.strict, "except": d.alike.except })),
        Dialog::CompareCbsemGroups => {
            let mut all = json!({ "groups": d.groups });
            add(&mut all, json!(d.alike));
            ("compare_cbsem_groups", all)
        }
        _ => ("compare_cbsem_models", json!({ "with": d.with })),
    }
}
