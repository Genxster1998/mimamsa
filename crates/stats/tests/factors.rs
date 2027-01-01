//! Compares factor analyses and reliability with what R finds.
//! `scripts/test-factors` makes the file with the right numbers.

mod common;

use common::{right, same, survey};
use mimamsa_data::{Progress, Rows};
use mimamsa_stats::{CheckReliability, Checked, Extraction, Factors, FindFactors, Keep, Mat, Rotation, check_reliability, factor_values, find_factors};
use serde_json::Value as Json;

const ITEMS: [&str; 11] = ["QUAL1", "QUAL2", "QUAL3", "QUAL4", "TRUST1", "TRUST2", "TRUST3", "LOY1", "LOY2", "LOY3", "LOY4"];

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|n| n.to_string()).collect()
}

#[track_caller]
fn all(what: &str, ours: impl IntoIterator<Item = f64>, right: &Json, off: f64) {
    let right = right.as_array().unwrap_or_else(|| panic!("there is nothing to compare {what} with"));
    let ours: Vec<f64> = ours.into_iter().collect();
    assert_eq!(ours.len(), right.len(), "{what}");
    for (i, (ours, right)) in ours.iter().zip(right).enumerate() {
        same(&format!("{what} {i}"), *ours, right, off * ours.abs().max(1.0));
    }
}

#[track_caller]
fn tested(what: &str, ours: &Checked, right: &Json, off: f64) {
    same(what, ours.value, &right["value"], off * ours.value.abs().max(1.0));
    same(&format!("p of {what}"), ours.p, &right["p"], 1e-9);
}

fn flat(m: &Mat) -> Vec<f64> {
    (0..m.rows).flat_map(|i| m.row(i).to_vec()).collect()
}

fn of(extraction: Extraction, rotation: Rotation, keep: Keep) -> Factors {
    let data = survey();
    let how = FindFactors { variables: names(&ITEMS), extraction, keep, number: 3, rotation };
    find_factors(&data, &Rows::All(data.rows), &how, &Progress::default()).unwrap()
}

#[test]
fn factors_are_those_of_r() {
    let right = right("factors.json");
    for (name, extraction) in [("axis", Extraction::PrincipalAxis), ("ml", Extraction::MaximumLikelihood), ("components", Extraction::Components)] {
        for (kind, rotation) in [("none", Rotation::None), ("varimax", Rotation::Varimax), ("quartimax", Rotation::Quartimax), ("promax", Rotation::Promax), ("oblimin", Rotation::Oblimin)] {
            let (found, r) = (of(extraction, rotation, Keep::Fixed), &right[name][kind]);
            let what = |w: &str| format!("{w} of {name}, {kind}");
            assert!(found.settled && found.over.is_empty());
            all(&what("loadings"), flat(&found.loadings), &r["loadings"], 1e-5);
            all(&what("worth"), found.explained.iter().copied(), &r["explained"], 1e-5);
            all(&what("weights"), flat(&found.weights), &r["weights"], 1e-5);
            if let Some(between) = &found.between {
                all(&what("phi"), flat(between), &r["phi"], 1e-5);
            }
            assert_eq!(found.between.is_some(), rotation.oblique());
        }
    }
    let found = of(Extraction::MaximumLikelihood, Rotation::None, Keep::Fixed);
    same("rows", found.rows as f64, &right["n"], 0.0);
    same("KMO", found.kmo, &right["kmo"], 1e-10);
    all("MSA", found.adequacy.iter().copied(), &right["msa"], 1e-10);
    tested("Bartlett", &found.bartlett, &right["bartlett"], 1e-10);
    all("eigenvalues", found.values.iter().copied(), &right["values"], 1e-10);
    let fit = found.fit.unwrap();
    tested("chi2", &fit.chi2, &right["fit"], 1e-7);
    same("RMSEA", fit.rmsea, &right["fit"]["rmsea"], 1e-7);
    same("TLI", fit.tli, &right["fit"]["tli"], 1e-7);
    same("BIC", fit.bic, &right["fit"]["bic"], 1e-6);
    all("shared", found.shared.iter().copied(), &right["shared"]["ml"], 1e-6);
    all("shared", of(Extraction::PrincipalAxis, Rotation::None, Keep::Fixed).shared.iter().copied(), &right["shared"]["axis"], 1e-6);
}

