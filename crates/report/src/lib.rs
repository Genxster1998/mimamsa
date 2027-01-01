//! The results of an analysis as tables and charts. The window shows them, AI
//! reads them, and Excel and HTML files are made from them.
//!
//! A report holds finished numbers and the model as it was, so that it stays
//! the same whatever happens to the data, the model or the app.

mod arrange;
mod basics;
mod beside;
mod cbsem;
mod chart;
mod copied;
mod excel;
mod factors;
mod groups;
mod html;
mod more;
mod necessity;
mod panel;
mod parts;
mod pls;
mod predict;
mod process;
mod regression;
mod segments;
mod together;
mod variance;

use mimamsa_data::Rows;
use mimamsa_model::{Model, Numbers, Point};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use arrange::{Arrangement, Limit, Sorted, Test};
pub use basics::{Counts, correlations_report, crosstab_report, describe_report, frequencies_report, means_report};
pub use beside::{Grouped, compared, side_by_side};
pub use cbsem::{cb_bootstrap_report, cbsem_report};
pub use chart::{Boxed, Chart, Drawn, Spot, Trace};
pub use copied::{Copied, Part};
pub use excel::{excel, sheet_names};
pub use factors::{factors_report, reliability_report};
pub use groups::{multigroup_report, permutation_report};
pub use html::html;
pub use more::{blindfold_report, components_report, ipma_report, tetrads_report};
pub use necessity::necessity_report;
pub use panel::panel_report;
pub use parts::About;
pub use pls::{bootstrap_report, pls_report, rows_for};
pub use predict::{predict_report, versus_report};
pub use process::process_report;
pub use regression::{logistic_report, regression_bootstrap_report, regression_report};
pub use segments::{fimix_report, pos_report};
pub use together::{cb_groups_report, fit_report, invariance_report};
pub use variance::{measures_report, variance_report};

/// Later versions that write reports older ones can't read count this up.
/// Results that need nothing new are still written as before.
pub const FORMAT: u32 = 3;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub format: u32,
    /// What was done, such as "Bootstrapping".
    pub method: String,
    /// What it is called, if that isn't just the model and the method.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The names of the model and of its data at that time. Empty if the
    /// results are of data alone.
    pub model_name: String,
    pub data_name: String,
    /// What to know before reading it, such as samples that failed.
    pub notes: Vec<String>,
    /// The model as it was.
    pub model: Model,
    /// The model as it was calculated, if that is another one: a measurement
    /// model without its paths, or one with covariances that nobody drew.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drawn: Option<Model>,
    pub marks: Marks,
    pub sections: Vec<Section>,
    /// Who belongs to which segment, where segments were looked for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<Segmented>,
    /// What was found in each group, if several were calculated one by one. The
    /// sections of this report then have them side by side.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Grouped>,
}

/// The segments of all rows, for one number of segments.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Segmented {
    /// How many segments there are.
    pub count: usize,
    /// A letter for each row of the data: 1 for the first segment and so on up
    /// to 9, and then a, b, c. A dot stands for a row that wasn't used. Rows at
    /// the end that weren't used may be left out.
    pub of: String,
}

impl Segmented {
    /// From the segments of the rows that are used, counted from 0.
    pub(crate) fn new(count: usize, rows: Option<&Rows>, segments: &[u8]) -> Self {
        let mut of = Vec::with_capacity(segments.len());
        for (place, segment) in segments.iter().enumerate() {
            of.resize(rows.map_or(place, |r| r.at(place)), '.');
            of.push(char::from_digit(u32::from(*segment) + 1, 36).unwrap_or('.'));
        }
        Self { count, of: of.into_iter().collect() }
    }

    /// The number of each row's segment, from 1. NaN for rows that weren't used.
    pub fn numbers(&self, rows: usize) -> Vec<f64> {
        let mut all: Vec<f64> = self.of.chars().map(|c| c.to_digit(36).map_or(f64::NAN, f64::from)).collect();
        all.resize(rows, f64::NAN);
        all
    }
}

