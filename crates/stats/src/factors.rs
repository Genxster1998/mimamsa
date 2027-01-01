//! Exploratory factor analysis: which few things some variables have in
//! common. From finding out how many there are to turning them so that they
//! can be named.

use mimamsa_data::{Data, Progress, Rows, count};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{Random, chi2_above, normal_quantile};
use crate::describe::different;
use crate::linear::Checked;
use crate::matrix::{Cholesky, Mat, eigen, inverse};
use crate::table::{Cross, Table};

/// How factors are found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Extraction {
    /// Principal axis factoring. Explains what variables have in common. Needs no normal distribution.
    #[default]
    PrincipalAxis,
    /// Maximum likelihood. The same with a test and indices of fit. Supposes normally distributed answers.
    MaximumLikelihood,
    /// Principal components. Sums up variables with as little loss as possible, without a part of their own.
    Components,
}

impl Extraction {
    pub fn name(self) -> &'static str {
        match self {
            Self::PrincipalAxis => "Principal axis",
            Self::MaximumLikelihood => "Maximum likelihood",
            Self::Components => "Principal components",
        }
    }
}

/// How factors are turned so that each variable belongs to as few as possible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    /// Direct oblimin. Factors may go together, as they mostly do.
    #[default]
    Oblimin,
    /// Promax. Factors may go together. Quick, for many variables.
    Promax,
    /// Varimax. Factors have nothing to do with each other.
    Varimax,
    /// Quartimax. As varimax, but one general factor is likelier.
    Quartimax,
    /// Not at all.
    None,
}

impl Rotation {
    pub fn name(self) -> &'static str {
        match self {
            Self::Oblimin => "Direct oblimin",
            Self::Promax => "Promax",
            Self::Varimax => "Varimax",
            Self::Quartimax => "Quartimax",
            Self::None => "None",
        }
    }

    /// Whether factors may go together afterwards.
    pub fn oblique(self) -> bool {
        matches!(self, Self::Oblimin | Self::Promax)
    }
}

/// How many factors there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// As many as explain more than they would in random data (Horn's parallel analysis).
    #[default]
    Parallel,
    /// As many as explain more than one variable does (Kaiser's rule). Often too many.
    Kaiser,
    /// This many: `number`.
    Fixed,
}

impl Keep {
    pub fn name(self) -> &'static str {
        match self {
            Self::Parallel => "Parallel analysis",
            Self::Kaiser => "Eigenvalues above 1",
            Self::Fixed => "A given number",
        }
    }
}

/// An exploratory factor analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FindFactors {
    /// The variables. They hold numbers. At least three for each factor that you expect.
    pub variables: Vec<String>,
    /// How factors are found.
    #[serde(default)]
    pub extraction: Extraction,
    /// How many factors there are.
    #[serde(default)]
    pub keep: Keep,
    /// For a given number: how many factors.
    #[serde(default = "two")]
    #[schemars(range(min = 1, max = 50))]
    pub number: u32,
    /// How factors are turned so that each variable belongs to as few as possible.
    #[serde(default)]
    pub rotation: Rotation,
}

fn two() -> u32 {
    2
}

impl Default for FindFactors {
    fn default() -> Self {
        Self { variables: Vec::new(), extraction: Extraction::PrincipalAxis, keep: Keep::Parallel, number: 2, rotation: Rotation::Oblimin }
    }
}

/// More variables than this take too long.
const VARIABLES: usize = 300;
/// How many random data sets the parallel analysis has, always the same ones,
/// so that the same data have the same number of factors every time.
pub const RANDOM: u32 = 500;
const SEED: u64 = 1;
/// The least that a variable has for itself alone, in maximum likelihood.
const LEAST: f64 = 0.005;

impl FindFactors {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        different(&self.variables, 3)?;
        if self.variables.len() > VARIABLES {
            return Err(format!("There can be up to {VARIABLES} variables."));
        }
        if self.keep == Keep::Fixed {
            let most = self.variables.len() as u32 - u32::from(self.extraction != Extraction::Components);
            if !(1..=most).contains(&self.number) {
                return Err(format!("{} variables can have from 1 to {most} factors.", self.variables.len()));
            }
        }
        Ok(())
    }
}