#[test]
fn the_number_of_factors_is_found() {
    let found = of(Extraction::PrincipalAxis, Rotation::Oblimin, Keep::Parallel);
    // The survey was made with these three constructs.
    assert_eq!(found.loadings.columns, 3, "{:?} against {:?}", found.values, found.random);
    for i in 0..3 {
        let own = if i == 0 { 0..4 } else { [4..7, 7..11][i - 1].clone() };
        let factor = (0..3).max_by(|a, b| found.loadings[(own.start, *a)].total_cmp(&found.loadings[(own.start, *b)])).unwrap();
        assert!(own.clone().all(|v| (0..3).all(|f| f == factor || found.loadings[(v, f)].abs() < 0.3) && found.loadings[(v, factor)] > 0.4), "{i}");
    }
    // Random data of 500 rows, as its theory says: the first value is a bit above 1.
    assert!(found.random.is_sorted_by(|a, b| a >= b) && found.random[0] > 1.15 && found.random[0] < 1.4, "{:?}", found.random);
    assert_eq!(found.random, of(Extraction::PrincipalAxis, Rotation::Oblimin, Keep::Parallel).random, "random data are always the same");
}

#[test]
fn scores_have_the_right_size() {
    let data = survey();
    let how = FindFactors { variables: names(&ITEMS), extraction: Extraction::Components, keep: Keep::Fixed, number: 3, rotation: Rotation::Varimax };
    let (used, scores) = factor_values(&data, &Rows::All(data.rows), &how, &Progress::default()).unwrap();
    for (i, a) in scores.iter().enumerate() {
        let n = used.len() as f64;
        let mean = a.iter().sum::<f64>() / n;
        let spread = a.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
        assert!(mean.abs() < 1e-10 && (spread - 1.0).abs() < 1e-9, "components have a mean of 0 and a variance of 1");
        assert!(scores[..i].iter().all(|b| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>().abs() < 1e-8 * n), "and nothing to do with each other");
    }
}

#[test]
fn reliability_is_that_of_r() {
    let data = survey();
    // R was given the rows that are whole in all of these.
    let complete: Vec<u32> = (0..data.rows).filter(|row| ITEMS.iter().all(|v| !data.answers(data.find(v).unwrap()).number(*row).is_nan())).map(|r| r as u32).collect();
    let rows = Rows::These(std::sync::Arc::new(complete));
    let found = check_reliability(&data, &rows, &CheckReliability { variables: names(&ITEMS[..4]), level: 0.05 }, &Progress::default()).unwrap();
    let right = &right("factors.json")["reliability"];
    for (what, ours) in [("alpha", found.alpha), ("standardized", found.standardized), ("between", found.between), ("lambda", found.lambda), ("halves", found.halves)] {
        same(what, ours, &right[what], 1e-10);
    }
    same("omega", found.omega.unwrap(), &right["omega"], 1e-7);
    all("interval", found.interval, &right["interval"], 1e-9);
    all("rest", found.items.iter().map(|i| i.rest), &right["rest"], 1e-10);
    all("without", found.items.iter().map(|i| i.without), &right["without"], 1e-10);
    all("explained", found.items.iter().map(|i| i.explained), &right["smc"], 1e-10);
    all("sum", found.sum, &right["sum"], 1e-10);
    let agreement = found.agreement.map(Option::unwrap);
    let r = &right["agreement"];
    all("ICC", agreement.iter().map(|a| a.value), &r["value"], 1e-9);
    all("ICC low", agreement.iter().map(|a| a.interval[0]), &r["low"], 1e-8);
    all("ICC high", agreement.iter().map(|a| a.interval[1]), &r["high"], 1e-8);
    all("ICC F", agreement.iter().map(|a| a.test.value), &r["f"], 1e-9);
    all("ICC p", agreement.iter().map(|a| a.test.p), &r["p"], 1e-9);
}
