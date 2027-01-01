//! Pop-up windows that calculate a model, and for the results: another name,
//! and files of them.

use mimamsa_data::Gaps;
use mimamsa_model::{Kind, Measurement, Model, Problem};
use mimamsa_stats::{Bootstrap, CbSem, Estimator, Interval, Means, Pls, Products, Scale, Scheme, Start, StartingWeight, Units};
use mimamsa_ui::{self as ui, Status, space};
use serde_json::{Value, json};

use super::files::Pick;
use super::names::name_field;
use super::{arguments, new_name, which};
use crate::app::{App, Dialog};
use crate::commands::Export;
use crate::project::Kept;
use crate::settings::{expanded, shortened};
use crate::view::fields::pick_variable_or;
use crate::view::pages::gaps_name;

/// So many of a model's problems are listed.
const FEW: usize = 5;

#[derive(Default)]
pub(crate) struct Drafts {
    /// The model that is calculated, and how.
    model: u64,
    rows: which::Draft,
    pls: Pls,
    cbsem: CbSem,
    bootstrap: Bootstrap,
    /// Empty for any.
    seed: String,
    /// The results that are renamed or exported.
    of: u64,
    new_name: String,
    pub path: String,
    pub replace: bool,
    /// Tables are written as the window has arranged them.
    arranged: bool,
}

impl App {
    pub(super) fn prepare_results(&mut self, dialog: Dialog) -> Result<(), String> {
        if matches!(dialog, Dialog::RenameResults | Dialog::ExportResults) {
            let id = self.chosen_result(&None)?;
            let name = self.result(id)?.name.clone();
            let folder = self.project_mut()?.folder().to_path_buf();
            let file: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
            let d = &mut self.drafts.results;
            d.of = id;
            if dialog == Dialog::RenameResults {
                d.new_name = name;
            } else {
                (d.path, d.replace, d.arranged) = (shortened(&folder.join(format!("{}.xlsx", mimamsa_data::tidy(&file)))), false, false);
            }
            return Ok(());
        }
        // As the results in front were made, or else the last ones of this model.
        let model = self.to_calculate(&None)?;
        let set = self.model(model)?;
        if !dialog.calculates().contains(&set.model.kind) {
            return Err(format!("{} is a {} model. Open the window for that.", set.name, set.model.kind.name()));
        }
        let front = self.binder().map(|b| b.result);
        let document = self.project_mut()?.document.clone();
        let of_model = || document.results.iter().rev().filter(|r| r.model == model);
        let last = of_model().find(|r| Some(r.id) == front).or_else(|| of_model().next());
        let bootstrap = last.and_then(|r| r.how.bootstrap.clone()).or_else(|| of_model().find_map(|r| r.how.bootstrap.clone()));
        let groups = document.model(model).and_then(|m| document.get(m.data?)).map(|d| d.groups()).unwrap_or_default();
        let d = &mut self.drafts.results;
        d.model = model;
        d.rows = last.map(|r| which::Draft::like(&r.how, groups)).unwrap_or_default();
        d.pls = last.map(|r| r.how.pls.clone()).unwrap_or_default();
        d.cbsem = last.and_then(|r| r.how.cbsem.clone()).unwrap_or_default();
        d.bootstrap = bootstrap.unwrap_or_default();
        d.seed = d.bootstrap.seed.map_or_else(String::new, |s| s.to_string());
        Ok(())
    }

