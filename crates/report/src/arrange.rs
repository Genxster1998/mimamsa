//! Another order of a table's rows, fewer rows, and fewer columns.

use std::cmp::Ordering;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Cell, Column, Row, Table, Tint};

/// How someone wants to see a table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Arrangement {
    /// What the rows are sorted by. Those that are alike go by the next one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sort_by: Vec<Sorted>,
    /// Only rows whose name, or any text in them, has this in it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub containing: String,
    /// Only rows for which all of these are true.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<Limit>,
    /// The titles of columns that aren't shown.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_columns: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sorted {
    /// The title of a column, or of the names of the rows, such as `Path`.
    pub column: String,
    /// The highest first.
    #[serde(default)]
    pub descending: bool,
}

/// What has to be true of a number in a row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Limit {
    /// The title of the column with the number.
    pub column: String,
    pub test: Test,
    /// What it is compared with. `good` and `bad` need none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Test {
    #[default]
    AtMost,
    LessThan,
    AtLeast,
    MoreThan,
    /// At least this far from zero, in either direction.
    SizeAtLeast,
    /// What the window shows in green, such as a p value of a significant effect.
    Good,
    /// What the window shows in red.
    Bad,
}

impl Test {
    pub const ALL: [Self; 7] = [Self::AtMost, Self::LessThan, Self::AtLeast, Self::MoreThan, Self::SizeAtLeast, Self::Good, Self::Bad];

    pub fn name(self) -> &'static str {
        match self {
            Self::AtMost => "is at most",
            Self::LessThan => "is less than",
            Self::AtLeast => "is at least",
            Self::MoreThan => "is more than",
            Self::SizeAtLeast => "is as far from 0 as",
            Self::Good => "is green",
            Self::Bad => "is red",
        }
    }

    /// Whether it compares with a number.
    pub fn compares(self) -> bool {
        !matches!(self, Self::Good | Self::Bad)
    }
}

impl Limit {
    /// Such as "P values ≤ 0.05".
    pub fn in_words(&self) -> String {
        let (column, value) = (&self.column, mimamsa_data::short(self.value.unwrap_or(f64::NAN)));
        match self.test {
            Test::AtMost => format!("{column} ≤ {value}"),
            Test::LessThan => format!("{column} < {value}"),
            Test::AtLeast => format!("{column} ≥ {value}"),
            Test::MoreThan => format!("{column} > {value}"),
            Test::SizeAtLeast => format!("{column} ≥ {value} or ≤ −{value}"),
            Test::Good => format!("{column} in green"),
            Test::Bad => format!("{column} in red"),
        }
    }

    fn allows(&self, column: &Column, cell: Option<&Option<Cell>>) -> bool {
        let Some(cell) = cell else { return false };
        let than = self.value.unwrap_or(f64::NAN);
        let compared = |test: fn(f64, f64) -> bool| matches!(cell, Some(Cell::Number(v)) if test(*v, than));
        match self.test {
            Test::AtMost => compared(|v, than| v <= than),
            Test::LessThan => compared(|v, than| v < than),
            Test::AtLeast => compared(|v, than| v >= than),
            Test::MoreThan => compared(|v, than| v > than),
            Test::SizeAtLeast => compared(|v, than| v.abs() >= than),
            Test::Good => column.tint(cell) == Some(Tint::Good),
            Test::Bad => column.tint(cell) == Some(Tint::Bad),
        }
    }
}

impl Arrangement {
    /// Whether the table is as it was calculated.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// Whether rows may be missing.
    pub fn is_filter(&self) -> bool {
        !self.containing.is_empty() || !self.limits.is_empty()
    }

