//! The reports about several groups, measurement invariance and two models of
//! CB-SEM, for the simulated survey.

mod common;

use std::sync::Arc;

use common::{dot, model, survey, table, value, whole};
use mimamsa_data::{Progress, Rows};
use mimamsa_model::{Kind, Measurement, Model, Param};
use mimamsa_report::{About, Cell, Chart, Chosen, Report, cb_groups_report, cbsem_report, excel, fit_report, html, invariance_report};
use mimamsa_stats::{Alike, CbSem, Estimator, Layout, Level, Sample, compare_cb, estimate_cb, estimate_cb_groups, invariance};

fn go() -> Progress {
    Progress::default()
}

fn about() -> About {
    About { model_name: "Theory".into(), data_name: "Survey".into(), group: None }
}

fn theory() -> Model {
    let mut m = model();
    m.set_kind(Kind::CbSem);
    m.constructs[1].measurement = Measurement::Reflective;
    m
}

fn names(n: usize) -> Vec<String> {
    ["First", "Second", "Third"][..n].iter().map(|n| (*n).to_string()).collect()
}

/// Every so many rows belong to another group.
fn samples(layout: &Layout, how: &CbSem, groups: usize) -> Vec<Sample> {
    let data = survey();
    let rows: Vec<Rows> = (0..groups).map(|g| Rows::These(Arc::new((0..data.rows as u32).filter(|i| *i as usize % groups == g).collect()))).collect();
    let data = layout.data(&data, &rows, how.missing, &go()).unwrap();
    rows.iter().map(|rows| Sample::new(&data, rows, &layout.variables, how.missing, &go()).unwrap()).collect()
}

/// A report that is complete, and that files can be made from.
fn right(r: &Report) {
    whole(r);
    for s in &r.sections {
        let mut all: Vec<&str> = s.tables.iter().map(|t| t.title.as_str()).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), s.tables.len(), "tables of {} have different titles", s.title);
        for c in &s.charts {
            let svg = c.svg(600.0, 3);
            assert!(!svg.contains("NaN") && !svg.contains("inf"), "{} in {}", c.title(), s.title);
        }
    }
    assert!(r.notes.iter().all(|n| n.ends_with(['.', '!'])), "{:?}", r.notes);
    let page = html(r, Chosen::FIRST, 3, "Made by a test", "");
    assert!(r.sections.iter().all(|s| page.contains(&s.title)) && !page.contains("NaN"));
    assert!(excel(r, Chosen::FIRST, 3, "Made by a test", &dot).unwrap().len() > 1000);
}

fn grouped(m: &Model, how: &CbSem, alike: &Alike, groups: usize) -> Report {
    let layouts = Layout::alike(m, how, groups, alike).unwrap();
    let samples = samples(&layouts[0], how, groups);
    let found = estimate_cb_groups(&layouts, &samples, how, &go()).unwrap();
    let equal = estimate_cb_groups(&Layout::alike(m, how, groups, &Alike { paths: true, ..alike.clone() }).unwrap(), &samples, how, &go()).unwrap();
    let paths = found.fit.against(&equal.fit);
    cb_groups_report(&about(), m, &layouts, &samples, how, alike, &names(groups), &found, paths.as_ref())
}

