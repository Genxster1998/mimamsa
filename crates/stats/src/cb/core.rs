//! A model that was estimated: how sure its numbers are, and how well it fits.
//! All else in the results follows from these.

use mimamsa_data::Progress;

use super::fit::{CbFits, Scaled, Scaling, compared, judge, robust, scaled, size};
use super::layout::{Layout, Role};
use super::solve::{Known, Sides, Solved, State, Trouble, Whole, climb, dot, unclear};
use super::weigh::{Even, Varies, Weigh};
use super::{CbSem, Estimator, Start};
use crate::matrix::{Cholesky, Mat};
use crate::sample::Sample;

/// What is known about a group's answers, and how their covariances vary if
/// the estimator asks for it.
pub(crate) struct Ground {
    pub knowns: Vec<Known>,
    pub varies: Vec<Varies>,
}

impl Ground {
    pub fn new(layouts: &[Layout], samples: &[Sample], estimator: Estimator, progress: &Progress) -> Result<Self, String> {
        let means = layouts[0].means;
        let (mut knowns, mut varies) = (Vec::new(), Vec::new());
        for (layout, sample) in layouts.iter().zip(samples) {
            let mut known = known(sample, estimator)?;
            let of = estimator.needs_rows().then(|| Varies::of(sample, estimator, means, progress)).transpose()?;
            if let Some(weigh) = weigh(&known, of.as_ref(), estimator, &|c| name(layout, means, c))? {
                known = known.weighed(weigh, means);
            }
            knowns.push(known);
            varies.extend(of);
        }
        Ok(Self { knowns, varies })
    }
}

/// How an estimator weighs these answers. `None` for maximum likelihood.
pub(crate) fn weigh(known: &Known, varies: Option<&Varies>, estimator: Estimator, name: &dyn Fn(usize) -> String) -> Result<Option<Weigh>, String> {
    Ok(match (estimator, varies) {
        (Estimator::Gls, _) => {
            let solver = Cholesky::new(&known.covariances).ok_or("Some indicators are made up of others. Take one of them out.")?;
            let inverse = solver.inverse();
            Some(Weigh::Observed(solver, inverse))
        }
        (Estimator::Uls | Estimator::Dwls | Estimator::Wls, Some(varies)) => Some(varies.weigh(estimator, known.cases, name)?),
        _ => None,
    })
}

/// What stands at a place in the list of covariances.
fn name(layout: &Layout, means: bool, place: usize) -> String {
    let p = layout.variables.len();
    let mut pairs = (0..p).flat_map(|i| (0..=i).map(move |j| (i, j)));
    pairs.nth(place.saturating_sub(if means { p } else { 0 })).map_or(String::new(), |(i, j)| format!("{} and {}", layout.variables[j], layout.variables[i]))
}

/// The covariances of a sample as CB-SEM wants them: over all rows for maximum
/// likelihood, and over one less for least squares.
pub(crate) fn known(sample: &Sample, estimator: Estimator) -> Result<Known, String> {
    let n = sample.cases as f64;
    let d = &sample.deviations;
    let over = if estimator.is_likelihood() { (n - 1.0) / n } else { 1.0 };
    let covariances = Mat::from_fn(d.len(), d.len(), |i, j| sample.correlations[(i, j)] * d[i] * d[j] * over);
    Known::new(n, covariances, sample.means.clone()).ok_or_else(|| {
        if sample.cases <= d.len() {
            format!("There are only {} rows for {} indicators. CB-SEM needs many more.", sample.cases, d.len())
        } else if sample.gaps == mimamsa_data::Gaps::Pairwise && sample.missing > 0 {
            "With pairwise deletion, the covariances contradict each other. Choose mean replacement for missing answers.".into()
        } else {
            "Some indicators are made up of others, so CB-SEM can't tell them apart. Take one of them out.".into()
        }
    })
}

