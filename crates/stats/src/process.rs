//! Mediation and moderation with regressions, as in Hayes's PROCESS: each
//! construct's score is the mean of its indicators, each explained construct
//! gets a regression, and effects are put together from their coefficients.

use mimamsa_data::{Data, Progress, Rows};
use mimamsa_model::Model;
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::bootstrap::{Again, Bootstrap, Bootstrapped, Part, quantile, repeat};
use crate::chance::{f_above, t_quantile};
use crate::copula::{Normality, normality, of_columns};
use crate::linear::{Checked, Coefficient, Linear, Regression, Robust, copula_of, fitted};
use crate::plan::Plan;
use crate::table::{Cross, Table};

/// In which units scores are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// As they are, such as from 1 to 7.
    #[default]
    Unstandardized,
    /// From their mean. Where there is a moderator, the effect of a path is then that at its mean.
    MeanCentred,
    /// In standard deviations from their mean.
    Standardized,
}

impl Metric {
    pub const ALL: [Self; 3] = [Self::Unstandardized, Self::MeanCentred, Self::Standardized];

    pub fn name(self) -> &'static str {
        match self {
            Self::Unstandardized => "Unstandardized",
            Self::MeanCentred => "Mean-centred",
            Self::Standardized => "Standardized",
        }
    }
}

/// For which values of a moderator effects are worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    /// Its mean, and one standard deviation below and above it.
    #[default]
    Deviations,
    /// Its 16th, 50th and 84th percentile. Better for skewed moderators.
    Percentiles,
}

impl Probe {
    pub const ALL: [Self; 2] = [Self::Deviations, Self::Percentiles];

    pub fn name(self) -> &'static str {
        match self {
            Self::Deviations => "Mean and one SD",
            Self::Percentiles => "16%, 50% and 84%",
        }
    }
}

/// How a path analysis with regressions is done.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Process {
    /// In which units scores are.
    pub metric: Metric,
    /// Variables that are held constant: they explain every explained construct too, without being in the model.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<String>,
    /// Which standard errors the regressions get. Robust ones are also right if the residuals spread unevenly.
    pub errors: Robust,
    /// For which values of a moderator effects are worked out. Both of them, if it only has two.
    pub probe: Probe,
}

/// A value of a moderator, and what it is called.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub name: String,
    pub value: f64,
}

/// What explains one construct.
#[derive(Clone, Debug)]
pub struct Equation {
    pub construct: usize,
    /// Which of `Processed::names` are in it, in the order of its coefficients.
    pub terms: Vec<usize>,
    pub fit: Linear,
    /// How much R² each product adds, unless it is part of a larger one.
    pub changes: Vec<Added>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Added {
    pub term: usize,
    pub r2: f64,
    pub test: Checked,
}

/// The effect of a path while its moderators have some values.
#[derive(Clone, Debug)]
pub struct Probed {
    /// One for each moderator.
    pub at: Vec<Held>,
    pub effect: Coefficient,
    /// What is predicted while the construct that the path starts from is low
    /// and high. None if it moderates itself, as that is no straight line.
    pub line: Option<[[f64; 2]; 2]>,
}

/// The effect of a path that depends on moderators.
#[derive(Clone, Debug)]
pub struct Slope {
    pub from: usize,
    pub to: usize,
    pub moderators: Vec<usize>,
    /// For some values of each moderator.
    pub places: Vec<Probed>,
    /// Where it starts or stops to be significant (Johnson and Neyman), and
    /// which part of the rows is below. Only for a single moderator.
    pub bounds: Vec<[f64; 2]>,
    /// From the lowest to the highest value of a single moderator: that value,
    /// the effect, and its confidence interval.
    pub curve: Vec<[f64; 4]>,
}

/// An indirect way from one construct to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub nodes: Vec<usize>,
    /// What changes the effect of any of its paths.
    pub moderators: Vec<usize>,
    /// The values of these for which its effect is worked out.
    pub places: Vec<Vec<Held>>,
}

