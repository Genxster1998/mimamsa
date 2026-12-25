//! Conditions that choose rows, for filters and for groups.

use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::column::{Column, NO_WORD};
use crate::data::{Answers, Data, Rows};
use crate::progress::Progress;
use crate::variable::{Value, Variable};

/// How a variable is compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Test {
    /// One of the values.
    #[default]
    Is,
    /// None of the values.
    IsNot,
    LessThan,
    AtMost,
    MoreThan,
    AtLeast,
    /// From the first value to the second, with both of them.
    Between,
    /// The text has one of the values in it, in small or capital letters.
    Contains,
    /// There is no answer. Takes no values.
    IsMissing,
    /// There is an answer. Takes no values.
    IsNotMissing,
}

impl Test {
    pub const ALL: [Self; 10] = [Self::Is, Self::IsNot, Self::LessThan, Self::AtMost, Self::MoreThan, Self::AtLeast, Self::Between, Self::Contains, Self::IsMissing, Self::IsNotMissing];

    pub fn name(self) -> &'static str {
        match self {
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::LessThan => "is less than",
            Self::AtMost => "is at most",
            Self::MoreThan => "is more than",
            Self::AtLeast => "is at least",
            Self::Between => "is between",
            Self::Contains => "contains",
            Self::IsMissing => "is missing",
            Self::IsNotMissing => "is not missing",
        }
    }

    /// How many values it needs: at least, and at most.
    pub fn values(self) -> (usize, usize) {
        match self {
            Self::Is | Self::IsNot | Self::Contains => (1, usize::MAX),
            Self::LessThan | Self::AtMost | Self::MoreThan | Self::AtLeast => (1, 1),
            Self::Between => (2, 2),
            Self::IsMissing | Self::IsNotMissing => (0, 0),
        }
    }

    /// Whether it makes sense for text, or for numbers.
    pub fn suits(self, text: bool) -> bool {
        match self {
            Self::Is | Self::IsNot | Self::IsMissing | Self::IsNotMissing => true,
            Self::Contains => text,
            _ => !text,
        }
    }
}

/// Chooses rows by one variable. Rows without an answer are only chosen by `is_missing`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Condition {
    /// The variable's name.
    pub variable: String,
    /// How it is compared with the values.
    #[serde(default)]
    pub test: Test,
    /// What it is compared with. A label, such as "Never", can stand for its value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
}

/// Rows with something in common, such as all customers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Group {
    pub name: String,
    /// All of these have to hold.
    pub conditions: Vec<Condition>,
}

impl Condition {
    /// In words, such as "age is at least 18".
    pub fn in_words(&self, variable: Option<&Variable>) -> String {
        // "6 or Strongly agree" would be a riddle, so it is all labels or none.
        let labels: Option<Vec<String>> = self.values.iter().map(|v| variable.and_then(|x| x.label_of(v)).map(String::from)).collect();
        let values = labels.unwrap_or_else(|| self.values.iter().map(Value::to_string).collect());
        let values = match (self.test, values.as_slice()) {
            (_, []) => return format!("{} {}", self.variable, self.test.name()),
            (_, [one]) => one.clone(),
            (Test::Between, [low, high, ..]) => format!("{low} and {high}"),
            (_, [all @ .., last]) => format!("{} or {last}", all.join(", ")),
        };
        format!("{} {} {values}", self.variable, self.test.name())
    }
}

