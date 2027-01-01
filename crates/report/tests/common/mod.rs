//! What the tests of reports share: a model of the simulated survey, and looks
//! into reports.

use std::path::Path;

use mimamsa_data::{Contents, Data, Options, Progress, read};
use mimamsa_model::{Kind, Measurement, Model};
use mimamsa_report::{Cell, Report, Table};

pub fn survey() -> Data {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/simulated-survey.csv");
    let Ok(Contents::Rows(data, _)) = read(&file, &Options::default(), &Progress::default()) else { panic!("the survey can't be read") };
    data
}

pub fn model() -> Model {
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

pub fn table<'a>(r: &'a Report, section: &str, title: &str) -> &'a Table {
    r.section(section).unwrap().tables.iter().find(|t| t.title == title).unwrap_or_else(|| panic!("{section} has no {title}"))
}

pub fn value(t: &Table, row: &str, column: &str) -> f64 {
    let at = t.columns.iter().position(|c| c.title == column).unwrap_or_else(|| panic!("no column {column}"));
    match t.rows.iter().find(|r| r.name == row).unwrap_or_else(|| panic!("no row {row} in {}", t.title)).cells[at] {
        Some(Cell::Number(v)) => v,
        ref other => panic!("{row}, {column} is {other:?}"),
    }
}

pub fn whole(r: &Report) {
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

/// The smallest PNG there is.
pub fn dot(_: &str, _: f32) -> Result<Vec<u8>, String> {
    Ok(vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 13, 0x49, 0x44, 0x41, 0x54, 0x78,
        0xda, 0x63, 0x64, 0x60, 0xf8, 0x5f, 0x0f, 0, 0x02, 0x87, 0x01, 0x80, 0xeb, 0x47, 0xba, 0x92, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ])
}
