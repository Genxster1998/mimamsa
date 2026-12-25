//! Reads Excel files, and those of LibreOffice, which are much alike.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use calamine::{Data, DataRef, ExcelDateTime, Reader as _, SheetType, Sheets, open_workbook_auto};

use crate::build::Builder;
use crate::dates::clock;
use crate::header::{Header, MissingWords};
use crate::import::Read;
use crate::progress::Progress;

pub(crate) struct Book {
    path: PathBuf,
    sheets: Sheets<BufReader<File>>,
}

/// What a cell holds.
enum Held<'a> {
    Nothing,
    Number(f64),
    Text(&'a str),
}

impl Book {
    pub fn open(path: &Path) -> Result<Self, String> {
        let sheets = open_workbook_auto(path).map_err(|e| trouble(path, &e))?;
        Ok(Self { path: path.into(), sheets })
    }

    /// The sheets that can hold data.
    pub fn sheets(&self) -> Vec<String> {
        self.sheets.sheets_metadata().iter().filter(|s| s.typ == SheetType::WorkSheet).map(|s| s.name.clone()).collect()
    }

    /// The sheet that was asked for, or the first one with something in it.
    pub fn choose(&mut self, wanted: Option<&str>) -> Result<String, String> {
        let all = self.sheets();
        if let Some(wanted) = wanted {
            return all
                .iter()
                .find(|s| *s == wanted)
                .cloned()
                .ok_or_else(|| format!("There is no sheet `{wanted}`. There {}.", if all.len() == 1 { format!("is only `{}`", all[0]) } else { format!("are {}", crate::listed(&all)) }));
        }
        for sheet in all {
            let mut found = false;
            self.each(&sheet, |_, _, held| {
                found |= !matches!(held, Held::Nothing);
                Ok(!found)
            })?;
            if found {
                return Ok(sheet);
            }
        }
        Err(format!("All sheets of {} are empty.", self.path.display()))
    }

    /// Hands over one cell after the other with its row and column, until told
    /// to stop. Says how many rows the sheet has, if it knows.
    fn each(&mut self, sheet: &str, mut give: impl FnMut(usize, usize, Held) -> Result<bool, String>) -> Result<Option<usize>, String> {
        let path = self.path.clone();
        if let Sheets::Xlsx(book) = &mut self.sheets {
            // These can be very large, so they are read bit by bit.
            let mut cells = book.worksheet_cells_reader(sheet).map_err(|e| trouble(&path, &e))?;
            let rows = Some(cells.dimensions().end.0 as usize + 1).filter(|rows| *rows > 1);
            while let Some(cell) = cells.next_cell().map_err(|e| trouble(&path, &e))? {
                let (row, column) = cell.get_position();
                let more = match cell.get_value() {
                    DataRef::Int(n) => give(row as usize, column as usize, Held::Number(*n as f64)),
                    DataRef::Float(n) => give(row as usize, column as usize, Held::Number(*n)),
                    DataRef::String(s) => give(row as usize, column as usize, text(s)),
                    DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => give(row as usize, column as usize, Held::Text(&plainly(s))),
                    DataRef::SharedString(s) => give(row as usize, column as usize, text(s)),
                    DataRef::Bool(b) => give(row as usize, column as usize, Held::Text(if *b { "TRUE" } else { "FALSE" })),
                    DataRef::DateTime(when) => give(row as usize, column as usize, Held::Text(&written(when))),
                    DataRef::Error(_) | DataRef::Empty => give(row as usize, column as usize, Held::Nothing),
                }?;
                if !more {
                    break;
                }
            }
            return Ok(rows);
        }
        let range = self.sheets.worksheet_range(sheet).map_err(|e| trouble(&path, &e))?;
        let (top, left) = range.start().map_or((0, 0), |(r, c)| (r as usize, c as usize));
        let rows = Some(top + range.height());
        for (r, row) in range.rows().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let (r, c) = (top + r, left + c);
                let more = match cell {
                    Data::Int(n) => give(r, c, Held::Number(*n as f64)),
                    Data::Float(n) => give(r, c, Held::Number(*n)),
                    Data::String(s) => give(r, c, text(s)),
                    Data::DateTimeIso(s) | Data::DurationIso(s) => give(r, c, Held::Text(&plainly(s))),
                    Data::Bool(b) => give(r, c, Held::Text(if *b { "TRUE" } else { "FALSE" })),
                    Data::DateTime(when) => give(r, c, Held::Text(&written(when))),
                    Data::Error(_) | Data::Empty => give(r, c, Held::Nothing),
                }?;
                if !more {
                    return Ok(rows);
                }
            }
        }
        Ok(rows)
    }

    /// The first rows, all equally long, and about how many there are.
    pub fn first_rows(&mut self, sheet: &str, most: usize) -> Result<(Vec<Vec<String>>, usize), String> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let all = self.each(sheet, |r, c, held| {
            if r >= most {
                return Ok(false);
            }
            let held = match held {
                Held::Nothing => return Ok(true),
                Held::Number(n) => crate::exact(n),
                Held::Text(t) => t.into(),
            };
            if rows.len() <= r {
                rows.resize(r + 1, Vec::new());
            }
            if rows[r].len() <= c {
                rows[r].resize(c + 1, String::new());
            }
            rows[r][c] = held;
            Ok(true)
        })?;
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        rows.iter_mut().for_each(|row| row.resize(width, String::new()));
        let all = all.unwrap_or(0).max(rows.len());
        Ok((rows, all))
    }

    /// All the answers below the names.
    pub fn read(&mut self, sheet: &str, header: &Header, missing: &MissingWords, rows: usize, progress: &Progress) -> Result<Read, String> {
        let width = header.names.len();
        let mut columns: Vec<Builder> = (0..width).map(|_| Builder::default()).collect();
        let mut done = 0;
        // The row being read, and the column after its last cell so far.
        let (mut now, mut next) = (0, 0);
        let mut too_long: Option<usize> = None;
        // Rows without anything are left out.
        let mut end_row = |columns: &mut Vec<Builder>, next: usize| {
            if next > 0 {
                columns[next..].iter_mut().for_each(Builder::nothing);
                done += 1;
            }
        };
        progress.begin(rows as u64);
        self.each(sheet, |r, c, held| {
            if r + 1 < header.data_row {
                return Ok(true);
            }
            if r != now {
                end_row(&mut columns, next);
                if r % 1024 == 0 {
                    progress.check()?;
                }
                progress.add(1);
                (now, next) = (r, 0);
            }
            if matches!(held, Held::Nothing) {
                return Ok(true);
            }
            if c >= width {
                too_long.get_or_insert(r + 1);
                return Ok(true);
            }
            if c < next {
                return Err(format!("The cells of row {} are not in order. Open the file in Excel, save it and import it again.", r + 1));
            }
            columns[next..c].iter_mut().for_each(Builder::nothing);
            match held {
                Held::Number(n) => columns[c].number(n),
                Held::Text(t) if missing.holds(t.as_bytes()) => columns[c].nothing(),
                Held::Text(t) => columns[c].cell(t, b'.'),
                Held::Nothing => {}
            }
            next = c + 1;
            Ok(true)
        })?;
        end_row(&mut columns, next);
        let notes = too_long.map(|row| format!("Row {row} has cells to the right of the last column. They were left out.")).into_iter().collect();
        Ok(Read { rows: done, columns: columns.into_iter().map(Builder::finish).collect::<Result<_, _>>()?, notes })
    }
}