    /// Writes the columns as the table does, and says what it doesn't have.
    pub fn fitted(mut self, table: &Table) -> Result<Self, String> {
        let known = || table.columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join(", ");
        let find = |name: &str| table.columns.iter().find(|c| c.title.eq_ignore_ascii_case(name.trim())).map(|c| c.title.clone());
        let column = |name: &str| find(name).ok_or_else(|| format!("{} has no column called {name}. It has: {}.", table.title, known()));
        for sorted in &mut self.sort_by {
            sorted.column = if sorted.column.trim().eq_ignore_ascii_case(&table.of) { table.of.clone() } else { column(&sorted.column)? };
        }
        for limit in &mut self.limits {
            limit.column = column(&limit.column)?;
            let coloured = table.columns.iter().any(|c| c.title == limit.column && c.rule.is_some());
            if !limit.test.compares() {
                limit.value = None;
                if !coloured {
                    return Err(format!("{} has no colours that say what is good. Compare it with a number.", limit.column));
                }
            } else if limit.value.is_none_or(|v| !v.is_finite()) {
                return Err(format!("Say which number {} is compared with.", limit.column));
            }
        }
        self.hidden_columns = self.hidden_columns.iter().map(|name| column(name)).collect::<Result<_, _>>()?;
        self.containing = self.containing.trim().into();
        if !table.columns.is_empty() && table.columns.iter().all(|c| self.hidden_columns.contains(&c.title)) {
            return Err("At least one column has to stay.".into());
        }
        Ok(self)
    }
}

/// Empty cells are neither high nor low, and come last.
fn compared(a: Option<&Option<Cell>>, b: Option<&Option<Cell>>, descending: bool) -> Ordering {
    let turned = |order: Ordering| if descending { order.reverse() } else { order };
    match (a.and_then(Option::as_ref), b.and_then(Option::as_ref)) {
        (Some(Cell::Number(a)), Some(Cell::Number(b))) => turned(a.total_cmp(b)),
        (Some(Cell::Text(a)), Some(Cell::Text(b))) => turned(named(a, b)),
        (Some(Cell::Number(_)), Some(Cell::Text(_))) => Ordering::Less,
        (Some(Cell::Text(_)), Some(Cell::Number(_))) => Ordering::Greater,
        (a, b) => b.is_some().cmp(&a.is_some()),
    }
}

/// As people sort names: Q2 comes before Q10, and capitals count like small letters.
fn named(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut left, mut right) = (a.as_str(), b.as_str());
    loop {
        let (one, other) = (first_piece(left), first_piece(right));
        if one.is_empty() || other.is_empty() {
            return one.len().cmp(&other.len());
        }
        let order = match (one.parse::<u128>(), other.parse::<u128>()) {
            (Ok(one), Ok(other)) => one.cmp(&other),
            _ => one.cmp(other),
        };
        if order.is_ne() {
            return order;
        }
        (left, right) = (&left[one.len()..], &right[other.len()..]);
    }
}

/// The digits or the other letters that a text begins with.
fn first_piece(text: &str) -> &str {
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    &text[..text.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(text.len())]
}

