//! Moderators and quadratic effects. A product of two constructs becomes a
//! construct of its own, which is measured by the products of their
//! indicators.

use mimamsa_data::{Column, Data, Gaps, Progress, Rows, Variable};
use mimamsa_model::{Construct, Covariance, ErrorCovariance, Indicator, Measurement, Model, Path};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::CbSem;
use super::layout::{Layout, Spot};
use super::solve::{State, dot};
use crate::hold::Hold;
use crate::matrix::{Cholesky, Mat};
use crate::plan::Moderated;

/// How indicators are multiplied, for moderators and quadratic effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Products {
    /// The mean is taken away from each indicator, and then from each product. The usual choice.
    #[default]
    DoubleMeanCentering,
    /// The mean is taken away from each indicator.
    MeanCentering,
    /// What the indicators themselves explain is taken away from each product, so that it has nothing in common with them.
    Orthogonalization,
    /// Answers are multiplied as they are. Then the path itself is its strength where the moderator's first indicator is 0.
    AsTheyAre,
}

impl Products {
    pub const ALL: [Self; 4] = [Self::DoubleMeanCentering, Self::MeanCentering, Self::Orthogonalization, Self::AsTheyAre];

    pub fn name(self) -> &'static str {
        match self {
            Self::DoubleMeanCentering => "Double mean centering",
            Self::MeanCentering => "Mean centering",
            Self::Orthogonalization => "Orthogonalization",
            Self::AsTheyAre => "As they are",
        }
    }
}

/// One construct can't be measured by more products than this.
const MANY: usize = 100;

/// A variable that is the product of two others.
#[derive(Clone, Debug, PartialEq)]
pub struct Times {
    pub name: String,
    pub of: [String; 2],
    /// The construct that it measures.
    pub construct: usize,
}

/// How far a moderator is held from its mean.
pub(crate) enum Away {
    Deviations(f64),
    /// In the units of its first indicator.
    Units(f64),
}

/// Where a moderator is.
pub(crate) struct Off {
    /// How far the mean of its first indicator is from what was taken away
    /// before it was multiplied.
    pub mean: f64,
    pub held: Vec<Away>,
}

/// A model in which products are constructs like all others.
pub(crate) struct Expanded {
    pub model: Model,
    pub times: Vec<Times>,
    pub moderated: Vec<Moderated>,
}

/// A name that nothing in the model has.
fn free_name(model: &Model, wanted: String) -> String {
    let taken = |name: &str| model.uses(name) > 0 || model.construct(name).is_some();
    if taken(&wanted) { (2..).map(|n| format!("{wanted} ({n})")).find(|name| !taken(name)).unwrap_or(wanted) } else { wanted }
}

