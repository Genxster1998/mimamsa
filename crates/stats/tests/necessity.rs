//! Compares necessary condition analyses with what the R package NCA finds.
//! `scripts/test-necessity` makes the file with the right numbers.

mod common;

use common::{right, same, survey};
use mimamsa_data::{Column, Data, Progress, Rows, Variable};
use mimamsa_stats::{Necessity, Needed, Scope, necessity};
use serde_json::Value as Json;

/// Averages of several answers, in rows that have all of them.
fn averages(range: Option<f64>) -> Data {
    let data = survey();
    let of = |names: &[&str]| {
        let all: Vec<_> = names.iter().map(|n| data.answers(data.find(n).unwrap())).collect();
        (0..data.rows).map(|row| all.iter().map(|a| a.number(row)).sum::<f64>() / all.len() as f64).collect::<Vec<f64>>()
    };
    let columns = [("LOY", of(&["LOY1", "LOY2", "LOY3", "LOY4"])), ("QUAL", of(&["QUAL1", "QUAL2", "QUAL3", "QUAL4"])), ("SAT", of(&["SAT1", "SAT2", "SAT3"])), ("age", of(&["age"]))];
    let variable = |name: &str| Variable { min: range.map(|_| 1.0), max: range, ..Variable::new(name) };
    Data { rows: data.rows, variables: columns.iter().map(|(n, _)| variable(n)).collect(), columns: columns.iter().map(|(_, v)| Column::from_numbers(v)).collect() }
}

fn needed(what: &str, ours: &[Needed], right: &Json) {
    let right = right.as_array().unwrap();
    assert_eq!(ours.len(), right.len());
    for (i, (ours, right)) in ours.iter().zip(right).enumerate() {
        match (ours, right.as_str()) {
            (Needed::Nothing, Some("nothing")) | (Needed::Never, Some("never")) => {}
            (Needed::AtLeast(v), None) => same(&format!("{what} at {i}"), *v, right, 1e-9),
            _ => panic!("{what} at {i}: {ours:?} isn't {right}"),
        }
    }
}

#[test]
fn necessary_conditions_are_those_of_r() {
    let all = right("necessity.json");
    let go = Progress::default();
    for (name, scope, names) in [("seen", Scope::Observed, vec!["QUAL", "SAT", "age"]), ("possible", Scope::Possible, vec!["QUAL", "SAT"])] {
        let data = averages((scope == Scope::Possible).then_some(7.0));
        let how = Necessity { dependent: "LOY".into(), independent: names.iter().map(|n| n.to_string()).collect(), scope, permutations: if name == "seen" { 2000 } else { 0 }, ..Necessity::default() };
        let found = necessity(&data, &Rows::All(data.rows), &how, 3, &go).unwrap();
        for c in &found.conditions {
            for (kind, ours) in ["ce", "cr"].iter().zip(&c.ceilings) {
                let right = &all[name][&c.name][kind];
                let what = format!("{name} {} {kind}", c.name);
                // The package rounds what it writes down.
                same(&format!("{what} effect"), ours.effect, &right["effect"], 6e-4);
                same(&format!("{what} zone"), ours.zone, &right["zone"], 6e-4);
                same(&format!("{what} accuracy"), ours.accuracy, &right["accuracy"], 0.06);
                same(&format!("{what} above"), ours.above as f64, &right["above"], 0.0);
                needed(&what, &ours.needed, &right["needed"]);
                if let Some(p) = ours.p {
                    same(&format!("{what} p"), p, &right["p"], 0.03);
                }
            }
        }
    }
}

#[test]
fn effects_without_extreme_rows_are_those_of_r() {
    let (data, right) = (averages(None), right("necessity.json"));
    let how = Necessity { dependent: "LOY".into(), independent: vec!["QUAL".into(), "SAT".into(), "age".into()], permutations: 0, ..Necessity::default() };
    let found = necessity(&data, &Rows::All(data.rows), &how, 3, &Progress::default()).unwrap();
    let (first, all) = (&found.conditions[0], right["without"].as_array().unwrap());
    assert_eq!(first.sensitivity.len(), all.len());
    for (ours, right) in first.sensitivity.iter().zip(all) {
        same("rows", (found.rows - ours.left_out) as f64, &right["rows"], 0.0);
        same("effect", ours.effect, &right["effect"], 6e-4);
    }
    assert_eq!((first.sensitivity[0].effect, first.sensitivity[0].benchmark), (first.ceilings[0].effect, 0.0));
}

#[test]
fn shuffling_doesnt_depend_on_threads() {
    let data = averages(None);
    let how = Necessity { dependent: "LOY".into(), independent: vec!["QUAL".into()], permutations: 500, ..Necessity::default() };
    let run = || format!("{:?}", necessity(&data, &Rows::All(data.rows), &how, 3, &Progress::default()).unwrap());
    assert_eq!(rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(run), run());
}
