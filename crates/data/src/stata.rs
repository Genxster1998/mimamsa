//! Reads Stata files.

use std::collections::HashMap;
use std::path::Path;

use dta::stata::dta::dta_error::DtaError;
use dta::stata::dta::dta_reader::DtaReader;
use dta::stata::dta::long_string_ref::LongStringRef;
use dta::stata::dta::long_string_table::LongStringTable;
use dta::stata::dta::value::Value as Held;
use dta::stata::dta::value_label_table::ValueLabelTable;
use dta::stata::dta::variable_type::VariableType;
use encoding_rs::{UTF_8, WINDOWS_1252};

use crate::column::{Column, NO_WORD, Piece, join};
use crate::data::Data;
use crate::dates::{date, moment};
use crate::progress::Progress;
use crate::variable::{Value, ValueLabel, Variable, in_order, likely_scale, tidy_names};
use crate::words::Words;

/// How many rows become a piece of a column at a time.
const ROWS: usize = 50_000;

/// A column while its rows are read.
enum Reading {
    Numbers(Vec<f64>),
    /// Numbers that stand for dates, and how to write them.
    Dates(Vec<i32>, Words, Period),
    Text(Vec<i32>, Words),
    /// Long texts, which stand elsewhere in the file.
    Elsewhere(Vec<Option<LongStringRef>>),
}

/// What a number counts, from the start of 1960 on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Period {
    Milliseconds,
    Days,
    Weeks,
    Months,
    Quarters,
    HalfYears,
}

impl Period {
    /// From the way Stata shows the variable, such as `%td`.
    fn of(format: &str) -> Option<Self> {
        let format = format.strip_prefix('%')?.trim_start_matches('-');
        // Older files write `%d` for days.
        if format.starts_with('d') {
            return Some(Self::Days);
        }
        match format.strip_prefix('t')?.chars().next()? {
            'c' | 'C' => Some(Self::Milliseconds),
            'd' => Some(Self::Days),
            'w' => Some(Self::Weeks),
            'm' => Some(Self::Months),
            'q' => Some(Self::Quarters),
            'h' => Some(Self::HalfYears),
            _ => None,
        }
    }

    fn write(self, n: f64) -> String {
        /// 1 January 1960, counted from 1970.
        const START: f64 = -3653.0;
        let within = |parts: i64, letter: char| {
            let n = n.floor() as i64;
            format!("{}{letter}{}", 1960 + n.div_euclid(parts), 1 + n.rem_euclid(parts))
        };
        match self {
            Self::Milliseconds => moment(n / 1000.0 + START * 86_400.0),
            Self::Days => date((n + START).floor() as i64),
            Self::Weeks => within(52, 'w'),
            // With two digits, months sort in the right order.
            Self::Months => format!("{}m{:02}", 1960 + (n.floor() as i64).div_euclid(12), 1 + (n.floor() as i64).rem_euclid(12)),
            Self::Quarters => within(4, 'q'),
            Self::HalfYears => within(2, 'h'),
        }
    }
}

