//! Analysis of variance: whether the means of groups differ, with any number
//! of factors and with covariates, and which groups differ from which.

use mimamsa_data::{Data, Progress, Rows, count, listed};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::chance::{f_above, f_quantile, range_above, range_quantile, t_both, t_quantile};
use crate::describe::{Shape, Spreading, different, shape, split, spreading};
use crate::linear::{Checked, five_percent, yes};
use crate::matrix::Mat;
use crate::means::levene;
use crate::ranks::{Adjust, Order, kruskal_wallis};
use crate::table::{Cross, Factor, Solved, Table, mean, sums};

/// How the squares of an effect are told apart from those of the others. Only
/// matters if groups have different sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Squares {
    /// Type III: each effect beyond all others. What SPSS does.
    #[default]
    Third,
    /// Type II: each effect beyond all others that don't contain it. Finds more if there is no interaction.
    Second,
    /// Type I: each effect beyond those before it, in the order of the settings, covariates first.
    First,
}

impl Squares {
    pub fn name(self) -> &'static str {
        match self {
            Self::Third => "Type III",
            Self::Second => "Type II",
            Self::First => "Type I",
        }
    }
}

/// How groups are compared with each other, two by two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PostHoc {
    /// Tukey's test (HSD, for groups of different sizes Tukey and Kramer's). The usual choice.
    #[default]
    Tukey,
    /// Games and Howell's test, for groups that don't spread alike. Only with a single factor and without covariates.
    GamesHowell,
    /// T-tests with Holm's correction.
    Holm,
    /// T-tests with Bonferroni's correction.
    Bonferroni,
    /// Scheffé's test. The strictest one, also right for other comparisons than those of two groups.
    Scheffe,
    /// T-tests without any correction (LSD). Finds too much with more than three groups.
    Unadjusted,
}

impl PostHoc {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tukey => "Tukey",
            Self::GamesHowell => "Games–Howell",
            Self::Holm => "Holm",
            Self::Bonferroni => "Bonferroni",
            Self::Scheffe => "Scheffé",
            Self::Unadjusted => "Not adjusted (LSD)",
        }
    }
}

/// An analysis of variance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AnalyzeVariance {
    /// The variable whose means are compared. It holds numbers.
    pub dependent: String,
    /// The variables whose values are the groups, such as region and gender.
    pub factors: Vec<String>,
    /// Variables with numbers that are held constant, such as age (ANCOVA).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covariates: Vec<String>,
    /// Whether the effect of a factor may depend on the other factors. Without, only main effects are tested.
    #[serde(default = "yes")]
    pub interactions: bool,
    /// How the squares of an effect are told apart from those of the others.
    #[serde(default)]
    pub squares: Squares,
    /// How groups are compared with each other, two by two.
    #[serde(default)]
    pub post_hoc: PostHoc,
    /// The significance level, such as 0.05 for intervals of 95%.
    #[serde(default = "five_percent")]
    #[schemars(range(min = 0.001, max = 0.5))]
    pub level: f64,
}

impl Default for AnalyzeVariance {
    fn default() -> Self {
        Self { dependent: String::new(), factors: Vec::new(), covariates: Vec::new(), interactions: true, squares: Squares::Third, post_hoc: PostHoc::Tukey, level: 0.05 }
    }
}

/// More factors than this make effects that nobody can read.
const FACTORS: usize = 5;
/// More groups than this, over all factors, are too many to compare.
const CELLS: usize = 2000;
const LEVELS: usize = 50;
/// More coefficients than this take too long.
const COLUMNS: usize = 300;

impl AnalyzeVariance {
    /// Says what is missing, or there twice.
    pub fn complete(&self) -> Result<(), String> {
        if self.dependent.is_empty() {
            return Err("Choose the dependent variable.".into());
        }
        if self.factors.is_empty() {
            return Err("Choose at least one factor: a variable whose values are the groups.".into());
        }
        let all = [vec![self.dependent.clone()], self.factors.clone(), self.covariates.clone()].concat();
        if different(&all, 1).is_err() {
            return Err("A variable can only have one part in this: dependent variable, factor or covariate. Take out the one that is there twice.".into());
        }
        if self.factors.len() > FACTORS {
            return Err(format!("There can be up to {FACTORS} factors."));
        }
        if self.post_hoc == PostHoc::GamesHowell && !self.single() {
            return Err("Games and Howell's test needs a single factor and no covariates. Choose another way to compare groups, such as Tukey.".into());
        }
        Ok(())
    }

