//! Differences between two groups of people: whether they could be chance
//! (permutation and multigroup analysis), and whether the constructs mean the
//! same in both (MICOM).

use mimamsa_data::Progress;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::bootstrap::{Bootstrap, Bootstrapped, Part, Run, collect, drawn, quantile};
use crate::chance::{Random, t_both};
use crate::matrix::Mat;
use crate::plan::Plan;
use crate::pls::{Estimate, Pls, estimate, solve};
use crate::sample::{Drawn, Sample, Spare};

/// How groups are compared by putting people into them at random.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Permutation {
    /// How often people are put into the groups at random. 1,000 for a first look, 5,000 for final results.
    #[schemars(range(min = 100, max = 100000))]
    pub samples: u32,
    /// The same seed makes the same groups. Left out, a new one is chosen and noted in the results.
    pub seed: Option<u64>,
    /// Also compares the quality criteria, not just paths, effects, loadings and weights.
    pub complete: bool,
    /// Tests in one direction only. For when theory says which group has the stronger effects.
    pub one_tailed: bool,
    /// The significance level, such as 0.05.
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for Permutation {
    fn default() -> Self {
        Self { samples: 1000, seed: None, complete: false, one_tailed: false, level: 0.05 }
    }
}

/// A result in two groups, and how different it is in groups that are made at random.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Compared {
    pub a: f64,
    pub b: f64,
    pub difference: f64,
    /// Of the differences between random groups.
    pub mean: f64,
    /// Between which values most of them are, as the level says.
    pub bounds: [f64; 2],
    pub p: f64,
}

/// Whether a construct means the same in both groups (MICOM).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Invariance {
    /// Of the scores that the weights of the two groups give. 1 is best.
    pub correlation: f64,
    pub correlation_mean: f64,
    /// 5% of random groups (or what the level says) have a lower one.
    pub low: f64,
    pub correlation_p: f64,
    /// Differences of the scores' means, and of the logarithms of their
    /// variances. `a` and `b` are those of the groups.
    pub mean: Compared,
    pub variance: Compared,
}

#[derive(Clone, Debug, Default)]
pub struct Permuted {
    pub parts: Vec<(Part, Vec<Compared>)>,
    /// For each construct.
    pub invariance: Vec<Invariance>,
    /// How many rows each group has.
    pub rows: [usize; 2],
    pub samples: u32,
    pub failed: u32,
    pub seed: u64,
}

impl Permuted {
    pub fn part(&self, part: Part) -> Option<&[Compared]> {
        self.parts.iter().find(|(p, _)| *p == part).map(|(_, c)| c.as_slice())
    }
}

/// The results of both groups, for real or random ones.
struct Both {
    a: Vec<(Part, Vec<f64>)>,
    b: Vec<(Part, Vec<f64>)>,
    /// For each construct: the correlation of the scores, and the means and
    /// variances in both groups.
    micom: Vec<[f64; 5]>,
}

struct Groups<'a> {
    run: Run<'a>,
    /// The weights from both groups together.
    pooled: Vec<Vec<f64>>,
}

impl Groups<'_> {
    fn one(&self, counts: &[u8], spare: &mut Spare) -> Result<(Drawn, Estimate), String> {
        let drawn = self.run.stored.draw(counts, spare).ok_or("an indicator has the same answer in all rows.")?;
        let again = std::cell::RefCell::new(spare);
        let second = |lines: &[_]| self.run.stored.second(counts, self.run.plan, lines, &mut again.borrow_mut());
        let cases = counts.iter().map(|c| f64::from(*c)).sum();
        let known = crate::pls::Known { cases, ..self.run.known(&drawn, &drawn.correlations) };
        let found = solve(self.run.plan, self.run.how, &known, &second, self.run.complete)?;
        Ok((drawn, found))
    }

    /// Estimates the model in both groups. `which` has the rows of the first one.
    fn both(&self, which: &[u8], spare: &mut Spare) -> Result<Both, String> {
        let others: Vec<u8> = which.iter().map(|w| 1 - w).collect();
        let (of_a, a) = self.one(which, spare).map_err(|e| format!("The model can't be estimated in the first group: {e}"))?;
        let (of_b, b) = self.one(&others, spare).map_err(|e| format!("The model can't be estimated in the second group: {e}"))?;
        let r = &self.run.sample.correlations;
        let product = |items: &[usize], x: &[f64], m: &Mat, y: &[f64]| -> f64 { items.iter().zip(x).map(|(i, x)| x * items.iter().zip(y).map(|(j, y)| m[(*i, *j)] * y).sum::<f64>()).sum() };
        let micom = |c: usize| {
            let items = &self.run.plan.items[c];
            // The scores of everyone, with the weights of either group.
            let (wa, wb, w) = (&a.weights[c], &b.weights[c], &self.pooled[c]);
            let correlation = product(items, wa, r, wb) / (product(items, wa, r, wa) * product(items, wb, r, wb)).sqrt();
            let mean = |d: &Drawn| items.iter().zip(w).map(|(i, w)| w * d.means[*i]).sum::<f64>();
            [correlation, mean(&of_a), mean(&of_b), product(items, w, &of_a.covariances, w), product(items, w, &of_b.covariances, w)]
        };
        Ok(Both { micom: (0..self.run.plan.constructs()).map(micom).collect(), a: collect(self.run.plan, &a, self.run.complete), b: collect(self.run.plan, &b, self.run.complete) })
    }
}

