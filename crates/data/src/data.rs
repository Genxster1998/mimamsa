//! Answers together with what is known about them.

use std::sync::Arc;

use crate::column::{Column, NO_WORD};
use crate::variable::{Value, Variable, listed};

/// Rows of answers with their variables. Copies are cheap: they share the values.
#[derive(Clone, Debug, Default)]
pub struct Data {
    pub rows: usize,
    pub variables: Vec<Variable>,
    /// The values of each variable, in the same order.
    pub columns: Vec<Column>,
}

impl Data {
    /// The place of a variable among the others.
    pub fn find(&self, name: &str) -> Result<usize, String> {
        self.variables.iter().position(|v| v.name == name).ok_or_else(|| {
            let close: Vec<&str> = self.variables.iter().map(|v| v.name.as_str()).filter(|n| n.eq_ignore_ascii_case(name.trim())).collect();
            if close.is_empty() { format!("There is no variable `{name}`.") } else { format!("There is no variable `{name}`. Did you mean `{}`?", close[0]) }
        })
    }

    /// The places of several variables, without repeats. All of them if none is named.
    pub fn find_all(&self, names: &[String]) -> Result<Vec<usize>, String> {
        if names.is_empty() {
            return Ok((0..self.variables.len()).collect());
        }
        let mut found = Vec::with_capacity(names.len());
        for name in names {
            let at = self.find(name)?;
            if !found.contains(&at) {
                found.push(at);
            }
        }
        Ok(found)
    }

    /// The same, but an error if one of them holds text.
    pub fn find_numbers(&self, names: &[String]) -> Result<Vec<usize>, String> {
        let found = self.find_all(names)?;
        if names.is_empty() {
            return Ok(found.into_iter().filter(|&v| !self.columns[v].is_text()).collect());
        }
        let text: Vec<&str> = found.iter().filter(|&&v| self.columns[v].is_text()).map(|&v| self.variables[v].name.as_str()).collect();
        if text.is_empty() { Ok(found) } else { Err(format!("{} text, not numbers.", if text.len() == 1 { format!("{} holds", text[0]) } else { format!("{} hold", listed(&text)) })) }
    }

    /// A variable's answers as every analysis sees them.
    pub fn answers(&self, variable: usize) -> Answers<'_> {
        Answers::new(&self.variables[variable], &self.columns[variable])
    }
}

/// A variable's values without those that stand for a missing answer.
#[derive(Clone)]
pub struct Answers<'a> {
    pub column: &'a Column,
    /// Numbers that stand for a missing answer.
    codes: Vec<f64>,
    range: Option<[f64; 2]>,
    /// For each different text, whether it stands for one. Empty if none does.
    words: Vec<bool>,
}

impl<'a> Answers<'a> {
    pub fn new(variable: &Variable, column: &'a Column) -> Self {
        let codes = variable.missing.iter().filter_map(|v| if let Value::Number(n) = v { Some(*n) } else { None }).collect();
        let mut words = Vec::new();
        if let Column::Text(_, all) = column
            && !variable.missing.is_empty()
        {
            let missing: Vec<String> = variable.missing.iter().map(Value::exact).collect();
            words = all.iter().map(|w| w.is_some_and(|w| missing.iter().any(|m| m == w))).collect();
        }
        Self { column, codes, range: variable.missing_range, words }
    }

    #[inline]
    fn keep(&self, value: f64) -> f64 {
        let gone = self.codes.contains(&value) || self.range.is_some_and(|[low, high]| low <= value && value <= high);
        if gone { f64::NAN } else { value }
    }

    /// The number in a row. NaN if there is none, or text.
    #[inline]
    pub fn number(&self, row: usize) -> f64 {
        self.keep(self.column.number(row))
    }

    /// The number of the text in a row, or -1.
    #[inline]
    pub fn word(&self, row: usize) -> i32 {
        match self.column {
            Column::Text(codes, _) if self.words.is_empty() || codes[row] == NO_WORD || !self.words[codes[row] as usize] => codes[row],
            _ => NO_WORD,
        }
    }

    pub fn is_missing(&self, row: usize) -> bool {
        if self.column.is_text() { self.word(row) == NO_WORD } else { self.number(row).is_nan() }
    }

    /// The answer in a row.
    pub fn value(&self, row: usize) -> Option<Value> {
        match self.column {
            Column::Text(..) => (self.word(row) != NO_WORD).then(|| Value::Text(self.column.text(row).unwrap_or_default().into())),
            _ => Some(self.number(row)).filter(|n| !n.is_nan()).map(Value::Number),
        }
    }

