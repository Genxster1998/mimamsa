//! What stands above the answers in a file: the variables' names, and what
//! they ask.

use std::collections::BTreeMap;

use arrow_array::Array as _;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::column::{Column, NO_WORD};
use crate::number::parse;

/// What stands between the cells of a text file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Separator {
    Comma,
    Semicolon,
    Tab,
    /// Any number of spaces.
    Spaces,
    /// The character `|`.
    Pipe,
}

impl Separator {
    pub const ALL: [Self; 5] = [Self::Comma, Self::Semicolon, Self::Tab, Self::Spaces, Self::Pipe];

    pub(crate) fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab | Self::Spaces => b'\t',
            Self::Pipe => b'|',
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Comma => "Comma",
            Self::Semicolon => "Semicolon",
            Self::Tab => "Tab",
            Self::Spaces => "Spaces",
            Self::Pipe => "Vertical bar",
        }
    }
}

/// What stands before the decimals of a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Decimal {
    Point,
    Comma,
}

impl Decimal {
    pub(crate) fn byte(self) -> u8 {
        match self {
            Self::Point => b'.',
            Self::Comma => b',',
        }
    }
}

/// How a file is to be read. All that is left out is found out by looking.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// Which sheet of an Excel file. The first one with something in it, if left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// What stands between the cells of a text file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<Separator>,
    /// What stands before the decimals of a number in a text file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal: Option<Decimal>,
    /// How a text file's letters are written, such as `UTF-8` or `Windows-1252`. Only needed if letters look wrong.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// The row with the variables' names, counted from 1. 0 if the file has no names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names_row: Option<usize>,
    /// The first row with answers, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_row: Option<usize>,
    /// Words that stand for an answer that is missing, in place of the usual ones, such as NA. Upper and lower case count the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_words: Option<Vec<String>>,
}

/// Words that programs write where there is no answer: R, Excel, SPSS, Stata and Python.
const USUAL: [&str; 7] = ["NA", "N/A", "#N/A", "NaN", "NULL", "#NULL!", "."];

#[derive(Clone, Debug)]
pub(crate) struct MissingWords {
    words: Vec<String>,
    longest: usize,
}

impl MissingWords {
    pub fn new(words: Option<&[String]>) -> Self {
        let words: Vec<String> = match words {
            Some(words) => words.iter().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect(),
            None => USUAL.map(String::from).to_vec(),
        };
        Self { longest: words.iter().map(String::len).max().unwrap_or(0), words }
    }

    /// Whether a cell stands for a missing answer, as an empty one does.
    pub fn holds(&self, cell: &[u8]) -> bool {
        cell.is_empty() || (cell.len() <= self.longest && self.words.iter().any(|w| w.as_bytes().eq_ignore_ascii_case(cell)))
    }

    pub fn list(&self) -> Vec<String> {
        self.words.clone()
    }

    /// Takes these words out of a column of text.
    pub fn clear(&self, column: Column) -> Result<Column, String> {
        let Column::Text(codes, words) = &column else { return Ok(column) };
        let gone: Vec<bool> = (0..words.len()).map(|n| self.holds(words.value(n).as_bytes())).collect();
        if !gone.contains(&true) {
            return Ok(column);
        }
        Column::from_texts(codes.iter().map(|&c| if c == NO_WORD || gone[c as usize] { None } else { Some(words.value(c as usize)) }))
    }
}

/// The rows above the answers.
#[derive(Clone, Debug, Default)]
pub(crate) struct Header {
    /// One for each column, as it stands in the file. Empty where there is none.
    pub names: Vec<String>,
    /// What each column asks. None at all, or one for each column.
    pub labels: Vec<String>,
    /// Counted from 1. 0 if there are no names.
    pub names_row: usize,
    pub data_row: usize,
}

