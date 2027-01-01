//! Importance and performance (IPMA): which constructs matter most for a
//! target, and how well they do on a scale from 0 to 100.

use crate::matrix::Mat;
use crate::plan::Plan;
use crate::pls::{Estimate, Known, Pls, Units, check, solve};
use crate::sample::Sample;

#[derive(Clone, Debug, Default)]
pub struct Ipma {
    /// The model with answers on a scale from 0 to 100.
    pub estimate: Estimate,
    /// The mean score of each construct.
    pub performance: Vec<f64>,
    /// From each node to each construct: by how many points the second one
    /// rises if the first one does by 1.
    pub importance: Mat,
    /// The mean of each variable.
    pub items: Vec<f64>,
    /// How much each of a construct's indicators counts. They add up to 1.
    pub weights: Vec<Vec<f64>>,
}

/// `ranges` are the lowest and the highest possible answer to each variable of
/// the plan.
pub fn ipma(plan: &Plan, sample: &Sample, how: &Pls, ranges: &[[f64; 2]]) -> Result<Ipma, String> {
    check(plan, sample)?;
    if !sample.has_means() {
        return Err("Performance is about average answers, and this matrix comes without means.".into());
    }
    if let Some(at) = ranges.iter().position(|[low, high]| !(high > low)) {
        return Err(format!("The highest answer to {} has to be above the lowest one.", plan.variables[at]));
    }
    let scaled = |v: usize, x: f64| (x - ranges[v][0]) / (ranges[v][1] - ranges[v][0]) * 100.0;
    let items: Vec<f64> = (0..ranges.len()).map(|v| scaled(v, sample.means[v])).collect();
    let deviations: Vec<f64> = (0..ranges.len()).map(|v| sample.deviations[v] / (ranges[v][1] - ranges[v][0]) * 100.0).collect();
    let (means, ones) = (vec![0.0; items.len()], vec![1.0; items.len()]);
    let known = Known { cases: sample.cases as f64, correlations: &sample.correlations, means: &means, deviations: &ones, own_means: &items, own_deviations: &deviations };
    let estimate = solve(plan, &Pls { units: Units::Unstandardized, ..how.clone() }, &known, &|lines| sample.second(plan, lines), true)?;
    let weights = plan.items.iter().zip(&estimate.weights).map(|(items, weights)| {
        let raw: Vec<f64> = items.iter().zip(weights).map(|(v, w)| w / deviations[*v]).collect();
        let sum: f64 = raw.iter().sum();
        raw.into_iter().map(|w| w / sum).collect()
    });
    Ok(Ipma { performance: estimate.means.clone(), importance: estimate.total.clone(), weights: weights.collect(), items, estimate })
}
