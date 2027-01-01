//! Commands for the methods that build on a model.

use mimamsa_data::Group;
use mimamsa_model::Param;
use mimamsa_stats::{Alike, Bootstrap, CbSem, Fimix, Permutation, Pls, Pos, Predict, Process};
use schemars::JsonSchema;
use serde::Deserialize;

use super::results::{ResultsStatus, results_status};
use crate::analysis::Analysis;
use crate::app::App;
use crate::command::{Command, Effect};
use crate::jobs::Later;
use crate::project::Calculation;
use crate::tabs::{Each, Which};

pub(super) fn list() -> Vec<Command> {
    vec![
        Command::long(
            "predict_pls",
            "Calculate PLSpredict and CVPAT",
            Effect::Changes,
            "Tests how well a PLS-SEM model predicts the answers of people it wasn't estimated from: Q²predict, and its errors compared with those of a linear model and of the average answer, for each indicator. CVPAT says whether that is more than chance. Keeps the results in the project and opens them.",
            |app, a: Run<Predict>| a.start(app, Analysis::Predict),
        ),
        Command::long(
            "compare_models",
            "Compare two models",
            Effect::Changes,
            "Says which of two PLS-SEM models of the same data is the better one: which predicts better and whether that is more than chance (CVPAT), and which has the lower BIC. Both need at least one construct that paths lead to, with the same name and indicators. To try a variant, use `copy_model` and change the copy.",
            |app, a: Run<CompareModels>| a.start(app, |own| Analysis::Compare { with: own.with, predict: own.predict }),
        ),
        Command::long(
            "permute_groups",
            "Compare groups by permutation",
            Effect::Changes,
            "Tests whether two groups differ, by putting people into two groups at random many times. First says whether the constructs mean the same in both groups (measurement invariance, MICOM), and then which paths, effects, loadings and weights differ. Start here when you compare groups. `make_groups` and `add_group` make groups.",
            |app, a: Run<PermuteGroups, Which>| {
                let groups = two(app, &a.model, &a.own.groups)?;
                a.start(app, |own| Analysis::Permutation { groups, settings: own.permutation })
            },
        ),
        Command::long(
            "compare_groups",
            "Calculate a multigroup analysis",
            Effect::Changes,
            "Compares two groups by bootstrapping each of them (PLS-MGA): the difference of every result with Henseler's test, the parametric test and Welch and Satterthwaite's. Also gives each group's own results. Use `permute_groups` first, which says whether groups may be compared at all.",
            |app, a: Run<CompareGroups, Which>| {
                let groups = two(app, &a.model, &a.own.groups)?;
                let bootstrap = a.own.bootstrap.clone();
                a.start_with(app, Some(bootstrap), |_| Analysis::Multigroup { groups })
            },
        ),
        Command::long(
            "map_importance",
            "Calculate an importance-performance map",
            Effect::Changes,
            "Shows what to improve first for a target construct (IPMA): how much each construct and indicator that leads to it matters, and how well it does on a scale from 0 to 100. This needs the lowest and the highest possible answers. Set them once with `change_variables`, or give them here if they are the same for all indicators.",
            |app, a: Run<MapImportance>| {
                let range = match (a.own.lowest, a.own.highest) {
                    (None, None) => None,
                    (Some(low), Some(high)) => Some([low, high]),
                    _ => return Err("Give both the lowest and the highest possible answer, or neither.".into()),
                };
                a.start(app, |own| Analysis::Importance { target: own.target, direct: own.direct, range })
            },
        ),
        Command::long(
            "fimix_segments",
            "Look for segments with FIMIX-PLS",
            Effect::Changes,
            "Finds out whether there are groups of people with other paths than the rest, which nobody knew of. Tries every number of segments up to the one you give, and says which fits best (AIC3, CAIC and others). `add_segments_to_data` then saves who is in which.",
            |app, a: Run<Fimix, Which>| a.start(app, Analysis::Fimix),
        ),
        Command::long(
            "pos_segments",
            "Form segments with PLS-POS",
            Effect::Changes,
            "Puts people into a given number of segments so that the model explains as much as possible in each. Unlike FIMIX-PLS, segments may also differ in how constructs are measured. Takes long with thousands of rows; give a smaller `depth` for a first look. `add_segments_to_data` then saves who is in which.",
            |app, a: Run<Pos, Which>| a.start(app, Analysis::Pos),
        ),
        Command::long(
            "test_tetrads",
            "Test reflective or formative (CTA-PLS)",
            Effect::Changes,
            "Tests for each construct with four or more indicators whether it can be measured reflectively, or whether a formative measurement fits better (confirmatory tetrad analysis). A significance level of 0.1 is usual.",
            |app, a: Run<TestTetrads>| {
                let TestTetrads { samples, level, one_tailed, seed } = a.own;
                a.start_with(app, Some(Bootstrap { samples, level, one_tailed, seed, ..Bootstrap::default() }), |_| Analysis::Tetrads)
            },
        ),
        Command::long(
            "find_components",
            "Calculate principal components",
            Effect::Changes,
            "Explores what the indicators of a model measure, without the model (PCA): eigenvalues with a scree plot, loadings on the components, and whether each construct's indicators measure one thing.",
            |app, a: Run<FindComponents>| a.start(app, |own| Analysis::Components { keep: own.components }),
        ),
        Command::long(
            "blindfold_pls",
            "Calculate blindfolding",
            Effect::Changes,
            "Gives Stone and Geisser's Q² by taking out answers and filling them in again. Only to compare with older studies: `predict_pls` has replaced it.",
            |app, a: Run<BlindfoldPls>| a.start(app, |own| Analysis::Blindfold { distance: own.distance }),
        ),
        Command::long(
            "analyze_paths",
            "Calculate mediation and moderation (PROCESS)",
            Effect::Changes,
            "Works out a PLS-SEM model with ordinary regressions instead, as Hayes's PROCESS does, for any model that is drawn and not just for templates. Each construct is the mean of its indicators. Gives coefficients with standard errors, what moderation adds to R², how strong a moderated path is while the moderator is low or high and from where on it is significant (Johnson-Neyman), and bootstrapped indirect effects, conditional indirect effects and the index of moderated mediation. For mediation draw the ways over the mediators as paths, and for moderation use `add_moderators`. `controls` holds other variables constant. `add_scores_to_data` then saves the means.",
            |app, a: AnalyzePaths| {
                let model = app.to_calculate(&a.model)?;
                let how = Calculation { bootstrap: Some(a.bootstrap), analysis: Some(Analysis::Process(a.process)), ..a.rows.into() };
                app.calculate(model, a.name, how, results_status)
            },
        ),
        Command::long(
            "test_invariance",
            "Test measurement invariance",
            Effect::Changes,
            "Tests whether two or more groups measure the constructs of a CB-SEM model in the same way, as they have to before they are compared. Makes more and more equal in all groups, step by step: nothing (configural), loadings (weak), intercepts (strong), and then error variances (strict) or the means of constructs. Says for each step how much worse the model fits, and which numbers differ most. Weak invariance lets you compare paths, strong invariance also means. Usually done with `measurement_only`. If a step fails because of a few numbers, name them in `except` and test again (partial invariance).",
            |app, a: RunCb<TestInvariance, Which>| {
                let groups = named(app, &a.model, &a.own.groups)?;
                a.start(app, |own| Analysis::Invariance { groups, strict: own.strict, except: own.except })
            },
        ),
        Command::long(
            "compare_cbsem_groups",
            "Calculate a multigroup CB-SEM",
            Effect::Changes,
            "Estimates a CB-SEM model for two or more groups at once, and compares them: how much each path, effect, loading and mean differs, with p values, whether the paths differ at all, and how well the model fits all groups together. `level` says what the groups share. Use `test_invariance` first, and then the highest level that holds: `weak` at least, to compare paths.",
            |app, a: RunCb<CompareCbsemGroups, Which>| {
                let groups = named(app, &a.model, &a.own.groups)?;
                a.start(app, |own| Analysis::Groups { groups, alike: own.alike })
            },
        ),
        Command::long(
            "compare_cbsem_models",
            "Compare how well two models fit",
            Effect::Changes,
            "Says which of two CB-SEM models of the same indicators fits better. If one is the other with fewer numbers to estimate, such as without a path, the chi-square difference test says whether that makes it worse by more than chance. For any two models, AIC and BIC do. To try a variant, use `copy_model` and change the copy.",
            |app, a: RunCb<CompareCbsemModels>| a.start(app, |own| Analysis::Fit { with: own.with }),
        ),
    ]
}