impl Table {
    /// The table as someone wants to see it.
    pub fn arranged(&self, how: &Arrangement) -> Self {
        let place = |title: &str| self.columns.iter().position(|c| c.title == title);
        let wanted = how.containing.to_lowercase();
        let has = |row: &Row| {
            let texts = row.cells.iter().filter_map(|c| if let Some(Cell::Text(text)) = c { Some(text) } else { None });
            wanted.is_empty() || std::iter::once(&row.name).chain(texts).any(|text| text.to_lowercase().contains(&wanted))
        };
        let limits: Vec<(&Limit, usize)> = how.limits.iter().filter_map(|l| Some((l, place(&l.column)?))).collect();
        let mut rows: Vec<&Row> = self.rows.iter().filter(|r| has(r) && limits.iter().all(|(l, at)| l.allows(&self.columns[*at], r.cells.get(*at)))).collect();
        // No column of the table is the names of the rows.
        let keys: Vec<(Option<usize>, bool)> = how.sort_by.iter().map(|s| (place(&s.column), s.descending)).collect();
        rows.sort_by(|a, b| {
            let by = |(at, descending): &(Option<usize>, bool)| match at {
                Some(at) => compared(a.cells.get(*at), b.cells.get(*at), *descending),
                None if *descending => named(&b.name, &a.name),
                None => named(&a.name, &b.name),
            };
            keys.iter().map(by).find(|order| order.is_ne()).unwrap_or(Ordering::Equal)
        });
        let kept: Vec<usize> = (0..self.columns.len()).filter(|at| !how.hidden_columns.contains(&self.columns[*at].title)).collect();
        let row = |row: &Row| Row { name: row.name.clone(), cells: kept.iter().map(|at| row.cells.get(*at).cloned().flatten()).collect() };
        Self { title: self.title.clone(), of: self.of.clone(), columns: kept.iter().map(|at| self.columns[*at].clone()).collect(), rows: rows.into_iter().map(row).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rule;

    fn table() -> Table {
        let row = |name: &str, effect: f64, p: f64, kind: &str| Row { name: name.into(), cells: vec![Cell::number(effect), Cell::number(p), Cell::text(kind)] };
        Table {
            title: "Paths".into(),
            of: "Path".into(),
            columns: vec![Column::new("Effect"), Column::with("P values", Rule::P(0.05)), Column::new("Kind")],
            rows: vec![row("B2 → C", 0.4, 0.001, "direct"), row("A → C", -0.5, 0.2, "indirect"), row("B10 → C", f64::NAN, 0.04, "direct"), row("B1 → C", 0.1, 0.05, "total")],
        }
    }

    fn names(how: Arrangement) -> Vec<String> {
        let how = how.fitted(&table()).unwrap();
        table().arranged(&how).rows.into_iter().map(|r| r.name.replace(" → C", "")).collect()
    }

    fn by(column: &str, descending: bool) -> Arrangement {
        Arrangement { sort_by: vec![Sorted { column: column.into(), descending }], ..Arrangement::default() }
    }

    #[test]
    fn rows_are_sorted() {
        assert_eq!(names(Arrangement::default()), ["B2", "A", "B10", "B1"]);
        assert_eq!(names(by("effect", false)), ["A", "B1", "B2", "B10"], "what is empty comes last");
        assert_eq!(names(by("Effect", true)), ["B2", "B1", "A", "B10"], "here, too");
        assert_eq!(names(by("Path", false)), ["A", "B1", "B2", "B10"], "numbers in names count");
        let two = Arrangement { sort_by: vec![Sorted { column: "Kind".into(), descending: false }, Sorted { column: "P values".into(), descending: true }], ..Arrangement::default() };
        assert_eq!(names(two), ["B10", "B2", "A", "B1"]);
    }

    #[test]
    fn rows_are_filtered() {
        let limit = |column: &str, test, value| Arrangement { limits: vec![Limit { column: column.into(), test, value }], ..Arrangement::default() };
        assert_eq!(names(limit("p values", Test::Good, None)), ["B2", "B10", "B1"]);
        assert_eq!(names(limit("P values", Test::Bad, Some(3.0))), ["A"]);
        assert_eq!(names(limit("P values", Test::LessThan, Some(0.05))), ["B2", "B10"]);
        assert_eq!(names(limit("Effect", Test::SizeAtLeast, Some(0.4))), ["B2", "A"], "nothing is no number");
        assert_eq!(names(Arrangement { containing: " B1".into(), ..Arrangement::default() }), ["B10", "B1"]);
        assert_eq!(names(Arrangement { containing: "INDIRECT".into(), ..Arrangement::default() }), ["A"]);
        let problem = |how: Arrangement| how.fitted(&table()).unwrap_err();
        assert!(problem(limit("Effect", Test::Good, None)).contains("no colours"));
        assert!(problem(limit("Effect", Test::AtMost, None)).contains("which number"));
        assert!(problem(limit("Size", Test::AtMost, None)).contains("It has: Effect, P values, Kind"));
    }

    #[test]
    fn columns_are_hidden() {
        let hide = |names: &[&str]| Arrangement { hidden_columns: names.iter().map(|n| n.to_string()).collect(), ..Arrangement::default() };
        let how = Arrangement { sort_by: by("P values", false).sort_by, ..hide(&["p values"]) }.fitted(&table()).unwrap();
        let t = table().arranged(&how);
        assert_eq!((t.columns.len(), t.rows[0].cells.len(), t.rows[1].name.as_str()), (2, 2, "B10 → C"), "sorted by what is hidden");
        assert!(hide(&["Effect", "P values", "Kind"]).fitted(&table()).is_err());
    }
}
