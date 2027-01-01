//! What can be worked out from a model beyond its own results, such as
//! predictions or segments: how each method is set up, and how those that
//! build on PLS-SEM run. Those of CB-SEM do so in `together.rs`.

use std::hash::{BuildHasher, Hasher};
use std::sync::Arc;

use mimamsa_data::{Condition, Data, Group, Progress, Rows, describe_all, matching};
use mimamsa_model::{Kind, Model, Param};
use mimamsa_report::{
    About, Report, blindfold_report, components_report, fimix_report, ipma_report, multigroup_report, permutation_report, pos_report, predict_report, process_report, tetrads_report, versus_report,
};
use mimamsa_stats::{
    Alike, Bootstrap, Estimate, Fimix, Mat, Permutation, Plan, Pls, Pos, Predict, Process, Sample, Units, blindfold, components, estimate, fimix, ipma, multigroup, permute, pos, predict,
    predict_both, process, tetrads,
};
use serde::{Deserialize, Serialize};

use crate::project::{Calculation, MATRIX};
use crate::results::{Source, sampled};
use crate::together::apart;

/// A method that builds on a model, with its settings. The last ones are for
/// CB-SEM, and all others for PLS-SEM.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Analysis {
    /// How well the model predicts (PLSpredict and CVPAT).
    Predict(Predict),
    /// Which of two models predicts better. The other one is known by its name.
    Compare {
        with: String,
        predict: Predict,
    },
    /// How two groups differ from groups that are made at random, with MICOM.
    Permutation {
        groups: [Group; 2],
        settings: Permutation,
    },
    /// How two groups differ that are bootstrapped one by one.
    Multigroup {
        groups: [Group; 2],
    },
    /// The importance-performance map.
    Importance {
        target: String,
        /// Only constructs with a path to the target.
        direct: bool,
        /// The lowest and highest possible answer to all indicators. Those of
        /// each variable, if left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<[f64; 2]>,
    },
    Fimix(Fimix),
    Pos(Pos),
    /// Confirmatory tetrad analysis, from bootstrap samples.
    Tetrads,
    Components {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep: Option<u32>,
    },
    Blindfold {
        distance: u32,
    },
    /// Mediation and moderation with regressions, which are bootstrapped.
    Process(Process),
    /// Two or more groups in one model, which share some of its numbers.
    Groups {
        groups: Vec<Group>,
        #[serde(default)]
        alike: Alike,
    },
    /// Whether groups measure constructs in the same way, step by step.
    Invariance {
        groups: Vec<Group>,
        /// Goes on to error variances.
        #[serde(default)]
        strict: bool,
        /// Numbers that differ all the same.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        except: Vec<Param>,
    },
    /// Which of two models fits better. The other one is known by its name.
    Fit {
        with: String,
    },
}

