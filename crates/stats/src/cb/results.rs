//! An estimated covariance-based model: its numbers, how sure they are, and
//! all that follows from them.

use mimamsa_data::Progress;

use super::fit::{CbFit, Change, Implied, Mardia, judge, mardia, nothing};
use super::layout::{Layout, Role, Spot};
use super::solve::{Known, Solved, State, Trouble, climb, dot, unclear};
use super::{CbSem, Start};
use crate::chance::normal;
use crate::matrix::{Cholesky, Mat};
use crate::pls::{alpha, ave, htmt, rho_c};
use crate::sample::{Line, Sample};

/// A number, and how sure it is. Errors are 0 for what isn't estimated.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estimated {
    pub value: f64,
    pub error: f64,
    /// As if everything had a standard deviation of 1.
    pub standard: f64,
    pub standard_error: f64,
}

impl Estimated {
    /// How many standard errors it is from zero. NaN if it isn't estimated.
    pub fn z(&self) -> f64 {
        if self.error > 0.0 { self.value / self.error } else { f64::NAN }
    }

    /// How likely it is this far from zero if it is zero.
    pub fn p(&self) -> f64 {
        2.0 * normal(-self.z().abs())
    }
}

/// What each construct (rows) does to each other one (columns).
#[derive(Clone, Debug, Default)]
pub struct Effects(pub Vec<Vec<Estimated>>);

#[derive(Clone, Debug, Default)]
pub struct CbEstimate {
    pub rounds: u32,
    /// In the order of `Layout::numbers`.
    pub numbers: Vec<Estimated>,
    /// Where the estimation began.
    pub began: Vec<f64>,
    pub total: Effects,
    pub indirect: Effects,
    /// Along each of `Layout::chains`.
    pub specific: Vec<Estimated>,
    /// The explained variance of each construct. NaN if no path leads to it.
    pub r2: Vec<f64>,
    /// The same of each variable.
    pub item_r2: Vec<f64>,
    /// How the constructs go together, as the model implies.
    pub covariances: Mat,
    pub correlations: Mat,
    pub means: Vec<f64>,
    /// Of each construct's indicators, as in `Layout::items`. For a formative
    /// one, these are weights.
    pub loadings: Vec<Vec<f64>>,
    pub alpha: Vec<f64>,
    /// From the covariances of the indicators and not from their correlations.
    pub raw_alpha: Vec<f64>,
    pub rho_c: Vec<f64>,
    pub ave: Vec<f64>,
    pub htmt: Mat,
    /// Of this model, and of one in which nothing goes together.
    pub fit: [CbFit; 2],
    /// Of the variables: in the answers, and as the model implies.
    pub observed: Mat,
    pub implied: Mat,
    pub observed_means: Vec<f64>,
    pub implied_means: Vec<f64>,
    /// How far the two are apart, in standard errors.
    pub residuals: Mat,
    /// What would make the model fit better.
    pub changes: Vec<Change>,
    pub mardia: Option<Mardia>,
    /// How much each variable (columns) counts in each construct's score.
    pub scoring: Mat,
    /// What is odd about the results.
    pub notes: Vec<String>,
}

/// Everything that is worked out from the numbers of a model.
pub(crate) struct Derived {
    /// For each number.
    pub standard: Vec<f64>,
    /// From each construct to each construct, row after row.
    pub total: Vec<f64>,
    pub indirect: Vec<f64>,
    pub specific: Vec<f64>,
    pub total_standard: Vec<f64>,
    pub indirect_standard: Vec<f64>,
    pub specific_standard: Vec<f64>,
}

impl Derived {
    fn all(&self) -> Vec<f64> {
        [&self.standard, &self.total, &self.indirect, &self.specific, &self.total_standard, &self.indirect_standard, &self.specific_standard].into_iter().flatten().copied().collect()
    }
}