/// What can be written on the picture of the model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    /// One number for each construct.
    pub constructs: Vec<Mark>,
    /// For each path, and then for each moderation.
    pub paths: Vec<Mark>,
    /// For each indicator, construct after construct.
    pub indicators: Vec<Mark>,
    /// For CB-SEM, what goes with each choice for the paths: on the covariances
    /// of constructs, and beside what paths leave unexplained of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub covariances: Vec<Mark>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rests: Vec<Mark>,
    /// What goes with each choice for the indicators: beside their errors, and
    /// on the covariances of these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<Mark>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub error_covariances: Vec<Mark>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// Such as "Path coefficients".
    pub name: String,
    pub values: Vec<Option<f64>>,
    /// Shown behind it in brackets, such as its p value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<Vec<Option<f64>>>,
}

impl Mark {
    fn text(&self, at: usize, digits: usize) -> String {
        let Some(value) = self.values.get(at).copied().flatten() else { return String::new() };
        match self.beside.as_ref().and_then(|b| b.get(at).copied().flatten()) {
            Some(beside) => format!("{} ({})", number(value, digits), number(beside, digits)),
            None => number(value, digits),
        }
    }
}

/// Some tables and charts that belong together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    /// Sections of the same group stand together in the contents.
    pub group: String,
    /// No other section of the report has the same.
    pub title: String,
    /// What it says, and how to read it.
    pub about: String,
    pub tables: Vec<Table>,
    pub charts: Vec<Chart>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Table {
    pub title: String,
    /// What the rows are, such as "Path".
    pub of: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Column {
    pub title: String,
    /// What makes a number in this column good or bad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<Rule>,
    /// It holds whole numbers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Row {
    pub name: String,
    /// One for each column. Empty where there is nothing to say.
    pub cells: Vec<Option<Cell>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Cell {
    Number(f64),
    Text(String),
}

impl Cell {
    /// Nothing for what couldn't be calculated.
    pub fn number(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self::Number(value))
    }

    pub fn text(text: impl Into<String>) -> Option<Self> {
        Some(Self::Text(text.into()))
    }
}

/// What a result is measured against. The limits are those that SmartPLS uses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Loading,
    Reliability,
    Ave,
    F2,
    Htmt,
    Vif,
    /// How far a covariance is from what the model implies, in standard errors.
    Residual,
    /// Where more than nothing is good, such as Q² of predictions.
    Above,
    /// Where less than nothing is good, such as how much larger errors are than those of a benchmark.
    Below,
    /// A p value at this significance level.
    P(f64),
    /// The p value of a test that a method needs not to be significant at this level.
    Holds(f64),
}

/// How good a result is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Good,
    Bad,
}

impl Rule {
    /// Nothing for what lies between good and bad.
    pub fn tint(self, value: f64) -> Option<Tint> {
        let (good, bad) = match self {
            Self::Loading | Self::Reliability => (value >= 0.7, value < 0.7),
            Self::Ave => (value >= 0.5, value < 0.5),
            Self::F2 => (value >= 0.15, value < 0.02),
            Self::Htmt => (value <= 0.85, value > 0.9),
            Self::Vif => (value <= 3.0, value > 5.0),
            Self::Residual => (false, value.abs() > 2.58),
            Self::Above => (value > 0.0, value <= 0.0),
            Self::Below => (value < 0.0, value >= 0.0),
            Self::P(level) => (value <= level, value > level),
            Self::Holds(level) => (value > level, value <= level),
        };
        if good { Some(Tint::Good) } else { bad.then_some(Tint::Bad) }
    }

    /// The colours in words.
    pub fn meaning(self) -> String {
        match self {
            Self::Loading | Self::Reliability => "Green from 0.70, red below".into(),
            Self::Ave => "Green from 0.50, red below".into(),
            Self::F2 => "Green from 0.15, red below 0.02".into(),
            Self::Htmt => "Green up to 0.85, red above 0.90".into(),
            Self::Vif => "Green up to 3, red above 5".into(),
            Self::Residual => "Red beyond 2.58 in either direction".into(),
            Self::Above => "Green above 0, red below".into(),
            Self::Below => "Green below 0, red above".into(),
            Self::P(level) => format!("Green up to {}, red above", mimamsa_data::short(level)),
            Self::Holds(level) => format!("Green above {}, red below", mimamsa_data::short(level)),
        }
    }

    /// The limit that a chart shows.
    fn limit(self) -> Option<f64> {
        match self {
            Self::Loading | Self::Reliability => Some(0.7),
            Self::Ave => Some(0.5),
            Self::F2 => Some(0.15),
            Self::Htmt => Some(0.85),
            Self::Vif => Some(3.0),
            Self::Above | Self::Below | Self::Residual | Self::P(_) | Self::Holds(_) => None,
        }
    }
}

