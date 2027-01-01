//! A model as a list of numbers, each with its place in the matrices that the
//! implied covariances are made of.

use std::collections::{HashMap, HashSet};

use mimamsa_model::{Constraint, Measurement, Model, Param};

use super::alike::Loose;
use super::product::{Expanded, Products, Times, expand};
use super::{CbSem, Means, Scale};
use crate::hold::{Hold, USUAL};
use crate::plan::Moderated;
use crate::sample::Sample;

/// Where a number stands. Latent variables are the constructs and, after them,
/// the indicators that lead to a construct or covary with one that does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// How much a variable (first) shows of a latent one.
    Lambda(usize, usize),
    /// To a latent variable (first) from another one.
    Beta(usize, usize),
    /// Variances and covariances of latent variables, or of what is unexplained of them.
    Psi(usize, usize),
    /// The same of the errors of variables.
    Theta(usize, usize),
    /// A variable's intercept.
    Nu(usize),
    /// A latent variable's mean or intercept.
    Alpha(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    /// Estimated, at this place in the list of all that are. Equal numbers share one.
    Free(usize),
    Fixed(f64),
}

/// One of the numbers of a model.
#[derive(Clone, Debug)]
pub struct Number {
    pub of: Param,
    /// Such as "QUAL → SAT".
    pub name: String,
    pub spot: Spot,
    pub role: Role,
    pub label: Option<String>,
    /// Where to begin, if the person said so.
    pub start: Option<f64>,
    /// Whether it has its value because of a constraint.
    pub given: bool,
}

#[derive(Clone, Debug)]
pub struct Layout {
    /// Of the latent variables. The constructs come first, as in the model.
    pub names: Vec<String>,
    pub constructs: usize,
    /// The different indicators of all constructs.
    pub variables: Vec<String>,
    /// Which of them belong to each construct.
    pub items: Vec<Vec<usize>>,
    pub reflective: Vec<bool>,
    /// The latent variable that stands for an indicator, if there is one.
    pub lifted: Vec<Option<usize>>,
    pub numbers: Vec<Number>,
    /// How many of them are estimated.
    pub free: usize,
    /// Whether means are part of the model.
    pub means: bool,
    /// The constructs whose paths lead to each construct.
    pub before: Vec<Vec<usize>>,
    /// Ways from one construct to another over at least one more.
    pub chains: Vec<Vec<usize>>,
    /// There are more ways than `CHAINS`, so some are left out.
    pub more_chains: bool,
    /// Variables that have to be made from others, by `Layout::data`.
    pub times: Vec<Times>,
    /// How they are made.
    pub multiplied: Products,
    pub moderated: Vec<Moderated>,
    /// Where each construct is held if it moderates something.
    pub holds: Vec<Vec<Hold>>,
}

/// More indirect ways than this are of no use to anyone.
const CHAINS: usize = 2000;

/// Collects the numbers, each once.
struct Maker<'a> {
    model: &'a Model,
    laid_down: HashMap<Param, &'a Constraint>,
    done: HashSet<Param>,
    numbers: Vec<Number>,
}

impl Maker<'_> {
    /// Adds a number. `usual` is its value if it isn't estimated as a rule.
    fn put(&mut self, of: Param, spot: Spot, usual: Option<f64>) {
        let key = of.sorted();
        if !self.done.insert(key.clone()) {
            return;
        }
        let rule = self.laid_down.get(&key);
        let role = match (rule.and_then(|r| r.fixed), rule, usual) {
            (Some(value), ..) => Role::Fixed(value),
            // A label doesn't free what is usually fixed, as in lavaan.
            (None, Some(rule), Some(value)) if rule.label.is_some() => Role::Fixed(value),
            (None, None, Some(value)) => Role::Fixed(value),
            _ => Role::Free(0),
        };
        let name = self.model.name_of(&of);
        self.numbers.push(Number { of, name, spot, role, label: rule.and_then(|r| r.label.clone()), start: rule.and_then(|r| r.start), given: rule.is_some_and(|r| r.fixed.is_some()) });
    }

    fn rule(&self, of: &Param) -> Option<&Constraint> {
        self.laid_down.get(&of.sorted()).copied()
    }

    /// Which of these numbers is 1 to give a construct its scale, if any.
    /// `others` can give it one too.
    fn marker(&self, of: &[Param], others: &[Param]) -> Option<usize> {
        let fixed = |p: &Param| self.rule(p).and_then(|r| r.fixed);
        let set = |p: &Param| fixed(p).is_some_and(|v| v != 0.0);
        let mut freed = false;
        for (i, p) in of.iter().enumerate() {
            match self.rule(p) {
                Some(r) if r.fixed == Some(0.0) => {}
                Some(r) if r.fixed.is_some() => return None,
                Some(r) if r.label.is_none() => freed = true,
                _ if freed && of.iter().chain(others).any(set) => return None,
                _ => return Some(i),
            }
        }
        None
    }
}