    pub(super) fn calculate_dialog(&mut self, ctx: &egui::Context, dialog: Dialog) {
        let id = self.drafts.results.model;
        let Ok(set) = self.model(id).cloned() else { return self.close_dialog(Some(dialog)) };
        let problems = self.checked(id).problems.clone();
        let rows = set.data.filter(|d| self.set(*d).is_ok_and(|d| !d.is_matrix()));
        let bootstrap = matches!(dialog, Dialog::BootstrapPls | Dialog::BootstrapCbsem);
        let covariance_based = dialog.calculates() == [Kind::CbSem];
        let (icon, title) = if bootstrap { ("dices", format!("Bootstrapping of {}", set.name)) } else { ("play", format!("Calculate {}", set.name)) };
        self.sheet(ctx, dialog, icon, title, ui::width::MODAL_MD, |app, ui| {
            list_problems(ui, &problems);
            let mut d = std::mem::take(&mut app.drafts.results);
            let seed = if bootstrap { samples(ui, &mut d.bootstrap, &mut d.seed) } else { Ok(None) };
            let about = if covariance_based {
                how_much(ui, &mut d.cbsem, &set.model)
            } else {
                let now = if d.pls.scheme == Scheme::Gsca { Scheme::Gsca } else { Scheme::Path };
                let mut method = (now, d.pls.consistent);
                ui::segmented(ui, "Method", &mut method, &[((Scheme::Path, false), "PLS-SEM"), ((Scheme::Path, true), "Consistent PLS-SEM"), ((Scheme::Gsca, false), "GSCA")]);
                if method.0 != now {
                    d.pls.scheme = method.0;
                }
                d.pls.consistent = method.1;
                match method {
                    (Scheme::Gsca, _) => "Generalized structured component analysis: finds the weights that explain all indicators and constructs together best.",
                    (_, true) => "Corrects for measurement error in reflective constructs, so that results are like those of CB-SEM.",
                    _ => "The usual choice: predicts and explains as much of the constructs as possible.",
                }
            };
            ui.add(egui::Label::new(ui::hint(about)).wrap());
            if let Some(data) = rows {
                d.rows.choose(app, ui, "calculate", data, true);
                let about = "Mean replacement uses all rows. Casewise deletion leaves out rows that lack an answer to any indicator of the model.";
                choice(ui, "Missing answers", about, if covariance_based { &mut d.cbsem.missing } else { &mut d.pls.missing }, &Gaps::ALL, gaps_name);
            }
            if covariance_based {
                estimator(ui, &mut d.cbsem);
            }
            let variables = rows.map(|id| app.numeric(id)).unwrap_or_default();
            let d_ref = &mut d;
            let mut all = |ui: &mut egui::Ui| if covariance_based { more_cbsem(ui, &mut d_ref.cbsem, &set.model) } else { more(ui, &mut d_ref.pls, &set.model, true, &variables) };
            if bootstrap {
                ui.add_space(space::S);
                ui::fold(ui, "bootstrap-more", "More settings", all);
            } else {
                all(ui);
            }
            let ready = if !problems.is_empty() {
                Err("The model isn't complete yet.".into())
            } else if let Some(lacks) = d.rows.lacks() {
                Err(lacks)
            } else {
                seed.map(|seed| {
                    let mut all = d.rows.arguments(json!({ "model": set.name }));
                    add(&mut all, if covariance_based { json!(d.cbsem) } else { json!(d.pls) });
                    if bootstrap {
                        add(&mut all, json!(Bootstrap { seed, ..d.bootstrap.clone() }));
                    }
                    let command = match (covariance_based, bootstrap) {
                        (false, false) => "estimate_pls",
                        (false, true) => "bootstrap_pls",
                        (true, false) => "estimate_cbsem",
                        (true, true) => "bootstrap_cbsem",
                    };
                    (command, arguments(all))
                })
            };
            app.drafts.results = d;
            app.end("Calculate", true, ready);
        });
    }

    /// The variables of some data that are numbers.
    pub(super) fn numeric(&self, data: u64) -> Vec<Kept> {
        let set = self.set(data).ok().filter(|d| !d.is_matrix());
        set.into_iter().flat_map(|d| d.variables()).filter(|v| v.variable.scale != mimamsa_data::Scale::Text).cloned().collect()
    }