/// A number with this many digits behind the point.
pub fn number(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    // Nothing is left of a small negative number but its sign.
    if text.starts_with('-') && text.chars().all(|c| matches!(c, '-' | '0' | '.')) { text[1..].into() } else { text }
}

impl Column {
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    pub fn with(title: impl Into<String>, rule: Rule) -> Self {
        Self { title: title.into(), rule: Some(rule), whole: false }
    }

    pub fn whole(title: impl Into<String>) -> Self {
        Self { title: title.into(), rule: None, whole: true }
    }

    /// What stands in a cell of it.
    pub fn show(&self, cell: &Option<Cell>, digits: usize) -> String {
        match cell {
            None => String::new(),
            Some(Cell::Number(v)) if self.whole => mimamsa_data::grouped(v.max(0.0) as usize),
            Some(Cell::Number(v)) => number(*v, digits),
            Some(Cell::Text(text)) => text.clone(),
        }
    }

    pub fn tint(&self, cell: &Option<Cell>) -> Option<Tint> {
        if let Some(Cell::Number(v)) = cell { self.rule?.tint(*v) } else { None }
    }
}

impl Table {
    /// The different rules its columns have.
    pub fn rules(&self) -> Vec<Rule> {
        let mut all: Vec<Rule> = Vec::new();
        for rule in self.columns.iter().filter_map(|c| c.rule) {
            if !all.iter().any(|r| r.meaning() == rule.meaning()) {
                all.push(rule);
            }
        }
        all
    }

    /// What the colours of its columns mean, if it has any.
    pub fn colours(&self) -> Option<String> {
        let rules = self.rules();
        let of = |rule: Rule| self.columns.iter().filter(|c| c.rule.is_some_and(|r| r.meaning() == rule.meaning())).map(|c| c.title.clone()).collect::<Vec<_>>();
        match rules.as_slice() {
            [] => None,
            [one] => Some(format!("{}.", one.meaning())),
            all => Some(all.iter().map(|rule| format!("{}: {}.", mimamsa_data::listed(&of(*rule)), rule.meaning().replacen("Green", "green", 1))).collect::<Vec<_>>().join(" ")),
        }
    }
}

/// What is written on the picture of a model: the numbers of the marks that
/// are wanted, by their places. Nothing of a kind that isn't there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    pub constructs: Option<usize>,
    pub paths: Option<usize>,
    pub indicators: Option<usize>,
}

impl Chosen {
    /// The first of each kind.
    pub const FIRST: Self = Self { constructs: Some(0), paths: Some(0), indicators: Some(0) };
}

impl Report {
    pub fn section(&self, title: &str) -> Result<&Section, String> {
        let same = |s: &&Section| s.title.eq_ignore_ascii_case(title.trim());
        self.sections
            .iter()
            .find(same)
            .ok_or_else(|| format!("There is no section called {title} in this report. It has: {}.", self.sections.iter().map(|s| s.title.as_str()).collect::<Vec<_>>().join(", ")))
    }

    /// What the report is called until someone names it.
    pub fn name(&self) -> String {
        if self.title.is_empty() { format!("{}, {}", self.model_name, self.method) } else { self.title.clone() }
    }

    /// How many rows were used. It is among the settings, behind the name of a
    /// group, if it was one. Each of several groups has its own.
    pub fn rows(&self) -> Option<usize> {
        if !self.groups.is_empty() {
            return None;
        }
        let settings = self.section("Settings").ok()?.tables.first()?;
        let all = settings.rows.iter().skip_while(|r| r.name != "Rows").take_while(|r| r.name == "Rows");
        all.filter_map(|r| if let Some(Cell::Text(t)) = r.cells.first()? { t.replace(',', "").parse().ok() } else { None }).last()
    }

    /// Whether there is a model to show the numbers on.
    pub fn has_picture(&self) -> bool {
        // Each group has numbers of its own.
        !self.model.constructs.is_empty() && self.groups.is_empty()
    }

    /// The model as its picture shows it.
    pub fn shown(&self) -> &Model {
        self.drawn.as_ref().unwrap_or(&self.model)
    }

