//! How much results would change with other people from the same population:
//! the model is estimated again and again with rows drawn from the sample.

use mimamsa_data::Progress;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{Random, normal, normal_quantile, t_both, t_quantile};
use crate::fit::{compare, implied, observed};
use crate::matrix::{Mat, power};
use crate::plan::Plan;
use crate::pls::{Estimate, Known, Pls, Scheme, solve};
use crate::sample::{Drawn, Sample, Spare, Stored};

/// How confidence intervals are found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Interval {
    /// Between which values the middle of all samples is. The usual choice.
    #[default]
    Percentile,
    /// From how far each sample is off, in standard errors of its own. Takes about 50 times as long.
    Studentized,
    /// Percentiles that are corrected for bias and skewness (BCa). Takes somewhat longer.
    BiasCorrected,
}

impl Interval {
    pub const ALL: [Self; 3] = [Self::Percentile, Self::Studentized, Self::BiasCorrected];

    pub fn name(self) -> &'static str {
        match self {
            Self::Percentile => "Percentile",
            Self::Studentized => "Studentized",
            Self::BiasCorrected => "Bias-corrected and accelerated (BCa)",
        }
    }
}

/// How samples are drawn and judged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Bootstrap {
    /// How many samples are drawn. 10,000 for final results, fewer for a first look.
    #[schemars(range(min = 100, max = 100000))]
    pub samples: u32,
    /// The same seed draws the same samples. Left out, a new one is chosen and noted in the results.
    pub seed: Option<u64>,
    /// Also tests the quality criteria and the model fit, not just paths, effects, loadings and weights. Takes longer.
    pub complete: bool,
    /// How confidence intervals are found.
    pub interval: Interval,
    /// Tests in one direction only. For when theory says whether an effect is positive or negative.
    pub one_tailed: bool,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for Bootstrap {
    fn default() -> Self {
        Self { samples: 10_000, seed: None, complete: false, interval: Interval::Percentile, one_tailed: false, level: 0.05 }
    }
}

/// The results of one sample: all numbers, those of the fit, and how sure the
/// numbers are if that was asked for.
type One = (Vec<f32>, Vec<f64>, Vec<f32>);

/// A model that can be estimated again from some of the rows.
pub(crate) trait Again: Sync {
    /// Memory that one sample after another can use.
    type Spare;

    fn spare(&self) -> Self::Spare;

    /// Estimates it from a sample that has each row this often: all numbers
    /// that are tested and, if `fit` is wanted, how well a model that is right
    /// would fit. `None` if it can't be estimated.
    fn again(&self, counts: &[u8], spare: &mut Self::Spare, fit: bool) -> Option<(Vec<f32>, Vec<f64>)>;
}

/// A kind of result that is tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// In the order of `Plan::before`, construct after construct.
    Paths,
    /// From each node to each construct, row after row.
    Total,
    Indirect,
    /// Along `Plan::chains`.
    Specific,
    /// Three for each of `Plan::moderated`, or what `CbEstimate::slopes` has.
    Slopes,
    Loadings,
    Weights,
    /// For each construct.
    R2,
    R2Adjusted,
    Alpha,
    RhoA,
    RhoC,
    Ave,
    F2,
    Vif,
    ItemVif,
    /// Between each construct and those before it in the model.
    Htmt,
    Congruence,
    Correlations,
    /// Of CB-SEM: all of `Layout::numbers`, as they are and standardized.
    Numbers,
    Standardized,
    /// Of CB-SEM: the effects from above, standardized.
    TotalStandardized,
    IndirectStandardized,
    SpecificStandardized,
    SlopesStandardized,
    /// Indirect effects for some values of moderators, and how much they
    /// change with these: of `Plan::conditional` and `Plan::indices`, or of PROCESS.
    Conditional,
    Index,
}

/// What the samples say about one result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tested {
    /// From the whole sample.
    pub original: f64,
    /// Over all bootstrap samples.
    pub mean: f64,
    pub deviation: f64,
    pub t: f64,
    pub p: f64,
    /// The confidence interval, found as the settings say.
    pub interval: [f64; 2],
    /// Percentiles that are corrected for bias.
    pub corrected: [f64; 2],
    /// How many samples gave a result in each of as many equal steps.
    pub bins: Vec<u32>,
    /// Where the first of them starts, and where the last ends.
    pub range: [f64; 2],
}