/// How well factors explain the correlations, from maximum likelihood.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FactorFit {
    /// Whether this many factors are enough.
    pub chi2: Checked,
    pub rmsea: f64,
    pub tli: f64,
    pub bic: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Factors {
    pub rows: usize,
    pub left_out: usize,
    pub means: Vec<f64>,
    pub deviations: Vec<f64>,
    pub correlations: Mat,
    /// Whether the variables have enough in common (Kaiser, Meyer and Olkin): all of them, and each one.
    pub kmo: f64,
    pub adequacy: Vec<f64>,
    /// Whether they have anything in common at all (Bartlett).
    pub bartlett: Checked,
    /// How many variables each component is worth, and what it would be in random data in 95 of 100 cases.
    pub values: Vec<f64>,
    pub random: Vec<f64>,
    /// How much of each variable (rows) each factor makes up, after turning.
    pub loadings: Mat,
    /// Correlations of variables with factors, and of factors, if these may go together.
    pub structure: Option<Mat>,
    pub between: Option<Mat>,
    /// Which part of each variable the factors explain.
    pub shared: Vec<f64>,
    /// How many variables each factor is worth, before and after turning.
    pub first: Vec<f64>,
    pub explained: Vec<f64>,
    /// How far the correlations are from those that the factors imply, on average.
    pub residual: f64,
    pub fit: Option<FactorFit>,
    /// What standardized answers are multiplied by for the scores of factors.
    pub weights: Mat,
    pub rounds: u32,
    /// Whether the search for factors came to an end.
    pub settled: bool,
    /// Variables of which factors explain everything, which can't be.
    pub over: Vec<usize>,
}

/// What the eigenvalues of random data exceed only in 5 of 100 cases.
/// Instead of random rows, their sums of products are drawn (Bartlett's
/// decomposition), so that it doesn't matter how many rows there are.
fn chance(rows: usize, p: usize, progress: &Progress) -> Result<Vec<f64>, String> {
    let one = |stream: u32| -> Result<Vec<f64>, String> {
        progress.check()?;
        let mut random = Random::new(SEED, u64::from(stream));
        let mut normal = move || {
            let p = random.part();
            normal_quantile(if p > 0.0 { p } else { 0.5 })
        };
        // The root of a sum of this many squares (Wilson and Hilferty, close enough from 30 on).
        let mut root = |free: usize| {
            if free < 30 {
                return (0..free).map(|_| normal().powi(2)).sum::<f64>().sqrt();
            }
            let (f, small) = (free as f64, 2.0 / (9.0 * free as f64));
            (f * (1.0 - small + normal() * small.sqrt()).powi(3)).sqrt()
        };
        let mut a = Mat::zeros(p, p);
        for i in 0..p {
            a[(i, i)] = root(rows - 1 - i);
        }
        for i in 0..p {
            for j in 0..i {
                a[(i, j)] = normal();
            }
        }
        let r = a.times(&a.turned()).correlations().ok_or("Random data can't be drawn.")?;
        let (mut values, _) = eigen(&r).ok_or("Random data can't be drawn.")?;
        values.reverse();
        progress.add(1);
        Ok(values)
    };
    let all: Vec<Vec<f64>> = (0..RANDOM).into_par_iter().map(one).collect::<Result<_, _>>()?;
    Ok((0..p)
        .map(|i| {
            let mut own: Vec<f64> = all.iter().map(|v| v[i]).collect();
            own.sort_unstable_by(f64::total_cmp);
            crate::describe::part(&own, 0.95)
        })
        .collect())
}

/// Eigenvalues from the largest on, each with its vector in a column.
fn largest(m: &Mat) -> Result<(Vec<f64>, Mat), String> {
    let (values, vectors) = eigen(m).ok_or("The factors can't be found.")?;
    let n = values.len();
    Ok((values.iter().rev().copied().collect(), Mat::from_fn(n, n, |i, c| vectors[(i, n - 1 - c)])))
}

struct Extracted {
    loadings: Mat,
    rounds: u32,
    settled: bool,
    /// What maximum likelihood made as small as it can be.
    left: Option<f64>,
}

fn principal_axis(r: &Mat, smc: &[f64], k: usize, progress: &Progress) -> Result<Extracted, String> {
    const ROUNDS: u32 = 5000;
    let p = r.rows;
    let mut shared = smc.to_vec();
    for round in 1..=ROUNDS {
        progress.check()?;
        let (values, vectors) = largest(&Mat::from_fn(p, p, |i, j| if i == j { shared[i] } else { r[(i, j)] }))?;
        let loadings = Mat::from_fn(p, k, |i, c| vectors[(i, c)] * values[c].max(0.0).sqrt());
        let next: Vec<f64> = (0..p).map(|i| loadings.row(i).iter().map(|l| l * l).sum()).collect();
        let moved = shared.iter().zip(&next).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        shared = next;
        if moved < 1e-9 || round == ROUNDS || shared.iter().any(|s| *s > 1.0) {
            return Ok(Extracted { loadings, rounds: round, settled: moved < 1e-9, left: None });
        }
    }
    Err("The factors can't be found.".into())
}