#[test]
fn two_groups_stand_beside_each_other() {
    let alike = Alike { level: Level::Strong, except: vec![Param::Intercept { indicator: "SAT2".into() }], ..Alike::default() };
    let r = grouped(&theory(), &CbSem::default(), &alike, 2);
    right(&r);
    let paths = table(&r, "Path coefficients", "Path coefficients: each group");
    let apart = table(&r, "Path coefficients", "Path coefficients: First less Second");
    let (a, b) = (value(paths, "SAT → LOY", "Unstandardized (First)"), value(paths, "SAT → LOY", "Unstandardized (Second)"));
    assert!((value(apart, "SAT → LOY", "Difference") - (a - b)).abs() < 1e-12);
    assert_eq!(value(table(&r, "Path coefficients", "All paths at once"), "The same in all groups", "Degrees of freedom"), 7.0);
    let Chart::Groups { names: drawn, bars, .. } = &r.section("Path coefficients").unwrap().charts[0] else { panic!("the groups aren't drawn") };
    assert_eq!((drawn.as_slice(), bars.len()), (names(2).as_slice(), 7));
    // What is equal has no difference to test.
    let loadings = table(&r, "Outer loadings", "Outer loadings: First less Second");
    let row = loadings.rows.iter().find(|row| row.name == "SAT2 ← SAT").unwrap();
    assert_eq!((row.cells[0].clone(), row.cells[3].clone()), (Some(Cell::Number(0.0)), None), "{row:?}");
    // The differences and how sure they are stand on the model first.
    let drawn = r.numbers(Chosen::FIRST, 3);
    assert!(drawn.paths[4].ends_with(')'), "{:?}", drawn.paths);
    assert!(drawn.arms.iter().flatten().all(String::is_empty), "loadings are equal: {:?}", drawn.arms);
    let same = grouped(&theory(), &CbSem::default(), &Alike { paths: true, ..alike }, 2).numbers(Chosen::FIRST, 3);
    assert!(same.paths.iter().chain(same.arms.iter().flatten()).all(|n| !n.is_empty()), "then the numbers themselves are shown: {same:?}");
    let used = table(&r, "Settings", "Settings");
    let of = |name: &str| used.rows.iter().find(|row| row.name == name).unwrap_or_else(|| panic!("no {name} in {used:?}")).cells[0].clone();
    assert_eq!((of("Equal in all groups"), of("Rows")), (Cell::text("Loadings and intercepts"), Cell::text("500")));
    assert!(matches!(of("Differ all the same"), Some(Cell::Text(t)) if t.contains("SAT2")));
}

#[test]
fn three_groups_are_compared_in_pairs() {
    let mut m = theory();
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let r = grouped(&m, &CbSem { estimator: Estimator::Mlr, ..CbSem::default() }, &Alike { level: Level::Weak, ..Alike::default() }, 3);
    right(&r);
    let titles: Vec<&str> = r.section("Path coefficients").unwrap().tables.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Path coefficients: each group", "Path coefficients: First less Second", "Path coefficients: First less Third", "Path coefficients: Second less Third", "All paths at once"]);
    assert_eq!(table(&r, "Simple slopes", "Simple slopes: each group").rows.len(), 4);
    assert_eq!(table(&r, "Model fit", "By group").rows.len(), 3);
    assert!(table(&r, "Reliability and validity", "Cronbach's alpha (standardized)").rows.iter().all(|row| !row.name.contains('×')), "products aren't measured");
    assert!(r.notes.iter().any(|n| n.starts_with("Third: ")), "{:?}", r.notes);
}

#[test]
fn each_step_of_invariance_is_judged() {
    let (m, how) = (theory(), CbSem { measurement_only: true, ..CbSem::default() });
    for steps in [&Level::BASIC[..], &Level::STRICT] {
        let layouts = Layout::alike(&m, &how, 2, &Alike::default()).unwrap();
        let samples = samples(&layouts[0], &how, 2);
        let found = invariance(&m, &samples, &how, steps, &[], &go()).unwrap();
        let r = invariance_report(&about(), &m, &samples, &how, &[], &names(2), &found);
        right(&r);
        assert_eq!(table(&r, "Measurement invariance", "Steps").rows.len(), steps.len());
        let each = table(&r, "Measurement invariance", "Each step after the one before");
        assert_eq!((each.rows.len(), each.rows[0].name.as_str()), (steps.len() - 1, "Weak after configural"));
        // Groups by turns can't differ by much.
        assert!(matches!(&each.rows[0].cells[1], Some(Cell::Text(t)) if t == "Holds"), "{:?}", each.rows[0]);
        assert_eq!(table(&r, "Means of constructs", "Means of constructs").rows.len(), 6);
        assert!(r.notes[0].starts_with("By "), "{:?}", r.notes);
    }
}

