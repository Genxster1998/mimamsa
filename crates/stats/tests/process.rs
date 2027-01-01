//! Compares mediation and moderation with what R finds. `scripts/test-process`
//! makes the file with the right numbers.

mod common;

use common::{model, right, same, survey};
use mimamsa_data::{Progress, Rows};
use mimamsa_model::{Ends, Kind, Model, Parts};
use mimamsa_stats::{Bootstrap, Metric, Part, Plan, Probe, Process, Processed, Robust, process};
use serde_json::Value as Json;

fn all(what: &str, ours: &[f64], right: &Json, off: f64) {
    let right = right.as_array().unwrap_or_else(|| panic!("there is nothing to compare {what} with"));
    assert_eq!(ours.len(), right.len(), "{what}: {ours:?}");
    for (i, (ours, right)) in ours.iter().zip(right).enumerate() {
        same(&format!("{what} {i}"), *ours, right, off * right.as_f64().unwrap().abs().max(1.0));
    }
}

fn run(model: &Model, how: &Process, samples: u32) -> Processed {
    let data = survey();
    let settings = Bootstrap { samples, ..Bootstrap::default() };
    process(model, &Plan::new(model).unwrap(), &data, &Rows::All(data.rows), how, &settings, 1, &Progress::default()).unwrap()
}

fn without(model: &mut Model, constructs: &[&str]) {
    model.remove(&Parts { constructs: constructs.iter().map(|c| c.to_string()).collect(), ..Parts::default() }).unwrap();
}

/// The regression of a construct.
fn equation(found: &Processed, name: &str, right: &Json) {
    let e = found.equations.iter().find(|e| found.names[e.construct] == name).unwrap();
    let list = |one: fn(&mimamsa_stats::Coefficient) -> f64| e.fit.coefficients.iter().map(one).collect::<Vec<_>>();
    all(name, &list(|c| c.value), &right["b"], 1e-9);
    all("se", &list(|c| c.error), &right["se"], 1e-9);
    all("p", &list(|c| c.p), &right["p"], 1e-9);
    same("r2", e.fit.r2, &right["r2"], 1e-9);
    same("f", e.fit.f, &right["f"], 1e-7);
}

fn slopes(found: &Processed, right: &Json) {
    let (ours, right) = (&found.slopes[0].places, right.as_array().unwrap());
    assert_eq!(ours.len(), right.len());
    for (ours, right) in ours.iter().map(|s| &s.effect).zip(right) {
        for (what, v) in [("value", ours.value), ("se", ours.error), ("p", ours.p), ("low", ours.interval[0]), ("high", ours.interval[1])] {
            same(what, v, &right[what], 1e-9);
        }
    }
}

fn adds(found: &Processed, name: &str, right: &Json) {
    let e = found.equations.iter().find(|e| found.names[e.construct] == name).unwrap();
    assert_eq!(e.changes.len(), 1, "only the largest product can be taken out on its own");
    same("r2 that it adds", e.changes[0].r2, &right["r2"], 1e-10);
    same("f of that", e.changes[0].test.value, &right["f"], 1e-8);
    same("p of that", e.changes[0].test.p, &right["p"], 1e-9);
}

fn way(found: &Processed, names: &[&str]) -> usize {
    found.ways.iter().position(|w| w.nodes.iter().map(|n| found.names[*n].as_str()).eq(names.iter().copied())).unwrap()
}

/// Where the tested effects of a way at some values of its moderators begin.
fn places(found: &Processed, way: usize) -> std::ops::Range<usize> {
    let before: usize = found.ways[..way].iter().map(|w| w.places.len()).sum();
    before..before + found.ways[way].places.len()
}

