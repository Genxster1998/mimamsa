//! Segments whose own models explain as much as possible (PLS-POS,
//! prediction-oriented segmentation). After Becker, Rai, Ringle and Völckner
//! (2013).

use mimamsa_data::Progress;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::Random;
use crate::fimix::nodes;
use crate::plan::Plan;
use crate::pls::{Estimate, Known, Pls, Units, solve};
use crate::sample::{BLOCK, Line, Moments, Sample};

/// How segments are formed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Pos {
    /// How many segments there are. FIMIX-PLS helps to choose it.
    #[schemars(range(min = 2, max = 10))]
    pub segments: u32,
    /// How often it starts anew with random segments. The best solution counts.
    #[schemars(range(min = 1, max = 1000))]
    pub starts: u32,
    /// How many people are tried in another segment before it stops. Left out, all are, which takes longest and is best for final results.
    pub depth: Option<u32>,
    /// The construct whose explained variance counts. Left out, that of all does.
    pub target: Option<String>,
    /// Lets segments count by how many people they have.
    pub weighted: bool,
    /// First puts everyone into the segment that fits them best, whether or not that helps the whole.
    pub first: bool,
    /// The same seed finds the same segments. Left out, a new one is chosen and noted in the results.
    pub seed: Option<u64>,
}

impl Default for Pos {
    fn default() -> Self {
        Self { segments: 2, starts: 20, depth: None, target: None, weighted: false, first: true, seed: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Segments {
    /// The largest one first.
    pub sizes: Vec<usize>,
    pub estimates: Vec<Estimate>,
    /// Without any segments.
    pub whole: Estimate,
    /// What was made as large as possible: the explained variance, added up.
    pub objective: f64,
    /// That of every start that led to something.
    pub objectives: Vec<f64>,
    /// The segment of each row that is used, from 0.
    pub of: Vec<u8>,
}

struct Work<'a> {
    plan: &'a Plan,
    sample: &'a Sample,
    how: Pls,
    /// The answers, row after row.
    answers: Vec<f64>,
    /// The scores of constructs and products in the whole sample.
    nodes: Vec<Vec<f64>>,
    goals: Vec<usize>,
    /// The constructs that count.
    targets: Vec<usize>,
    weighted: bool,
    /// The fewest rows a segment may have.
    fewest: usize,
}

/// A model of one segment, as far as it is needed to go on.
#[derive(Clone)]
struct Model {
    moments: Moments,
    paths: Vec<Vec<f64>>,
    explained: f64,
}

impl Work<'_> {
    fn row(&self, row: usize) -> &[f64] {
        let k = self.sample.means.len();
        &self.answers[row * k..][..k]
    }

    /// Estimates the model of one segment.
    fn solve(&self, moments: &Moments, of: &[u8], segment: u8, full: bool) -> Option<Estimate> {
        let (means, covariances) = (moments.means(), moments.covariances());
        let correlations = covariances.correlations()?;
        let deviations: Vec<f64> = (0..means.len()).map(|i| covariances[(i, i)].sqrt()).collect();
        let known = Known { cases: moments.rows, correlations: &correlations, means: &means, deviations: &deviations, own_means: &self.sample.means, own_deviations: &self.sample.deviations };
        // Only products need the rows themselves.
        let second = |lines: &[Line]| {
            let count = lines.len();
            let (mut out, mut nodes) = (Moments::new(self.plan.nodes()), vec![0.0; self.plan.nodes()]);
            for row in (0..of.len()).filter(|row| of[*row] == segment) {
                let answers = self.row(row);
                nodes.iter_mut().zip(lines).for_each(|(n, line)| *n = line.shift + line.parts.iter().map(|(v, w)| w * answers[*v]).sum::<f64>());
                for (i, product) in self.plan.products.iter().enumerate() {
                    nodes[count + i] = product.factors.iter().map(|f| nodes[*f]).product();
                }
                out.row(&nodes, 1.0);
            }
            out
        };
        solve(self.plan, &self.how, &known, &second, full).ok()
    }

    fn model(&self, moments: Moments, of: &[u8], segment: u8) -> Option<Model> {
        let e = self.solve(&moments, of, segment, false)?;
        let share = if self.weighted { moments.rows / of.len() as f64 } else { 1.0 };
        let explained = share * self.targets.iter().map(|c| e.r2[*c]).sum::<f64>();
        explained.is_finite().then_some(Model { moments, paths: e.paths, explained })
    }

    fn models(&self, of: &[u8], segments: usize) -> Option<Vec<Model>> {
        let mut sums: Vec<Moments> = (0..segments).map(|_| Moments::new(self.sample.means.len())).collect();
        of.iter().enumerate().for_each(|(row, segment)| sums[usize::from(*segment)].row(self.row(row), 1.0));
        if sums.iter().any(|s| (s.rows as usize) < self.fewest) {
            return None;
        }
        sums.into_iter().enumerate().map(|(k, moments)| self.model(moments, of, k as u8)).collect()
    }

    /// How badly each row fits each segment, one list for each segment.
    fn distances(&self, models: &[Model]) -> Vec<Vec<f64>> {
        let rows = self.sample.cases;
        let one = |model: &Model| {
            let mut out = vec![0.0; rows];
            for &c in &self.goals {
                let mut off = self.nodes[c].clone();
                for (from, b) in self.plan.before[c].iter().zip(&model.paths[c]) {
                    off.iter_mut().zip(&self.nodes[*from]).for_each(|(o, x)| *o -= b * x);
                }
                let all: f64 = off.iter().map(|o| o * o).sum();
                out.iter_mut().zip(&off).for_each(|(d, o)| *d += (o * o / all).sqrt());
            }
            out
        };
        models.iter().map(one).collect()
    }

    /// Improves random segments, one person at a time.
    fn start(&self, settings: &Pos, seed: u64, number: u64, progress: &Progress) -> Result<Option<(f64, Vec<u8>)>, String> {
        let (rows, segments) = (self.sample.cases, settings.segments.clamp(2, 10) as usize);
        let mut of: Vec<u8> = (0..rows).map(|row| (row % segments) as u8).collect();
        Random::new(seed, number).shuffle(&mut of);
        let Some(mut models) = self.models(&of, segments) else { return Ok(None) };
        if settings.first {
            let distances = self.distances(&models);
            let fits: Vec<u8> = (0..rows).map(|row| (1..segments).fold(0, |best, k| if distances[k][row] < distances[best][row] { k } else { best }) as u8).collect();
            if let Some(better) = self.models(&fits, segments) {
                (of, models) = (fits, better);
            }
        }
        let depth = settings.depth.map_or(rows, |d| d.max(1) as usize);
        loop {
            let distances = self.distances(&models);
            let mut others: Vec<(f64, usize, u8)> = (0..rows)
                .filter_map(|row| {
                    let own = usize::from(of[row]);
                    let best = (0..segments).filter(|k| *k != own).min_by(|a, b| distances[*a][row].total_cmp(&distances[*b][row]))?;
                    let gain = distances[own][row] - distances[best][row];
                    (gain > 0.0).then_some((gain, row, best as u8))
                })
                .collect();
            others.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            let (mut improved, mut tried) = (false, 0);
            for (_, row, to) in others {
                progress.check()?;
                let from = of[row];
                if tried == depth {
                    break;
                }
                tried += 1;
                if models[usize::from(from)].moments.rows as usize <= self.fewest {
                    continue;
                }
                let moved = |k: u8, sign: f64| {
                    let mut moments = models[usize::from(k)].moments.clone();
                    moments.row(self.row(row), sign);
                    moments
                };
                let (less, more) = (moved(from, -1.0), moved(to, 1.0));
                of[row] = to;
                if let (Some(a), Some(b)) = (self.model(less, &of, from), self.model(more, &of, to))
                    && a.explained + b.explained > models[usize::from(from)].explained + models[usize::from(to)].explained + 1e-7
                {
                    (models[usize::from(from)], models[usize::from(to)]) = (a, b);
                    (improved, tried) = (true, 0);
                } else {
                    of[row] = from;
                }
            }
            if !improved {
                return Ok(Some((models.iter().map(|m| m.explained).sum(), of)));
            }
        }
    }
}

/// Puts people into segments so that their own models explain the most.
pub fn pos(plan: &Plan, sample: &Sample, how: &Pls, settings: &Pos, seed: u64, progress: &Progress) -> Result<Segments, String> {
    let nodes = nodes(plan, sample, how, "PLS-POS")?;
    let goals: Vec<usize> = (0..plan.constructs()).filter(|c| plan.is_explained(*c)).collect();
    let targets = match &settings.target {
        None => goals.clone(),
        Some(name) => match plan.names.iter().position(|n| n == name) {
            Some(c) if plan.is_explained(c) => vec![c],
            Some(_) => return Err(format!("No path leads to {name}, so nothing explains it. Choose another target.")),
            None => return Err(format!("There is no construct called {name} in this model.")),
        },
    };
    let fewest = plan.before.iter().map(Vec::len).max().unwrap_or(0).max(8) + 2;
    let segments = settings.segments.clamp(2, 10) as usize;
    if sample.cases < segments * fewest * 2 {
        return Err(format!("There are too few rows for {segments} segments. Choose fewer."));
    }
    let k = sample.means.len();
    let parts = (0..sample.parts()).into_par_iter().map(|part| {
        let mut out = Vec::new();
        sample.part(part, |block, rows| (0..rows.len()).for_each(|i| out.extend((0..k).map(|v| block[v * BLOCK + i]))));
        out
    });
    let answers = parts.collect::<Vec<Vec<f64>>>().concat();
    let how = Pls { units: Units::Standardized, ..how.clone() };
    let whole = crate::estimate(plan, sample, &how)?;
    let work = Work { plan, sample, how, answers, nodes, goals, targets, weighted: settings.weighted, fewest };
    let starts = u64::from(settings.starts.clamp(1, 1000));
    progress.begin(starts);
    let one = |number: u64| {
        let found = work.start(settings, seed, number, progress);
        progress.add(1);
        found
    };
    let all: Vec<(f64, Vec<u8>)> = (0..starts).into_par_iter().map(one).collect::<Result<Vec<_>, String>>()?.into_iter().flatten().collect();
    let objectives = all.iter().map(|a| a.0).collect();
    let (objective, of) = all.into_iter().reduce(|a, b| if b.0 > a.0 + 1e-9 { b } else { a }).ok_or("No segments could be found. The model may have too many paths for so few rows.")?;
    // The largest one comes first.
    let mut order: Vec<usize> = (0..segments).collect();
    let size = |k: &usize| of.iter().filter(|o| usize::from(**o) == *k).count();
    order.sort_by_key(|k| std::cmp::Reverse(size(k)));
    let of: Vec<u8> = of.iter().map(|o| order.iter().position(|k| *k == usize::from(*o)).unwrap_or(0) as u8).collect();
    let estimates = (0..segments).map(|k| {
        let mut moments = Moments::new(sample.means.len());
        of.iter().enumerate().filter(|(_, o)| usize::from(**o) == k).for_each(|(row, _)| moments.row(work.row(row), 1.0));
        work.solve(&moments, &of, k as u8, true).ok_or_else(|| "The model of a segment can't be estimated any more. Try other settings.".to_owned())
    });
    let estimates = estimates.collect::<Result<_, _>>()?;
    Ok(Segments { sizes: (0..segments).map(|k| of.iter().filter(|o| usize::from(**o) == k).count()).collect(), estimates, whole, objective, objectives, of })
}