fn text(s: &str) -> Held<'_> {
    let s = s.trim();
    if s.is_empty() { Held::Nothing } else { Held::Text(s) }
}

/// Excel counts days. Less than one of them is a time of day.
fn written(when: &ExcelDateTime) -> String {
    let days = when.as_f64();
    if when.is_duration() || (0.0..1.0).contains(&days) {
        return clock(days * 86_400.0);
    }
    let (year, month, day, hour, minute, second, milli) = when.to_ymd_hms_milli();
    let time = f64::from(hour) * 3600.0 + f64::from(minute) * 60.0 + f64::from(second) + f64::from(milli) / 1000.0;
    let date = format!("{year:04}-{month:02}-{day:02}");
    if time == 0.0 { date } else { format!("{date} {}", clock(time)) }
}

fn trouble(path: &Path, e: &dyn std::fmt::Display) -> String {
    let e = e.to_string();
    if e.to_lowercase().contains("password") {
        format!("{} is protected by a password. Open it in Excel, save it without one and import that.", path.display())
    } else {
        format!("{} can't be read: {e}", path.display())
    }
}

/// Times such as `2024-03-01T12:00:00` and `PT14H30M05S`, as other files are
/// shown: with a space, no midnight, and `14:30:05`.
fn plainly(time: &str) -> String {
    let Some(mut rest) = time.strip_prefix("PT") else {
        let time = time.replacen('T', " ", 1);
        return time.strip_suffix(" 00:00:00").map(String::from).unwrap_or(time);
    };
    let parts = ['H', 'M', 'S'].map(|unit| {
        let Some((n, after)) = rest.split_once(unit) else { return "00".to_string() };
        rest = after;
        // Seconds can have decimals.
        if n.split('.').next().is_some_and(|whole| whole.len() < 2) { format!("0{n}") } else { n.to_string() }
    });
    parts.join(":")
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_written_plainly() {
        let shown = ["2024-03-01T12:00:00", "2024-03-01T00:00:00", "2024-03-01", "PT14H30M00S", "PT0H0M5.25S", "PT26H", "PT45M"].map(super::plainly);
        assert_eq!(shown, ["2024-03-01 12:00:00", "2024-03-01", "2024-03-01", "14:30:00", "00:00:05.25", "26:00:00", "00:45:00"]);
    }
}