pub(crate) fn expand(model: &Model, how: &CbSem) -> Result<Expanded, String> {
    let mut out = model.clone();
    let mut asked = std::mem::take(&mut out.moderations);
    if how.measurement_only {
        // Products are only there for their paths.
        asked.clear();
    }
    let (mut times, mut moderated) = (Vec::new(), Vec::new());
    let mut made: Vec<([usize; 2], usize)> = Vec::new();
    for m in &asked {
        let factors: Vec<&String> = m.factors().collect();
        let [from, with] = factors[..] else {
            return Err(format!("{} has more than two constructs. CB-SEM can only multiply two. Delete it, or use PLS-SEM.", m.name()));
        };
        let (a, b, to) = (out.find(from)?, out.find(with)?, out.find(&m.to)?);
        for one in [a, b] {
            let c = &out.constructs[one];
            if c.indicators.is_empty() {
                return Err(format!("{} has no indicators of its own, so {} can't be measured. Delete that effect, or use PLS-SEM.", c.name, m.name()));
            }
            if c.measurement == Measurement::Formative {
                return Err(format!("{} is formative, so {} can't be measured. Make it reflective, or use PLS-SEM.", c.name, m.name()));
            }
        }
        // Without the paths of both, their product would stand for them too.
        for name in [from, with] {
            if out.path(name, &m.to).is_none() {
                out.paths.push(Path { from: name.clone(), to: m.to.clone(), ..Path::default() });
            }
        }
        let key = [a.min(b), a.max(b)];
        let product = match made.iter().find(|(k, _)| *k == key) {
            Some((_, at)) => *at,
            None => {
                let at = out.constructs.len();
                let pairs = pairs(&out.constructs[a], &out.constructs[b], a == b, how.matched_products);
                if pairs.len() > MANY {
                    return Err(format!("{} would have {} indicators. Multiply indicators in matched pairs, or take some out of its constructs.", m.name(), pairs.len()));
                }
                let name = free_name(&out, m.name());
                let first = times.len();
                for of in pairs {
                    let name = free_name(&out, if of[0] == of[1] { format!("{}²", of[0]) } else { of.join(" × ") });
                    times.push(Times { name, of, construct: at });
                }
                let own = &times[first..];
                // An indicator's error is in all products that it is part of. The
                // only one of a construct has none.
                let alone = |v: &String| [a, b].iter().any(|c| matches!(&out.constructs[*c].indicators[..], [only] if only.name == *v));
                let shared = |x: &Times, y: &Times| y.of.iter().any(|v| x.of.contains(v) && !alone(v));
                let mut errors = Vec::new();
                for (i, x) in own.iter().enumerate().filter(|_| how.correlate_products) {
                    errors.extend(own[..i].iter().filter(|y| shared(x, y)).map(|y| ErrorCovariance { a: y.name.clone(), b: x.name.clone() }));
                }
                out.error_covariances.extend(errors);
                let indicators = own.iter().map(|t| Indicator { name: t.name.clone(), ..Indicator::default() }).collect();
                out.constructs.push(Construct { name, indicators, ..Construct::default() });
                made.push((key, at));
                at
            }
        };
        let name = out.constructs[product].name.clone();
        if out.path(&name, &m.to).is_none() {
            out.paths.push(Path { from: name, to: m.to.clone(), ..Path::default() });
        }
        moderated.push(Moderated { from: a, to, moderator: b, product });
    }
    // Constructs that no path leads to covary as a rule. What is unexplained
    // of the others has as much to do with their product.
    for (factors, product) in made.iter().filter(|_| how.correlate_exogenous) {
        for &one in &factors[..if factors[0] == factors[1] { 1 } else { 2 }] {
            let (a, b) = (out.constructs[one].name.clone(), out.constructs[*product].name.clone());
            if out.is_explained(&a) {
                out.covariances.push(Covariance { a, b });
            }
        }
    }
    Ok(Expanded { model: out, times, moderated })
}

/// Which indicators are multiplied with each other.
fn pairs(a: &Construct, b: &Construct, square: bool, matched: bool) -> Vec<[String; 2]> {
    let pair = |i: usize, j: usize| [a.indicators[i].name.clone(), b.indicators[j].name.clone()];
    let (n, m) = (a.indicators.len(), b.indicators.len());
    if matched {
        return (0..n.min(m)).map(|i| pair(i, i)).collect();
    }
    (0..n).flat_map(|i| (if square { i } else { 0 }..m).map(move |j| (i, j))).map(|(i, j)| pair(i, j)).collect()
}

/// The rows that are used in each group, and a variable's answers in them.
struct Used<'a> {
    data: &'a Data,
    groups: Vec<Rows>,
    gaps: Gaps,
}