    /// Whether there is one factor and nothing else.
    pub fn single(&self) -> bool {
        self.factors.len() == 1 && self.covariates.is_empty()
    }
}

/// How much of the spread something explains.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub name: String,
    pub squares: f64,
    /// Its value is F.
    pub test: Checked,
    /// Of what neither this nor the other effects explain, and of everything.
    pub partial_eta: f64,
    pub eta: f64,
    /// Of everything, without what chance alone explains.
    pub omega: f64,
}

/// The mean of a group, as if groups of other factors were equally large and
/// covariates were at their means (estimated marginal means).
#[derive(Clone, Debug, PartialEq)]
pub struct Marginal {
    /// The place of its level for each factor of its term.
    pub at: Vec<usize>,
    pub mean: f64,
    pub error: f64,
    pub interval: [f64; 2],
}

/// The means of the groups of a factor, or of all mixes of two.
#[derive(Clone, Debug, PartialEq)]
pub struct Margins {
    pub factors: Vec<usize>,
    pub means: Vec<Marginal>,
}

/// Two groups compared with each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distance {
    pub pair: [usize; 2],
    pub difference: f64,
    pub error: f64,
    pub t: f64,
    pub freedom: f64,
    /// Adjusted for the number of comparisons.
    pub p: f64,
    pub interval: [f64; 2],
}

/// The groups of a factor, two by two: in all rows, or within a level of another factor.
#[derive(Clone, Debug, PartialEq)]
pub struct Distances {
    pub factor: usize,
    /// The other factor and its level.
    pub within: Option<[usize; 2]>,
    pub all: Vec<Distance>,
}

/// The answers of one group.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// The place of its level for each factor.
    pub at: Vec<usize>,
    pub spreading: Spreading,
    pub shape: Shape,
}

#[derive(Clone, Debug, Default)]
pub struct Variances {
    pub rows: usize,
    pub left_out: usize,
    /// The levels of each factor.
    pub levels: Vec<Vec<String>>,
    pub effects: Vec<Effect>,
    /// What is left, and all of it, each with its degrees of freedom.
    pub left: [f64; 2],
    pub total: [f64; 2],
    pub r2: f64,
    pub r2_adjusted: f64,
    /// Every mix of levels that there is.
    pub cells: Vec<Cell>,
    pub margins: Vec<Margins>,
    pub distances: Vec<Distances>,
    /// Whether groups spread alike, by distances from means and from medians.
    pub levene: Option<[Checked; 2]>,
    /// Tests that don't need groups to spread alike: Welch's, and Brown and Forsythe's.
    pub welch: Option<[Checked; 2]>,
    /// Whether covariates have the same effect in all groups.
    pub slopes: Option<Checked>,
    /// The same question with ranks (Kruskal and Wallis).
    pub ranks: Option<Order>,
    /// The means of the covariates, where the means of groups are taken.
    pub held: Vec<f64>,
    pub residuals: Spreading,
    pub look: Shape,
}

/// A column of the design: what each cell has, times a covariate or 1.
struct Part {
    of: Vec<f64>,
    /// 0 for none.
    times: usize,
}

/// What can have an effect: a covariate, or some factors together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Term {
    Covariate(usize),
    Factors(u32),
}

impl Term {
    /// Whether this is part of another one, such as a factor of an interaction.
    fn within(self, other: Self) -> bool {
        matches!((self, other), (Self::Factors(a), Self::Factors(b)) if a != b && a & b == a)
    }
}

/// Effect coding: a level against the mean of all.
fn code(level: usize, column: usize, levels: usize) -> f64 {
    match level {
        l if l == column => 1.0,
        l if l + 1 == levels => -1.0,
        _ => 0.0,
    }
}

/// Everything that the tests go by.
struct Design {
    sizes: Vec<usize>,
    cells: usize,
    terms: Vec<(Term, std::ops::Range<usize>)>,
    parts: Vec<Part>,
}