impl Analysis {
    /// What it is called while it runs.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Predict(_) => "PLSpredict",
            Self::Compare { .. } => "Comparison",
            Self::Permutation { .. } => "Permutation test",
            Self::Multigroup { .. } => "Multigroup analysis",
            Self::Importance { .. } => "Importance-performance map",
            Self::Fimix(_) => "FIMIX-PLS",
            Self::Pos(_) => "PLS-POS",
            Self::Tetrads => "Tetrad analysis",
            Self::Components { .. } => "Principal components",
            Self::Blindfold { .. } => "Blindfolding",
            Self::Process(_) => "Mediation and moderation",
            Self::Groups { .. } => "Multigroup CB-SEM",
            Self::Invariance { .. } => "Measurement invariance",
            Self::Fit { .. } => "Comparison of fit",
        }
    }

    /// The groups that it compares, if it does.
    pub fn groups(&self) -> &[Group] {
        match self {
            Self::Permutation { groups, .. } | Self::Multigroup { groups } => groups,
            Self::Groups { groups, .. } | Self::Invariance { groups, .. } => groups,
            _ => &[],
        }
    }

    /// Whether it can be done for several groups one by one. Not if it compares
    /// groups itself or looks for some.
    pub fn is_for_each_group(&self) -> bool {
        self.groups().is_empty() && !matches!(self, Self::Fimix(_) | Self::Pos(_))
    }

    /// The name of the other model that it needs.
    pub fn other(&self) -> Option<&str> {
        if let Self::Compare { with, .. } | Self::Fit { with } = self { Some(with) } else { None }
    }

    /// Whether it is over soon, however many rows there are.
    pub fn is_short(&self) -> bool {
        matches!(self, Self::Importance { .. } | Self::Components { .. } | Self::Blindfold { .. }) || self.is_covariance_based()
    }

    /// Whether it builds on CB-SEM.
    pub fn is_covariance_based(&self) -> bool {
        matches!(self, Self::Groups { .. } | Self::Invariance { .. } | Self::Fit { .. })
    }

    /// Whether it makes sense for models of this kind.
    pub fn fits(&self, kind: Kind) -> bool {
        matches!(self, Self::Components { .. }) || self.is_covariance_based() == (kind == Kind::CbSem)
    }

    /// Whether it can use consistent PLS-SEM, and scores in other units.
    pub fn is_flexible(&self) -> bool {
        matches!(self, Self::Permutation { .. } | Self::Multigroup { .. })
    }

    /// What is out of range in its settings.
    pub fn in_range(&self) -> Result<(), String> {
        let level = |level: f64| if (0.001..=0.5).contains(&level) { Ok(()) } else { Err("The significance level has to be between 0.001 and 0.5.".to_string()) };
        let within = |what: &str, value: u32, from: u32, to: u32| {
            if (from..=to).contains(&value) { Ok(()) } else { Err(format!("{what} has to be between {} and {}.", mimamsa_data::grouped(from as usize), mimamsa_data::grouped(to as usize))) }
        };
        let predict = |p: &Predict| within("The number of folds", p.folds, 2, 1000).and_then(|()| within("The number of repetitions", p.repeats, 1, 100));
        match self {
            Self::Groups { groups, .. } | Self::Invariance { groups, .. } if groups.len() < 2 => Err("Choose two or more groups.".into()),
            Self::Predict(p) | Self::Compare { predict: p, .. } => predict(p),
            Self::Permutation { settings, .. } => within("The number of permutations", settings.samples, 100, 100_000).and_then(|()| level(settings.level)),
            Self::Importance { range: Some([low, high]), .. } if !(low.is_finite() && high.is_finite() && low < high) => Err("The highest possible answer has to be above the lowest one.".into()),
            Self::Fimix(f) => within("The number of segments", f.segments, 2, 10)
                .and_then(|()| within("The number of starts", f.starts, 1, 1000))
                .and_then(|()| within("The most iterations", f.rounds, 10, 100_000))
                .and_then(|()| within("The stop criterion of the segments", f.stop, 5, 14)),
            Self::Pos(p) => within("The number of segments", p.segments, 2, 10).and_then(|()| within("The number of starts", p.starts, 1, 1000)),
            Self::Components { keep: Some(keep) } => within("The number of components", *keep, 1, 1000),
            Self::Blindfold { distance } => within("The omission distance", *distance, 5, 12),
            _ => Ok(()),
        }
    }
}

/// A model that is set up for one of these methods.
pub(crate) struct Method {
    /// Of the model itself, and of the one it is compared with. Both go by `variables`.
    pub plans: Vec<Plan>,
    pub variables: Vec<String>,
}

impl Method {
    pub fn new(model: &Model, other: Option<&Model>) -> Result<Self, String> {
        let plans = [Some(model), other].into_iter().flatten().map(Plan::new).collect::<Result<Vec<_>, _>>()?;
        let mut variables: Vec<String> = Vec::new();
        for name in plans.iter().flat_map(|p| &p.variables) {
            if !variables.contains(name) {
                variables.push(name.clone());
            }
        }
        let plans = plans.iter().map(|p| p.over(&variables)).collect::<Result<_, _>>()?;
        Ok(Self { plans, variables })
    }
}

/// A number to begin chance with. Short enough to be copied by hand.
pub(crate) fn any_seed() -> u64 {
    std::hash::RandomState::new().build_hasher().finish() % 1_000_000_000
}