/// How much an indirect effect changes if a moderator rises by one.
#[derive(Clone, Debug, PartialEq)]
pub struct Index {
    pub way: usize,
    /// The only path on it that depends on something.
    pub path: [usize; 2],
    /// The moderator, or those whose joint rise it is about.
    pub by: Vec<usize>,
    /// Another moderator, and the value it has meanwhile.
    pub held: Option<(usize, Held)>,
}

/// Two constructs of which one affects the other, directly or on some ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub from: usize,
    pub to: usize,
    pub direct: bool,
    pub ways: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Processed {
    pub rows: usize,
    pub left_out: usize,
    /// Of the constructs, then the products, then the control variables, then
    /// the Gaussian copulas.
    pub names: Vec<String>,
    pub constructs: usize,
    /// Of the scores before they were centred or standardized.
    pub means: Vec<f64>,
    pub deviations: Vec<f64>,
    /// Cronbach's alpha of each construct with more than one indicator.
    pub alpha: Vec<Option<f64>>,
    pub equations: Vec<Equation>,
    pub slopes: Vec<Slope>,
    pub ways: Vec<Way>,
    /// There are more indirect ways than can be listed.
    pub more_ways: bool,
    /// Some ways have so many moderators that not every mix of their values is worked out.
    pub too_many: bool,
    pub indices: Vec<Index>,
    pub pairs: Vec<Pair>,
    /// How far constructs with a Gaussian copula are from a normal distribution.
    pub normality: Vec<(usize, Normality)>,
    /// `Paths` are the coefficients of all equations without intercepts,
    /// `Specific` the effects along `ways` with moderators at their means,
    /// `Conditional` the same for each of their places, `Index` is for
    /// `indices`, and `Indirect` and `Total` are for `pairs`.
    pub tested: Bootstrapped,
}

/// A moderated path: from, to, and the product that stands for it.
type Focus = (usize, usize, usize);

/// What the model asks for, and where moderators are held.
struct Frame {
    constructs: usize,
    /// The factors of each product.
    products: Vec<Vec<usize>>,
    /// Each explained construct with the columns that explain it.
    equations: Vec<(usize, Vec<usize>)>,
    focal: Vec<Focus>,
    ways: Vec<Way>,
    indices: Vec<Index>,
    pairs: Vec<Pair>,
    /// Of the constructs, in the units that are used.
    centres: Vec<f64>,
    copulas: Vec<Copied>,
}

/// A Gaussian copula: the columns that explain something together, and which
/// of them it is for.
struct Copied {
    on: Vec<usize>,
    of: usize,
}

impl Copied {
    fn term(&self, columns: &[&[f64]], counts: Option<&[u8]>) -> Option<Vec<f64>> {
        let on: Vec<&[f64]> = self.on.iter().map(|c| columns[*c]).collect();
        of_columns(&on, &[self.of], counts).pop()?
    }
}

/// The most mixes of values of moderators for one effect: three values of three.
const MIXES: usize = 27;
/// How finely the chart of an effect follows its moderator.
const CURVE: usize = 40;

impl Frame {
    /// By how much a construct rises if another one that explains it does by
    /// one, with all constructs at these values.
    fn partial(&self, b: &[Vec<f64>], from: usize, to: usize, at: &[f64]) -> f64 {
        let Some(equation) = self.equations.iter().position(|(c, _)| *c == to) else { return 0.0 };
        self.gradient(equation, from, at).iter().zip(&b[equation]).map(|(g, b)| g * b).sum()
    }

    /// How much each coefficient of an equation counts for that.
    fn gradient(&self, equation: usize, from: usize, at: &[f64]) -> Vec<f64> {
        let one = |term: &usize| match term {
            t if *t == from => 1.0,
            t if *t >= self.constructs && *t < self.constructs + self.products.len() => {
                let factors = &self.products[*t - self.constructs];
                // Each place where it stands in the product, one after the other.
                let without = |left: usize| factors.iter().enumerate().filter(|(i, _)| *i != left).map(|(_, f)| at[*f]).product::<f64>();
                (0..factors.len()).filter(|i| factors[*i] == from).map(without).sum()
            }
            _ => 0.0,
        };
        self.equations[equation].1.iter().map(one).collect()
    }

