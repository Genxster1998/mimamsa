//! Groups of people that nobody asked about, whose paths differ (FIMIX-PLS,
//! finite mixture segmentation). After Hahn, Johnson, Herrmann and Huber (2002).

use mimamsa_data::Progress;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::Random;
use crate::matrix::Mat;
use crate::plan::Plan;
use crate::pls::{Pls, Units, estimate, lines, regress, whole};
use crate::sample::{BLOCK, Moments, Sample};

/// How segments are looked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Fimix {
    /// The largest number of segments. Every number from 1 up to it is tried, so that they can be compared.
    #[schemars(range(min = 2, max = 10))]
    pub segments: u32,
    /// How often it starts anew with random segments. The best solution counts, and often only a few starts in a hundred find it.
    #[schemars(range(min = 1, max = 1000))]
    pub starts: u32,
    /// The most rounds each start may take.
    #[schemars(range(min = 10, max = 100000))]
    pub rounds: u32,
    /// It stops once the likelihood improves by less than 10 to the power of minus this, in relation to itself.
    #[schemars(range(min = 5, max = 14))]
    #[serde(rename = "em_stop")]
    pub stop: u32,
    /// Lets the segments also differ in the level of their scores, with an intercept in each regression.
    pub intercepts: bool,
    /// The same seed finds the same segments. Left out, a new one is chosen and noted in the results.
    pub seed: Option<u64>,
}

impl Default for Fimix {
    fn default() -> Self {
        Self { segments: 4, starts: 100, rounds: 5000, stop: 10, intercepts: false, seed: None }
    }
}

/// Measures to choose the number of segments by. The smaller the better, but
/// for `en` and `nfi`, which go from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Criteria {
    pub ln_l: f64,
    pub aic: f64,
    pub aic3: f64,
    pub aic4: f64,
    pub bic: f64,
    pub caic: f64,
    pub hq: f64,
    pub mdl5: f64,
    /// How clearly people belong to one segment.
    pub en: f64,
    pub nfi: f64,
    pub nec: f64,
}

/// The best solution for one number of segments. The largest one comes first.
#[derive(Clone, Debug, Default)]
pub struct Mixture {
    pub shares: Vec<f64>,
    /// How many people most likely belong to each.
    pub sizes: Vec<usize>,
    /// By segment, and then as in `Plan::before`.
    pub paths: Vec<Vec<Vec<f64>>>,
    /// By segment and construct.
    pub intercepts: Vec<Vec<f64>>,
    pub r2: Vec<Vec<f64>>,
    /// What is left unexplained.
    pub variances: Vec<Vec<f64>>,
    pub parameters: usize,
    pub criteria: Criteria,
    /// Whether it stopped improving in time.
    pub settled: bool,
    /// The most likely segment of each row that is used, from 0.
    pub of: Vec<u8>,
}

/// One segment's regressions.
#[derive(Clone)]
struct Segment {
    share: f64,
    paths: Vec<Vec<f64>>,
    intercepts: Vec<f64>,
    variances: Vec<f64>,
    r2: Vec<f64>,
}

struct Work<'a> {
    plan: &'a Plan,
    /// The scores of constructs and products, one list each.
    nodes: Vec<Vec<f64>>,
    /// The constructs that paths lead to.
    goals: Vec<usize>,
    intercepts: bool,
}

/// What goes on in all rows at once.
struct Round {
    ln_l: f64,
    moments: Vec<Moments>,
}

/// Rows that are worked on together.
const ROWS: usize = BLOCK * 16;

