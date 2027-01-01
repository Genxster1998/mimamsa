//! Compares CB-SEM by other estimators and in several groups with what lavaan
//! finds. `scripts/test-cbsem-more` makes the file with the right numbers.

use std::sync::Arc;

use mimamsa_data::{Column, Data, Gaps, Progress, Rows};
use mimamsa_model::{Model, Param};
use mimamsa_stats::{
    Alike, Bootstrap, CbEstimate, CbFits, CbGroups, CbSem, Estimator, Layout, Level, Means, Part, Products, Reason, Relation, Rivals, Sample, Scale, bootstrap_cb, compare_cb, estimate_cb,
    estimate_cb_groups, invariance,
};
use serde_json::Value;

mod cb;

use cb::*;

/// Answers that are far from normally distributed.
fn bent() -> Data {
    let mut data = survey();
    for (name, bend) in [("LOY1", (|x| x * x / 4.0) as fn(f64) -> f64), ("SAT2", |x| (x / 4.0).exp())] {
        let at = data.find(name).unwrap();
        let values: Vec<f64> = (0..data.rows).map(|row| bend(data.answers(at).number(row))).collect();
        data.columns[at] = Column::from_numbers(&values);
    }
    data
}

fn small() -> Model {
    model(&[QUAL, SAT, LOY], &[("QUAL", "SAT"), ("SAT", "LOY")])
}

fn exact(estimator: Estimator) -> CbSem {
    CbSem { estimator, stop: 9, changes_from: 0.0, ..CbSem::default() }
}

fn rows_of(data: &Data, group: &str, value: f64, only: impl Fn(usize) -> bool) -> Rows {
    let at = data.find(group).unwrap();
    Rows::These(Arc::new((0..data.rows).filter(|row| data.answers(at).number(*row) == value && only(*row)).map(|row| row as u32).collect()))
}

/// The groups of unequal size that the script has too.
fn customers(layout: &Layout) -> Vec<Sample> {
    let data = bent();
    let of = |value: f64| Sample::new(&data, &rows_of(&data, "customer", value, |row| value == 2.0 || row < 300), &layout.variables, Gaps::Mean, &Progress::default()).unwrap();
    vec![of(1.0), of(2.0)]
}

fn together(m: &Model, how: &CbSem, alike: &Alike) -> (Vec<Layout>, CbGroups) {
    let layouts = Layout::alike(m, how, 2, alike).unwrap();
    let samples = customers(&layouts[0]);
    let e = estimate_cb_groups(&layouts, &samples, how, &Progress::default()).unwrap();
    (layouts, e)
}

const OFF: f64 = 2e-5;

fn compare_numbers(what: &str, layout: &Layout, e: &CbEstimate, right: &Value, off: f64) {
    for (n, v) in layout.numbers.iter().zip(&e.numbers) {
        let Some(right) = keys(&n.of).iter().find_map(|k| right.get(k.replace(" × ", "x"))) else { panic!("{what}: lavaan has no {}", n.name) };
        same(&format!("{what}: {}", n.name), v.value, &right["est"], off);
        same(&format!("{what}: error of {}", n.name), v.error, &right["se"], off);
        if right["std"].is_number() && v.standard.is_finite() {
            same(&format!("{what}: {}, standardized", n.name), v.standard, &right["std"], 1.5 * off);
            if right["std_se"].is_number() {
                same(&format!("{what}: error of {}, standardized", n.name), v.standard_error, &right["std_se"], 5.0 * off);
            }
        }
    }
}

