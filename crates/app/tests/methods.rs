//! Descriptions, tests of means, analyses of variance, factor analyses and
//! panel regressions, run through commands as AI does. The right numbers are
//! those of R, as in `crates/stats/tests/right`.

mod common;

use common::{Run, near};
use serde_json::{Value, json};

fn survey() -> Run {
    let mut run = Run::example();
    run.ask("open_data", json!({ "data": "Simulated survey" }));
    run
}

/// Made-up companies over some years.
fn companies() -> Run {
    let mut run = Run::example();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/simulated-panel.csv");
    run.long("import_data", json!({ "path": file, "name": "Companies" }));
    run.ask("open_data", json!({ "data": "Companies" }));
    run
}

const SCALE: [&str; 11] = ["QUAL1", "QUAL2", "QUAL3", "QUAL4", "TRUST1", "TRUST2", "TRUST3", "LOY1", "LOY2", "LOY3", "LOY4"];

fn panel() -> Value {
    json!({ "unit": "company", "time": "year", "dependent": "sales", "independent": ["advertising", "price", "staff"], "categories": ["industry"] })
}

/// Everything in the results in front, and that nothing in it is empty.
fn whole(run: &mut Run) -> Vec<Value> {
    let first = run.ask("read_results", json!({}));
    let shown = first["sections"].as_array().unwrap().iter().map(|s| s["title"].clone());
    let titles: Vec<Value> = shown.chain(first["others"].as_array().unwrap().iter().cloned()).collect();
    let read = run.ask("read_results", json!({ "sections": titles }));
    let sections = read["sections"].as_array().unwrap().clone();
    for s in &sections {
        for t in s["tables"].as_array().unwrap() {
            let rows = t["rows"].as_array().unwrap();
            assert!(!rows.is_empty(), "{}: {} is empty", s["title"], t["title"]);
            let wide = t["columns"].as_array().unwrap().len();
            assert!(rows.iter().all(|r| r["cells"].as_array().unwrap().len() == wide), "{}: {} has rows of another width", s["title"], t["title"]);
        }
    }
    sections
}

#[test]
fn variables_are_described_and_counted() {
    let mut run = survey();
    let done = run.long("summarize_variables", json!({ "variables": ["age", "QUAL1"] }));
    assert_eq!(done["name"], "Descriptive statistics of age and QUAL1");
    near(run.number(None, ["Descriptive statistics", "Middle and spread", "age", "Standard deviation"]), 12.4334438129627, 1e-8);
    near(run.number(None, ["Normal distribution", "Shape and tests", "age", "Shapiro–Wilk W"]), 0.989898255363239, 1e-7);
    whole(&mut run);
    run.long("summarize_variables", json!({ "data": "Simulated survey", "variables": ["age", "QUAL1"], "by": "region" }));
    whole(&mut run);

    let done = run.long("tabulate_values", json!({ "data": "Simulated survey", "variables": ["customer", "QUAL1"] }));
    assert_eq!(done["method"], "Frequencies");
    let all = whole(&mut run);
    let table = &all[1]["tables"][0];
    let sum: f64 = table["rows"].as_array().unwrap().iter().filter(|r| r["name"] != "All rows").map(|r| r["cells"][0].as_f64().unwrap()).sum();
    near(sum, 500.0, 0.0);
    assert!(run.fails("tabulate_values", json!({ "variables": [] })).starts_with("Choose"));
}

#[test]
fn groups_and_pairs_are_compared() {
    let mut run = survey();
    let done = run.long("compare_means", json!({ "variables": ["SAT1"], "by": "customer" }));
    assert_eq!(done["name"], "T-tests of SAT1 by customer");
    near(run.number(None, ["T-tests", "Welch's t-test", "SAT1", "P value"]), 0.284837010022851, 1e-8);
    near(run.number(None, ["Effect sizes", "Cohen's d", "SAT1", "Cohen's d"]), -0.0962147997903867, 1e-8);
    whole(&mut run);
    run.long("compare_means", json!({ "data": "Simulated survey", "against": "pairs", "variables": ["QUAL1", "QUAL2"] }));
    assert!(run.number(None, ["T-tests", "Paired t-tests", "QUAL1 − QUAL2", "P value"]) < 0.05);
    whole(&mut run);
    run.long("compare_means", json!({ "data": "Simulated survey", "against": "value", "variables": ["SAT1", "LOY1"], "value": 4 }));
    whole(&mut run);
    // There are four regions, so two of them have to be named.
    let all = run.fails("compare_means", json!({ "data": "Simulated survey", "variables": ["SAT1"], "by": "region" }));
    assert!(all.contains("region"), "{all}");
    run.long("compare_means", json!({ "data": "Simulated survey", "variables": ["SAT1"], "by": "region", "first": 1, "second": 3 }));
    assert!(run.fails("compare_means", json!({ "data": "Simulated survey", "variables": ["SAT1"] })).starts_with("Choose"));
}