impl Layout {
    pub(crate) fn derive(&self, state: &State) -> Derived {
        let k = self.constructs;
        let size: Vec<f64> = (0..k).map(|c| state.between[(c, c)].sqrt()).collect();
        let pairs = || (0..k).flat_map(|from| (0..k).map(move |to| (from, to)));
        let total = |(from, to): (usize, usize)| state.through[(to, from)] - f64::from(u8::from(from == to));
        let indirect = |(from, to): (usize, usize)| total((from, to)) - state.beta[(to, from)];
        let even = |(from, to): (usize, usize)| size[from] / size[to];
        let along = |way: &Vec<usize>| way.windows(2).map(|s| state.beta[(s[1], s[0])]).product::<f64>();
        Derived {
            standard: self.numbers.iter().enumerate().map(|(i, n)| if self.value(&state.free, i) == 0.0 { 0.0 } else { self.value(&state.free, i) * self.scale(n.spot, state) }).collect(),
            total: pairs().map(total).collect(),
            indirect: pairs().map(indirect).collect(),
            specific: self.chains.iter().map(along).collect(),
            total_standard: pairs().map(|p| total(p) * even(p)).collect(),
            indirect_standard: pairs().map(|p| indirect(p) * even(p)).collect(),
            specific_standard: self.chains.iter().map(|w| along(w) * even((w[0], w[w.len() - 1]))).collect(),
        }
    }

    /// Standardized loadings or weights of each construct's indicators.
    pub(crate) fn loadings(&self, standard: &[f64]) -> Vec<Vec<f64>> {
        let of = |c: usize, v: usize| {
            let spot = match self.lifted[v] {
                Some(l) if self.reflective[c] => Spot::Beta(l, c),
                Some(l) => Spot::Beta(c, l),
                None => Spot::Lambda(v, c),
            };
            self.numbers.iter().position(|n| n.spot == spot).map_or(f64::NAN, |at| standard[at])
        };
        (0..self.constructs).map(|c| self.items[c].iter().map(|v| of(c, *v)).collect()).collect()
    }

    pub(crate) fn r2(&self, state: &State) -> Vec<f64> {
        (0..self.constructs).map(|c| if self.is_explained(c) { 1.0 - state.psi[(c, c)] / state.between[(c, c)] } else { f64::NAN }).collect()
    }

    fn all_r2(&self, state: &State) -> Vec<f64> {
        let error = |v: usize| self.lifted[v].map_or(state.theta[(v, v)], |l| state.psi[(l, l)]);
        (0..self.variables.len()).map(|v| 1.0 - error(v) / state.implied[(v, v)]).collect()
    }
}