fn compare_fit(what: &str, fit: &CbFits, right: &Value) {
    let of = |name: &str, ours: f64| {
        if right[name].is_number() {
            same(&format!("{what}: {name}"), ours, &right[name], if name.contains("chisq") { 1e-4 } else { OFF });
        }
    };
    let (plain, null) = (&fit[0], &fit[1]);
    for (name, ours) in [
        ("npar", plain.parameters),
        ("chisq", plain.chi2),
        ("df", plain.freedom),
        ("baseline.chisq", null.chi2),
        ("baseline.df", null.freedom),
        ("cfi", plain.cfi),
        ("tli", plain.tli),
        ("nfi", plain.nfi),
        ("rmsea", plain.rmsea),
        ("srmr", plain.srmr),
    ] {
        // lavaan has no NFI for models with more degrees of freedom than that one.
        assert!(right[name].is_number() || name == "nfi", "{what}: no {name}");
        of(name, ours);
    }
    if plain.p.is_finite() {
        for (name, ours) in [("pvalue", plain.p), ("rmsea.ci.lower", plain.rmsea_range[0]), ("rmsea.ci.upper", plain.rmsea_range[1]), ("rmsea.pvalue", plain.close)] {
            of(name, ours);
        }
    }
    for (name, ours) in [("logl", plain.log_likelihood), ("aic", plain.aic), ("bic", plain.bic), ("bic2", plain.abic)] {
        assert!(right[name].is_number() == ours.is_finite(), "{what}: {name}");
        of(name, ours);
    }
    assert_eq!(fit.scaled.is_some(), right["chisq.scaled"].is_number(), "{what}");
    let Some(scaled) = &fit.scaled else { return };
    let [own, nothing] = &scaled.fit;
    for (name, ours) in [
        ("chisq.scaled", own.chi2),
        ("df.scaled", own.freedom),
        ("pvalue.scaled", own.p),
        ("chisq.scaling.factor", scaled.scaling[0].factor),
        ("baseline.chisq.scaled", nothing.chi2),
        ("baseline.df.scaled", nothing.freedom),
        ("baseline.chisq.scaling.factor", scaled.scaling[1].factor),
        ("cfi.scaled", own.cfi),
        ("tli.scaled", own.tli),
        ("nfi.scaled", own.nfi),
        ("rmsea.scaled", own.rmsea),
        ("rmsea.ci.lower.scaled", own.rmsea_range[0]),
        ("rmsea.ci.upper.scaled", own.rmsea_range[1]),
        ("rmsea.pvalue.scaled", own.close),
    ] {
        assert!(right[name].is_number() || name == "nfi.scaled", "{what}: no {name}");
        of(name, ours);
    }
    if let Some(robust) = &scaled.robust {
        for (name, ours) in [
            ("cfi.robust", robust.cfi),
            ("tli.robust", robust.tli),
            ("rmsea.robust", robust.rmsea),
            ("rmsea.ci.lower.robust", robust.rmsea_range[0]),
            ("rmsea.ci.upper.robust", robust.rmsea_range[1]),
            ("rmsea.pvalue.robust", robust.close),
        ] {
            assert!(right[name].is_number(), "{what}: no {name}");
            of(name, ours);
        }
    }
}

/// How sure the residuals are, where there is more than noise.
fn compare_residuals(what: &str, layout: &Layout, e: &CbEstimate, right: &Value) {
    for (i, a) in layout.variables.iter().enumerate() {
        for (j, b) in layout.variables.iter().enumerate() {
            let z = right[a][b].as_f64().unwrap_or(0.0);
            // What is reproduced exactly has no error, but that of rounding.
            if z.abs() > 0.05 && z.abs() < 1e3 {
                assert!((e.residuals[(i, j)] / z - 1.0).abs() < 2e-3, "{what}: residual of {a} and {b} is {} and not {z}", e.residuals[(i, j)]);
            }
        }
    }
}

fn compare_indices(what: &str, e: &CbEstimate, group: usize, right: &Value, much: f64) {
    let mut seen = 0;
    for index in right.as_array().unwrap().iter().filter(|i| i["group"] == group) {
        let of = index["of"].as_str().unwrap();
        // lavaan also has some that say the same as others.
        let Some(own) = e.changes.iter().find(|c| c.reason == Reason::Missing && keys(&c.of).iter().any(|k| k == of)) else { continue };
        seen += 1;
        let of_lavaan = |key: &str| Value::from(index[key].as_f64().unwrap() * much);
        same(&format!("{what}: index of {of}"), own.index, &of_lavaan("mi"), 1e-4);
        same(&format!("{what}: change of {of}"), own.change, &of_lavaan("epc"), 1e-4);
        same(&format!("{what}: standardized change of {of}"), own.standard, &of_lavaan("sepc"), 1e-4);
    }
    assert!(seen > 8, "{what}: {seen}");
}

fn sample(layout: &Layout) -> Sample {
    let data = bent();
    Sample::new(&data, &Rows::All(data.rows), &layout.variables, Gaps::Mean, &Progress::default()).unwrap()
}

