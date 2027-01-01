//! Compares analyses of variance with what R finds. `scripts/test-variance`
//! makes the file with the right numbers.

mod common;

use common::{right, same, survey};
use mimamsa_data::{Progress, Rows};
use mimamsa_stats::{Adjust, AnalyzeVariance, Checked, CompareMeasures, Distance, Marginal, Measures, PostHoc, Squares, Variances, analyze_variance, compare_measures};
use serde_json::Value as Json;

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|n| n.to_string()).collect()
}

/// R writes lists of one as what is in them.
fn list(right: &Json) -> Vec<&Json> {
    right.as_array().map_or_else(|| vec![right], |a| a.iter().collect())
}

#[track_caller]
fn all(what: &str, ours: impl IntoIterator<Item = f64>, right: &Json, off: f64) {
    let right = list(right);
    let ours: Vec<f64> = ours.into_iter().collect();
    assert_eq!(ours.len(), right.len(), "{what}");
    for (i, (ours, right)) in ours.iter().zip(right).enumerate() {
        same(&format!("{what} {i}"), *ours, right, off * ours.abs().max(1.0));
    }
}

#[track_caller]
fn tested(what: &str, ours: &Checked, right: &Json) {
    same(what, ours.value, &right["value"], 1e-9 * ours.value.abs().max(1.0));
    same(&format!("p of {what}"), ours.p, &right["p"], 1e-9);
}

fn of(how: &AnalyzeVariance) -> Variances {
    let data = survey();
    analyze_variance(&data, &Rows::All(data.rows), how, &Progress::default()).unwrap()
}

fn table(found: &Variances, right: &Json) {
    assert_eq!(found.effects.iter().map(|e| e.name.replace(" × ", ":")).collect::<Vec<_>>(), list(&right["names"]).iter().map(|n| n.as_str().unwrap()).collect::<Vec<_>>());
    all("squares", found.effects.iter().map(|e| e.squares), &right["squares"], 1e-9);
    all("freedom", found.effects.iter().map(|e| e.test.freedom[0]), &right["df"], 0.0);
    all("F", found.effects.iter().map(|e| e.test.value), &right["f"], 1e-9);
    all("p", found.effects.iter().map(|e| e.test.p), &right["p"], 1e-9);
    all("partial eta²", found.effects.iter().map(|e| e.partial_eta), &right["partial"], 1e-10);
    all("eta²", found.effects.iter().map(|e| e.eta), &right["eta"], 1e-10);
    all("omega²", found.effects.iter().map(|e| e.omega), &right["omega"], 1e-10);
}

fn means(ours: &[Marginal], right: &Json) {
    all("means", ours.iter().map(|m| m.mean), &right["mean"], 1e-10);
    all("errors of means", ours.iter().map(|m| m.error), &right["se"], 1e-10);
    all("low", ours.iter().map(|m| m.interval[0]), &right["low"], 1e-9);
    all("high", ours.iter().map(|m| m.interval[1]), &right["high"], 1e-9);
}

/// R finds the ends of Tukey's intervals only this closely.
fn distances(ours: &[Distance], right: &Json, off: f64) {
    all("differences", ours.iter().map(|d| d.difference), &right["difference"], 1e-9);
    all("their errors", ours.iter().map(|d| d.error), &right["se"], 1e-9);
    all("their freedom", ours.iter().map(|d| d.freedom), &right["df"], 1e-8);
    all("their p", ours.iter().map(|d| d.p), &right["p"], 1e-8);
    all("low", ours.iter().map(|d| d.interval[0]), &right["low"], off);
    all("high", ours.iter().map(|d| d.interval[1]), &right["high"], off);
}

#[test]
fn one_factor_is_as_in_r() {
    let right = &right("variance.json")["one"];
    let how = |post_hoc: PostHoc| AnalyzeVariance { dependent: "SAT1".into(), factors: names(&["region"]), post_hoc, ..AnalyzeVariance::default() };
    let found = of(&how(PostHoc::Tukey));
    table(&found, &right["table"]);
    means(&found.margins[0].means, &right["means"]);
    same("R²", found.r2, &right["r2"], 1e-10);
    same("adjusted R²", found.r2_adjusted, &right["adjusted"], 1e-10);
    for (i, name) in ["welch", "brown"].iter().enumerate() {
        let test = found.welch.unwrap()[i];
        tested(name, &test, &right[name]);
        same("freedom", test.freedom[1], &right[name]["df"], 1e-8);
    }
    (0..2).for_each(|i| tested("Levene", &found.levene.unwrap()[i], &right["levene"][i]));
    let ranks = found.ranks.unwrap();
    tested("Kruskal-Wallis", &ranks.test, &right["kruskal"]);
    all("mean ranks", ranks.means.iter().copied(), &right["kruskal"]["means"], 1e-10);
    all("z", ranks.pairs.iter().map(|p| p.z), &right["kruskal"]["z"], 1e-10);
    all("adjusted p", ranks.pairs.iter().map(|p| p.adjusted), &right["kruskal"]["adjusted"], 1e-10);
    for (name, post_hoc, off) in [
        ("tukey", PostHoc::Tukey, 1e-5),
        ("games_howell", PostHoc::GamesHowell, 1e-5),
        ("holm", PostHoc::Holm, 1e-9),
        ("bonferroni", PostHoc::Bonferroni, 1e-9),
        ("scheffe", PostHoc::Scheffe, 1e-9),
        ("unadjusted", PostHoc::Unadjusted, 1e-9),
    ] {
        distances(&of(&how(post_hoc)).distances[0].all, &right[name], off);
    }
}