impl Work<'_> {
    fn rows(&self) -> usize {
        self.nodes[0].len()
    }

    /// Goes through all rows. `likely` says how likely each row of a block is
    /// in each segment, and returns the sum of the logarithms.
    fn round(&self, segments: usize, likely: impl Fn(usize, usize, &[f64], &mut [f64]) -> f64 + Sync) -> Round {
        let n = self.rows();
        let part = |from: usize| {
            let mut out = Round { ln_l: 0.0, moments: (0..segments).map(|_| Moments::new(self.nodes.len())).collect() };
            let (mut block, mut shares, mut spare) = (vec![0.0; self.nodes.len() * BLOCK], vec![0.0; segments * BLOCK], vec![0.0; BLOCK]);
            for from in (from..(from + ROWS).min(n)).step_by(BLOCK) {
                let count = (n - from).min(BLOCK);
                block.chunks_mut(BLOCK).zip(&self.nodes).for_each(|(to, node)| to[..count].copy_from_slice(&node[from..from + count]));
                out.ln_l += likely(from, count, &block, &mut shares);
                for (moments, shares) in out.moments.iter_mut().zip(shares.chunks(BLOCK)) {
                    moments.add(&block, count, Some(shares), &mut spare);
                }
            }
            out
        };
        let parts: Vec<Round> = (0..n).step_by(ROWS).collect::<Vec<_>>().into_par_iter().map(part).collect();
        let mut all = Round { ln_l: 0.0, moments: (0..segments).map(|_| Moments::new(self.nodes.len())).collect() };
        for part in &parts {
            all.ln_l += part.ln_l;
            all.moments.iter_mut().zip(&part.moments).for_each(|(a, p)| a.join(p));
        }
        all
    }

    /// The regressions in one segment, from sums over its share of everyone.
    fn regressions(&self, m: &Moments) -> Option<Segment> {
        // Fewer than this can't be told from a few people who are far off.
        if m.rows < self.plan.before.iter().map(Vec::len).max().unwrap_or(0) as f64 + 2.0 {
            return None;
        }
        let (means, spread) = (m.means(), m.covariances());
        // Per row, and around 0 if there are no intercepts.
        let v = Mat::from_fn(spread.rows, spread.rows, |i, j| spread[(i, j)] * (m.rows - 1.0) / m.rows + if self.intercepts { 0.0 } else { means[i] * means[j] });
        let count = self.plan.constructs();
        let mut out = Segment { share: m.rows / self.rows() as f64, paths: vec![Vec::new(); count], intercepts: vec![0.0; count], variances: vec![f64::NAN; count], r2: vec![f64::NAN; count] };
        for &c in &self.goals {
            let on = &self.plan.before[c];
            let (b, explained, _) = regress(&v, on, c)?;
            let variance = v[(c, c)] * (1.0 - explained);
            if !(variance > 1e-10) {
                return None;
            }
            if self.intercepts {
                out.intercepts[c] = means[c] - on.iter().zip(&b).map(|(o, b)| b * means[*o]).sum::<f64>();
            }
            let all = spread[(c, c)] * (m.rows - 1.0) / m.rows;
            (out.variances[c], out.r2[c], out.paths[c]) = (variance, 1.0 - variance / all, b);
        }
        Some(out)
    }

    /// How likely each row of a block is in each segment.
    fn likely(&self, segments: &[Segment], count: usize, block: &[f64], shares: &mut [f64]) -> f64 {
        for (segment, out) in segments.iter().zip(shares.chunks_mut(BLOCK)) {
            let out = &mut out[..count];
            out.fill(segment.share.ln() - 0.5 * self.goals.iter().map(|c| (2.0 * std::f64::consts::PI * segment.variances[*c]).ln()).sum::<f64>());
            let mut off = [0.0; BLOCK];
            for &c in &self.goals {
                let off = &mut off[..count];
                off.iter_mut().zip(&block[c * BLOCK..]).for_each(|(o, y)| *o = y - segment.intercepts[c]);
                for (from, b) in self.plan.before[c].iter().zip(&segment.paths[c]) {
                    off.iter_mut().zip(&block[from * BLOCK..]).for_each(|(o, x)| *o -= b * x);
                }
                let times = -0.5 / segment.variances[c];
                out.iter_mut().zip(off).for_each(|(s, o)| *s += times * *o * *o);
            }
        }
        let mut sum = 0.0;
        for row in 0..count {
            let all = || (0..segments.len()).map(|k| k * BLOCK + row);
            let most = all().map(|at| shares[at]).fold(f64::NEG_INFINITY, f64::max);
            let total: f64 = all().map(|at| (shares[at] - most).exp()).sum();
            all().for_each(|at| shares[at] = (shares[at] - most).exp() / total);
            sum += most + total.ln();
        }
        sum
    }

    /// Improves random segments until they stay as they are.
    fn start(&self, segments: usize, settings: &Fimix, seed: u64, number: u64, progress: &Progress) -> Result<Option<(f64, bool, Vec<Segment>)>, String> {
        let limit = 10f64.powi(-(settings.stop.clamp(5, 14) as i32));
        let random = |from: usize, count: usize, _: &[f64], shares: &mut [f64]| {
            let mut chance = Random::new(seed ^ (number << 40), from as u64);
            for row in 0..count {
                let drawn: Vec<f64> = (0..segments).map(|_| -(1.0 - chance.part()).ln()).collect();
                let all: f64 = drawn.iter().sum();
                drawn.iter().enumerate().for_each(|(k, d)| shares[k * BLOCK + row] = d / all);
            }
            f64::NEG_INFINITY
        };
        let mut round = self.round(segments, random);
        let mut before = f64::NEG_INFINITY;
        for _ in 0..settings.rounds.clamp(10, 100_000) {
            progress.check()?;
            let Some(found) = round.moments.iter().map(|m| self.regressions(m)).collect::<Option<Vec<Segment>>>() else { return Ok(None) };
            round = self.round(segments, |_, count, block, shares| self.likely(&found, count, block, shares));
            if (round.ln_l - before).abs() <= limit * round.ln_l.abs().max(1.0) {
                return Ok(Some((round.ln_l, true, found)));
            }
            before = round.ln_l;
            if segments == 1 {
                return Ok(Some((round.ln_l, true, found)));
            }
        }
        let found = round.moments.iter().map(|m| self.regressions(m)).collect::<Option<Vec<Segment>>>();
        Ok(found.map(|found| (before, false, found)))
    }

    fn finish(&self, (ln_l, settled, mut segments): (f64, bool, Vec<Segment>), alone: Option<f64>) -> Mixture {
        segments.sort_by(|a, b| b.share.total_cmp(&a.share));
        let (n, k) = (self.rows() as f64, segments.len() as f64);
        // Once more, to see who belongs where.
        let part = |from: usize| {
            let count = (self.rows() - from).min(BLOCK);
            let (mut block, mut shares) = (vec![0.0; self.nodes.len() * BLOCK], vec![0.0; segments.len() * BLOCK]);
            block.chunks_mut(BLOCK).zip(&self.nodes).for_each(|(to, node)| to[..count].copy_from_slice(&node[from..from + count]));
            self.likely(&segments, count, &block, &mut shares);
            let (mut of, mut entropy, mut squares) = (Vec::with_capacity(count), 0.0, 0.0);
            for row in 0..count {
                let share = |k: usize| shares[k * BLOCK + row];
                of.push((1..segments.len()).fold(0, |best, k| if share(k) > share(best) { k } else { best }) as u8);
                for k in 0..segments.len() {
                    entropy -= if share(k) > 0.0 { share(k) * share(k).ln() } else { 0.0 };
                    squares += share(k) * share(k);
                }
            }
            (of, entropy, squares)
        };
        let parts: Vec<_> = (0..self.rows()).step_by(BLOCK).collect::<Vec<_>>().into_par_iter().map(part).collect();
        let (entropy, squares) = parts.iter().fold((0.0, 0.0), |(e, s), p| (e + p.1, s + p.2));
        let of: Vec<u8> = parts.into_iter().flat_map(|p| p.0).collect();
        let paths: usize = self.goals.iter().map(|c| self.plan.before[*c].len()).sum();
        let parameters = segments.len() - 1 + segments.len() * (paths + self.goals.len() * if self.intercepts { 2 } else { 1 });
        let p = parameters as f64;
        let criteria = Criteria {
            ln_l,
            aic: -2.0 * ln_l + 2.0 * p,
            aic3: -2.0 * ln_l + 3.0 * p,
            aic4: -2.0 * ln_l + 4.0 * p,
            bic: -2.0 * ln_l + n.ln() * p,
            caic: -2.0 * ln_l + (n.ln() + 1.0) * p,
            hq: -2.0 * ln_l + 2.0 * n.ln().ln() * p,
            mdl5: -2.0 * ln_l + 5.0 * n.ln() * p,
            en: if segments.len() > 1 { 1.0 - entropy / (n * k.ln()) } else { f64::NAN },
            nfi: if segments.len() > 1 { (k * squares - n) / (n * (k - 1.0)) } else { f64::NAN },
            nec: alone.map_or(f64::NAN, |alone| entropy / (ln_l - alone)),
        };
        let mut sizes = vec![0; segments.len()];
        of.iter().for_each(|k| sizes[usize::from(*k)] += 1);
        Mixture {
            shares: segments.iter().map(|s| s.share).collect(),
            sizes,
            intercepts: segments.iter().map(|s| s.intercepts.clone()).collect(),
            r2: segments.iter().map(|s| s.r2.clone()).collect(),
            variances: segments.iter().map(|s| s.variances.clone()).collect(),
            paths: segments.into_iter().map(|s| s.paths).collect(),
            parameters,
            criteria,
            settled,
            of,
        }
    }
}