    /// The products that stand for how this path depends on others.
    fn moderates(&self, path: &[usize]) -> Vec<usize> {
        self.focal.iter().filter(|(from, to, _)| [*from, *to] == path).map(|(.., product)| *product).collect()
    }

    /// What the start of this path is multiplied by in one of them.
    fn others(&self, path: &[usize], product: usize) -> Vec<usize> {
        let mut others = self.products[product - self.constructs].clone();
        others.remove(others.iter().position(|f| *f == path[0]).unwrap_or(0));
        others
    }

    /// How much the path of an index rises with its moderators.
    fn gain(&self, b: &[Vec<f64>], index: &Index, at: &[f64]) -> f64 {
        let Some(equation) = self.equations.iter().position(|(c, _)| *c == index.path[1]) else { return 0.0 };
        let one = |product: usize| {
            let others = self.others(&index.path, product);
            let has = index.by.iter().all(|m| others.contains(m));
            let term = self.equations[equation].1.iter().position(|t| *t == product).filter(|_| has);
            term.map_or(0.0, |t| b[equation][t] * others.iter().filter(|o| !index.by.contains(o)).map(|o| at[*o]).product::<f64>())
        };
        self.moderates(&index.path).into_iter().map(one).sum()
    }

    /// The constructs that it depends on.
    fn moderators(&self, path: &[usize]) -> Vec<usize> {
        let mut all: Vec<usize> = Vec::new();
        for product in self.moderates(path) {
            self.others(path, product).into_iter().for_each(|m| {
                if !all.contains(&m) {
                    all.push(m)
                }
            });
        }
        all
    }

    fn along(&self, b: &[Vec<f64>], way: &[usize], at: &[f64]) -> f64 {
        way.windows(2).map(|p| self.partial(b, p[0], p[1], at)).product()
    }

    /// The means of all constructs, but some moderators at other values.
    fn held(&self, moderators: &[usize], values: &[Held]) -> Vec<f64> {
        let mut at = self.centres.clone();
        moderators.iter().zip(values).for_each(|(m, held)| at[*m] = held.value);
        at
    }

    /// All effects that come from these coefficients.
    fn effects(&self, b: &[Vec<f64>]) -> Vec<(Part, Vec<f64>)> {
        let specific: Vec<f64> = self.ways.iter().map(|w| self.along(b, &w.nodes, &self.centres)).collect();
        let places = |w: &Way| w.places.iter().map(|values| self.along(b, &w.nodes, &self.held(&w.moderators, values))).collect::<Vec<_>>();
        let index = |i: &Index| {
            let mut at = self.centres.clone();
            i.held.iter().for_each(|(m, held)| at[*m] = held.value);
            let path = |p: &[usize]| if p == i.path { self.gain(b, i, &at) } else { self.partial(b, p[0], p[1], &self.centres) };
            self.ways[i.way].nodes.windows(2).map(path).product()
        };
        let indirect = |p: &Pair| {
            let sum: f64 = self.ways.iter().zip(&specific).filter(|(w, _)| (w.nodes[0], w.nodes[w.nodes.len() - 1]) == (p.from, p.to)).map(|(_, v)| v).sum();
            if p.ways > 0 { sum } else { f64::NAN }
        };
        let indirect: Vec<f64> = self.pairs.iter().map(indirect).collect();
        let total = |(p, indirect): (&Pair, &f64)| if p.direct { self.partial(b, p.from, p.to, &self.centres) } else { 0.0 } + if p.ways > 0 { *indirect } else { 0.0 };
        let total = self.pairs.iter().zip(&indirect).map(total).collect();
        vec![
            (Part::Paths, b.concat()),
            (Part::Conditional, self.ways.iter().flat_map(places).collect()),
            (Part::Index, self.indices.iter().map(index).collect()),
            (Part::Total, total),
            (Part::Indirect, indirect),
            (Part::Specific, specific),
        ]
    }
}