impl Layout {
    pub fn new(model: &Model, how: &CbSem) -> Result<Self, String> {
        Self::loose(model, how, Loose::default())
    }

    /// The same where some of what gives constructs their scale and place
    /// comes from elsewhere.
    pub(crate) fn loose(model: &Model, how: &CbSem, loose: Loose) -> Result<Self, String> {
        let Expanded { model: whole, times, moderated } = expand(model, how)?;
        let model = &whole;
        let constructs = model.constructs.len();
        if constructs == 0 {
            return Err("The model is empty.".into());
        }
        let (mut variables, mut known, mut items) = (Vec::new(), HashMap::new(), Vec::with_capacity(constructs));
        for c in &model.constructs {
            let own = c.indicators.iter().map(|i| {
                *known.entry(i.name.as_str()).or_insert_with(|| {
                    variables.push(i.name.clone());
                    variables.len() - 1
                })
            });
            items.push(own.collect::<Vec<usize>>());
        }
        if variables.is_empty() {
            return Err("The model has no indicators. Drag variables onto its constructs.".into());
        }
        let reflective: Vec<bool> = model.constructs.iter().map(|c| c.measurement == Measurement::Reflective || c.indicators.is_empty()).collect();
        if let Some(c) = (0..constructs).find(|c| how.measurement_only && !reflective[*c]) {
            return Err(format!("{} is formative, and a measurement model can't test that. Make it reflective, or estimate the whole model.", model.constructs[c].name));
        }
        let name = |c: usize| model.constructs[c].name.clone();
        let mut paths = Vec::new();
        for p in &model.paths {
            let (from, to) = (model.find(&p.from)?, model.find(&p.to)?);
            // Constructs without indicators are measured by others.
            if (!how.measurement_only || items[from].is_empty()) && !paths.contains(&(from, to)) {
                paths.push((from, to));
            }
        }
        let mut before = vec![Vec::new(); constructs];
        paths.iter().for_each(|(from, to)| before[*to].push(*from));
        if let Some(c) = (0..constructs).find(|c| items[*c].is_empty() && !paths.iter().any(|(from, _)| from == c)) {
            return Err(format!("{} has no indicators. Drag variables onto it.", name(c)));
        }

        // Which indicators have to stand among the latent variables.
        let owners = |v: usize, kind: bool| (0..constructs).filter(|c| reflective[*c] == kind && items[*c].contains(&v)).collect::<Vec<_>>();
        let mut up: Vec<bool> = (0..variables.len()).map(|v| !owners(v, false).is_empty()).collect();
        let place = |name: &String| known.get(name.as_str()).copied().ok_or_else(|| format!("{name} isn't an indicator in this model."));
        let pairs = model.error_covariances.iter().map(|c| Ok((place(&c.a)?, place(&c.b)?))).collect::<Result<Vec<_>, String>>()?;
        while let Some(&(a, b)) = pairs.iter().find(|(a, b)| up[*a] != up[*b]) {
            (up[a], up[b]) = (true, true);
        }
        let mut names: Vec<String> = (0..constructs).map(name).collect();
        let mut lifted = vec![None; variables.len()];
        for v in (0..variables.len()).filter(|v| up[*v]) {
            lifted[v] = Some(names.len());
            names.push(variables[v].clone());
        }

        let laid_down = model.constraints.iter().map(|c| (c.of.sorted(), c)).collect();
        let mut make = Maker { model, laid_down, done: HashSet::new(), numbers: Vec::new() };
        let loading = |c: usize, v: usize| Param::Loading { construct: names[c].clone(), indicator: variables[v].clone() };
        let path = |from: usize, to: usize| Param::Path { from: names[from].clone(), to: names[to].clone() };
        let variance = |c: usize| Param::Variance { construct: names[c].clone() };
        let error = |v: usize| Param::ErrorVariance { indicator: variables[v].clone() };

        // What gives each construct its scale: a loading, a path or its variance.
        let mut unit = vec![false; constructs];
        let (mut of_item, mut of_path) = (vec![None; constructs], vec![None; constructs]);
        for c in 0..constructs {
            let on: Vec<(usize, usize)> = paths.iter().copied().filter(|(from, _)| *from == c).collect();
            let (loadings, leads): (Vec<Param>, Vec<Param>) = (items[c].iter().map(|v| loading(c, *v)).collect(), on.iter().map(|(a, b)| path(*a, *b)).collect());
            let scaled = make.rule(&variance(c)).and_then(|r| r.fixed).is_some_and(|v| v > 0.0);
            if !reflective[c] {
                of_item[c] = make.marker(&loadings, &leads);
                continue;
            }
            let set = loadings.iter().chain(leads.iter().filter(|_| loadings.is_empty())).any(|p| make.rule(p).is_some_and(|r| r.fixed.is_some_and(|v| v != 0.0)));
            let freed = make.rule(&variance(c)).is_some_and(|r| r.fixed.is_none() && r.label.is_none());
            if scaled || how.scale == Scale::Variance && !set && !freed {
                unit[c] = true;
            } else if loadings.is_empty() {
                of_path[c] = make.marker(&leads, &[]).map(|i| on[i]);
            } else {
                of_item[c] = make.marker(&loadings, &[]);
            }
        }

        for c in 0..constructs {
            for (i, &v) in items[c].iter().enumerate() {
                let spot = match lifted[v] {
                    Some(l) if reflective[c] => Spot::Beta(l, c),
                    Some(l) => Spot::Beta(c, l),
                    None => Spot::Lambda(v, c),
                };
                make.put(loading(c, v), spot, (of_item[c] == Some(i)).then_some(1.0));
            }
        }
        for &(from, to) in &paths {
            make.put(path(from, to), Spot::Beta(to, from), (of_path[from] == Some((from, to))).then_some(1.0));
        }

        // What covaries: constructs that nothing leads to, what is drawn, and
        // what a constraint is about.
        let covariance = |a: usize, b: usize| Param::Covariance { a: names[a].clone(), b: names[b].clone() };
        let outside: Vec<usize> = (0..constructs).filter(|c| before[*c].is_empty() && reflective[*c]).collect();
        if how.correlate_exogenous || how.measurement_only {
            for (i, &b) in outside.iter().enumerate() {
                outside[..i].iter().for_each(|&a| make.put(covariance(a, b), Spot::Psi(b, a), None));
            }
        }
        for c in &model.covariances {
            let (a, b) = (model.find(&c.a)?, model.find(&c.b)?);
            if let Some(c) = [a, b].into_iter().find(|c| !reflective[*c]) {
                return Err(format!("{} is formative, so its indicators covary with other constructs, but not it itself. Delete its covariance.", names[c]));
            }
            make.put(covariance(a, b), Spot::Psi(a.max(b), a.min(b)), None);
        }
        for rule in &model.constraints {
            if let Param::Covariance { a, b } = &rule.of {
                let (a, b) = (model.find(a)?, model.find(b)?);
                make.put(covariance(a, b), Spot::Psi(a.max(b), a.min(b)), None);
            }
        }

        // The same for indicators. Formative ones are like constructs that
        // nothing leads to, unless they also measure another construct.
        let between = |a: usize, b: usize| Param::ErrorCovariance { a: variables[a].clone(), b: variables[b].clone() };
        let spot = |a: usize, b: usize| match (lifted[a], lifted[b]) {
            (Some(a), Some(b)) => Spot::Psi(a.max(b), a.min(b)),
            _ => Spot::Theta(a.max(b), a.min(b)),
        };
        let causes: Vec<usize> = (0..variables.len()).filter(|v| !owners(*v, false).is_empty() && owners(*v, true).is_empty()).collect();
        for (i, &b) in causes.iter().enumerate() {
            for &a in &causes[..i] {
                let together = owners(a, false).iter().any(|c| items[*c].contains(&b));
                if if together { how.correlate_formative } else { how.correlate_exogenous } {
                    make.put(between(a, b), spot(a, b), None);
                }
            }
            if let Some(l) = lifted[b].filter(|_| how.correlate_exogenous) {
                outside.iter().for_each(|&c| make.put(Param::Covariance { a: names[c].clone(), b: variables[b].clone() }, Spot::Psi(l, c), None));
            }
        }
        pairs.iter().for_each(|&(a, b)| make.put(between(a, b), spot(a, b), None));
        for rule in &model.constraints {
            if let Param::ErrorCovariance { a, b } = &rule.of {
                let (a, b) = (place(a)?, place(b)?);
                make.put(between(a, b), spot(a, b), None);
            }
        }

        for c in 0..constructs {
            // Loadings that are known from another group give a scale as well.
            let known = loose.variances && reflective[c] && !make.rule(&variance(c)).is_some_and(|r| r.fixed.is_some());
            make.put(variance(c), Spot::Psi(c, c), if unit[c] { (!known).then_some(1.0) } else { (!reflective[c]).then_some(0.0) });
        }
        for (v, as_construct) in lifted.iter().enumerate() {
            // An only indicator can't be told apart from its error.
            let only = matches!(owners(v, true)[..], [c] if items[c].len() == 1);
            make.put(error(v), as_construct.map_or(Spot::Theta(v, v), |l| Spot::Psi(l, l)), only.then_some(0.0));
        }
        if how.means != Means::None {
            let (of_constructs, of_items) = (matches!(how.means, Means::Constructs | Means::Both), how.means != Means::Constructs);
            for c in 0..constructs {
                let free = of_constructs || loose.means && !items[c].is_empty();
                make.put(Param::Mean { construct: names[c].clone() }, Spot::Alpha(c), (!free || !reflective[c]).then_some(0.0));
            }
            for v in 0..variables.len() {
                let free = of_items || causes.contains(&v);
                make.put(Param::Intercept { indicator: variables[v].clone() }, lifted[v].map_or(Spot::Nu(v), Spot::Alpha), (!free).then_some(0.0));
            }
        }

        let mut numbers = make.numbers;
        let free = count_free(&mut numbers);
        let mut out = Self {
            names,
            constructs,
            variables,
            items,
            reflective,
            lifted,
            numbers,
            free,
            means: how.means != Means::None,
            before,
            chains: Vec::new(),
            more_chains: false,
            times,
            multiplied: how.products,
            moderated,
            holds: vec![USUAL.to_vec(); constructs],
        };
        out.find_chains();
        Ok(out)
    }