/// The rows of two groups, among those that the conditions leave.
struct Two {
    /// The rows of both, in their order.
    both: Rows,
    each: [Vec<u32>; 2],
}

impl Two {
    fn new(data: &Data, groups: &[Group; 2], conditions: &[Condition], progress: &Progress) -> Result<Self, String> {
        let [a, b] = apart(data, groups, conditions, progress)?.try_into().map_err(|_| "Two groups are needed.")?;
        let mut both = [a.as_slice(), &b].concat();
        both.sort_unstable();
        Ok(Self { both: Rows::These(Arc::new(both)), each: [a, b] })
    }

    fn sample(&self, which: Option<usize>, data: &Data, variables: &[String], how: &Pls, progress: &Progress) -> Result<Sample, String> {
        let rows = which.map_or_else(|| self.both.clone(), |g| Rows::These(Arc::new(self.each[g].clone())));
        Sample::weighted(data, &rows, variables, how.missing, how.weight.as_deref(), progress)
    }
}

/// The lowest and highest possible answers to the variables of a plan. What is
/// not known about a variable is taken from the answers that were given.
fn ranges(plan: &Plan, source: &Source, sample: &Sample, given: Option<[f64; 2]>, progress: &Progress) -> Result<Vec<[f64; 2]>, String> {
    if let Some(range) = given {
        return Ok(vec![range; plan.variables.len()]);
    }
    let Source::Rows(data) = source else { return Err("A matrix doesn't say which answers are possible. Give the lowest and the highest possible answer.".into()) };
    let places = data.find_all(&plan.variables)?;
    let known = |v: usize| data.variables[v].min.zip(data.variables[v].max);
    if let Some(all) = places.iter().map(|v| known(*v).map(|(low, high)| [low, high])).collect::<Option<Vec<_>>>() {
        return Ok(all);
    }
    let all = Rows::All(data.rows);
    let found = describe_all(data, &places, sample.used().unwrap_or(&all), progress)?;
    let one = |(v, s): (&usize, &mimamsa_data::Summary)| {
        let (low, high) = (data.variables[*v].min.or(s.min), data.variables[*v].max.or(s.max));
        low.zip(high).map(|(low, high)| [low, high]).ok_or_else(|| format!("{} has no answers.", data.variables[*v].name))
    };
    places.iter().zip(&found).map(one).collect()
}

/// The same plan, which also knows the answers of its moderators.
fn seen(plan: &Plan, samples: &[&Sample]) -> Plan {
    let mut plan = plan.clone();
    plan.look_at(samples);
    plan
}

