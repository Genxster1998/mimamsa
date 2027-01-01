//! Bootstrapping of covariance-based models.

use mimamsa_data::Progress;

use super::core::{known, weigh};
use super::layout::Layout;
use super::product::Off;
use super::results::{CbEstimate, solve_from};
use super::solve::{Known, Sides, State};
use super::weigh::Varies;
use super::{CbSem, Estimator, Start};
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
    /// What was taken away from variables before they were multiplied.
    centres: Option<Vec<f64>>,
    /// Turns the answers into ones that the model fits, and its means.
    turn: Option<(Mat, Vec<f64>)>,
}

impl Layout {
    /// All results that are tested, one after the other.
    fn collect(&self, state: &State, correlations: &Mat, off: &[Off], complete: bool) -> Vec<(Part, Vec<f64>)> {
        let d = self.derive(state, off);
        let loadings = self.loadings(&d.standard);
        let mut all = vec![
            (Part::Numbers, (0..self.numbers.len()).map(|i| self.value(&state.free, i)).collect()),
            (Part::Standardized, d.standard),
            (Part::Total, d.total),
            (Part::Indirect, d.indirect),
            (Part::Specific, d.specific),
            (Part::Slopes, d.slopes),
            (Part::TotalStandardized, d.total_standard),
            (Part::IndirectStandardized, d.indirect_standard),
            (Part::SpecificStandardized, d.specific_standard),
            (Part::SlopesStandardized, d.slopes_standard),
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

impl Run<'_> {
    /// Estimates the model from a sample. `counts` says how often it has each row.
    fn state(&self, known: Known, counts: &[u8]) -> Option<(State, f64)> {
        let (layout, estimator) = (std::slice::from_ref(self.layout), self.how.estimator);
        // How the covariances vary only matters here if they are weighed by it.
        let varies = matches!(estimator, Estimator::Dwls | Estimator::Wls).then(|| Varies(self.stored.varies(counts, self.layout.means, &self.sample.deviations)));
        let even = varies.or_else(|| (estimator == Estimator::Uls).then(|| Varies(Mat::zeros(self.layout.moments(), self.layout.moments()))));
        let known = match weigh(&known, even.as_ref(), estimator, &|_| String::new()).ok()? {
            Some(weigh) => [known.weighed(weigh, self.layout.means)],
            None => [known],
        };
        let sides = Sides { layouts: layout, knowns: &known };
        let mut solved = solve_from(&sides, &self.how, &self.from)?;
        let state = solved.at.states.pop()?;
        let chi2 = known[0].counts * state.off;
        Some((state, chi2))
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
        let over = if self.how.estimator.is_likelihood() { (n - 1.0) / n } else { 1.0 };
        let covariances = Mat::from_fn(own.len(), own.len(), |i, j| drawn.covariances[(i, j)] * own[i] * own[j] * over);
        let means: Vec<f64> = (0..own.len()).map(|i| self.sample.means[i] + own[i] * drawn.means[i]).collect();
        let off = self.layout.off(self.centres.as_ref(), &means);
        let known = Known::new(n, covariances, means)?;
        let mut fits = Vec::new();
        if let Some((turn, centre)) = self.turn.as_ref().filter(|_| fit) {
            // The same sample of answers that the model does fit (Bollen and Stine).
            let covariances = turn.turned().times(&known.covariances).times(turn);
            let even = Mat::from_fn(own.len(), own.len(), |i, j| 0.5 * (covariances[(i, j)] + covariances[(j, i)]));
            let gap: Vec<f64> = known.means.iter().zip(&self.sample.means).map(|(a, b)| a - b).collect();
            let means = (0..own.len()).map(|j| centre[j] + (0..own.len()).map(|i| gap[i] * turn[(i, j)]).sum::<f64>()).collect();
            let chi2 = Known::new(n, even, means).and_then(|k| self.state(k, counts));
            fits.push(chi2.map_or(f64::NAN, |(_, chi2)| chi2));
        }
        let state = self.state(known, counts)?.0;
        let numbers = self.layout.collect(&state, &drawn.correlations, &off, self.complete).into_iter().flat_map(|(_, v)| v).map(|v| v as f32).collect();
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
    let state = layout.state(&from, &known(sample, how.estimator)?).ok_or("The results can't be used to begin with. Calculate the model again.")?;
    let centres = layout.centres(&[(1.0, &sample.means)]);
    let original = layout.collect(&state, &sample.correlations, &layout.off(centres.as_ref(), &sample.means), settings.complete);
    can_draw(sample, settings, &original)?;
    let turn = || {
        // In standard deviations, so that large units don't drown small ones.
        let own: Vec<f64> = (0..estimate.observed.rows).map(|i| estimate.observed[(i, i)].sqrt()).collect();
        let even = |m: &Mat| Mat::from_fn(own.len(), own.len(), |i, j| m[(i, j)] / (own[i] * own[j]));
        let turn = power(&even(&estimate.observed), -0.5)?.times(&power(&even(&estimate.implied), 0.5)?);
        Some((Mat::from_fn(own.len(), own.len(), |i, j| turn[(i, j)] / own[i] * own[j]), estimate.implied_means.clone()))
    };
    // Weights that come from each sample don't suit answers that are turned.
    let can_turn = !matches!(how.estimator, Estimator::Dwls | Estimator::Wls);
    if how.estimator.needs_rows() && sample.gaps == mimamsa_data::Gaps::Pairwise && sample.missing > 0 {
        return Err(format!("{} can't be calculated with pairwise deletion. Choose casewise deletion for missing answers.", how.estimator.short()));
    }
    let run = Run {
        layout,
        sample,
        how: CbSem { start: Start::Data, ..how.clone() },
        stored: sample.stored(),
        complete: settings.complete,
        from,
        centres,
        turn: if settings.complete && can_turn { turn() } else { None },
    };
    let exact = if run.turn.is_some() { vec![estimate.fit[0].chi2] } else { Vec::new() };
    let (mut out, exact) = repeat(&run, sample.cases, &original, &exact, settings, seed, progress)?;
    out.chi2 = exact.into_iter().next();
    out.draws = Vec::new();
    Ok(out)
}