impl Used<'_> {
    fn answers(&self, name: &str) -> Result<Vec<f64>, String> {
        let answers = self.data.answers(self.data.find(name)?);
        let mut all = vec![f64::NAN; self.data.rows];
        for rows in &self.groups {
            let (mut sum, mut there) = (0.0, 0usize);
            for row in (0..rows.len()).map(|place| rows.at(place)) {
                let x = answers.number(row);
                all[row] = x;
                if !x.is_nan() {
                    sum += x;
                    there += 1;
                }
            }
            if self.gaps == Gaps::Mean && there < rows.len() {
                // As samples do, so that both agree.
                (0..rows.len()).map(|place| rows.at(place)).filter(|row| all[*row].is_nan()).collect::<Vec<_>>().into_iter().for_each(|row| all[row] = sum / there as f64);
            }
        }
        Ok(all)
    }
}

fn mean(values: &[f64]) -> f64 {
    let (sum, there) = values.iter().filter(|v| !v.is_nan()).fold((0.0, 0usize), |(sum, n), v| (sum + v, n + 1));
    sum / there as f64
}

fn centred(mut values: Vec<f64>) -> Vec<f64> {
    let mean = mean(&values);
    values.iter_mut().for_each(|v| *v -= mean);
    values
}

impl Layout {
    /// The data with the products that this model needs, made from the rows
    /// that are used. Means are those of all groups together.
    pub fn data(&self, data: &Data, groups: &[Rows], gaps: Gaps, progress: &Progress) -> Result<Data, String> {
        if self.times.is_empty() {
            return Ok(data.clone());
        }
        let own: Vec<&String> = self.variables.iter().filter(|v| !self.times.iter().any(|t| t.name == **v)).collect();
        let mut used = Used { data, groups: groups.to_vec(), gaps };
        if gaps == Gaps::Casewise {
            let answers = own.iter().map(|v| Ok(data.answers(data.find(v)?))).collect::<Result<Vec<_>, String>>()?;
            let whole = |row: &usize| answers.iter().all(|a| !a.number(*row).is_nan());
            used.groups =
                groups.iter().map(|rows| Rows::These(std::sync::Arc::new((0..rows.len()).into_par_iter().map(|place| rows.at(place)).filter(whole).map(|row| row as u32).collect()))).collect();
        }
        let mut names: Vec<&String> = self.times.iter().flat_map(|t| &t.of).collect();
        names.sort_unstable();
        names.dedup();
        let as_they_are = self.multiplied == Products::AsTheyAre;
        let values = names.par_iter().map(|name| used.answers(name).map(|v| if as_they_are { v } else { centred(v) })).collect::<Result<Vec<_>, String>>()?;
        progress.check()?;
        let of = |name: &String| &values[names.binary_search(&name).unwrap_or_default()];
        let mut made: Vec<Vec<f64>> = self.times.par_iter().map(|t| of(&t.of[0]).iter().zip(of(&t.of[1])).map(|(a, b)| a * b).collect()).collect();
        progress.check()?;
        match self.multiplied {
            Products::DoubleMeanCentering => made = made.into_par_iter().map(centred).collect(),
            Products::Orthogonalization => {
                made = made.into_par_iter().map(centred).collect();
                for c in self.constructs_made() {
                    let which: Vec<usize> = (0..self.times.len()).filter(|i| self.times[*i].construct == c).collect();
                    let mut parts: Vec<&String> = which.iter().flat_map(|i| &self.times[*i].of).collect();
                    parts.sort_unstable();
                    parts.dedup();
                    let parts: Vec<&[f64]> = parts.into_iter().map(|p| of(p).as_slice()).collect();
                    let apart: Vec<Vec<f64>> = which.par_iter().map(|i| without(&made[*i], &parts)).collect::<Result<_, _>>()?;
                    which.into_iter().zip(apart).for_each(|(i, new)| made[i] = new);
                    progress.check()?;
                }
            }
            Products::MeanCentering | Products::AsTheyAre => {}
        }
        let mut out = data.clone();
        for (t, values) in self.times.iter().zip(made) {
            let column = Column::from_numbers(&values);
            match out.variables.iter().position(|v| v.name == t.name) {
                // One that has nothing to do with the model.
                Some(at) => (out.variables[at], out.columns[at]) = (Variable { name: t.name.clone(), ..Variable::default() }, column),
                None => {
                    out.variables.push(Variable { name: t.name.clone(), ..Variable::default() });
                    out.columns.push(column);
                }
            }
        }
        Ok(out)
    }

