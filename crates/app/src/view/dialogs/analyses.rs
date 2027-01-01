//! Pop-up windows for the methods that build on a PLS-SEM model, for
//! constructs of higher order, and for segments.

use mimamsa_data::{Gaps, count, grouped};
use mimamsa_model::Measurement;
use mimamsa_stats::{Antecedents, Bootstrap, Fimix, Interval, Metric, Permutation, Pls, Pos, Predict, Probe, Process, Robust, Scheme, Units};
use mimamsa_ui::{self as ui, Status, space};
use serde_json::{Value, json};

use super::results::{add, choice, list_problems, more, samples, seed_row, stop_at, test, typed_seed};
use super::{arguments, heading, or_null, which};
use crate::analysis::Analysis;
use crate::app::{App, Dialog};
use crate::project::{ModelSet, ResultSet};
use crate::view::actions::{self, Action};
use crate::view::fields::{number_field, pick_variables, typed_number};
use crate::view::pages::gaps_name;

/// What is filled in in one of them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Draft {
    model: u64,
    rows: which::Draft,
    pls: Pls,
    /// Empty for any.
    seed: String,
    predict: Predict,
    /// The name of the model to compare with.
    with: String,
    /// The names of two groups.
    groups: [String; 2],
    permutation: Permutation,
    bootstrap: Bootstrap,
    target: String,
    direct: bool,
    /// The same answers are possible for all indicators, from the lowest to the highest.
    same: bool,
    range: [String; 2],
    fimix: Fimix,
    pos: Pos,
    /// Empty for everyone.
    depth: String,
    keep: Option<u32>,
    distance: u32,
    process: Process,
    name: String,
    /// The constructs that one of higher order stands for.
    parts: Vec<String>,
    measurement: Measurement,
    embedded: bool,
    /// The results with segments, and how many segments.
    result: u64,
    segments: usize,
}

/// Whether the method can go through several groups one by one.
fn one_by_one(dialog: Dialog) -> bool {
    !matches!(dialog, Dialog::PermuteGroups | Dialog::CompareGroups | Dialog::FimixSegments | Dialog::PosSegments)
}

/// The window for results of this kind.
pub(super) fn window_of(analysis: &Analysis) -> Dialog {
    match analysis {
        Analysis::Predict(_) => Dialog::PredictPls,
        Analysis::Compare { .. } => Dialog::CompareModels,
        Analysis::Permutation { .. } => Dialog::PermuteGroups,
        Analysis::Multigroup { .. } => Dialog::CompareGroups,
        Analysis::Importance { .. } => Dialog::MapImportance,
        Analysis::Fimix(_) => Dialog::FimixSegments,
        Analysis::Pos(_) => Dialog::PosSegments,
        Analysis::Tetrads => Dialog::TestTetrads,
        Analysis::Components { .. } => Dialog::FindComponents,
        Analysis::Blindfold { .. } => Dialog::BlindfoldPls,
        Analysis::Process(_) => Dialog::AnalyzePaths,
        Analysis::Groups { .. } => Dialog::CompareCbsemGroups,
        Analysis::Invariance { .. } => Dialog::TestInvariance,
        Analysis::Fit { .. } => Dialog::CompareCbsemModels,
    }
}

/// How it is offered, and what it does in a few words.
fn words(dialog: Dialog) -> (&'static Action, &'static str) {
    match dialog {
        Dialog::PredictPls => (&actions::PREDICT, "How well the model predicts the answers of people it wasn't estimated from."),
        Dialog::CompareModels => (&actions::COMPARE_MODELS, "Which of two models of the same data predicts better, and which explains better for its size (BIC)."),
        Dialog::PermuteGroups => {
            (&actions::PERMUTE, "Whether constructs mean the same in two groups (MICOM), and which results differ by more than chance. Groups made at random show what chance can do.")
        }
        Dialog::CompareGroups => (&actions::MULTIGROUP, "Bootstraps each of two groups and compares all results. The permutation test says first whether the groups may be compared."),
        Dialog::MapImportance => (&actions::IMPORTANCE, "What to improve first: constructs that matter much for the target but don't do well yet."),
        Dialog::FimixSegments => (&actions::FIMIX, "Whether there are groups of people with other paths that nobody knew of, and how many."),
        Dialog::PosSegments => (&actions::POS, "Forms segments so that the model explains as much as possible in each. FIMIX-PLS helps to choose how many."),
        Dialog::TestTetrads => (&actions::TETRADS, "Whether constructs with four or more indicators can be reflective, or whether formative fits better."),
        Dialog::FindComponents => (&actions::COMPONENTS, "What the indicators measure, without the model: how many things, and which indicators belong together."),
        Dialog::AnalyzePaths => (
            &actions::PROCESS,
            "Regressions for each construct of the model, as in Hayes's PROCESS. Shows what goes through mediators and how it depends on moderators. Constructs are the means of their indicators.",
        ),
        _ => (&actions::BLINDFOLD, "Stone and Geisser's Q², to compare with older studies. PLSpredict has replaced it."),
    }
}

