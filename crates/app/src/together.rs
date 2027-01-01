//! CB-SEM with more than one group or model at a time: several groups in one
//! model, the steps of measurement invariance, and two models of the same data.

use std::sync::Arc;

use mimamsa_data::{Condition, Data, Group, Progress, Rows, count, matching};
use mimamsa_model::Model;
use mimamsa_report::{About, Report, cb_groups_report, fit_report, invariance_report};
use mimamsa_stats::{Alike, CbSem, Layout, Level, Sample, compare_cb, estimate_cb_groups, invariance};

use crate::analysis::Analysis;
use crate::project::{Calculation, MATRIX};
use crate::results::{Source, sampled_cb};

/// A model that is set up for one of these methods.
pub(crate) struct Together {
    /// Of each group, or of the model itself and the one it is compared with.
    layouts: Vec<Layout>,
    other: Option<Model>,
}

impl Together {
    pub fn new(model: &Model, other: Option<&Model>, cb: &CbSem, analysis: &Analysis) -> Result<Self, String> {
        let layouts = match analysis {
            Analysis::Groups { groups, alike } => Layout::alike(model, cb, groups.len(), alike)?,
            Analysis::Invariance { groups, strict, except } => {
                // The last step has all the numbers that one of them has.
                let level = steps(*strict).last().copied().unwrap_or_default();
                Layout::alike(model, cb, groups.len(), &Alike { level, except: except.clone(), ..Alike::default() })?
            }
            _ => [Some(model), other].into_iter().flatten().map(|m| Layout::new(m, cb)).collect::<Result<_, _>>()?,
        };
        Ok(Self { layouts, other: other.cloned() })
    }

    pub fn variables(&self) -> &[String] {
        &self.layouts[0].variables
    }
}

/// What is made equal one after the other.
pub(crate) fn steps(strict: bool) -> &'static [Level] {
    if strict { &Level::STRICT } else { &Level::BASIC }
}

/// The rows of some groups, among those that the conditions leave. Nobody is
/// in two of them.
pub(crate) fn apart(data: &Data, groups: &[Group], conditions: &[Condition], progress: &Progress) -> Result<Vec<Vec<u32>>, String> {
    let rows = |group: &Group| -> Result<Vec<u32>, String> {
        let all: Vec<Condition> = conditions.iter().chain(&group.conditions).cloned().collect();
        let rows = matching(data, &all, progress)?;
        if rows.is_empty() { Err(format!("No row is in {}.", group.name)) } else { Ok((0..rows.len()).map(|i| rows.at(i) as u32).collect()) }
    };
    let each = groups.iter().map(rows).collect::<Result<Vec<_>, _>>()?;
    let mut owner = vec![usize::MAX; data.rows];
    for (g, rows) in each.iter().enumerate() {
        let taken: Vec<usize> = rows.iter().map(|row| owner[*row as usize]).filter(|other| *other < g).collect();
        if let Some(other) = taken.first() {
            let both = taken.iter().filter(|t| *t == other).count();
            return Err(format!("{} in both {} and {}. Choose groups that don't overlap.", count(both, "row is", "rows are"), groups[*other].name, groups[g].name));
        }
        rows.iter().for_each(|row| owner[*row as usize] = g);
    }
    Ok(each)
}

/// The answers of each group. Products of indicators are made from all of them
/// together, so that they mean the same in each.
fn samples(layout: &Layout, source: &Source, groups: &[Group], how: &Calculation, cb: &CbSem, progress: &Progress) -> Result<Vec<Sample>, String> {
    let Source::Rows(data) = source else { return Err(MATRIX.into()) };
    let rows: Vec<Rows> = apart(data, groups, &how.conditions, progress)?.into_iter().map(|rows| Rows::These(Arc::new(rows))).collect();
    let data = layout.data(data, &rows, cb.missing, progress)?;
    groups.iter().zip(&rows).map(|(group, rows)| Sample::new(&data, rows, &layout.variables, cb.missing, progress).map_err(|e| format!("{}: {e}", group.name))).collect()
}

/// Runs a method and reports on it.
pub(crate) fn work_out(about: &About, model: &Model, together: &Together, source: &Source, how: &Calculation, analysis: &Analysis, progress: &Progress) -> Result<Report, String> {
    let cb = how.cbsem.clone().unwrap_or_default();
    let layouts = &together.layouts;
    let samples = |groups: &[Group]| samples(&layouts[0], source, groups, how, &cb, progress);
    let names = |groups: &[Group]| groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
    Ok(match analysis {
        Analysis::Groups { groups, alike } => {
            let samples = samples(groups)?;
            let mut layouts = layouts.clone();
            layouts.iter_mut().for_each(|l| l.look_at(&samples.iter().collect::<Vec<_>>()));
            let layouts = &layouts;
            let found = estimate_cb_groups(layouts, &samples, &cb, progress)?;
            // Whether the paths differ at all, before one looks at each of them.
            let equal = if alike.paths || cb.measurement_only || model.paths.is_empty() {
                None
            } else {
                let special = Layout::alike(model, &cb, groups.len(), &Alike { paths: true, ..alike.clone() })?;
                let equal = estimate_cb_groups(&special, &samples, &cb, progress).ok();
                progress.check()?;
                equal.and_then(|e| found.fit.against(&e.fit))
            };
            cb_groups_report(about, model, layouts, &samples, &cb, alike, &names(groups), &found, equal.as_ref())
        }
        Analysis::Invariance { groups, strict, except } => {
            let samples = samples(groups)?;
            let found = invariance(model, &samples, &cb, steps(*strict), except, progress)?;
            invariance_report(about, model, &samples, &cb, except, &names(groups), &found)
        }
        Analysis::Fit { with } => {
            let (Some(other), [a, b]) = (&together.other, layouts.as_slice()) else { return Err("The other model is missing.".into()) };
            let samples = [sampled_cb(a, source, how, progress)?, sampled_cb(b, source, how, progress)?];
            let found = compare_cb([a, b], [&samples[0], &samples[1]], &cb, progress)?;
            fit_report(about, [model, other], with, [a, b], &samples[0], &cb, &found)
        }
        _ => return Err("There is nothing to work out.".into()),
    })
}
