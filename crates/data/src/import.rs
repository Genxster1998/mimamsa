//! Opens a data file of any kind.

use std::io::Read as _;
use std::path::Path;

use arrow_array::Array as _;
use schemars::JsonSchema;
use serde::Serialize;

use crate::build::Builder;
use crate::column::Column;
use crate::data::Data;
use crate::excel::Book;
use crate::header::{Header, MissingWords, Options};
use crate::matrix::{self, Matrix};
use crate::progress::Progress;
use crate::text::TextFile;
use crate::variable::{Scale, Value, ValueLabel, Variable, likely_scale, listed, tidy, tidy_names};

/// The kinds of file that can be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// CSV, tab-separated and other text files.
    Text,
    Excel,
    Spss,
    Stata,
}

/// The endings of the files that can be opened.
pub const ENDINGS: [&str; 13] = ["csv", "txt", "tsv", "tab", "dat", "xlsx", "xlsm", "xlsb", "xls", "ods", "sav", "zsav", "dta"];

impl Kind {
    /// Goes by what is in the file, as its name may say something else.
    pub fn of(path: &Path) -> Result<Self, String> {
        let mut first = Vec::new();
        std::fs::File::open(path).and_then(|f| f.take(16).read_to_end(&mut first)).map_err(|e| {
            if path.is_dir() {
                format!("{} is a folder. Choose a file in it.", path.display())
            } else if e.kind() == std::io::ErrorKind::NotFound {
                format!("There is no file {}.", path.display())
            } else {
                format!("{} can't be opened: {e}", path.display())
            }
        })?;
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        Ok(match first.as_slice() {
            [b'$', b'F', b'L', b'2' | b'3', ..] => Self::Spss,
            [b'<', b's', b't', b'a', b't', b'a', ..] => Self::Stata,
            // Older Stata files start with their version and the order of bytes.
            [102..=115, 0..=2, 0..=1, ..] if ending == "dta" => Self::Stata,
            // A zip archive, or Microsoft's older kind of file.
            [b'P', b'K', 3, 4, ..] | [0xD0, 0xCF, 0x11, 0xE0, ..] => Self::Excel,
            _ if ["sav", "zsav", "dta", "xlsx", "xls", "xlsb", "xlsm", "ods"].contains(&ending.as_str()) => {
                return Err(format!("{} isn't the kind of file its name says. It may be damaged.", path.display()));
            }
            _ => Self::Text,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Excel => "Excel",
            Self::Spss => "SPSS",
            Self::Stata => "Stata",
        }
    }
}

/// The table in a file, before its columns have names.
pub(crate) struct Read {
    pub rows: usize,
    pub columns: Vec<Column>,
    pub notes: Vec<String>,
}

/// What a file held.
#[derive(Clone, Debug)]
pub enum Contents {
    /// Rows of answers, and what had to be changed or left out.
    Rows(Data, Vec<String>),
    /// A covariance or correlation matrix, and what to know about it.
    Matrix(Matrix, Vec<String>),
}

/// A first look at a file.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Preview {
    pub kind: Kind,
    /// How it was read. Give other options to have it read differently.
    pub options: Options,
    /// The sheets of an Excel file.
    pub sheets: Vec<String>,
    /// About how many rows of answers it has. For a matrix, how many it comes from.
    pub rows: u64,
    /// It holds a covariance or correlation matrix, not answers.
    pub matrix: bool,
    pub variables: Vec<Previewed>,
    /// The first rows as they stand in the file, with the names if there are any.
    pub first_rows: Vec<Vec<String>>,
}

/// A variable as the first rows show it.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Previewed {
    pub name: String,
    pub label: String,
    pub scale: Scale,
    /// Whether it holds text and not numbers.
    pub text: bool,
}

/// How many rows a first look shows.
const SHOWN: usize = 200;