/// The fit that samples would have if the model were right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Exact {
    pub original: f64,
    pub mean: f64,
    /// 95% and 99% of them are below.
    pub bounds: [f64; 2],
    /// How many of them fit as badly as the sample does.
    pub p: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Bootstrapped {
    pub parts: Vec<(Part, Vec<Tested>)>,
    /// SRMR, d_ULS and d_G of the saturated and of the estimated model.
    pub fit: Option<[[Exact; 3]; 2]>,
    /// The chi² of a CB-SEM model.
    pub chi2: Option<Exact>,
    pub samples: u32,
    /// Samples in which the model couldn't be estimated.
    pub failed: u32,
    pub seed: u64,
    /// The numbers of each sample that could be, if they were to be kept: all
    /// parts, one after the other.
    pub(crate) draws: Vec<Vec<f32>>,
}

impl Bootstrapped {
    pub fn part(&self, part: Part) -> Option<&[Tested]> {
        self.parts.iter().find(|(p, _)| *p == part).map(|(_, t)| t.as_slice())
    }
}

const BINS: usize = 50;
/// For BCa, rows are left out in this many groups at most.
const GROUPS: usize = 1000;
/// How many samples are drawn from each sample to know its standard errors.
const INNER: u64 = 50;

/// All results that are tested, one after the other.
pub(crate) fn collect(plan: &Plan, e: &Estimate, complete: bool) -> Vec<(Part, Vec<f64>)> {
    let table = |m: &Mat| (0..m.rows).flat_map(|i| m.row(i).to_vec()).collect::<Vec<_>>();
    let pairs = |m: &Mat| (0..m.rows).flat_map(|i| m.row(i)[..i].to_vec()).collect::<Vec<_>>();
    let mut all = vec![
        (Part::Paths, e.paths.concat()),
        (Part::Total, table(&e.total)),
        (Part::Indirect, table(&e.indirect)),
        (Part::Specific, e.specific.clone()),
        (Part::Slopes, e.slopes.concat()),
        (Part::Conditional, e.conditional.concat()),
        (Part::Index, e.indices.clone()),
        (Part::Loadings, e.loadings.concat()),
        (Part::Weights, e.weights.concat()),
    ];
    if complete {
        let explained = |values: &[f64]| (0..plan.constructs()).filter(|c| plan.is_explained(*c)).map(|c| values[c]).collect();
        all.extend([
            (Part::R2, explained(&e.r2)),
            (Part::R2Adjusted, explained(&e.r2_adjusted)),
            (Part::Alpha, e.alpha.clone()),
            (Part::RhoA, e.rho_a.clone()),
            (Part::RhoC, e.rho_c.clone()),
            (Part::Ave, e.ave.clone()),
            (Part::F2, e.f2.concat()),
            (Part::Vif, e.vif.concat()),
            (Part::ItemVif, e.item_vif.concat()),
            (Part::Htmt, pairs(&e.htmt)),
            (Part::Congruence, pairs(&e.congruence)),
            (Part::Correlations, pairs(&e.correlations)),
        ]);
    }
    all
}

pub(crate) struct Run<'a> {
    pub plan: &'a Plan,
    pub how: &'a Pls,
    pub sample: &'a Sample,
    pub stored: Stored,
    pub complete: bool,
    /// For the saturated and the estimated model: what turns the answers into
    /// ones that the model fits, and how well it fits the real ones.
    pub turns: Vec<Mat>,
}

impl Run<'_> {
    pub fn known<'a>(&'a self, drawn: &'a Drawn, correlations: &'a Mat) -> Known<'a> {
        Known { cases: self.stored.rows as f64, correlations, means: &drawn.means, deviations: &drawn.deviations, own_means: &self.sample.means, own_deviations: &self.sample.deviations }
    }
}

