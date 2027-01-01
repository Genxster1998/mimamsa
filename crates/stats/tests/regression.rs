//! Compares regressions with what R finds. `scripts/test-regression` makes the
//! file with the right numbers.

mod common;

use common::{right, same, survey};
use mimamsa_data::{Progress, Rows, Value};
use mimamsa_stats::{Bootstrap, Interval, Logistic, Part, Regression, Robust, bootstrap_regression, logistic, predictions, probabilities, regress};
use serde_json::Value as Json;

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|n| n.to_string()).collect()
}

fn all(what: &str, ours: &[f64], right: &Json, off: f64) {
    let right = right.as_array().unwrap_or_else(|| panic!("there is nothing to compare {what} with"));
    assert_eq!(ours.len(), right.len(), "{what}");
    for (i, (ours, right)) in ours.iter().zip(right).enumerate() {
        same(&format!("{what} {i}"), *ours, right, off * right.as_f64().unwrap().abs().max(1.0));
    }
}

fn full() -> Regression {
    Regression { dependent: "SAT1".into(), independent: names(&["QUAL1", "QUAL2", "PRICE1", "age"]), categories: names(&["region"]), ..Regression::default() }
}

fn of(how: &Regression) -> mimamsa_stats::Linear {
    let data = survey();
    regress(&data, &Rows::All(data.rows), how, &Progress::default()).unwrap().0
}

#[test]
fn regressions_are_those_of_r() {
    let right = right("regression.json");
    for (name, how) in [("full", full()), ("through_zero", Regression { independent: names(&["QUAL1", "PRICE1", "age"]), categories: Vec::new(), intercept: false, ..full() })] {
        let (right, found) = (&right[name], of(&how));
        same("rows", found.rows as f64, &right["n"], 0.0);
        let list = |one: &dyn Fn(&mimamsa_stats::Coefficient) -> f64| found.coefficients.iter().map(one).collect::<Vec<_>>();
        all("b", &list(&|c| c.value), &right["b"], 1e-9);
        all("se", &list(&|c| c.error), &right["se"], 1e-9);
        all("t", &list(&|c| c.t), &right["t"], 1e-8);
        all("p", &list(&|c| c.p), &right["p"], 1e-9);
        all("low", &list(&|c| c.interval[0]), &right["low"], 1e-9);
        all("high", &list(&|c| c.interval[1]), &right["high"], 1e-9);
        all("beta", &found.standardized, &right["beta"], 1e-9);
        all("vif", &found.vif, &right["vif"], 1e-8);
        for (what, ours) in [("r2", found.r2), ("adjusted", found.r2_adjusted), ("f", found.f), ("fp", found.p), ("sigma", found.spread), ("aic", found.aic), ("bic", found.bic)] {
            same(what, ours, &right[what], 1e-7);
        }
        all("index", &found.tangles.iter().map(|t| t.index).collect::<Vec<_>>(), &right["index"], 1e-8);
        let share: f64 = found.tangles.iter().map(|t| t.parts[0]).sum();
        assert!((share - 1.0).abs() < 1e-12, "all of the variance is somewhere");
        let tests = [("durbin", found.durbin), ("koenker", found.breusch[0]), ("breusch", found.breusch[1]), ("jarque", found.jarque), ("reset", found.reset.unwrap())];
        // R's Breusch-Pagan always has an intercept among its variables.
        for (what, test) in tests.into_iter().filter(|(what, _)| how.intercept || !["koenker", "breusch"].contains(what)) {
            same(what, test.value, &right[what]["value"], 1e-7);
            same(&format!("p of {what}"), test.p, &right[what]["p"], 1e-7);
        }
        let worst = &found.outliers[..5];
        all("leverage", &worst.iter().map(|o| o.leverage).collect::<Vec<_>>(), &right["outliers"]["leverage"], 1e-9);
        all("standardized", &worst.iter().map(|o| o.standardized).collect::<Vec<_>>(), &right["outliers"]["standardized"], 1e-9);
        all("cook", &worst.iter().map(|o| o.distance).collect::<Vec<_>>(), &right["outliers"]["cook"], 1e-9);
        all("echo", &found.look.echoes[..3], &right["echo"], 1e-9);
        for (kind, errors) in [("HC0", Robust::Hc0), ("HC1", Robust::Hc1), ("HC2", Robust::Hc2), ("HC3", Robust::Hc3), ("HC4", Robust::Hc4)] {
            let found = of(&Regression { errors, ..how.clone() });
            all(kind, &found.coefficients.iter().map(|c| c.error).collect::<Vec<_>>(), &right["robust"][kind], 1e-9);
        }
    }
}

