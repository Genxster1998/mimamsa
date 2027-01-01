//! What several tests need: the survey, its model, and the right results.
#![allow(dead_code, reason = "no test needs all of it")]

use std::path::Path;

use mimamsa_data::{Data, Options, Progress, read};
use mimamsa_model::{Kind, Measurement, Model};
use serde_json::Value;

fn here(file: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
}

pub fn right(file: &str) -> Value {
    serde_json::from_slice(&std::fs::read(here("tests/right").join(file)).unwrap()).unwrap()
}

pub fn survey() -> Data {
    example("simulated-survey.csv")
}

pub fn example(file: &str) -> Data {
    match read(&here("../../examples").join(file), &Options::default(), &Progress::default()).unwrap() {
        mimamsa_data::Contents::Rows(data, _) => data,
        mimamsa_data::Contents::Matrix(..) => panic!("this isn't a table"),
    }
}

pub fn model(formative: &[&str]) -> Model {
    let mut m = Model::new(Kind::PlsSem);
    for (name, n) in [("QUAL", 4), ("PRICE", 3), ("TRUST", 3), ("SAT", 3), ("SWITCH", 3), ("LOY", 4)] {
        let items: Vec<String> = (1..=n).map(|i| format!("{name}{i}")).collect();
        m.add_construct(Some(name), &items, None).unwrap();
        if formative.contains(&name) {
            m.constructs.last_mut().unwrap().measurement = Measurement::Formative;
        }
    }
    for (from, to) in [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")] {
        m.connect(from, to).unwrap();
    }
    m
}

#[track_caller]
pub fn same(what: &str, ours: f64, right: &Value, off: f64) {
    match right.as_f64() {
        Some(right) => assert!((ours - right).abs() <= off, "{what}: {ours} isn't {right}"),
        None => panic!("{what}: there is nothing to compare {ours} with"),
    }
}
