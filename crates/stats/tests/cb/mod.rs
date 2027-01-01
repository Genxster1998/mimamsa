//! What the tests of CB-SEM share: the survey, models of it, and the files with
//! the right numbers.

// Each file of tests uses a part of it.
#![allow(dead_code)]

use std::path::Path;

use mimamsa_data::{Data, Options, Progress, read};
use mimamsa_model::{Constraint, Kind, Model, Param};
use serde_json::Value;

pub fn here(file: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
}

pub fn right(file: &str) -> Value {
    serde_json::from_slice(&std::fs::read(here("tests/right").join(file)).unwrap()).unwrap()
}

pub fn survey() -> Data {
    match read(&here("../../examples/simulated-survey.csv"), &Options::default(), &Progress::default()).unwrap() {
        mimamsa_data::Contents::Rows(data, _) => data,
        mimamsa_data::Contents::Matrix(..) => panic!("this isn't a table"),
    }
}

pub fn model(constructs: &[(&str, &[&str])], paths: &[(&str, &str)]) -> Model {
    let mut m = Model::new(Kind::CbSem);
    for (name, items) in constructs {
        m.add_construct(Some(name), &items.iter().map(|i| (*i).to_string()).collect::<Vec<_>>(), None).unwrap();
    }
    paths.iter().for_each(|(from, to)| m.connect(from, to).unwrap());
    m
}

pub const QUAL: (&str, &[&str]) = ("QUAL", &["QUAL1", "QUAL2", "QUAL3", "QUAL4"]);
pub const PRICE: (&str, &[&str]) = ("PRICE", &["PRICE1", "PRICE2", "PRICE3"]);
pub const TRUST: (&str, &[&str]) = ("TRUST", &["TRUST1", "TRUST2", "TRUST3"]);
pub const SAT: (&str, &[&str]) = ("SAT", &["SAT1", "SAT2", "SAT3"]);
pub const SWITCH: (&str, &[&str]) = ("SWITCH", &["SWITCH1", "SWITCH2", "SWITCH3"]);
pub const LOY: (&str, &[&str]) = ("LOY", &["LOY1", "LOY2", "LOY3", "LOY4"]);
pub const PATHS: [(&str, &str); 7] = [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")];

pub fn whole() -> Model {
    model(&[QUAL, PRICE, TRUST, SAT, SWITCH, LOY], &PATHS)
}

pub fn rule(of: Param, fixed: Option<f64>, label: Option<&str>) -> Constraint {
    Constraint { of, fixed, label: label.map(Into::into), start: None }
}

pub fn loading(c: &str, i: &str) -> Param {
    Param::Loading { construct: c.into(), indicator: i.into() }
}

pub fn path(from: &str, to: &str) -> Param {
    Param::Path { from: from.into(), to: to.into() }
}

#[track_caller]
pub fn same(what: &str, ours: f64, right: &Value, off: f64) {
    match right.as_f64() {
        Some(right) => assert!((ours - right).abs() <= off * right.abs().max(1.0), "{what}: {ours} isn't {right}"),
        None => panic!("{what}: there is nothing to compare {ours} with"),
    }
}

/// What lavaan calls a number. Paths from constructs without indicators are loadings there.
pub fn keys(of: &Param) -> Vec<String> {
    let both = |a: &String, b: &String| vec![format!("{a}~~{b}"), format!("{b}~~{a}")];
    match of {
        Param::Loading { construct, indicator } => vec![format!("{construct}=~{indicator}"), format!("{construct}~{indicator}")],
        Param::Path { from, to } => vec![format!("{to}~{from}"), format!("{from}=~{to}")],
        Param::Covariance { a, b } | Param::ErrorCovariance { a, b } => both(a, b),
        Param::Variance { construct } => vec![format!("{construct}~~{construct}")],
        Param::ErrorVariance { indicator } => vec![format!("{indicator}~~{indicator}")],
        Param::Mean { construct } => vec![format!("{construct}~1")],
        Param::Intercept { indicator } => vec![format!("{indicator}~1")],
    }
}
