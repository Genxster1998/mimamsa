//! Path models: constructs, their indicators, and the paths between them.
//! Nothing here calculates one or knows about the app.
//!
//! Constructs are known by their names, which are different from each other.
//! An indicator is a variable of the model's data, known by its name too. As
//! variables can be deleted, a model may name some that aren't there any more:
//! [`Model::problems`] says so.

mod arrange;
mod check;
mod edit;
mod group;
mod higher;
mod param;
mod picture;
mod place;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use arrange::Align;
pub use check::{Known, Problem, trouble};
pub use edit::{Ends, One, Parts};
pub use group::{by_name, name_for};
pub use param::{Constraint, ErrorCovariance, Param};
pub use picture::{Ink, Numbers, Picture, SMALL, Shape, cut, light, tip, width, wrapped};
pub use place::{ERROR, NODE, Place, Places, Point, Rect, along, distance};

/// The method a model is made for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Partial least squares: constructs are weighted sums of their indicators.
    #[default]
    PlsSem,
    /// Covariance-based: constructs are common factors behind their indicators.
    CbSem,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::PlsSem, Self::CbSem];

    pub fn name(self) -> &'static str {
        match self {
            Self::PlsSem => "PLS-SEM",
            Self::CbSem => "CB-SEM",
        }
    }
}

/// How a construct and its indicators belong together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Measurement {
    /// The construct shows in its indicators, so the arrows point to them.
    #[default]
    Reflective,
    /// The indicators make up the construct, so the arrows point to it.
    Formative,
}

impl Measurement {
    pub const ALL: [Self; 2] = [Self::Reflective, Self::Formative];

    pub fn name(self) -> &'static str {
        match self {
            Self::Reflective => "Reflective",
            Self::Formative => "Formative",
        }
    }
}

/// How PLS-SEM finds the weights of a construct's indicators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Weighting {
    /// Mode A if the construct is reflective, and mode B if it is formative.
    #[default]
    Automatic,
    /// By each indicator's own correlation with the construct.
    ModeA,
    /// By regression, which takes into account how the indicators go together.
    ModeB,
    /// All indicators count the same.
    SumScores,
}

impl Weighting {
    pub const ALL: [Self; 4] = [Self::Automatic, Self::ModeA, Self::ModeB, Self::SumScores];

    pub fn name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::ModeA => "Mode A",
            Self::ModeB => "Mode B",
            Self::SumScores => "Sum scores",
        }
    }
}

/// Where a construct's indicators stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    pub const ALL: [Self; 4] = [Self::Left, Self::Top, Self::Right, Self::Bottom];

    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Top => "Top",
            Self::Right => "Right",
            Self::Bottom => "Bottom",
        }
    }
}

/// A variable that measures a construct.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Indicator {
    /// The variable's name.
    pub name: String,
    /// Where it stands, seen from the construct, if it was moved out of its row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Point>,
}

/// Something that can't be measured directly, such as trust.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Construct {
    pub name: String,
    /// The place of its middle.
    pub at: Point,
    #[serde(default)]
    pub measurement: Measurement,
    #[serde(default)]
    pub weighting: Weighting,
    #[serde(default)]
    pub side: Side,
    /// Its indicators aren't drawn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
    #[serde(default)]
    pub indicators: Vec<Indicator>,
}

/// An effect of one construct on another.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Path {
    pub from: String,
    pub to: String,
    /// Places it goes through on its way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<Point>,
    /// Corrects it for causes that both constructs share and the model doesn't
    /// have, with a Gaussian copula.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copula: bool,
}

/// A path whose strength depends on other constructs. Their product has an
/// effect of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Moderation {
    /// The construct the path starts from.
    pub from: String,
    /// The construct the path leads to.
    pub to: String,
    /// The constructs that change how strong the path is. The one the path starts from gives its quadratic effect.
    pub moderators: Vec<String>,
}

impl Moderation {
    pub fn is_square(&self) -> bool {
        self.moderators.as_slice() == std::slice::from_ref(&self.from)
    }

    /// The constructs that are multiplied.
    pub fn factors(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.from).chain(&self.moderators)
    }

    /// What the product is called, such as "SAT × SWITCH".
    pub fn name(&self) -> String {
        if self.is_square() { format!("{}²", self.from) } else { self.factors().map(String::as_str).collect::<Vec<_>>().join(" × ") }
    }

    /// Whether both have the same product and lead to the same construct.
    pub fn is_same(&self, other: &Self) -> bool {
        let sorted = |m: &Self| {
            let mut all: Vec<String> = m.factors().cloned().collect();
            all.sort();
            all
        };
        self.to == other.to && sorted(self) == sorted(other)
    }
}

/// Two constructs that vary together for reasons the model doesn't say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Covariance {
    /// One construct.
    pub a: String,
    /// The other one.
    pub b: String,
}

impl Covariance {
    pub fn is_of(&self, a: &str, b: &str) -> bool {
        self.a == a && self.b == b || self.a == b && self.b == a
    }
}

/// Words on the canvas.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    /// The place of its upper left corner.
    pub at: Point,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub kind: Kind,
    pub constructs: Vec<Construct>,
    pub paths: Vec<Path>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moderations: Vec<Moderation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub covariances: Vec<Covariance>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub error_covariances: Vec<ErrorCovariance>,
    /// What is laid down about the numbers of a CB-SEM model.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<Constraint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
}