impl App {
    pub(super) fn prepare_analysis(&mut self, dialog: Dialog) -> Result<(), String> {
        let draft = match dialog {
            Dialog::AddSegments => self.segments_draft()?,
            Dialog::AddHigherOrder => {
                let id = self.chosen_model(&None)?;
                let parts = self.board().map(|b| b.picked.constructs.clone()).unwrap_or_default();
                Draft { model: id, parts, ..Draft::default() }
            }
            _ => self.analysis_draft(dialog)?,
        };
        self.drafts.analyses.insert(dialog, draft);
        Ok(())
    }

    fn segments_draft(&mut self) -> Result<Draft, String> {
        let result = self.chosen_result(&None)?;
        let report = self.report_of(result)?;
        // The solution that is being looked at.
        let shown = self.binder().and_then(|b| report.sections.get(b.section?)).and_then(|s| s.title.split(' ').next()?.parse().ok());
        let first = report.segments.first().ok_or("These results have no segments. Look for some with FIMIX-PLS or PLS-POS first.")?.count;
        Ok(Draft { result, segments: shown.filter(|n| report.segments.iter().any(|s| s.count == *n)).unwrap_or(first), ..Draft::default() })
    }

    /// As the last results of this kind were made, or the last ones of this model.
    fn analysis_draft(&mut self, dialog: Dialog) -> Result<Draft, String> {
        let model = self.to_calculate(&None)?;
        let set = self.model(model)?.clone();
        if !dialog.calculates().contains(&set.model.kind) && dialog.is_analysis() {
            return Err(format!("{} is a {} model. This is only for PLS-SEM models.", set.name, set.model.kind.name()));
        }
        let front = self.binder().map(|b| b.result);
        let document = self.project_mut()?.document.clone();
        let same_kind = |r: &&ResultSet| r.how.analysis.as_ref().is_some_and(|a| window_of(a) == dialog);
        let of_model = || document.results.iter().rev().filter(|r| r.model == model);
        let last = of_model().filter(same_kind).find(|r| Some(r.id) == front).or_else(|| of_model().find(same_kind));
        let all = set.data.and_then(|d| document.get(d)).map(|d| d.groups()).unwrap_or_default();
        let groups: Vec<&str> = all.iter().map(|g| g.name.as_str()).collect();
        let two = |i: usize| groups.get(i).map(|g| g.to_string()).unwrap_or_default();
        let explained: Vec<&String> = set.model.constructs.iter().map(|c| &c.name).filter(|c| set.model.paths.iter().any(|p| p.to == **c)).collect();
        // Nothing depends on it but the paths to it: what a model is usually about.
        let target = explained.iter().find(|c| !set.model.paths.iter().any(|p| p.from == ***c)).or(explained.last()).map(|c| c.to_string()).unwrap_or_default();
        let like = last.or_else(|| of_model().next()).map(|r| &r.how);
        let flexible = matches!(dialog, Dialog::PermuteGroups | Dialog::CompareGroups);
        let mut d = Draft {
            model,
            rows: like.map(|h| which::Draft::like(h, all)).unwrap_or_default(),
            pls: like.map(|h| h.pls.clone()).unwrap_or_default(),
            groups: [two(0), two(1)],
            bootstrap: Bootstrap { level: if dialog == Dialog::TestTetrads { 0.1 } else { 0.05 }, ..Bootstrap::default() },
            target,
            distance: 7,
            ..Draft::default()
        };
        if !flexible {
            (d.pls.consistent, d.pls.units) = (false, Units::Standardized);
        } else {
            d.rows = which::Draft::default();
        }
        if !one_by_one(dialog) {
            d.rows = d.rows.single();
        }
        if let Some(b) = last.and_then(|r| r.how.bootstrap.clone()) {
            d.bootstrap = b;
        }
        let mut seed = d.bootstrap.seed;
        match last.and_then(|r| r.how.analysis.clone()) {
            Some(Analysis::Predict(p)) => (seed, d.predict) = (p.seed, p),
            Some(Analysis::Compare { with, predict }) => (seed, d.predict, d.with) = (predict.seed, predict, with),
            Some(Analysis::Permutation { groups, settings }) => {
                (seed, d.permutation) = (settings.seed, settings);
                d.groups = groups.map(|g| g.name);
            }
            Some(Analysis::Multigroup { groups }) => d.groups = groups.map(|g| g.name),
            Some(Analysis::Importance { target, direct, range }) => {
                (d.target, d.direct, d.same) = (target, direct, range.is_some());
                d.range = range.map(|r| r.map(mimamsa_data::short)).unwrap_or_default();
            }
            Some(Analysis::Fimix(f)) => (seed, d.fimix) = (f.seed, f),
            Some(Analysis::Pos(p)) => (seed, d.depth, d.pos) = (p.seed, p.depth.map_or_else(String::new, |n| n.to_string()), p),
            Some(Analysis::Components { keep }) => d.keep = keep,
            Some(Analysis::Blindfold { distance }) => d.distance = distance,
            Some(Analysis::Process(p)) => d.process = p,
            // Those of CB-SEM have windows of their own.
            Some(Analysis::Tetrads | Analysis::Groups { .. } | Analysis::Invariance { .. } | Analysis::Fit { .. }) | None => {}
        }
        // What is gone can't be chosen any more.
        for (i, name) in d.groups.iter_mut().enumerate() {
            if !groups.contains(&name.as_str()) {
                *name = two(i);
            }
        }
        d.seed = seed.map_or_else(String::new, |s| s.to_string());
        Ok(d)
    }