    pub(super) fn rename_results_dialog(&mut self, ctx: &egui::Context) {
        let Ok(old) = self.result(self.drafts.results.of).map(|r| r.name.clone()) else { return self.close_dialog(Some(Dialog::RenameResults)) };
        self.sheet(ctx, Dialog::RenameResults, "pencil", format!("Rename {old}"), ui::width::MODAL_SM, |app, ui| {
            let text = &mut app.drafts.results.new_name;
            name_field(ui, "Name of the results", text);
            let ready = new_name(text).map(|name| ("rename_results", json!({ "results": old, "new_name": name }))).ok_or("Give the results a name.".into());
            app.end("Rename", true, ready);
        });
    }

    pub(super) fn export_results_dialog(&mut self, ctx: &egui::Context) {
        let Ok(name) = self.result(self.drafts.results.of).map(|r| r.name.clone()) else { return self.close_dialog(Some(Dialog::ExportResults)) };
        self.sheet(ctx, Dialog::ExportResults, "file-up", format!("Export {name}"), ui::width::MODAL_LG, |app, ui| {
            let kind = Export::of(&expanded(app.drafts.results.path.trim())).ok();
            ui::segments(ui, "Format", |s| {
                for (one, ending) in Export::ALL {
                    let text = match one {
                        Export::Excel => "Excel".into(),
                        _ => ending.to_uppercase(),
                    };
                    if s.add(kind == Some(one), text).clicked() {
                        let d = &mut app.drafts.results;
                        let path = std::path::PathBuf::from(d.path.trim());
                        (d.path, d.replace) = (path.with_extension(ending).to_string_lossy().into_owned(), false);
                    }
                }
            });
            let text = match kind {
                Some(Export::Excel) => "All tables and charts, with a sheet for each section. Numbers are kept in full.",
                Some(Export::Html) => "All tables and charts on one page, to read in a browser, print or send.",
                _ => "The model with the numbers that are on it now.",
            };
            ui.label(ui::hint(text));
            let arranged = matches!(kind, Some(Export::Excel | Export::Html)) && app.binders.iter().any(|b| b.result == app.drafts.results.of && !b.arranged.is_empty());
            if arranged {
                ui.add_space(space::S);
                ui.checkbox(&mut app.drafts.results.arranged, "Sort, filter and hide columns as in the window");
            }
            ui.add_space(space::M);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Browse…").clicked() {
                        app.browse(Pick::Results);
                    }
                    let d = &mut app.drafts.results;
                    if ui.add(ui::TextEdit::singleline(&mut d.path).name("File").desired_width(f32::INFINITY)).changed() {
                        d.replace = false;
                    }
                });
            });
            let d = &mut app.drafts.results;
            let path = expanded(d.path.trim());
            if path.is_file() {
                ui.add_space(space::S);
                ui.checkbox(&mut d.replace, "Replace the file that is there");
            }
            let ready = if d.path.trim().is_empty() {
                Err("Choose a file.".into())
            } else if let Err(problem) = Export::of(&path) {
                Err(problem)
            } else if path.is_file() && !d.replace {
                Err("There is a file of this name.".into())
            } else {
                Ok(("export_results", json!({ "results": name, "path": d.path.trim(), "replace": d.replace, "arranged": arranged && d.arranged })))
            };
            app.end("Export", true, ready);
        });
    }
}

/// What is wrong with the model that is to be calculated.
pub(super) fn list_problems(ui: &mut egui::Ui, problems: &[Problem]) {
    for problem in problems.iter().take(FEW) {
        ui::notice_small(ui, Status::Warning, &problem.text);
    }
    if problems.len() > FEW {
        ui.label(ui::hint(format!("and {} more", problems.len() - FEW)));
    }
    if !problems.is_empty() {
        ui.add_space(space::M);
    }
}

/// Adds these fields to the others.
pub(super) fn add(all: &mut Value, more: Value) {
    if let (Value::Object(all), Value::Object(more)) = (all, more) {
        all.extend(more);
    }
}