/// Runs a method and reports on it.
pub(crate) fn work_out(about: &About, model: &Model, method: &Method, source: &Source, how: &Calculation, analysis: &Analysis, progress: &Progress) -> Result<Report, String> {
    let (plan, pls) = (&method.plans[0], &how.pls);
    let seed = |given: Option<u64>| given.unwrap_or_else(any_seed);
    let bootstrap = || how.bootstrap.clone().unwrap_or_default();
    if let Analysis::Permutation { groups, .. } | Analysis::Multigroup { groups } = analysis {
        let Source::Rows(data) = source else { return Err(MATRIX.into()) };
        let two = Two::new(data, groups, &how.conditions, progress)?;
        let names = [groups[0].name.clone(), groups[1].name.clone()];
        return match analysis {
            Analysis::Permutation { settings, .. } => {
                let sample = two.sample(None, data, &method.variables, pls, progress)?;
                let used = sample.used().ok_or(MATRIX)?;
                let first: Vec<bool> = (0..sample.cases).map(|i| two.each[0].binary_search(&(used.at(i) as u32)).is_ok()).collect();
                let plan = &seen(plan, &[&sample]);
                let whole = estimate(plan, &sample, pls)?;
                let found = permute(plan, &sample, pls, &first, settings, seed(settings.seed), progress)?;
                Ok(permutation_report(about, model, plan, &sample, pls, &names, settings, &whole, &found))
            }
            _ => {
                let settings = bootstrap();
                let samples = [two.sample(Some(0), data, &method.variables, pls, progress)?, two.sample(Some(1), data, &method.variables, pls, progress)?];
                let both = [&samples[0], &samples[1]];
                let plan = &seen(plan, &both);
                let found = multigroup(plan, both, pls, &settings, seed(settings.seed), progress).map_err(|e| format!("The groups can't be compared. {e}"))?;
                Ok(multigroup_report(about, model, plan, both, pls, &names, &settings, &found))
            }
        };
    }
    if let Analysis::Process(settings) = analysis {
        let Source::Rows(data) = source else { return Err(MATRIX.into()) };
        let (drawn, rows) = (bootstrap(), matching(data, &how.conditions, progress)?);
        let found = process(model, plan, data, &rows, settings, &drawn, seed(drawn.seed), progress)?;
        return Ok(process_report(about, model, plan, settings, &drawn, &found));
    }
    let sample = sampled(&method.variables, source, how, progress)?;
    progress.check()?;
    // Most of these methods only know standardized results of plain PLS-SEM.
    let plain = Pls { consistent: false, units: Units::Standardized, ..pls.clone() };
    let whole = |plan: &Plan| -> Result<Estimate, String> { estimate(plan, &sample, &plain) };
    Ok(match analysis {
        Analysis::Predict(settings) => {
            let found = predict(plan, &sample, &plain, settings, seed(settings.seed), progress)?;
            predict_report(about, model, plan, &sample, &plain, settings, &whole(plan)?, &found)
        }
        Analysis::Compare { with, predict } => {
            let other = method.plans.get(1).ok_or("The other model is missing.")?;
            let found = predict_both([plan, other], &sample, &method.variables, &plain, predict, seed(predict.seed), progress)?;
            versus_report(about, model, with, [plan, other], &sample, &plain, predict, [&whole(plan)?, &whole(other)?], &found)
        }
        Analysis::Importance { target, direct, range } => {
            let at = plan.names.iter().position(|n| n == target).ok_or_else(|| format!("There is no construct called {target} in this model."))?;
            if !plan.is_explained(at) {
                return Err(format!("No path leads to {target}, so nothing is important for it. Choose another target."));
            }
            let ranges = ranges(plan, source, &sample, *range, progress)?;
            ipma_report(about, model, plan, &sample, &plain, at, *direct, &ranges, &ipma(plan, &sample, &plain, &ranges)?)
        }
        Analysis::Fimix(settings) => {
            let seed = seed(settings.seed);
            let found = fimix(plan, &sample, &plain, settings, seed, progress)?;
            fimix_report(about, model, plan, &sample, &plain, settings, seed, &whole(plan)?, &found)
        }
        Analysis::Pos(settings) => {
            let seed = seed(settings.seed);
            let found = pos(plan, &sample, &plain, settings, seed, progress)?;
            pos_report(about, model, plan, &sample, &plain, settings, seed, &found)
        }
        Analysis::Tetrads => {
            let settings: Bootstrap = bootstrap();
            let seed = seed(settings.seed);
            let found = tetrads(plan, &sample, &settings, seed, progress)?;
            tetrads_report(about, model, plan, &sample, &settings, seed, &whole(plan)?, &found)
        }
        Analysis::Components { keep } => {
            let keep = keep.map(|k| k as usize);
            let all = components(&sample.correlations, keep)?;
            let own = |items: &Vec<usize>| {
                let some = Mat::from_fn(items.len(), items.len(), |i, j| sample.correlations[(items[i], items[j])]);
                if items.len() > 1 { components(&some, Some(1)).map(Some) } else { Ok(None) }
            };
            let own = plan.items.iter().map(own).collect::<Result<Vec<_>, _>>()?;
            components_report(about, model, plan, &sample, keep, &all, &own)
        }
        Analysis::Blindfold { distance } => {
            let found = blindfold(plan, &sample, &plain, *distance as usize, progress)?;
            blindfold_report(about, model, plan, &sample, &plain, *distance, &whole(plan)?, &found)
        }
        _ => return Err("There is nothing to work out.".into()),
    })
}
