//! Bootstrapping of covariance-based models.

use mimamsa_data::Progress;

use super::layout::Layout;
use super::results::{CbEstimate, known, solve_from};
use super::solve::{Known, State};
use super::{CbSem, Start};
use crate::bootstrap::{Again, Bootstrap, Bootstrapped, Part, can_draw, repeat};
use crate::matrix::{Mat, power};
use crate::pls::{alpha, ave, htmt, rho_c};
use crate::sample::{Sample, Spare, Stored};

struct Run<'a> {
    layout: &'a Layout,
    sample: &'a Sample,
    how: CbSem,
    stored: Stored,
    complete: bool,
    /// What the whole sample led to, which is where each sample begins.
    from: Vec<f64>,
    /// Turns the answers into ones that the model fits, and its means.
    turn: Option<(Mat, Vec<f64>)>,
}

impl Layout {
    /// All results that are tested, one after the other.
    fn collect(&self, state: &State, correlations: &Mat, complete: bool) -> Vec<(Part, Vec<f64>)> {
        let d = self.derive(state);
        let loadings = self.loadings(&d.standard);
        let mut all = vec![
            (Part::Numbers, (0..self.numbers.len()).map(|i| self.value(&state.free, i)).collect()),
            (Part::Standardized, d.standard),
            (Part::Total, d.total),
            (Part::Indirect, d.indirect),
            (Part::Specific, d.specific),
            (Part::TotalStandardized, d.total_standard),
            (Part::IndirectStandardized, d.indirect_standard),
            (Part::SpecificStandardized, d.specific_standard),
        ];
        if complete {
            let k = self.constructs;
            let pairs = |of: &dyn Fn(usize, usize) -> f64| (0..k).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| of(i, j)).collect::<Vec<_>>();
            let over = |of: &dyn Fn(usize) -> f64| (0..k).map(|c| if self.reflective[c] && !self.items[c].is_empty() { of(c) } else { f64::NAN }).collect::<Vec<_>>();
            let ratio = htmt(&self.items, &self.reflective, correlations);
            all.extend([
                (Part::R2, self.r2(state)),
                (Part::Alpha, over(&|c| alpha(&correlations.pick(&self.items[c], &self.items[c])))),
                (Part::RhoC, over(&|c| rho_c(&loadings[c]))),
                (Part::Ave, over(&|c| ave(&loadings[c]))),
                (Part::Htmt, pairs(&|a, b| ratio[(a, b)])),
                (Part::Correlations, pairs(&|a, b| state.between[(a, b)] / (state.between[(a, a)] * state.between[(b, b)]).sqrt())),
            ]);
        }
        all
    }
}

impl Again for Run<'_> {
    type Spare = Spare;

    fn spare(&self) -> Spare {
        self.stored.spare(0)
    }

    fn again(&self, counts: &[u8], spare: &mut Spare, fit: bool) -> Option<(Vec<f32>, Vec<f64>)> {
        let drawn = self.stored.draw(counts, spare)?;
        let n: f64 = counts.iter().map(|c| f64::from(*c)).sum();
        let own = &self.sample.deviations;
        // The drawn answers are standardized by the whole sample.
        let covariances = Mat::from_fn(own.len(), own.len(), |i, j| drawn.covariances[(i, j)] * own[i] * own[j] * (n - 1.0) / n);
        let means: Vec<f64> = (0..own.len()).map(|i| self.sample.means[i] + own[i] * drawn.means[i]).collect();
        let known = Known::new(n, covariances, means)?;
        let state = solve_from(self.layout, &known, &self.how, &self.from)?.state;
        let numbers = self.layout.collect(&state, &drawn.correlations, self.complete).into_iter().flat_map(|(_, v)| v).map(|v| v as f32).collect();
        let mut fits = Vec::new();
        if let Some((turn, centre)) = self.turn.as_ref().filter(|_| fit) {
            // The same sample of answers that the model does fit (Bollen and Stine).
            let covariances = turn.turned().times(&known.covariances).times(turn);
            let even = Mat::from_fn(own.len(), own.len(), |i, j| 0.5 * (covariances[(i, j)] + covariances[(j, i)]));
            let gap: Vec<f64> = known.means.iter().zip(&self.sample.means).map(|(a, b)| a - b).collect();
            let means = (0..own.len()).map(|j| centre[j] + (0..own.len()).map(|i| gap[i] * turn[(i, j)]).sum::<f64>()).collect();
            let chi2 = Known::new(n, even, means).and_then(|k| Some(k.cases * solve_from(self.layout, &k, &self.how, &self.from)?.state.off));
            fits.push(chi2.unwrap_or(f64::NAN));
        }
        Some((numbers, fits))
    }
}

/// Draws samples and estimates the model from each.
pub fn bootstrap_cb(layout: &Layout, sample: &Sample, how: &CbSem, settings: &Bootstrap, seed: u64, estimate: &CbEstimate, progress: &Progress) -> Result<Bootstrapped, String> {
    let mut from = vec![0.0; layout.free];
    for (n, e) in layout.numbers.iter().zip(&estimate.numbers) {
        if let super::Role::Free(at) = n.role {
            from[at] = e.value;
        }
    }
    let state = layout.state(&from, &known(sample)?).ok_or("The results can't be used to begin with. Calculate the model again.")?;
    let original = layout.collect(&state, &sample.correlations, settings.complete);
    can_draw(sample, settings, &original)?;
    let turn = || {
        // In standard deviations, so that large units don't drown small ones.
        let own: Vec<f64> = (0..estimate.observed.rows).map(|i| estimate.observed[(i, i)].sqrt()).collect();
        let even = |m: &Mat| Mat::from_fn(own.len(), own.len(), |i, j| m[(i, j)] / (own[i] * own[j]));
        let turn = power(&even(&estimate.observed), -0.5)?.times(&power(&even(&estimate.implied), 0.5)?);
        Some((Mat::from_fn(own.len(), own.len(), |i, j| turn[(i, j)] / own[i] * own[j]), estimate.implied_means.clone()))
    };
    let run = Run { layout, sample, how: CbSem { start: Start::Data, ..how.clone() }, stored: sample.stored(), complete: settings.complete, from, turn: if settings.complete { turn() } else { None } };
    let exact = if run.turn.is_some() { vec![estimate.fit[0].chi2] } else { Vec::new() };
    let (mut out, exact) = repeat(&run, sample.cases, &original, &exact, settings, seed, progress)?;
    out.chi2 = exact.into_iter().next();
    out.draws = Vec::new();
    Ok(out)
}
