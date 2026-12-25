//! Reads real files of other programs and compares with what they hold.
//! `scripts/test-files` and `scripts/test-workbooks` made them.

use std::path::{Path, PathBuf};

use mimamsa_data::{Column, Contents, Data, Gaps, Kind, MatrixKind, Options, Progress, Rows, Scale, Value, describe_all, preview, read, relations};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files")
}

fn answers(file: &Path, options: &Options) -> (Data, Vec<String>) {
    match read(file, options, &Progress::default()).unwrap_or_else(|e| panic!("{}: {e}", file.display())) {
        Contents::Rows(found, notes) => (found, notes),
        Contents::Matrix(..) => panic!("{} was taken for a matrix", file.display()),
    }
}

fn texts(column: &Column) -> Vec<Option<&str>> {
    (0..column.len()).map(|row| column.text(row)).collect()
}

fn numbers(column: &Column) -> Vec<Option<f64>> {
    (0..column.len()).map(|row| Some(column.number(row)).filter(|n| !n.is_nan())).collect()
}

/// Compares every file with the CSV file beside it that says what is in it.
fn compare(folder: &Path) -> usize {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.with_file_name(format!("{}.expected.csv", p.file_name().unwrap().to_string_lossy())).exists()).collect();
    files.sort();
    for file in &files {
        let at = file.file_name().unwrap().to_string_lossy();
        let expected = file.with_file_name(format!("{at}.expected.csv"));
        if std::fs::read_to_string(&expected).unwrap().lines().count() < 2 {
            assert!(read(file, &Options::default(), &Progress::default()).unwrap_err().contains("no answers"), "{at}");
            continue;
        }
        let (expected, _) = answers(&expected, &Options { names_row: Some(1), missing_words: Some(Vec::new()), ..Options::default() });
        let (found, notes) = answers(file, &Options::default());
        assert_eq!(notes, Vec::<String>::new(), "{at}");
        let names = |of: &Data| of.variables.iter().map(|v| v.name.clone()).collect::<Vec<_>>();
        assert_eq!((found.rows, names(&found)), (expected.rows, names(&expected)), "{at}");
        for ((variable, a), b) in found.variables.iter().zip(&found.columns).zip(&expected.columns) {
            let name = &variable.name;
            for row in 0..found.rows {
                if a.is_text() {
                    // Text that looks like numbers comes back from the CSV file as numbers.
                    let b = b.text(row).map(String::from).or_else(|| Some(b.number(row)).filter(|n| !n.is_nan()).map(mimamsa_data::exact));
                    assert_eq!(a.text(row).map(str::trim), b.as_deref(), "{at}, {name}, row {row}");
                } else {
                    let (a, b) = (a.number(row), b.number(row));
                    assert!(a == b || (a.is_nan() && b.is_nan()), "{at}, {name}, row {row}: {a} and not {b}");
                }
            }
        }
        let first = preview(file, &Options::default()).unwrap();
        assert_eq!((first.rows as usize, first.variables.len()), (found.rows, found.variables.len()), "{at}");
        assert!(!first.matrix && first.first_rows.len() == 1 + found.rows.min(200), "{at}");
    }
    files.len()
}

#[test]
fn spss_and_stata_files_are_read_right() {
    assert_eq!(compare(&folder()), 10);
}

/// More files to try, which aren't kept here.
#[test]
fn other_files_too() {
    if let Some(more) = std::env::var_os("MIMAMSA_FILES") {
        println!("{} files", compare(Path::new(&more)));
    }
}