    /// The constructs that stand for products.
    fn constructs_made(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self.times.iter().map(|t| t.construct).collect();
        all.dedup();
        all
    }

    /// Whether this construct stands for a product.
    pub fn is_product(&self, construct: usize) -> bool {
        self.times.iter().any(|t| t.construct == construct)
    }

    /// What was taken away from each variable before it was multiplied, if
    /// that has an effect on where paths have their strength.
    pub(crate) fn centres(&self, means: &[(f64, &[f64])]) -> Option<Vec<f64>> {
        let all: f64 = means.iter().map(|(cases, _)| cases).sum();
        match self.multiplied {
            _ if self.moderated.is_empty() => None,
            Products::Orthogonalization => None,
            Products::AsTheyAre => Some(vec![0.0; self.variables.len()]),
            Products::DoubleMeanCentering | Products::MeanCentering => Some((0..self.variables.len()).map(|v| means.iter().map(|(cases, m)| cases * m[v]).sum::<f64>() / all).collect()),
        }
    }

    /// Where each moderator is, for answers with these means.
    pub(crate) fn off(&self, centres: Option<&Vec<f64>>, means: &[f64]) -> Vec<Off> {
        let of = |m: &Moderated| {
            let first = self.items[m.moderator][0];
            let held = self.holds[m.moderator].iter().map(|h| match h {
                Hold::Deviations(by) => Away::Deviations(*by),
                Hold::Answer(answer, _) => Away::Units(answer - means[first]),
            });
            Off { mean: centres.map_or(0.0, |c| means[first] - c[first]), held: held.collect() }
        };
        self.moderated.iter().map(of).collect()
    }

    /// Of each moderated path: the effect of the product itself, and how
    /// strong the path is wherever the moderator is held. First as they are,
    /// then standardized.
    pub(crate) fn slopes(&self, state: &State, off: &[Off]) -> [Vec<f64>; 2] {
        let first = |c: usize| {
            let v = self.items[c][0];
            let spot = self.lifted[v].map_or(Spot::Lambda(v, c), |l| Spot::Beta(l, c));
            self.numbers.iter().position(|n| n.spot == spot).map_or(f64::NAN, |at| self.value(&state.free, at))
        };
        let size = |c: usize| state.between[(c, c)].sqrt();
        let (mut raw, mut even) = (Vec::new(), Vec::new());
        for (m, off) in self.moderated.iter().zip(off) {
            let twice = if m.from == m.moderator { 2.0 } else { 1.0 };
            // The product of both constructs has the unit of its first indicator.
            let unit = state.beta[(m.to, m.product)] * first(m.from) / first(m.product);
            let effect = unit * first(m.moderator);
            let path = state.beta[(m.to, m.from)] + twice * unit * off.mean;
            let held = off.held.iter().map(|away| match away {
                Away::Deviations(by) => path + twice * effect * by * size(m.moderator),
                Away::Units(by) => path + twice * unit * by,
            });
            let scale = size(m.from) / size(m.to);
            even.push(effect * scale * size(m.moderator));
            even.extend(held.clone().map(|slope| slope * scale));
            raw.push(effect);
            raw.extend(held);
        }
        [raw, even]
    }
}

