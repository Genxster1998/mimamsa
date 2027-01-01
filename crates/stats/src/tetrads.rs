//! Whether a construct's indicators look reflective or formative (CTA-PLS).
//! If one construct is behind them all, some differences of products of their
//! covariances, called tetrads, are 0. After Gudergan, Ringle, Wende and Will
//! (2008).

use mimamsa_data::Progress;

use crate::bootstrap::{Again, Bootstrap, Part, Tested, can_draw, repeat};
use crate::chance::normal_quantile;
use crate::matrix::Mat;
use crate::plan::Plan;
use crate::sample::{Sample, Spare, Stored};

/// The fewest indicators a construct needs to have any, and the most.
pub const INDICATORS: std::ops::RangeInclusive<usize> = 4..=25;

/// The covariance of the first and second variable times that of the third and
/// fourth, less that of the first and third times that of the second and fourth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tetrad {
    pub variables: [usize; 4],
    pub tested: Tested,
    /// How far the samples are off on average.
    pub bias: f64,
    /// An interval that is corrected for bias, and for testing many at once.
    pub interval: [f64; 2],
}

impl Tetrad {
    /// Whether it could be 0.
    pub fn vanishes(&self) -> bool {
        !(self.interval[0] > 0.0 || self.interval[1] < 0.0)
    }
}

/// The tetrads of one construct.
#[derive(Clone, Debug, Default)]
pub struct Tetrads {
    pub construct: usize,
    pub all: Vec<Tetrad>,
    /// The significance level that one of them has if all are tested at once.
    pub level: f64,
}

impl Tetrads {
    /// Whether a reflective construct could be behind the indicators.
    pub fn reflective(&self) -> bool {
        self.all.iter().all(Tetrad::vanishes)
    }
}

/// As many tetrads of `k` variables as say something the others don't.
fn independent(k: usize) -> Vec<[usize; 4]> {
    let pair = |a: usize, b: usize| {
        let (a, b) = (a.min(b), a.max(b));
        b * (b - 1) / 2 + a
    };
    let wanted = k * (k - 3) / 2;
    let mut found: Vec<[usize; 4]> = Vec::new();
    let mut known: Vec<(usize, Vec<f64>)> = Vec::new();
    for a in 0..k {
        for b in a + 1..k {
            for c in b + 1..k {
                for d in c + 1..k {
                    for tetrad in [[a, b, c, d], [a, b, d, c]] {
                        let [i, j, l, m] = tetrad;
                        // How it changes with each covariance, if they are all
                        // alike. Less what those before it already say.
                        let mut row = vec![0.0; k * (k - 1) / 2];
                        row[pair(i, j)] += 1.0;
                        row[pair(l, m)] += 1.0;
                        row[pair(i, l)] -= 1.0;
                        row[pair(j, m)] -= 1.0;
                        for (at, other) in &known {
                            let times = row[*at];
                            if times != 0.0 {
                                row.iter_mut().zip(other).for_each(|(r, o)| *r -= times * o);
                            }
                        }
                        let largest = (0..row.len()).max_by(|a, b| row[*a].abs().total_cmp(&row[*b].abs())).unwrap_or(0);
                        if row[largest].abs() > 1e-9 {
                            let by = row[largest];
                            row.iter_mut().for_each(|r| *r /= by);
                            known.push((largest, row));
                            found.push(tetrad);
                            if found.len() == wanted {
                                return found;
                            }
                        }
                    }
                }
            }
        }
    }
    found
}

struct Run<'a> {
    sample: &'a Sample,
    stored: Stored,
    tetrads: Vec<[usize; 4]>,
}

impl Run<'_> {
    /// `covariances` are those of answers that the whole sample standardizes.
    fn values(&self, covariances: &Mat) -> Vec<f64> {
        let own = &self.sample.deviations;
        self.tetrads.iter().map(|[i, j, k, l]| (covariances[(*i, *j)] * covariances[(*k, *l)] - covariances[(*i, *k)] * covariances[(*j, *l)]) * own[*i] * own[*j] * own[*k] * own[*l]).collect()
    }
}

impl Again for Run<'_> {
    type Spare = Spare;

    fn spare(&self) -> Spare {
        self.stored.spare(0)
    }

    fn again(&self, counts: &[u8], spare: &mut Spare, _: bool) -> Option<(Vec<f32>, Vec<f64>)> {
        let drawn = self.stored.draw(counts, spare)?;
        Some((self.values(&drawn.covariances).into_iter().map(|v| v as f32).collect(), Vec::new()))
    }
}

/// Tests the tetrads of all constructs that have enough indicators.
pub fn tetrads(plan: &Plan, sample: &Sample, settings: &Bootstrap, seed: u64, progress: &Progress) -> Result<Vec<Tetrads>, String> {
    let some: Vec<(usize, Vec<[usize; 4]>)> = (0..plan.constructs())
        .filter(|c| INDICATORS.contains(&plan.items[*c].len()))
        .map(|c| (c, independent(plan.items[c].len()).into_iter().map(|t| t.map(|i| plan.items[c][i])).collect()))
        .collect();
    if some.is_empty() {
        return Err("No construct has 4 to 25 indicators, which the test needs.".into());
    }
    let run = Run { sample, stored: sample.stored(), tetrads: some.iter().flat_map(|(_, t)| t.clone()).collect() };
    let original = vec![(Part::Numbers, run.values(&sample.correlations))];
    can_draw(sample, settings, &original)?;
    let (found, _) = repeat(&run, sample.cases, &original, &[], settings, seed, progress)?;
    let mut all = found.parts.into_iter().flat_map(|(_, t)| t);
    Ok(some
        .into_iter()
        .map(|(construct, tetrads)| {
            let level = settings.level / tetrads.len() as f64;
            let far = normal_quantile(1.0 - if settings.one_tailed { level } else { level / 2.0 });
            let one = |(variables, tested): ([usize; 4], Tested)| {
                let bias = tested.mean - tested.original;
                let middle = tested.original - bias;
                Tetrad { variables, interval: [middle - far * tested.deviation, middle + far * tested.deviation], bias, tested }
            };
            let count = tetrads.len();
            Tetrads { construct, level, all: tetrads.into_iter().zip(all.by_ref().take(count)).map(one).collect() }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_tetrads_as_there_can_be() {
        assert_eq!(independent(4), [[0, 1, 2, 3], [0, 1, 3, 2]]);
        for k in 5..=12 {
            assert_eq!(independent(k).len(), k * (k - 3) / 2);
        }
        let start = std::time::Instant::now();
        assert_eq!(independent(25).len(), 275);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