impl Model {
    pub fn new(kind: Kind) -> Self {
        Self { kind, ..Self::default() }
    }

    /// The place of the construct with this name in the list.
    pub fn find(&self, name: &str) -> Result<usize, String> {
        self.constructs.iter().position(|c| c.name == name).ok_or_else(|| match self.constructs.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim())) {
            Some(close) => format!("There is no construct called {name} in this model. Did you mean {}?", close.name),
            None => format!("There is no construct called {name} in this model."),
        })
    }

    pub fn construct(&self, name: &str) -> Option<&Construct> {
        self.constructs.iter().find(|c| c.name == name)
    }

    pub fn path(&self, from: &str, to: &str) -> Option<&Path> {
        self.paths.iter().find(|p| p.from == from && p.to == to)
    }

    /// How many constructs have this variable as an indicator.
    pub fn uses(&self, variable: &str) -> usize {
        self.constructs.iter().filter(|c| c.indicators.iter().any(|i| i.name == variable)).count()
    }

    /// How many different variables it needs.
    pub fn variables(&self) -> usize {
        self.constructs.iter().flat_map(|c| &c.indicators).map(|i| i.name.as_str()).collect::<std::collections::HashSet<_>>().len()
    }

    /// Whether both give the same results with the same data. Where things
    /// stand on the canvas and what notes say doesn't matter.
    pub fn calculates_as(&self, other: &Self) -> bool {
        let sorted = |m: &Self| {
            let constructs: Vec<_> = m.constructs.iter().map(|c| (c.name.clone(), c.measurement, c.weighting, c.indicators.iter().map(|i| i.name.clone()).collect::<Vec<_>>())).collect();
            let mut paths: Vec<_> = m.paths.iter().map(|p| (p.from.clone(), p.to.clone(), p.copula)).collect();
            let mut products: Vec<_> = m.moderations.iter().map(|m| (m.to.clone(), m.factors().cloned().collect::<std::collections::BTreeSet<_>>())).collect();
            let mut covariances: Vec<_> = m.covariances.iter().map(|c| [&c.a, &c.b].into_iter().cloned().collect::<std::collections::BTreeSet<_>>()).collect();
            let mut errors: Vec<_> = m.error_covariances.iter().map(|c| Param::ErrorCovariance { a: c.a.clone(), b: c.b.clone() }.sorted()).collect();
            let mut constraints: Vec<_> = m.constraints.iter().map(|c| (c.of.sorted(), c.fixed.map(f64::to_bits), c.label.clone())).collect();
            paths.sort();
            products.sort();
            covariances.sort();
            errors.sort();
            constraints.sort();
            (m.kind, constructs, paths, products, covariances, errors, constraints)
        };
        sorted(self) == sorted(other)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The model of the simulated survey, whose right results are known.
    pub(crate) fn survey() -> Model {
        let mut m = Model::new(Kind::PlsSem);
        for (name, n) in [("QUAL", 4), ("PRICE", 3), ("TRUST", 3), ("SAT", 3), ("SWITCH", 3), ("LOY", 4)] {
            m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
        }
        for (from, to) in [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")] {
            m.connect(from, to).unwrap();
        }
        m
    }

    #[test]
    fn only_what_matters_makes_a_model_another_one() {
        let m = survey();
        let mut same = m.clone();
        same.constructs[0].at = Point::new(500.0, 20.0);
        same.constructs[1].folded = true;
        same.paths.reverse();
        same.notes.push(Note { text: "Look again".into(), at: Point::default() });
        assert!(m.calculates_as(&same) && m != same);
        let mut other = m.clone();
        other.constructs[1].measurement = Measurement::Formative;
        assert!(!m.calculates_as(&other));
        let mut other = m.clone();
        other.paths.pop();
        assert!(!m.calculates_as(&other));
    }

    #[test]
    fn a_model_comes_back_as_it_was_saved() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        m.constructs[0].indicators[1].at = Some(Point { x: -80.0, y: 12.0 });
        m.paths[0].bends.push(Point { x: 1.0, y: 2.0 });
        m.notes.push(Note { text: "Pilot".into(), at: Point::default() });
        let text = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<Model>(&text).unwrap(), m);
        assert_eq!(serde_json::from_str::<Model>("{}").unwrap(), Model::default(), "later versions may leave things out");
    }

    #[test]
    fn products_have_names() {
        let one = Moderation { from: "SAT".into(), to: "LOY".into(), moderators: vec!["SWITCH".into(), "AGE".into()] };
        assert_eq!(one.name(), "SAT × SWITCH × AGE");
        let turned = Moderation { from: "AGE".into(), to: "LOY".into(), moderators: vec!["SAT".into(), "SWITCH".into()] };
        assert!(one.is_same(&turned), "a product is the same in any order");
        let square = Moderation { from: "SAT".into(), to: "LOY".into(), moderators: vec!["SAT".into()] };
        assert_eq!((square.name(), square.is_square(), one.is_square()), ("SAT²".into(), true, false));
    }

    #[test]
    fn a_wrong_name_is_answered_with_the_right_one() {
        let m = survey();
        assert!(m.find("sat").unwrap_err().contains("Did you mean SAT?"));
        assert!(m.find("MOOD").unwrap_err().ends_with("called MOOD in this model."));
        assert_eq!((m.uses("SAT1"), m.uses("age"), m.variables()), (1, 0, 20));
    }
}
