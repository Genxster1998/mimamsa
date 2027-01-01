//! Compares descriptions, t-tests, crosstabs and correlations with what R
//! finds. `scripts/test-basics` makes the file with the right numbers.

mod common;

use common::{right, same, survey};
use mimamsa_data::{Data, Progress, Rows, Value};
use mimamsa_stats::{
    Checked, CompareMeans, CompareWith, Correlate, Correlation, CrossTabulate, Describe, Lacking, MeansCompared, Size, Spreading, Strength, Tried, compare_means, correlate, cross_tabulate, describe,
};
use serde_json::Value as Json;

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|n| n.to_string()).collect()
}

fn whole(data: &Data) -> Rows {
    Rows::All(data.rows)
}

#[track_caller]
fn all(what: &str, ours: &[f64], right: &Json, off: f64) {
    let right = right.as_array().unwrap_or_else(|| panic!("there is nothing to compare {what} with"));
    assert_eq!(ours.len(), right.len(), "{what}");
    for (i, (ours, right)) in ours.iter().zip(right).enumerate().filter(|(_, (_, r))| r.is_number()) {
        same(&format!("{what} {i}"), *ours, right, off * right.as_f64().unwrap().abs().max(1.0));
    }
}

#[track_caller]
fn tested(what: &str, ours: &Checked, right: &Json) {
    same(what, ours.value, &right["value"], 1e-9 * ours.value.abs().max(1.0));
    same(&format!("p of {what}"), ours.p, &right["p"], 1e-9);
}

fn described(ours: &Spreading, missing: usize, right: &Json) {
    same("rows", ours.rows as f64, &right["n"], 0.0);
    same("missing", missing as f64, &right["missing"], 0.0);
    same("mean", ours.mean, &right["mean"], 1e-10);
    same("error", ours.error, &right["se"], 1e-10);
    same("deviation", ours.deviation, &right["sd"], 1e-10);
    all("interval", &ours.interval, &right["interval"], 1e-9);
    all("quartiles", &ours.five, &right["five"], 1e-12);
    all("skewness", &ours.skewness, &right["skewness"], 1e-9);
    all("kurtosis", &ours.kurtosis, &right["kurtosis"], 1e-9);
    tested("Shapiro-Wilk", &ours.shapiro.unwrap(), &right["shapiro"]);
    match ours.lilliefors {
        Some(l) => tested("Lilliefors", &l, &right["lilliefors"]),
        None => assert!(ours.rows < 5),
    }
}

#[test]
fn descriptions_are_those_of_r() {
    let (data, right) = (survey(), right("basics.json"));
    let of = |rows: &Rows, variables: &[&str], by: &str| describe(&data, rows, &Describe { variables: names(variables), by: by.into(), level: 0.05 }, &Progress::default()).unwrap();
    let found = of(&whole(&data), &["age", "QUAL1"], "");
    for d in &found.all {
        described(&d.spreading, d.missing, &right["describe"][&d.variable]);
        assert_eq!(d.shape.counts.iter().sum::<u32>() as usize, d.spreading.rows);
        assert_eq!(d.group, None);
    }
    for (rows, name) in [(9, "few"), (3, "three")] {
        let found = of(&Rows::All(rows), &["age"], "");
        described(&found.all[0].spreading, found.all[0].missing, &right["describe"][name]);
    }
    let found = of(&whole(&data), &["LOY1"], "region");
    assert_eq!(found.groups, ["1", "2", "3", "4"]);
    for (d, group) in found.all.iter().zip(&found.groups) {
        described(&d.spreading, d.missing, &right["describe"]["region"][group]);
    }
}

fn student(what: &str, ours: &Tried, right: &Json) {
    let d = &ours.difference;
    for (name, ours, key) in [("difference", d.value, "difference"), ("error", d.error, "se"), ("t", d.t, "t"), ("freedom", ours.freedom, "freedom"), ("p", d.p, "p")] {
        same(&format!("{name} of {what}"), ours, &right[key], 1e-9 * ours.abs().max(1.0));
    }
    all(what, &d.interval, &right["interval"], 1e-9);
}

