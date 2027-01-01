//! Commands for the methods that build on a PLS-SEM model.

use mimamsa_data::Group;
use mimamsa_stats::{Bootstrap, Fimix, Permutation, Pls, Pos, Predict};
use schemars::JsonSchema;
use serde::Deserialize;

use super::results::{ResultsStatus, results_status};
use crate::analysis::Analysis;
use crate::app::App;
use crate::command::{Command, Effect};
use crate::jobs::Later;
use crate::project::Calculation;
use crate::tabs::Which;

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
            |app, a: Run<PermuteGroups>| {
                let groups = named(app, &a.model, &a.own.groups)?;
                a.start(app, |own| Analysis::Permutation { groups, settings: own.permutation })
            },
        ),
        Command::long(
            "compare_groups",
            "Calculate a multigroup analysis",
            Effect::Changes,
            "Compares two groups by bootstrapping each of them (PLS-MGA): the difference of every result with Henseler's test, the parametric test and Welch and Satterthwaite's. Also gives each group's own results. Use `permute_groups` first, which says whether groups may be compared at all.",
            |app, a: Run<CompareGroups>| {
                let groups = named(app, &a.model, &a.own.groups)?;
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
            |app, a: Run<Fimix>| a.start(app, Analysis::Fimix),
        ),
        Command::long(
            "pos_segments",
            "Form segments with PLS-POS",
            Effect::Changes,
            "Puts people into a given number of segments so that the model explains as much as possible in each. Unlike FIMIX-PLS, segments may also differ in how constructs are measured. Takes long with thousands of rows; give a smaller `depth` for a first look. `add_segments_to_data` then saves who is in which.",
            |app, a: Run<Pos>| a.start(app, Analysis::Pos),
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
    ]
}

/// What all of these methods need, and what is special to one of them.
#[derive(Deserialize, JsonSchema)]
struct Run<T> {
    /// The model. The one in front, if left out, or the one that the results in front are of.
    #[serde(default)]
    model: Option<String>,
    /// What to call the results. The model and the method, if left out.
    #[serde(default)]
    name: Option<String>,
    #[serde(flatten)]
    which: Which,
    #[serde(flatten)]
    own: T,
    #[serde(flatten)]
    pls: Pls,
}

impl<T> Run<T> {
    fn start(self, app: &mut App, analysis: impl FnOnce(T) -> Analysis) -> Result<Later<ResultsStatus>, String> {
        self.start_with(app, None, analysis)
    }

    fn start_with(self, app: &mut App, bootstrap: Option<Bootstrap>, analysis: impl FnOnce(T) -> Analysis) -> Result<Later<ResultsStatus>, String> {
        let model = app.to_calculate(&self.model)?;
        let how = Calculation { pls: self.pls, bootstrap, analysis: Some(analysis(self.own)), which: self.which, ..Calculation::default() };
        app.calculate(model, self.name, how, results_status)
    }
}

/// The groups of these names in the data of a model.
fn named(app: &App, model: &Option<String>, names: &[String; 2]) -> Result<[Group; 2], String> {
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
    if names[0] == names[1] {
        return Err("Choose two different groups.".into());
    }
    Ok([find(&names[0])?, find(&names[1])?])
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