#[test]
fn two_variables_are_crossed_and_correlated() {
    let mut run = survey();
    let done = run.long("cross_tabulate", json!({ "rows": "region", "columns": "QUAL1" }));
    assert_eq!(done["name"], "Crosstab of region and QUAL1");
    near(run.number(None, ["Tests", "Tests", "Pearson's chi²", "P value"]), 0.190953675838486, 1e-8);
    near(run.number(None, ["Strength", "For any values", "Cramér's V", "Value"]), 0.123926374795845, 1e-8);
    whole(&mut run);
    run.long("cross_tabulate", json!({ "data": "Simulated survey", "rows": "QUAL1", "columns": "QUAL2" }));
    assert!(run.number(None, ["Agreement", "Cohen's kappa", "Kappa", "Value"]) > 0.0);
    whole(&mut run);

    run.long("test_correlations", json!({ "data": "Simulated survey", "variables": ["QUAL1", "SAT1"], "method": "kendall" }));
    near(run.number(None, ["Tests", "Tests of correlations", "QUAL1, SAT1", "Correlation"]), 0.326167696489049, 1e-8);
    whole(&mut run);
    run.long("test_correlations", json!({ "data": "Simulated survey", "variables": ["QUAL1", "SAT1", "LOY1"], "beyond": ["age"] }));
    whole(&mut run);
}

#[test]
fn several_groups_and_measures_are_compared() {
    let mut run = survey();
    let done = run.long("analyze_variance", json!({ "dependent": "SAT1", "factors": ["region"] }));
    assert_eq!(done["name"], "ANOVA of SAT1 by region");
    near(run.number(None, ["Analysis of variance", "Effects on SAT1", "region", "F"]), 1.78879326397622, 1e-8);
    whole(&mut run);
    let done = run.long("analyze_variance", json!({ "data": "Simulated survey", "dependent": "LOY1", "factors": ["region", "customer"], "covariates": ["age", "QUAL1"] }));
    assert_eq!(done["name"], "ANCOVA of LOY1 by region and customer");
    whole(&mut run);

    run.long("compare_measures", json!({ "data": "Simulated survey", "variables": ["QUAL1", "QUAL2", "QUAL3", "QUAL4"] }));
    near(run.number(None, ["Tests", "Effects", "Measures", "F"]), 25.668498748717, 1e-7);
    near(run.number(None, ["Means", "All rows", "QUAL2", "Mean"]), 4.83536585365852, 1e-9);
    whole(&mut run);
    run.long("compare_measures", json!({ "data": "Simulated survey", "variables": ["QUAL1", "QUAL2", "QUAL3"], "by": "customer" }));
    whole(&mut run);
}