/// Jöreskog's way: Newton's method on the logarithms of what each variable
/// has for itself alone.
fn maximum_likelihood(r: &Mat, smc: &[f64], k: usize, progress: &Progress) -> Result<Extracted, String> {
    const ROUNDS: u32 = 500;
    let p = r.rows;
    struct At {
        value: f64,
        slopes: Vec<f64>,
        values: Vec<f64>,
        vectors: Mat,
    }
    let at = |own: &[f64]| -> Result<At, String> {
        let roots: Vec<f64> = own.iter().map(|o| (o / 2.0).exp()).collect();
        let (values, vectors) = largest(&Mat::from_fn(p, p, |i, j| r[(i, j)] / (roots[i] * roots[j])))?;
        let value = values[k..].iter().map(|v| v - v.max(1e-300).ln() - 1.0).sum();
        let slopes = (0..p).map(|i| (k..p).map(|m| (1.0 - values[m]) * vectors[(i, m)].powi(2)).sum()).collect();
        Ok(At { value, slopes, values, vectors })
    };
    let low = LEAST.ln();
    let start = 1.0 - 0.5 * k as f64 / p as f64;
    let mut own: Vec<f64> = smc.iter().map(|s| ((1.0 - s) * start).clamp(LEAST, 1.0).ln()).collect();
    let mut now = at(&own)?;
    let (mut rounds, mut settled) = (0, false);
    while rounds < ROUNDS {
        progress.check()?;
        rounds += 1;
        // Those at the lowest value that would go on below it stay there.
        let free: Vec<usize> = (0..p).filter(|i| own[*i] > low || now.slopes[*i] < 0.0).collect();
        if free.iter().all(|i| now.slopes[*i].abs() < 1e-10) {
            settled = true;
            break;
        }
        let curve = Mat::from_fn(free.len(), free.len(), |a, b| {
            let (i, j) = (free[a], free[b]);
            let both: f64 = (k..p).map(|m| now.vectors[(i, m)] * now.vectors[(j, m)]).sum();
            both * both + if a == b { 1e-10 } else { 0.0 }
        });
        let slopes: Vec<f64> = free.iter().map(|i| now.slopes[*i]).collect();
        let step = Cholesky::new(&curve).map_or_else(|| slopes.clone(), |h| h.solve(&slopes));
        let longest = step.iter().fold(0.0f64, |m, s| m.max(s.abs()));
        let mut size = (2.0 / longest).min(1.0);
        let mut better = false;
        for _ in 0..40 {
            let mut next = own.clone();
            free.iter().zip(&step).for_each(|(i, s)| next[*i] = (own[*i] - size * s).clamp(low, 0.0));
            let found = at(&next)?;
            if found.value <= now.value {
                better = found.value < now.value;
                (own, now) = (next, found);
                break;
            }
            size /= 2.0;
        }
        if !better {
            settled = now.slopes.iter().zip(&own).all(|(s, o)| s.abs() < 1e-6 || *o <= low);
            break;
        }
    }
    let loadings = Mat::from_fn(p, k, |i, c| (own[i] / 2.0).exp() * now.vectors[(i, c)] * (now.values[c] - 1.0).max(0.0).sqrt());
    Ok(Extracted { loadings, rounds, settled, left: Some(now.value) })
}

/// Turns factors, two at a time, until each is as clear as it can be (Kaiser).
fn orthogonal(loadings: &Mat, general: bool) -> Mat {
    let (p, k) = (loadings.rows, loadings.columns);
    let sizes: Vec<f64> = (0..p).map(|i| loadings.row(i).iter().map(|l| l * l).sum::<f64>().sqrt().max(1e-300)).collect();
    let mut a = Mat::from_fn(p, k, |i, c| loadings[(i, c)] / sizes[i]);
    for _ in 0..1000 {
        let mut most = 0.0f64;
        for x in 0..k {
            for y in x + 1..k {
                let (mut u_all, mut v_all, mut c, mut d) = (0.0, 0.0, 0.0, 0.0);
                for i in 0..p {
                    let (u, v) = (a[(i, x)].powi(2) - a[(i, y)].powi(2), 2.0 * a[(i, x)] * a[(i, y)]);
                    u_all += u;
                    v_all += v;
                    c += u * u - v * v;
                    d += 2.0 * u * v;
                }
                let less = if general { 0.0 } else { 1.0 / p as f64 };
                let angle = (d - 2.0 * u_all * v_all * less).atan2(c - (u_all * u_all - v_all * v_all) * less) / 4.0;
                if angle.abs() < 1e-12 {
                    continue;
                }
                most = most.max(angle.abs());
                let (sin, cos) = angle.sin_cos();
                for i in 0..p {
                    let (l, m) = (a[(i, x)], a[(i, y)]);
                    a[(i, x)] = l * cos + m * sin;
                    a[(i, y)] = m * cos - l * sin;
                }
            }
        }
        if most < 1e-10 {
            break;
        }
    }
    Mat::from_fn(p, k, |i, c| a[(i, c)] * sizes[i])
}

