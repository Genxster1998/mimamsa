//! How well a model fills in answers that were taken out (blindfolding, with
//! the Q² of Stone and Geisser). PLSpredict has taken its place.

use std::ops::Range;

use mimamsa_data::Progress;

use crate::plan::Plan;
use crate::pls::{Known, Pls, Units, lines, solve};
use crate::sample::{BLOCK, Line, Moments, Sample, fill};

/// For one construct that paths lead to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Filled {
    pub construct: usize,
    /// The squared errors if the mean is filled in.
    pub sso: f64,
    /// Those of what the constructs before it say, and the Q² from that.
    pub redundancy_sse: f64,
    pub redundancy: f64,
    /// Those of what its own score says.
    pub communality_sse: f64,
    pub communality: f64,
}

/// A sample where some answers to a construct's indicators are taken out.
struct Holed<'a> {
    sample: &'a Sample,
    items: &'a [usize],
    /// Every so many answers, counted row by row, and from which one on.
    distance: usize,
    first: usize,
    /// What is filled in.
    means: Vec<f64>,
}

impl Holed<'_> {
    fn is_out(&self, row: usize, item: usize) -> bool {
        (row * self.items.len() + item) % self.distance == self.first
    }

    fn sums(&self, columns: usize, one: impl Fn(&mut Moments, &[f64], &[f64], Range<usize>) + Sync) -> Moments {
        self.sample.sums(columns, |out, block, rows| {
            let mut holed = block.to_vec();
            for (i, v) in self.items.iter().enumerate() {
                for (at, _) in rows.clone().enumerate().filter(|(_, row)| self.is_out(*row, i)) {
                    holed[v * BLOCK + at] = self.means[i];
                }
            }
            one(out, &holed, block, rows);
        })
    }
}

/// Takes out every `distance`-th answer, `distance` times over.
pub fn blindfold(plan: &Plan, sample: &Sample, how: &Pls, distance: usize, progress: &Progress) -> Result<Vec<Filled>, String> {
    if !sample.has_rows() {
        return Err("Blindfolding takes out single answers, and this data is a matrix.".into());
    }
    if sample.is_weighted() {
        return Err("Blindfolding can't be done with a weighting variable. Take it out of the settings.".into());
    }
    if !plan.copulas.is_empty() {
        return Err("Blindfolding can't be done with Gaussian copulas. Take them out of the model first.".into());
    }
    if !(5..=12).contains(&distance) {
        return Err("The omission distance has to be between 5 and 12.".into());
    }
    if sample.cases.is_multiple_of(distance) {
        return Err(format!("The number of rows, {}, can be divided by the omission distance, {distance}. Whole rows would be taken out then. Choose another distance.", sample.cases));
    }
    let how = Pls { units: Units::Standardized, ..how.clone() };
    let goals: Vec<usize> = plan.order.iter().copied().filter(|c| plan.is_explained(*c)).collect();
    progress.begin((goals.len() * distance) as u64);
    let k = sample.means.len();
    let mut out = Vec::new();
    for construct in goals {
        let items = &plan.items[construct];
        let mut errors = [0.0; 3];
        for first in 0..distance {
            progress.check()?;
            let mut holed = Holed { sample, items, distance, first, means: vec![0.0; items.len()] };
            // The mean of the answers that are left.
            let left = sample.sums(items.len() * 2, |out, block, rows| {
                let mut kept = vec![0.0; items.len() * 2 * BLOCK];
                for (i, v) in items.iter().enumerate() {
                    for (at, _) in rows.clone().enumerate().filter(|(_, row)| !holed.is_out(*row, i)) {
                        kept[i * BLOCK + at] = block[v * BLOCK + at];
                        kept[(items.len() + i) * BLOCK + at] = 1.0;
                    }
                }
                out.add(&kept, rows.len(), None, &mut [0.0; BLOCK]);
            });
            let left = left.means();
            holed.means = (0..items.len()).map(|i| left[i] / left[items.len() + i]).collect();
            let moments = holed.sums(k, |out, filled, _, rows| out.add(filled, rows.len(), None, &mut [0.0; BLOCK]));
            let (means, covariances) = (moments.means(), moments.covariances());
            let deviations: Vec<f64> = (0..k).map(|i| covariances[(i, i)].sqrt()).collect();
            let correlations = covariances.correlations().ok_or("With some answers taken out, an indicator doesn't vary any more.")?;
            let known = Known { cases: sample.cases as f64, correlations: &correlations, means: &means, deviations: &deviations, own_means: &sample.means, own_deviations: &sample.deviations };
            let second = |lines: &[Line]| {
                holed.sums(plan.nodes(), |out, filled, _, rows| {
                    let mut nodes = vec![0.0; plan.nodes() * BLOCK];
                    fill(plan, lines, filled, rows.len(), &mut nodes);
                    out.add(&nodes, rows.len(), None, &mut [0.0; BLOCK]);
                })
            };
            let e = solve(plan, &how, &known, &second, false)?;
            let lines = lines(plan, Units::Standardized, &e.weights, &known).0;
            // The sums of squares of three columns say how far off it is.
            let sums = holed.sums(3, |out, filled, block, rows| {
                let mut nodes = vec![0.0; plan.nodes() * BLOCK];
                fill(plan, &lines, filled, rows.len(), &mut nodes);
                for (i, v) in items.iter().enumerate() {
                    let mut off = vec![0.0; 3 * BLOCK];
                    for (at, _) in rows.clone().enumerate().filter(|(_, row)| holed.is_out(*row, i)) {
                        let told = e.intercepts[construct] + plan.before[construct].iter().zip(&e.paths[construct]).map(|(b, p)| p * nodes[b * BLOCK + at]).sum::<f64>();
                        let back = |score: f64| block[v * BLOCK + at] - (means[*v] + deviations[*v] * e.loadings[construct][i] * score);
                        off[at] = block[v * BLOCK + at];
                        off[BLOCK + at] = back(told);
                        off[2 * BLOCK + at] = back(nodes[construct * BLOCK + at]);
                    }
                    out.add(&off, rows.len(), None, &mut [0.0; BLOCK]);
                }
            });
            (0..3).for_each(|i| errors[i] += sums.square(i));
            progress.add(1);
        }
        // So that the answers to each indicator have as many squares as rows.
        let scale = sample.cases as f64 / (sample.cases as f64 - 1.0);
        let [sso, told, own] = errors.map(|e| e * scale);
        out.push(Filled { construct, sso, redundancy_sse: told, redundancy: 1.0 - told / sso, communality_sse: own, communality: 1.0 - own / sso });
    }
    Ok(out)
}