#[test]
fn factors_are_found_and_their_scores_become_variables() {
    let mut run = survey();
    let done = run.long("find_factors", json!({ "variables": SCALE }));
    assert_eq!(done["name"], "Factor analysis of 11 variables");
    near(run.number(None, ["Loadings", "Loadings (pattern matrix)", "QUAL1", "Factor 1"]).abs(), 0.819317431746903, 1e-3);
    whole(&mut run);
    let made = run.long("add_scores_to_data", json!({}));
    let names: Vec<&str> = made["variables"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Factor 1", "Factor 2", "Factor 3"]);
    run.long("check_reliability", json!({ "data": "Simulated survey", "variables": ["QUAL1", "QUAL2", "QUAL3", "QUAL4"] }));
    near(run.number(None, ["Reliability", "Reliability", "Cronbach's alpha", "Value"]), 0.871054844832, 1e-9);
    near(run.number(None, ["Reliability", "Reliability", "McDonald's omega", "Value"]), 0.871433231431, 1e-7);
    whole(&mut run);
}

#[test]
fn panels_are_regressed() {
    let mut run = companies();
    let done = run.long("regress_panel", panel());
    assert_eq!(done["name"], "Panel regression of sales");
    near(run.number(None, ["Coefficients", "Coefficients", "advertising", "Coefficient"]), 1.52522239875322, 1e-8);
    near(run.number(None, ["Coefficients", "Coefficients", "advertising", "Standard error"]), 0.0902985432753525, 1e-8);
    assert!(done["notes"].to_string().contains("industry"), "{done}");
    whole(&mut run);
    for model in ["fixed_both", "random", "pooled", "between", "differences"] {
        let mut how = panel();
        how["model"] = json!(model);
        how["data"] = json!("Companies");
        run.long("regress_panel", how);
        whole(&mut run);
    }
}

/// Files of all kinds can be made of each, and a window for each has all it asks for.
#[test]
fn all_can_be_exported() {
    let mut run = survey();
    let folder = run.0.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    let all = [
        ("summarize_variables", json!({ "variables": ["age", "QUAL1"], "by": "region" })),
        ("tabulate_values", json!({ "variables": ["region", "age"], "order": "count" })),
        ("cross_tabulate", json!({ "rows": "customer", "columns": "region" })),
        ("test_correlations", json!({ "variables": ["QUAL1", "SAT1", "LOY1"] })),
        ("compare_means", json!({ "variables": ["SAT1", "LOY1"], "by": "customer" })),
        ("analyze_variance", json!({ "dependent": "LOY1", "factors": ["region", "customer"] })),
        ("compare_measures", json!({ "variables": ["QUAL1", "QUAL2", "QUAL3"], "by": "region" })),
        ("find_factors", json!({ "variables": SCALE, "extraction": "maximum_likelihood" })),
        ("check_reliability", json!({ "variables": ["LOY1", "LOY2", "LOY3", "LOY4"] })),
    ];
    for (name, mut how) in all {
        how["data"] = json!("Simulated survey");
        run.long(name, how);
        for ending in ["html", "xlsx"] {
            let path = folder.join(format!("{name}.{ending}"));
            run.long("export_results", json!({ "path": path.display().to_string() }));
            assert!(std::fs::metadata(&path).unwrap().len() > 5_000);
        }
        // Calculating it again opens its window as it was left.
        run.ask("open_dialog", json!({ "dialog": name }));
        run.ask("close_dialog", json!({}));
    }
}

/// What can't be worked out is said in words, and the app goes on.
#[test]
fn odd_data_is_refused_in_words() {
    let mut run = Run::example();
    let folder = run.0.app.projects_folder().with_file_name("Files");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("odd.csv");
    // All the same, all different, text, nearly nothing, two groups of which one has a single row, and a copy.
    let mut text = String::from("same,each,word,few,group,copy,unit\n");
    for i in 0..12 {
        let few = if i == 3 { "2" } else { "" };
        text += &format!("5,{i},{},{few},{},{i},{}\n", ["red", "green", "blue"][i % 3], if i == 0 { 1 } else { 2 }, i / 4);
    }
    std::fs::write(&file, text).unwrap();
    run.long("import_data", json!({ "path": file, "name": "Odd" }));
    let names = ["same", "each", "word", "few", "group", "copy", "unit"];
    let mut tries: Vec<(&str, Value)> = Vec::new();
    for a in names {
        tries.push(("summarize_variables", json!({ "variables": [a] })));
        tries.push(("tabulate_values", json!({ "variables": [a] })));
        tries.push(("compare_means", json!({ "against": "value", "variables": [a], "value": 1 })));
        for b in names {
            tries.push(("summarize_variables", json!({ "variables": [a], "by": b })));
            tries.push(("cross_tabulate", json!({ "rows": a, "columns": b })));
            tries.push(("compare_means", json!({ "variables": [a], "by": b })));
            tries.push(("compare_means", json!({ "against": "pairs", "variables": [a, b] })));
            tries.push(("test_correlations", json!({ "variables": [a, b] })));
            tries.push(("test_correlations", json!({ "variables": [a, b], "beyond": ["unit"], "method": "spearman" })));
            tries.push(("analyze_variance", json!({ "dependent": a, "factors": [b] })));
            tries.push(("analyze_variance", json!({ "dependent": a, "factors": [b, "unit"], "covariates": ["each"] })));
            tries.push(("compare_measures", json!({ "variables": [a, b] })));
            tries.push(("compare_measures", json!({ "variables": [a, b, "each"], "by": "group" })));
            tries.push(("find_factors", json!({ "variables": [a, b, "each"], "keep": "fixed", "number": 2 })));
            tries.push(("check_reliability", json!({ "variables": [a, b] })));
            tries.push(("check_reliability", json!({ "variables": [a, b, "each"] })));
            tries.push(("regress_panel", json!({ "unit": a, "time": b, "dependent": "each", "independent": ["same"] })));
            tries.push(("regress_panel", json!({ "unit": "unit", "time": "each", "dependent": a, "independent": [b] })));
        }
    }
    let (mut done, mut refused) = (0, 0);
    for (name, mut how) in tries {
        how["data"] = json!("Odd");
        match run.try_it(name, how.clone()) {
            Ok(answer) if answer["problem"].is_null() => {
                assert_eq!(answer["finished"], true, "{name} {how}: {answer}");
                whole(&mut run);
                done += 1;
            }
            Ok(answer) => panic!("{name} {how}: {answer}"),
            Err(why) => {
                assert!(why.ends_with('.') && (why.chars().next().is_some_and(char::is_uppercase) || names.iter().any(|n| why.starts_with(n))), "{name} {how}: {why}");
                assert!(!why.contains("panicked"), "{name} {how}: {why}");
                refused += 1;
            }
        }
    }
    assert!(done > 50 && refused > 50, "{done} done, {refused} refused");
}
