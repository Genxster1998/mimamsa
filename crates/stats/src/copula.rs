//! Gaussian copulas: terms that stand for what a construct and its cause share
//! without the model saying why. They only work if the cause isn't normally
//! distributed. After Liengaard, Becker, Bennedsen, Heiler, Taylor and Ringle
//! (2025), "Dealing with regression models' endogeneity by means of an
//! adjusted estimator for the Gaussian copula approach".

use crate::chance::{normal, normal_quantile};
use crate::matrix::{Cholesky, Mat};
use crate::plan::Plan;

/// Where each score would be if they were normally distributed in the same
/// order. Rows that don't count get 0. `None` if there are at most two
/// different scores.
fn placed(scores: &[f64], counts: Option<&[f64]>) -> Option<Vec<f64>> {
    let count = |i: u32| counts.map_or(1.0, |c| c[i as usize]);
    let mut order: Vec<u32> = (0..scores.len() as u32).filter(|i| count(*i) > 0.0).collect();
    order.sort_unstable_by(|a, b| scores[*a as usize].total_cmp(&scores[*b as usize]));
    let n: f64 = order.iter().map(|i| count(*i)).sum();
    let (mut out, mut below, mut different) = (vec![0.0; scores.len()], 0.0, 0);
    // The same answers can give scores that differ in the last digits.
    for same in order.chunk_by(|a, b| scores[*b as usize] - scores[*a as usize] < 1e-9) {
        different += 1;
        below += same.iter().map(|i| count(*i)).sum::<f64>();
        let at = normal_quantile(1.0 / (2.0 * n) + (n - 1.0) / n * (below / n));
        same.iter().for_each(|i| out[*i as usize] = at);
    }
    (different > 2).then_some(out)
}

/// What one cause shares with what it leads to. `on` are all causes that are
/// spread widely enough to have a copula, as they were placed.
fn term(on: &[(usize, &Vec<f64>)], from: usize, rows: usize, counts: Option<&[f64]>) -> Option<Vec<f64>> {
    let at = on.iter().position(|(c, _)| *c == from)?;
    let count = |i: usize| counts.map_or(1.0, |c| c[i]);
    let n: f64 = (0..rows).map(count).sum();
    let means: Vec<f64> = on.iter().map(|(_, c)| c.iter().enumerate().map(|(i, c)| count(i) * c).sum::<f64>() / n).collect();
    let between = Mat::from_fn(on.len(), on.len(), |a, b| {
        let ((a, x), (b, y)) = ((means[a], on[a].1), (means[b], on[b].1));
        x.iter().zip(y).enumerate().map(|(i, (x, y))| count(i) * (x - a) * (y - b)).sum::<f64>() / (n - 1.0)
    });
    let mut own = vec![0.0; on.len()];
    own[at] = 1.0;
    let weights = Cholesky::new(&between)?.solve(&own);
    let mut out = vec![0.0; rows];
    for (weight, (_, c)) in weights.iter().zip(on) {
        out.iter_mut().zip(*c).for_each(|(o, c)| *o += weight * c);
    }
    Some(out)
}

/// The copulas of some of these columns, which explain something together.
/// Nothing for one with too few different values.
pub(crate) fn of_columns(columns: &[&[f64]], some: &[usize], counts: Option<&[u8]>) -> Vec<Option<Vec<f64>>> {
    let counts: Option<Vec<f64>> = counts.map(|c| c.iter().map(|c| f64::from(*c)).collect());
    let known: Vec<Option<Vec<f64>>> = columns.iter().map(|c| placed(c, counts.as_deref())).collect();
    let on: Vec<(usize, &Vec<f64>)> = known.iter().enumerate().filter_map(|(i, c)| Some((i, c.as_ref()?))).collect();
    some.iter().map(|from| term(&on, *from, columns[*from].len(), counts.as_deref())).collect()
}

/// The copulas of a plan, one list for each, from the scores of all constructs.
pub(crate) fn terms(plan: &Plan, scores: &[Vec<f64>], counts: Option<&[f64]>) -> Vec<Vec<f64>> {
    let rows = scores.first().map_or(0, Vec::len);
    let mut known: Vec<Option<Option<Vec<f64>>>> = vec![None; scores.len()];
    let one = |copula: &crate::plan::Copula| {
        let on = plan.plain_before(copula.to);
        for c in &on {
            known[*c].get_or_insert_with(|| placed(&scores[*c], counts));
        }
        // With all causes that are spread widely enough to have one.
        let on: Vec<(usize, &Vec<f64>)> = on.iter().filter_map(|c| Some((*c, known[*c].as_ref()?.as_ref()?))).collect();
        term(&on, copula.from, rows, counts).unwrap_or_else(|| vec![0.0; rows])
    };
    plan.copulas.iter().map(one).collect()
}

/// How far scores are from being normally distributed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Normality {
    /// The Cramér–von Mises statistic.
    pub w: f64,
    pub p: f64,
    pub skewness: f64,
    /// 0 for a normal distribution.
    pub kurtosis: f64,
}

/// Tests scores with Cramér and von Mises, where mean and spread come from the
/// scores themselves (Stephens).
pub fn normality(scores: &[f64]) -> Normality {
    let n = scores.len() as f64;
    let mean = scores.iter().sum::<f64>() / n;
    let power = |p: i32| scores.iter().map(|s| (s - mean).powi(p)).sum::<f64>() / n;
    let (two, three, four) = (power(2), power(3), power(4));
    let deviation = (two * n / (n - 1.0)).sqrt();
    let mut sorted = scores.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let off = |(i, s): (usize, &f64)| (normal((s - mean) / deviation) - (2.0 * i as f64 + 1.0) / (2.0 * n)).powi(2);
    let w = 1.0 / (12.0 * n) + sorted.iter().enumerate().map(off).sum::<f64>();
    let x = (1.0 + 0.5 / n) * w;
    let p = if x < 0.0275 {
        1.0 - (-13.953 + 775.5 * x - 12542.61 * x * x).exp()
    } else if x < 0.051 {
        1.0 - (-5.903 + 179.546 * x - 1515.29 * x * x).exp()
    } else if x < 0.092 {
        (0.886 - 31.62 * x + 10.897 * x * x).exp()
    } else if x < 1.1 {
        (1.111 - 34.242 * x + 12.832 * x * x).exp()
    } else {
        0.0
    };
    Normality { w, p, skewness: three / two.powf(1.5), kurtosis: four / (two * two) - 3.0 }
}