    /// Holds moderators with only two answers at these, as `Plan::look_at`.
    pub fn look_at(&mut self, samples: &[&Sample]) {
        for m in self.moderated.iter().filter(|m| m.from != m.moderator) {
            [m.from, m.moderator].into_iter().for_each(|c| self.holds[c] = Hold::of(&self.items[c], samples));
        }
    }

    /// How many variances, covariances and means there are to estimate from.
    pub fn moments(&self) -> usize {
        let p = self.variables.len();
        p * (p + 1) / 2 + if self.means { p } else { 0 }
    }

    /// Whether paths lead to this construct.
    pub fn is_explained(&self, construct: usize) -> bool {
        !self.before[construct].is_empty()
    }

    fn find_chains(&mut self) {
        let mut after = vec![Vec::new(); self.constructs];
        for (to, before) in self.before.iter().enumerate() {
            before.iter().for_each(|from| after[*from].push(to));
        }
        for from in 0..self.constructs {
            self.more_chains |= !self.follow(&after, &mut vec![from]);
        }
    }

    /// Goes on along every path from the end of this way, but never back to
    /// where it has been. False if there are too many.
    fn follow(&mut self, after: &[Vec<usize>], way: &mut Vec<usize>) -> bool {
        for &next in &after[way[way.len() - 1]] {
            if way.contains(&next) {
                continue;
            }
            way.push(next);
            if way.len() > 2 {
                if self.chains.len() == CHAINS {
                    return false;
                }
                self.chains.push(way.clone());
            }
            if !self.follow(after, way) {
                return false;
            }
            way.pop();
        }
        true
    }
}

