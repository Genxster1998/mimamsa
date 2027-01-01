//! Generalized structured component analysis (GSCA; Hwang and Takane): weights
//! that explain all indicators and constructs together as well as possible,
//! and how well they do that.
//!
//! Where PLS-SEM looks at each construct and its neighbours, this makes the
//! unexplained variance of everything as small as it can be. Weights, and
//! loadings and paths, are found by turns (alternating least squares).

use crate::matrix::{Cholesky, Mat};
use crate::plan::{Plan, Weights};
use crate::pls::{Estimate, Pls, Scored, regress, same, scaled, score_of};

/// The reflective constructs that each variable belongs to. Formative ones
/// don't explain their indicators.
fn owners(plan: &Plan) -> Vec<Vec<usize>> {
    let mut owners = vec![Vec::new(); plan.variables.len()];
    for c in (0..plan.constructs()).filter(|c| plan.reflective[*c]) {
        plan.items[c].iter().for_each(|v| owners[*v].push(c));
    }
    owners
}

/// What explains each variable: a loading for each of its owners, and the
/// explained variance.
fn explained(plan: &Plan, owners: &[Vec<usize>], cross: &Mat, between: &Mat) -> Result<Vec<(Vec<f64>, f64)>, String> {
    let one = |(v, of): (usize, &Vec<usize>)| match of[..] {
        [] => Ok((Vec::new(), 0.0)),
        [c] => Ok((vec![cross[(v, c)]], cross[(v, c)].powi(2))),
        _ => {
            let with: Vec<f64> = of.iter().map(|c| cross[(v, *c)]).collect();
            let solver = Cholesky::new(&between.pick(of, of)).ok_or_else(|| format!("The constructs that {} belongs to are made up of each other.", plan.variables[v]))?;
            let b = solver.solve(&with);
            let whole = b.iter().zip(&with).map(|(b, w)| b * w).sum();
            Ok((b, whole))
        }
    };
    owners.iter().enumerate().map(one).collect()
}

/// The paths between the constructs, from rows to columns. Products don't
/// shape weights.
fn paths(plan: &Plan, between: &Mat) -> Result<Mat, String> {
    let count = plan.constructs();
    let mut all = Mat::zeros(count, count);
    for to in 0..count {
        let on = plan.plain_before(to);
        let (b, ..) = regress(between, &on, to).ok_or_else(|| same(plan, to))?;
        on.iter().zip(b).for_each(|(from, b)| all[(*from, to)] = b);
    }
    Ok(all)
}

/// Finds the weights.
pub(crate) fn weigh(plan: &Plan, how: &Pls, r: &Mat) -> Result<Scored, String> {
    let count = plan.constructs();
    let blocks: Vec<Mat> = plan.items.iter().map(|items| r.pick(items, items)).collect();
    let solvers = (0..count)
        .map(|c| Cholesky::new(&blocks[c]).ok_or_else(|| format!("The indicators of {} are made up of each other, so their weights can't be told apart. Take one of them out.", plan.names[c])));
    let solvers = solvers.collect::<Result<Vec<_>, String>>()?;
    let mut weights = (0..count).map(|c| scaled(plan, c, &blocks[c], vec![1.0; plan.items[c].len()])).collect::<Result<Vec<_>, _>>()?;
    let owners = owners(plan);
    let limit = 10f64.powi(-(how.stop.clamp(1, 12) as i32));
    let (mut cross, mut between) = score_of(plan, &weights, r);
    for round in 1..=how.iterations {
        let loadings = explained(plan, &owners, &cross, &between)?;
        let loading = |v: usize, c: usize| owners[v].iter().position(|o| *o == c).map_or(0.0, |at| loadings[v].0[at]);
        let b = paths(plan, &between)?;
        let mut change = 0.0;
        for c in (0..count).filter(|c| plan.weights[*c] != Weights::Same && plan.items[*c].len() > 1) {
            // How much the score should be like each other one: as both lead
            // to one another, but not for what the other explains already.
            let pull = |k: usize| {
                let paths: f64 = (0..count).map(|t| b[(k, t)] * b[(c, t)]).sum();
                let shared: f64 = if plan.reflective[c] && plan.reflective[k] { plan.items[c].iter().map(|v| loading(*v, c) * loading(*v, k)).sum() } else { 0.0 };
                b[(k, c)] + b[(c, k)] - paths - shared
            };
            let near: Vec<(usize, f64)> = (0..count).filter(|k| *k != c).map(|k| (k, pull(k))).filter(|(_, p)| *p != 0.0).collect();
            if near.is_empty() && !plan.reflective[c] {
                continue;
            }
            let like = |(at, v): (usize, &usize)| {
                let own: f64 = if plan.reflective[c] { plan.items[c].iter().enumerate().map(|(i, o)| blocks[c][(at, i)] * loading(*o, c)).sum() } else { 0.0 };
                own + near.iter().map(|(k, p)| cross[(*v, *k)] * p).sum::<f64>()
            };
            let with: Vec<f64> = plan.items[c].iter().enumerate().map(like).collect();
            let new = scaled(plan, c, &blocks[c], solvers[c].solve(&with))?;
            change += weights[c].iter().zip(&new).map(|(a, b)| (a - b).abs()).sum::<f64>();
            weights[c] = new;
            // The next ones already go by it.
            for v in 0..r.rows {
                cross[(v, c)] = plan.items[c].iter().zip(&weights[c]).map(|(i, w)| r[(v, *i)] * w).sum();
            }
        }
        (cross, between) = score_of(plan, &weights, r);
        if change < limit {
            return Ok(Scored { iterations: round, settled: true, weights, cross, between });
        }
    }
    Ok(Scored { iterations: how.iterations, settled: false, weights, cross, between })
}