    pub(super) fn analysis_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let draft = self.drafts.analyses.get(&dialog).cloned();
        let Some((mut d, set)) = draft.and_then(|d| Some((d.clone(), self.model(d.model).ok()?.clone()))) else { return self.close_dialog(Some(dialog)) };
        let problems = self.checked(d.model).problems.clone();
        let (action, about) = words(dialog);
        self.sheet(ctx, dialog, action.icon, format!("{}: {}", action.title, set.name), ui::width::MODAL_MD, |app, ui| {
            list_problems(ui, &problems);
            ui.add(egui::Label::new(ui::hint(about)).wrap());
            ui.add_space(space::S);
            let lacks = app.main_settings(ui, dialog, &set, &mut d);
            let rows = set.data.filter(|d| app.set(*d).is_ok_and(|d| !d.is_matrix()));
            let two = matches!(dialog, Dialog::PermuteGroups | Dialog::CompareGroups);
            // Its regressions only use rows with all answers, and have no weights to find.
            let regressions = dialog == Dialog::AnalyzePaths;
            if let Some(data) = rows {
                if !two {
                    d.rows.choose(app, ui, "analysis", data, one_by_one(dialog));
                }
                if !regressions {
                    let about = "Mean replacement uses all rows. Casewise deletion leaves out rows that lack an answer to any indicator of the model.";
                    choice(ui, "Missing answers", about, &mut d.pls.missing, &Gaps::ALL, gaps_name);
                }
            }
            let variables = rows.map(|id| app.numeric(id)).unwrap_or_default();
            ui.add_space(space::S);
            if dialog != Dialog::FindComponents {
                ui::fold(ui, &format!("more-{dialog:?}"), "More settings", |ui| {
                    fine_settings(ui, dialog, &mut d);
                    if !regressions {
                        more(ui, &mut d.pls, &set.model, two, &variables);
                    }
                });
            }
            let ready = match lacks.or(d.rows.lacks()) {
                _ if !problems.is_empty() => Err("The model isn't complete yet.".into()),
                Some(lacks) => Err(lacks),
                None => asked(dialog, &d).map(|(command, own)| {
                    let mut all = d.rows.arguments(json!({ "model": set.name }));
                    if !regressions {
                        add(&mut all, json!(d.pls));
                    }
                    add(&mut all, own);
                    (command, arguments(all))
                }),
            };
            app.drafts.analyses.insert(dialog, d);
            app.end("Calculate", true, ready);
        });
    }

    /// What matters most for a method. Says what is still missing.
    fn main_settings(&mut self, ui: &mut egui::Ui, dialog: Dialog, set: &ModelSet, d: &mut Draft) -> Option<String> {
        let explained: Vec<String> = set.model.constructs.iter().map(|c| c.name.clone()).filter(|c| set.model.paths.iter().any(|p| p.to == *c)).collect();
        match dialog {
            Dialog::PredictPls | Dialog::CompareModels => {
                let lacks = if dialog == Dialog::CompareModels {
                    self.rival(ui, set, &mut d.with, "A model of the same data. Both need a construct that paths lead to, measured in the same way.")
                } else {
                    None
                };
                ui::setting_row(ui, "Folds", Some("Into how many parts the rows are split. Each part is predicted by a model of all others."), |ui| {
                    ui.add(ui::Number::new(&mut d.predict.folds).range(2..=1000).width(ui::width::NUM_MD).name("Folds"));
                });
                ui::setting_row(ui, "Repetitions", Some("How often this is done, each time with other parts."), |ui| {
                    ui.add(ui::Number::new(&mut d.predict.repeats).range(1..=100).width(ui::width::NUM_MD).name("Repetitions"));
                });
                let about = "Earliest: the constructs that no path leads to, and from there step by step. Direct: the actual scores of the constructs right before each one.";
                ui::setting_row(ui, "Predicted from", Some(about), |ui| {
                    ui::segmented(ui, "Predicted from", &mut d.predict.antecedents, &[(Antecedents::Earliest, "Earliest"), (Antecedents::Direct, "Direct")]);
                });
                lacks
            }
            Dialog::PermuteGroups | Dialog::CompareGroups => {
                let lacks = self.two_groups(ui, set, d);
                if dialog == Dialog::PermuteGroups {
                    let p = &mut d.permutation;
                    ui::setting_row(ui, "Permutations", Some("How often people are put into two groups at random. 1,000 for a first look, 5,000 for what you publish."), |ui| {
                        ui.add(ui::Number::new(&mut p.samples).range(100..=100_000).step(1000.0).width(ui::width::NUM_MD).name("Permutations"));
                    });
                    ui::setting_row(ui, "Results", Some("All also compares the quality criteria."), |ui| {
                        ui::segmented(ui, "Results", &mut p.complete, &[(false, "Most important"), (true, "All")]);
                    });
                } else {
                    // Whether the seed is a number is asked once more at the end.
                    let _ = samples(ui, &mut d.bootstrap, &mut d.seed);
                }
                lacks
            }
            Dialog::MapImportance => {
                if !explained.contains(&d.target) {
                    d.target = explained.last().cloned().unwrap_or_default();
                }
                ui::setting_row(ui, "Target", Some("The construct that is to be improved."), |ui| one_of(ui, "Target", &mut d.target, &explained));
                ui::setting_row(ui, "Constructs on the map", None, |ui| {
                    ui::segmented(ui, "Constructs on the map", &mut d.direct, &[(false, "All before it"), (true, "With a direct path")]);
                });
                ui::setting_row(ui, "Possible answers", Some("Performance goes from 0 for the lowest possible answer to 100 for the highest. Those of each variable come from the data."), |ui| {
                    ui::segmented(ui, "Possible answers", &mut d.same, &[(false, "Of each variable"), (true, "The same for all")]);
                });
                if d.same {
                    ui::setting_row(ui, "Lowest and highest", None, |ui| {
                        ui.horizontal(|ui| {
                            number_field(ui, "Lowest possible answer", &mut d.range[0], "1");
                            number_field(ui, "Highest possible answer", &mut d.range[1], "7");
                        });
                    });
                }
                explained.is_empty().then(|| "No path leads to any construct.".into())
            }
            Dialog::FimixSegments => {
                ui::setting_row(ui, "Most segments", Some("Every number up to this is tried, and the results say which fits best."), |ui| {
                    ui.add(ui::Number::new(&mut d.fimix.segments).range(2..=10).width(ui::width::NUM_MD).name("Most segments"));
                });
                ui::setting_row(ui, "Starts", Some("How often it starts anew with random segments. Often only a few in a hundred find the best ones."), |ui| {
                    ui.add(ui::Number::new(&mut d.fimix.starts).range(1..=1000).step(10.0).width(ui::width::NUM_MD).name("Starts"));
                });
                None
            }
            Dialog::PosSegments => {
                ui::setting_row(ui, "Segments", None, |ui| {
                    ui.add(ui::Number::new(&mut d.pos.segments).range(2..=10).width(ui::width::NUM_MD).name("Segments"));
                });
                ui::setting_row(ui, "Explain best", Some("Which construct is to be explained as well as possible."), |ui| {
                    const ALL: &str = "All constructs";
                    let all: Vec<String> = std::iter::once(ALL.to_string()).chain(explained.iter().cloned()).collect();
                    let mut now = d.pos.target.clone().filter(|t| explained.contains(t)).unwrap_or_else(|| ALL.into());
                    one_of(ui, "Explain best", &mut now, &all);
                    d.pos.target = Some(now).filter(|t| t != ALL);
                });
                ui::setting_row(ui, "Starts", Some("How often it starts anew with random segments."), |ui| {
                    ui.add(ui::Number::new(&mut d.pos.starts).range(1..=1000).step(5.0).width(ui::width::NUM_MD).name("Starts"));
                });
                ui::setting_row(ui, "People tried", Some("How many are tried in another segment before it stops. Empty for all: best, but slow with thousands of rows."), |ui| {
                    number_field(ui, "People tried", &mut d.depth, "All");
                });
                explained.is_empty().then(|| "No path leads to any construct.".into())
            }
            Dialog::TestTetrads => {
                ui::setting_row(ui, "Samples", Some("10,000 for what you publish."), |ui| {
                    ui.add(ui::Number::new(&mut d.bootstrap.samples).range(100..=100_000).step(1000.0).width(ui::width::NUM_MD).name("Samples"));
                });
                ui::setting_row(ui, "Significance level", Some("0.1 is usual for this test."), |ui| {
                    ui.add(ui::Number::new(&mut d.bootstrap.level).range(0.001..=0.5).step(0.01).width(ui::width::NUM_MD).name("Significance level"));
                });
                let none = set.model.constructs.iter().all(|c| c.indicators.len() < 4);
                none.then(|| "No construct has four or more indicators.".into())
            }
            Dialog::FindComponents => {
                let mut chosen = d.keep.is_some();
                ui::setting_row(ui, "Components", Some("How many are kept. Those with an eigenvalue above 1 explain more than a single indicator does."), |ui| {
                    ui::segmented(ui, "Components", &mut chosen, &[(false, "Eigenvalue above 1"), (true, "This many")]);
                });
                let mut keep = d.keep.unwrap_or(3);
                if chosen {
                    let most = set.model.variables().max(1) as u32;
                    ui::setting_row(ui, "How many", None, |ui| {
                        ui.add(ui::Number::new(&mut keep).range(1..=most).width(ui::width::NUM_MD).name("How many components"));
                    });
                }
                d.keep = chosen.then_some(keep);
                None
            }
            Dialog::AnalyzePaths => {
                let variables = set.data.filter(|d| self.set(*d).is_ok_and(|d| !d.is_matrix())).map(|id| self.numeric(id));
                let own: Vec<&String> = set.model.constructs.iter().flat_map(|c| &c.indicators).map(|i| &i.name).collect();
                d.process.controls.retain(|c| !own.contains(&c) && variables.iter().flatten().any(|v| v.variable.name == *c));
                if let Some(variables) = &variables {
                    ui::setting_row(ui, "Control variables", Some("Held constant in every regression, such as age or income. They aren't in the model."), |ui| {
                        let id = ui.scope_id().with("controls");
                        pick_variables(ui, id, "Control variables", ui::width::INPUT_SM, variables, &mut d.process.controls, |v| !own.contains(&&v.name));
                    });
                }
                let about = "Mean-centred scores make the coefficient of a moderated path its effect at the moderator's mean. Conditional and indirect effects only change with standardized ones.";
                choice(ui, "Units", about, &mut d.process.metric, &Metric::ALL, Metric::name);
                choice(
                    ui,
                    "Standard errors",
                    "Robust ones are also right if the residuals spread unevenly. HC3 is the best choice for most samples.",
                    &mut d.process.errors,
                    &Robust::ALL,
                    Robust::name,
                );
                if !set.model.moderations.is_empty() {
                    choice(ui, "Values of moderators", "For which the effects are worked out. Percentiles suit skewed moderators.", &mut d.process.probe, &Probe::ALL, Probe::name);
                }
                ui::setting_row(ui, "Samples", Some("For the intervals of indirect effects. 10,000 for what you publish."), |ui| {
                    ui.add(ui::Number::new(&mut d.bootstrap.samples).range(100..=100_000).step(1000.0).width(ui::width::NUM_MD).name("Samples"));
                });
                match variables {
                    None => Some("This needs data with rows of answers.".into()),
                    Some(_) => explained.is_empty().then(|| "No path leads to any construct.".into()),
                }
            }
            _ => {
                ui::setting_row(ui, "Omission distance", Some("Every so many answers, one is taken out. The number of rows must not be divisible by it."), |ui| {
                    ui.add(ui::Number::new(&mut d.distance).range(5..=12).width(ui::width::NUM_MD).name("Omission distance"));
                });
                None
            }
        }
    }

    /// Chooses another model to compare with. Says what is still missing.
    pub(super) fn rival(&mut self, ui: &mut egui::Ui, set: &ModelSet, with: &mut String, about: &str) -> Option<String> {
        let kind = set.model.kind;
        let others: Vec<String> = self.project.iter().flat_map(|p| &p.document.models).filter(|m| m.id != set.id && m.data == set.data && m.model.kind == kind).map(|m| m.name.clone()).collect();
        if !others.contains(with) {
            *with = others.first().cloned().unwrap_or_default();
        }
        if !others.is_empty() {
            ui::setting_row(ui, "Compare with", Some(about), |ui| one_of(ui, "Compare with", with, &others));
            return None;
        }
        ui::notice_small(ui, Status::Info, &format!("There is no other {} model of this data yet. Copy this model, and change the copy.", kind.name()));
        ui.add_space(space::S);
        if ui.button(ui::icons::with(actions::COPY_MODEL.icon, actions::COPY_MODEL.title)).clicked() {
            self.ask("copy_model", json!({ "model": set.name }));
        }
        Some("Another model is needed.".into())
    }

    /// The names of the groups in the model's data, if they can be compared.
    /// Otherwise says what is missing.
    pub(super) fn groups_to_compare(&mut self, ui: &mut egui::Ui, set: &ModelSet) -> Result<Vec<String>, String> {
        let data = set.data.and_then(|id| self.set(id).ok()).filter(|d| !d.is_matrix());
        let Some(data) = data else { return Err("A matrix has no groups of people.".into()) };
        let names: Vec<String> = data.groups().iter().map(|g| g.name.clone()).collect();
        if names.len() > 1 {
            return Ok(names);
        }
        ui::notice_small(ui, Status::Info, "The data needs at least two groups. Make them from the answers to a variable, such as the region.");
        ui.add_space(space::S);
        if ui.button(ui::icons::with("users", "Open the groups")).clicked() {
            let data = data.name.clone();
            self.ask("open_data", json!({ "data": data, "page": "groups" }));
        }
        Err("Two groups are needed.".into())
    }

    /// Chooses two groups of the model's data.
    fn two_groups(&mut self, ui: &mut egui::Ui, set: &ModelSet, d: &mut Draft) -> Option<String> {
        let names = match self.groups_to_compare(ui, set) {
            Ok(names) => names,
            Err(lacks) => return Some(lacks),
        };
        for (i, (name, about)) in [("First group", None), ("Second group", Some("Nobody may be in both."))].into_iter().enumerate() {
            ui::setting_row(ui, name, about, |ui| one_of(ui, name, &mut d.groups[i], &names));
        }
        (d.groups[0] == d.groups[1]).then(|| "Choose two different groups.".into())
    }

    pub(super) fn higher_order_dialog(&mut self, ctx: &egui::Context) {
        let dialog = Dialog::AddHigherOrder;
        let Some((mut d, set)) = self.drafts.analyses.get(&dialog).cloned().and_then(|d| Some((d.clone(), self.model(d.model).ok()?.clone()))) else { return self.close_dialog(Some(dialog)) };
        self.sheet(ctx, dialog, actions::HIGHER_ORDER.icon, actions::HIGHER_ORDER.title, ui::width::MODAL_MD, |app, ui| {
            ui.add(
                egui::Label::new(ui::hint("A more general construct that stands for two or more others, such as service quality for its speed, staff and rooms. It repeats their indicators.")).wrap(),
            );
            heading(ui, "Its parts");
            let able: Vec<&str> = set.model.constructs.iter().filter(|c| !c.indicators.is_empty()).map(|c| c.name.as_str()).collect();
            d.parts.retain(|p| able.contains(&p.as_str()));
            ui::flow(ui, "parts", |line| {
                for name in &able {
                    let mut on = d.parts.iter().any(|p| p == name);
                    if line.piece(|ui| ui.checkbox(&mut on, *name).changed()) {
                        if on {
                            d.parts.push((*name).into());
                        } else {
                            d.parts.retain(|p| p != name);
                        }
                    }
                }
            });
            ui.add_space(space::S);
            let about = if d.measurement == Measurement::Reflective { "It shows in its parts: if it is high, all of them are." } else { "Its parts make it up, and need not go together." };
            ui::setting_row(ui, "Measurement", Some(about), |ui| {
                ui::segmented(ui, "Measurement", &mut d.measurement, &[(Measurement::Reflective, "Reflective"), (Measurement::Formative, "Formative")]);
            });
            heading(ui, "Name");
            ui.add(ui::TextEdit::singleline(&mut d.name).name("Name of the construct").hint_text("Higher order 1").desired_width(f32::INFINITY));
            let ready = if d.parts.len() < 2 {
                Err("Choose two or more constructs.".into())
            } else {
                Ok(("add_higher_order", arguments(json!({ "model": set.name, "name": or_null(&d.name), "parts": d.parts, "measurement": d.measurement }))))
            };
            app.drafts.analyses.insert(dialog, d);
            app.end("Add", true, ready);
        });
    }

    pub(super) fn two_stages_dialog(&mut self, ctx: &egui::Context) {
        let dialog = Dialog::MakeTwoStages;
        let Some((mut d, set)) = self.drafts.analyses.get(&dialog).cloned().and_then(|d| Some((d.clone(), self.model(d.model).ok()?.clone()))) else { return self.close_dialog(Some(dialog)) };
        let problems = self.checked(d.model).problems.clone();
        self.sheet(ctx, dialog, actions::TWO_STAGES.icon, format!("{}: {}", actions::TWO_STAGES.title, set.name), ui::width::MODAL_MD, |app, ui| {
            list_problems(ui, &problems);
            let higher = set.model.higher();
            for (whole, parts) in &higher {
                ui.add(egui::Label::new(format!("{whole} stands for {}.", mimamsa_data::listed(parts))).wrap());
            }
            ui.add_space(space::S);
            ui::segmented(ui, "Approach", &mut d.embedded, &[(false, "Disjoint two-stage"), (true, "Embedded two-stage")]);
            let about = if d.embedded {
                "Scores come from this model as it is. In the new model, all constructs are measured by them."
            } else {
                "Makes a first model with only the parts, and a second one where their scores are the indicators of the higher-order construct. Other constructs keep their indicators."
            };
            ui.add(egui::Label::new(ui::hint(about)).wrap());
            ui.add_space(space::S);
            let lost = set.model.paths_of_parts();
            if !lost.is_empty() {
                let lost: Vec<String> = lost.iter().map(|p| format!("{} → {}", p.from, p.to)).collect();
                ui::notice_small(ui, Status::Warning, &format!("The second stage has no parts any more, so it also lacks {}.", mimamsa_data::listed(&lost)));
            }
            heading(ui, "Name of the second stage");
            ui.add(ui::TextEdit::singleline(&mut d.name).name("Name of the second stage").hint_text(format!("{}, stage 2", set.name)).desired_width(f32::INFINITY));
            ui.add_space(space::S);
            let variables = set.data.map(|id| app.numeric(id)).unwrap_or_default();
            ui::fold(ui, "stages-more", "More settings", |ui| {
                choice(ui, "Missing answers", "For the scores. Rows that casewise deletion leaves out get none.", &mut d.pls.missing, &Gaps::ALL, gaps_name);
                more(ui, &mut d.pls, &set.model, false, &variables);
            });
            let ready = if !problems.is_empty() {
                Err("The model isn't complete yet.".into())
            } else if higher.is_empty() {
                Err("It has no higher-order construct.".into())
            } else {
                let mut all = json!({ "model": set.name, "name": or_null(&d.name), "embedded": d.embedded });
                add(&mut all, json!(d.pls));
                Ok(("make_two_stages", arguments(all)))
            };
            app.drafts.analyses.insert(dialog, d);
            app.end("Make models", true, ready);
        });
    }

    pub(super) fn segments_dialog(&mut self, ctx: &egui::Context) {
        let dialog = Dialog::AddSegments;
        let Some(mut d) = self.drafts.analyses.get(&dialog).cloned() else { return self.close_dialog(Some(dialog)) };
        let (Ok(name), Ok(report)) = (self.result(d.result).map(|r| r.name.clone()), self.report_of(d.result)) else { return self.close_dialog(Some(dialog)) };
        self.sheet(ctx, dialog, actions::ADD_SEGMENTS.icon, actions::ADD_SEGMENTS.title, ui::width::MODAL_SM, |app, ui| {
            ui.add(egui::Label::new(ui::hint("Saves who is in which segment as a new variable, and makes a group of each segment. Then see what sets them apart, or compare them.")).wrap());
            ui.add_space(space::S);
            if report.segments.len() > 1 {
                ui::setting_row(ui, "Solution", None, |ui| {
                    ui::select("solution", "Solution").selected_text(format!("{} segments", d.segments)).width(ui::width::INPUT_SM).show_ui(ui, |ui| {
                        for one in &report.segments {
                            ui.selectable_value(&mut d.segments, one.count, format!("{} segments", one.count));
                        }
                    });
                });
            }
            if let Some(one) = report.segments.iter().find(|s| s.count == d.segments) {
                for n in 1..=one.count {
                    let mark = char::from_digit(n as u32, 36);
                    let size = one.of.chars().filter(|c| Some(*c) == mark).count();
                    ui.label(format!("Segment {n}: {}", count(size, "row", "rows")));
                }
                let left = one.of.chars().filter(|c| *c == '.').count();
                if left > 0 {
                    ui.label(ui::hint(format!("{} rows that weren't used get no segment.", grouped(left))));
                }
            }
            let ready = Ok(("add_segments_to_data", json!({ "results": name, "segments": d.segments })));
            app.drafts.analyses.insert(dialog, d);
            app.end("Add", true, ready);
        });
    }
}