/// The covariances of a sample as CB-SEM wants them: over all rows.
pub(crate) fn known(sample: &Sample) -> Result<Known, String> {
    let n = sample.cases as f64;
    let d = &sample.deviations;
    let covariances = Mat::from_fn(d.len(), d.len(), |i, j| sample.correlations[(i, j)] * d[i] * d[j] * (n - 1.0) / n);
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

fn list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).into(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Finds the numbers, or says in words why there are none.
pub(crate) fn solve(layout: &Layout, known: &Known, how: &CbSem) -> Result<(Solved, Vec<f64>), String> {
    let (moments, free) = (layout.moments(), layout.free);
    if free > moments {
        let told = if layout.means { "variances, covariances and means" } else { "variances and covariances" };
        return Err(format!(
            "The model has {free} numbers to estimate, but the indicators only have {moments} {told} to estimate them from. Add indicators, take out paths or covariances, or fix some numbers."
        ));
    }
    let mut last = Trouble::Start;
    for again in [false, true] {
        let begin = layout.begin(known, how.start, again);
        match climb(layout, known, &begin, how.iterations, how.stop) {
            Ok(solved) => {
                if let Some(which) = unclear(layout, &solved.bends) {
                    let names: Vec<&str> = which.iter().take(4).map(|i| layout.first(*i).name.as_str()).collect();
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

/// Estimates a model from a sample.
pub fn estimate_cb(layout: &Layout, sample: &Sample, how: &CbSem, progress: &Progress) -> Result<CbEstimate, String> {
    if layout.means && !sample.has_means() {
        return Err("The means of the indicators aren't in this matrix. Estimate the model without means.".into());
    }
    let known = known(sample)?;
    let (Solved { state, rounds, bends }, began) = solve(layout, &known, how)?;
    progress.check()?;
    let certain =
        if layout.free > 0 { Cholesky::new(&bends).ok_or("The results are too uncertain to say anything about them. Change the model, or fix some numbers.")?.inverse() } else { Mat::zeros(0, 0) };

    // How everything else changes with each number that is estimated.
    let derived = layout.derive(&state);
    let flat = derived.all();
    let mut steep = Mat::zeros(flat.len(), layout.free);
    for at in 0..layout.free {
        // Small, as standardized values change fast where a variance is close to zero.
        let step = 1e-5 * (certain[(at, at)].sqrt()).min(1.0 + state.free[at].abs());
        let moved = |by: f64| {
            let mut free = state.free.clone();
            free[at] += by * step;
            layout.state(&free, &known).map(|s| layout.derive(&s).all())
        };
        if let [Some(far), Some(up), Some(down), Some(back)] = [2.0, 1.0, -1.0, -2.0].map(moved) {
            for i in 0..flat.len() {
                steep[(i, at)] = (8.0 * (up[i] - down[i]) - (far[i] - back[i])) / (12.0 * step);
            }
        }
    }
    let error_of = |row: &[f64]| (0..layout.free).map(|i| row[i] * dot(certain.row(i), row)).sum::<f64>().max(0.0);
    let errors: Vec<f64> = (0..flat.len())
        .map(|i| {
            let error = (error_of(steep.row(i)) / known.cases).sqrt();
            // What is the same whatever the numbers are, such as the loading of an only indicator.
            if error < 1e-9 * (1.0 + flat[i].abs()) { 0.0 } else { error }
        })
        .collect();
    let numbers: Vec<Estimated> = (0..layout.numbers.len())
        .map(|i| {
            let error = if let Role::Free(at) = layout.numbers[i].role { (certain[(at, at)] / known.cases).sqrt() } else { 0.0 };
            Estimated { value: layout.value(&state.free, i), error, standard: derived.standard[i], standard_error: errors[i] }
        })
        .collect();
    let k = layout.constructs;
    // The places of the lists in `flat`.
    let (squares, chains) = (k * k, layout.chains.len());
    let first = layout.numbers.len();
    let second = first + 2 * squares + chains;
    let at = |raw: usize, even: usize| Estimated { value: flat[raw], error: errors[raw], standard: flat[even], standard_error: errors[even] };
    let table = |skip: usize| Effects((0..k).map(|a| (0..k).map(|b| at(first + skip + a * k + b, second + skip + a * k + b)).collect()).collect());

    let pick = |m: &Mat| m.pick(&(0..k).collect::<Vec<_>>(), &(0..k).collect::<Vec<_>>());
    let covariances = pick(&state.between);
    let root: Vec<f64> = (0..k).map(|c| covariances[(c, c)].sqrt()).collect();
    let loadings = layout.loadings(&derived.standard);
    let measured = |c: usize| layout.reflective[c] && !layout.items[c].is_empty();
    let over = |of: &dyn Fn(usize) -> f64| (0..k).map(|c| if measured(c) { of(c) } else { f64::NAN }).collect::<Vec<_>>();
    let raw = |c: usize| {
        let block = known.covariances.pick(&layout.items[c], &layout.items[c]);
        let (n, own, all) = (block.rows as f64, (0..block.rows).map(|i| block[(i, i)]).sum::<f64>(), (0..block.rows).map(|i| block.row(i).iter().sum::<f64>()).sum::<f64>());
        if block.rows < 2 { 1.0 } else { n / (n - 1.0) * (1.0 - own / all) }
    };

    let null = nothing(&known);
    let apart = Mat::from_fn(layout.variables.len(), layout.variables.len(), |i, j| if i == j { known.covariances[(i, i)] } else { 0.0 });
    let moments = layout.moments() as f64;
    let means = |m: &'_ [f64]| layout.means.then(|| m.to_vec());
    let (own, same) = (means(&state.implied_means), means(&known.means));
    let trouble = "The fit can't be worked out, as the implied covariances contradict each other.";
    let fit = judge(&known, &Implied { covariances: &state.implied, means: own.as_deref(), parameters: layout.free as f64, moments }, null).ok_or(trouble)?;
    let nothing = judge(&known, &Implied { covariances: &apart, means: same.as_deref(), parameters: moments - null[1], moments }, null).ok_or(trouble)?;
    progress.check()?;

    let slopes = state.slopes(&known, layout.means);
    let scoring = Mat::from_fn(k, layout.variables.len(), |c, v| state.with[(v, c)]).times(&state.inverse());
    let mut out = CbEstimate {
        rounds,
        began: (0..layout.numbers.len()).map(|i| layout.value(&began, i)).collect(),
        total: table(0),
        indirect: table(squares),
        specific: (0..chains).map(|i| at(first + 2 * squares + i, second + 2 * squares + i)).collect(),
        r2: layout.r2(&state),
        item_r2: layout.all_r2(&state),
        correlations: Mat::from_fn(k, k, |a, b| if a == b { 1.0 } else { covariances[(a, b)] / (root[a] * root[b]) }),
        covariances,
        means: state.centres[..k].to_vec(),
        alpha: over(&|c| alpha(&sample.correlations.pick(&layout.items[c], &layout.items[c]))),
        raw_alpha: over(&raw),
        rho_c: over(&|c| rho_c(&loadings[c])),
        ave: over(&|c| ave(&loadings[c])),
        loadings,
        htmt: htmt(&layout.items, &layout.reflective, &sample.correlations),
        fit: [fit, nothing],
        residuals: layout.residuals(&known, &state, &certain),
        changes: layout.changes(&known, &state, &slopes, &certain, how.changes_from),
        mardia: mardia(sample, progress)?,
        scoring,
        observed: known.covariances.clone(),
        observed_means: known.means.clone(),
        implied_means: state.implied_means.clone(),
        notes: Vec::new(),
        implied: state.implied.clone(),
        numbers,
    };
    out.notes = notes(layout, sample, &out);
    Ok(out)
}

/// What a person should know before they trust these results.
fn notes(layout: &Layout, sample: &Sample, e: &CbEstimate) -> Vec<String> {
    let mut all = Vec::new();
    let below = |variance: bool| {
        let of = |(n, v): (&super::Number, &Estimated)| match n.spot {
            Spot::Psi(a, b) | Spot::Theta(a, b) if a == b && v.value < 0.0 && variance == matches!(n.of, mimamsa_model::Param::Variance { .. }) => Some(match &n.of {
                mimamsa_model::Param::Variance { construct } => construct.clone(),
                mimamsa_model::Param::ErrorVariance { indicator } => indicator.clone(),
                _ => n.name.clone(),
            }),
            _ => None,
        };
        layout.numbers.iter().zip(&e.numbers).filter_map(of).collect::<Vec<_>>()
    };
    for (names, what) in [(below(false), "error variance"), (below(true), "variance")] {
        if !names.is_empty() {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            all.push(format!("The {what} of {} came out negative, which can't be. The model may not suit the data, or there are too few rows.", list(&names)));
        }
    }
    let k = layout.constructs;
    if let Some((a, b)) = (0..k).flat_map(|a| (0..a).map(move |b| (b, a))).find(|(a, b)| e.correlations[(*a, *b)].abs() > 1.0) {
        all.push(format!("The correlation of {} and {} is beyond 1, which can't be. They may be the same construct.", layout.names[a], layout.names[b]));
    }
    if !sample.has_rows() && sample.deviations.iter().all(|d| *d == 1.0) {
        all.push("This is a correlation matrix. Standardized results and the fit are right, but standard errors and unstandardized results are for standardized indicators.".into());
    }
    if (sample.cases as f64) < 5.0 * layout.free as f64 {
        all.push(format!("There are only {:.1} rows for each number that was estimated. With fewer than 5, results can be far off.", sample.cases as f64 / layout.free as f64));
    }
    all
}

/// The constructs' scores in the rows that are used (the regression method),
/// one list for each construct.
pub fn factor_scores(layout: &Layout, sample: &Sample, estimate: &CbEstimate) -> Result<Vec<Vec<f64>>, String> {
    if !sample.has_rows() {
        return Err("Scores need rows of answers. This data is a matrix.".into());
    }
    let line = |c: usize| {
        let parts = (0..layout.variables.len()).map(|v| (v, estimate.scoring[(c, v)] * sample.deviations[v])).collect();
        let off: f64 = (0..layout.variables.len()).map(|v| estimate.scoring[(c, v)] * (estimate.observed_means[v] - estimate.implied_means[v])).sum();
        Line { parts, shift: estimate.means[c] + off }
    };
    Ok(sample.scores(&(0..layout.constructs).map(line).collect::<Vec<_>>()))
}

/// Begins where another sample ended.
pub(crate) fn solve_from(layout: &Layout, known: &Known, how: &CbSem, from: &[f64]) -> Option<Solved> {
    let rounds = how.iterations.min(200);
    climb(layout, known, from, rounds, how.stop.min(5)).ok().or_else(|| climb(layout, known, &layout.begin(known, Start::Data, true), rounds, how.stop.min(5)).ok())
}