struct Run<'a> {
    frame: &'a Frame,
    columns: Vec<&'a [f64]>,
}

impl Again for Run<'_> {
    type Spare = ();

    fn spare(&self) {}

    fn again(&self, counts: &[u8], (): &mut (), _: bool) -> Option<(Vec<f32>, Vec<f64>)> {
        let copulas = self.frame.copulas.iter().map(|c| c.term(&self.columns, Some(counts))).collect::<Option<Vec<_>>>()?;
        let mut columns = self.columns.clone();
        let first = columns.len() - copulas.len();
        copulas.iter().enumerate().for_each(|(i, c)| columns[first + i] = c);
        let cross = Cross::counted(&columns, counts, true)?;
        let b = self.frame.equations.iter().map(|(y, terms)| cross.solve(terms, *y).map(|s| s.b)).collect::<Option<Vec<_>>>()?;
        Some((self.frame.effects(&b).into_iter().flat_map(|(_, v)| v).map(|v| v as f32).collect(), Vec::new()))
    }
}

/// The values of a moderator for which effects are worked out.
fn levels(scores: &[f64], centre: f64, deviation: f64, probe: Probe) -> Vec<Held> {
    let held = |name: &str, value: f64| Held { name: name.into(), value };
    let first = scores[0];
    let other = scores.iter().copied().find(|v| *v != first);
    if let Some(other) = other
        && scores.par_iter().all(|v| *v == first || *v == other)
    {
        return vec![held("Lower", first.min(other)), held("Higher", first.max(other))];
    }
    match probe {
        Probe::Deviations => vec![held("−1 SD", centre - deviation), held("Mean", centre), held("+1 SD", centre + deviation)],
        Probe::Percentiles => {
            let mut sorted = scores.to_vec();
            sorted.par_sort_unstable_by(f64::total_cmp);
            let mut all: Vec<Held> = [0.16, 0.5, 0.84].map(|p| held(&format!("{:.0}%", p * 100.0), quantile(&sorted, p))).into();
            all.dedup_by(|a, b| a.value == b.value);
            all
        }
    }
}

/// Every mix of the values of these moderators.
fn mixes(moderators: &[usize], levels: &[Vec<Held>]) -> Vec<Vec<Held>> {
    moderators.iter().fold(vec![Vec::new()], |all, m| all.iter().flat_map(|one| levels[*m].iter().map(move |l| one.iter().chain([l]).cloned().collect())).collect())
}