#[test]
fn two_models_of_the_same_answers_are_compared() {
    let (m, how) = (theory(), CbSem::default());
    let data = survey();
    let against = |other: &Model, how: &CbSem| {
        let layouts = [&m, other].map(|m| Layout::new(m, how).unwrap());
        let samples = [0, 1].map(|i| Sample::new(&data, &Rows::All(data.rows), &layouts[i].variables, how.missing, &go()).unwrap());
        let found = compare_cb([&layouts[0], &layouts[1]], [&samples[0], &samples[1]], how, &go()).unwrap();
        let r = fit_report(&about(), [&m, other], "Another", [&layouts[0], &layouts[1]], &samples[0], how, &found);
        right(&r);
        r
    };
    let tested = |r: &Report| r.sections[0].tables.iter().any(|t| t.title == "Chi-square difference test");

    let mut simpler = m.clone();
    simpler.paths.retain(|p| (p.from.as_str(), p.to.as_str()) != ("TRUST", "LOY"));
    let r = against(&simpler, &how);
    assert!(tested(&r) && r.notes[0].contains("Theory is the better model"), "{:?}", r.notes);
    let fit = table(&r, "Which model fits better", "Fit of both models");
    assert!((value(fit, "BIC", "Difference") - (value(fit, "BIC", "Another") - value(fit, "BIC", "Theory"))).abs() < 1e-9);
    let paths = table(&r, "Path coefficients", "Path coefficients");
    assert!(paths.rows.iter().any(|row| row.name == "TRUST → LOY" && row.cells[0].is_some() && row.cells[2].is_none()), "{paths:?}");

    // Scaled, with a factor of its own.
    let r = against(&simpler, &CbSem { estimator: Estimator::Mlm, ..CbSem::default() });
    assert!(value(table(&r, "Which model fits better", "Chi-square difference test"), "Another against Theory", "Scaling factor") > 0.5);

    // One path less and another one more.
    let mut apart = simpler.clone();
    apart.connect("PRICE", "LOY").unwrap();
    let r = against(&apart, &how);
    assert!(!tested(&r) && r.notes[0].contains("Neither model is a special case"), "{:?}", r.notes);
}

#[test]
fn moderated_and_robust_results_have_a_report() {
    let mut m = theory();
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    for estimator in Estimator::ALL {
        let how = CbSem { estimator, ..CbSem::default() };
        let layout = Layout::new(&m, &how).unwrap();
        let data = survey();
        let all = [Rows::All(data.rows)];
        let data = layout.data(&data, &all, how.missing, &go()).unwrap();
        let sample = Sample::new(&data, &all[0], &layout.variables, how.missing, &go()).unwrap();
        // Here, each indicator is multiplied with each other.
        let e = match estimate_cb(&layout, &sample, &how, &go()) {
            Ok(e) => e,
            Err(problem) => {
                assert!(estimator == Estimator::Wls && problem.contains("with moderators"), "{estimator:?}: {problem}");
                continue;
            }
        };
        let r = cbsem_report(&about(), &m, &layout, &sample, &how, &e);
        right(&r);
        let slopes = |title| table(&r, "Simple slopes", title).rows.len();
        assert_eq!((slopes("Interaction effects"), slopes("Conditional direct effects")), (1, 3), "{estimator:?}");
        assert!(value(table(&r, "Path coefficients", "Path coefficients"), "SAT × SWITCH → LOY", "Unstandardized") < 0.0, "{estimator:?}");
        assert!(matches!(&table(&r, "Settings", "Settings").rows.iter().find(|row| row.name == "Estimator").unwrap().cells[0], Some(Cell::Text(t)) if t.contains(estimator.short())));
    }
}
