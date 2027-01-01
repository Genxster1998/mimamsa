//! Where the estimation begins. The closer that is, the fewer rounds it takes.

use super::Start;
use super::layout::{Layout, Role, Spot};
use super::solve::Known;
use crate::matrix::{Cholesky, Mat};

/// What the covariances suggest about the constructs.
struct Guess {
    /// A loading for each of a construct's indicators, or a weight.
    loadings: Vec<Vec<f64>>,
    /// Variances and covariances of the constructs. NaN for those without indicators.
    between: Mat,
}

impl Layout {
    /// Values to begin with for all numbers that are estimated. The second
    /// try is plainer, in case the first leads nowhere.
    pub(crate) fn begin(&self, known: &Known, how: Start, again: bool) -> Vec<f64> {
        let s = &known.covariances;
        let guess = self.guess(s);
        let simple = how == Start::OneZero;
        let plain = simple || again;
        let mut free = vec![f64::NAN; self.free];
        for n in &self.numbers {
            let Role::Free(at) = n.role else { continue };
            if let Some(start) = n.start {
                free[at] = start;
            } else if free[at].is_nan() {
                free[at] = match n.spot {
                    Spot::Lambda(..) if simple => 1.0,
                    Spot::Psi(a, b) | Spot::Theta(a, b) if simple => f64::from(u8::from(a == b)),
                    Spot::Lambda(v, c) => self.loading(&guess, v, c),
                    Spot::Theta(a, b) if a == b => self.error(&guess, s, a),
                    Spot::Theta(..) => 0.0,
                    Spot::Beta(to, from) => self.step(&guess, to, from, plain),
                    Spot::Psi(a, b) => self.spread(&guess, s, a, b, plain),
                    Spot::Nu(v) => known.means[v],
                    Spot::Alpha(l) => self.lifted.iter().position(|o| *o == Some(l)).map_or(0.0, |v| known.means[v]),
                };
            }
        }
        if self.means {
            self.centre(known, &mut free);
        }
        free
    }

    fn fixed(&self, spot: Spot) -> Option<f64> {
        self.numbers.iter().find(|n| n.spot == spot).and_then(|n| if let Role::Fixed(v) = n.role { Some(v) } else { None })
    }

    fn guess(&self, s: &Mat) -> Guess {
        let mut loadings = Vec::new();
        for c in 0..self.constructs {
            let items = &self.items[c];
            if items.is_empty() {
                loadings.push(Vec::new());
                continue;
            }
            if !self.reflective[c] {
                // Each of them counts as much as the first.
                let fixed = |v: usize| self.lifted[v].and_then(|l| self.fixed(Spot::Beta(c, l)));
                loadings.push(items.iter().map(|&v| fixed(v).unwrap_or_else(|| (s[(items[0], items[0])] / s[(v, v)]).sqrt())).collect());
                continue;
            }
            let fixed: Vec<Option<f64>> = items.iter().map(|&v| self.fixed(self.lifted[v].map_or(Spot::Lambda(v, c), |l| Spot::Beta(l, c)))).collect();
            let first = fixed.iter().position(|f| f.is_some_and(|f| f != 0.0)).unwrap_or(0);
            let r = items[first];
            let against = |j: usize| {
                let others = || items.iter().filter(|l| **l != r && **l != items[j]);
                let below: f64 = others().map(|l| s[(r, *l)].powi(2)).sum();
                let ratio = others().map(|l| s[(items[j], *l)] * s[(r, *l)]).sum::<f64>() / below;
                let most = (s[(items[j], items[j])] / s[(r, r)]).sqrt();
                if ratio.is_finite() && ratio != 0.0 { ratio.clamp(-3.0 * most, 3.0 * most) } else { most * s[(r, items[j])].signum() }
            };
            let unit = fixed[first].filter(|f| *f != 0.0).unwrap_or(1.0);
            loadings.push((0..items.len()).map(|j| fixed[j].unwrap_or_else(|| if j == first { unit } else { unit * against(j) })).collect::<Vec<_>>());
        }
        let count = self.constructs;
        // What a construct's score is made of: a sum of formative indicators,
        // or an average of what the others say.
        let parts: Vec<Vec<f64>> = (0..count)
            .map(|c| {
                let size: f64 = if self.reflective[c] { loadings[c].iter().map(|l| l * l).sum() } else { 1.0 };
                loadings[c].iter().map(|l| l / size).collect()
            })
            .collect();
        let mut between = Mat::from_fn(count, count, |a, b| {
            let (mut sum, mut left) = (0.0, 0.0);
            for (i, &v) in self.items[a].iter().enumerate() {
                for (j, &w) in self.items[b].iter().enumerate() {
                    if v == w && self.reflective[a] && self.reflective[b] {
                        // An indicator goes together with itself by its error too.
                        left += parts[a][i] * loadings[a][i] * parts[b][j] * loadings[b][j];
                    } else {
                        sum += parts[a][i] * parts[b][j] * s[(v, w)];
                    }
                }
            }
            if self.items[a].is_empty() || self.items[b].is_empty() { f64::NAN } else { sum / (1.0 - left).max(0.05) }
        });
        for c in (0..count).filter(|c| self.reflective[*c] && !self.items[*c].is_empty()) {
            // Between a tenth and all but a tenth of what the first one shows.
            let (v, l) = self.items[c].iter().zip(&loadings[c]).find(|(_, l)| **l != 0.0).map_or((self.items[c][0], 1.0), |(v, l)| (*v, *l));
            let whole = s[(v, v)] / (l * l);
            let only = self.items[c].len() == 1;
            let usual = if only { if self.error_is_zero(v) { 1.0 } else { 0.6 } } else { (between[(c, c)] / whole).clamp(0.1, 0.9) };
            between[(c, c)] = whole * if usual.is_finite() { usual } else { 0.5 };
        }
        for a in 0..count {
            for b in 0..a {
                let most = 0.9 * (between[(a, a)] * between[(b, b)]).sqrt();
                let value = between[(a, b)].clamp(-most.max(0.0), most.max(0.0));
                (between[(a, b)], between[(b, a)]) = (value, value);
            }
        }
        Guess { loadings, between }
    }