/// Runs the regressions of a model and works out its effects.
#[allow(clippy::too_many_arguments)]
pub fn process(model: &Model, plan: &Plan, data: &Data, rows: &Rows, how: &Process, settings: &Bootstrap, seed: u64, progress: &Progress) -> Result<Processed, String> {
    if plan.before.iter().all(Vec::is_empty) {
        return Err("The model has no paths, so there is nothing to explain.".into());
    }
    if let Some(name) = how.controls.iter().enumerate().find_map(|(i, c)| (plan.variables.contains(c) || how.controls[..i].contains(c)).then_some(c)) {
        return Err(format!("{name} is in the model already, or twice among the control variables. Take it out there."));
    }
    let asked: Vec<String> = plan.variables.iter().chain(&how.controls).cloned().collect();
    let table = Table::read(data, rows, &asked, &[], progress)?;
    let (count, n) = (plan.constructs(), table.rows());
    // The scores, the products of some of them, and the control variables.
    let score = |items: &Vec<usize>| -> Vec<f64> { (0..n).into_par_iter().map(|row| items.iter().map(|v| table.numbers[*v][row]).sum::<f64>() / items.len() as f64).collect() };
    let mut columns: Vec<Vec<f64>> = plan.items.iter().map(score).collect();
    let raw = Cross::new(&columns.iter().map(Vec::as_slice).collect::<Vec<_>>(), true);
    let means = raw.centres.clone();
    let deviations: Vec<f64> = (0..count).map(|c| (raw.products[(c, c)] / (n as f64 - 1.0)).sqrt()).collect();
    if let Some(c) = deviations.iter().position(|d| !(*d > 0.0)) {
        return Err(format!("{} has the same score in all rows that can be used.", plan.names[c]));
    }
    let spread = |v: &usize| {
        let all = Cross::new(&[&table.numbers[*v]], true);
        all.products[(0, 0)] / (all.rows - 1.0)
    };
    let alpha = |(items, deviation): (&Vec<usize>, &f64)| {
        let k = items.len() as f64;
        (k > 1.0).then(|| k / (k - 1.0) * (1.0 - items.iter().map(spread).sum::<f64>() / (k * deviation).powi(2)))
    };
    let alpha = plan.items.iter().zip(&deviations).map(alpha).collect();
    for (c, column) in columns.iter_mut().enumerate() {
        let (centre, unit) = match how.metric {
            Metric::Unstandardized => continue,
            Metric::MeanCentred => (means[c], 1.0),
            Metric::Standardized => (means[c], deviations[c]),
        };
        column.par_iter_mut().for_each(|v| *v = (*v - centre) / unit);
    }
    let centres: Vec<f64> = if how.metric == Metric::Unstandardized { means.clone() } else { vec![0.0; count] };
    let units: Vec<f64> = if how.metric == Metric::Standardized { vec![1.0; count] } else { deviations.clone() };
    for product in &plan.products {
        let values = (0..n).into_par_iter().map(|row| product.factors.iter().map(|f| columns[*f][row]).product()).collect();
        columns.push(values);
    }
    let controls = count + plan.products.len();
    columns.extend(table.numbers[plan.variables.len()..].iter().cloned());
    let names = plan.names.iter().cloned().chain(plan.products.iter().map(|p| p.name.clone())).chain(how.controls.iter().cloned());
    let names: Vec<String> = names.chain(plan.copulas.iter().map(|c| copula_of(&plan.names[c.from]))).collect();
    // Each stands beside all that explains the same construct.
    let last = columns.len();
    let mut copulas = Vec::new();
    for copula in &plan.copulas {
        let on: Vec<usize> = plan.plain_before(copula.to).into_iter().chain(controls..last).collect();
        let of = on.iter().position(|c| *c == copula.from).ok_or("A path with a Gaussian copula is missing.")?;
        let one = Copied { on, of };
        let term = one.term(&columns.iter().map(Vec::as_slice).collect::<Vec<_>>(), None);
        columns.push(term.ok_or_else(|| format!("{} has too few different answers for a Gaussian copula.", plan.names[copula.from]))?);
        copulas.push(one);
    }
    progress.check()?;

    // What the model asks for.
    let explained = plan.order.iter().copied().filter(|c| plan.is_explained(*c));
    let copulas_of = |c: usize| plan.copulas.iter().enumerate().filter(move |(_, copula)| copula.to == c).map(move |(i, _)| last + i);
    let equations = explained.map(|c| (c, plan.before[c].iter().copied().filter(|t| *t < controls).chain(controls..last).chain(copulas_of(c)).collect::<Vec<_>>())).collect();
    let products: Vec<Vec<usize>> = plan.products.iter().map(|p| p.factors.clone()).collect();
    let mut focal: Vec<Focus> = Vec::new();
    for m in &model.moderations {
        let same = |factors: &Vec<usize>, all: &[usize]| {
            let sorted = |f: &[usize]| {
                let mut f = f.to_vec();
                f.sort_unstable();
                f
            };
            sorted(factors) == sorted(all)
        };
        let factors = m.factors().map(|f| model.find(f)).collect::<Result<Vec<_>, _>>()?;
        if let Some(at) = products.iter().position(|p| same(p, &factors)) {
            focal.push((factors[0], model.find(&m.to)?, count + at));
        }
    }
    let needed: Vec<Vec<Held>> = (0..count).map(|c| if !plan.products.is_empty() { levels(&columns[c], centres[c], units[c], how.probe) } else { Vec::new() }).collect();
    let mut frame = Frame { constructs: count, products, equations, focal, centres, copulas, ways: Vec::new(), indices: Vec::new(), pairs: Vec::new() };
    let mut too_many = false;
    for nodes in plan.chains.iter().filter(|c| c[0] < count) {
        let mut all: Vec<usize> = Vec::new();
        nodes.windows(2).flat_map(|p| frame.moderators(p)).for_each(|m| {
            if !all.contains(&m) {
                all.push(m)
            }
        });
        let many = all.iter().map(|m| needed[*m].len()).product::<usize>();
        let places = if all.is_empty() || many > MIXES { Vec::new() } else { mixes(&all, &needed) };
        too_many |= many > MIXES;
        // The index only says something if a single path depends on moderators.
        let moderated: Vec<[usize; 2]> = nodes.windows(2).filter(|p| !frame.moderates(p).is_empty()).map(|p| [p[0], p[1]]).collect();
        if let [path] = moderated[..] {
            let by: Vec<Vec<usize>> = frame.moderates(&path).into_iter().map(|p| frame.others(&path, p)).collect();
            let largest = by.iter().map(Vec::len).max().unwrap_or(0);
            let twice = |by: &[usize]| by.contains(&path[0]) || by.iter().enumerate().any(|(i, f)| by[..i].contains(f));
            let way = frame.ways.len();
            let mut new = Vec::new();
            for by in by.into_iter().filter(|by| by.len() == largest && !twice(by)) {
                // That of each moderator, while the other one is held somewhere.
                let others = if let [a, b] = by[..] { vec![(a, b), (b, a)] } else { Vec::new() };
                new.push(Index { way, path, by, held: None });
                for (one, other) in others {
                    new.extend(needed[other].iter().map(|held| Index { way, path, by: vec![one], held: Some((other, held.clone())) }));
                }
            }
            frame.indices.extend(new);
        }
        frame.ways.push(Way { nodes: nodes.clone(), moderators: all, places });
    }
    for from in 0..count {
        for &to in &plan.order {
            let direct = plan.before[to].contains(&from);
            let some = frame.ways.iter().filter(|w| (w.nodes[0], w.nodes[w.nodes.len() - 1]) == (from, to)).count();
            if direct || some > 0 {
                frame.pairs.push(Pair { from, to, direct, ways: some });
            }
        }
    }

    // The regressions.
    let plain = Regression { errors: how.errors, one_tailed: settings.one_tailed, level: settings.level, ..Regression::default() };
    let mut equations = Vec::new();
    for (construct, terms) in &frame.equations {
        let of = |c: &usize| (names[*c].clone(), columns[*c].clone());
        let (some, numbers): (Vec<String>, Vec<Vec<f64>>) = std::iter::once(construct).chain(terms).map(of).unzip();
        let own = Table { names: some, numbers, factors: Vec::new(), used: table.used.clone(), left_out: table.left_out };
        let fit = fitted(&Regression { dependent: names[*construct].clone(), ..plain.clone() }, &own).map_err(|e| format!("{} can't be explained. {e}", names[*construct]))?;
        let changes = changes(&frame, terms, &fit);
        equations.push(Equation { construct: *construct, terms: terms.clone(), fit, changes });
        progress.check()?;
    }
    let b: Vec<Vec<f64>> = equations.iter().map(|e| e.fit.coefficients[1..].iter().map(|c| c.value).collect()).collect();

    // The effects of moderated paths.
    let mut slopes: Vec<Slope> = Vec::new();
    for (from, to, _) in &frame.focal {
        if slopes.iter().any(|s| (s.from, s.to) == (*from, *to)) {
            continue;
        }
        let moderators = frame.moderators(&[*from, *to]);
        let many = moderators.iter().map(|m| needed[*m].len()).product::<usize>();
        let equation = equations.iter().position(|e| e.construct == *to).ok_or("A moderated path is missing.")?;
        let effect = |at: &[f64]| {
            let g = frame.gradient(equation, *from, at);
            let fit = &equations[equation].fit;
            let value = g.iter().zip(&b[equation]).map(|(g, b)| g * b).sum::<f64>();
            let variance: f64 = (0..g.len()).flat_map(|i| (0..g.len()).map(move |j| (i, j))).map(|(i, j)| g[i] * g[j] * fit.covariances[(i + 1, j + 1)]).sum();
            (value, variance, fit.freedom[1])
        };
        let sure = |at: &[f64]| {
            let (value, variance, freedom) = effect(at);
            Coefficient::new(value, variance.max(0.0).sqrt(), freedom, settings.one_tailed, settings.level)
        };
        too_many |= many > MIXES;
        let all = if many > MIXES { Vec::new() } else { mixes(&moderators, &needed) };
        let ends = [&needed[*from][0], &needed[*from][needed[*from].len() - 1]];
        // Everything else has its mean meanwhile.
        let predicted = |at: &[f64]| {
            let fit = &equations[equation].fit;
            let one = |(i, t): (usize, &usize)| match t {
                t if *t < count => at[*t],
                t => frame.products.get(*t - count).map_or(fit.means[i + 1], |factors| factors.iter().map(|f| at[*f]).product()),
            };
            fit.coefficients[0].value + equations[equation].terms.iter().enumerate().map(one).zip(&b[equation]).map(|(v, b)| v * b).sum::<f64>()
        };
        let line = |at: &[f64]| {
            ends.map(|end| {
                let mut at = at.to_vec();
                at[*from] = end.value;
                [end.value, predicted(&at)]
            })
        };
        let spot = |values: Vec<Held>| {
            let at = frame.held(&moderators, &values);
            Probed { effect: sure(&at), line: (!moderators.contains(from)).then(|| line(&at)), at: values }
        };
        let places = all.into_iter().map(spot).collect();
        let (mut bounds, mut curve) = (Vec::new(), Vec::new());
        if let [moderator] = moderators[..]
            && moderator != *from
        {
            let scores = &columns[moderator];
            let (low, high) = (scores.par_iter().copied().reduce(|| f64::INFINITY, f64::min), scores.par_iter().copied().reduce(|| f64::NEG_INFINITY, f64::max));
            let at = |value: f64| frame.held(&moderators, &[Held { name: String::new(), value }]);
            if needed[moderator].len() > 2 {
                let points = (0..=CURVE).map(|i| low + (high - low) * i as f64 / CURVE as f64);
                curve = points.map(|w| (w, sure(&at(w)))).map(|(w, c)| [w, c.value, c.interval[0], c.interval[1]]).collect();
                let turns = turns(&|w| effect(&at(w)), settings);
                let below = |w: f64| scores.par_iter().filter(|s| **s < w).count() as f64 / n as f64;
                bounds = turns.into_iter().filter(|w| *w > low && *w < high).map(|w| [w, below(w)]).collect();
            }
        }
        slopes.push(Slope { from: *from, to: *to, moderators, places, bounds, curve });
    }

    let run = Run { frame: &frame, columns: columns.iter().map(Vec::as_slice).collect() };
    let (tested, _) = repeat(&run, n, &frame.effects(&b), &[], settings, seed, progress)?;
    let mut causes: Vec<usize> = plan.copulas.iter().map(|c| c.from).collect();
    causes.sort_unstable();
    causes.dedup();
    let normality = causes.into_iter().map(|c| (c, normality(&columns[c]))).collect();
    let Frame { ways, indices, pairs, .. } = frame;
    Ok(Processed {
        rows: n,
        left_out: table.left_out,
        names,
        constructs: count,
        means,
        deviations,
        alpha,
        equations,
        slopes,
        ways,
        more_ways: plan.more_chains,
        too_many,
        indices,
        pairs,
        normality,
        tested,
    })
}

