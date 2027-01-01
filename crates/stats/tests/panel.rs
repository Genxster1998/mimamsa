//! Compares panel regressions with what R's plm finds. `scripts/test-panel`
//! makes the file with the right numbers.

mod common;

use common::{example, right, same};
use mimamsa_data::{Progress, Rows};
use mimamsa_stats::{Checked, Panel, PanelModel, RegressPanel, regress_panel};
use serde_json::Value as Json;

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|n| n.to_string()).collect()
}

fn how(model: PanelModel, clustered: bool) -> RegressPanel {
    RegressPanel {
        dependent: "sales".into(),
        independent: names(&["advertising", "price", "staff"]),
        categories: names(&["industry"]),
        unit: "company".into(),
        time: "year".into(),
        model,
        clustered,
        ..RegressPanel::default()
    }
}

fn of(how: &RegressPanel) -> Result<Panel, String> {
    let data = example("simulated-panel.csv");
    regress_panel(&data, &Rows::All(data.rows), how, &Progress::default())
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

#[test]
fn models_are_those_of_plm() {
    let right = right("panel.json");
    for (name, model) in [
        ("fixed", PanelModel::Fixed),
        ("fixed_both", PanelModel::FixedBoth),
        ("random", PanelModel::Random),
        ("pooled", PanelModel::Pooled),
        ("between", PanelModel::Between),
        ("differences", PanelModel::Differences),
    ] {
        let r = &right[name];
        for clustered in [false, true] {
            let found = of(&how(model, clustered)).unwrap();
            let fit = &found.fits[0];
            assert_eq!((fit.model, found.fits.len()), (model, 6));
            let what = |w: &str| format!("{w} of {name}");
            let list: Vec<_> = fit.intercept.iter().chain(fit.coefficients.iter().flatten()).collect();
            all(&what("b"), list.iter().map(|c| c.value), &r["b"], 1e-8);
            all(&what("errors"), list.iter().map(|c| c.error), &r[if clustered { "clustered" } else { "se" }], 1e-8);
            same(&what("rows"), fit.rows as f64, &r["rows"], 0.0);
            same(&what("freedom"), fit.freedom, &r["left"], 0.0);
            all(&what("R²"), fit.r2, &r["r2"], 1e-9);
            if !clustered {
                all(&what("p"), list.iter().map(|c| c.p), &r["p"], 1e-9);
                let wald = fit.test.value * if model == PanelModel::Random { 1.0 } else { fit.test.freedom[0] };
                same(&what("Wald"), wald, &r["wald"], 1e-7 * wald);
            }
        }
    }
}

#[test]
fn tests_are_those_of_plm() {
    let right = right("panel.json");
    let found = of(&how(PanelModel::Fixed, true)).unwrap();
    let tested = |what: &str, ours: &Option<Checked>| {
        let ours = ours.unwrap();
        same(what, ours.value, &right[what]["value"], 1e-7 * ours.value.abs().max(1.0));
        same(&format!("p of {what}"), ours.p, &right[what]["p"], 1e-8);
    };
    tested("units_differ", &found.units_differ);
    tested("times_differ", &found.times_differ);
    tested("lagrange", &found.lagrange);
    tested("hausman", &found.hausman);
    tested("serial", &found.serial);
    all("variances", found.parts.unwrap()[..2].iter().map(|s| s * s), &right["variances"], 1e-8);
    all("theta", found.theta.unwrap(), &right["theta"], 1e-9);
    same("effects", found.parts_fixed.unwrap()[0], &right["effects"], 1e-8);
    assert_eq!((found.rows, found.units, found.times.len(), found.each[2]), (914, 120, 8, 8.0));
    assert_eq!(found.times.iter().map(|t| t.rows).sum::<usize>(), 914);
}

#[test]
fn what_never_changes_has_no_effect_within_units() {
    let found = of(&how(PanelModel::Fixed, true)).unwrap();
    assert_eq!(found.terms, ["advertising", "price", "staff", "industry: 2", "industry: 3"]);
    assert_eq!(found.fits[0].coefficients.iter().map(Option::is_some).collect::<Vec<_>>(), [true, true, true, false, false]);
    // What was true of these companies.
    for (found, real) in found.fits[0].coefficients.iter().flatten().zip([1.5, -0.8, 0.4]) {
        assert!((found.value - real).abs() < 3.0 * found.error, "{found:?} should be near {real}");
    }
    let only = RegressPanel { independent: Vec::new(), ..how(PanelModel::Fixed, true) };
    assert!(of(&only).unwrap_err().contains("Choose random effects"));
    let wrong = RegressPanel { unit: "industry".into(), categories: Vec::new(), ..how(PanelModel::Fixed, true) };
    assert!(of(&wrong).unwrap_err().contains("more than one row"));
}