/// Looks at the beginning of a file and says how it would be read.
pub fn preview(path: &Path, options: &Options) -> Result<Preview, String> {
    let kind = Kind::of(path)?;
    let missing = MissingWords::new(options.missing_words.as_deref());
    match kind {
        Kind::Text => {
            if let Some((matrix, _)) = text_matrix(path, options)? {
                return Ok(of_matrix(kind, options.clone(), Vec::new(), &matrix));
            }
            let file = TextFile::open(path, options)?;
            let variables = from_first_rows(&file.rows, &file.header, &missing, file.point())?;
            Ok(Preview { kind, options: file.found, sheets: Vec::new(), rows: file.about, matrix: false, variables, first_rows: file.rows })
        }
        Kind::Excel => {
            let mut book = Book::open(path)?;
            let sheet = book.choose(options.sheet.as_deref())?;
            let mut found = Options { sheet: Some(sheet.clone()), missing_words: Some(missing.list()), ..Options::default() };
            let (first_rows, rows) = book.first_rows(&sheet, SHOWN)?;
            if is_matrix(&first_rows) {
                return Ok(of_matrix(kind, found, book.sheets(), &matrix::read(&book.first_rows(&sheet, usize::MAX)?.0, b'.')?.0));
            }
            let header = Header::find(&first_rows, options, b'.', &missing)?;
            (found.names_row, found.data_row) = (Some(header.names_row), Some(header.data_row));
            let variables = from_first_rows(&first_rows, &header, &missing, b'.')?;
            Ok(Preview { kind, options: found, sheets: book.sheets(), rows: (rows + 1).saturating_sub(header.data_row) as u64, matrix: false, variables, first_rows })
        }
        Kind::Spss | Kind::Stata => {
            let read = if kind == Kind::Spss { crate::spss::read } else { crate::stata::read };
            let (data, _, rows) = read(path, Some(SHOWN), &Progress::default())?;
            let names = data.variables.iter().map(|v| v.name.clone()).collect();
            let shown = |row: usize| data.columns.iter().map(|c| c.text(row).map(String::from).or_else(|| Some(c.number(row)).filter(|n| !n.is_nan()).map(crate::short)).unwrap_or_default()).collect();
            let first_rows = std::iter::once(names).chain((0..data.rows).map(shown)).collect();
            let variables = data.variables.into_iter().zip(&data.columns).map(|(v, c)| Previewed { name: v.name, label: v.label, scale: v.scale, text: c.is_text() }).collect();
            Ok(Preview { kind, options: Options::default(), sheets: Vec::new(), rows, matrix: false, variables, first_rows })
        }
    }
}

/// Reads all of a file.
pub fn read(path: &Path, options: &Options, progress: &Progress) -> Result<Contents, String> {
    let missing = MissingWords::new(options.missing_words.as_deref());
    let (header, read) = match Kind::of(path)? {
        Kind::Text => {
            if let Some((matrix, notes)) = text_matrix(path, options)? {
                return Ok(Contents::Matrix(matrix, notes));
            }
            let file = TextFile::open(path, options)?;
            let read = file.read(progress)?;
            (file.header, read)
        }
        Kind::Excel => {
            let mut book = Book::open(path)?;
            let sheet = book.choose(options.sheet.as_deref())?;
            let (first_rows, rows) = book.first_rows(&sheet, SHOWN)?;
            if is_matrix(&first_rows) {
                let (matrix, notes) = matrix::read(&book.first_rows(&sheet, usize::MAX)?.0, b'.')?;
                return Ok(Contents::Matrix(matrix, notes));
            }
            let header = Header::find(&first_rows, options, b'.', &missing)?;
            let read = book.read(&sheet, &header, &missing, rows, progress)?;
            (header, read)
        }
        Kind::Spss => return crate::spss::read(path, None, progress).map(|(data, notes, _)| Contents::Rows(data, notes)),
        Kind::Stata => return crate::stata::read(path, None, progress).map(|(data, notes, _)| Contents::Rows(data, notes)),
    };
    if read.rows == 0 {
        return Err("There are no answers in it, only what may be names. If its first row holds answers, say that the file has no names.".into());
    }
    arrange(header, read).map(|(data, notes)| Contents::Rows(data, notes))
}

fn is_matrix(rows: &[Vec<String>]) -> bool {
    rows.iter().find(|r| r.iter().any(|c| !c.is_empty())).is_some_and(|first| matrix::is_matrix(first))
}

/// The matrix in a text file, if that is what it holds.
fn text_matrix(path: &Path, options: &Options) -> Result<Option<(Matrix, Vec<String>)>, String> {
    let file = TextFile::open(path, options)?;
    if is_matrix(&file.rows) { matrix::read(&file.every_row()?, file.point()).map(Some) } else { Ok(None) }
}

fn of_matrix(kind: Kind, options: Options, sheets: Vec<String>, matrix: &Matrix) -> Preview {
    let variables = matrix.names.iter().map(|name| Previewed { name: name.clone(), label: String::new(), scale: Scale::Metric, text: false }).collect();
    let row = |(name, values): (&String, &Vec<f64>)| std::iter::once(name.clone()).chain(values.iter().map(|v| crate::short(*v))).collect();
    let first_rows = std::iter::once(std::iter::once(String::new()).chain(matrix.names.iter().cloned()).collect()).chain(matrix.names.iter().zip(&matrix.values).map(row)).collect();
    Preview { kind, options, sheets, rows: matrix.cases, matrix: true, variables, first_rows }
}