impl Again for Run<'_> {
    type Spare = Spare;

    fn spare(&self) -> Spare {
        self.stored.spare(self.plan.nodes())
    }

    fn again(&self, counts: &[u8], spare: &mut Spare, fit: bool) -> Option<(Vec<f32>, Vec<f64>)> {
        let drawn = self.stored.draw(counts, spare)?;
        let again = std::cell::RefCell::new(spare);
        let second = |lines: &[_]| self.stored.second(counts, self.plan, lines, &mut again.borrow_mut());
        let found = solve(self.plan, self.how, &self.known(&drawn, &drawn.correlations), &second, self.complete).ok()?;
        let numbers: Vec<f32> = collect(self.plan, &found, self.complete).into_iter().flat_map(|(_, v)| v).map(|v| v as f32).collect();
        // The same sample of answers that the model does fit (Bollen and Stine).
        let mut fits = vec![f64::NAN; self.turns.len() * 3];
        if fit {
            let plain = self.plan.plain();
            for (i, turn) in self.turns.iter().enumerate() {
                let Some(r) = turn.turned().times(&drawn.covariances).times(turn).correlations() else { continue };
                let Ok(e) = solve(&plain, self.how, &self.known(&drawn, &r), &|_| unreachable!("nothing is needed row by row"), false) else { continue };
                let s = observed(&plain, &r);
                if let Some(implied) = implied(&plain, &e, &s, i == 0) {
                    fits[i * 3..][..3].copy_from_slice(&compare(&s, &implied, 0.0, true).numbers());
                }
            }
        }
        Some((numbers, fits))
    }
}

/// Draws samples and estimates the model from each.
pub fn bootstrap(plan: &Plan, sample: &Sample, how: &Pls, settings: &Bootstrap, seed: u64, estimate: &Estimate, progress: &Progress) -> Result<Bootstrapped, String> {
    drawn(plan, sample, how, settings, seed, estimate, false, progress)
}

/// The same, and maybe keeps what each sample gave.
#[allow(clippy::too_many_arguments)]
pub(crate) fn drawn(plan: &Plan, sample: &Sample, how: &Pls, settings: &Bootstrap, seed: u64, estimate: &Estimate, keep: bool, progress: &Progress) -> Result<Bootstrapped, String> {
    let original = collect(plan, estimate, settings.complete);
    can_draw(sample, settings, &original)?;
    let mut run = Run { plan, how, sample, stored: sample.stored(), complete: settings.complete, turns: Vec::new() };
    let mut exact = Vec::new();
    // An indicator that two constructs have can't be told apart from itself.
    // GSCA has a fit of its own.
    if settings.complete && how.scheme != Scheme::Gsca && plan.items.iter().map(Vec::len).sum::<usize>() == plan.variables.len() {
        let s = observed(plan, &sample.correlations);
        let places = plan.items.concat();
        let turn = |sigma: &Mat| {
            let turn = power(&s, -0.5)?.times(&power(sigma, 0.5)?);
            // Back in the order of the variables.
            let at = |v: usize| places.iter().position(|p| *p == v).unwrap_or(v);
            Some(Mat::from_fn(turn.rows, turn.columns, |i, j| turn[(at(i), at(j))]))
        };
        let models: Option<Vec<Mat>> = [true, false].into_iter().map(|saturated| implied(plan, estimate, &s, saturated)).collect();
        if let Some(models) = models
            && let Some(turns) = models.iter().map(turn).collect::<Option<Vec<_>>>()
        {
            run.turns = turns;
            exact = models.iter().flat_map(|m| compare(&s, m, 0.0, true).numbers()).collect();
        }
    }
    let (mut out, exact) = repeat(&run, sample.cases, &original, &exact, settings, seed, progress)?;
    if !keep {
        out.draws = Vec::new();
    }
    if let Ok(all) = <[Exact; 6]>::try_from(exact) {
        let [a, b, c, d, e, f] = all;
        out.fit = Some([[a, b, c], [d, e, f]]);
    }
    Ok(out)
}

/// Whether samples can be drawn, and their results be kept.
pub(crate) fn can_draw(sample: &Sample, settings: &Bootstrap, original: &[(Part, Vec<f64>)]) -> Result<(), String> {
    if !sample.has_rows() {
        return Err("Bootstrapping draws rows of answers, and this data is a matrix.".into());
    }
    let width: usize = original.iter().map(|(_, v)| v.len()).sum();
    if width * settings.samples.clamp(100, 100_000) as usize > 2_000_000_000 {
        return Err("This model has too many results to keep for so many samples. Choose fewer samples, or only the most important results.".into());
    }
    Ok(())
}