#[test]
fn categories_are_compared_with_the_first_value() {
    let found = of(&full());
    assert_eq!(found.terms, ["QUAL1", "QUAL2", "PRICE1", "age", "region: 2", "region: 3", "region: 4"]);
    assert_eq!(found.references, [["region".to_string(), "1".to_string()]]);
    assert_eq!((found.rows + found.left_out, found.look.rows.len(), found.look.counts.iter().sum::<u32>() as usize), (500, found.rows, found.rows));
}

#[test]
fn logistic_regressions_are_those_of_r() {
    let (data, right) = (survey(), right("regression.json"));
    let how = Logistic { dependent: "customer".into(), independent: names(&["SAT1", "LOY1", "LOY2", "age"]), categories: names(&["region"]), ..Logistic::default() };
    for (name, how) in [("logit", how.clone()), ("logit_zero", Logistic { independent: names(&["SAT1", "LOY1"]), categories: Vec::new(), intercept: false, ..how.clone() })] {
        let right = &right[name];
        let (found, table) = logistic(&data, &Rows::All(data.rows), &how, &Progress::default()).unwrap();
        same("rows", found.rows as f64, &right["n"], 0.0);
        let list = |one: &dyn Fn(&mimamsa_stats::Coefficient) -> f64| found.coefficients.iter().map(one).collect::<Vec<_>>();
        all("b", &list(&|c| c.value), &right["b"], 1e-7);
        all("se", &list(&|c| c.error), &right["se"], 1e-7);
        all("z", &list(&|c| c.t), &right["z"], 1e-7);
        all("p", &list(&|c| c.p), &right["p"], 1e-7);
        same("log-likelihood", found.likelihood[1], &right["ll"], 1e-7);
        same("without variables", found.likelihood[0], &right["null"], 1e-7);
        same("AUC", found.auc[0], &right["auc"], 1e-9);
        let hosmer = found.hosmer.unwrap();
        same("Hosmer-Lemeshow", hosmer.value, &right["hosmer"]["value"], 1e-5);
        same("its p", hosmer.p, &right["hosmer"]["p"], 1e-6);
        let [[a, b], [c, d]] = found.classes;
        same("right ones", (a + d) as f64, &right["right"], 0.0);
        same("focal ones", (b + d) as f64, &right["ones"], 0.0);
        assert_eq!(([a + b, c + d], a + b + c + d), (found.counts, found.rows));
        assert!(found.converged && !found.separated && found.outcomes == ["1", "2"]);
        let (_, chances) = probabilities(&data, &Rows::All(data.rows), &how, &Progress::default()).unwrap();
        assert_eq!(chances.len(), table.rows());
    }
    // The other way round, all signs turn.
    let (one, _) = logistic(&data, &Rows::All(data.rows), &how, &Progress::default()).unwrap();
    let (other, _) = logistic(&data, &Rows::All(data.rows), &Logistic { focal: Some(Value::Number(1.0)), ..how }, &Progress::default()).unwrap();
    assert!(one.coefficients.iter().zip(&other.coefficients).all(|(a, b)| (a.value + b.value).abs() < 1e-9));
    assert!((one.auc[0] - other.auc[0]).abs() < 1e-12);
}

#[test]
fn bootstrapped_regressions_surround_the_original() {
    let (data, how) = (survey(), full());
    let settings = Bootstrap { samples: 2000, interval: Interval::BiasCorrected, ..Bootstrap::default() };
    let run = || bootstrap_regression(&data, &Rows::All(data.rows), &how, &settings, 7, &Progress::default()).unwrap();
    let (found, drawn) = run();
    let numbers = drawn.part(Part::Numbers).unwrap();
    assert_eq!(numbers.len(), found.coefficients.len());
    let robust = of(&Regression { errors: Robust::Hc3, ..how.clone() });
    for (t, c) in numbers.iter().zip(&robust.coefficients) {
        assert!((t.original - c.value).abs() < 1e-9 && (t.deviation / c.error - 1.0).abs() < 0.1, "{t:?} {c:?}");
        assert!(t.interval[0] < t.original && t.original < t.interval[1]);
    }
    assert!((drawn.part(Part::R2).unwrap()[0].original - found.r2).abs() < 1e-12);
    assert!((drawn.part(Part::Standardized).unwrap()[0].original - found.standardized[0]).abs() < 1e-12);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(run);
    assert_eq!(format!("{:?}", one.1), format!("{drawn:?}"), "the number of threads doesn't matter");
}