/// Raises loadings to the fourth power, and looks for factors that come close
/// to that (Hendrickson and White). Gives loadings and correlations of factors.
fn promax(loadings: &Mat) -> Option<(Mat, Mat)> {
    let goal = Mat::from_fn(loadings.rows, loadings.columns, |i, c| loadings[(i, c)] * loadings[(i, c)].abs().powi(3));
    let turned = loadings.turned();
    let u = inverse(&turned.times(loadings))?.times(&turned.times(&goal));
    let d = inverse(&u.turned().times(&u))?;
    let u = Mat::from_fn(u.rows, u.columns, |i, c| u[(i, c)] * d[(c, c)].sqrt());
    Some((loadings.times(&u), inverse(&u.turned().times(&u))?))
}

/// Direct oblimin with gamma 0, by projected gradients (Jennrich).
fn oblimin(loadings: &Mat) -> Option<(Mat, Mat)> {
    let (p, k) = (loadings.rows, loadings.columns);
    let sizes: Vec<f64> = (0..p).map(|i| loadings.row(i).iter().map(|l| l * l).sum::<f64>().sqrt().max(1e-300)).collect();
    let a = Mat::from_fn(p, k, |i, c| loadings[(i, c)] / sizes[i]);
    // How mixed the loadings are, and which way that changes.
    let of = |l: &Mat| {
        let others = Mat::from_fn(p, k, |i, c| l.row(i).iter().enumerate().filter(|(j, _)| *j != c).map(|(_, v)| v * v).sum());
        let value: f64 = (0..p).map(|i| (0..k).map(|c| l[(i, c)].powi(2) * others[(i, c)]).sum::<f64>()).sum::<f64>() / 4.0;
        (value, Mat::from_fn(p, k, |i, c| l[(i, c)] * others[(i, c)]))
    };
    let slope = |l: &Mat, by: &Mat, back: &Mat| {
        let all = l.turned().times(by).times(back);
        Mat::from_fn(k, k, |i, j| -all[(j, i)])
    };
    let mut t = Mat::from_fn(k, k, |i, j| f64::from(u8::from(i == j)));
    let mut l = a.clone();
    let (mut value, by) = of(&l);
    let (mut g, mut size) = (slope(&l, &by, &t), 1.0);
    for _ in 0..20_000 {
        let along: Vec<f64> = (0..k).map(|c| (0..k).map(|i| t[(i, c)] * g[(i, c)]).sum()).collect();
        let step = Mat::from_fn(k, k, |i, c| g[(i, c)] - t[(i, c)] * along[c]);
        let steep = (0..k).flat_map(|i| step.row(i).to_vec()).map(|v| v * v).sum::<f64>().sqrt();
        if steep < 1e-9 {
            break;
        }
        size *= 2.0;
        let mut moved = false;
        for _ in 0..40 {
            let x = Mat::from_fn(k, k, |i, c| t[(i, c)] - size * step[(i, c)]);
            let long: Vec<f64> = (0..k).map(|c| (0..k).map(|i| x[(i, c)].powi(2)).sum::<f64>().sqrt()).collect();
            let next = Mat::from_fn(k, k, |i, c| x[(i, c)] / long[c]);
            if let Some(back) = general_inverse(&next) {
                let turned = a.times(&back.turned());
                let (found, by) = of(&turned);
                if value - found > 0.5 * steep * steep * size {
                    (t, l, value, g) = (next, turned, found, slope(&a.times(&back.turned()), &by, &back));
                    moved = true;
                    break;
                }
            }
            size /= 2.0;
        }
        if !moved {
            break;
        }
    }
    Some((Mat::from_fn(p, k, |i, c| l[(i, c)] * sizes[i]), t.turned().times(&t)))
}

