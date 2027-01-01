//! The reports of the methods that build on PLS-SEM, for the simulated survey.

mod common;

use common::{dot, model, survey, table, value, whole};
use mimamsa_data::{Data, Progress, Rows};
use mimamsa_model::{Measurement, Model};
use mimamsa_report::{
    About, Cell, Chart, Chosen, Report, blindfold_report, components_report, excel, fimix_report, html, ipma_report, multigroup_report, permutation_report, pls_report, pos_report, predict_report,
    rows_for, tetrads_report, versus_report,
};
use mimamsa_stats::{
    Bootstrap, Estimate, Fimix, Mat, Permutation, Plan, Pls, Pos, Predict, Sample, blindfold, components, estimate, fimix, fit, ipma, multigroup, permute, pos, predict, predict_both, tetrads,
};

/// What every report is made from.
struct Given {
    data: Data,
    model: Model,
    plan: Plan,
    how: Pls,
    sample: Sample,
    e: Estimate,
}

fn go() -> Progress {
    Progress::default()
}

fn about() -> About {
    About { model_name: "Loyalty".into(), data_name: "Survey".into(), group: None }
}

fn given(change: impl FnOnce(&mut Model)) -> Given {
    let (data, how, mut model) = (survey(), Pls::default(), model());
    change(&mut model);
    let plan = Plan::new(&model).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, how.missing, &go()).unwrap();
    let e = estimate(&plan, &sample, &how).unwrap();
    Given { data, model, plan, how, sample, e }
}

/// A report that is complete, and that files can be made from.
fn right(r: &Report) {
    whole(r);
    let mut names: Vec<(&str, &str)> = r.sections.iter().flat_map(|s| s.charts.iter().map(move |c| (s.title.as_str(), c.title()))).collect();
    let charts = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), charts, "charts of a section have different titles: {names:?}");
    for s in &r.sections {
        let mut titles: Vec<&str> = s.tables.iter().map(|t| t.title.as_str()).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), s.tables.len(), "tables of {} have different titles", s.title);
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

fn cell<'a>(r: &'a Report, section: &str, title: &str, row: &str, column: &str) -> &'a Option<Cell> {
    let t = table(r, section, title);
    let at = t.columns.iter().position(|c| c.title == column).unwrap_or_else(|| panic!("no column {column}"));
    &t.rows.iter().find(|r| r.name == row).unwrap_or_else(|| panic!("no row {row}")).cells[at]
}

#[test]
fn predictions_say_how_strong_they_are() {
    let g = given(|_| {});
    let settings = Predict { repeats: 2, ..Predict::default() };
    let p = predict(&g.plan, &g.sample, &g.how, &settings, 3, &go()).unwrap();
    let r = predict_report(&about(), &g.model, &g.plan, &g.sample, &g.how, &settings, &g.e, &p);
    right(&r);
    let errors = table(&r, "Indicator predictions", "Errors of predictions");
    assert_eq!(errors.rows.len(), 10);
    let (pls, lm) = (value(errors, "LOY1", "PLS-SEM RMSE"), value(errors, "LOY1", "LM RMSE"));
    assert!((value(errors, "LOY1", "PLS-SEM less LM, RMSE") - (pls - lm)).abs() < 1e-12);
    assert!(matches!(cell(&r, "Indicator predictions", "Predictive power", "LOY", "Predictive power"), Some(Cell::Text(t)) if !t.is_empty()));
    assert_eq!(table(&r, "Predictive ability test (CVPAT)", "PLS-SEM against the average answer").rows.last().unwrap().name, "Overall");

    let other = given(|m| m.connect("PRICE", "TRUST").unwrap());
    let v = predict_both([&g.plan, &other.plan], &g.sample, &g.plan.variables, &g.how, &settings, 3, &go()).unwrap();
    let r = versus_report(&about(), &g.model, "With price", [&g.plan, &other.plan], &g.sample, &g.how, &settings, [&g.e, &other.e], &v);
    right(&r);
    let bic = table(&r, "Model selection", "BIC");
    assert!((value(bic, "TRUST", "Akaike weight, Loyalty") + value(bic, "TRUST", "Akaike weight, With price") - 1.0).abs() < 1e-12);
    assert!((value(bic, "LOY", "BIC, Loyalty") - value(bic, "LOY", "BIC, With price")).abs() < 0.5, "both explain LOY in the same way");
}