    fn error_is_zero(&self, v: usize) -> bool {
        self.fixed(self.lifted[v].map_or(Spot::Theta(v, v), |l| Spot::Psi(l, l))) == Some(0.0)
    }

    /// How much larger a construct is meant to be than its loadings say: if
    /// its variance is fixed, they have to carry the rest.
    fn size(&self, guess: &Guess, c: usize) -> f64 {
        match self.fixed(Spot::Psi(c, c)) {
            Some(v) if v > 0.0 && self.reflective[c] && guess.between[(c, c)] > 0.0 => (guess.between[(c, c)] / v).sqrt(),
            _ => 1.0,
        }
    }

    fn loading(&self, guess: &Guess, v: usize, c: usize) -> f64 {
        self.items[c].iter().position(|i| *i == v).map_or(1.0, |i| guess.loadings[c][i] * self.size(guess, c))
    }

    fn error(&self, guess: &Guess, s: &Mat, v: usize) -> f64 {
        let owners: Vec<(usize, usize)> = (0..self.constructs).filter(|c| self.reflective[*c]).filter_map(|c| Some((c, self.items[c].iter().position(|i| *i == v)?))).collect();
        match owners[..] {
            [(c, i)] => (s[(v, v)] - guess.loadings[c][i].powi(2) * guess.between[(c, c)]).max(0.1 * s[(v, v)]),
            _ => 0.5 * s[(v, v)],
        }
    }

    fn known(&self, c: usize) -> bool {
        c < self.constructs && !self.items[c].is_empty()
    }

    /// A path, a formative indicator's weight, or the loading of an indicator
    /// that stands among the constructs.
    fn step(&self, guess: &Guess, to: usize, from: usize, plain: bool) -> f64 {
        let variable = |l: usize| self.lifted.iter().position(|o| *o == Some(l));
        if let Some(v) = variable(to) {
            return self.loading(guess, v, from);
        }
        if let Some(v) = variable(from) {
            return self.items[to].iter().position(|i| *i == v).map_or(0.0, |i| guess.loadings[to][i]);
        }
        if !self.known(from) {
            // It is measured by the constructs it leads to. Each shows as much
            // of it as the one that gives it its scale.
            let on: Vec<(usize, Option<f64>)> = self.numbers.iter().filter_map(|n| if let Spot::Beta(t, f) = n.spot { (f == from).then(|| (t, self.fixed(n.spot))) } else { None }).collect();
            let first = on.iter().find(|(_, f)| f.is_some_and(|f| f != 0.0)).or(on.first()).map_or(to, |(t, _)| *t);
            let ratio = (guess.between[(to, to)] / guess.between[(first, first)]).sqrt();
            let sign = if first == to || guess.between[(to, first)] >= 0.0 { 1.0 } else { -1.0 };
            return if ratio.is_finite() { sign * ratio * self.size(guess, first).recip() } else { 0.5 };
        }
        let on = &self.before[to];
        if plain || !self.known(to) || on.iter().any(|c| !self.known(*c)) {
            return 0.0;
        }
        let g = &guess.between;
        let v = Mat::from_fn(on.len(), on.len(), |i, j| g[(on[i], on[j])] * if i == j { 1.05 } else { 1.0 });
        let Some(b) = Cholesky::new(&v).map(|c| c.solve(&on.iter().map(|o| g[(*o, to)]).collect::<Vec<_>>())) else { return 0.0 };
        on.iter().position(|o| *o == from).map_or(0.0, |i| b[i] * self.size(guess, from) / self.size(guess, to))
    }