#[test]
fn all_estimators_are_those_of_lavaan() {
    let right = right("cbsem-more.json");
    for estimator in Estimator::ALL {
        for (means, key) in [(Means::None, "estimators"), (Means::Indicators, "means")] {
            let what = format!("{} with {} means", estimator.short(), means.name());
            let right = &right[key][estimator.short()];
            let how = CbSem { means, ..exact(estimator) };
            let layout = Layout::new(&small(), &how).unwrap();
            let e = estimate_cb(&layout, &sample(&layout), &how, &Progress::default()).unwrap();
            println!("{what}: {} rounds", e.rounds);
            compare_numbers(&what, &layout, &e, &right["estimates"], OFF);
            compare_fit(&what, &e.fit, &right["fit"]);
            // For MLR, lavaan takes the errors that the model implies for them.
            if estimator != Estimator::Mlr {
                compare_residuals(&what, &layout, &e, &right["standardized"]);
            }
            if right["indices"].is_array() {
                // For least squares, lavaan takes away one row twice and once too often.
                compare_indices(&what, &e, 1, &right["indices"], if estimator == Estimator::Ml { 1.0 } else { 500.0 / 499.0 });
            }
        }
    }
}

#[test]
fn changes_allow_for_answers_that_are_not_normal() {
    let right = right("cbsem-more.json");
    for estimator in [Estimator::Mlm, Estimator::Uls, Estimator::Dwls] {
        let how = exact(estimator);
        let layout = Layout::new(&small(), &how).unwrap();
        let e = estimate_cb(&layout, &sample(&layout), &how, &Progress::default()).unwrap();
        for (of, right) in right["robust"][estimator.short()].as_object().unwrap() {
            let own = e.changes.iter().find(|c| keys(&c.of).contains(of)).unwrap();
            same(&format!("{}: index of {of}", estimator.short()), own.index, &right["mi"], 1e-4);
            same(&format!("{}: change of {of}", estimator.short()), own.change, &right["epc"], 1e-4);
        }
    }
}

#[test]
fn groups_are_those_of_lavaan() {
    let right = right("cbsem-more.json");
    let steps = [
        (Level::Configural, "configural", ""),
        (Level::Weak, "weak", "configural"),
        (Level::Strong, "strong", "weak"),
        (Level::StrongMeans, "strong_means", "strong"),
        (Level::Strict, "strict", "strong"),
        (Level::StrictMeans, "strict_means", "strict"),
    ];
    for estimator in [Estimator::Ml, Estimator::Mlm, Estimator::Mlr, Estimator::Gls, Estimator::Uls, Estimator::Dwls] {
        let right = &right["groups"]["customer"][estimator.short()];
        let how = CbSem { means: Means::Indicators, ..exact(estimator) };
        let mut fits: Vec<(&str, CbFits)> = Vec::new();
        for (level, name, after) in steps {
            let what = format!("{}, {name}", estimator.short());
            let (layouts, e) = together(&small(), &how, &Alike { level, ..Alike::default() });
            compare_fit(&what, &e.fit, &right["fit"][name]);
            if right[name].is_array() {
                for g in 0..2 {
                    compare_numbers(&format!("{what}, group {g}"), &layouts[g], &e.each[g], &right[name][g], OFF);
                }
            }
            if let Some((_, before)) = fits.iter().find(|(n, _)| *n == after) {
                let test = before.against(&e.fit).unwrap();
                let right = &right["tests"][name];
                same(&format!("{what}: difference"), test.chi2, &right["chi2"], 1e-4);
                same(&format!("{what}: difference in freedom"), test.freedom, &right["df"], 1e-9);
                same(&format!("{what}: p of difference"), test.p, &right["p"], 1e-4);
                assert!(e.fit.against(before).is_none());
            }
            fits.push((name, e.fit));
        }
    }
}