#[test]
fn copulas_are_those_of_r() {
    let right = &right("regression.json")["copulas"];
    let how = Regression { independent: names(&["QUAL1", "QUAL2", "age"]), copulas: names(&["QUAL2", "QUAL1"]), ..full() };
    let found = of(&how);
    all("b", &found.coefficients.iter().map(|c| c.value).collect::<Vec<_>>(), &right["b"], 1e-8);
    all("plain", &found.endogenous.iter().map(|e| e.without).collect::<Vec<_>>(), &right["plain"], 1e-8);
    same("r2", found.r2, &right["r2"], 1e-9);
    assert_eq!((found.terms[6].as_str(), found.terms[7].as_str()), ("GC (QUAL2)", "GC (QUAL1)"));
    assert_eq!(found.endogenous.iter().map(|e| (e.term, e.copula)).collect::<Vec<_>>(), [(1, 6), (0, 7)]);
    // Answers from 1 to 7 are anything but normal.
    assert!(found.endogenous.iter().all(|e| e.normality.p < 0.001));

    let data = survey();
    let drawn = |how: &Regression| bootstrap_regression(&data, &Rows::All(data.rows), how, &Bootstrap { samples: 500, ..Bootstrap::default() }, 1, &Progress::default());
    let (_, tested) = drawn(&how).unwrap();
    let all = tested.part(Part::Numbers).unwrap();
    // The places of answers are found anew in each sample, which makes a
    // difference, but the middle of all samples stays close.
    assert!(all.iter().zip(&found.coefficients).all(|(t, c)| (t.original - c.value).abs() < 1e-12 && (t.mean - c.value).abs() < t.deviation / 2.0), "{all:?}");

    let wrong = |copulas: &[&str], independent: &[&str]| drawn(&Regression { copulas: names(copulas), independent: names(independent), ..full() }).unwrap_err();
    assert!(wrong(&["age"], &["QUAL1"]).contains("among the independent variables"));
    assert!(wrong(&["customer"], &["QUAL1", "customer"]).contains("too few different answers"));
}

#[test]
fn what_is_predicted_and_what_is_left_add_up() {
    let data = survey();
    let (table, [predicted, left]) = predictions(&data, &Rows::All(data.rows), &full(), &Progress::default()).unwrap();
    assert!(predicted.iter().zip(&left).zip(&table.numbers[0]).all(|((p, l), y)| (p + l - y).abs() < 1e-12));
    assert!(left.iter().sum::<f64>().abs() < 1e-8);
}

#[test]
fn what_is_wrong_is_said() {
    let data = survey();
    let fails = |how: Regression| regress(&data, &Rows::All(data.rows), &how, &Progress::default()).map(|_| ()).unwrap_err();
    assert!(fails(Regression { dependent: String::new(), ..full() }).contains("dependent"));
    assert!(fails(Regression { independent: names(&["SAT1"]), ..full() }).contains("itself"));
    assert!(fails(Regression { independent: names(&["QUAL1", "QUAL1"]), ..full() }).contains("twice"));
    assert!(fails(Regression { independent: names(&["QUAL1", "nobody"]), ..full() }).contains("nobody"));
    assert!(fails(Regression { independent: names(&["region"]), ..full() }).contains("twice"));
    let mut sum = data.clone();
    let (a, b) = (data.answers(data.find("QUAL1").unwrap()), data.answers(data.find("QUAL2").unwrap()));
    sum.variables.push(mimamsa_data::Variable::new("both"));
    sum.columns.push(mimamsa_data::Column::from_numbers(&(0..data.rows).map(|row| a.number(row) + b.number(row)).collect::<Vec<_>>()));
    let how = Regression { independent: names(&["QUAL1", "QUAL2", "both"]), ..full() };
    assert!(regress(&sum, &Rows::All(sum.rows), &how, &Progress::default()).map(|_| ()).unwrap_err().contains("worked out"));
    assert!(fails(Regression { independent: Vec::new(), categories: names(&["id"]), ..full() }).contains("too many"));
    let how = Logistic { dependent: "region".into(), independent: names(&["SAT1"]), ..Logistic::default() };
    assert!(logistic(&data, &Rows::All(data.rows), &how, &Progress::default()).map(|_| ()).unwrap_err().contains("exactly two"));
}