/// Estimates a model from one sample after another, and says how far the
/// results differ. `exact` is the fit of the original, if that is tested too.
pub(crate) fn repeat<A: Again>(run: &A, rows: usize, original: &[(Part, Vec<f64>)], exact: &[f64], settings: &Bootstrap, seed: u64, progress: &Progress) -> Result<(Bootstrapped, Vec<Exact>), String> {
    let samples = settings.samples.clamp(100, 100_000);
    let studentized = settings.interval == Interval::Studentized;
    let groups = if settings.interval == Interval::BiasCorrected { rows.min(GROUPS) } else { 0 };
    progress.begin(u64::from(samples) * if studentized { INNER + 1 } else { 1 } + groups as u64);

    let draw = |(spare, counts): &mut (A::Spare, Vec<u8>), number: u32| -> Result<Option<One>, String> {
        progress.check()?;
        Random::new(seed, u64::from(number)).draw(rows, counts);
        let done = run.again(counts, spare, !exact.is_empty());
        progress.add(1);
        let Some((numbers, fits)) = done else { return Ok(None) };
        let mut errors = Vec::new();
        if studentized {
            // Samples from this sample say how sure it is of its own results.
            let list: Vec<u32> = counts.iter().enumerate().flat_map(|(row, n)| std::iter::repeat_n(row as u32, usize::from(*n))).collect();
            let (mut inner, mut sums) = (Vec::new(), vec![(0.0f64, 0.0f64, 0.0f64); numbers.len()]);
            for i in 0..INNER {
                progress.check()?;
                Random::new(seed ^ 0x5bd1_e995, u64::from(number) * INNER + i).draw(list.len(), &mut inner);
                counts.fill(0);
                inner.iter().zip(&list).for_each(|(n, row)| counts[*row as usize] = counts[*row as usize].saturating_add(*n));
                if let Some((again, _)) = run.again(counts, spare, false) {
                    for ((n, sum, square), (v, first)) in sums.iter_mut().zip(again.iter().zip(&numbers)) {
                        let off = f64::from(v - first);
                        if off.is_finite() {
                            (*n, *sum, *square) = (*n + 1.0, *sum + off, *square + off * off);
                        }
                    }
                }
                progress.add(1);
            }
            errors = sums.iter().map(|(n, sum, square)| ((square - sum * sum / n) / (n - 1.0)).sqrt() as f32).collect();
        }
        Ok(Some((numbers, fits, errors)))
    };
    let fresh = || (run.spare(), Vec::new());
    let all: Vec<_> = (0..samples).into_par_iter().map_init(fresh, draw).collect::<Result<_, String>>()?;
    let without = |(spare, counts): &mut (A::Spare, Vec<u8>), group: usize| -> Result<Option<Vec<f32>>, String> {
        progress.check()?;
        counts.clear();
        counts.resize(rows, 1);
        counts[group * rows / groups..(group + 1) * rows / groups].fill(0);
        let done = run.again(counts, spare, false).map(|(numbers, _)| numbers);
        progress.add(1);
        Ok(done)
    };
    let jackknife: Vec<_> = (0..groups).into_par_iter().map_init(fresh, without).collect::<Result<_, String>>()?;

    let good: Vec<&One> = all.iter().flatten().collect();
    if good.len() < 20 {
        return Err("The model could hardly ever be estimated from parts of the data. There may be too few rows for it.".into());
    }
    let judge = |(at, original): (usize, f64)| {
        let values: Vec<f64> = good.iter().map(|g| f64::from(g.0[at])).collect();
        let errors: Vec<f64> = good.iter().filter(|g| !g.2.is_empty()).map(|g| f64::from(g.2[at])).collect();
        let left: Vec<f64> = jackknife.iter().flatten().map(|j| f64::from(j[at])).collect();
        judge(original, &values, &errors, &left, settings)
    };
    let flat: Vec<(usize, f64)> = original.iter().flat_map(|(_, v)| v.iter().copied()).enumerate().collect();
    let mut tested = flat.into_par_iter().map(judge).collect::<Vec<_>>().into_iter();
    let parts = original.iter().map(|(part, v)| (*part, tested.by_ref().take(v.len()).collect())).collect();
    let of = |(i, original): (usize, &f64)| {
        let mut values: Vec<f64> = good.iter().map(|g| g.1[i]).filter(|v| v.is_finite()).collect();
        values.sort_unstable_by(f64::total_cmp);
        let n = values.len() as f64;
        Exact { original: *original, mean: values.iter().sum::<f64>() / n, bounds: [quantile(&values, 0.95), quantile(&values, 0.99)], p: values.iter().filter(|v| *v >= original).count() as f64 / n }
    };
    let exact = exact.iter().enumerate().map(of).collect();
    let failed = samples - good.len() as u32;
    let draws = all.into_iter().flatten().map(|one| one.0).collect();
    Ok((Bootstrapped { parts, fit: None, chi2: None, samples, failed, seed, draws }, exact))
}