#[test]
fn groups_stand_beside_each_other() {
    let g = given(|m| drop(m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap()));
    let first: Vec<bool> = (0..g.sample.cases).map(|i| i % 3 == 0).collect();
    let groups = ["Loyal".to_string(), "Others".to_string()];
    let settings = Permutation { samples: 60, complete: true, ..Permutation::default() };
    let p = permute(&g.plan, &g.sample, &g.how, &first, &settings, 5, &go()).unwrap();
    let r = permutation_report(&about(), &g.model, &g.plan, &g.sample, &g.how, &groups, &settings, &g.e, &p);
    right(&r);
    assert!(r.notes.iter().any(|n| n.contains("mean of both groups together")), "{:?}", r.notes);
    assert_eq!(table(&r, "Measurement invariance (MICOM)", "Measurement invariance").rows.len(), 6);
    let paths = table(&r, "Path coefficients", "Path coefficients");
    let (a, b) = (value(paths, "SAT → LOY", "Original (Loyal)"), value(paths, "SAT → LOY", "Original (Others)"));
    assert!((value(paths, "SAT → LOY", "Original difference") - (a - b)).abs() < 1e-9);
    let Chart::Groups { names, bars, .. } = &r.section("Path coefficients").unwrap().charts[0] else { panic!("the groups aren't drawn") };
    assert_eq!((names.as_slice(), bars.len()), (groups.as_slice(), paths.rows.len()));
    // On the model, each path has its difference and how sure that is.
    assert!(r.numbers(Chosen::FIRST, 3).paths[4].ends_with(')'), "{:?}", r.numbers(Chosen::FIRST, 3).paths);

    let rows = |first: bool| Rows::These(std::sync::Arc::new((0..g.data.rows as u32).filter(|i| (i % 3 == 0) == first).collect()));
    let samples = [true, false].map(|f| Sample::new(&g.data, &rows(f), &g.plan.variables, g.how.missing, &go()).unwrap());
    let settings = Bootstrap { samples: 100, ..Bootstrap::default() };
    let m = multigroup(&g.plan, [&samples[0], &samples[1]], &g.how, &settings, 5, &go()).unwrap();
    let r = multigroup_report(&about(), &g.model, &g.plan, [&samples[0], &samples[1]], &g.how, &groups, &settings, &m);
    right(&r);
    let titles: Vec<&str> = r.section("Path coefficients").unwrap().tables.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Bootstrap MGA", "Parametric test", "Welch-Satterthwaite test", "Bootstrapping of Loyal", "Bootstrapping of Others"]);
    assert!(matches!(cell(&r, "Settings", "Settings", "First group", "Value"), Some(Cell::Text(t)) if t == "Loyal (167 rows)"));
    assert!(table(&r, "Settings", "Settings").rows.iter().any(|row| row.name == "Rows" && row.cells[0] == Cell::text("500")));
}

#[test]
fn segments_are_compared_with_everyone() {
    let g = given(|_| {});
    let settings = Fimix { segments: 4, starts: 3, ..Fimix::default() };
    let all = fimix(&g.plan, &g.sample, &g.how, &settings, 5, &go()).unwrap();
    let r = fimix_report(&about(), &g.model, &g.plan, &g.sample, &g.how, &settings, 5, &g.e, &all);
    right(&r);
    let numbers = r.segments[0].numbers(500);
    assert_eq!((r.segments.len(), r.segments[0].count), (3, 2));
    assert_eq!(numbers.iter().filter(|n| **n == 1.0).count(), all[1].sizes[0]);
    assert_eq!(r.sections.iter().map(|s| s.title.as_str()).take(4).collect::<Vec<_>>(), ["Number of segments", "2 segments", "3 segments", "4 segments"]);
    assert!((value(table(&r, "2 segments", "Path coefficients"), "SAT → LOY", "Everyone") - g.e.path(&g.plan, 3, 5)).abs() < 1e-9);
    assert!((r.section("3 segments").unwrap().charts.len(), r.section("4 segments").unwrap().charts.len()) == (1, 4));
    let settings = Pos { starts: 2, depth: Some(20), ..Pos::default() };
    let p = pos(&g.plan, &g.sample, &g.how, &settings, 5, &go()).unwrap();
    let r = pos_report(&about(), &g.model, &g.plan, &g.sample, &g.how, &settings, 5, &p);
    right(&r);
    assert!((value(table(&r, "Path coefficients", "Path coefficients"), "SAT → LOY", "Everyone") - g.e.path(&g.plan, 3, 5)).abs() < 1e-9);
    assert_eq!(r.marks.paths.len(), 3, "numbers of everyone and of both segments can stand on the model");
}