impl Design {
    fn new(sizes: &[usize], covariates: usize, interactions: bool) -> Result<Self, String> {
        let cells =
            sizes.iter().try_fold(1usize, |all, n| all.checked_mul(*n)).filter(|n| *n <= CELLS).ok_or("The factors have too many values together. Take one out, or combine some of its groups.")?;
        let mut all: Vec<Term> = (0..covariates).map(Term::Covariate).collect();
        let mut sets: Vec<u32> = (1..1u32 << sizes.len()).filter(|set| interactions || set.count_ones() == 1).collect();
        sets.sort_by_key(|set| (set.count_ones(), *set));
        all.extend(sets.into_iter().map(Term::Factors));
        let mut design = Self { sizes: sizes.to_vec(), cells, terms: Vec::new(), parts: vec![Part { of: vec![1.0; cells], times: 0 }] };
        for term in all {
            let from = design.parts.len();
            match term {
                Term::Covariate(i) => design.parts.push(Part { of: vec![1.0; cells], times: i + 1 }),
                Term::Factors(set) => design.parts.extend(design.codes(set).into_iter().map(|of| Part { of, times: 0 })),
            }
            design.terms.push((term, from..design.parts.len()));
        }
        if design.parts.len() > COLUMNS { Err("There are too many groups and interactions to tell apart. Take a factor out, or leave out the interactions.".into()) } else { Ok(design) }
    }

    /// Which level of each factor a cell has.
    fn at(&self, mut cell: usize) -> Vec<usize> {
        let mut at = vec![0; self.sizes.len()];
        for (i, n) in self.sizes.iter().enumerate().rev() {
            at[i] = cell % n;
            cell /= n;
        }
        at
    }

    fn members(set: u32) -> Vec<usize> {
        (0..32).filter(|i| set & (1 << i) != 0).collect()
    }

    /// The columns of a term, for each cell.
    fn codes(&self, set: u32) -> Vec<Vec<f64>> {
        let members = Self::members(set);
        let count: usize = members.iter().map(|f| self.sizes[*f] - 1).product();
        let of = |column: usize, cell: usize| {
            let (at, mut column, mut value) = (self.at(cell), column, 1.0);
            for f in members.iter().rev() {
                let n = self.sizes[*f] - 1;
                value *= code(at[*f], column % n, n + 1);
                column /= n;
            }
            value
        };
        (0..count).map(|column| (0..self.cells).map(|cell| of(column, cell)).collect()).collect()
    }

    /// What the coefficients are multiplied by for the mean at some levels of
    /// some factors, over equally large groups of the others.
    fn margin(&self, factors: &[usize], at: &[usize]) -> Vec<f64> {
        let mut all = vec![0.0; self.parts.len()];
        all[0] = 1.0;
        for (term, columns) in &self.terms {
            let Term::Factors(set) = term else { continue };
            let members = Self::members(*set);
            if !members.iter().all(|m| factors.contains(m)) {
                continue;
            }
            for (i, to) in all[columns.clone()].iter_mut().enumerate() {
                let (mut column, mut value) = (i, 1.0);
                for f in members.iter().rev() {
                    let n = self.sizes[*f] - 1;
                    let level = factors.iter().position(|x| x == f).map_or(0, |x| at[x]);
                    value *= code(level, column % n, n + 1);
                    column /= n;
                }
                *to = value;
            }
        }
        all
    }
}

/// For each cell the sums of the products of 1, the covariates and the dependent variable.
struct Moments {
    wide: usize,
    all: Vec<f64>,
}

impl Moments {
    fn new(columns: &[Vec<f64>], of: &[u32], cells: usize) -> Self {
        let wide = columns.len() + 1;
        let each = wide * wide;
        let all = sums(of.len(), cells * each, |rows, out| {
            let mut one = vec![1.0; wide];
            for place in rows {
                one[1..].iter_mut().zip(columns).for_each(|(o, c)| *o = c[place]);
                let out = &mut out[of[place] as usize * each..][..each];
                for i in 0..wide {
                    for j in 0..=i {
                        out[i * wide + j] += one[i] * one[j];
                    }
                }
            }
        });
        Self { wide, all }
    }