#[test]
fn more_than_two_groups_are_those_of_lavaan() {
    let right = &right("cbsem-more.json")["groups"]["region"]["ML"];
    let how = CbSem { means: Means::Indicators, ..exact(Estimator::Ml) };
    let layouts = Layout::alike(&small(), &how, 4, &Alike { level: Level::Strong, ..Alike::default() }).unwrap();
    // Here, missing answers were filled over all rows.
    let mut data = bent();
    for name in &layouts[0].variables {
        let at = data.find(name).unwrap();
        let values: Vec<f64> = (0..data.rows).map(|row| data.answers(at).number(row)).collect();
        let there: Vec<f64> = values.iter().copied().filter(|v| !v.is_nan()).collect();
        let mean = there.iter().sum::<f64>() / there.len() as f64;
        data.columns[at] = Column::from_numbers(&values.iter().map(|v| if v.is_nan() { mean } else { *v }).collect::<Vec<_>>());
    }
    let samples: Vec<Sample> = (1..=4).map(|g| Sample::new(&data, &rows_of(&data, "region", f64::from(g), |_| true), &layouts[0].variables, Gaps::Mean, &Progress::default()).unwrap()).collect();
    let e = estimate_cb_groups(&layouts, &samples, &how, &Progress::default()).unwrap();
    // lavaan stops before it is quite there.
    assert!(e.fit[0].chi2 < right["fit"]["strong"]["chisq"].as_f64().unwrap());
    compare_fit("regions", &e.fit, &right["fit"]["strong"]);
    for g in 0..4 {
        compare_numbers(&format!("region {g}"), &layouts[g], &e.each[g], &right["strong"][g], 1e-4);
    }
    assert_eq!(e.contrasts.iter().map(|c| c.groups).collect::<Vec<_>>(), [[0, 1], [0, 2], [1, 2], [0, 3], [1, 3], [2, 3]]);
}

#[test]
fn differences_between_groups_are_tested() {
    let right = right("cbsem-more.json");
    let (layouts, e) = together(&small(), &exact(Estimator::Ml), &Alike { level: Level::Weak, ..Alike::default() });
    let at = |of: Param| layouts[0].numbers.iter().position(|n| n.of == of).unwrap();
    let c = &e.contrasts[0];
    let own = c.numbers[at(path("QUAL", "SAT"))];
    same("difference of paths", own.value, &right["contrast"]["path"]["est"], OFF);
    same("its error", own.error, &right["contrast"]["path"]["se"], OFF);
    let indirect = c.indirect.0[0][2];
    same("difference of indirect effects", indirect.value, &right["contrast"]["indirect"]["est"], OFF);
    same("its error", indirect.error, &right["contrast"]["indirect"]["se"], OFF);
    // What is shared can't differ.
    let shared = c.numbers[at(loading("QUAL", "QUAL2"))];
    assert_eq!((shared.value, shared.error), (0.0, 0.0));

    // What would fit better if it weren't the same in both.
    let (_, e) = together(&small(), &exact(Estimator::Ml), &Alike { level: Level::Strong, ..Alike::default() });
    for released in right["released"].as_array().unwrap() {
        let of = released["of"].as_str().unwrap();
        let own = e.each.iter().flat_map(|e| &e.changes).find(|c| c.reason == Reason::Equal && keys(&c.of).iter().any(|k| k == of)).unwrap_or_else(|| panic!("{of} isn't there"));
        same(&format!("index of {of}"), own.index, &released["mi"], 1e-3);
    }
    let (_, e) = together(&small(), &exact(Estimator::Ml), &Alike::default());
    for g in 0..2 {
        compare_indices("plain", &e.each[g], g + 1, &right["plain"]["indices"], 1.0);
        compare_residuals("plain", &layouts[g], &e.each[g], &right["plain"]["standardized"][(g + 1).to_string()]);
    }
}

#[test]
fn some_numbers_may_differ_all_the_same() {
    let right = right("cbsem-more.json");
    let except = vec![loading("LOY", "LOY2"), Param::Intercept { indicator: "LOY2".into() }];
    let whole = [
        ("partial", CbSem::default(), Alike { level: Level::Strong, except, ..Alike::default() }),
        ("unit", CbSem { scale: Scale::Variance, ..CbSem::default() }, Alike { level: Level::Weak, ..Alike::default() }),
        ("paths", CbSem::default(), Alike { level: Level::Weak, paths: true, ..Alike::default() }),
    ];
    for (name, how, alike) in whole {
        let (layouts, e) = together(&small(), &CbSem { stop: 9, ..how }, &alike);
        compare_fit(name, &e.fit, &right[name]["fit"]);
        for g in 0..2 {
            compare_numbers(name, &layouts[g], &e.each[g], &right[name]["estimates"][g], OFF);
        }
    }
}