    /// Variances and covariances of constructs, and of indicators among them.
    fn spread(&self, guess: &Guess, s: &Mat, a: usize, b: usize, plain: bool) -> f64 {
        let variable = |l: usize| self.lifted.iter().position(|o| *o == Some(l));
        let g = &guess.between;
        match (variable(a), variable(b)) {
            (Some(v), Some(w)) => {
                let measures = |v: usize| (0..self.constructs).any(|c| self.reflective[c] && self.items[c].contains(&v));
                match (v == w, measures(v) || measures(w)) {
                    (true, true) => self.error(guess, s, v),
                    (false, true) => 0.0,
                    _ => s[(v, w)],
                }
            }
            (Some(v), None) | (None, Some(v)) => {
                let c = if a < self.constructs { a } else { b };
                if plain || !self.known(c) {
                    return 0.0;
                }
                let size: f64 = guess.loadings[c].iter().map(|l| l * l).sum();
                self.items[c].iter().zip(&guess.loadings[c]).map(|(i, l)| s[(v, *i)] * l).sum::<f64>() / size / self.size(guess, c)
            }
            (None, None) if a == b => {
                if !self.known(a) {
                    // Half of what the first construct it leads to varies.
                    let first = self.numbers.iter().find_map(|n| if let Spot::Beta(t, f) = n.spot { (f == a).then_some(t) } else { None });
                    return first.map(|t| 0.5 * g[(t, t)]).filter(|v| *v > 0.0).unwrap_or(0.5);
                }
                let on = &self.before[a];
                if on.is_empty() || plain {
                    return g[(a, a)].max(1e-3);
                }
                if on.iter().any(|c| !self.known(*c)) {
                    return 0.5 * g[(a, a)];
                }
                let v = Mat::from_fn(on.len(), on.len(), |i, j| g[(on[i], on[j])] * if i == j { 1.05 } else { 1.0 });
                let with: Vec<f64> = on.iter().map(|o| g[(*o, a)]).collect();
                let explained = Cholesky::new(&v).map_or(0.0, |c| c.solve(&with).iter().zip(&with).map(|(a, b)| a * b).sum::<f64>());
                (g[(a, a)] - explained).max(0.2 * g[(a, a)])
            }
            (None, None) => {
                let outside = |c: usize| self.before[c].is_empty() && self.known(c);
                if plain || !outside(a) || !outside(b) { 0.0 } else { g[(a, b)] / (self.size(guess, a) * self.size(guess, b)) }
            }
        }
    }

    /// Means of constructs that fit the indicators whose intercepts are known.
    fn centre(&self, known: &Known, free: &mut [f64]) {
        let open: Vec<(usize, usize)> = self
            .numbers
            .iter()
            .filter_map(|n| match (n.spot, n.role) {
                (Spot::Alpha(l), Role::Free(at)) if l < self.constructs && n.start.is_none() => Some((l, at)),
                _ => None,
            })
            .collect();
        if open.is_empty() {
            return;
        }
        open.iter().for_each(|(_, at)| free[*at] = 0.0);
        let Some(state) = self.state(free, known) else { return };
        let settled = |v: &usize| self.numbers.iter().any(|n| n.spot == Spot::Nu(*v) && matches!(n.role, Role::Fixed(_)));
        let rows: Vec<usize> = (0..self.variables.len()).filter(settled).collect();
        let over = |f: &dyn Fn(usize) -> f64| rows.iter().map(|&v| f(v) / known.covariances[(v, v)]).sum::<f64>();
        let x = Mat::from_fn(open.len(), open.len(), |i, j| over(&|v| state.shows[(v, open[i].0)] * state.shows[(v, open[j].0)]) * if i == j { 1.0 + 1e-6 } else { 1.0 });
        let y: Vec<f64> = open.iter().map(|(l, _)| over(&|v| state.shows[(v, *l)] * (known.means[v] - state.implied_means[v]))).collect();
        if let Some(b) = Cholesky::new(&x).map(|c| c.solve(&y)) {
            open.iter().zip(b).for_each(|((_, at), b)| free[*at] = b);
        }
    }
}