    fn get(&self, cell: usize, i: usize, j: usize) -> f64 {
        self.all[(cell * self.wide + i.max(j)) * self.wide + i.min(j)]
    }

    /// The products of all columns of a design, and of the dependent variable, which comes last.
    fn cross(&self, parts: &[Part], rows: usize) -> Cross {
        let k = parts.len();
        let cells = self.all.len() / (self.wide * self.wide);
        let ones = vec![1.0; cells];
        let part = |i: usize| parts.get(i).map_or((ones.as_slice(), self.wide - 1), |p| (p.of.as_slice(), p.times));
        let lower: Vec<Vec<f64>> = (0..=k)
            .into_par_iter()
            .map(|i| {
                let (a, x) = part(i);
                (0..=i)
                    .map(|j| {
                        let (b, y) = part(j);
                        (0..cells).map(|c| a[c] * b[c] * self.get(c, x, y)).sum()
                    })
                    .collect()
            })
            .collect();
        Cross { rows: rows as f64, centres: vec![0.0; k + 1], products: Mat::from_fn(k + 1, k + 1, |i, j| lower[i.max(j)][i.min(j)]) }
    }
}

/// The smallest place in `all` where the cells can't be told apart, in words.
fn empty(moments: &Moments, design: &Design, factors: &[Factor]) -> Option<String> {
    let cell = (0..design.cells).find(|c| moments.get(*c, 0, 0) == 0.0)?;
    Some(listed(&design.at(cell).iter().zip(factors).map(|(l, f)| format!("{} {}", f.name, f.levels[*l])).collect::<Vec<_>>()))
}

/// How sure comparisons are, for one way to adjust them.
struct Judge {
    how: PostHoc,
    groups: usize,
    /// How many comparisons there are.
    many: usize,
    level: f64,
}

impl Judge {
    /// Compares two by two. Each one has its difference, standard error and degrees of freedom.
    fn all(&self, found: Vec<([usize; 2], f64, f64, f64)>) -> Vec<Distance> {
        const ROOT: f64 = std::f64::consts::SQRT_2;
        let k = self.groups as f64;
        let chance = |t: f64, freedom: f64| match self.how {
            PostHoc::Tukey | PostHoc::GamesHowell => range_above(t.abs() * ROOT, self.groups, freedom),
            PostHoc::Scheffe => f_above(t * t / (k - 1.0), k - 1.0, freedom),
            _ => t_both(t, freedom),
        };
        // How many standard errors the intervals reach.
        let reach = |freedom: f64| match self.how {
            PostHoc::Tukey | PostHoc::GamesHowell => range_quantile(self.level, self.groups, freedom) / ROOT,
            PostHoc::Scheffe => ((k - 1.0) * f_quantile(self.level, k - 1.0, freedom)).sqrt(),
            PostHoc::Unadjusted => t_quantile(1.0 - self.level / 2.0, freedom),
            // Holm's method has no intervals of its own, so they are Bonferroni's.
            PostHoc::Holm | PostHoc::Bonferroni => t_quantile(1.0 - self.level / 2.0 / self.many as f64, freedom),
        };
        let usual = found.first().map(|(.., freedom)| (*freedom, reach(*freedom)));
        let one = |(pair, difference, error, freedom): ([usize; 2], f64, f64, f64)| {
            let t = difference / error;
            let (p, far) = (chance(t, freedom), usual.filter(|(f, _)| *f == freedom).map_or_else(|| reach(freedom), |(_, far)| far));
            Distance { pair, difference, error, t, freedom, p, interval: [difference - far * error, difference + far * error] }
        };
        let mut all: Vec<Distance> = found.into_par_iter().map(one).collect();
        let adjust = match self.how {
            PostHoc::Holm => Adjust::Holm,
            PostHoc::Bonferroni => Adjust::Bonferroni,
            _ => Adjust::None,
        };
        let adjusted = adjust.adjust(&all.iter().map(|d| d.p).collect::<Vec<_>>());
        all.iter_mut().zip(adjusted).for_each(|(d, p)| d.p = p);
        all
    }
}

fn pairs(k: usize) -> impl Iterator<Item = [usize; 2]> {
    (0..k).flat_map(move |a| (a + 1..k).map(move |b| [a, b]))
}