fn moderated() -> Model {
    let mut m = model(&[QUAL, SAT, SWITCH, LOY], &[("QUAL", "SAT"), ("SAT", "LOY"), ("SWITCH", "LOY")]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    m
}

/// A model's products are made from these rows.
fn multiplied(layout: &Layout, how: &CbSem) -> Sample {
    let data = survey();
    let rows = Rows::All(data.rows);
    let data = layout.data(&data, std::slice::from_ref(&rows), how.missing, &Progress::default()).unwrap();
    Sample::new(&data, &rows, &layout.variables, how.missing, &Progress::default()).unwrap()
}

#[test]
fn moderation_is_that_of_lavaan() {
    let right = &right("cbsem-more.json")["moderation"];
    let usual = CbSem { stop: 9, ..CbSem::default() };
    for (name, how) in [
        ("double_mean_centering", usual.clone()),
        ("means", CbSem { means: Means::Indicators, ..usual.clone() }),
        ("matched", CbSem { matched_products: true, products: Products::MeanCentering, ..usual.clone() }),
        ("alone", CbSem { correlate_products: false, ..usual.clone() }),
        ("robust", CbSem { matched_products: true, estimator: Estimator::Mlm, ..usual.clone() }),
        ("as_they_are", CbSem { products: Products::AsTheyAre, ..usual.clone() }),
        ("orthogonalization", CbSem { products: Products::Orthogonalization, ..usual.clone() }),
    ] {
        let layout = Layout::new(&moderated(), &how).unwrap();
        let e = estimate_cb(&layout, &multiplied(&layout, &how), &how, &Progress::default()).unwrap();
        compare_fit(name, &e.fit, &right[name]["fit"]);
        compare_numbers(name, &layout, &e, &right[name]["estimates"], 1e-4);
        let [effect, low, middle, high] = e.slopes[0][..] else { panic!("not three") };
        for (what, ours) in [("low", low), ("middle", middle), ("high", high)] {
            if let Some(right) = right[name]["slopes"].get(what) {
                same(&format!("{name}: {what}"), ours.value, &right["est"], 1e-4);
                same(&format!("{name}: error of {what}"), ours.error, &right["se"], 1e-4);
            }
        }
        // Standardized, the slopes are as far apart as the effect is large.
        assert!((high.standard - middle.standard - effect.standard).abs() < 1e-9 && (middle.standard - low.standard - effect.standard).abs() < 1e-9);
    }
}

#[test]
fn quadratic_effects_are_those_of_lavaan() {
    let right = &right("cbsem-more.json")["moderation"]["square"];
    let mut m = model(&[QUAL, LOY], &[("QUAL", "LOY")]);
    m.moderate("QUAL", "LOY", &["QUAL".into()]).unwrap();
    let how = CbSem { matched_products: true, stop: 9, ..CbSem::default() };
    let layout = Layout::new(&m, &how).unwrap();
    let e = estimate_cb(&layout, &multiplied(&layout, &how), &how, &Progress::default()).unwrap();
    compare_fit("square", &e.fit, &right["fit"]);
    for (what, ours) in [("low", e.slopes[0][1]), ("high", e.slopes[0][3])] {
        same(what, ours.value, &right["slopes"][what]["est"], 1e-4);
        same(what, ours.error, &right["slopes"][what]["se"], 1e-4);
    }
}

#[test]
fn moderation_differs_between_groups() {
    let right = &right("cbsem-more.json")["moderation"]["groups"];
    let how = CbSem { matched_products: true, products: Products::MeanCentering, stop: 9, ..CbSem::default() };
    let layouts = Layout::alike(&moderated(), &how, 2, &Alike { level: Level::Weak, ..Alike::default() }).unwrap();
    // The script fills missing answers over both groups.
    let mut data = survey();
    for name in layouts[0].variables.iter().filter(|v| !layouts[0].times.iter().any(|t| t.name == **v)) {
        let at = data.find(name).unwrap();
        let values: Vec<f64> = (0..data.rows).map(|row| data.answers(at).number(row)).collect();
        let there: Vec<f64> = values.iter().copied().filter(|v| !v.is_nan()).collect();
        let mean = there.iter().sum::<f64>() / there.len() as f64;
        data.columns[at] = Column::from_numbers(&values.iter().map(|v| if v.is_nan() { mean } else { *v }).collect::<Vec<_>>());
    }
    let rows = [1.0, 2.0].map(|g| rows_of(&data, "customer", g, |_| true));
    let data = layouts[0].data(&data, &rows, how.missing, &Progress::default()).unwrap();
    let samples = rows.map(|r| Sample::new(&data, &r, &layouts[0].variables, how.missing, &Progress::default()).unwrap());
    let e = estimate_cb_groups(&layouts, &samples, &how, &Progress::default()).unwrap();
    compare_fit("groups", &e.fit, &right["fit"]);
    for (what, ours) in [("m1", e.each[0].slopes[0][2]), ("m2", e.each[1].slopes[0][2]), ("difference", e.contrasts[0].slopes[0][2])] {
        same(what, ours.value, &right["slopes"][what]["est"], 1e-4);
        same(&format!("error of {what}"), ours.error, &right["slopes"][what]["se"], 1e-4);
    }
}

#[test]
fn moderation_is_bootstrapped() {
    let how = CbSem::default();
    let layout = Layout::new(&moderated(), &how).unwrap();
    let sample = multiplied(&layout, &how);
    let e = estimate_cb(&layout, &sample, &how, &Progress::default()).unwrap();
    let b = bootstrap_cb(&layout, &sample, &how, &Bootstrap { samples: 200, ..Bootstrap::default() }, 1, &e, &Progress::default()).unwrap();
    for (part, standard) in [(Part::Slopes, false), (Part::SlopesStandardized, true)] {
        let tested = &b.parts.iter().find(|(p, _)| *p == part).unwrap().1;
        for (t, own) in tested.iter().zip(&e.slopes[0]) {
            let (value, error) = if standard { (own.standard, own.standard_error) } else { (own.value, own.error) };
            assert!((t.original - value).abs() < 1e-6 && t.deviation > 0.5 * error && t.deviation < 2.0 * error, "{part:?}: {t:?} {own:?}");
        }
    }
}

#[test]
fn samples_vary_as_much_as_the_errors_say() {
    for estimator in Estimator::ALL {
        let how = CbSem { estimator, ..CbSem::default() };
        let layout = Layout::new(&small(), &how).unwrap();
        let sample = sample(&layout);
        let e = estimate_cb(&layout, &sample, &how, &Progress::default()).unwrap();
        let b = bootstrap_cb(&layout, &sample, &how, &Bootstrap { samples: 200, ..Bootstrap::default() }, 1, &e, &Progress::default()).unwrap();
        let tested = &b.parts.iter().find(|(p, _)| *p == Part::Numbers).unwrap().1;
        for ((n, t), own) in layout.numbers.iter().zip(tested).zip(&e.numbers).filter(|(_, own)| own.error > 0.0) {
            // Those that suppose normally distributed answers are wrong about these.
            if matches!(n.of, Param::Path { .. }) {
                assert!(t.deviation > 0.7 * own.error && t.deviation < 1.5 * own.error, "{}, {}: {} isn't close to {}", estimator.short(), n.name, t.deviation, own.error);
            }
        }
    }
}

/// How long estimators take that go by how the answers vary.
#[test]
#[ignore = "takes a while"]
fn many_rows_and_indicators() {
    let data = survey();
    let names: Vec<String> = whole().constructs.iter().flat_map(|c| c.indicators.iter().map(|i| i.name.clone())).collect();
    let rows = 1_000_000;
    let mut many = Data { rows, ..Data::default() };
    for name in &names {
        let answers = data.answers(data.find(name).unwrap());
        many.variables.push(data.variables[data.find(name).unwrap()].clone());
        many.columns.push(Column::from_numbers(&(0..rows).map(|r| answers.number(r % 500) + ((r * 7919) % 13) as f64 / 13.0).collect::<Vec<_>>()));
    }
    for estimator in Estimator::ALL {
        let how = CbSem { estimator, ..CbSem::default() };
        let layout = Layout::new(&whole(), &how).unwrap();
        let sample = Sample::new(&many, &Rows::All(rows), &layout.variables, how.missing, &Progress::default()).unwrap();
        let clock = std::time::Instant::now();
        estimate_cb(&layout, &sample, &how, &Progress::default()).unwrap();
        let once = clock.elapsed();
        let few = Sample::new(&data, &Rows::All(500), &layout.variables, how.missing, &Progress::default()).unwrap();
        let clock = std::time::Instant::now();
        let e = estimate_cb(&layout, &few, &how, &Progress::default()).unwrap();
        let small = clock.elapsed();
        let clock = std::time::Instant::now();
        let b = bootstrap_cb(&layout, &few, &how, &Bootstrap { samples: 1000, ..Bootstrap::default() }, 1, &e, &Progress::default());
        println!("{}: a million rows {once:.2?}, 500 rows {small:.2?}, 1000 samples {:.2?} {:?}", estimator.short(), clock.elapsed(), b.err());
    }
}

fn compared(a: &Model, b: &Model, how: &CbSem) -> Rivals {
    let layouts = [a, b].map(|m| Layout::new(m, how).unwrap());
    let samples = [0, 1].map(|i| sample(&layouts[i]));
    compare_cb([&layouts[0], &layouts[1]], [&samples[0], &samples[1]], how, &Progress::default()).unwrap()
}

#[test]
fn models_know_what_is_a_special_case() {
    let all = whole();
    let without = |gone: &[(&str, &str)]| {
        let mut m = whole();
        m.paths.retain(|p| !gone.contains(&(p.from.as_str(), p.to.as_str())));
        m
    };
    for estimator in [Estimator::Ml, Estimator::Mlr, Estimator::Dwls] {
        let how = CbSem { estimator, ..CbSem::default() };
        let less = compared(&all, &without(&[("PRICE", "SAT"), ("TRUST", "LOY")]), &how);
        assert_eq!(less.relation, Relation::Within(1));
        let test = less.test.unwrap();
        assert!(test.freedom == 2.0 && test.chi2 > 0.0 && test.factor.is_some() == estimator.is_scaled(), "{test:?}");
        let more = compared(&without(&[("PRICE", "SAT"), ("TRUST", "LOY")]), &all, &how);
        assert_eq!((more.relation, more.test), (Relation::Within(0), Some(test)));
    }
    let how = CbSem::default();
    let apart = compared(&without(&[("PRICE", "SAT")]), &without(&[("TRUST", "LOY"), ("SWITCH", "LOY")]), &how);
    assert_eq!((apart.relation, apart.test), (Relation::Apart, None));
    assert_eq!(compared(&without(&[("PRICE", "SAT")]), &without(&[("TRUST", "LOY")]), &how).relation, Relation::Apart);
    // Turned around, a path explains the same covariances.
    let turned = model(&[QUAL, SAT, LOY], &[("SAT", "QUAL"), ("SAT", "LOY")]);
    assert_eq!(compared(&small(), &turned, &how).relation, Relation::Same);
    // Numbers that are equal are a special case too.
    let mut equal = small();
    for i in ["QUAL2", "QUAL3"] {
        equal.constrain(rule(loading("QUAL", i), None, Some("a"))).unwrap();
    }
    assert_eq!(compared(&equal, &small(), &how).relation, Relation::Within(0));
    let other = Layout::new(&model(&[QUAL, SAT], &[("QUAL", "SAT")]), &how).unwrap();
    let own = Layout::new(&small(), &how).unwrap();
    assert!(compare_cb([&own, &other], [&sample(&own), &sample(&other)], &how, &Progress::default()).is_err_and(|e| e.contains("LOY1 is in one")));
}

#[test]
fn invariance_is_tested_step_by_step() {
    let right = &right("cbsem-more.json")["groups"]["customer"];
    for estimator in [Estimator::Ml, Estimator::Mlr, Estimator::Dwls] {
        // Means are added by themselves.
        let how = exact(estimator);
        let samples = customers(&Layout::new(&small(), &how).unwrap());
        let steps = invariance(&small(), &samples, &how, &Level::STRICT, &[], &Progress::default()).unwrap();
        assert_eq!(steps.iter().map(|s| s.level).collect::<Vec<_>>(), Level::STRICT);
        for (pair, name) in steps.windows(2).zip(["weak", "strong", "strict", "strict_means"]) {
            let test = pair[0].found.fit.against(&pair[1].found.fit).unwrap();
            same(name, test.chi2, &right[estimator.short()]["tests"][name]["chi2"], 1e-4);
        }
    }
    let how = CbSem::default();
    let samples = customers(&Layout::new(&small(), &how).unwrap());
    let free = |except: &[Param]| invariance(&small(), &samples, &how, &Level::BASIC, except, &Progress::default()).unwrap()[1].layouts[0].free;
    assert_eq!(free(&[loading("LOY", "LOY2")]), free(&[]) + 1);
}