#[test]
fn several_factors_and_covariates_are_as_in_r() {
    let right = right("variance.json");
    for (name, covariates) in [("two", &[][..]), ("covariates", &["age", "QUAL1"])] {
        let right = &right[name];
        let how = |squares| AnalyzeVariance { dependent: "LOY1".into(), factors: names(&["region", "customer"]), covariates: names(covariates), squares, ..AnalyzeVariance::default() };
        for (kind, squares) in [("third", Squares::Third), ("second", Squares::Second), ("first", Squares::First)] {
            table(&of(&how(squares)), &right[kind]);
        }
        let found = of(&how(Squares::Third));
        means(&found.margins[0].means, &right["region"]);
        distances(&found.distances[0].all, &right["pairs"], 1e-5);
        if covariates.is_empty() {
            means(&found.margins[1].means, &right["customer"]);
            means(&found.margins[2].means, &right["both"]);
            (0..2).for_each(|i| tested("Levene", &found.levene.unwrap()[i], &right["levene"][i]));
            let within: Vec<Distance> = found.distances.iter().filter(|d| d.factor == 0 && d.within.is_some()).flat_map(|d| d.all.clone()).collect();
            distances(&within, &right["within"], 1e-5);
            assert_eq!(found.slopes, None);
        } else {
            tested("slopes", &found.slopes.unwrap(), &right["slopes"]);
            same("freedom of slopes", found.slopes.unwrap().freedom[0], &right["slopes"]["df"], 0.0);
        }
    }
    let found = of(&AnalyzeVariance { dependent: "LOY1".into(), factors: names(&["region", "customer"]), interactions: false, ..AnalyzeVariance::default() });
    table(&found, &right["main"]["third"]);
    means(&found.margins[0].means, &right["main"]["region"]);
}

#[test]
fn what_cannot_be_told_apart_is_said() {
    let data = survey();
    let of = |how: &AnalyzeVariance| analyze_variance(&data, &Rows::All(12), how, &Progress::default()).unwrap_err();
    let how = AnalyzeVariance { dependent: "LOY1".into(), factors: names(&["region", "customer"]), ..AnalyzeVariance::default() };
    assert!(of(&how).contains("Leave out the interactions"), "{}", of(&how));
    let twice = AnalyzeVariance { covariates: names(&["customer"]), interactions: false, ..how };
    assert!(of(&twice).contains("only have one part"));
}

#[test]
fn repeated_measures_are_as_in_r() {
    let (data, right) = (survey(), right("variance.json"));
    for (name, by) in [("repeated", ""), ("mixed", "region")] {
        let how = CompareMeasures { variables: names(&["QUAL1", "QUAL2", "QUAL3", "QUAL4"]), by: by.into(), adjust: Adjust::Bonferroni, level: 0.05 };
        let found: Measures = compare_measures(&data, &Rows::All(data.rows), &how, &Progress::default()).unwrap();
        let r = &right[name];
        // R names the groups first.
        let shares: Vec<_> = found.between.into_iter().chain([found.within.share]).chain(found.both.map(|b| b.share)).collect();
        all("squares", shares.iter().map(|s| s.squares), &r["squares"], 1e-9);
        all("left", shares.iter().map(|s| s.left), &r["left"], 1e-9);
        all("freedom", shares.iter().map(|s| s.test.freedom[0]), &r["df"], 1e-9);
        all("freedom left", shares.iter().map(|s| s.test.freedom[1]), &r["left_df"], 1e-9);
        all("F", shares.iter().map(|s| s.test.value), &r["f"], 1e-9);
        all("p", shares.iter().map(|s| s.test.p), &r["p"], 1e-9);
        all("generalized eta²", shares.iter().map(|s| s.general_eta), &r["general"], 1e-9);
        all("partial eta²", shares.iter().map(|s| s.partial_eta), &r["partial"], 1e-9);
        tested("Mauchly", &found.sphericity.unwrap(), &r["mauchly"]);
        all("epsilon", found.epsilon[..2].iter().copied(), &r["epsilon"], 1e-9);
        for (i, change) in [Some(found.within), found.both].into_iter().flatten().enumerate() {
            all("corrected p", change.corrected[..2].iter().copied(), &r["corrected"][i], 1e-9);
            let pillai = change.pillai.unwrap();
            all("Pillai", [pillai.value, pillai.freedom[0], pillai.freedom[1]], &r["pillai"][i], 1e-8);
        }
        let whole: Vec<_> = found.means.iter().filter(|m| m.group.is_none()).collect();
        all("means", whole.iter().map(|m| m.mean), &r["means"]["mean"], 1e-9);
        all("errors", whole.iter().map(|m| m.error), &r["means"]["se"], 1e-9);
        distances(&found.pairs, &r["pairs"], 1e-9);
        let ranks = found.ranks.unwrap();
        tested("Friedman", &ranks.test, &r["friedman"]);
        same("W", ranks.effect, &r["friedman"]["w"], 1e-10);
    }
}