#[test]
fn spss_says_what_the_variables_mean() {
    let (found, _) = answers(&folder().join("survey.sav"), &Options::default());
    let v = |name: &str| found.variables.iter().find(|v| v.name == name).unwrap();
    assert_eq!((v("q1").label.as_str(), v("q1").missing.as_slice()), ("How often do you visit us?", &[Value::Number(-99.0)][..]));
    assert_eq!(v("q1").labels.iter().map(|l| (l.value.to_string(), l.label.as_str())).collect::<Vec<_>>(), [("-99".to_string(), "Refused"), ("1".into(), "Never"), ("7".into(), "Always")]);
    assert_eq!(v("q2").missing_range, Some([90.0, 99.0]));
    assert_eq!(v("member").label, "Member of the club");
    let scales: Vec<Scale> = ["income", "region", "rank", "town", "comment"].iter().map(|name| v(name).scale).collect();
    assert_eq!(scales, [Scale::Metric, Scale::Categorical, Scale::Ordinal, Scale::Categorical, Scale::Categorical]);
}

#[test]
fn stata_says_what_the_variables_mean() {
    for version in ["08", "15"] {
        let (found, _) = answers(&folder().join(format!("stata-{version}.dta")), &Options::default());
        let q1 = &found.variables[1];
        assert_eq!((q1.name.as_str(), q1.label.as_str()), ("q1", "How often do you visit us?"));
        assert_eq!(q1.labels.iter().map(|l| (l.value.to_string(), l.label.as_str())).collect::<Vec<_>>(), [("1".to_string(), "Never"), ("7".into(), "Always")]);
        assert_eq!(found.variables[6].scale, Scale::Binary);
    }
}

#[test]
fn excel_files_are_read_right() {
    excel_file_is_read_right("answers.xlsx");
}

/// LibreOffice made these from the first (see `scripts/test-workbooks`).
#[test]
fn old_excel_files_are_read_right() {
    excel_file_is_read_right("answers.xls");
}

#[test]
fn open_document_sheets_are_read_right() {
    excel_file_is_read_right("answers.ods");
}

fn excel_file_is_read_right(name: &str) {
    let file = folder().join(name);
    let (found, notes) = answers(&file, &Options::default());
    let names: Vec<&str> = found.variables.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["id", "score", "town", "member", "day", "moment", "time", "typed", "score_2"], "the title, the empty column and the empty sheet are passed over");
    assert_eq!(numbers(&found.columns[1]), [Some(4.5), None, Some(-0.25), None]);
    assert_eq!(texts(&found.columns[2]), [Some("Rome"), Some("Zürich"), None, Some("Αθήνα")]);
    assert_eq!(numbers(&found.columns[3]), [Some(1.0), Some(0.0), None, Some(1.0)]);
    assert_eq!(texts(&found.columns[4]), [Some("2024-02-29"), Some("1999-12-31"), None, Some("2024-03-01")]);
    assert_eq!(texts(&found.columns[5]), [Some("2024-12-31 23:59:58"), Some("2000-01-01"), None, Some("2024-03-01 12:00:00")]);
    assert_eq!(texts(&found.columns[6]), [Some("14:30:00"), Some("00:00:05"), None, Some("23:59:59")]);
    assert_eq!(numbers(&found.columns[7]), [Some(5.0), Some(6.0), None, Some(7.5)], "numbers typed as text are numbers");
    assert_eq!(notes, ["More than one column was called score. The later ones got a number after their name."]);
    let (found, notes) = answers(&file, &Options { sheet: Some("Long".into()), ..Options::default() });
    assert_eq!((found.rows, found.variables.len(), found.columns[1].number(299)), (300, 2, 90_000.0));
    assert_eq!(notes, ["Row 250 has cells to the right of the last column. They were left out."]);

    let first = preview(&file, &Options::default()).unwrap();
    assert_eq!(
        (first.kind, first.sheets, first.options.sheet, first.options.names_row, first.options.data_row),
        (Kind::Excel, vec!["Notes".to_string(), "Answers".into(), "Long".into()], Some("Answers".into()), Some(3), Some(4))
    );
    let other = preview(&file, &Options { sheet: Some("Sheet9".into()), ..Options::default() }).unwrap_err();
    assert!(other.contains("Sheet9") && other.contains("Notes, Answers and Long"), "{other}");
}

