//! What is known about a variable, apart from its values.

use std::collections::HashSet;

use arrow_array::Array as _;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::column::Column;
use crate::number::{exact, short};

/// How a variable's values are to be understood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// Numbers with equal steps between them, such as an age. Rating scales are usually treated this way too.
    #[default]
    Metric,
    /// Numbers that only say which is more, such as a rank. Every method treats them as metric.
    Ordinal,
    /// Two values, such as yes and no.
    Binary,
    /// Groups without an order, such as regions.
    Categorical,
    /// Words to read, such as a comment. No method uses them.
    Text,
}

impl Scale {
    pub const ALL: [Self; 5] = [Self::Metric, Self::Ordinal, Self::Binary, Self::Categorical, Self::Text];

    pub fn name(self) -> &'static str {
        match self {
            Self::Metric => "Metric",
            Self::Ordinal => "Ordinal",
            Self::Binary => "Binary",
            Self::Categorical => "Categorical",
            Self::Text => "Text",
        }
    }
}

/// One value of a variable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
}

impl Value {
    /// As it is typed: a number if it can be read as one.
    pub fn typed(text: &str) -> Self {
        let text = text.trim();
        crate::number::parse(text.as_bytes(), b'.').map_or_else(|| Self::Text(text.into()), Self::Number)
    }

    pub fn exact(&self) -> String {
        match self {
            Self::Number(n) => exact(*n),
            Self::Text(t) => t.clone(),
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => f.write_str(&short(*n)),
            Self::Text(t) => f.write_str(t),
        }
    }
}

/// What one value stands for, such as 1 for "never".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ValueLabel {
    pub value: Value,
    pub label: String,
}

/// A variable and how it is to be used.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Variable {
    /// Its name, which no other variable in the same data has.
    pub name: String,
    /// What it asks or measures, in full.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default)]
    pub scale: Scale,
    /// Values that mean there is no answer, such as -99. Empty cells always do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<Value>,
    /// All numbers from the first to the second also mean that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_range: Option<[f64; 2]>,
    /// The lowest value that can be answered, such as 1 on a scale from 1 to 7. The lowest answer given, if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// The highest value that can be answered. The highest answer given, if left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// What its values stand for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<ValueLabel>,
    /// How it was made, if it came from other variables.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub made: String,
}

impl Variable {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// What a value stands for, if that is known.
    pub fn label_of(&self, value: &Value) -> Option<&str> {
        self.labels.iter().find(|l| l.value == *value).map(|l| l.label.as_str())
    }

    /// The value that is meant: a label can stand for one.
    pub fn value_of(&self, given: &Value) -> Value {
        match given {
            Value::Text(t) => self.labels.iter().find(|l| l.label == *t).map_or_else(|| given.clone(), |l| l.value.clone()),
            Value::Number(_) => given.clone(),
        }
    }
}

/// Labels sorted by their values: numbers first, then text.
pub fn in_order(mut labels: Vec<ValueLabel>) -> Vec<ValueLabel> {
    labels.sort_by(|a, b| match (&a.value, &b.value) {
        (Value::Number(a), Value::Number(b)) => a.total_cmp(b),
        (Value::Text(a), Value::Text(b)) => a.cmp(b),
        (Value::Number(_), Value::Text(_)) => std::cmp::Ordering::Less,
        (Value::Text(_), Value::Number(_)) => std::cmp::Ordering::Greater,
    });
    labels
}

/// More different texts than this are more likely comments than groups.
const GROUPS: usize = 50;

/// The scale that a variable with these values most likely has.
pub(crate) fn likely_scale(column: &Column) -> Scale {
    if let Column::Text(codes, words) = column {
        let few = words.len() <= GROUPS && (words.len() <= 12 || words.len() * 5 <= codes.len());
        return if few && !words.is_empty() { Scale::Categorical } else { Scale::Text };
    }
    let mut seen: Vec<f64> = Vec::new();
    let mut part = [0.0; 1024];
    for from in (0..column.len()).step_by(part.len()) {
        let part = &mut part[..column.len().min(from + 1024) - from];
        column.copy(from, part);
        for &v in part.iter() {
            if !v.is_nan() && !seen.contains(&v) {
                seen.push(v);
                if seen.len() > 2 {
                    return Scale::Metric;
                }
            }
        }
    }
    if seen.len() == 2 { Scale::Binary } else { Scale::Metric }
}