#[test]
fn what_matters_is_on_a_map() {
    let g = given(|_| {});
    let ranges = vec![[1.0, 7.0]; g.plan.variables.len()];
    let i = ipma(&g.plan, &g.sample, &g.how, &ranges).unwrap();
    let all = ipma_report(&about(), &g.model, &g.plan, &g.sample, &g.how, 5, false, &ranges, &i);
    right(&all);
    let map = table(&all, "Importance-performance map", "Constructs");
    assert_eq!(map.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["QUAL", "PRICE", "TRUST", "SAT", "SWITCH"]);
    let direct = ipma_report(&about(), &g.model, &g.plan, &g.sample, &g.how, 5, true, &ranges, &i);
    right(&direct);
    assert_eq!(table(&direct, "Importance-performance map", "Constructs").rows.len(), 3);
    // The indicators of a construct add up to what it matters itself.
    let items = table(&all, "Importance-performance map", "Indicators");
    let sum: f64 = ["SAT1", "SAT2", "SAT3"].iter().map(|name| value(items, name, "Importance")).sum();
    assert!((sum - value(map, "SAT", "Importance")).abs() < 1e-9);
}

#[test]
fn other_tests_have_reports() {
    let g = given(|_| {});
    let settings = Bootstrap { samples: 200, level: 0.1, ..Bootstrap::default() };
    let all = tetrads(&g.plan, &g.sample, &settings, 5, &go()).unwrap();
    let r = tetrads_report(&about(), &g.model, &g.plan, &g.sample, &settings, 5, &g.e, &all);
    right(&r);
    assert!(r.notes[0].starts_with("PRICE, TRUST, SAT and SWITCH were left out"), "{:?}", r.notes);
    assert_eq!(table(&r, "Tetrads of LOY", "Tetrads").rows[0].name, "LOY1, LOY2, LOY3, LOY4");

    let whole = components(&g.sample.correlations, None).unwrap();
    let own = g.plan.items.iter().map(|items| components(&Mat::from_fn(items.len(), items.len(), |i, j| g.sample.correlations[(items[i], items[j])]), Some(1)).ok()).collect::<Vec<_>>();
    let r = components_report(&about(), &g.model, &g.plan, &g.sample, None, &whole, &own);
    right(&r);
    let values = table(&r, "Components", "Eigenvalues");
    assert!((value(values, "20", "Added up (%)") - 100.0).abs() < 1e-9);
    assert!(matches!(cell(&r, "One thing for each construct", "Components of each construct", "QUAL", "One thing"), Some(Cell::Text(t)) if t == "Yes"));

    let filled = blindfold(&g.plan, &g.sample, &g.how, 7, &go()).unwrap();
    let r = blindfold_report(&about(), &g.model, &g.plan, &g.sample, &g.how, 7, &g.e, &filled);
    right(&r);
    assert!(value(table(&r, "Cross-validated redundancy", "Cross-validated redundancy"), "SAT", "Q² (=1−SSE/SSO)") > 0.0);
}

fn pls(g: &Given) -> Report {
    pls_report(&about(), &g.model, &g.plan, &g.sample, &g.how, &g.e, &fit(&g.plan, &g.e, &g.sample.correlations, g.sample.cases), None)
}

#[test]
fn a_report_says_how_many_rows_it_takes() {
    assert_eq!((rows_for(0.2), rows_for(-0.1), rows_for(0.05)), (155.0, 619.0, 2473.0));
    let g = given(|_| {});
    let r = pls(&g);
    right(&r);
    let path = g.e.path(&g.plan, 3, 5);
    assert!((value(table(&r, "Sample size", "Rows needed"), "SAT → LOY", "Rows needed") - rows_for(path)).abs() < 1e-9);
    assert_eq!(table(&r, "Endogeneity", "Are the scores normally distributed?").rows.len(), 5, "LOY has no path to anything");
}

#[test]
fn copulas_and_higher_orders_have_their_sections() {
    let g = given(|m| m.set_copula("SAT", "LOY", true).unwrap());
    let r = pls(&g);
    right(&r);
    let copula = table(&r, "Endogeneity", "Gaussian copulas");
    assert!(value(copula, "SAT → LOY", "Copula").abs() < 1.0 && copula.rows.len() == 1);
    assert!(table(&r, "Path coefficients", "Path coefficients").rows.iter().any(|row| row.name == "GC (SAT) → LOY"));
    assert!(r.section("Sample size").unwrap().tables[0].rows.iter().all(|row| !row.name.starts_with("GC")));

    let g = given(|m| {
        m.add_higher(Some("VALUE"), &["QUAL".into(), "TRUST".into()], Measurement::Reflective, None).unwrap();
    });
    let r = pls(&g);
    right(&r);
    let parts = table(&r, "Higher-order constructs", "Parts of higher-order constructs");
    assert_eq!(parts.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["VALUE → QUAL", "VALUE → TRUST"]);
    let ave = value(table(&r, "Higher-order constructs", "Reliability and validity"), "VALUE", "Average variance extracted (AVE)");
    let loadings = ["VALUE → QUAL", "VALUE → TRUST"].map(|name| value(parts, name, "Correlation"));
    assert!((ave - (loadings[0].powi(2) + loadings[1].powi(2)) / 2.0).abs() < 1e-9);
}
