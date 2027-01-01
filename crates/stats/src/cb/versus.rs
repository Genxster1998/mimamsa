//! Models that are compared by how well they fit: steps of a test for
//! measurement invariance, and two models of the same indicators.

use mimamsa_data::Progress;
use mimamsa_model::{Model, Param};

use super::alike::{Alike, Level};
use super::core::{Ground, begin};
use super::fit::Difference;
use super::layout::Layout;
use super::results::{CbEstimate, CbGroups, estimate_cb, estimate_on};
use super::solve::{Known, Sides, climb};
use super::{CbSem, Means};
use crate::matrix::Mat;
use crate::sample::Sample;

/// A model in several groups that share as much as this level says.
#[derive(Clone, Debug)]
pub struct Step {
    pub level: Level,
    pub layouts: Vec<Layout>,
    pub found: CbGroups,
}

/// Estimates a model in several groups, which share more at each of these
/// levels. Numbers in `except` always differ.
pub fn invariance(model: &Model, samples: &[Sample], how: &CbSem, levels: &[Level], except: &[Param], progress: &Progress) -> Result<Vec<Step>, String> {
    // All steps need the same means, or else they would be about different things.
    let how = CbSem { means: if how.means == Means::None { Means::Indicators } else { how.means }, ..how.clone() };
    let mut ground = None;
    let mut steps = Vec::with_capacity(levels.len());
    for &level in levels {
        let of = |e: String| format!("{}: {e}", level.name());
        let layouts = Layout::alike(model, &how, samples.len(), &Alike { level, except: except.to_vec(), ..Alike::default() })?;
        if ground.is_none() {
            ground = Some(Ground::new(&layouts, samples, how.estimator, progress)?);
        }
        if let Some(ground) = &ground {
            let found = estimate_on(ground, &layouts, samples, &how, progress).map_err(of)?;
            steps.push(Step { level, layouts, found });
        }
    }
    Ok(steps)
}

/// What two models have to do with each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// The first or the second is a special case of the other one.
    Within(usize),
    /// They always fit equally well, whatever the answers are.
    Same,
    /// Neither is a special case of the other.
    Apart,
}

#[derive(Clone, Debug)]
pub struct Rivals {
    pub each: [CbEstimate; 2],
    pub relation: Relation,
    /// How much worse the special case fits, if one of them is.
    pub test: Option<Difference>,
}

/// Estimates two models of the same indicators, and tests which is better.
pub fn compare_cb(layouts: [&Layout; 2], samples: [&Sample; 2], how: &CbSem, progress: &Progress) -> Result<Rivals, String> {
    let sorted = |l: &Layout| {
        let mut all = l.variables.clone();
        all.sort_unstable();
        all
    };
    if sorted(layouts[0]) != sorted(layouts[1]) {
        let only = |a: usize, b: usize| layouts[a].variables.iter().find(|v| !layouts[b].variables.contains(v));
        let odd = only(0, 1).or_else(|| only(1, 0)).cloned().unwrap_or_default();
        return Err(format!("Only models of the same indicators can be compared by how well they fit. {odd} is in one of them only."));
    }
    let each = [estimate_cb(layouts[0], samples[0], how, progress)?, estimate_cb(layouts[1], samples[1], how, progress)?];
    let freedom = [0, 1].map(|i| each[i].fit[0].freedom);
    let holds = |general: usize| reproduces(layouts[general], layouts[1 - general], &each[1 - general], how);
    let relation = if freedom[0] == freedom[1] {
        if holds(0) && holds(1) { Relation::Same } else { Relation::Apart }
    } else {
        let special = usize::from(freedom[1] > freedom[0]);
        if holds(1 - special) { Relation::Within(special) } else { Relation::Apart }
    };
    let test = if let Relation::Within(special) = relation { each[1 - special].fit.against(&each[special].fit) } else { None };
    Ok(Rivals { each, relation, test })
}

/// Whether a model can be just as another one is: it then fits perfectly to
/// what that one implies (Bentler and Satorra 2010).
fn reproduces(general: &Layout, special: &Layout, e: &CbEstimate, how: &CbSem) -> bool {
    let at: Vec<usize> = general.variables.iter().filter_map(|v| special.variables.iter().position(|w| w == v)).collect();
    let implied = Mat::from_fn(at.len(), at.len(), |i, j| e.implied[(at[i], at[j])]);
    let means = at.iter().map(|i| if special.means { e.implied_means[*i] } else { e.observed_means[*i] }).collect();
    let Some(known) = Known::new(e.cases as f64, implied, means) else { return false };
    let sides = Sides { layouts: std::slice::from_ref(general), knowns: std::slice::from_ref(&known) };
    [false, true].into_iter().any(|again| climb(&sides, &begin(&sides, how.start, again), how.iterations, how.stop.max(7)).is_ok_and(|found| found.at.off.abs() < 1e-6))
}