/// Welch's test, and Brown and Forsythe's.
fn uneven(cells: &[Cell]) -> [Checked; 2] {
    let k = cells.len() as f64;
    let all: Vec<[f64; 3]> = cells.iter().map(|c| [c.spreading.rows as f64, c.spreading.mean, c.spreading.deviation.powi(2)]).collect();
    let rows: f64 = all.iter().map(|[n, ..]| n).sum();
    let weight: f64 = all.iter().map(|[n, _, v]| n / v).sum();
    let middle = all.iter().map(|[n, m, v]| n / v * m).sum::<f64>() / weight;
    let lack: f64 = all.iter().map(|[n, _, v]| (1.0 - n / v / weight).powi(2) / (n - 1.0)).sum();
    let value = all.iter().map(|[n, m, v]| n / v * (m - middle).powi(2)).sum::<f64>() / (k - 1.0) / (1.0 + 2.0 * (k - 2.0) / (k * k - 1.0) * lack);
    let free = (k * k - 1.0) / (3.0 * lack);
    let whole = all.iter().map(|[n, m, _]| n * m).sum::<f64>() / rows;
    let parts: Vec<f64> = all.iter().map(|[n, _, v]| (1.0 - n / rows) * v).collect();
    let under: f64 = parts.iter().sum();
    let brown = all.iter().map(|[n, m, _]| n * (m - whole).powi(2)).sum::<f64>() / under;
    let other = 1.0 / parts.iter().zip(&all).map(|(c, [n, ..])| (c / under).powi(2) / (n - 1.0)).sum::<f64>();
    [(value, free), (brown, other)].map(|(value, free)| Checked { value, freedom: [k - 1.0, free], p: f_above(value, k - 1.0, free) })
}

