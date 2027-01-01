//! Whole reports of the simulated survey, and the files made from them.

use std::io::Cursor;
use std::path::Path;

use calamine::{Data as Value, Reader, Xlsx, open_workbook_from_rs};
use mimamsa_data::{Contents, Options, Progress, Rows, read};
use mimamsa_model::{Kind, Measurement, Model};
use mimamsa_report::{About, Cell, Chart, Chosen, Report, Table, bootstrap_report, excel, html, pls_report, sheet_names};
use mimamsa_stats::{Bootstrap, Plan, Pls, Sample, Units, bootstrap, estimate, fit};

fn model() -> Model {
    let mut m = Model::new(Kind::PlsSem);
    for (name, n) in [("QUAL", 4), ("PRICE", 3), ("TRUST", 3), ("SAT", 3), ("SWITCH", 3), ("LOY", 4)] {
        m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
    }
    for (from, to) in [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")] {
        m.connect(from, to).unwrap();
    }
    m.constructs[1].measurement = Measurement::Formative;
    m.arrange();
    m
}

fn reports(m: &Model, how: &Pls, complete: bool) -> (Report, Report) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/simulated-survey.csv");
    let Ok(Contents::Rows(data, _)) = read(&file, &Options::default(), &Progress::default()) else { panic!("the survey can't be read") };
    let plan = Plan::new(m).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan, how.missing, &Progress::default()).unwrap();
    let e = estimate(&plan, &sample, how).unwrap();
    let about = About { model_name: "Loyalty <1>".into(), data_name: "Survey".into(), group: None };
    let fits = fit(&plan, &e, &sample.correlations, sample.cases);
    let settings = Bootstrap { samples: 200, complete, ..Bootstrap::default() };
    let b = bootstrap(&plan, &sample, how, &settings, 7, &e, &Progress::default()).unwrap();
    (pls_report(&about, m, &plan, &sample, how, &e, &fits), bootstrap_report(&about, m, &plan, &sample, how, &settings, &e, &b))
}

fn table<'a>(r: &'a Report, section: &str, title: &str) -> &'a Table {
    r.section(section).unwrap().tables.iter().find(|t| t.title == title).unwrap_or_else(|| panic!("{section} has no {title}"))
}

fn value(t: &Table, row: &str, column: &str) -> f64 {
    let at = t.columns.iter().position(|c| c.title == column).unwrap_or_else(|| panic!("no column {column}"));
    match t.rows.iter().find(|r| r.name == row).unwrap_or_else(|| panic!("no row {row} in {}", t.title)).cells[at] {
        Some(Cell::Number(v)) => v,
        ref other => panic!("{row}, {column} is {other:?}"),
    }
}

fn whole(r: &Report) {
    let mut titles: Vec<&str> = r.sections.iter().map(|s| s.title.as_str()).collect();
    for s in &r.sections {
        assert!(!s.tables.is_empty() && s.about.ends_with('.'), "{}", s.title);
        for t in &s.tables {
            assert!(!t.rows.is_empty() && t.rows.iter().all(|r| r.cells.len() == t.columns.len()), "{} in {}", t.title, s.title);
        }
    }
    titles.sort_unstable();
    titles.dedup();
    assert_eq!(titles.len(), r.sections.len(), "every section has its own title");
    let text = serde_json::to_string(r).unwrap();
    assert!(!text.contains("null,\"beside"), "{text}");
    assert_eq!(&serde_json::from_str::<Report>(&text).unwrap(), r, "a saved report comes back as it was");
}

#[test]
fn a_report_has_all_results() {
    let (pls, boot) = reports(&model(), &Pls::default(), true);
    whole(&pls);
    whole(&boot);
    let paths = table(&pls, "Path coefficients", "Path coefficients");
    assert_eq!(paths.rows.len(), 7);
    assert!((value(paths, "SAT → LOY", "Path coefficient") - 0.4008).abs() < 1e-3);
    assert_eq!(table(&pls, "Path coefficients", "As a matrix").rows.len(), 5);
    assert!((value(table(&pls, "Indirect effects", "Specific indirect effects"), "QUAL → TRUST → SAT", "Specific indirect effect") - 0.155).abs() < 2e-3);
    assert!((value(table(&pls, "Total effects", "Total effects"), "QUAL → LOY", "Total effect") - 0.287).abs() < 2e-3);
    let quality = table(&pls, "Reliability and validity", "Reliability and validity");
    assert_eq!(quality.rows.len(), 5, "PRICE is formative");
    assert!((value(quality, "QUAL", "Cronbach's alpha") - 0.8707).abs() < 1e-3);
    assert!(table(&pls, "Outer loadings", "Formative indicators").rows[0].name == "PRICE1 → PRICE");
    assert!((value(table(&pls, "Discriminant validity", "Heterotrait-monotrait ratio (HTMT)"), "SAT", "QUAL") - 0.6265).abs() < 1e-3);
    assert!(pls.notes.iter().any(|n| n == "46 missing answers replaced with the mean of the indicator."), "{:?}", pls.notes);

    let tested = table(&boot, "Path coefficients", "Path coefficients");
    let titles: Vec<&str> = tested.columns.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, ["Original sample (O)", "Sample mean (M)", "Standard deviation (STDEV)", "T statistics (|O/STDEV|)", "P values", "2.5%", "97.5%"]);
    assert!(value(tested, "QUAL → TRUST", "P values") < 0.001);
    assert!(boot.section("model fit").is_ok() && boot.section("Nothing").unwrap_err().contains("Path coefficients, Indirect effects"));
    let counted = boot.section("Path coefficients").unwrap().charts.iter().map(|c| if let Chart::Histogram { counts, .. } = c { counts.iter().sum::<u32>() } else { 0 });
    assert_eq!(counted.collect::<Vec<_>>(), [200; 7]);

    let (_, quick) = reports(&model(), &Pls::default(), false);
    assert!(quick.section("Model fit").is_err() && quick.section("Outer weights").is_ok());
}