/// How samples are drawn. Gives the seed.
pub(super) fn samples(ui: &mut egui::Ui, b: &mut Bootstrap, seed: &mut String) -> Result<Option<u64>, String> {
    ui::setting_row(ui, "Samples", Some("10,000 for what you publish. With fewer, results change a little from one seed to another."), |ui| {
        ui.add(ui::Number::new(&mut b.samples).range(100..=100_000).step(1000.0).width(ui::width::NUM_MD).name("Samples"));
    });
    ui::setting_row(ui, "Results", Some("All adds the quality criteria and the model fit to paths, effects, loadings and weights. That takes longer."), |ui| {
        ui::segmented(ui, "Results", &mut b.complete, &[(false, "Most important"), (true, "All")]);
    });
    choice(ui, "Confidence intervals", "Percentile is the usual choice. Studentized takes about 50 times as long.", &mut b.interval, &Interval::ALL, |i| match i {
        Interval::BiasCorrected => "Bias-corrected (BCa)",
        other => other.name(),
    });
    test(ui, &mut b.one_tailed, &mut b.level);
    let seed = seed_row(ui, seed);
    ui.add_space(space::M);
    seed
}

/// How a test decides.
pub(super) fn test(ui: &mut egui::Ui, one_tailed: &mut bool, level: &mut f64) {
    ui::setting_row(ui, "Test", Some("In one direction only if theory says whether effects are positive or negative."), |ui| {
        ui::segmented(ui, "Test", one_tailed, &[(false, "Two-tailed"), (true, "One-tailed")]);
    });
    ui::setting_row(ui, "Significance level", None, |ui| {
        ui.add(ui::Number::new(level).range(0.001..=0.5).step(0.01).width(ui::width::NUM_MD).name("Significance level"));
    });
}

pub(super) fn seed_row(ui: &mut egui::Ui, text: &mut String) -> Result<Option<u64>, String> {
    ui::setting_row(ui, "Seed", Some("The same seed gives the same results again. Without one, a new one is chosen and noted in the results."), |ui| {
        ui.add(ui::TextEdit::singleline(text).name("Seed").hint_text("Any").desired_width(ui::width::NUM_MD));
    });
    typed_seed(text)
}

pub(super) fn typed_seed(text: &str) -> Result<Option<u64>, String> {
    match text.trim() {
        "" => Ok(None),
        text => text.parse().map(Some).map_err(|_| "The seed has to be a whole number.".into()),
    }
}

/// What few people change. Not every method lets scores have other units.
pub(super) fn more(ui: &mut egui::Ui, pls: &mut Pls, model: &Model, units: bool, variables: &[Kept]) {
    // Consistent PLS only knows how to correct weights of PLS-SEM.
    let schemes: Vec<Scheme> = Scheme::ALL.into_iter().filter(|s| *s != Scheme::Gsca || !pls.consistent).collect();
    choice(ui, "Weighting scheme", "How connected constructs shape each other's weights. Path is the usual choice.", &mut pls.scheme, &schemes, Scheme::name);
    if units {
        choice(ui, "Scores", "What paths and effects are measured in. Loadings and quality criteria are always standardized.", &mut pls.units, &Units::ALL, Units::name);
    }
    ui::setting_row(ui, "Most iterations", Some("With 0, indicators keep the weights they start with (sum scores)."), |ui| {
        ui.add(ui::Number::new(&mut pls.iterations).range(0..=100_000).step(100.0).width(ui::width::NUM_MD).name("Most iterations"));
    });
    stop_at(ui, "Stop at a change below", &mut pls.stop, 1..=12, "The algorithm stops once the weights change by less than this.");
    if !variables.is_empty() {
        ui::setting_row(ui, "Weighting variable", Some("Says how much each row counts, such as a survey weight (weighted PLS)."), |ui| {
            let mut name = pls.weight.clone().unwrap_or_default();
            let id = ui.scope_id().with("weight");
            if !name.is_empty() && ui::row_icon(ui, "x", "Weight all rows the same").clicked() {
                name.clear();
            }
            pick_variable_or(ui, id, "Weighting variable", ui::width::INPUT_SM, variables, &mut name, "None", |_| true);
            pls.weight = Some(name).filter(|n| !n.is_empty());
        });
    }
    if pls.consistent {
        ui::setting_toggle(ui, &mut pls.connect_all, "Connect all constructs for the weights", Some("Can make consistent PLS steadier. The paths that are estimated stay those of the model."));
    }
    starting_weights(ui, pls, model);
}