/// The inverse of a matrix that isn't symmetric.
fn general_inverse(m: &Mat) -> Option<Mat> {
    let t = m.turned();
    Some(inverse(&t.times(m))?.times(&t))
}

/// Everything but the weights, from correlations.
pub(crate) fn one_factor(r: &Mat, progress: &Progress) -> Result<Vec<f64>, String> {
    let smc = squared(r).ok_or("Some of these variables can be worked out from the others.")?;
    let found = maximum_likelihood(r, &smc, 1, progress)?;
    let turn = if (0..r.rows).map(|i| found.loadings[(i, 0)]).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
    Ok((0..r.rows).map(|i| turn * found.loadings[(i, 0)]).collect())
}

/// How much of each variable the others explain.
pub(crate) fn squared(r: &Mat) -> Option<Vec<f64>> {
    Cholesky::new(r)?;
    let i = inverse(r)?;
    Some((0..r.rows).map(|v| 1.0 - 1.0 / i[(v, v)]).collect())
}

fn read(data: &Data, rows: &Rows, how: &FindFactors, progress: &Progress) -> Result<(Table, Cross, Mat), String> {
    how.complete()?;
    let table = Table::read(data, rows, &how.variables, &[], progress)?;
    let p = how.variables.len();
    if table.rows() <= p {
        return Err(format!("Only {} all answers, which is too few for {p} variables.", count(table.rows(), "row has", "rows have")));
    }
    let cross = Cross::new(&table.numbers.iter().map(Vec::as_slice).collect::<Vec<_>>(), true);
    if let Some(same) = (0..p).find(|i| !(cross.products[(*i, *i)] > 0.0)) {
        return Err(format!("{} has the same value in all rows that can be used. Take it out.", how.variables[same]));
    }
    if let Some(at) = cross.too_much(&(0..p).collect::<Vec<_>>()) {
        return Err(format!("{} can be worked out from the variables before it. Take it out.", how.variables[at]));
    }
    let r = cross.products.correlations().ok_or("The correlations can't be worked out.")?;
    Ok((table, cross, r))
}

