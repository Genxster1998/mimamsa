//! How much each covariance counts, and how much it varies from sample to
//! sample if nothing is supposed about how the answers are distributed.
//!
//! Covariances stand in lists here: first the means if they matter, then the
//! half of the matrix below the diagonal, row after row.

use mimamsa_data::Progress;
use rayon::prelude::*;

use super::Estimator;
use super::solve::{Known, State, Turn, changes};
use crate::matrix::{Cholesky, Mat};
use crate::sample::{BLOCK, Sample, dot};

/// With more indicators than this, how all pairs of covariances vary together
/// takes too much memory.
const INDICATORS: usize = 100;
/// How many rows are multiplied at a time.
const ROWS: usize = BLOCK * 4;

/// What the distances between the data and a model are weighed by.
pub(crate) enum Weigh {
    /// How sure the covariances are under the model (maximum likelihood).
    Implied,
    /// How sure they are as they stand in the data, with their inverse.
    Observed(Cholesky, Mat),
    /// Each by itself. These are the roots of the weights.
    Each(Vec<f64>),
    /// By how all of them vary together.
    Whole(Cholesky),
}

/// Turns a list of covariances into one whose squares add up to the distance.
pub(crate) enum Even<'a> {
    Pairs(&'a Cholesky),
    Each(&'a [f64]),
    Whole(&'a Cholesky),
}

impl<'a> Even<'a> {
    /// For maximum likelihood, it depends on what is implied.
    pub fn of(known: &'a Known, state: Option<&'a State>) -> Option<Self> {
        match &known.weigh {
            Weigh::Implied => state.map(|s| Self::Pairs(&s.solver)),
            Weigh::Observed(solver, _) => Some(Self::Pairs(solver)),
            Weigh::Each(roots) => Some(Self::Each(roots)),
            Weigh::Whole(solver) => Some(Self::Whole(solver)),
        }
    }

    pub fn turn(&self, p: usize, means: bool, all: &mut [f64]) {
        match self {
            Self::Each(roots) => all.iter_mut().zip(*roots).for_each(|(a, r)| *a *= r),
            Self::Whole(solver) => solver.forward(all),
            Self::Pairs(solver) => {
                let (first, rest) = all.split_at_mut(if means { p } else { 0 });
                if means {
                    solver.forward(first);
                }
                let square = Mat::from_fn(p, p, |i, j| rest[at(i, j)]);
                let even = solver.over(&square);
                for i in 0..p {
                    for j in 0..=i {
                        rest[at(i, j)] = even[(i, j)] * if i == j { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                    }
                }
            }
        }
    }

    /// The same for both sides of a matrix, and the half where only the rows are turned.
    fn both(&self, p: usize, means: bool, a: &Mat) -> (Mat, Mat) {
        let half = |m: &Mat| {
            let rows: Vec<Vec<f64>> = (0..m.rows)
                .into_par_iter()
                .map(|i| {
                    let mut row = m.row(i).to_vec();
                    self.turn(p, means, &mut row);
                    row
                })
                .collect();
            Mat::from_fn(m.columns, m.rows, |i, j| rows[j][i])
        };
        let first = half(a);
        (half(&first), first)
    }
}

/// The place of a covariance in the list.
#[inline]
pub(crate) fn at(i: usize, j: usize) -> usize {
    let (i, j) = if i < j { (j, i) } else { (i, j) };
    i * (i + 1) / 2 + j
}

/// How far the data is from what is implied, or from nothing.
pub(crate) fn gaps(known: &Known, state: Option<&State>, means: bool) -> Vec<f64> {
    let p = known.covariances.rows;
    let mut out = Vec::with_capacity(changes(p, means));
    if means {
        out.extend((0..p).map(|i| known.means[i] - state.map_or(0.0, |s| s.implied_means[i])));
    }
    for i in 0..p {
        out.extend((0..=i).map(|j| known.covariances[(i, j)] - state.map_or(0.0, |s| s.implied[(i, j)])));
    }
    out
}

/// Adds how a number changes each covariance and mean.
pub(crate) fn changed(turn: &Turn, z: &Mat, means: bool, into: &mut [f64]) {
    let p = z.rows;
    let (first, rest) = into.split_at_mut(if means { p } else { 0 });
    if turn.shift != 0.0 {
        first.iter_mut().enumerate().for_each(|(i, o)| *o += turn.shift * z[(i, turn.mean)]);
    }
    for i in 0..p {
        for j in 0..=i {
            rest[at(i, j)] += turn.at(z, i, j);
        }
    }
}

/// How the covariances (and means) of the answers vary from sample to sample,
/// together, for one row (`Γ`).
#[derive(Clone)]
pub(crate) struct Varies(pub Mat);

impl Varies {
    pub fn of(sample: &Sample, estimator: Estimator, means: bool, progress: &Progress) -> Result<Self, String> {
        let (p, name) = (sample.means.len(), estimator.short());
        if !sample.has_rows() {
            return Err(format!("{name} needs rows of answers, and this data is a matrix. Choose maximum likelihood (ML) or generalized least squares (GLS)."));
        }
        if sample.gaps == mimamsa_data::Gaps::Pairwise && sample.missing > 0 {
            return Err(format!("{name} can't be calculated with pairwise deletion. Choose casewise deletion for missing answers."));
        }
        if p > INDICATORS {
            return Err(format!("{name} works for up to {INDICATORS} indicators, and the model has {p}. Choose maximum likelihood (ML) and bootstrap it."));
        }
        let size = changes(p, means);
        let (mut sums, mut two) = (vec![0.0; size], Mat::zeros(size, size));
        let (mut waiting, mut n) = (vec![0.0; p * ROWS], 0);
        let mut products = vec![0.0; size * ROWS];
        let mut add = |waiting: &[f64], n: usize| {
            multiply(waiting, p, means, n, &mut products);
            let column = |c: usize| &products[c * ROWS..][..n];
            sums.iter_mut().enumerate().for_each(|(c, s)| *s += column(c).iter().sum::<f64>());
            two.each_row().enumerate().for_each(|(i, row)| row[..=i].iter_mut().enumerate().for_each(|(j, sum)| *sum += dot(column(i), column(j))));
        };
        for part in 0..sample.parts() {
            progress.check()?;
            sample.part(part, |block, rows| {
                for (v, own) in sample.deviations.iter().enumerate() {
                    waiting[v * ROWS + n..].iter_mut().zip(&block[v * BLOCK..][..rows.len()]).for_each(|(w, x)| *w = x * own);
                }
                n += rows.len();
                if n == ROWS || rows.len() < BLOCK {
                    add(&waiting, n);
                    n = 0;
                }
            });
        }
        if n > 0 {
            add(&waiting, n);
        }
        Ok(Self::finished(&sums, &two, sample.cases as f64))
    }

    /// From sums over rows.
    pub fn finished(sums: &[f64], two: &Mat, n: f64) -> Self {
        Self(Mat::from_fn(two.rows, two.rows, |i, j| two[(i.max(j), i.min(j))] / n - sums[i] / n * (sums[j] / n)))
    }

    /// As if the means were not those of the answers but this much higher.
    pub fn higher_by(&self, p: usize, gap: &[f64]) -> Self {
        // (x + g)(y + h) = xy + xh + yg + gh, and the last is the same in all rows.
        let turned = |row: &[f64]| {
            let mut out = row.to_vec();
            for i in 0..p {
                for j in 0..=i {
                    out[p + at(i, j)] += row[i] * gap[j] + row[j] * gap[i];
                }
            }
            out
        };
        let half = |m: &Mat| {
            let rows: Vec<Vec<f64>> = (0..m.rows).map(|i| turned(m.row(i))).collect();
            Mat::from_fn(m.columns, m.rows, |i, j| rows[j][i])
        };
        Self(half(&half(&self.0)))
    }

    /// The same once everything is weighed, and with only the rows weighed.
    pub fn even(&self, even: &Even, p: usize, means: bool) -> (Mat, Mat) {
        even.both(p, means, &self.0)
    }

    /// What an estimator weighs by.
    pub fn weigh(&self, estimator: Estimator, cases: f64, names: &dyn Fn(usize) -> String) -> Result<Weigh, String> {
        let size = self.0.rows;
        Ok(match estimator {
            Estimator::Uls => Weigh::Each(vec![1.0; size]),
            Estimator::Dwls => {
                if let Some(c) = (0..size).find(|i| !(self.0[(*i, *i)] > 0.0)) {
                    return Err(format!("DWLS can't weigh the covariance of {}, as it doesn't vary. Choose another estimator, or take one of them out.", names(c)));
                }
                Weigh::Each((0..size).map(|i| self.0[(i, i)].sqrt().recip()).collect())
            }
            _ => {
                let few = || format!("WLS needs more rows than there are covariances to weigh, which is {size}, and much better ten times as many. There are {cases}. Choose MLR or DWLS instead.");
                if cases <= size as f64 {
                    return Err(few());
                }
                Weigh::Whole(Cholesky::new(&self.0).ok_or("WLS can't tell some covariances apart. That happens with indicators that have only two different answers, and with moderators if each indicator is multiplied with each other. Choose MLR or DWLS instead.")?)
            }
        })
    }
}

/// All answers, if means matter, and the products of each two of them.
pub(crate) fn multiply(answers: &[f64], p: usize, means: bool, n: usize, into: &mut [f64]) {
    let first = if means { p } else { 0 };
    into.chunks_mut(ROWS).enumerate().for_each(|(c, out)| {
        if c < first {
            out[..n].copy_from_slice(&answers[c * ROWS..][..n]);
            return;
        }
        let c = c - first;
        // The row and column of this place in the list.
        let mut i = ((2.0 * c as f64 + 0.25).sqrt() - 0.5) as usize;
        while at(i, i) < c {
            i += 1;
        }
        let j = c - i * (i + 1) / 2;
        let (x, y) = (&answers[i * ROWS..][..n], &answers[j * ROWS..][..n]);
        out[..n].iter_mut().zip(x).zip(y).for_each(|((o, x), y)| *o = x * y);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_found_again() {
        let answers: Vec<f64> = [2.0, 3.0, 5.0, 7.0].iter().flat_map(|v| vec![*v; ROWS]).collect();
        let mut out = vec![0.0; 14 * ROWS];
        multiply(&answers, 4, true, 1, &mut out);
        let first: Vec<f64> = out.chunks(ROWS).map(|c| c[0]).collect();
        assert_eq!(first, [2.0, 3.0, 5.0, 7.0, 4.0, 6.0, 9.0, 10.0, 15.0, 25.0, 14.0, 21.0, 35.0, 49.0]);
        assert_eq!((at(3, 2), at(2, 3), at(0, 0)), (8, 8, 0));
    }
}