    /// The results to write on the picture of the model.
    pub fn numbers(&self, chosen: Chosen, digits: usize) -> Numbers {
        let of = |marks: &[Mark], at: Option<usize>, count: usize| {
            let mark = at.and_then(|at| marks.get(at));
            (0..count).map(|i| mark.map(|m| m.text(i, digits)).unwrap_or_default()).collect::<Vec<_>>()
        };
        let (m, marks) = (self.shown(), &self.marks);
        let mut paths = of(&marks.paths, chosen.paths, m.paths.len() + m.moderations.len());
        let moderations = paths.split_off(m.paths.len());
        let of_items = |marks: &[Mark]| {
            let mut all = of(marks, chosen.indicators, m.constructs.iter().map(|c| c.indicators.len()).sum()).into_iter();
            m.constructs.iter().map(|c| all.by_ref().take(c.indicators.len()).collect()).collect()
        };
        Numbers {
            constructs: of(&marks.constructs, chosen.constructs, m.constructs.len()),
            paths,
            moderations,
            arms: of_items(&marks.indicators),
            covariances: of(&marks.covariances, chosen.paths, m.covariances.len()),
            error_covariances: of(&marks.error_covariances, chosen.indicators, m.error_covariances.len()),
            errors: of_items(&marks.errors),
            rests: of(&marks.rests, chosen.paths, m.constructs.len()),
            spread: true,
        }
    }

    /// The model with its results, as an SVG image on white, and its size.
    pub fn picture(&self, chosen: Chosen, digits: usize) -> (String, Point) {
        let (m, numbers) = (self.shown(), self.numbers(chosen, digits));
        let room = m.bounds_with(&numbers).grown(16.0);
        (m.picture_with(&|_, _| false, &numbers).svg(room, true), room.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_never_minus_zero() {
        assert_eq!((number(0.49192, 3), number(-0.0004, 3), number(-0.0005001, 3), number(1234.5, 1)), ("0.492".into(), "0.000".into(), "-0.001".into(), "1234.5".into()));
        let column = Column::whole("Rows");
        assert_eq!(column.show(&Cell::number(12345.0), 3), "12,345");
        assert_eq!((column.show(&Cell::number(f64::NAN), 3), column.show(&Cell::text("Path"), 3)), (String::new(), "Path".into()));
    }

    #[test]
    fn segments_come_back_row_by_row() {
        let rows = Rows::These(std::sync::Arc::new(vec![1, 2, 5]));
        let s = Segmented::new(10, Some(&rows), &[0, 9, 1]);
        assert_eq!(s.of, ".1a..2");
        let numbers = s.numbers(7);
        assert_eq!((numbers[1], numbers[2], numbers[5]), (1.0, 10.0, 2.0));
        assert!(numbers.len() == 7 && [0, 3, 4, 6].iter().all(|i| numbers[*i].is_nan()));
    }

    #[test]
    fn colours_are_explained() {
        let of = |columns| Table { columns, ..Table::default() };
        assert_eq!(of(vec![Column::new("Mean")]).colours(), None);
        assert_eq!(of(vec![Column::with("A", Rule::Ave)]).colours().unwrap(), "Green from 0.50, red below.");
        let both = of(vec![Column::with("Alpha", Rule::Reliability), Column::with("Loading", Rule::Loading), Column::with("AVE", Rule::Ave)]);
        assert_eq!(both.colours().unwrap(), "Alpha and Loading: green from 0.70, red below. AVE: green from 0.50, red below.");
    }

    #[test]
    fn colours_have_the_limits_of_smartpls() {
        use Tint::{Bad, Good};
        let all = [
            (Rule::Loading, [0.7, 0.699], [Some(Good), Some(Bad)]),
            (Rule::Ave, [0.5, 0.49], [Some(Good), Some(Bad)]),
            (Rule::F2, [0.15, 0.02], [Some(Good), None]),
            (Rule::F2, [0.1499, 0.0199], [None, Some(Bad)]),
            (Rule::Htmt, [0.85, 0.9], [Some(Good), None]),
            (Rule::Htmt, [0.8501, 0.901], [None, Some(Bad)]),
            (Rule::Vif, [3.0, 5.0], [Some(Good), None]),
            (Rule::Vif, [3.1, 5.1], [None, Some(Bad)]),
            (Rule::P(0.05), [0.05, 0.051], [Some(Good), Some(Bad)]),
        ];
        for (rule, values, tints) in all {
            assert_eq!(values.map(|v| rule.tint(v)), tints, "{rule:?} {values:?}");
        }
        assert_eq!(Rule::P(0.1).meaning(), "Green up to 0.1, red above");
    }
}