#[test]
fn a_moderated_mediation_is_that_of_r() {
    let right = &right("process.json")["second"];
    let mut m = model(&[]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let found = run(&m, &Process { controls: vec!["age".into()], ..Process::default() }, 10_000);
    same("rows", found.rows as f64, &right["n"], 0.0);
    for (name, key) in [("TRUST", "trust"), ("SAT", "sat"), ("LOY", "loy")] {
        equation(&found, name, &right[key]);
    }
    adds(&found, "LOY", &right["adds"]);
    slopes(&found, &right["slopes"]);
    // The line for a low moderator is as steep as the effect, and is right at the means.
    let low = &found.slopes[0].places[0];
    let [[x0, y0], [x1, y1]] = low.line.unwrap();
    assert!(((y1 - y0) / (x1 - x0) - low.effect.value).abs() < 1e-9 && y0 > 1.0 && y1 < 7.0);
    all("where it turns", &found.slopes[0].bounds.iter().map(|b| b[0]).collect::<Vec<_>>(), &serde_json::json!([right["turns"][0]]), 1e-8);
    assert_eq!((found.slopes[0].curve.len(), found.slopes[0].curve[0][0]), (41, 1.0));

    // The effects along the ways, with their bootstrap.
    let (at, pair) = (way(&found, &["QUAL", "SAT", "LOY"]), |from: &str, to: &str| found.pairs.iter().position(|p| found.names[p.from] == from && found.names[p.to] == to).unwrap());
    let index = found.indices.iter().position(|i| i.way == at).unwrap();
    let mut ours: Vec<_> = found.tested.part(Part::Conditional).unwrap()[places(&found, at)].iter().collect();
    ours.push(&found.tested.part(Part::Index).unwrap()[index]);
    ours.push(&found.tested.part(Part::Indirect).unwrap()[pair("QUAL", "LOY")]);
    ours.push(&found.tested.part(Part::Specific).unwrap()[way(&found, &["QUAL", "TRUST", "SAT"])]);
    all("effect", &ours.iter().map(|t| t.original).collect::<Vec<_>>(), &right["effects"], 1e-9);
    for (i, t) in ours.iter().enumerate() {
        let sd = right["deviations"][i].as_f64().unwrap();
        same("deviation", t.deviation, &right["deviations"][i], 0.04 * sd);
        for end in 0..2 {
            same("bound", t.interval[end], &right["bounds"][i][end], 0.12 * sd);
        }
    }
    // The same without the one thing that depends on nothing.
    let total = &found.tested.part(Part::Total).unwrap()[pair("QUAL", "TRUST")];
    same("direct effect only", total.original, &right["trust"]["b"][1], 1e-9);
    assert!(found.tested.part(Part::Indirect).unwrap()[pair("QUAL", "TRUST")].original.is_nan());
}

#[test]
fn two_groups_and_robust_errors_are_those_of_r() {
    let right = &right("process.json")["first"];
    let mut m = model(&[]);
    without(&mut m, &["PRICE", "SAT", "SWITCH"]);
    m.add_construct(Some("Kind"), &["customer".into()], None).unwrap();
    m.connect("QUAL", "LOY").unwrap();
    m.moderate("QUAL", "TRUST", &["Kind".into()]).unwrap();
    let found = run(&m, &Process { metric: Metric::MeanCentred, errors: Robust::Hc3, probe: Probe::Percentiles, ..Process::default() }, 500);
    equation(&found, "TRUST", &right["trust"]);
    equation(&found, "LOY", &right["loy"]);
    let adds = &found.equations.iter().find(|e| found.names[e.construct] == "TRUST").unwrap().changes[0];
    same("r2 that it adds", adds.r2, &right["adds"], 1e-10);
    slopes(&found, &right["slopes"]);
    assert!(found.slopes[0].bounds.is_empty() && found.slopes[0].curve.is_empty(), "there is nothing between two groups");
    let original = |part: Part| found.tested.part(part).unwrap().iter().map(|t| t.original).collect::<Vec<_>>();
    let at = way(&found, &["QUAL", "TRUST", "LOY"]);
    all("indirect effects", &original(Part::Conditional)[places(&found, at)], &right["indirect"], 1e-9);
    same("index", original(Part::Index)[0], &right["index"], 1e-10);
    let pair = found.pairs.iter().position(|p| found.names[p.from] == "QUAL" && found.names[p.to] == "LOY").unwrap();
    same("total", original(Part::Total)[pair], &right["total"], 1e-9);
}

#[test]
fn a_moderated_moderation_is_that_of_r() {
    let right = &right("process.json")["three"];
    let mut m = model(&[]);
    without(&mut m, &["TRUST"]);
    m.remove(&Parts { paths: vec![Ends { from: "SWITCH".into(), to: "LOY".into() }], ..Parts::default() }).unwrap();
    m.connect("SWITCH", "SAT").unwrap();
    for (from, by) in [("QUAL", vec!["PRICE"]), ("QUAL", vec!["SWITCH"]), ("PRICE", vec!["SWITCH"]), ("QUAL", vec!["PRICE", "SWITCH"])] {
        m.moderate(from, "SAT", &by.iter().map(|b| b.to_string()).collect::<Vec<_>>()).unwrap();
    }
    let found = run(&m, &Process { metric: Metric::Standardized, probe: Probe::Percentiles, ..Process::default() }, 500);
    equation(&found, "SAT", &right["sat"]);
    adds(&found, "SAT", &right["adds"]);
    slopes(&found, &right["slopes"]);
    let held = |which: usize| found.slopes[0].places.iter().map(|s| s.at[which].value).collect::<Vec<_>>();
    all("price", &held(0), &right["price"], 1e-9);
    all("switch", &held(1), &right["switch"], 1e-9);
    let at = way(&found, &["QUAL", "SAT", "LOY"]);
    let indices: Vec<usize> = (0..found.indices.len()).filter(|i| found.indices[*i].way == at).collect();
    assert_eq!(indices.len(), 7, "that of both moderators together, and of each where the other is held");
    assert!(found.indices[indices[0]].by.len() == 2 && found.indices[indices[0]].held.is_none());
    let (index, effects) = (found.tested.part(Part::Index).unwrap(), found.tested.part(Part::Conditional).unwrap());
    same("index", index[indices[0]].original, &right["index"], 1e-10);
    // Of one moderator, by how the effect changes with it while the other stays.
    let before: usize = found.ways[..at].iter().map(|w| w.places.len()).sum();
    let way = &found.ways[at];
    for i in &indices[1..] {
        let one = &found.indices[*i];
        let (other, held) = one.held.as_ref().unwrap();
        let place = |m: usize| way.moderators.iter().position(|w| *w == m).unwrap();
        let places: Vec<(f64, f64)> = (0..way.places.len()).filter(|p| way.places[*p][place(*other)] == *held).map(|p| (way.places[p][place(one.by[0])].value, effects[before + p].original)).collect();
        let (low, high) = (places[0], places[places.len() - 1]);
        let rise = (high.1 - low.1) / (high.0 - low.0);
        assert!((rise - index[*i].original).abs() < 1e-10, "{one:?}: {rise} and {}", index[*i].original);
    }
}

#[test]
fn copulas_are_those_of_r() {
    let right = &right("process.json")["copulas"];
    let mut m = model(&[]);
    for from in ["TRUST", "SAT"] {
        m.set_copula(from, "LOY", true).unwrap();
    }
    let found = run(&m, &Process { metric: Metric::Unstandardized, controls: vec!["age".into()], ..Process::default() }, 300);
    let loyalty = found.equations.iter().find(|e| found.names[e.construct] == "LOY").unwrap();
    let names: Vec<&str> = loyalty.terms.iter().map(|t| found.names[*t].as_str()).collect();
    for (at, ours) in names.iter().enumerate() {
        let theirs = ["TRUST", "SAT", "SWITCH", "age", "GC (TRUST)", "GC (SAT)"].iter().position(|n| n == ours).unwrap() + 1;
        let c = loyalty.fit.coefficients[at + 1];
        for (what, value) in [("b", c.value), ("se", c.error), ("p", c.p)] {
            same(&format!("{what} of {ours}"), value, &right["loy"][what][theirs], 1e-8);
        }
    }
    same("r2", loyalty.fit.r2, &right["loy"]["r2"], 1e-9);
    // Only what the copulas lead to has them.
    assert!(found.equations.iter().all(|e| e.terms.iter().filter(|t| found.names[**t].starts_with("GC")).count() == if e.construct == loyalty.construct { 2 } else { 0 }));
    let paths = found.tested.part(Part::Paths).unwrap();
    assert!(paths.iter().all(|t| t.deviation > 0.0 && (t.mean - t.original).abs() < t.deviation), "{paths:?}");
    assert_eq!(found.normality.len(), 2);
}

#[test]
fn threads_change_nothing_and_problems_are_said() {
    let mut m = model(&[]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let once = || run(&m, &Process::default(), 300).tested.part(Part::Specific).unwrap().to_vec();
    let alone = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(once);
    assert_eq!(once(), alone);

    let data = survey();
    let fails = |m: &Model, controls: &[&str]| {
        let how = Process { controls: controls.iter().map(|c| c.to_string()).collect(), ..Process::default() };
        process(m, &Plan::new(m).unwrap(), &data, &Rows::All(data.rows), &how, &Bootstrap::default(), 1, &Progress::default()).err().unwrap()
    };
    assert!(fails(&m, &["SAT1"]).contains("SAT1 is in the model already"));
    assert!(fails(&m, &["nobody"]).contains("nobody"));
    let mut alone = Model::new(Kind::PlsSem);
    alone.add_construct(Some("A"), &["SAT1".into()], None).unwrap();
    assert!(fails(&alone, &[]).contains("no paths"));
}