pub fn analyze_variance(data: &Data, rows: &Rows, how: &AnalyzeVariance, progress: &Progress) -> Result<Variances, String> {
    how.complete()?;
    let mut names = how.covariates.clone();
    names.push(how.dependent.clone());
    let table = Table::read(data, rows, &names, &how.factors, progress)?;
    table.factors.iter().try_for_each(|f| f.with(2, LEVELS))?;
    let sizes: Vec<usize> = table.factors.iter().map(|f| f.levels.len()).collect();
    let design = Design::new(&sizes, how.covariates.len(), how.interactions)?;
    let n = table.rows();
    let of: Vec<u32> = (0..n).into_par_iter().map(|place| table.factors.iter().fold(0, |cell, f| cell * f.levels.len() as u32 + f.of[place])).collect();
    // About the means, so that no digits are lost.
    let centres: Vec<f64> = table.numbers.iter().map(|c| mean(c)).collect();
    let columns: Vec<Vec<f64>> = table.numbers.iter().zip(&centres).map(|(c, m)| c.par_iter().map(|v| v - m).collect()).collect();
    progress.check()?;
    let moments = Moments::new(&columns, &of, design.cells);
    let cross = moments.cross(&design.parts, n);
    let y = design.parts.len();
    let everything: Vec<usize> = (0..y).collect();
    let free = n as f64 - y as f64;
    if free < 1.0 {
        return Err(format!("Only {} all answers, which is too few for {y} coefficients. Take out a factor or a covariate.", count(n, "row has", "rows have")));
    }
    let Some(full) = cross.solve(&everything, y) else {
        if how.interactions
            && let Some(cell) = empty(&moments, &design, &table.factors)
        {
            return Err(format!("No row that can be used has {cell}, so interactions can't be told apart. Leave out the interactions, or combine some groups."));
        }
        return Err("Some factors or covariates can be worked out from the others, so their effects can't be told apart. Take one of them out.".into());
    };
    let total: f64 = (0..design.cells).map(|c| moments.get(c, moments.wide - 1, moments.wide - 1)).sum();
    if !(full.left > 1e-12 * total) {
        return Err(format!("{} is the same in all rows of each group, so there is no spread to compare the groups with.", how.dependent));
    }
    let variance = full.left / free;
    let left = |on: &[usize]| cross.solve(on, y).map_or(f64::NAN, |s| s.left);
    let columns_of = |keep: &dyn Fn(usize, Term) -> bool| {
        std::iter::once(0).chain(design.terms.iter().enumerate().filter(|(i, (t, _))| keep(*i, *t)).flat_map(|(_, (_, columns))| columns.clone())).collect::<Vec<usize>>()
    };
    let called = |term: Term| match term {
        Term::Covariate(i) => how.covariates[i].clone(),
        Term::Factors(set) => Design::members(set).iter().map(|f| how.factors[*f].as_str()).collect::<Vec<_>>().join(" × "),
    };
    let effect = |(i, (term, columns)): (usize, &(Term, std::ops::Range<usize>))| {
        let squares = match how.squares {
            Squares::Third => left(&columns_of(&|j, _| j != i)) - full.left,
            Squares::Second => left(&columns_of(&|j, t| j != i && !term.within(t))) - left(&columns_of(&|_, t| !term.within(t))),
            Squares::First => left(&columns_of(&|j, _| j < i)) - left(&columns_of(&|j, _| j <= i)),
        };
        let squares = squares.max(0.0);
        let own = columns.len() as f64;
        let value = squares / own / variance;
        Effect {
            name: called(*term),
            squares,
            test: Checked { value, freedom: [own, free], p: f_above(value, own, free) },
            partial_eta: squares / (squares + full.left),
            eta: squares / total,
            omega: ((squares - own * variance) / (total + variance)).max(0.0),
        }
    };
    let effects = design.terms.par_iter().enumerate().map(effect).collect();
    progress.check()?;

    // Means of groups, and their distances.
    let middle = centres[centres.len() - 1];
    let error = |with: &[f64]| {
        let over: f64 = (0..y).filter(|i| with[*i] != 0.0).map(|i| with[i] * full.inverse.row(i).iter().zip(with).map(|(a, b)| a * b).sum::<f64>()).sum();
        (over.max(0.0) * variance).sqrt()
    };
    let value = |with: &[f64]| with.iter().zip(&full.b).map(|(a, b)| a * b).sum::<f64>();
    let far = t_quantile(1.0 - how.level / 2.0, free);
    let margins = |factors: Vec<usize>| {
        let levels: Vec<Vec<usize>> = factors.iter().fold(vec![Vec::new()], |all, f| all.iter().flat_map(|one| (0..sizes[*f]).map(move |l| [one.clone(), vec![l]].concat())).collect());
        let means = levels.into_iter().map(|at| {
            let with = design.margin(&factors, &at);
            let (mean, error) = (middle + value(&with), error(&with));
            Marginal { at, mean, error, interval: [mean - far * error, mean + far * error] }
        });
        Margins { means: means.collect(), factors }
    };
    let k = how.factors.len();
    let mut out = Variances {
        rows: n,
        left_out: table.left_out,
        levels: table.factors.iter().map(|f| f.levels.clone()).collect(),
        effects,
        left: [full.left, free],
        total: [total, n as f64 - 1.0],
        r2: 1.0 - full.left / total,
        r2_adjusted: 1.0 - full.left / free / (total / (n as f64 - 1.0)),
        margins: (0..k).map(|f| vec![f]).chain(pairs(k).filter(|_| how.interactions).map(Vec::from)).map(margins).collect(),
        held: centres[..centres.len() - 1].to_vec(),
        ..Variances::default()
    };

    let whole = Factor { levels: vec![String::new(); design.cells], of, ..Factor::default() };
    let groups = split(&table.numbers[table.numbers.len() - 1], Some(&whole));
    out.cells = groups
        .into_par_iter()
        .enumerate()
        .filter(|(_, values)| !values.is_empty())
        .map(|(cell, mut values)| {
            values.par_sort_unstable_by(f64::total_cmp);
            Cell { at: design.at(cell), spreading: spreading(&values, how.level), shape: shape(&values) }
        })
        .collect();
    progress.check()?;

    let compare = |factor: usize, within: Option<[usize; 2]>| {
        let groups = sizes[factor];
        let with = |level: usize| match within {
            None => design.margin(&[factor], &[level]),
            Some([other, at]) => design.margin(&[factor, other], &[level, at]),
        };
        let found = pairs(groups).map(|pair| {
            let [a, b] = pair.map(with);
            let between: Vec<f64> = a.iter().zip(&b).map(|(a, b)| a - b).collect();
            (pair, value(&between), error(&between), free)
        });
        let judge = Judge { how: how.post_hoc, groups, many: groups * (groups - 1) / 2, level: how.level };
        Distances { factor, within, all: judge.all(found.collect()) }
    };
    if how.post_hoc == PostHoc::GamesHowell {
        let groups = sizes[0];
        let found = pairs(groups).map(|pair| {
            let [(n, x, v), (m, y, w)] = pair.map(|g| (out.cells[g].spreading.rows as f64, out.cells[g].spreading.mean, out.cells[g].spreading.deviation.powi(2)));
            let (a, b) = (v / n, w / m);
            (pair, x - y, (a + b).sqrt(), (a + b).powi(2) / (a * a / (n - 1.0) + b * b / (m - 1.0)))
        });
        let judge = Judge { how: how.post_hoc, groups, many: groups * (groups - 1) / 2, level: how.level };
        out.distances.push(Distances { factor: 0, within: None, all: judge.all(found.collect()) });
    } else {
        out.distances.extend((0..k).map(|f| compare(f, None)));
        if k == 2 && how.interactions {
            out.distances.extend([(0, 1), (1, 0)].into_iter().flat_map(|(f, other)| (0..sizes[other]).map(move |at| (f, other, at))).map(|(f, other, at)| compare(f, Some([other, at]))));
        }
    }
    progress.check()?;

    out.slopes = (!how.covariates.is_empty()).then(|| slopes(&design, &moments, n, &full, how.covariates.len())).flatten();
    let at_cell: Vec<f64> = (0..design.cells).map(|c| design.parts.iter().zip(&full.b).filter(|(p, _)| p.times == 0).map(|(p, b)| p.of[c] * b).sum()).collect();
    let on: Vec<f64> = design.parts.iter().zip(&full.b).filter(|(p, _)| p.times > 0).map(|(_, b)| *b).collect();
    let (last, covariates) = columns.split_last().ok_or("There is nothing to explain.")?;
    let mut residuals: Vec<f64> = (0..n).into_par_iter().map(|place| last[place] - at_cell[whole.of[place] as usize] - covariates.iter().zip(&on).map(|(c, b)| c[place] * b).sum::<f64>()).collect();
    let mut groups: Vec<Vec<f64>> = split(&residuals, Some(&whole)).into_iter().filter(|g| !g.is_empty()).collect();
    if groups.iter().all(|g| g.len() > 1) {
        groups.par_iter_mut().for_each(|g| g.par_sort_unstable_by(f64::total_cmp));
        let (means, medians): (Vec<f64>, Vec<f64>) = groups.iter().map(|g| (mean(g), crate::describe::part(g, 0.5))).unzip();
        out.levene = Some([levene(&groups, &means), levene(&groups, &medians)]);
        if how.single() && out.cells.iter().all(|c| c.spreading.deviation > 0.0) {
            out.welch = Some(uneven(&out.cells));
        }
    }
    if how.single() {
        out.ranks = kruskal_wallis(&table.numbers[0], &whole.of, design.cells, Adjust::Holm);
    }
    residuals.par_sort_unstable_by(f64::total_cmp);
    out.residuals = spreading(&residuals, how.level);
    out.look = shape(&residuals);
    Ok(out)
}

/// Whether the covariates have the same effect in all groups of each factor.
fn slopes(design: &Design, moments: &Moments, rows: usize, full: &Solved, covariates: usize) -> Option<Checked> {
    let copy = |p: &Part| Part { of: p.of.clone(), times: p.times };
    let mut parts: Vec<Part> = design.parts.iter().map(copy).collect();
    for factor in 0..design.sizes.len() {
        for of in design.codes(1 << factor) {
            parts.extend((1..=covariates).map(|times| Part { of: of.clone(), times }));
        }
    }
    let (k, more) = (parts.len(), (parts.len() - design.parts.len()) as f64);
    let free = rows as f64 - k as f64;
    if free < 1.0 {
        return None;
    }
    let solved = moments.cross(&parts, rows).solve(&(0..k).collect::<Vec<_>>(), k)?;
    let value = (full.left - solved.left).max(0.0) / more / (solved.left / free);
    Some(Checked { value, freedom: [more, free], p: f_above(value, more, free) })
}