/// Consistent PLS-SEM, which only knows how to correct the weights of PLS-SEM.
fn corrected(ui: &mut egui::Ui, pls: &mut Pls) {
    if pls.scheme == Scheme::Gsca {
        pls.consistent = false;
    } else {
        ui::setting_toggle(ui, &mut pls.consistent, "Consistent PLS-SEM", Some("Corrects for measurement error in reflective constructs."));
    }
}

/// What few people change about a method itself.
fn fine_settings(ui: &mut egui::Ui, dialog: Dialog, d: &mut Draft) {
    match dialog {
        Dialog::PermuteGroups => {
            test(ui, &mut d.permutation.one_tailed, &mut d.permutation.level);
            corrected(ui, &mut d.pls);
        }
        Dialog::CompareGroups => {
            corrected(ui, &mut d.pls);
        }
        Dialog::FimixSegments => {
            ui::setting_toggle(ui, &mut d.fimix.intercepts, "Segments may differ in level", Some("Gives each regression an intercept of its own in each segment."));
            ui::setting_row(ui, "Most rounds of a start", None, |ui| {
                ui.add(ui::Number::new(&mut d.fimix.rounds).range(10..=100_000).step(100.0).width(ui::width::NUM_MD).name("Most rounds of a start"));
            });
            stop_at(ui, "Stop a start below", &mut d.fimix.stop, 5..=14, "A start ends once the likelihood improves by less than this, in relation to itself.");
        }
        Dialog::PosSegments => {
            ui::setting_toggle(ui, &mut d.pos.weighted, "Segments count by their size", Some("Otherwise small segments count as much as large ones."));
            ui::setting_toggle(ui, &mut d.pos.first, "Sort everyone in at first", Some("Begins with the segment that fits each person best, and goes on one by one from there."));
        }
        Dialog::AnalyzePaths => {
            choice(ui, "Confidence intervals", "Of what is bootstrapped. Percentile is the usual choice. Studentized takes about 50 times as long.", &mut d.bootstrap.interval, &Interval::ALL, |i| {
                match i {
                    Interval::BiasCorrected => "Bias-corrected (BCa)",
                    other => other.name(),
                }
            });
            test(ui, &mut d.bootstrap.one_tailed, &mut d.bootstrap.level);
        }
        Dialog::TestTetrads => {
            ui::setting_row(ui, "Test", None, |ui| {
                ui::segmented(ui, "Test", &mut d.bootstrap.one_tailed, &[(false, "Two-tailed"), (true, "One-tailed")]);
            });
        }
        _ => {}
    }
    let by_chance = !matches!(dialog, Dialog::MapImportance | Dialog::BlindfoldPls | Dialog::CompareGroups);
    if by_chance {
        // Whether it is a number is asked once more at the end.
        let _ = seed_row(ui, &mut d.seed);
    }
}

