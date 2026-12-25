//! Writes data to CSV files.

use std::fs::File;
use std::io::Write as _;
use std::path::Path;

use rayon::prelude::*;

use crate::column::Column;
use crate::data::{Data, Rows};
use crate::progress::Progress;
use crate::variable::Value;

/// How answers are written.
#[derive(Clone, Copy, Debug, Default)]
pub struct Written {
    /// "Never" instead of 1, where that is known.
    pub labels: bool,
    /// Nothing instead of values that stand for a missing answer, such as -99.
    pub without_marks: bool,
}

/// Writes these rows and variables to a CSV file, which is there completely or not at all.
pub fn export(data: &Data, rows: &Rows, variables: &[usize], how: Written, file: &Path, progress: &Progress) -> Result<(), String> {
    const PART: usize = 1 << 13;
    let trouble = |e: std::io::Error| format!("{} couldn't be written: {e}", file.display());
    let new = file.with_extension("csv.new");
    let part = |part: usize| {
        let mut out = String::new();
        for place in part * PART..rows.len().min((part + 1) * PART) {
            let row = rows.at(place);
            for (i, &v) in variables.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                cell(data, v, row, how, &mut out);
            }
            out.push('\n');
        }
        out
    };
    let write = || -> Result<(), String> {
        let mut out = File::create(&new).map_err(trouble)?;
        let names: Vec<String> = variables.iter().map(|&v| quoted(&data.variables[v].name)).collect();
        writeln!(out, "{}", names.join(",")).map_err(trouble)?;
        progress.begin(rows.len() as u64);
        let parts: Vec<usize> = (0..rows.len().div_ceil(PART)).collect();
        for some in parts.chunks(rayon::current_num_threads() * 4) {
            progress.check()?;
            let texts: Vec<String> = some.par_iter().map(|&p| part(p)).collect();
            for text in texts {
                out.write_all(text.as_bytes()).map_err(trouble)?;
            }
            progress.add((some.len() * PART) as u64);
        }
        out.sync_all().map_err(trouble)?;
        std::fs::rename(&new, file).map_err(trouble)
    };
    write().inspect_err(|_| drop(std::fs::remove_file(&new)))
}

fn cell(data: &Data, v: usize, row: usize, how: Written, out: &mut String) {
    let (variable, column) = (&data.variables[v], &data.columns[v]);
    if how.without_marks && data.answers(v).is_missing(row) {
        return;
    }
    let number = column.number(row);
    if how.labels && !variable.labels.is_empty() {
        let value = column.text(row).map_or(Value::Number(number), |t| Value::Text(t.into()));
        if let Some(label) = variable.label_of(&value) {
            return out.push_str(&quoted(label));
        }
    }
    match column {
        Column::Text(..) => out.push_str(&column.text(row).map(quoted).unwrap_or_default()),
        _ if number.is_nan() => {}
        _ => out.push_str(&crate::exact(number)),
    }
}

/// In quotes where that is needed.
pub(crate) fn quoted(text: &str) -> String {
    let needed = text.contains([',', '"', '\n', '\r']) || text.starts_with(' ') || text.ends_with(' ');
    if needed { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{data, numbers, texts};
    use crate::{Contents, Options, ValueLabel};

    #[test]
    fn what_is_written_can_be_read_again() {
        let mut d = data(vec![numbers("a, b", &[1.0, 0.1 + 0.2, f64::NAN, -99.0, 1e-300]), texts("t", &["plain", "with \"quotes\", and\nlines", "x", " space ", ""])]);
        d.variables[0].labels = vec![ValueLabel { value: Value::Number(1.0), label: "One, or so".into() }];
        d.variables[0].missing = vec![Value::Number(-99.0)];
        let folder = std::env::temp_dir().join(format!("mimamsa-export-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("out.csv");
        let progress = Progress::default();
        export(&d, &Rows::All(5), &[0, 1], Written::default(), &file, &progress).unwrap();
        let Contents::Rows(read, notes) = crate::read(&file, &Options { missing_words: Some(Vec::new()), ..Options::default() }, &progress).unwrap() else { panic!("a matrix") };
        assert_eq!((read.rows, read.variables[0].name.as_str(), notes.len()), (5, "a, b", 0));
        for row in 0..5 {
            assert_eq!(read.columns[0].number(row).to_bits(), d.columns[0].number(row).to_bits());
            assert_eq!(read.columns[1].text(row), d.columns[1].text(row).map(|t| if row == 3 { t.trim() } else { t }));
        }
        export(&d, &Rows::These(std::sync::Arc::new(vec![3, 0])), &[0], Written { labels: true, without_marks: true }, &file, &progress).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "\"a, b\"\n\n\"One, or so\"\n");
        progress.stop();
        assert!(export(&d, &Rows::All(5), &[0], Written::default(), &folder.join("b.csv"), &progress).is_err());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing half-written stays");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