/// Judges one difference by those between random groups.
fn judge(a: f64, b: f64, difference: f64, random: &mut Vec<f64>, settings: &Permutation) -> Compared {
    random.retain(|v| v.is_finite());
    if !difference.is_finite() || random.len() < 20 {
        return Compared { a, b, difference, mean: f64::NAN, bounds: [f64::NAN; 2], p: f64::NAN };
    }
    random.sort_unstable_by(f64::total_cmp);
    let n = random.len() as f64;
    // Single precision leaves a little noise in what is always the same.
    if random[random.len() - 1] - random[0] < 1e-6 {
        return Compared { a, b, difference, mean: random.iter().sum::<f64>() / n, bounds: [random[0], random[random.len() - 1]], p: f64::NAN };
    }
    let as_far = |v: &&f64| if settings.one_tailed { **v * difference.signum() >= difference.abs() } else { v.abs() >= difference.abs() };
    let end = if settings.one_tailed { settings.level } else { settings.level / 2.0 };
    Compared { a, b, difference, mean: random.iter().sum::<f64>() / n, bounds: [quantile(random, end), quantile(random, 1.0 - end)], p: random.iter().filter(as_far).count() as f64 / n }
}

/// Compares two groups that share a sample. `first` says for each row that is
/// used whether it is in the first group.
pub fn permute(plan: &Plan, sample: &Sample, how: &Pls, first: &[bool], settings: &Permutation, seed: u64, progress: &Progress) -> Result<Permuted, String> {
    if !sample.has_rows() {
        return Err("Groups can only be compared with rows of answers, and this data is a matrix.".into());
    }
    let pooled = estimate(plan, sample, how)?.weights;
    let groups = Groups { run: Run { plan, how, sample, stored: sample.stored(), complete: settings.complete, turns: Vec::new() }, pooled };
    let which: Vec<u8> = first.iter().map(|f| u8::from(*f)).collect();
    let fresh = || groups.run.stored.spare(plan.nodes());
    let real = groups.both(&which, &mut fresh())?;
    let samples = settings.samples.clamp(100, 100_000);
    let width: usize = real.a.iter().map(|(_, v)| v.len()).sum();
    if width * samples as usize > 2_000_000_000 {
        return Err("This model has too many results to keep for so many samples. Choose fewer samples, or only the most important results.".into());
    }
    progress.begin(u64::from(samples));
    let log = |m: &[f64; 5]| (m[3] / m[4]).ln();
    let random = |spare: &mut Spare, number: u32| -> Result<Option<Vec<f32>>, String> {
        progress.check()?;
        let mut mixed = which.clone();
        Random::new(seed, u64::from(number)).shuffle(&mut mixed);
        let done = groups.both(&mixed, spare).ok();
        progress.add(1);
        Ok(done.map(|both| {
            let differences = both.a.iter().zip(&both.b).flat_map(|((_, a), (_, b))| a.iter().zip(b).map(|(a, b)| (a - b) as f32));
            differences.chain(both.micom.iter().flat_map(|m| [m[0] as f32, (m[1] - m[2]) as f32, log(m) as f32])).collect()
        }))
    };
    let all: Vec<Option<Vec<f32>>> = (0..samples).into_par_iter().map_init(fresh, random).collect::<Result<_, String>>()?;
    let good: Vec<&Vec<f32>> = all.iter().flatten().collect();
    if good.len() < 20 {
        return Err("The model could hardly ever be estimated in random groups. They may be too small for it.".into());
    }
    let values = |at: usize| good.iter().map(|g| f64::from(g[at])).collect::<Vec<f64>>();
    let flat: Vec<(usize, f64, f64)> = real.a.iter().zip(&real.b).flat_map(|((_, a), (_, b))| a.iter().copied().zip(b.iter().copied())).enumerate().map(|(i, (a, b))| (i, a, b)).collect();
    let mut judged = flat.into_par_iter().map(|(at, a, b)| judge(a, b, a - b, &mut values(at), settings)).collect::<Vec<_>>().into_iter();
    let parts = real.a.iter().map(|(part, v)| (*part, judged.by_ref().take(v.len()).collect())).collect();
    let invariance = real.micom.iter().enumerate().map(|(c, m)| {
        let at = width + c * 3;
        let mut correlations = values(at);
        correlations.sort_unstable_by(f64::total_cmp);
        let n = correlations.len() as f64;
        Invariance {
            correlation: m[0],
            correlation_mean: correlations.iter().sum::<f64>() / n,
            low: quantile(&correlations, settings.level),
            correlation_p: correlations.iter().filter(|c| **c <= m[0] + 1e-7).count() as f64 / n,
            mean: judge(m[1], m[2], m[1] - m[2], &mut values(at + 1), settings),
            variance: judge(m[3], m[4], log(m), &mut values(at + 2), settings),
        }
    });
    let rows = first.iter().filter(|f| **f).count();
    Ok(Permuted { parts, invariance: invariance.collect(), rows: [rows, first.len() - rows], samples, failed: samples - good.len() as u32, seed })
}