/// How well GSCA explains the data.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Explained {
    /// How much of the variance of all indicators and constructs is explained (FIT).
    pub all: f64,
    /// The same for the number of weights, loadings and paths (AFIT).
    pub adjusted: f64,
    /// Of the indicators (FIT_M), and of the constructs (FIT_S).
    pub indicators: f64,
    pub constructs: f64,
    /// How close the implied correlations are to those in the data.
    pub gfi: f64,
    pub srmr: f64,
    /// So many numbers were estimated.
    pub numbers: usize,
}

/// The fit of a model whose weights are those of GSCA.
pub fn explained_by(plan: &Plan, e: &Estimate, r: &Mat, cases: usize) -> Result<Explained, String> {
    let (count, own) = (plan.constructs(), plan.variables.len());
    let owners = owners(plan);
    let (cross, between) = score_of(plan, &e.weights, r);
    let loadings = explained(plan, &owners, &cross, &between)?;
    let indicators: f64 = loadings.iter().map(|(_, r2)| r2).sum();
    let constructs: f64 = e.r2.iter().filter(|v| v.is_finite()).sum();
    let all = (indicators + constructs) / (own + count) as f64;
    let numbers = plan.items.iter().map(Vec::len).sum::<usize>() + owners.iter().map(Vec::len).sum::<usize>() + plan.before.iter().map(Vec::len).sum::<usize>();
    let whole = cases as f64 * own as f64;
    let mut found = Explained {
        all,
        adjusted: 1.0 - (1.0 - all) * whole / (whole - numbers as f64),
        indicators: indicators / own as f64,
        constructs: constructs / count as f64,
        gfi: f64::NAN,
        srmr: f64::NAN,
        numbers,
    };
    if let Some(sigma) = implied(plan, &owners, &loadings, &paths(plan, &between)?, &e.weights, r) {
        let each = || (0..own).flat_map(|i| (0..own).map(move |j| (i, j)));
        found.gfi = 1.0 - each().map(|at| (r[at] - sigma[at]).powi(2)).sum::<f64>() / each().map(|at| r[at].powi(2)).sum::<f64>();
        let off: f64 = each().filter(|(i, j)| j < i).map(|(i, j)| (r[(i, j)] - sigma[(i, j)] / (sigma[(i, i)] * sigma[(j, j)]).sqrt()).powi(2)).sum();
        found.srmr = (off / (own * (own + 1)) as f64 * 2.0).sqrt();
    }
    Ok(found)
}

/// The correlations that the model implies if what it leaves unexplained has
/// nothing in common. None if it says too little.
fn implied(plan: &Plan, owners: &[Vec<usize>], loadings: &[(Vec<f64>, f64)], b: &Mat, weights: &[Vec<f64>], r: &Mat) -> Option<Mat> {
    let (count, own) = (plan.constructs(), r.rows);
    let mut w = Mat::zeros(own, count);
    for c in 0..count {
        plan.items[c].iter().zip(&weights[c]).for_each(|(v, one)| w[(*v, c)] += one);
    }
    // What is left of each variable and construct, by the variables.
    let mut left = Mat::from_fn(own, own + count, |v, t| if t < own { f64::from(v == t) } else { w[(v, t - own)] - (0..count).map(|c| w[(v, c)] * b[(c, t - own)]).sum::<f64>() });
    for (t, (of, (loadings, _))) in owners.iter().zip(loadings).enumerate() {
        for v in 0..own {
            left[(v, t)] -= of.iter().zip(loadings).map(|(c, l)| w[(v, *c)] * l).sum::<f64>();
        }
    }
    let turned = left.turned();
    let with = r.times(&left);
    let spread: Vec<f64> = (0..own + count).map(|t| (0..own).map(|v| left[(v, t)] * with[(v, t)]).sum()).collect();
    let middle = Mat::from_fn(own, own + count, |v, t| left[(v, t)] * spread[t]).times(&turned);
    let inverse = Cholesky::new(&left.times(&turned))?.inverse();
    Some(inverse.times(&middle).times(&inverse)).filter(Mat::is_finite)
}