/// What indicators weigh before the algorithm begins.
fn starting_weights(ui: &mut egui::Ui, pls: &mut Pls, model: &Model) {
    // Those of another model, or of indicators that are gone.
    let several = || model.constructs.iter().filter(|c| c.indicators.len() > 1);
    let all = || several().flat_map(|c| c.indicators.iter().map(|i| (c.name.as_str(), i.name.as_str())));
    pls.starting_weights.retain(|s| all().any(|(c, i)| (c, i) == (s.construct.as_str(), s.indicator.as_str())));
    if several().next().is_none() {
        return;
    }
    let mut own = !pls.starting_weights.is_empty();
    let about = "All 1 is the usual choice. With others, results only differ in their signs: a construct points in the direction of the indicators that count at the start.";
    let changed = ui::setting_row(ui, "Starting weights", Some(about), |ui| ui::segmented(ui, "Starting weights", &mut own, &[(false, "All 1"), (true, "My own")]));
    if changed {
        let one = |(construct, indicator): (&str, &str)| StartingWeight { construct: construct.into(), indicator: indicator.into(), weight: 1.0 };
        pls.starting_weights = if own { all().map(one).collect() } else { Vec::new() };
    }
    if !own {
        return;
    }
    for construct in several() {
        ui::group_title(ui, construct.name.clone(), None);
        for indicator in &construct.indicators {
            let name = &indicator.name;
            let at = |s: &StartingWeight| s.construct == construct.name && s.indicator == *name;
            if !pls.starting_weights.iter().any(at) {
                pls.starting_weights.push(StartingWeight { construct: construct.name.clone(), indicator: name.clone(), weight: 1.0 });
            }
            let mut alone = false;
            ui::setting_row(ui, name, None, |ui| {
                alone = ui::row_icon(ui, "target", &format!("Start {} with {name} alone", construct.name)).clicked();
                if let Some(s) = pls.starting_weights.iter_mut().find(|s| at(s)) {
                    ui.add(ui::Number::new(&mut s.weight).range(-100.0..=100.0).step(1.0).width(ui::width::NUM_MD).name(format!("Starting weight of {name} for {}", construct.name)));
                }
            });
            if alone {
                pls.starting_weights.iter_mut().filter(|s| s.construct == construct.name).for_each(|s| s.weight = if s.indicator == *name { 1.0 } else { 0.0 });
            }
        }
    }
}

/// Chooses between a whole CB-SEM model and its measurement. Says what that is.
pub(super) fn how_much(ui: &mut egui::Ui, cb: &mut CbSem, model: &Model) -> &'static str {
    if model.paths.is_empty() {
        return "A confirmatory factor analysis (CFA): how well the indicators measure the constructs. There are no paths to estimate.";
    }
    ui::segmented(ui, "Model", &mut cb.measurement_only, &[(false, "Whole model"), (true, "Measurement only (CFA)")]);
    if cb.measurement_only {
        "How well the indicators measure the constructs. Paths are left out, and all constructs covary. Look at this first."
    } else {
        "How the constructs are measured, and what has an effect on what."
    }
}

/// How a CB-SEM model is brought close to the data.
pub(super) fn estimator(ui: &mut egui::Ui, cb: &mut CbSem) {
    let about = match cb.estimator {
        Estimator::Ml => "The usual choice. It supposes that answers are normally distributed.",
        Estimator::Mlm | Estimator::Mlmv | Estimator::Mlmvs | Estimator::Mlr => {
            "Gives the same numbers as ML. Standard errors and chi-square are corrected for answers that aren't normally distributed."
        }
        Estimator::Gls => "Like ML, but weighted by the data instead of the model. Seldom better.",
        Estimator::Uls => "All covariances count the same. Indicators need the same scale.",
        Estimator::Dwls => "Covariances that are less sure count less. Supposes no distribution.",
        Estimator::Wls => "Supposes no distribution, but needs thousands of rows.",
    };
    ui::setting_row(ui, "Estimator", Some(about), |ui| {
        ui::select("estimator", "Estimator").selected_text(cb.estimator.name()).width(ui::width::INPUT_MD).truncate().show_ui(ui, |ui| {
            for one in Estimator::ALL {
                ui.selectable_value(&mut cb.estimator, one, one.name());
            }
        });
    });
}