/// Reads a file, or only its first rows. Also gives what to know about it, and
/// how many rows it says it has.
pub(crate) fn read(path: &Path, most: Option<usize>, progress: &Progress) -> Result<(Data, Vec<String>, u64), String> {
    let trouble = |e: DtaError| format!("{} can't be read: {e}", path.display());
    let mut before = DtaReader::new().from_path(path).map_err(trouble)?.read_header().map_err(trouble)?.read_schema().map_err(trouble)?;
    // Notes, which nothing here shows.
    before.skip_to_end().map_err(trouble)?;
    let schema = before.schema().clone();
    let all = before.header().observation_count();
    let mut records = before.into_record_reader().map_err(trouble)?;
    let fresh = || -> Vec<Reading> {
        let column = |v: &dta::stata::dta::variable::Variable| match (v.variable_type(), Period::of(v.format())) {
            (VariableType::LongString, _) => Reading::Elsewhere(Vec::new()),
            (VariableType::FixedString(_), _) => Reading::Text(Vec::new(), Words::default()),
            (_, Some(period)) => Reading::Dates(Vec::new(), Words::default(), period),
            _ => Reading::Numbers(Vec::with_capacity(ROWS.min(all as usize))),
        };
        schema.variables().iter().map(column).collect()
    };
    progress.begin(all);
    let wanted = most.map_or(all, |most| all.min(most as u64));
    let mut done: Vec<Vec<Piece>> = schema.variables().iter().map(|_| Vec::new()).collect();
    let mut long: Vec<Vec<Option<LongStringRef>>> = schema.variables().iter().map(|_| Vec::new()).collect();
    let mut reading = fresh();
    let mut rows = 0;
    while rows < wanted {
        let Some(record) = records.read_record().map_err(trouble)? else { break };
        for (column, held) in reading.iter_mut().zip(record.values()) {
            column.add(held);
        }
        rows += 1;
        if rows.is_multiple_of(ROWS as u64) || rows == wanted {
            progress.check()?;
            progress.add(if rows.is_multiple_of(ROWS as u64) { ROWS as u64 } else { rows % ROWS as u64 });
            for ((column, done), long) in std::mem::replace(&mut reading, fresh()).into_iter().zip(&mut done).zip(&mut long) {
                match column {
                    Reading::Numbers(values) => done.push(Piece::numbers(&values)),
                    Reading::Dates(codes, words, _) | Reading::Text(codes, words) => done.push(Piece::Text(codes, words)),
                    Reading::Elsewhere(places) => long.extend(places),
                }
            }
        }
    }
    if rows == 0 {
        return Err(format!("There are no answers in {}.", path.display()));
    }
    let mut notes = Vec::new();
    if rows < wanted {
        notes.push(format!("The file may be damaged: it says it has {}, but only {} could be read.", crate::count(all as usize, "row", "rows"), crate::grouped(rows as usize)));
    }

    // The long texts and what the values stand for come after the rows.
    let mut texts = LongStringTable::for_reading();
    let mut labels = ValueLabelTable::new();
    let rest = || -> Result<(), DtaError> {
        let mut after = if rows < all {
            records.seek_long_strings()?
        } else {
            records.skip_to_end()?;
            records.into_long_string_reader()?
        };
        after.read_remaining_into(&mut texts)?;
        after.into_value_label_reader()?.read_remaining_into(&mut labels)
    };
    if let Err(e) = rest() {
        notes.push(format!("The file may be damaged: what its values stand for couldn't be read ({e})."));
    }
    // R's haven gives places in files for Stata 15 with 2 bytes for the variable
    // and 6 for the row. Stata itself writes 3 and 5, and so they are read.
    let as_read = |variable: u32, row: u64| (variable | ((row & 0xFF) as u32) << 16, row >> 8);
    let havens: HashMap<(u32, u64), LongStringRef> = texts.iter().map(|t| (as_read(t.variable(), t.observation()), LongStringRef::from(&t))).collect();
    let mut columns = Vec::new();
    let mut lost = 0;
    for (pieces, places) in done.into_iter().zip(long) {
        columns.push(if places.is_empty() {
            join(pieces)?
        } else {
            let mut text = |place: &Option<LongStringRef>| -> Option<String> {
                let place = place.as_ref().filter(|p| p.variable() > 0)?;
                let Some(held) = texts.get(place).or_else(|| texts.get(havens.get(&(place.variable(), place.observation()))?)) else {
                    lost += 1;
                    return None;
                };
                let text = held.data_str(UTF_8).or_else(|| held.data_str(WINDOWS_1252))?;
                Some(text.trim_end_matches(['\0', ' ']).to_string()).filter(|t| !t.is_empty())
            };
            let all: Vec<Option<String>> = places.iter().map(&mut text).collect();
            Column::from_texts(all.iter().map(Option::as_deref))?
        });
    }

    if lost > 0 {
        notes.push(format!("The file may be damaged: {} not in it. They are missing now.", crate::count(lost, "long text is", "long texts are")));
    }

    let mut names: Vec<String> = schema.variables().iter().map(|v| v.name().to_string()).collect();
    notes.extend(tidy_names(&mut names, columns.len()));
    let variables = schema
        .variables()
        .iter()
        .zip(names)
        .zip(&columns)
        .map(|((theirs, name), column)| {
            let entries = labels.get(theirs.value_label_name()).map_or(&[][..], |set| set.entries());
            let labels = in_order(entries.iter().map(|l| ValueLabel { value: Value::Number(f64::from(l.value())), label: l.label().trim().into() }).collect());
            Variable { name, label: theirs.label().trim().into(), scale: likely_scale(column), labels, ..Variable::default() }
        })
        .collect();
    Ok((Data { rows: rows as usize, variables, columns }, notes, all))
}

impl Reading {
    fn add(&mut self, held: &Held<'_>) {
        let number = match held {
            Held::Byte(v) => v.present().map(f64::from),
            Held::Int(v) => v.present().map(f64::from),
            Held::Long(v) => v.present().map(f64::from),
            Held::Float(v) => v.present().map(f64::from),
            Held::Double(v) => v.present(),
            Held::String(_) | Held::LongStringRef(_) => None,
        };
        match self {
            Self::Numbers(values) => values.push(number.unwrap_or(f64::NAN)),
            Self::Dates(codes, words, period) => codes.push(number.map_or(NO_WORD, |n| words.number(&period.write(n)))),
            Self::Text(codes, words) => {
                let text = if let Held::String(text) = held { text.trim_end() } else { "" };
                codes.push(if text.is_empty() { NO_WORD } else { words.number(text) });
            }
            Self::Elsewhere(places) => places.push(if let Held::LongStringRef(place) = held { Some(*place) } else { None }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_are_written_as_stata_does() {
        for (format, n, text) in [
            ("%td", 23_435.0, "2024-02-29"),
            ("%d", 0.0, "1960-01-01"),
            ("%-tdDD/NN/CCYY", -1.0, "1959-12-31"),
            ("%tc", 0.0, "1960-01-01 00:00:00"),
            ("%tcHH:MM", 2_024_833_500_000.0, "2024-02-29 13:45:00"),
            ("%tm", 769.0, "2024m02"),
            ("%tq", -1.0, "1959q4"),
            ("%tw", 3328.0, "2024w1"),
            ("%th", 129.0, "2024h2"),
        ] {
            assert_eq!(Period::of(format).unwrap_or_else(|| panic!("{format}")).write(n), text, "{format}");
        }
        for format in ["%8.0g", "%9.2f", "%ty", "%-12s", "%tbcal", ""] {
            assert_eq!(Period::of(format), None, "{format}");
        }
    }
}