#[test]
fn matrices_are_told_from_answers() {
    let file = folder().join("matrix.xlsx");
    for (sheet, kind) in [("SmartPLS", MatrixKind::Correlation), ("AMOS", MatrixKind::Covariance)] {
        let options = Options { sheet: Some(sheet.into()), ..Options::default() };
        let Contents::Matrix(matrix, _) = read(&file, &options, &Progress::default()).unwrap() else { panic!("not a matrix") };
        assert_eq!((matrix.kind, matrix.cases, matrix.names), (kind, 100, vec!["a".to_string(), "b".into()]));
        let first = preview(&file, &options).unwrap();
        assert!(first.matrix && first.rows == 100 && first.first_rows[2][0] == "b", "{first:?}");
    }
}

#[test]
fn the_example_is_read_right() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/simulated-survey.csv");
    let (found, notes) = answers(&file, &Options::default());
    assert_eq!((found.rows, found.variables.len(), notes.len()), (500, 24, 0));
    let empty: usize = found.columns.iter().map(Column::nothing).sum();
    assert_eq!(empty, 46);
    let binary: Vec<&str> = found.variables.iter().filter(|v| v.scale == Scale::Binary).map(|v| v.name.as_str()).collect();
    assert_eq!(binary, ["customer"]);
}

/// A table that R wrote (see `scripts/test-statistics`), without its row names.
fn from_r(name: &str) -> Data {
    let (mut table, _) = answers(&folder().join(name), &Options { names_row: Some(1), ..Options::default() });
    table.variables.remove(0);
    table.columns.remove(0);
    table
}

#[test]
fn statistics_are_those_of_r() {
    let (data, _) = answers(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/simulated-survey.csv"), &Options::default());
    let (all, rows, progress) = ((0..data.variables.len()).collect::<Vec<_>>(), Rows::All(data.rows), Progress::default());
    let expected = from_r("statistics.csv");
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs().max(1e-3);
    for (row, s) in describe_all(&data, &all, &rows, &progress).unwrap().into_iter().enumerate() {
        let found = [Some(s.answers as f64), Some(s.missing as f64), Some(s.different as f64), s.mean, s.median, s.min, s.max, s.deviation, s.kurtosis, s.skewness, s.normality];
        for ((found, column), name) in found.into_iter().zip(&expected.columns).zip(expected.variables.iter().map(|v| &v.name)) {
            let (found, expected) = (found.unwrap(), column.number(row));
            assert!(near(found, expected) || (found - expected).abs() < 1e-13, "{name} of {}: {found} and not {expected}", data.variables[row].name);
        }
    }
    for (file, gaps, covariances) in [("correlations-pairwise.csv", Gaps::Pairwise, false), ("covariances-casewise.csv", Gaps::Casewise, true), ("correlations-mean.csv", Gaps::Mean, false)] {
        let expected = from_r(file);
        let found = relations(&data, &all, &rows, gaps, covariances, &progress).unwrap();
        for (i, row) in found.values.iter().enumerate() {
            for (j, &value) in row.iter().enumerate() {
                let expected = expected.columns[j].number(i);
                assert!((value - expected).abs() <= 1e-11 * expected.abs().max(1.0), "{file}, {i} and {j}: {value} and not {expected}");
            }
        }
    }
}

#[test]
fn a_file_that_is_not_what_it_says() {
    let dir = std::env::temp_dir().join(format!("mimamsa-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes, about) in [
        ("a.sav", &b"a,b\n1,2\n"[..], "isn't the kind of file"),
        ("a.xlsx", b"PK\x03\x04 and nothing else", "can't be read"),
        ("a.sav", b"$FL2 and nothing else", "can't be read"),
        ("a.dta", b"<stata_dta> and nothing else", "can't be read"),
    ] {
        let file = dir.join(name);
        std::fs::write(&file, bytes).unwrap();
        for problem in [preview(&file, &Options::default()).unwrap_err(), read(&file, &Options::default(), &Progress::default()).unwrap_err()] {
            assert!(problem.contains(about) && problem.contains(name), "{problem}");
        }
    }
    assert!(preview(&dir, &Options::default()).unwrap_err().contains("is a folder"));
    std::fs::remove_dir_all(dir).unwrap();
}