/// A test of whether a result is the same in two groups.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct T {
    pub t: f64,
    pub freedom: f64,
    pub p: f64,
}

/// A result in two groups that were bootstrapped one by one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Between {
    pub a: f64,
    pub b: f64,
    pub difference: f64,
    /// PLS-MGA: how likely it isn't larger in the first group (Henseler).
    /// Close to 1 means that it is larger in the second.
    pub larger: f64,
    /// The same for a difference in either direction.
    pub p: f64,
    /// A t test that takes the spread to be the same in both groups.
    pub parametric: T,
    /// One that doesn't (Welch and Satterthwaite).
    pub welch: T,
}

/// Both groups' own bootstrap results, and how they compare.
#[derive(Clone, Debug, Default)]
pub struct Multigroup {
    pub estimates: [Estimate; 2],
    pub groups: [Bootstrapped; 2],
    pub rows: [usize; 2],
    pub parts: Vec<(Part, Vec<Between>)>,
}

impl Multigroup {
    pub fn part(&self, part: Part) -> Option<&[Between]> {
        self.parts.iter().find(|(p, _)| *p == part).map(|(_, c)| c.as_slice())
    }
}

/// Bootstraps a model in two groups, and compares the results.
pub fn multigroup(plan: &Plan, samples: [&Sample; 2], how: &Pls, settings: &Bootstrap, seed: u64, progress: &Progress) -> Result<Multigroup, String> {
    let named = |which: &'static str| move |e: String| format!("The {which} group can't be calculated: {e}");
    let estimates = [estimate(plan, samples[0], how).map_err(named("first"))?, estimate(plan, samples[1], how).map_err(named("second"))?];
    let one = |i: usize| drawn(plan, samples[i], how, settings, seed.wrapping_add(i as u64), &estimates[i], true, progress);
    let mut groups = [one(0).map_err(named("first"))?, one(1).map_err(named("second"))?];
    let rows = samples.map(|s| s.cases);
    let [n, m] = rows.map(|r| r as f64);
    let mut at = 0;
    let mut parts = Vec::new();
    for ((part, a), (_, b)) in groups[0].parts.iter().zip(&groups[1].parts) {
        let from = at;
        at += a.len();
        let compare = |(i, (a, b)): (usize, (&crate::Tested, &crate::Tested))| {
            let difference = a.original - b.original;
            let t = |error: f64, freedom: f64| {
                let t = difference / error;
                T { t, freedom, p: t_both(t, freedom) * if settings.one_tailed { 0.5 } else { 1.0 } }
            };
            // What doesn't change in one of the groups can't be compared.
            let (s, u) = (a.deviation, b.deviation);
            if !(s > 0.0 && u > 0.0) || !difference.is_finite() {
                let none = T { t: f64::NAN, freedom: f64::NAN, p: f64::NAN };
                return Between { a: a.original, b: b.original, difference, larger: f64::NAN, p: f64::NAN, parametric: none, welch: none };
            }
            let (x, y) = ((n - 1.0) / n * s * s, (m - 1.0) / m * u * u);
            let centred = |which: usize, mean: f64| -> Vec<f64> { groups[which].draws.iter().map(|d| 2.0 * mean - f64::from(d[from + i])).filter(|v| v.is_finite()).collect() };
            let larger = 1.0 - share_above(&centred(0, a.mean), centred(1, b.mean));
            Between {
                a: a.original,
                b: b.original,
                difference,
                larger,
                p: 2.0 * larger.min(1.0 - larger),
                parametric: t(((n - 1.0).powi(2) / (n + m - 2.0) * s * s + (m - 1.0).powi(2) / (n + m - 2.0) * u * u).sqrt() * (1.0 / n + 1.0 / m).sqrt(), n + m - 2.0),
                welch: t((x + y).sqrt(), ((x + y).powi(2) / (x * x / (n - 1.0) + y * y / (m - 1.0))).round()),
            }
        };
        parts.push((*part, a.iter().zip(b).enumerate().collect::<Vec<_>>().into_par_iter().map(compare).collect()));
    }
    groups.iter_mut().for_each(|g| g.draws = Vec::new());
    Ok(Multigroup { estimates, groups, rows, parts })
}

/// In how many of all pairs the first number is above the second one.
fn share_above(first: &[f64], mut second: Vec<f64>) -> f64 {
    second.sort_unstable_by(f64::total_cmp);
    let above: f64 = first.iter().map(|x| (second.partition_point(|y| y < x) + second.partition_point(|y| y <= x)) as f64 / 2.0).sum();
    above / (first.len() * second.len()) as f64
}