pub(crate) fn list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).into(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Finds the numbers, or says in words why there are none. Also gives where
/// it began.
pub(crate) fn solve(sides: &Sides, how: &CbSem) -> Result<(Solved, Vec<f64>), String> {
    let layout = &sides.layouts[0];
    let (moments, free) = (sides.layouts.iter().map(Layout::moments).sum::<usize>(), sides.free());
    if free > moments {
        let told = if layout.means { "variances, covariances and means" } else { "variances and covariances" };
        return Err(format!(
            "The model has {free} numbers to estimate, but the indicators only have {moments} {told} to estimate them from. Add indicators, take out paths or covariances, or fix some numbers."
        ));
    }
    let mut last = Trouble::Start;
    for again in [false, true] {
        let begin = begin(sides, how.start, again);
        match climb(sides, &begin, how.iterations, how.stop) {
            Ok(solved) => {
                if let Some(which) = unclear(&solved.bends) {
                    let mut names: Vec<&str> = which.iter().map(|i| sides.first(*i)).collect();
                    names.dedup();
                    names.truncate(4);
                    return Err(if let [one] = names[..] {
                        format!("Nothing in the data says how large this is: {one}. Fix it to a value, or change the model.")
                    } else {
                        format!("The data can't tell these numbers apart: {}. Fix one of them to a value, or change the model.", list(&names))
                    });
                }
                return Ok((solved, begin));
            }
            Err(trouble) => last = trouble,
        }
    }
    Err(match last {
        Trouble::Start => "The model implies covariances that no answers could have, so the estimation can't begin. Check the values that are fixed, or set other start values.".into(),
        Trouble::Unsettled => format!(
            "No solution was found within {} rounds. Constructs may have too few good indicators, or a constraint may not suit the data. A simpler model or other start values can help.",
            how.iterations
        ),
    })
}

/// Where to begin. What groups share begins as the first one suggests.
pub(crate) fn begin(sides: &Sides, how: Start, again: bool) -> Vec<f64> {
    let mut all = vec![f64::NAN; sides.free()];
    for (layout, known) in sides.each() {
        all.iter_mut().zip(layout.begin(known, how, again)).filter(|(a, _)| a.is_nan()).for_each(|(a, b)| *a = b);
    }
    all
}

/// How a group's covariances vary, weighed as the estimator does.
pub(crate) struct Around {
    /// How each number changes them. Empty if it changes nothing here.
    pub laid: Vec<Vec<f64>>,
    /// How they vary together, on both sides weighed.
    pub varies: Mat,
    /// The same with only the rows weighed.
    half: Mat,
    /// Each of `laid` times `varies`.
    seen: Vec<Vec<f64>>,
    /// Of a single covariance, not weighed.
    alone: Vec<f64>,
}

impl Around {
    fn new(varies: &Varies, even: &Even, layout: &Layout, state: &State) -> Self {
        let p = layout.variables.len();
        let z = state.columns();
        let mut laid = vec![Vec::new(); layout.free];
        for (at, turn) in layout.turns(state) {
            if laid[at].is_empty() {
                laid[at] = vec![0.0; layout.moments()];
            }
            super::weigh::changed(&turn, &z, layout.means, &mut laid[at]);
        }
        laid.iter_mut().filter(|l| !l.is_empty()).for_each(|l| even.turn(p, layout.means, l));
        let alone = (0..varies.0.rows).map(|i| varies.0[(i, i)]).collect();
        let (varies, half) = varies.even(even, p, layout.means);
        let seen = laid.iter().map(|l| if l.is_empty() { Vec::new() } else { (0..varies.rows).map(|i| dot(varies.row(i), l)).collect() }).collect();
        Self { laid, varies, half, seen, alone }
    }

    /// How a list like those in `laid` varies together with each of them.
    pub fn with(&self, one: &[f64]) -> Vec<f64> {
        self.seen.iter().map(|s| if s.is_empty() { 0.0 } else { dot(s, one) }).collect()
    }

    /// How a list like those in `laid` varies by itself.
    pub fn itself(&self, one: &[f64]) -> f64 {
        (0..self.varies.rows).map(|i| one[i] * dot(self.varies.row(i), one)).sum()
    }

    /// How a single covariance varies with each of `laid`, and by itself.
    pub fn cell(&self, place: usize) -> (Vec<f64>, f64) {
        let column: Vec<f64> = (0..self.half.rows).map(|i| self.half[(i, place)]).collect();
        (self.laid.iter().map(|l| if l.is_empty() { 0.0 } else { dot(l, &column) }).collect(), self.alone[place])
    }
}

/// How sure the numbers are if nothing is supposed about the answers.
pub(crate) struct Meat {
    pub around: Vec<Around>,
    /// How the slopes of all numbers vary together.
    pub slopes: Mat,
}

/// An estimated model for one or several groups.
pub(crate) struct Core {
    pub free: Vec<f64>,
    pub at: Whole,
    pub began: Vec<f64>,
    pub rounds: u32,
    /// The inverse of the expected information of one row.
    pub bread: Mat,
    /// How the numbers vary together, for one row.
    pub certain: Mat,
    /// How many rows that is to be divided by.
    pub rows: f64,
    pub meat: Option<Meat>,
    pub chi2: f64,
    pub freedom: f64,
    pub scaling: Option<Scaling>,
}

const UNCERTAIN: &str = "The results are too uncertain to say anything about them. Change the model, or fix some numbers.";

impl Core {
    pub fn new(sides: &Sides, varies: &[Varies], how: &CbSem, progress: &Progress) -> Result<Self, String> {
        let (Solved { free, at, rounds, bends }, began) = solve(sides, how)?;
        progress.check()?;
        let count = sides.free();
        let inverse = |m: &Mat| if count > 0 { Cholesky::new(m).map(|c| c.inverse()) } else { Some(Mat::zeros(0, 0)) };
        let bread = inverse(&bends).ok_or(UNCERTAIN)?;
        let moments: usize = sides.layouts.iter().map(Layout::moments).sum();
        let freedom = (moments - count) as f64;
        let chi2 = at.states.iter().zip(sides.knowns).map(|(s, k)| k.counts * s.off).sum::<f64>().max(0.0);
        let likely = how.estimator.is_likelihood();
        let rows = if likely { sides.cases() } else { sides.counts() };
        let mut core = Self { free, at, began, rounds, certain: bread.clone(), bread, rows, meat: None, chi2, freedom, scaling: None };
        if !varies.is_empty() {
            core.allow(sides, varies, how.estimator, progress)?;
        }
        Ok(core)
    }

    /// Goes by how the answers vary, and not by how they would if they were
    /// normally distributed.
    fn allow(&mut self, sides: &Sides, varies: &[Varies], estimator: Estimator, progress: &Progress) -> Result<(), String> {
        let count = sides.free();
        let cases = sides.cases();
        let observed = estimator == Estimator::Mlr;
        let (mut around, mut slopes) = (Vec::new(), Mat::zeros(count, count));
        // The traces of `U Γ` and of its square, as far as single groups go.
        let (mut one, mut two) = (0.0, 0.0);
        let shares: Vec<f64> = sides.knowns.iter().map(|k| k.cases / cases).collect();
        for (((layout, known), state), (varies, share)) in sides.each().zip(&self.at.states).zip(varies.iter().zip(&shares)) {
            progress.check()?;
            let p = layout.variables.len();
            let even = Even::of(known, Some(state)).ok_or(UNCERTAIN)?;
            let shifted = if observed && layout.means {
                // Around the means that are implied.
                let gap: Vec<f64> = known.means.iter().zip(&state.implied_means).map(|(a, b)| a - b).collect();
                Some(varies.higher_by(p, &gap))
            } else {
                None
            };
            let of = Around::new(shifted.as_ref().unwrap_or(varies), &even, layout, state);
            for i in 0..count {
                for j in (0..count).filter(|j| !of.laid[i].is_empty() && !of.laid[*j].is_empty()) {
                    slopes[(i, j)] += share * dot(&of.laid[i], &of.seen[j]);
                }
            }
            if observed {
                // With numbers that groups share, the slopes of each group
                // aren't zero, but only those of all together.
                let (mut pulls, mut none) = (vec![0.0; count], Mat::zeros(count, count));
                state.slopes(known, layout.means).all(&layout.turns(state), 1.0, &mut pulls, &mut none);
                for i in 0..count {
                    (0..count).for_each(|j| slopes[(i, j)] += share * pulls[i] * pulls[j]);
                }
                // How the covariances would vary under a model that fits exactly.
                let solver = Cholesky::new(&known.covariances).ok_or(UNCERTAIN)?;
                let (exact, _) = varies.even(&Even::Pairs(&solver), p, layout.means);
                one += (0..exact.rows).map(|i| exact[(i, i)]).sum::<f64>();
            } else {
                one += (0..of.varies.rows).map(|i| of.varies[(i, i)]).sum::<f64>();
                two += (0..of.varies.rows).map(|i| dot(of.varies.row(i), of.varies.row(i))).sum::<f64>();
                for i in (0..count).filter(|i| !of.seen[*i].is_empty()) {
                    two -= 2.0 * share * (0..count).filter(|j| !of.seen[*j].is_empty()).map(|j| self.bread[(i, j)] * dot(&of.seen[i], &of.seen[j])).sum::<f64>();
                }
            }
            around.push(of);
        }
        let bread = if observed { self.observed(sides)? } else { self.bread.clone() };
        let half = bread.times(&slopes);
        one -= (0..count).map(|i| half[(i, i)]).sum::<f64>();
        two += (0..count).map(|i| (0..count).map(|j| half[(i, j)] * half[(j, i)]).sum::<f64>()).sum::<f64>();
        self.certain = half.times(&bread);
        self.scaling = (estimator.is_scaled() && self.freedom > 0.0).then(|| Scaling::new(estimator, self.freedom, one, two));
        self.meat = Some(Meat { around, slopes });
        Ok(())
    }

    /// The inverse of how sharply the likelihood really bends here, and not
    /// how it is expected to.
    fn observed(&self, sides: &Sides) -> Result<Mat, String> {
        let count = sides.free();
        let slopes = |free: &[f64]| sides.state(free).map(|at| sides.slopes(&at, true).0);
        let mut bends = Mat::zeros(count, count);
        for at in 0..count {
            let step = 1e-4 * self.bread[(at, at)].sqrt().min(1.0 + self.free[at].abs());
            let moved = |by: f64| {
                let mut free = self.free.clone();
                free[at] += by * step;
                slopes(&free).ok_or(UNCERTAIN)
            };
            let [far, up, down, back] = [moved(2.0)?, moved(1.0)?, moved(-1.0)?, moved(-2.0)?];
            for i in 0..count {
                let bend = -(8.0 * (up[i] - down[i]) - (far[i] - back[i])) / (12.0 * step);
                bends[(i, at)] += 0.5 * bend;
                bends[(at, i)] += 0.5 * bend;
            }
        }
        if count == 0 {
            return Ok(bends);
        }
        Ok(Cholesky::new(&bends).ok_or("MLR can't say how sure these results are, as the likelihood has no clear peak here. Choose MLM, or change the model.")?.inverse())
    }
}

/// How well a model fits, compared with one in which nothing goes together.
pub(crate) fn fits(sides: &Sides, varies: &[Varies], core: &Core, how: &CbSem, progress: &Progress) -> Result<CbFits, String> {
    let layouts: Vec<Layout> = Layout::nothing(sides.layouts);
    let apart = Sides { layouts: &layouts, knowns: sides.knowns };
    let plain = CbSem { start: Start::Data, iterations: 1000, stop: 9, ..how.clone() };
    let null = Core::new(&apart, varies, &plain, progress)?;
    let of = |sides: &Sides, core: &Core| judge(sides, core, [null.chi2, null.freedom], how.estimator);
    let (model, nothing) = (of(sides, core), of(&apart, &null));
    let scaled = core.scaling.zip(null.scaling).map(|scaling| {
        let size = size(sides);
        let all = compared(core, &null, scaling.into());
        Scaled { fit: [scaled(&all, size, false), scaled(&all, size, true)], scaling: scaling.into(), robust: robust(&all, size, how.estimator) }
    });
    Ok(CbFits { plain: [model, nothing], scaled })
}

impl Layout {
    /// Models for the same answers in which nothing goes together.
    fn nothing(layouts: &[Self]) -> Vec<Self> {
        use super::layout::{Number, Spot};
        use mimamsa_model::Param;
        let mut free = 0;
        let mut all: Vec<Self> = layouts
            .iter()
            .map(|l| {
                let mut numbers = Vec::new();
                let mut add = |of: Param, spot: Spot| {
                    numbers.push(Number { name: String::new(), of, spot, role: Role::Free(free), label: None, start: None, given: false });
                    free += 1;
                };
                for (v, name) in l.variables.iter().enumerate() {
                    add(Param::ErrorVariance { indicator: name.clone() }, Spot::Theta(v, v));
                    if l.means {
                        add(Param::Intercept { indicator: name.clone() }, Spot::Nu(v));
                    }
                }
                Self {
                    names: Vec::new(),
                    constructs: 0,
                    variables: l.variables.clone(),
                    items: Vec::new(),
                    reflective: Vec::new(),
                    lifted: vec![None; l.variables.len()],
                    numbers,
                    free: 0,
                    means: l.means,
                    before: Vec::new(),
                    chains: Vec::new(),
                    more_chains: false,
                    times: Vec::new(),
                    multiplied: l.multiplied,
                    moderated: Vec::new(),
                    holds: Vec::new(),
                }
            })
            .collect();
        all.iter_mut().for_each(|l| l.free = free);
        all
    }
}