/// A condition made ready to be tried on many rows.
enum Ready<'a> {
    /// For each different text, whether it fits.
    Words(Answers<'a>, Vec<bool>),
    Missing(Answers<'a>, bool),
    /// One of these numbers, or none of them.
    Numbers(Answers<'a>, Vec<f64>, bool),
    /// From the first to the second. The flags leave those two out.
    Range(Answers<'a>, [f64; 2], [bool; 2]),
}

impl<'a> Ready<'a> {
    fn new(data: &'a Data, condition: &Condition) -> Result<Self, String> {
        let at = data.find(&condition.variable)?;
        let (variable, answers) = (&data.variables[at], data.answers(at));
        let (name, test) = (&condition.variable, condition.test);
        let (least, most) = test.values();
        if condition.values.len() < least || condition.values.len() > most {
            let needs = match (least, most) {
                (0, _) => "no value".into(),
                (1, 1) => "one value".into(),
                (1, _) => "at least one value".into(),
                (n, _) => format!("{n} values"),
            };
            return Err(format!("“{name} {}” needs {needs}.", test.name()));
        }
        if let Test::IsMissing | Test::IsNotMissing = test {
            return Ok(Self::Missing(answers, test == Test::IsMissing));
        }
        if let Column::Text(_, words) = answers.column {
            if !test.suits(true) {
                return Err(format!("{name} holds text, which can't be compared as numbers. Use “is” or “contains”."));
            }
            let values: Vec<String> = condition.values.iter().map(|v| variable.value_of(v).exact()).collect();
            let small: Vec<String> = values.iter().map(|v| v.to_lowercase()).collect();
            let fits = |word: &str| match test {
                Test::Contains => {
                    let word = word.to_lowercase();
                    small.iter().any(|v| word.contains(v))
                }
                Test::IsNot => !values.iter().any(|v| v == word),
                _ => values.iter().any(|v| v == word),
            };
            return Ok(Self::Words(answers, words.iter().map(|w| w.is_some_and(fits)).collect()));
        }
        if !test.suits(false) {
            return Err(format!("{name} holds numbers. Only text can contain something."));
        }
        let values = condition.values.iter().map(|v| match variable.value_of(v) {
            Value::Number(n) if !n.is_nan() => Ok(n),
            Value::Number(_) => Err(format!("{name} can't be compared with this value.")),
            Value::Text(t) => Err(format!("{name} holds numbers and has no label “{t}”.")),
        });
        let values = values.collect::<Result<Vec<f64>, String>>()?;
        let (low, high) = (f64::NEG_INFINITY, f64::INFINITY);
        Ok(match (test, values.as_slice()) {
            (Test::LessThan, [v, ..]) => Self::Range(answers, [low, *v], [false, true]),
            (Test::AtMost, [v, ..]) => Self::Range(answers, [low, *v], [false; 2]),
            (Test::MoreThan, [v, ..]) => Self::Range(answers, [*v, high], [true, false]),
            (Test::AtLeast, [v, ..]) => Self::Range(answers, [*v, high], [false; 2]),
            (Test::Between, [a, b, ..]) => Self::Range(answers, [a.min(*b), a.max(*b)], [false; 2]),
            _ => Self::Numbers(answers, values, test == Test::Is),
        })
    }

    /// Clears the marks of the rows from `from` on that don't fit.
    fn narrow(&self, from: usize, fit: &mut [bool], numbers: &mut [f64]) {
        let numbers = &mut numbers[..fit.len()];
        match self {
            Self::Words(answers, fits) => {
                for (row, fit) in (from..).zip(fit) {
                    let word = answers.word(row);
                    *fit &= word != NO_WORD && fits[word as usize];
                }
            }
            Self::Missing(answers, wanted) => {
                for (row, fit) in (from..).zip(fit) {
                    *fit &= answers.is_missing(row) == *wanted;
                }
            }
            Self::Numbers(answers, values, wanted) => {
                answers.copy(from, numbers);
                for (v, fit) in numbers.iter().zip(fit) {
                    *fit &= !v.is_nan() && values.contains(v) == *wanted;
                }
            }
            Self::Range(answers, [low, high], [without_low, without_high]) => {
                answers.copy(from, numbers);
                for (v, fit) in numbers.iter().zip(fit) {
                    // Nothing is above or below NaN, so rows without an answer never fit.
                    *fit &= if *without_low { v > low } else { v >= low } & if *without_high { v < high } else { v <= high };
                }
            }
        }
    }
}

/// How many rows are looked at in one go.
const PART: usize = 1 << 14;

/// The rows for which all conditions hold, as they came.
pub fn matching(data: &Data, conditions: &[Condition], progress: &Progress) -> Result<Rows, String> {
    let ready = conditions.iter().map(|c| Ready::new(data, c)).collect::<Result<Vec<_>, _>>()?;
    if ready.is_empty() {
        return Ok(Rows::All(data.rows));
    }
    let parts: Vec<Vec<u32>> = (0..data.rows.div_ceil(PART))
        .into_par_iter()
        .map_init(
            || (vec![true; PART], vec![0.0; PART]),
            |(fit, numbers), part| {
                let from = part * PART;
                let fit = &mut fit[..(data.rows - from).min(PART)];
                fit.fill(true);
                if !progress.stopped() {
                    ready.iter().for_each(|r| r.narrow(from, fit, numbers));
                }
                (from as u32..).zip(fit).filter(|(_, fit)| **fit).map(|(row, _)| row).collect()
            },
        )
        .collect();
    progress.check()?;
    let found: usize = parts.iter().map(Vec::len).sum();
    if found == data.rows {
        return Ok(Rows::All(found));
    }
    Ok(Rows::These(std::sync::Arc::new(parts.concat())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{data, numbers, texts};
    use crate::variable::ValueLabel;

    fn chosen(data: &Data, conditions: &[Condition]) -> Result<Vec<usize>, String> {
        let rows = matching(data, conditions, &Progress::default())?;
        Ok((0..rows.len()).map(|p| rows.at(p)).collect())
    }

    fn condition(variable: &str, test: Test, values: &[&str]) -> Condition {
        Condition { variable: variable.into(), test, values: values.iter().map(|v| Value::typed(v)).collect() }
    }

    #[test]
    fn rows_are_chosen() {
        let mut data = data(vec![numbers("n", &[1.0, 2.0, 3.0, f64::NAN, -99.0, 2.5]), texts("t", &["Rome", "New York", "", "Romeo", "york", "none"])]);
        data.variables[0].missing = vec![Value::Number(-99.0)];
        data.variables[0].labels = vec![ValueLabel { value: Value::Number(1.0), label: "Never".into() }];
        data.variables[1].missing = vec![Value::Text("none".into())];
        for (variable, test, values, expected) in [
            ("n", Test::Is, &["2", "3"][..], &[1, 2][..]),
            ("n", Test::Is, &["Never"], &[0]),
            ("n", Test::IsNot, &["2"], &[0, 2, 5]),
            ("n", Test::LessThan, &["2"], &[0]),
            ("n", Test::AtMost, &["2"], &[0, 1]),
            ("n", Test::MoreThan, &["2"], &[2, 5]),
            ("n", Test::AtLeast, &["2"], &[1, 2, 5]),
            ("n", Test::Between, &["2.6", "2"], &[1, 5]),
            ("n", Test::IsMissing, &[], &[3, 4]),
            ("n", Test::IsNotMissing, &[], &[0, 1, 2, 5]),
            ("t", Test::Is, &["Rome"], &[0]),
            ("t", Test::IsNot, &["Rome", "york"], &[1, 3]),
            ("t", Test::Contains, &["YORK"], &[1, 4]),
            ("t", Test::IsMissing, &[], &[2, 5]),
        ] {
            assert_eq!(chosen(&data, &[condition(variable, test, values)]).unwrap(), expected, "{variable} {test:?} {values:?}");
        }
        assert_eq!(chosen(&data, &[condition("n", Test::AtLeast, &["2"]), condition("t", Test::Contains, &["york"])]).unwrap(), [1]);
        assert!(matches!(matching(&data, &[], &Progress::default()), Ok(Rows::All(6))));
        for (variable, test, values, about) in [
            ("x", Test::Is, &["1"][..], "no variable `x`"),
            ("n", Test::Contains, &["1"], "holds numbers"),
            ("n", Test::Is, &["Often"], "no label “Often”"),
            ("t", Test::MoreThan, &["1"], "holds text"),
            ("n", Test::Between, &["1"], "needs 2 values"),
            ("n", Test::LessThan, &[], "needs one value"),
        ] {
            let problem = chosen(&data, &[condition(variable, test, values)]).unwrap_err();
            assert!(problem.contains(about), "{problem}");
        }
        let stopped = Progress::default();
        stopped.stop();
        assert_eq!(matching(&data, &[condition("n", Test::Is, &["1"])], &stopped).unwrap_err(), "It was cancelled.");
    }

    #[test]
    fn many_rows_are_chosen_in_order() {
        let values: Vec<f64> = (0..100_000).map(|i| f64::from(i % 7)).collect();
        let data = data(vec![numbers("n", &values)]);
        let expected: Vec<usize> = (0..100_000).filter(|i| i % 7 == 3).collect();
        assert_eq!(chosen(&data, &[condition("n", Test::Is, &["3"])]).unwrap(), expected);
    }

    #[test]
    fn conditions_read_well() {
        let mut v = Variable::new("visits");
        v.labels = vec![ValueLabel { value: Value::Number(1.0), label: "Never".into() }];
        assert_eq!(condition("visits", Test::Is, &["1"]).in_words(Some(&v)), "visits is Never");
        assert_eq!(condition("visits", Test::Is, &["1", "2", "3"]).in_words(Some(&v)), "visits is 1, 2 or 3", "not all have a label");
        assert_eq!(condition("age", Test::Between, &["18", "30"]).in_words(None), "age is between 18 and 30");
        assert_eq!(condition("age", Test::IsMissing, &[]).in_words(None), "age is missing");
    }
}