/// The most usual number of cells in a row, and how many rows have it.
pub(crate) fn usual(rows: &[Vec<String>]) -> (usize, usize) {
    let mut counts = BTreeMap::new();
    for row in rows.iter().filter(|r| !r.is_empty()) {
        *counts.entry(row.len()).or_insert(0usize) += 1;
    }
    counts.into_iter().map(|(cells, rows)| (rows, cells)).max().map_or((0, 0), |(rows, cells)| (cells, rows))
}

impl Header {
    /// Finds the names in the first rows, unless the options say where they are.
    pub fn find(rows: &[Vec<String>], options: &Options, point: u8, missing: &MissingWords) -> Result<Self, String> {
        let filled = |row: &Vec<String>| row.iter().filter(|c| !c.is_empty()).count();
        let first = rows.iter().position(|r| filled(r) > 0).ok_or("There is nothing in it.")?;
        let names_at = match options.names_row {
            Some(0) => None,
            Some(n) if n > rows.len() => return Err(format!("There is no row {n} to take the names from. The file has {}.", crate::count(rows.len(), "row", "rows"))),
            Some(n) => Some(n - 1),
            None => {
                // A title may stand above the names, in one cell.
                let most = rows.iter().take(50).map(filled).max().unwrap_or(0);
                let row = rows.iter().position(|r| filled(r) * 2 > most).unwrap_or(first);
                [row, first].into_iter().find(|&at| are_names(rows, at, point, missing))
            }
        };
        let surveyed = names_at.filter(|at| rows.get(at + 2).and_then(|r| r.first()).is_some_and(|c| c.starts_with("{\"ImportId\"")));
        let data_row = match (options.data_row, surveyed, names_at) {
            (Some(0), ..) => return Err("Rows are counted from 1, so the answers can't start in row 0.".into()),
            (Some(n), _, Some(at)) if n <= at + 1 => return Err(format!("The answers have to start below the names, which are in row {}.", at + 1)),
            (Some(n), ..) => n,
            // Qualtrics writes the questions under the names, and then its own codes.
            (None, Some(at), _) => at + 4,
            (None, None, Some(at)) => at + 2,
            (None, None, None) => first + 1,
        };
        let answers = rows.get(data_row - 1..).unwrap_or_default();
        let mut names = names_at.map_or_else(Vec::new, |at| rows[at].clone());
        let (width, same) = usual(answers);
        let all = answers.iter().filter(|r| !r.is_empty()).count();
        // R leaves out the name of the first column if it holds the rows' names.
        if names_at.is_some() && names.len() + 1 == width && same == all {
            names.insert(0, "row".into());
        }
        if names_at.is_none() || same * 2 > all {
            names.resize(names.len().max(width), String::new());
        }
        let mut labels = surveyed.map_or_else(Vec::new, |at| rows[at + 1].clone());
        if !labels.is_empty() {
            labels.resize(names.len(), String::new());
        }
        Ok(Self { names, labels, names_row: names_at.map_or(0, |at| at + 1), data_row })
    }
}