/// The command for a method, with the arguments that only it has.
fn asked(dialog: Dialog, d: &Draft) -> Result<(&'static str, Value), String> {
    let seed = typed_seed(&d.seed)?;
    let predict = json!(Predict { seed, ..d.predict.clone() });
    Ok(match dialog {
        Dialog::PredictPls => ("predict_pls", predict),
        Dialog::CompareModels => {
            let mut all = json!({ "with": d.with });
            add(&mut all, predict);
            ("compare_models", all)
        }
        Dialog::PermuteGroups => {
            let mut all = json!({ "groups": d.groups });
            add(&mut all, json!(Permutation { seed, ..d.permutation.clone() }));
            ("permute_groups", all)
        }
        Dialog::CompareGroups => {
            let mut all = json!({ "groups": d.groups });
            add(&mut all, json!(Bootstrap { seed, ..d.bootstrap.clone() }));
            ("compare_groups", all)
        }
        Dialog::MapImportance => {
            let ends = if d.same { [typed_number("The lowest possible answer", &d.range[0])?, typed_number("The highest possible answer", &d.range[1])?] } else { [None; 2] };
            if d.same && ends.contains(&None) {
                return Err("Give the lowest and the highest possible answer.".into());
            }
            ("map_importance", json!({ "target": d.target, "direct": d.direct, "lowest": ends[0], "highest": ends[1] }))
        }
        Dialog::FimixSegments => ("fimix_segments", json!(Fimix { seed, ..d.fimix.clone() })),
        Dialog::PosSegments => {
            let depth = match d.depth.trim() {
                "" => None,
                text => Some(text.parse().ok().filter(|n| *n > 0).ok_or("The people tried have to be a whole number.")?),
            };
            ("pos_segments", json!(Pos { seed, depth, ..d.pos.clone() }))
        }
        Dialog::TestTetrads => ("test_tetrads", json!({ "samples": d.bootstrap.samples, "level": d.bootstrap.level, "one_tailed": d.bootstrap.one_tailed, "seed": seed })),
        Dialog::AnalyzePaths => {
            let mut all = json!(d.process);
            add(&mut all, json!(Bootstrap { seed, ..d.bootstrap.clone() }));
            ("analyze_paths", all)
        }
        Dialog::FindComponents => ("find_components", json!({ "components": d.keep })),
        _ => ("blindfold_pls", json!({ "distance": d.distance })),
    })
}

/// Chooses one of some names.
fn one_of(ui: &mut egui::Ui, name: &str, now: &mut String, all: &[String]) {
    ui::select(("one of", name), name).selected_text(now.as_str()).width(ui::width::INPUT_SM).truncate().show_ui(ui, |ui| {
        for one in all {
            ui.selectable_value(now, one.clone(), one);
        }
    });
}