pub fn find_factors(data: &Data, rows: &Rows, how: &FindFactors, progress: &Progress) -> Result<Factors, String> {
    let (table, cross, r) = read(data, rows, how, progress)?;
    let (n, p) = (table.rows() as f64, how.variables.len());
    let back = inverse(&r).ok_or("Some of these variables can be worked out from the others. Take one of them out.")?;
    let smc: Vec<f64> = (0..p).map(|v| 1.0 - 1.0 / back[(v, v)]).collect();

    // What variables have in common, against what only two of them share.
    let sums = |i: usize| (0..p).filter(|j| *j != i).fold((0.0, 0.0), |(all, own), j| (all + r[(i, j)].powi(2), own + back[(i, j)].powi(2) / (back[(i, i)] * back[(j, j)])));
    let each: Vec<(f64, f64)> = (0..p).map(sums).collect();
    let (all, own) = each.iter().fold((0.0, 0.0), |(a, b), (c, d)| (a + c, b + d));
    let halves = Cholesky::new(&r).ok_or("Some of these variables can be worked out from the others. Take one of them out.")?;
    let (k, pairs) = (p as f64, (p * (p - 1) / 2) as f64);
    let value = -(n - 1.0 - (2.0 * k + 5.0) / 6.0) * halves.log_determinant();
    let bartlett = Checked { value, freedom: [pairs, 0.0], p: chi2_above(value, pairs) };

    let (values, vectors) = largest(&r)?;
    progress.begin(u64::from(RANDOM));
    let random = chance(table.rows(), p, progress)?;
    let most = if how.extraction == Extraction::Components { p } else { p - 1 };
    let kept = match how.keep {
        Keep::Fixed => how.number as usize,
        Keep::Kaiser => values.iter().filter(|v| **v > 1.0).count(),
        Keep::Parallel => values.iter().zip(&random).take_while(|(v, r)| v > r).count(),
    }
    .clamp(1, most);

    let found = match how.extraction {
        Extraction::PrincipalAxis => principal_axis(&r, &smc, kept, progress)?,
        Extraction::MaximumLikelihood => maximum_likelihood(&r, &smc, kept, progress)?,
        Extraction::Components => Extracted { loadings: Mat::from_fn(p, kept, |i, c| vectors[(i, c)] * values[c].max(0.0).sqrt()), rounds: 1, settled: true, left: None },
    };
    let first = (0..kept).map(|c| (0..p).map(|i| found.loadings[(i, c)].powi(2)).sum()).collect();
    let shared: Vec<f64> = (0..p).map(|i| found.loadings.row(i).iter().map(|l| l * l).sum()).collect();
    let over = (0..p).filter(|i| how.extraction != Extraction::Components && shared[*i] >= 1.0 - LEAST * 1.0001).collect();

    let impossible = "The factors can't be turned this way. Choose another rotation.";
    let clear = if how.rotation == Rotation::None || kept == 1 { found.loadings.clone() } else { orthogonal(&found.loadings, how.rotation == Rotation::Quartimax) };
    let (turned, between) = match how.rotation {
        Rotation::Promax if kept > 1 => promax(&clear).map(|(l, b)| (l, Some(b))).ok_or(impossible)?,
        Rotation::Oblimin if kept > 1 => oblimin(&clear).map(|(l, b)| (l, Some(b))).ok_or(impossible)?,
        _ => (clear, None),
    };
    // The factor that explains most comes first, and most of its loadings are positive.
    let worth = |c: usize| (0..p).map(|i| turned[(i, c)] * between.as_ref().map_or(turned[(i, c)], |b| (0..kept).map(|d| b[(c, d)] * turned[(i, d)]).sum())).sum::<f64>();
    let explained: Vec<f64> = (0..kept).map(worth).collect();
    let mut order: Vec<usize> = (0..kept).collect();
    order.sort_by(|a, b| explained[*b].total_cmp(&explained[*a]).then(a.cmp(b)));
    let sign: Vec<f64> = order.iter().map(|c| if (0..p).map(|i| turned[(i, *c)]).sum::<f64>() < 0.0 { -1.0 } else { 1.0 }).collect();
    let loadings = Mat::from_fn(p, kept, |i, c| sign[c] * turned[(i, order[c])]);
    let between = between.map(|b| Mat::from_fn(kept, kept, |i, j| sign[i] * sign[j] * b[(order[i], order[j])]));
    let structure = between.as_ref().map(|b| loadings.times(b));

    let implied = structure.as_ref().unwrap_or(&loadings).times(&loadings.turned());
    let residual = ((0..p).flat_map(|i| (0..i).map(move |j| (i, j))).map(|at| (r[at] - implied[at]).powi(2)).sum::<f64>() / pairs).sqrt();
    let fit = found.left.and_then(|left| {
        let m = kept as f64;
        let free = ((k - m).powi(2) - k - m) / 2.0;
        (free > 0.0).then(|| {
            let chi2 = (n - 1.0 - (2.0 * k + 5.0) / 6.0 - 2.0 * m / 3.0) * left;
            let (own, none) = (chi2 / free, bartlett.value / pairs);
            FactorFit {
                chi2: Checked { value: chi2, freedom: [free, 0.0], p: chi2_above(chi2, free) },
                rmsea: ((chi2 - free).max(0.0) / (free * (n - 1.0))).sqrt(),
                tli: (none - own) / (none - 1.0),
                bic: chi2 - free * n.ln(),
            }
        })
    });
    Ok(Factors {
        rows: table.rows(),
        left_out: table.left_out,
        deviations: (0..p).map(|i| (cross.products[(i, i)] / (n - 1.0)).sqrt()).collect(),
        means: cross.centres,
        kmo: all / (all + own),
        adequacy: each.iter().map(|(a, b)| a / (a + b)).collect(),
        bartlett,
        values,
        random,
        weights: back.times(structure.as_ref().unwrap_or(&loadings)),
        explained: order.iter().map(|c| explained[*c]).collect(),
        loadings,
        structure,
        between,
        shared,
        first,
        residual,
        fit,
        rounds: found.rounds,
        settled: found.settled,
        over,
        correlations: r,
    })
}

/// The scores of each factor (regression method), and the rows they are for.
pub fn factor_values(data: &Data, rows: &Rows, how: &FindFactors, progress: &Progress) -> Result<(Rows, Vec<Vec<f64>>), String> {
    let found = find_factors(data, rows, how, progress)?;
    let table = Table::read(data, rows, &how.variables, &[], progress)?;
    let one = |c: usize| {
        let row = |place: usize| (0..found.weights.rows).map(|v| (table.numbers[v][place] - found.means[v]) / found.deviations[v] * found.weights[(v, c)]).sum();
        (0..table.rows()).into_par_iter().map(row).collect()
    };
    Ok((table.used.clone(), (0..found.weights.columns).map(one).collect()))
}