/// Makes names that can be told apart: without spaces around them, none empty
/// and no two the same. Says what had to be changed.
pub(crate) fn tidy_names(names: &mut Vec<String>, wanted: usize) -> Vec<String> {
    let mut notes = Vec::new();
    names.resize(wanted.max(names.len()), String::new());
    let mut taken: HashSet<String> = names.iter().map(|n| tidy(n)).collect();
    let mut seen = HashSet::new();
    let (mut nameless, mut twice) = (Vec::new(), Vec::new());
    for (i, name) in names.iter_mut().enumerate() {
        let mut new = tidy(name);
        let empty = new.is_empty();
        if empty {
            new = format!("V{}", i + 1);
        }
        if seen.contains(&new) || (empty && taken.contains(&new)) {
            if !empty {
                twice.push(new.clone());
            }
            let mut n = 2;
            while taken.contains(&format!("{new}_{n}")) {
                n += 1;
            }
            new = format!("{new}_{n}");
        }
        if empty {
            nameless.push(new.clone());
        }
        taken.insert(new.clone());
        seen.insert(new.clone());
        *name = new;
    }
    if !nameless.is_empty() && nameless.len() < names.len() {
        notes.push(match nameless.as_slice() {
            [one] => format!("One column had no name and is called {one}."),
            many => format!("{} columns had no name and are called {}.", many.len(), listed(many)),
        });
    }
    if !twice.is_empty() {
        twice.sort();
        twice.dedup();
        notes.push(format!("More than one column was called {}. The later ones got a number after their name.", listed(&twice)));
    }
    notes
}

/// A name on one line, without spaces around it.
pub fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// All names in a sentence: "a, b and c".
pub(crate) fn all_listed(names: &[&str]) -> String {
    match names {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => names.concat(),
    }
}

/// A few names in a sentence: "a, b and 3 more".
pub fn listed<S: AsRef<str>>(names: &[S]) -> String {
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).into(),
        [all @ .., last] if names.len() <= 4 => format!("{} and {last}", all.join(", ")),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c} and {} more", rest.len()),
        _ => names.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_can_be_told_apart() {
        let mut names: Vec<String> = [" age ", "", "age", "V5", "", "two\nlines", "age"].map(String::from).to_vec();
        let notes = tidy_names(&mut names, 8);
        assert_eq!(names, ["age", "V2", "age_2", "V5", "V5_2", "two lines", "age_3", "V8"]);
        assert_eq!(notes, ["3 columns had no name and are called V2, V5_2 and V8.", "More than one column was called age. The later ones got a number after their name."]);

        let mut names = vec!["a".to_string(), "a_2".into(), "a".into()];
        tidy_names(&mut names, 3);
        assert_eq!(names, ["a", "a_2", "a_3"]);

        let mut none = Vec::new();
        assert!(tidy_names(&mut none, 2).is_empty(), "a file without names needs no note");
        assert_eq!(none, ["V1", "V2"]);
    }

    #[test]
    fn scales_are_guessed() {
        let numbers = |values: &[f64]| likely_scale(&Column::from_numbers(values));
        assert_eq!(numbers(&[1.0, 2.0, f64::NAN, 1.0]), Scale::Binary);
        assert_eq!(numbers(&[1.0, 2.0, 3.0]), Scale::Metric);
        assert_eq!(numbers(&[1.0, 1.0]), Scale::Metric);
        assert_eq!(numbers(&[]), Scale::Metric);
        let texts = |n: usize, rows: usize| {
            let words: Vec<String> = (0..rows).map(|i| format!("w{}", i % n)).collect();
            likely_scale(&Column::from_texts(words.iter().map(|w| Some(w.as_str()))).unwrap())
        };
        assert_eq!(texts(4, 20), Scale::Categorical);
        assert_eq!(texts(40, 1000), Scale::Categorical);
        assert_eq!(texts(40, 50), Scale::Text);
        assert_eq!(texts(900, 1000), Scale::Text);
    }

    #[test]
    fn values_are_read_as_typed() {
        assert_eq!(Value::typed(" -99 "), Value::Number(-99.0));
        assert_eq!(Value::typed("n/a"), Value::Text("n/a".into()));
        assert_eq!(serde_json::to_string(&[Value::Number(-99.0), Value::Text("x".into())]).unwrap(), r#"[-99.0,"x"]"#);
        assert_eq!(listed(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
    }
}