fn sized(what: &str, ours: &Size, right: &Json) {
    same(what, ours.value, &right["value"], 1e-10);
    // R looks for the ends only this closely.
    all(what, &ours.interval, &right["interval"], 2e-5);
}

fn means(how: &CompareMeans) -> MeansCompared {
    let data = survey();
    compare_means(&data, &whole(&data), how, &Progress::default()).unwrap().all.remove(0)
}

#[test]
fn t_tests_are_those_of_r() {
    let right = right("basics.json");
    let found = means(&CompareMeans { variables: names(&["SAT1"]), by: "customer".into(), ..CompareMeans::default() });
    let r = &right["groups"];
    student("equal", &found.test, &r["equal"]);
    student("Welch", &found.welch.unwrap(), &r["welch"]);
    let levene = found.levene.unwrap();
    (0..2).for_each(|i| tested("Levene", &levene[i], &r["levene"][i]));
    (0..2).for_each(|i| tested("Shapiro-Wilk", &found.sides[i].shapiro.unwrap(), &r["shapiro"][i]));
    let ranks = found.ranks.unwrap();
    same("U", ranks.value, &r["ranks"]["value"], 1e-9);
    same("p of U", ranks.p, &r["ranks"]["p"], 1e-10);
    same("effect of U", ranks.effect, &r["ranks"]["effect"], 1e-10);
    all("mean ranks", &ranks.means, &r["ranks"]["means"], 1e-10);
    sized("d", &found.effect[0], &r["d"]);
    sized("g", &found.effect[1], &r["g"]);

    let pairs = CompareMeans { against: CompareWith::Pairs, variables: names(&["QUAL1", "QUAL2"]), ..CompareMeans::default() };
    let value = CompareMeans { against: CompareWith::Value, variables: names(&["SAT1"]), value: 5.0, ..CompareMeans::default() };
    for (name, how) in [("pairs", pairs), ("value", value)] {
        let (found, r) = (means(&how), &right[name]);
        student(name, &found.test, &r["test"]);
        sized("d", &found.effect[0], &r["d"]);
        sized("g", &found.effect[1], &r["g"]);
        tested("Shapiro-Wilk", &found.shapiro.unwrap(), &r["shapiro"]);
        let ranks = found.ranks.unwrap();
        same("V", ranks.value, &r["ranks"]["value"], 1e-9);
        same("p of V", ranks.p, &r["ranks"]["p"], 1e-10);
        same("effect of V", ranks.effect, &r["ranks"]["effect"], 1e-10);
    }
}

#[test]
fn groups_to_compare_can_be_chosen() {
    let data = survey();
    let how = |first: Option<f64>, second: Option<f64>| CompareMeans {
        variables: names(&["SAT1"]),
        by: "region".into(),
        first: first.map(Value::Number),
        second: second.map(Value::Number),
        ..CompareMeans::default()
    };
    let test = |how: &CompareMeans| compare_means(&data, &whole(&data), how, &Progress::default());
    assert!(test(&how(None, None)).unwrap_err().contains("Choose which two groups"));
    assert!(test(&how(Some(1.0), Some(9.0))).unwrap_err().contains("No row"));
    assert!(test(&how(Some(2.0), Some(2.0))).unwrap_err().starts_with("Choose"));
    let (one, other) = (test(&how(Some(2.0), Some(4.0))).unwrap(), test(&how(Some(4.0), Some(2.0))).unwrap());
    assert_eq!(one.groups, ["2", "4"]);
    assert!((one.all[0].test.difference.value + other.all[0].test.difference.value).abs() < 1e-12);
    // With two values, one is enough, whichever it is.
    for (first, second, groups) in [(Some(2.0), None, ["2", "1"]), (None, Some(1.0), ["2", "1"]), (Some(1.0), None, ["1", "2"]), (None, None, ["1", "2"])] {
        let how = CompareMeans { by: "customer".into(), ..how(first, second) };
        assert_eq!(test(&how).unwrap().groups, groups);
    }
}

fn strength(what: &str, ours: &Strength, right: &Json, off: f64) {
    all(what, &[ours.value, ours.error], right, off);
}

