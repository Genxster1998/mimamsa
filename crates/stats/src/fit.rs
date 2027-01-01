//! How well a model reproduces the correlations of its indicators.

use crate::matrix::{Cholesky, Mat, eigen};
use crate::plan::Plan;
use crate::pls::Estimate;

/// How far the correlations are from those that a model implies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fit {
    pub srmr: f64,
    pub d_uls: f64,
    pub d_g: f64,
    pub chi2: f64,
    pub nfi: f64,
}

impl Fit {
    pub(crate) fn numbers(&self) -> [f64; 3] {
        [self.srmr, self.d_uls, self.d_g]
    }
}

/// The correlations of the indicators, construct after construct.
pub(crate) fn observed(plan: &Plan, r: &Mat) -> Mat {
    let places = plan.items.concat();
    r.pick(&places, &places)
}

/// The correlations of the indicators that the model implies. In the
/// saturated model, all constructs go together as they do in the data. In the
/// estimated one, only as the paths say. Products are left out.
pub(crate) fn implied(plan: &Plan, estimate: &Estimate, observed: &Mat, saturated: bool) -> Option<Mat> {
    let count = plan.constructs();
    let found = &estimate.correlations;
    let mut c = found.clone();
    if !saturated {
        let mut done: Vec<usize> = (0..count).filter(|c| plan.plain_before(*c).is_empty()).collect();
        for &to in plan.order.iter().filter(|c| !plan.plain_before(**c).is_empty()) {
            let on = plan.plain_before(to);
            let b = Cholesky::new(&found.pick(&on, &on))?.solve(&on.iter().map(|o| found[(*o, to)]).collect::<Vec<_>>());
            for &other in &done {
                let sum: f64 = on.iter().zip(&b).map(|(o, b)| c[(*o, other)] * b).sum();
                (c[(to, other)], c[(other, to)]) = (sum, sum);
            }
            // What the paths leave unexplained in the data stays unexplained.
            let rest = 1.0 - on.iter().zip(&b).map(|(o, b)| found[(*o, to)] * b).sum::<f64>();
            c[(to, to)] = rest + on.iter().zip(&b).map(|(o, b)| c[(*o, to)] * b).sum::<f64>();
            done.push(to);
        }
        (0..count).for_each(|i| c[(i, i)] = 1.0);
    }
    let owner: Vec<(usize, usize)> = (0..count).flat_map(|c| (0..plan.items[c].len()).map(move |i| (c, i))).collect();
    Some(Mat::from_fn(owner.len(), owner.len(), |i, j| {
        let ((a, x), (b, y)) = (owner[i], owner[j]);
        if i == j {
            1.0
        } else if a == b && !plan.reflective[a] {
            // A formative construct says nothing about why its indicators go together.
            observed[(i, j)]
        } else {
            estimate.loadings[a][x] * c[(a, b)] * estimate.loadings[b][y]
        }
    }))
}

/// Compares the two. What can't be worked out is NaN.
pub(crate) fn compare(observed: &Mat, implied: &Mat, cases: f64, quick: bool) -> Fit {
    let p = observed.rows as f64;
    let squares: f64 = (0..observed.rows).flat_map(|i| (0..i).map(move |j| (i, j))).map(|at| (observed[at] - implied[at]).powi(2)).sum();
    let mut fit = Fit { srmr: (squares / (p * (p + 1.0) / 2.0)).sqrt(), d_uls: squares, d_g: f64::NAN, chi2: f64::NAN, nfi: f64::NAN };
    let Some(s) = Cholesky::new(observed) else { return fit };
    if let Some((values, _)) = eigen(&s.over(implied))
        && values.iter().all(|v| *v > 0.0)
    {
        // With logarithms to the base of 10, as SmartPLS and cSEM have it.
        fit.d_g = 0.5 * values.iter().map(|v| v.log10().powi(2)).sum::<f64>();
    }
    if !quick && let Some(sigma) = Cholesky::new(implied) {
        let inverse = sigma.inverse();
        let trace: f64 = (0..observed.rows).map(|i| observed.row(i).iter().zip(inverse.row(i)).map(|(a, b)| a * b).sum::<f64>()).sum();
        let off = sigma.log_determinant() + trace - s.log_determinant() - p;
        fit.chi2 = (cases - 1.0) * off;
        fit.nfi = 1.0 - off / -s.log_determinant();
    }
    fit
}

/// The fit of the saturated and of the estimated model.
pub fn fit(plan: &Plan, estimate: &Estimate, correlations: &Mat, cases: usize) -> [Fit; 2] {
    let s = observed(plan, correlations);
    [true, false].map(|saturated| {
        let nothing = Fit { srmr: f64::NAN, d_uls: f64::NAN, d_g: f64::NAN, chi2: f64::NAN, nfi: f64::NAN };
        implied(plan, estimate, &s, saturated).map_or(nothing, |i| compare(&s, &i, cases as f64, false))
    })
}