/// Whether a row holds names: words above columns of numbers, or no number at all.
fn are_names(rows: &[Vec<String>], at: usize, point: u8, missing: &MissingWords) -> bool {
    let number = |c: &String| parse(c.as_bytes(), point).is_some();
    let (mut words, mut numbers) = (0, 0);
    for (c, cell) in rows[at].iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
        let mut below = rows[at + 1..].iter().take(100).filter_map(|r| r.get(c)).filter(|v| !missing.holds(v.as_bytes())).peekable();
        if number(cell) {
            numbers += 1;
        } else if below.peek().is_some() && below.all(number) {
            words += 1;
        }
    }
    words > 0 || numbers == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(rows: &[&[&str]], options: &Options) -> Header {
        let rows: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect();
        Header::find(&rows, options, b'.', &MissingWords::new(None)).unwrap()
    }

    #[test]
    fn names_are_found() {
        let at = |rows: &[&[&str]]| {
            let h = find(rows, &Options::default());
            (h.names_row, h.data_row)
        };
        assert_eq!(at(&[&["a", "b"], &["1", "2"]]), (1, 2));
        assert_eq!(at(&[&["1", "2"], &["3", "4"]]), (0, 1), "numbers above numbers are answers");
        assert_eq!(at(&[&["id", "2019", "2020"], &["1", "2", "3"]]), (1, 2), "years can be names");
        assert_eq!(at(&[&["name", "town"], &["Ann", "Rome"]]), (1, 2));
        assert_eq!(at(&[&[], &["a", "b"], &["1", "NA"]]), (2, 3));
        assert_eq!(at(&[&["Survey 2024", "", ""], &[], &["a", "b", "c"], &["1", "2", "3"]]), (3, 4), "a title stands above the names");
        assert_eq!(at(&[&["1", "", ""], &["1", "2", "3"], &["1", "2", "3"]]), (0, 1), "a row with gaps isn't a title");
    }

    #[test]
    fn questions_under_the_names_become_labels() {
        let h = find(&[&["Q1", "Q2"], &["How old are you?", "Why?"], &["{\"ImportId\":\"QID1\"}", "{\"ImportId\":\"QID2\"}"], &["31", "Because"]], &Options::default());
        assert_eq!((h.names_row, h.data_row), (1, 4));
        assert_eq!((h.names, h.labels), (vec!["Q1".into(), "Q2".into()], vec!["How old are you?".to_string(), "Why?".into()]));
    }

    #[test]
    fn rows_can_be_told() {
        let rows: &[&[&str]] = &[&["x", "y"], &["long x", "long y"], &["1", "2"]];
        let h = find(rows, &Options { names_row: Some(2), ..Options::default() });
        assert_eq!((h.names, h.data_row), (vec!["long x".to_string(), "long y".into()], 3));
        let h = find(rows, &Options { names_row: Some(1), data_row: Some(3), ..Options::default() });
        assert_eq!((h.names, h.data_row), (vec!["x".to_string(), "y".into()], 3));
        let h = find(rows, &Options { names_row: Some(0), ..Options::default() });
        assert_eq!((h.names, h.data_row), (vec![String::new(); 2], 1));
        let rows: Vec<Vec<String>> = vec![vec!["x".into()], vec!["1".into()]];
        for (names, data, about) in [(2, 1, "below"), (9, 10, "no row 9"), (1, 0, "row 0")] {
            let problem = Header::find(&rows, &Options { names_row: Some(names), data_row: Some(data), ..Options::default() }, b'.', &MissingWords::new(None)).unwrap_err();
            assert!(problem.contains(about), "{problem}");
        }
    }

    #[test]
    fn a_missing_name_for_the_rows_is_filled_in() {
        let h = find(&[&["a", "b"], &["1", "5", "6"], &["2", "7", "8"]], &Options::default());
        assert_eq!(h.names, ["row", "a", "b"]);
        let h = find(&[&["a", "b"], &["1", "5"], &["2", "7", "8"]], &Options::default());
        assert_eq!(h.names, ["a", "b"], "only if every row has one more");
    }

    #[test]
    fn words_for_missing_answers() {
        let usual = MissingWords::new(None);
        for word in ["", "NA", "na", "#NULL!", ".", "nan"] {
            assert!(usual.holds(word.as_bytes()), "{word}");
        }
        assert!(!usual.holds(b"Nancy") && !usual.holds(b"0") && !usual.holds(b"-"));
        let mine = MissingWords::new(Some(&["refused".into(), " ".into()]));
        assert!(mine.holds(b"Refused") && mine.holds(b"") && !mine.holds(b"NA"));
        let column = mine.clear(Column::from_texts([Some("a"), Some("refused"), None, Some("b")]).unwrap()).unwrap();
        assert_eq!((column.nothing(), column.text(3)), (2, Some("b")));
    }
}
