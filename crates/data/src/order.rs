//! Sorts rows.

use std::sync::Arc;

use arrow_array::{Array as _, StringArray};
use rayon::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::column::{Column, NO_WORD};
use crate::data::{Data, Rows};
use crate::progress::Progress;

/// A variable to sort by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SortBy {
    /// The variable's name.
    pub variable: String,
    /// The highest first, or Z before A. Rows without an answer come last either way.
    #[serde(default)]
    pub descending: bool,
}

/// Comes after everything else.
const LAST: u64 = u64::MAX;

/// Whole numbers in the same order as these numbers.
fn rank(value: f64) -> u64 {
    if value.is_nan() {
        return LAST;
    }
    // Adding 0 makes -0 and 0 the same.
    let bits = (value + 0.0).to_bits();
    if bits >> 63 == 1 { !bits } else { bits | 1 << 63 }
}

/// Sorts the rows by the first variable, those that are equal by the second,
/// and so on. What is equal in all of them keeps its order.
pub fn sorted(data: &Data, rows: &Rows, by: &[SortBy], progress: &Progress) -> Result<Rows, String> {
    let keys = by.iter().map(|key| data.find(&key.variable).map(|at| (at, key.descending))).collect::<Result<Vec<_>, _>>()?;
    let mut rows = rows.clone();
    progress.begin(keys.len() as u64);
    for (at, descending) in keys.into_iter().rev() {
        progress.check()?;
        let answers = data.answers(at);
        let places: Vec<u64> = if let Column::Text(_, words) = answers.column { alphabetical(words) } else { Vec::new() };
        let key = |row: usize| {
            let rank = if let Column::Text(..) = answers.column {
                let word = answers.word(row);
                if word == NO_WORD { LAST } else { places[word as usize] }
            } else {
                rank(answers.number(row))
            };
            if descending && rank != LAST { LAST - 1 - rank } else { rank }
        };
        // The place among the others keeps equal rows in their order.
        let mut order: Vec<(u64, u32)> = (0..rows.len() as u32).into_par_iter().map(|place| (key(rows.at(place as usize)), place)).collect();
        progress.check()?;
        order.par_sort_unstable();
        rows = Rows::These(Arc::new(order.par_iter().map(|&(_, place)| rows.at(place as usize) as u32).collect()));
        progress.add(1);
    }
    Ok(rows)
}

/// For each text its place in the alphabet, whether its letters are small or capital.
fn alphabetical(words: &StringArray) -> Vec<u64> {
    let small: Vec<String> = (0..words.len()).into_par_iter().map(|n| words.value(n).to_lowercase()).collect();
    let mut order: Vec<u32> = (0..words.len() as u32).collect();
    order.par_sort_unstable_by(|&a, &b| (&small[a as usize], words.value(a as usize)).cmp(&(&small[b as usize], words.value(b as usize))));
    let mut places = vec![0; words.len()];
    for (place, word) in (0..).zip(order) {
        places[word as usize] = place;
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{data, numbers, texts};
    use crate::variable::Value;

    fn order(data: &Data, rows: &Rows, by: &[(&str, bool)]) -> Vec<usize> {
        let by: Vec<SortBy> = by.iter().map(|(v, descending)| SortBy { variable: v.to_string(), descending: *descending }).collect();
        let rows = sorted(data, rows, &by, &Progress::default()).unwrap();
        (0..rows.len()).map(|p| rows.at(p)).collect()
    }

    #[test]
    fn rows_are_sorted() {
        let mut data = data(vec![numbers("n", &[2.0, -1.5, f64::NAN, 0.0, -0.0, -99.0, 2.0]), texts("t", &["b", "", "B", "a", "ä", "Zug", "c"])]);
        data.variables[0].missing = vec![Value::Number(-99.0)];
        let all = Rows::All(7);
        assert_eq!(order(&data, &all, &[("n", false)]), [1, 3, 4, 0, 6, 2, 5]);
        assert_eq!(order(&data, &all, &[("n", true)]), [0, 6, 3, 4, 1, 2, 5]);
        assert_eq!(order(&data, &all, &[("t", false)]), [3, 2, 0, 6, 5, 4, 1]);
        assert_eq!(order(&data, &all, &[("t", true)]), [4, 5, 6, 0, 2, 3, 1]);
        assert_eq!(order(&data, &all, &[("n", true), ("t", true)]), [6, 0, 4, 3, 1, 5, 2]);
        assert_eq!(order(&data, &Rows::These(Arc::new(vec![6, 0, 2])), &[("n", false)]), [6, 0, 2]);
        assert_eq!(order(&data, &all, &[]), [0, 1, 2, 3, 4, 5, 6]);
        assert!(sorted(&data, &all, &[SortBy { variable: "x".into(), descending: false }], &Progress::default()).is_err());
    }
}
