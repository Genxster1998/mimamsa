//! Reads SPSS files.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use ambers::{Measure, MissingSpec, Scanner, SpssMetadata};
use arrow_array::types::{Date32Type, DurationMicrosecondType, Float64Type, TimestampMicrosecondType};
use arrow_array::{Array, StringViewArray, cast::AsArray as _};
use arrow_schema::DataType;

use crate::column::{NO_WORD, Piece, join};
use crate::data::Data;
use crate::dates::{clock, date, moment};
use crate::progress::Progress;
use crate::variable::{Scale, Value, ValueLabel, Variable, in_order, likely_scale, tidy_names};
use crate::words::Words;

/// How many rows are read at a time.
const ROWS: usize = 50_000;

/// Reads a file, or only its first rows. Also gives what to know about it, and
/// how many rows it says it has.
pub(crate) fn read(path: &Path, most: Option<usize>, progress: &Progress) -> Result<(Data, Vec<String>, u64), String> {
    let trouble = |e: ambers::error::SpssError| format!("{} can't be read: {e}", path.display());
    let file = File::open(path).map_err(|e| format!("{} can't be opened: {e}", path.display()))?;
    let mut scanner = Scanner::open(BufReader::with_capacity(1 << 20, file), ROWS.min(most.unwrap_or(ROWS))).map_err(trouble)?;
    if let Some(most) = most {
        scanner.limit(most);
    }
    let about = scanner.metadata().clone();
    let all = about.number_rows.and_then(|n| u64::try_from(n).ok()).unwrap_or(0);
    progress.begin(all);
    let mut pieces: Vec<Vec<Piece>> = about.variable_names.iter().map(|_| Vec::new()).collect();
    let mut rows = 0;
    while let Some(batch) = scanner.next_batch().map_err(trouble)? {
        progress.check()?;
        for (pieces, array) in pieces.iter_mut().zip(batch.columns()) {
            pieces.push(piece(array.as_ref())?);
        }
        rows += batch.num_rows();
        progress.add(batch.num_rows() as u64);
    }
    if rows == 0 {
        return Err(format!("There are no answers in {}.", path.display()));
    }
    let columns = pieces.into_iter().map(join).collect::<Result<Vec<_>, _>>()?;
    let mut names = about.variable_names.clone();
    let mut notes = tidy_names(&mut names, columns.len());
    let variables = about.variable_names.iter().zip(names).zip(&columns).map(|((theirs, name), column)| variable(&about, theirs, name, likely_scale(column))).collect();
    if let Some(weight) = &about.weight_variable {
        notes.push(format!("SPSS counts these rows by their weight in {weight}. Mimamsa counts each row once."));
    }
    // What the reader noticed, such as rows that are missing at the end. Many
    // programs don't fill in the number of values per row, which does no harm.
    notes.extend(scanner.metadata().warnings.iter().filter(|w| most.is_none() && !w.contains("values per row")).map(|w| format!("The file may be damaged: {w}.")));
    Ok((Data { rows, variables, columns }, notes, all.max(rows as u64)))
}

fn variable(about: &SpssMetadata, theirs: &str, name: String, likely: Scale) -> Variable {
    let text = |t: &str| Value::Text(t.trim_end().into());
    let mut v = Variable { name, label: about.label(theirs).unwrap_or_default().trim().into(), ..Variable::default() };
    v.scale = match (about.measure(theirs), likely) {
        // SPSS has no scale for these two.
        (_, Scale::Text) => Scale::Text,
        (Some(Measure::Nominal), Scale::Binary) => Scale::Binary,
        (Some(Measure::Nominal), _) => Scale::Categorical,
        (Some(Measure::Ordinal), Scale::Metric) => Scale::Ordinal,
        (Some(Measure::Scale), Scale::Binary) => Scale::Metric,
        _ => likely,
    };
    for missing in about.variable_missing_values.get(theirs).into_iter().flatten() {
        match missing {
            MissingSpec::Value(n) => v.missing.push(Value::Number(*n)),
            MissingSpec::Range { lo, hi } => v.missing_range = Some([*lo, *hi]),
            MissingSpec::StringValue(t) => v.missing.push(text(t)),
        }
    }
    for (value, label) in about.value_labels(theirs).into_iter().flatten() {
        let value = match value {
            ambers::Value::Numeric(n) => Value::Number(*n),
            ambers::Value::String(t) => text(t),
        };
        v.labels.push(ValueLabel { value, label: label.trim().into() });
    }
    v.labels = in_order(v.labels);
    v
}

fn piece(array: &dyn Array) -> Result<Piece, String> {
    let words = |mut word: Box<dyn FnMut(usize) -> Option<String> + '_>| {
        let mut words = Words::default();
        let codes = (0..array.len()).map(|row| if array.is_null(row) { NO_WORD } else { word(row).filter(|w| !w.is_empty()).map_or(NO_WORD, |w| words.number(&w)) }).collect();
        Piece::Text(codes, words)
    };
    Ok(match array.data_type() {
        DataType::Float64 => Piece::numbers(&array.as_primitive::<Float64Type>().iter().map(|v| v.unwrap_or(f64::NAN)).collect::<Vec<_>>()),
        DataType::Utf8View => {
            let texts = array.as_any().downcast_ref::<StringViewArray>().ok_or("The file holds text in an unknown form.")?;
            let mut words = Words::default();
            Piece::Text(texts.iter().map(|t| t.map(str::trim_end).filter(|t| !t.is_empty()).map_or(NO_WORD, |t| words.number(t))).collect(), words)
        }
        DataType::Date32 => {
            let days = array.as_primitive::<Date32Type>();
            words(Box::new(|row| Some(date(i64::from(days.value(row))))))
        }
        DataType::Timestamp(..) => {
            let when = array.as_primitive::<TimestampMicrosecondType>();
            words(Box::new(|row| Some(moment(when.value(row) as f64 / 1e6))))
        }
        DataType::Duration(_) => {
            let long = array.as_primitive::<DurationMicrosecondType>();
            words(Box::new(|row| Some(clock(long.value(row) as f64 / 1e6))))
        }
        other => return Err(format!("The file holds values of an unknown kind: {other}.")),
    })
}