/// What all of these methods need, and what is special to one of them.
#[derive(Deserialize, JsonSchema)]
struct Run<T, W = Each> {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: W,
    #[serde(flatten)]
    own: T,
    #[serde(flatten)]
    pls: Pls,
}

impl<T, W: Into<Calculation>> Run<T, W> {
    fn start(self, app: &mut App, analysis: impl FnOnce(T) -> Analysis) -> Result<Later<ResultsStatus>, String> {
        self.start_with(app, None, analysis)
    }

    fn start_with(self, app: &mut App, bootstrap: Option<Bootstrap>, analysis: impl FnOnce(T) -> Analysis) -> Result<Later<ResultsStatus>, String> {
        let model = app.to_calculate(&self.model)?;
        let how = Calculation { pls: self.pls, bootstrap, analysis: Some(analysis(self.own)), ..self.rows.into() };
        app.calculate(model, self.name, how, results_status)
    }
}

/// Regressions have no weights to find, so this one doesn't need what PLS-SEM does.
#[derive(Deserialize, JsonSchema)]
struct AnalyzePaths {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: Each,
    #[serde(flatten)]
    process: Process,
    #[serde(flatten)]
    bootstrap: Bootstrap,
}

/// The same for those that build on CB-SEM.
#[derive(Deserialize, JsonSchema)]
struct RunCb<T, W = Each> {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    rows: W,
    #[serde(flatten)]
    own: T,
    #[serde(flatten)]
    cbsem: CbSem,
}