/// The scores that segments are looked for in.
pub(crate) fn nodes(plan: &Plan, sample: &Sample, how: &Pls, what: &str) -> Result<Vec<Vec<f64>>, String> {
    if !sample.has_rows() {
        return Err(format!("{what} looks at single rows, and this data is a matrix."));
    }
    if sample.is_weighted() {
        return Err(format!("{what} can't be done with a weighting variable. Take it out of the settings."));
    }
    if !plan.copulas.is_empty() {
        return Err(format!("{what} can't be done with Gaussian copulas. Take them out of the model first."));
    }
    if plan.before.iter().all(Vec::is_empty) {
        return Err("No path leads to any construct, so segments can't differ in them.".into());
    }
    let how = Pls { units: Units::Standardized, consistent: false, ..how.clone() };
    let e = estimate(plan, sample, &how)?;
    let (means, ones) = (vec![0.0; plan.variables.len()], vec![1.0; plan.variables.len()]);
    Ok(sample.nodes(plan, &lines(plan, Units::Standardized, &e.weights, &whole(sample, &means, &ones)).0))
}

/// Looks for 1, 2, 3 and so on segments with paths of their own.
pub fn fimix(plan: &Plan, sample: &Sample, how: &Pls, settings: &Fimix, seed: u64, progress: &Progress) -> Result<Vec<Mixture>, String> {
    let nodes = nodes(plan, sample, how, "FIMIX-PLS")?;
    let goals = (0..plan.constructs()).filter(|c| plan.is_explained(*c)).collect();
    let work = Work { plan, nodes, goals, intercepts: settings.intercepts };
    let most = settings.segments.clamp(2, 10) as usize;
    if sample.cases < most * 10 {
        return Err(format!("There are too few rows for {most} segments. Choose fewer."));
    }
    let starts = u64::from(settings.starts.clamp(1, 1000));
    progress.begin(1 + starts * (most as u64 - 1));
    let mut out: Vec<Mixture> = Vec::new();
    for segments in 1..=most {
        let one = |number: u64| {
            let found = work.start(segments, settings, seed.wrapping_add(segments as u64), number, progress);
            progress.add(1);
            found
        };
        let all: Vec<_> = (0..if segments == 1 { 1 } else { starts }).into_par_iter().map(one).collect::<Result<_, String>>()?;
        let best = all.into_iter().flatten().reduce(|a, b| if b.0 > a.0 { b } else { a });
        // More segments than there are can't be told apart.
        let Some(best) = best else { break };
        out.push(work.finish(best, out.first().map(|one| one.criteria.ln_l)));
    }
    if out.len() < 2 {
        return Err("No segments could be found. The model may have too many paths for so few rows.".into());
    }
    Ok(out)
}