#[test]
fn crosstabs_are_those_of_r() {
    let mut data = survey();
    let right = &right("basics.json")["crossed"];
    // A variable that says whether satisfaction is above 5.
    let sat = data.find("SAT1").unwrap();
    let high: Vec<f64> = (0..data.rows).map(|row| data.answers(sat).number(row)).map(|v| if v.is_nan() { v } else { f64::from(u8::from(v > 5.0)) }).collect();
    data.columns.push(mimamsa_data::Column::from_numbers(&high));
    data.variables.push(mimamsa_data::Variable::new("high"));
    for (name, rows, columns) in [("fourfold", "customer", "high"), ("larger", "region", "QUAL1"), ("same", "QUAL1", "QUAL2")] {
        let found = cross_tabulate(&data, &whole(&data), &CrossTabulate { rows: rows.into(), columns: columns.into(), level: 0.05 }, &Progress::default()).unwrap();
        let r = &right[name];
        let flat = |m: &mimamsa_stats::Mat| (0..m.rows).flat_map(|i| m.row(i).to_vec()).collect::<Vec<_>>();
        all("counts", &flat(&found.counts), &r["counts"], 0.0);
        all("expected", &flat(&found.expected), &r["expected"], 1e-10);
        all("residuals", &flat(&found.residuals), &r["residuals"], 1e-9);
        tested("chi2", &found.chi2, &r["chi2"]);
        tested("likelihood", &found.likelihood, &r["likelihood"]);
        tested("linear", &found.linear.unwrap(), &r["linear"]);
        same("V", found.cramer, &r["cramer"], 1e-10);
        let [gamma, tau] = found.ordered.unwrap();
        strength("gamma", &gamma, &r["gamma"], 1e-7);
        strength("tau", &tau, &r["tau"], 1e-7);
        assert_eq!((found.fourfold.is_some(), found.agreed.is_some()), (name == "fourfold", name == "same"), "{name}");
        if let Some(f) = found.fourfold {
            tested("corrected", &f.corrected, &r["corrected"]);
            same("Fisher", f.fisher, &r["fisher"], 1e-10);
            strength("odds", &f.odds, &r["odds"], 1e-10);
            strength("risk", &f.risk, &r["risk"], 1e-10);
        }
        if let Some(a) = found.agreed {
            strength("kappa", &a.kappa, &r["kappa"], 1e-7);
            tested("moved", &a.moved.unwrap(), &r["moved"]);
        }
    }
}

#[test]
fn correlations_are_those_of_r() {
    let data = survey();
    let right = &right("basics.json")["correlations"];
    let of = |method: Correlation, beyond: &[&str]| {
        let how = Correlate { variables: names(&["QUAL1", "SAT1"]), beyond: names(beyond), method, ..Correlate::default() };
        correlate(&data, &whole(&data), &how, &Progress::default()).unwrap().pairs[0]
    };
    let with = ["PRICE1", "age"];
    for (name, method, beyond) in [
        ("pearson", Correlation::Pearson, &[][..]),
        ("spearman", Correlation::Spearman, &[]),
        ("kendall", Correlation::Kendall, &[]),
        ("partial", Correlation::Pearson, &with),
        ("ranks", Correlation::Spearman, &with),
    ] {
        let (found, r) = (of(method, beyond), &right[name]);
        same("rows", found.rows as f64, &r["n"], 0.0);
        same(name, found.value, &r["value"], 1e-10);
        same(&format!("t of {name}"), found.t, &r["t"], 1e-8);
        same(&format!("p of {name}"), found.p, &r["p"], 1e-10);
        all(name, &found.interval, &r["interval"], 1e-9);
    }
    // With all rows that are whole, every correlation has the same ones.
    let how = Correlate { variables: names(&["QUAL1", "SAT1", "LOY1"]), missing: Lacking::Listwise, ..Correlate::default() };
    let found = correlate(&data, &whole(&data), &how, &Progress::default()).unwrap();
    assert!(found.pairs.iter().all(|p| p.rows == found.rows) && found.rows + found.left_out == data.rows);
    assert!(found.pairs.iter().all(|p| p.adjusted >= p.p));
}