/// What is left of a column once others explain as much of it as they can.
/// All are centred.
fn without(values: &[f64], parts: &[&[f64]]) -> Result<Vec<f64>, String> {
    let rows: Vec<usize> = (0..values.len()).filter(|i| !values[*i].is_nan()).collect();
    let pick = |x: &[f64]| rows.iter().map(|i| x[*i]).collect::<Vec<f64>>();
    let (y, x): (Vec<f64>, Vec<Vec<f64>>) = (pick(values), parts.iter().map(|p| pick(p)).collect());
    if x.iter().flatten().any(|v| v.is_nan()) {
        return Err("Orthogonalization needs rows without missing answers. Choose mean replacement or casewise deletion for them.".into());
    }
    let among = Mat::from_fn(x.len(), x.len(), |i, j| dot(&x[i], &x[j]));
    let by = Cholesky::new(&among)
        .ok_or("The indicators of moderated constructs say the same as each other, so orthogonalization can't tell them apart. Choose double mean centering.")?
        .solve(&x.iter().map(|x| dot(x, &y)).collect::<Vec<_>>());
    let mut out = vec![f64::NAN; values.len()];
    for (place, row) in rows.into_iter().enumerate() {
        out[row] = y[place] - x.iter().zip(&by).map(|(x, b)| x[place] * b).sum::<f64>();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::tests::survey;
    use mimamsa_model::{Kind, Param};

    fn model(changes: impl FnOnce(&mut Model)) -> Model {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        changes(&mut m);
        m
    }

    #[test]
    fn products_become_constructs() {
        let m = model(|m| {
            m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
            m.moderate("QUAL", "TRUST", &["QUAL".into()]).unwrap();
        });
        let e = expand(&m, &CbSem::default()).unwrap();
        let (one, two) = (&e.model.constructs[6], &e.model.constructs[7]);
        assert_eq!((one.name.as_str(), one.indicators.len(), one.indicators[1].name.as_str()), ("SAT × SWITCH", 9, "SAT1 × SWITCH2"));
        assert_eq!((two.name.as_str(), two.indicators.len(), two.indicators[0].name.as_str()), ("QUAL²", 10, "QUAL1²"));
        assert_eq!(e.moderated[0], Moderated { from: 3, to: 5, moderator: 4, product: 6 });
        // Each of nine shares an indicator with four others.
        assert_eq!(e.model.error_covariances.iter().filter(|c| c.a.contains("SWITCH")).count(), 18);
        assert_eq!(e.model.covariances, [Covariance { a: "SAT".into(), b: "SAT × SWITCH".into() }]);
        assert!(e.model.path("QUAL²", "TRUST").is_some() && e.model.moderations.is_empty());
        let pairs = expand(&m, &CbSem { matched_products: true, ..CbSem::default() }).unwrap();
        assert_eq!((pairs.times.len(), pairs.model.error_covariances.len()), (3 + 4, 0));
        let layout = Layout::new(&m, &CbSem::default()).unwrap();
        assert!(layout.is_product(6) && !layout.is_product(5) && layout.is_explained(5));
        assert!(layout.numbers.iter().any(|n| n.of == Param::Path { from: "SAT × SWITCH".into(), to: "LOY".into() }));
        assert_eq!(expand(&m, &CbSem { measurement_only: true, ..CbSem::default() }).unwrap().model.constructs.len(), 6);
    }

    #[test]
    fn a_product_is_made_once_and_only_of_what_has_indicators() {
        let m = model(|m| {
            m.moderate("SAT", "LOY", &["TRUST".into()]).unwrap();
            m.connect("SAT", "SWITCH").unwrap();
            m.moderate("SAT", "SWITCH", &["TRUST".into()]).unwrap();
        });
        let e = expand(&m, &CbSem::default()).unwrap();
        assert_eq!((e.model.constructs.len(), e.moderated.len(), e.moderated[0].product), (7, 2, e.moderated[1].product));
        let more = model(|m| {
            m.moderate("SAT", "LOY", &["TRUST".into(), "SWITCH".into()]).unwrap();
        });
        assert!(expand(&more, &CbSem::default()).is_err_and(|e| e.contains("more than two constructs")));
        let formative = model(|m| {
            m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
            m.constructs[4].measurement = Measurement::Formative;
        });
        assert!(expand(&formative, &CbSem::default()).is_err_and(|e| e.contains("SWITCH is formative")));
    }
}