/// What few people change about a CB-SEM model.
pub(super) fn more_cbsem(ui: &mut egui::Ui, cb: &mut CbSem, model: &Model) {
    if !cb.measurement_only && !model.moderations.is_empty() {
        let about = "How a moderator's indicators are multiplied with those of the construct it acts on. Double mean centering is the usual choice.";
        choice(ui, "Products of indicators", about, &mut cb.products, &Products::ALL, Products::name);
        ui::setting_row(ui, "Multiply", Some("Matched pairs are the first with the first, the second with the second, and so on. That makes fewer products."), |ui| {
            ui::segmented(ui, "Multiply", &mut cb.matched_products, &[(false, "Each with each"), (true, "Matched pairs")]);
        });
        ui::setting_toggle(ui, &mut cb.correlate_products, "Errors of products covary", Some("Those of products that share an indicator."));
    }
    let formative = model.constructs.iter().any(|c| c.measurement == Measurement::Formative);
    choice(ui, "Scale of constructs", "Constructs have no units of their own. Standardized results are the same either way.", &mut cb.scale, &Scale::ALL, Scale::name);
    choice(ui, "Means", "Only needed to compare means, or for growth models.", &mut cb.means, &Means::ALL, Means::name);
    if !cb.measurement_only {
        ui::setting_toggle(ui, &mut cb.correlate_exogenous, "Exogenous constructs covary", Some("Those that no path leads to. Without this, only the covariances that are drawn count."));
    }
    if formative {
        ui::setting_toggle(ui, &mut cb.correlate_formative, "Formative indicators covary", Some("Those of the same construct, with each other."));
    }
    ui::setting_row(ui, "Modification indices from", Some("Smaller ones aren't listed. 3.84 is significant at 5%."), |ui| {
        ui.add(ui::Number::new(&mut cb.changes_from).range(0.0..=1000.0).step(1.0).width(ui::width::NUM_MD).name("Modification indices from"));
    });
    choice(ui, "Start values", "Where the estimation begins. Ones and zeros can help if it finds no solution.", &mut cb.start, &Start::ALL, Start::name);
    ui::setting_row(ui, "Most rounds", None, |ui| {
        ui.add(ui::Number::new(&mut cb.iterations).range(1..=100_000).step(100.0).width(ui::width::NUM_MD).name("Most rounds"));
    });
    stop_at(ui, "Stop at a change below", &mut cb.stop, 3..=10, "The estimation stops once the numbers change by less than this, compared with how sure they are.");
}

/// A power of ten.
pub(super) fn stop_at(ui: &mut egui::Ui, name: &str, stop: &mut u32, range: std::ops::RangeInclusive<u32>, about: &str) {
    ui::setting_row(ui, name, Some(about), |ui| {
        let power = |v: f64, _| format!("10^-{v:.0}");
        let typed = |text: &str| text.trim().rsplit('-').next().and_then(|t| t.parse().ok());
        ui.add(ui::Number::new(stop).range(range).formatter(power).parser(typed).width(ui::width::NUM_MD).name(name));
    });
}

/// A setting with a few choices.
pub(super) fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, name: &str, about: &str, now: &mut T, all: &[T], called: impl Fn(T) -> &'static str) {
    ui::setting_row(ui, name, Some(about), |ui| {
        ui::select(("choice", name), name).selected_text(called(*now)).width(ui::width::INPUT_SM).show_ui(ui, |ui| {
            for one in all {
                ui.selectable_value(now, *one, called(*one));
            }
        });
    });
}