    /// Copies the numbers of the rows from `from` on. NaN where there is none.
    pub fn copy(&self, from: usize, into: &mut [f64]) {
        self.column.copy(from, into);
        self.clear(into);
    }

    /// Copies the numbers of these rows, whatever their order.
    pub fn pick(&self, rows: &[u32], into: &mut [f64]) {
        self.column.pick(rows, into);
        self.clear(into);
    }

    fn clear(&self, values: &mut [f64]) {
        if !self.codes.is_empty() || self.range.is_some() {
            for v in values {
                *v = self.keep(*v);
            }
        }
    }
}

/// Which rows, and in which order.
#[derive(Clone, Debug)]
pub enum Rows {
    /// This many, as they came.
    All(usize),
    These(Arc<Vec<u32>>),
}

impl Default for Rows {
    fn default() -> Self {
        Self::All(0)
    }
}

impl Rows {
    pub fn len(&self) -> usize {
        match self {
            Self::All(rows) => *rows,
            Self::These(rows) => rows.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Which row comes at this place.
    #[inline]
    pub fn at(&self, place: usize) -> usize {
        match self {
            Self::All(_) => place,
            Self::These(rows) => rows[place] as usize,
        }
    }

    /// Copies a variable's numbers for the places from `from` on.
    pub fn copy(&self, answers: &Answers, from: usize, into: &mut [f64]) {
        match self {
            Self::All(_) => answers.copy(from, into),
            Self::These(rows) => answers.pick(&rows[from..from + into.len()], into),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Data from columns of numbers (NaN for nothing) and texts ("" for nothing).
    pub fn numbers(name: &str, values: &[f64]) -> (Variable, Column) {
        (Variable::new(name), Column::from_numbers(values))
    }

    pub fn texts(name: &str, values: &[&str]) -> (Variable, Column) {
        (Variable::new(name), Column::from_texts(values.iter().map(|t| Some(*t).filter(|t| !t.is_empty()))).unwrap())
    }

    pub fn data(columns: Vec<(Variable, Column)>) -> Data {
        let rows = columns.first().map_or(0, |(_, c)| c.len());
        let (variables, columns): (Vec<Variable>, Vec<Column>) = columns.into_iter().unzip();
        Data { rows, variables, columns }
    }

    #[test]
    fn answers_leave_out_what_stands_for_missing() {
        let mut data = data(vec![numbers("a", &[1.0, -99.0, f64::NAN, 95.0, 5.0]), texts("b", &["x", "no answer", "", "y", "7"])]);
        data.variables[0].missing = vec![Value::Number(-99.0)];
        data.variables[0].missing_range = Some([90.0, 99.0]);
        data.variables[1].missing = vec![Value::Text("no answer".into()), Value::Number(7.0)];
        let a = data.answers(0);
        assert_eq!((0..5).map(|r| a.value(r)).collect::<Vec<_>>(), [Some(Value::Number(1.0)), None, None, None, Some(Value::Number(5.0))]);
        let mut copied = [0.0; 4];
        a.copy(1, &mut copied);
        assert_eq!(copied.map(|v| v.is_nan()), [true, true, true, false]);
        let mut picked = [0.0; 3];
        Rows::These(Arc::new(vec![4, 1, 0])).copy(&a, 0, &mut picked);
        assert!(picked[0] == 5.0 && picked[1].is_nan() && picked[2] == 1.0);
        let b = data.answers(1);
        assert_eq!((0..5).map(|r| b.is_missing(r)).collect::<Vec<_>>(), [false, true, true, false, true]);
        assert!(data.columns[0].number(1) == -99.0, "the values themselves stay");
    }

    #[test]
    fn variables_are_found_by_name() {
        let data = data(vec![numbers("Age", &[1.0]), texts("town", &["x"]), numbers("q", &[1.0])]);
        assert_eq!(data.find("q"), Ok(2));
        assert_eq!(data.find("age").unwrap_err(), "There is no variable `age`. Did you mean `Age`?");
        assert_eq!(data.find_all(&["q".into(), "Age".into(), "q".into()]), Ok(vec![2, 0]));
        assert_eq!((data.find_all(&[]), data.find_numbers(&[])), (Ok(vec![0, 1, 2]), Ok(vec![0, 2])));
        assert_eq!(data.find_numbers(&["town".into()]).unwrap_err(), "town holds text, not numbers.");
    }
}