/// How much R² the products add that aren't part of larger ones.
fn changes(frame: &Frame, terms: &[usize], fit: &Linear) -> Vec<Added> {
    let factors = |t: usize| t.checked_sub(frame.constructs).and_then(|p| frame.products.get(p));
    let inside = |small: &[usize], large: &[usize]| small.len() < large.len() && small.iter().all(|f| large.contains(f));
    let one = |(i, t): (usize, &usize)| {
        let own = factors(*t)?;
        if terms.iter().filter_map(|o| factors(*o)).any(|o| inside(own, o)) {
            return None;
        }
        let c = fit.coefficients[i + 1];
        let squares = c.value * c.value * fit.deviations[i + 1].powi(2) * (fit.rows as f64 - 1.0) / fit.vif[i];
        let freedom = [1.0, fit.freedom[1]];
        Some(Added { term: *t, r2: squares / (fit.squares[0] + fit.squares[1]), test: Checked { value: c.t * c.t, freedom, p: f_above(c.t * c.t, 1.0, freedom[1]) } })
    };
    terms.iter().enumerate().filter_map(one).collect()
}

/// Where an effect that changes with its moderator is just significant.
/// `effect` gives it with its variance and degrees of freedom.
fn turns(effect: &dyn Fn(f64) -> (f64, f64, f64), settings: &Bootstrap) -> Vec<f64> {
    let ((e0, v0, freedom), (e1, v1, _), (_, v2, _)) = (effect(0.0), effect(1.0), effect(-1.0));
    let far = t_quantile(1.0 - if settings.one_tailed { settings.level } else { settings.level / 2.0 }, freedom).powi(2);
    // The effect is a straight line of the moderator, and its variance a parabola.
    let (slope, bent, tilted) = (e1 - e0, (v1 + v2) / 2.0 - v0, (v1 - v2) / 2.0);
    let (a, b, c) = (slope * slope - far * bent, 2.0 * e0 * slope - far * tilted, e0 * e0 - far * v0);
    let root = (b * b - 4.0 * a * c).sqrt();
    let mut all: Vec<f64> = [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)].into_iter().filter(|w| w.is_finite()).collect();
    all.sort_unstable_by(f64::total_cmp);
    all
}