impl<T, W: Into<Calculation>> RunCb<T, W> {
    fn start(self, app: &mut App, analysis: impl FnOnce(T) -> Analysis) -> Result<Later<ResultsStatus>, String> {
        let model = app.to_calculate(&self.model)?;
        let how = Calculation { cbsem: Some(self.cbsem), analysis: Some(analysis(self.own)), ..self.rows.into() };
        app.calculate(model, self.name, how, results_status)
    }
}

fn two(app: &App, model: &Option<String>, names: &[String; 2]) -> Result<[Group; 2], String> {
    named(app, model, names)?.try_into().map_err(|_| "Two groups are needed.".into())
}

/// The groups of these names in the data of a model.
fn named(app: &App, model: &Option<String>, names: &[String]) -> Result<Vec<Group>, String> {
    let set = app.model(app.to_calculate(model)?)?;
    let data = app.set(set.data.ok_or("The model has no data. Choose the data it is for first.")?)?;
    let groups = data.groups();
    let find = |name: &String| {
        groups.iter().find(|g| g.name == *name).cloned().ok_or_else(|| {
            let all: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
            if all.is_empty() {
                format!("{} has no groups yet. Make some first, from the values of a variable or with conditions of your own.", data.name)
            } else {
                format!("There is no group called {name}. There is {}.", mimamsa_data::listed(&all))
            }
        })
    };
    if names.iter().enumerate().any(|(i, name)| names[..i].contains(name)) {
        return Err("Choose different groups.".into());
    }
    names.iter().map(find).collect()
}

#[derive(Deserialize, JsonSchema)]
struct CompareModels {
    /// The name of the other model.
    with: String,
    #[serde(flatten)]
    predict: Predict,
}

#[derive(Deserialize, JsonSchema)]
struct PermuteGroups {
    /// The names of the two groups.
    groups: [String; 2],
    #[serde(flatten)]
    permutation: Permutation,
}

#[derive(Deserialize, JsonSchema)]
struct CompareGroups {
    /// The names of the two groups.
    groups: [String; 2],
    #[serde(flatten)]
    bootstrap: Bootstrap,
}

#[derive(Deserialize, JsonSchema)]
struct MapImportance {
    /// The construct that is to be improved.
    target: String,
    /// Only shows constructs with a path to the target, and not those that lead to it over others.
    #[serde(default)]
    direct: bool,
    /// The lowest possible answer to all indicators, such as 1. If left out, that of each variable, or else the lowest answer given.
    #[serde(default)]
    lowest: Option<f64>,
    /// The highest possible answer to all indicators, such as 7.
    #[serde(default)]
    highest: Option<f64>,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(default)]
struct TestTetrads {
    /// How many bootstrap samples are drawn.
    #[schemars(range(min = 100, max = 100000))]
    samples: u32,
    /// The significance level. It is divided among the tetrads of each construct.
    #[schemars(range(min = 0.001, max = 0.5))]
    level: f64,
    /// Tests in one direction only.
    one_tailed: bool,
    /// The same seed draws the same samples. Left out, a new one is chosen and noted in the results.
    seed: Option<u64>,
}

impl Default for TestTetrads {
    fn default() -> Self {
        Self { samples: Bootstrap::default().samples, level: 0.1, one_tailed: false, seed: None }
    }
}

#[derive(Deserialize, JsonSchema)]
struct FindComponents {
    /// How many components to keep. Those with an eigenvalue above 1, if left out.
    #[serde(default)]
    components: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct BlindfoldPls {
    /// Every so many answers, one is taken out. From 5 to 12. The number of rows must not be divisible by it.
    #[serde(default = "seven")]
    distance: u32,
}

fn seven() -> u32 {
    7
}

#[derive(Deserialize, JsonSchema)]
struct TestInvariance {
    /// The names of two or more groups. Others are compared with the first one.
    groups: Vec<String>,
    /// Also tests whether error variances are equal, before the means of constructs. Few studies need that.
    #[serde(default)]
    strict: bool,
    /// Numbers that differ between groups in all steps (partial invariance). Loadings count from weak invariance on, intercepts from strong invariance on.
    #[serde(default)]
    except: Vec<Param>,
}

#[derive(Deserialize, JsonSchema)]
struct CompareCbsemGroups {
    /// The names of two or more groups.
    groups: Vec<String>,
    #[serde(flatten)]
    alike: Alike,
}

#[derive(Deserialize, JsonSchema)]
struct CompareCbsemModels {
    /// The name of the other model.
    with: String,
}