/// The variables, as far as the first rows tell.
pub(crate) fn from_first_rows(rows: &[Vec<String>], header: &Header, missing: &MissingWords, point: u8) -> Result<Vec<Previewed>, String> {
    let answers = rows.get(header.data_row - 1..).unwrap_or_default();
    let mut columns = Vec::new();
    for c in 0..header.names.len() {
        let mut column = Builder::default();
        for cell in answers.iter().filter(|r| !r.is_empty()).map(|r| r.get(c).map_or("", String::as_str)) {
            if missing.holds(cell.as_bytes()) { column.nothing() } else { column.cell(cell, point) }
        }
        columns.push(column.finish()?);
    }
    let rows = columns.first().map_or(0, Column::len);
    let (found, _) = arrange(header.clone(), Read { rows, columns, notes: Vec::new() })?;
    Ok(found.variables.into_iter().zip(&found.columns).map(|(v, c)| Previewed { name: v.name, label: v.label, scale: v.scale, text: c.is_text() }).collect())
}

/// Puts names and columns together.
fn arrange(header: Header, read: Read) -> Result<(Data, Vec<String>), String> {
    let Header { mut names, mut labels, .. } = header;
    let Read { rows, mut columns, mut notes } = read;
    labels.resize(names.len(), String::new());
    // Programs often leave empty columns without a name at the end.
    let kept: Vec<bool> = names.iter().zip(&columns).map(|(name, column)| !tidy(name).is_empty() || column.nothing() < column.len()).collect();
    if kept.contains(&true) {
        let mut keep = kept.iter();
        names.retain(|_| keep.next() == Some(&true));
        let mut keep = kept.iter();
        labels.retain(|_| keep.next() == Some(&true));
        let mut keep = kept.iter();
        columns.retain(|_| keep.next() == Some(&true));
    }
    notes.extend(tidy_names(&mut names, columns.len()));
    let mut variables = Vec::with_capacity(names.len());
    let mut mixed = Vec::new();
    for ((name, label), column) in names.into_iter().zip(labels).zip(&mut columns) {
        let mut variable = Variable { name, label: tidy(&label), ..Variable::default() };
        if let Some(numbers) = yes_and_no(column) {
            *column = numbers;
            variable.labels = [(0.0, "False"), (1.0, "True")].map(|(value, label)| ValueLabel { value: Value::Number(value), label: label.into() }).to_vec();
        } else if let Some(words) = strays(column) {
            mixed.push(format!("{} has {}", variable.name, words));
        }
        variable.scale = likely_scale(column);
        variables.push(variable);
    }
    if !mixed.is_empty() {
        let shown = if mixed.len() > 3 { format!("{}; and {} more like this", mixed[..3].join("; "), mixed.len() - 3) } else { mixed.join("; ") };
        notes.push(format!("Some columns are mostly numbers but were read as text, because of a few words: {shown}. If those stand for missing answers, import the file again and add them to the words for missing answers."));
    }
    Ok((Data { rows, variables, columns }, notes))
}

/// A column of TRUE and FALSE, as programs write them, is one of 1 and 0.
fn yes_and_no(column: &Column) -> Option<Column> {
    let Column::Text(codes, words) = column else { return None };
    if words.len() > 4 || words.is_empty() {
        return None;
    }
    let values: Vec<f64> = words
        .iter()
        .map(|w| match w {
            Some(w) if w.eq_ignore_ascii_case("true") => Some(1.0),
            Some(w) if w.eq_ignore_ascii_case("false") => Some(0.0),
            _ => None,
        })
        .collect::<Option<_>>()?;
    Some(Column::from_numbers(&codes.iter().map(|&c| if c < 0 { f64::NAN } else { values[c as usize] }).collect::<Vec<_>>()))
}

/// The few words in a column of text that is mostly numbers.
fn strays(column: &Column) -> Option<String> {
    let Column::Text(codes, words) = column else { return None };
    let number: Vec<bool> = (0..words.len()).map(|n| crate::number::parse(words.value(n).as_bytes(), b'.').is_some()).collect();
    let others: Vec<usize> = (0..words.len()).filter(|n| !number[*n]).collect();
    if others.is_empty() || others.len() > 20 {
        return None;
    }
    let (mut all, mut numbers) = (0usize, 0usize);
    for &c in codes.iter().filter(|c| **c >= 0) {
        all += 1;
        numbers += usize::from(number[c as usize]);
    }
    let quoted: Vec<String> = others.iter().map(|n| format!("“{}”", words.value(*n))).collect();
    (numbers * 2 > all).then(|| listed(&quoted))
}