#[test]
fn numbers_stand_on_the_model() {
    let mut m = model();
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let (pls, boot) = reports(&m, &Pls::default(), false);
    whole(&pls);
    whole(&boot);
    let n = pls.numbers(Chosen::FIRST, 3);
    assert_eq!(n.constructs[0], "", "nothing explains QUAL");
    assert!(n.constructs[5].starts_with("0.37") && n.paths.len() == 7 && n.moderations[0].starts_with("-0.15"), "{n:?}");
    assert_eq!(n.arms.iter().map(Vec::len).collect::<Vec<_>>(), [4, 3, 3, 3, 3, 4]);
    let b = boot.numbers(Chosen::FIRST, 3);
    assert!(b.moderations[0].starts_with("-0.15") && b.moderations[0].ends_with("(0.000)"), "{b:?}");
    let slopes = pls.section("Simple slopes").unwrap();
    assert_eq!((slopes.tables.len(), slopes.charts.len()), (2, 1));
    let Chart::Slopes { lines, .. } = &slopes.charts[0] else { panic!("not a chart of slopes") };
    // The lines are as steep as the table says.
    let steep = |l: &[[f64; 2]; 2]| (l[1][1] - l[0][1]) / (l[1][0] - l[0][0]);
    let t = &slopes.tables[0];
    for (line, column) in lines.iter().zip(["At −1 SD", "At the mean", "At +1 SD"]) {
        assert!((steep(line) - value(t, "SAT → LOY, moderated by SWITCH", column)).abs() < 1e-9);
    }
    // In the units of the answers, lines and loadings stay finite and sensible.
    let (raw, _) = reports(&m, &Pls { units: Units::Unstandardized, ..Pls::default() }, false);
    let Chart::Slopes { lines, .. } = &raw.section("Simple slopes").unwrap().charts[0] else { panic!("not a chart of slopes") };
    assert!(lines.iter().flatten().all(|[x, y]| (1.0..=7.5).contains(x) && (1.0..=7.5).contains(y)), "{lines:?}");
}

/// The smallest PNG there is.
fn dot(_: &str, _: f32) -> Result<Vec<u8>, String> {
    Ok(vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 13, 0x49, 0x44, 0x41, 0x54, 0x78,
        0xda, 0x63, 0x64, 0x60, 0xf8, 0x5f, 0x0f, 0, 0x02, 0x87, 0x01, 0x80, 0xeb, 0x47, 0xba, 0x92, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ])
}

#[test]
fn excel_files_hold_every_table() {
    let (pls, boot) = reports(&model(), &Pls::default(), true);
    for report in [&pls, &boot] {
        let bytes = excel(report, Chosen::FIRST, 3, "Made with Mimamsa", &dot).unwrap();
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).unwrap();
        let names = book.sheet_names();
        assert_eq!(names[1..], sheet_names(report)[..]);
        assert!(names.iter().all(|n| n.chars().count() <= 31), "{names:?}");
        for (section, name) in report.sections.iter().zip(&names[1..]) {
            let sheet = book.worksheet_range(name).unwrap();
            let rows: Vec<&[Value]> = sheet.rows().collect();
            for t in &section.tables {
                // The sheet's own title stands above all tables.
                let at = 3 + rows[3..].iter().position(|r| r[0] == Value::String(t.title.clone())).unwrap_or_else(|| panic!("{} isn't on {name}", t.title));
                for (i, row) in t.rows.iter().enumerate() {
                    let line = rows[at + 2 + usize::from(t.colours().is_some()) + i];
                    assert_eq!(line[0], Value::String(row.name.clone()));
                    for (c, cell) in row.cells.iter().enumerate() {
                        match cell {
                            Some(Cell::Number(v)) => assert_eq!(line[c + 1], Value::Float(*v), "{} of {} in {}", t.columns[c].title, row.name, t.title),
                            Some(Cell::Text(s)) => assert_eq!(line[c + 1], Value::String(s.clone())),
                            None => assert!(line.get(c + 1).is_none_or(|v| *v == Value::Empty)),
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn html_files_need_nothing_else() {
    let (pls, _) = reports(&model(), &Pls::default(), false);
    let page = html(&pls, Chosen::FIRST, 3, "Made with Mimamsa 0.1.0", "Mimamsa (2026).");
    assert!(page.starts_with("<!DOCTYPE html>") && page.contains("Loyalty &lt;1&gt;, PLS-SEM") && !page.contains("Loyalty <1>"));
    assert!(!page.contains("src=\"http") && !page.contains("href=\"http") && !page.contains("url("), "nothing is loaded from elsewhere");
    assert!(page.contains("<td class=\"good\">0.871</td>") && page.contains("0.658"));
    for tag in ["section", "table", "div", "svg", "figure", "tr", "nav", "main"] {
        assert_eq!(page.matches(&format!("<{tag}")).count(), page.matches(&format!("</{tag}>")).count(), "{tag}");
    }
    assert!(!page.contains("NaN") && !page.contains(">inf"));
}