/// The value that this part of the sorted ones are below, between two of them
/// if need be, as in R.
pub(crate) fn quantile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() || p.is_nan() {
        return f64::NAN;
    }
    let at = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let (low, high) = (sorted[at.floor() as usize], sorted[at.ceil() as usize]);
    low + (high - low) * at.fract()
}

pub(crate) fn judge(original: f64, values: &[f64], errors: &[f64], left: &[f64], settings: &Bootstrap) -> Tested {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    let nothing = [f64::NAN; 2];
    if !original.is_finite() || sorted.len() < 20 {
        return Tested { original, mean: f64::NAN, deviation: f64::NAN, t: f64::NAN, p: f64::NAN, interval: nothing, corrected: nothing, ..Tested::default() };
    }
    sorted.sort_unstable_by(f64::total_cmp);
    let n = sorted.len() as f64;
    let mean = sorted.iter().sum::<f64>() / n;
    let deviation = (sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    let (low, high) = (sorted[0], sorted[sorted.len() - 1]);
    // What is the same in every sample, such as the loading of an only
    // indicator, can't be tested. Single precision leaves a little noise.
    if high - low <= 1e-5 * original.abs().max(1e-3) {
        return Tested { original, mean: original, deviation: 0.0, t: f64::NAN, p: f64::NAN, interval: [original; 2], corrected: [original; 2], ..Tested::default() };
    }
    let t = (original / deviation).abs();
    let p = t_both(t, n - 1.0) * if settings.one_tailed { 0.5 } else { 1.0 };
    let ends = if settings.one_tailed { [settings.level, 1.0 - settings.level] } else { [settings.level / 2.0, 1.0 - settings.level / 2.0] };
    // How far the middle of the samples is from the original.
    let below = (sorted.partition_point(|v| *v < original) as f64 + sorted.partition_point(|v| *v <= original) as f64) / 2.0;
    let off = normal_quantile((below / n).clamp(0.5 / n, 1.0 - 0.5 / n));
    let corrected = |acceleration: f64| {
        ends.map(|end| {
            let z = off + normal_quantile(end);
            quantile(&sorted, normal(off + z / (1.0 - acceleration * z)))
        })
    };
    let interval = match settings.interval {
        Interval::Percentile => ends.map(|end| quantile(&sorted, end)),
        Interval::BiasCorrected => {
            let left: Vec<f64> = left.iter().copied().filter(|v| v.is_finite()).collect();
            let middle = left.iter().sum::<f64>() / left.len() as f64;
            let sum = |power: i32| left.iter().map(|v| (middle - v).powi(power)).sum::<f64>();
            let acceleration = sum(3) / (6.0 * sum(2).powf(1.5));
            corrected(if acceleration.is_finite() { acceleration } else { 0.0 })
        }
        Interval::Studentized => {
            let far = values.iter().zip(errors).map(|(v, e)| (v - original) / e);
            let mut far: Vec<f64> = far.filter(|v| v.is_finite()).collect();
            far.sort_unstable_by(f64::total_cmp);
            if far.len() < 20 {
                ends.map(|end| original + t_quantile(end, n - 1.0) * deviation)
            } else {
                [original - quantile(&far, ends[1]) * deviation, original - quantile(&far, ends[0]) * deviation]
            }
        }
    };
    let mut bins = vec![0u32; BINS];
    for v in &sorted {
        bins[(((v - low) / (high - low) * BINS as f64) as usize).min(BINS - 1)] += 1;
    }
    Tested { original, mean, deviation, t, p, interval, corrected: corrected(0.0), bins, range: [low, high] }
}