/// The mean score of each construct in each row that is used.
pub fn mean_scores(plan: &Plan, data: &Data, rows: &Rows, progress: &Progress) -> Result<(Table, Vec<Vec<f64>>), String> {
    let table = Table::read(data, rows, &plan.variables, &[], progress)?;
    let score = |items: &Vec<usize>| (0..table.rows()).into_par_iter().map(|row| items.iter().map(|v| table.numbers[*v][row]).sum::<f64>() / items.len() as f64).collect();
    let all = plan.items.iter().map(score).collect();
    Ok((table, all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moderator_is_held_at_some_values() {
        let names = |all: &[Held]| all.iter().map(|h| (h.name.clone(), h.value)).collect::<Vec<_>>();
        let scores: Vec<f64> = (0..101).map(f64::from).collect();
        assert_eq!(names(&levels(&scores, 50.0, 10.0, Probe::Deviations)), [("−1 SD".into(), 40.0), ("Mean".into(), 50.0), ("+1 SD".into(), 60.0)]);
        assert_eq!(names(&levels(&scores, 0.0, 0.0, Probe::Percentiles)), [("16%".into(), 16.0), ("50%".into(), 50.0), ("84%".into(), 84.0)]);
        assert_eq!(names(&levels(&[2.0, 1.0, 2.0], 0.0, 0.0, Probe::Percentiles)), [("Lower".into(), 1.0), ("Higher".into(), 2.0)]);
        let two = vec![levels(&scores, 0.0, 1.0, Probe::Deviations), levels(&[1.0, 2.0], 0.0, 0.0, Probe::Deviations)];
        assert_eq!(mixes(&[0, 1], &two).len(), 6);
    }
}