/// Numbers the free ones. Those with the same label share a place, or the
/// value of one that is fixed.
fn count_free(numbers: &mut [Number]) -> usize {
    let mut fixed = HashMap::new();
    for n in numbers.iter() {
        if let (Some(label), Role::Fixed(value)) = (&n.label, n.role) {
            fixed.entry(label.clone()).or_insert(value);
        }
    }
    let (mut places, mut free) = (HashMap::new(), 0);
    for n in numbers.iter_mut().filter(|n| matches!(n.role, Role::Free(_))) {
        if let Some(value) = n.label.as_ref().and_then(|l| fixed.get(l)) {
            n.role = Role::Fixed(*value);
            continue;
        }
        let place = n.label.clone().map_or(free, |label| *places.entry(label).or_insert(free));
        n.role = Role::Free(place);
        free = free.max(place + 1);
    }
    free
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::tests::survey;
    use mimamsa_model::Kind;

    fn names(l: &Layout, which: impl Fn(&Number) -> bool) -> Vec<&str> {
        l.numbers.iter().filter(|n| which(n)).map(|n| n.name.as_str()).collect()
    }

    fn rule(of: Param, fixed: Option<f64>, label: Option<&str>) -> Constraint {
        Constraint { of, fixed, label: label.map(Into::into), start: None }
    }

    #[test]
    fn a_model_becomes_a_list_of_numbers() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        let l = Layout::new(&m, &CbSem::default()).unwrap();
        // 14 loadings, 7 paths, 3 covariances, 6 + 20 variances.
        assert_eq!((l.free, l.moments(), l.numbers.len()), (50, 210, 56));
        assert_eq!(names(&l, |n| n.role == Role::Fixed(1.0)).len(), 6);
        assert_eq!(names(&l, |n| matches!(n.of, Param::Covariance { .. })), ["QUAL ↔ PRICE", "QUAL ↔ SWITCH", "PRICE ↔ SWITCH"]);
        let cfa = Layout::new(&m, &CbSem { measurement_only: true, ..CbSem::default() }).unwrap();
        assert_eq!((cfa.free, cfa.chains.len()), (55, 0));
        assert_eq!(Layout::new(&m, &CbSem { scale: Scale::Variance, ..CbSem::default() }).unwrap().free, 50);
        assert_eq!(Layout::new(&m, &CbSem { means: Means::Indicators, ..CbSem::default() }).unwrap().free, 70);
        assert_eq!(Layout::new(&m, &CbSem { correlate_exogenous: false, ..CbSem::default() }).unwrap().free, 47);
    }

    #[test]
    fn labels_make_numbers_equal() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        let loading = |i: usize| Param::Loading { construct: "QUAL".into(), indicator: format!("QUAL{i}") };
        m.constrain(rule(loading(3), None, Some("a"))).unwrap();
        m.constrain(rule(loading(4), None, Some("a"))).unwrap();
        let l = Layout::new(&m, &CbSem::default()).unwrap();
        assert_eq!((l.free, l.numbers[2].role), (49, l.numbers[3].role));
        // The first loading is 1, so those equal to it are as well.
        m.constrain(rule(loading(1), None, Some("a"))).unwrap();
        let l = Layout::new(&m, &CbSem::default()).unwrap();
        assert_eq!((l.free, l.numbers[3].role), (48, Role::Fixed(1.0)));
    }

    #[test]
    fn a_scale_can_come_from_elsewhere() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        let loading = |i: usize| Param::Loading { construct: "QUAL".into(), indicator: format!("QUAL{i}") };
        let fixed =
            |m: &Model| Layout::new(m, &CbSem::default()).unwrap().numbers[..4].iter().map(|n| if let Role::Fixed(v) = n.role { v } else { f64::NAN }).map(|v| format!("{v}")).collect::<Vec<_>>();
        // Set free, the first one hands over to the second.
        m.constrain(rule(loading(1), None, None)).unwrap();
        assert_eq!(fixed(&m), ["NaN", "1", "NaN", "NaN"]);
        m.constrain(rule(loading(4), Some(0.5), None)).unwrap();
        assert_eq!(fixed(&m), ["NaN", "NaN", "NaN", "0.5"]);
        m.constraints.clear();
        m.constrain(rule(loading(1), Some(0.0), None)).unwrap();
        m.constrain(rule(loading(2), Some(1.0), None)).unwrap();
        assert_eq!(fixed(&m), ["0", "1", "NaN", "NaN"]);
        m.constraints.clear();
        m.constrain(rule(Param::Variance { construct: "QUAL".into() }, Some(1.0), None)).unwrap();
        assert_eq!(fixed(&m), ["NaN"; 4]);
    }

    #[test]
    fn causes_stand_among_the_constructs() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        m.constructs[1].measurement = Measurement::Formative;
        let l = Layout::new(&m, &CbSem::default()).unwrap();
        assert_eq!((l.names.len(), l.lifted[4], l.lifted[0]), (9, Some(6), None));
        let price = |n: &Number| n.name.contains("PRICE");
        // Two weights, a path, three variances, three covariances within and
        // six with QUAL and SWITCH.
        assert_eq!(names(&l, |n| price(n) && matches!(n.role, Role::Free(_))).len(), 2 + 1 + 3 + 3 + 6);
        assert_eq!(names(&l, |n| price(n) && n.role == Role::Fixed(0.0)), ["Variance of PRICE"]);
        let error = Layout::new(&m, &CbSem { measurement_only: true, ..CbSem::default() }).unwrap_err();
        assert!(error.contains("PRICE is formative"), "{error}");
    }

    #[test]
    fn circles_are_followed_once() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        m.connect("LOY", "SAT").unwrap();
        let l = Layout::new(&m, &CbSem::default()).unwrap();
        assert!(l.chains.iter().all(|c| (0..c.len()).all(|i| !c[..i].contains(&c[i]))) && l.chains.contains(&vec![4, 5, 3]));
    }
}
