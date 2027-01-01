//! Compares results with those that R finds for the same model and data.
//! `scripts/test-pls` makes the files with the right numbers.

mod common;

use common::{model, right, same, survey};
use mimamsa_data::{Data, Gaps, Progress, Rows};
use mimamsa_model::Model;
use mimamsa_stats::{Bootstrap, Bootstrapped, Estimate, Hold, Interval, Mat, Part, Plan, Pls, Sample, Scheme, StartingWeight, Units, bootstrap, estimate, fit, scores};
use serde_json::Value;

struct Done {
    plan: Plan,
    sample: Sample,
    how: Pls,
    e: Estimate,
}

fn run(m: &Model, how: Pls) -> Done {
    let data = survey();
    let plan = Plan::new(m).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, how.missing, &Progress::default()).unwrap();
    let e = estimate(&plan, &sample, &how).unwrap();
    Done { plan, sample, how, e }
}

fn exact() -> Pls {
    Pls { stop: 11, ..Pls::default() }
}

/// Compares all that seminr reports with an estimate.
fn compare(d: &Done, right: &Value, formative: &[&str]) {
    const OFF: f64 = 1e-8;
    let (plan, e) = (&d.plan, &d.e);
    let table = |what: &str, ours: &Mat| {
        for (i, a) in plan.names.iter().enumerate() {
            for (j, b) in plan.names.iter().enumerate() {
                same(&format!("{what} {a} {b}"), ours[(i, j)], &right[what][a][b], OFF);
            }
        }
    };
    table("total", &e.total);
    table("indirect", &e.indirect);
    for (c, name) in plan.names.iter().enumerate() {
        for (i, v) in plan.items[c].iter().enumerate() {
            let item = &plan.variables[*v];
            same(item, e.weights[c][i], &right["weights"][item], OFF);
            same(item, e.loadings[c][i], &right["loadings"][item], OFF);
            same(item, e.item_vif[c][i], &right["vif_items"][name][item], OFF);
        }
        for (i, from) in plan.before[c].iter().enumerate() {
            let from = &*plan.node(*from);
            same(&format!("{from} > {name}"), e.paths[c][i], &right["paths"][from][name], OFF);
            if e.paths[c].len() > 1 {
                same(&format!("vif {from} > {name}"), e.vif[c][i], &right["vif_paths"][name][from], OFF);
            }
        }
        if plan.is_explained(c) {
            same(&format!("R² of {name}"), e.r2[c], &right["r2"]["Rsq"][name], OFF);
            same(&format!("adjusted R² of {name}"), e.r2_adjusted[c], &right["r2"]["AdjRsq"][name], OFF);
            // seminr takes it from the uncorrected R² even for consistent PLS.
            if !d.how.consistent {
                same(&format!("BIC of {name}"), e.bic[c], &right["bic"][name], 1e-6);
            }
        }
        if !formative.contains(&name.as_str()) {
            for (what, ours) in [("alpha", &e.alpha), ("rhoA", &e.rho_a), ("rhoC", &e.rho_c), ("AVE", &e.ave)] {
                same(&format!("{what} of {name}"), ours[c], &right["reliability"][name][what], OFF);
            }
        }
        for (d, other) in plan.names.iter().enumerate().take(c) {
            let formative = formative.contains(&name.as_str()) || formative.contains(&other.as_str());
            if !formative {
                same(&format!("HTMT {name} {other}"), e.htmt[(c, d)], &right["htmt"][name][other], OFF);
            }
        }
    }
}

#[test]
fn estimates_are_those_of_seminr() {
    let right = right("pls.json");
    let plain = run(&model(&[]), exact());
    compare(&plain, &right["plain"], &[]);
    for (c, a) in plain.plan.names.iter().enumerate() {
        for (d, b) in plain.plan.names.iter().enumerate() {
            same("correlation", plain.e.correlations[(c, d)], &right["plain"]["correlations"][a][b], 1e-8);
        }
        for (v, item) in plain.plan.variables.iter().enumerate() {
            same("cross loading", plain.e.cross[(v, c)], &right["plain"]["cross"][item][a], 1e-8);
        }
        for (i, from) in plain.plan.before[c].iter().enumerate() {
            same("f²", plain.e.f2[c][i], &right["plain"]["f2"][&*plain.plan.node(*from)][a], 1e-8);
        }
    }
    compare(&run(&model(&[]), Pls { scheme: Scheme::Factor, ..exact() }), &right["factor"], &[]);
    let formative = ["QUAL", "PRICE"];
    compare(&run(&model(&formative), exact()), &right["formative"], &formative);
    let casewise = run(&model(&[]), Pls { missing: Gaps::Casewise, ..exact() });
    assert_eq!((casewise.sample.cases, casewise.sample.left_out), (458, 42));
    compare(&casewise, &right["casewise"], &[]);
}

#[test]
fn consistent_estimates_are_those_of_seminr() {
    compare(&run(&model(&[]), Pls { consistent: true, ..exact() }), &right("pls.json")["consistent"], &[]);
}

#[test]
fn the_fit_is_that_of_csem() {
    let right = right("pls.json");
    let formative = ["QUAL", "PRICE"];
    for (which, m, consistent) in [("plain", model(&[]), false), ("formative", model(&formative), false), ("consistent", model(&[]), true)] {
        let d = run(&m, Pls { consistent, ..exact() });
        let found = fit(&d.plan, &d.e, &d.sample.correlations, d.sample.cases);
        for (fit, kind) in found.iter().zip(["saturated", "estimated"]) {
            let right = &right["fit"][which][kind];
            for (what, ours) in [("srmr", fit.srmr), ("d_uls", fit.d_uls), ("d_g", fit.d_g), ("chi2", fit.chi2), ("nfi", fit.nfi)] {
                same(&format!("{what} of {which}, {kind}"), ours, &right[what], if what == "chi2" { 1e-4 } else { 1e-7 });
            }
        }
    }
}

#[test]
fn products_are_estimated_in_two_stages() {
    let right = right("pls.json");
    let mut m = model(&[]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    m.moderate("QUAL", "SAT", &["QUAL".into()]).unwrap();
    let mut three = model(&[]);
    three.moderate("SAT", "LOY", &["TRUST".into(), "SWITCH".into()]).unwrap();
    for (units, name) in [(Units::Standardized, "standardized"), (Units::MeanCentered, "mean_centered"), (Units::Unstandardized, "unstandardized")] {
        let right = &right["moderated"][name];
        let check = |d: &Done, to: usize, right: &Value| {
            same("intercept", d.e.intercepts[to], &right["(Intercept)"], 1e-7);
            same("R²", d.e.r2[to], &right["r2"], 1e-9);
            for (i, from) in d.plan.before[to].iter().enumerate() {
                let from = d.plan.node(*from).replace(" × ", ":").replace("QUAL²", "I(QUAL^2)");
                same(&format!("{from}, {name}"), d.e.paths[to][i], &right[&from], 1e-8);
            }
        };
        let d = run(&m, Pls { units, ..exact() });
        check(&d, 3, &right["sat"]);
        check(&d, 5, &right["loy"]);
        check(&run(&three, Pls { units, ..exact() }), 5, &right["three"]);
        // Simple slopes: the path, more or less the product's.
        let [low, middle, high] = d.e.slopes[0][..] else { panic!("not three") };
        let (b, product) = (d.e.path(&d.plan, 3, 5), d.e.path(&d.plan, 6, 5));
        assert!((high - low - 2.0 * product * d.e.deviations[4]).abs() < 1e-9 && ((low + high) / 2.0 - middle).abs() < 1e-9);
        assert!((middle - b - product * d.e.means[4]).abs() < 1e-9);
    }
}

#[test]
fn starting_weights_only_turn_constructs_around() {
    let start = |of: &[(&str, &str, f64)]| of.iter().map(|(c, i, weight)| StartingWeight { construct: c.to_string(), indicator: i.to_string(), weight: *weight }).collect::<Vec<_>>();
    let m = model(&["PRICE"]);
    for scheme in [Scheme::Path, Scheme::Factor, Scheme::Gsca] {
        let usual = run(&m, Pls { scheme, ..exact() });
        // One indicator of loyalty decides, and as if it were worded the other way round.
        let alone = start(&[("LOY", "LOY1", 0.0), ("LOY", "LOY2", -1.0), ("LOY", "LOY3", 0.0), ("LOY", "LOY4", 0.0)]);
        let turned = run(&m, Pls { scheme, starting_weights: alone, ..exact() });
        let sign = |c: usize| if usual.plan.names[c] == "LOY" { -1.0 } else { 1.0 };
        for c in 0..usual.plan.constructs() {
            let same = |a: &[f64], b: &[f64], by: &dyn Fn(usize) -> f64| {
                a.iter().zip(b).enumerate().for_each(|(i, (a, b))| assert!((a * by(i) - b).abs() < 1e-7, "{scheme:?}, {}: {a} and {b}", usual.plan.names[c]))
            };
            same(&usual.e.weights[c], &turned.e.weights[c], &|_| sign(c));
            same(&usual.e.loadings[c], &turned.e.loadings[c], &|_| sign(c));
            same(&usual.e.paths[c], &turned.e.paths[c], &|i| sign(c) * sign(usual.plan.before[c][i]));
            assert!(usual.e.r2[c].is_nan() || (usual.e.r2[c] - turned.e.r2[c]).abs() < 1e-7);
        }
    }
    // Without any rounds, they stay what they were.
    let sums = run(&m, Pls { iterations: 0, starting_weights: start(&[("LOY", "LOY1", 3.0), ("SAT", "SAT3", 0.0)]), ..Pls::default() });
    let of = |name: &str| sums.e.weights[sums.plan.names.iter().position(|n| n == name).unwrap()].clone();
    let (loyalty, satisfaction) = (of("LOY"), of("SAT"));
    assert!((loyalty[0] / loyalty[1] - 3.0).abs() < 1e-12 && (loyalty[1] - loyalty[3]).abs() < 1e-12);
    assert!(satisfaction[2] == 0.0 && (satisfaction[0] - satisfaction[1]).abs() < 1e-12);
}

#[test]
fn an_index_says_how_much_an_indirect_effect_changes() {
    let mut two = model(&[]);
    two.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let mut three = two.clone();
    three.connect("PRICE", "LOY").unwrap();
    for by in [vec!["PRICE"], vec!["PRICE", "SWITCH"]] {
        three.moderate("SAT", "LOY", &by.iter().map(|b| b.to_string()).collect::<Vec<_>>()).unwrap();
    }
    // The product of the two moderators came with that of all three.
    for units in [Units::Standardized, Units::MeanCentered, Units::Unstandardized] {
        for (m, indices, moderators) in [(&two, 1, 1), (&three, 7, 2)] {
            let d = run(m, Pls { units, ..exact() });
            let (plan, e) = (&d.plan, &d.e);
            let way = |names: &[&str]| plan.chains.iter().position(|c| c.iter().map(|n| plan.node(*n)).eq(names.iter().copied())).unwrap();
            let of = way(&["QUAL", "SAT", "LOY"]);
            let at = plan.conditional.iter().position(|c| c.chain == of).unwrap();
            let (way, effects) = (&plan.conditional[at], &e.conditional[at]);
            assert_eq!((way.moderators.len(), effects.len()), (moderators, 3usize.pow(moderators as u32)));
            // The effect where moderators are held, by the same order as theirs.
            let effect = |off: &[f64]| effects[way.mixes.iter().position(|m| m.iter().eq(off.iter().map(|by| Hold::Deviations(*by)).collect::<Vec<_>>().iter())).unwrap()];
            if moderators == 1 {
                // What R gives for the paths, put together by hand.
                let (a, b, product) = (e.path(plan, 0, 3), e.path(plan, 3, 5), e.path(plan, 6, 5));
                let index = plan.indices.iter().position(|i| i.chain == of).unwrap();
                assert!((e.indices[index] - a * product).abs() < 1e-12);
                assert!((effect(&[1.0]) - a * (b + product * (e.means[4] + e.deviations[4]))).abs() < 1e-12);
            }
            let own: Vec<usize> = (0..plan.indices.len()).filter(|i| plan.indices[*i].chain == of).collect();
            assert_eq!(own.len(), indices, "{:?}", plan.indices);
            for i in own {
                let index = &plan.indices[i];
                let place = |c: usize| way.moderators.iter().position(|m| *m == c).unwrap();
                let mut off = vec![0.0; moderators];
                if let Some((m, Hold::Deviations(by))) = &index.held {
                    off[place(*m)] = *by;
                }
                // By differences of the effect: of first order, or of second for two at once.
                let (mut all, mut unit) = (vec![(off, 1.0)], 1.0);
                for by in &index.by {
                    unit *= 2.0 * e.deviations[*by];
                    all = all
                        .into_iter()
                        .flat_map(|(off, sign)| [-1.0, 1.0].map(|to| (off.iter().enumerate().map(|(i, o)| if i == place(*by) { to } else { *o }).collect::<Vec<_>>(), sign * to)))
                        .collect();
                }
                let rise = all.iter().map(|(off, sign)| sign * effect(off)).sum::<f64>() / unit;
                assert!((rise - e.indices[i]).abs() < 1e-9, "{units:?}, {index:?}: {rise} and {}", e.indices[i]);
            }
        }
    }
    // Where more than one path on a way is moderated, no single number says it.
    let mut both = two.clone();
    both.moderate("QUAL", "SAT", &["SWITCH".into()]).unwrap();
    let d = run(&both, exact());
    let chain = |c: &usize| d.plan.chains[*c].len();
    assert!(d.plan.indices.iter().all(|i| d.plan.chains[i.chain][..] != [0, 3, 5]) && d.plan.conditional.iter().any(|c| chain(&c.chain) == 3));
    // The bootstrap tests all of them, and the moderation is real.
    let d = run(&two, Pls::default());
    let b = drawn(&d, &Bootstrap { samples: 300, ..Bootstrap::default() });
    let index = b.part(Part::Index).unwrap();
    assert_eq!((index.len(), b.part(Part::Conditional).unwrap().len()), (d.plan.indices.len(), 3 * d.plan.conditional.len()));
    assert!(index.iter().zip(&d.plan.indices).filter(|(_, i)| d.plan.chains[i.chain][0] == 0).all(|(t, _)| t.original < 0.0 && t.interval[1] < 0.0), "{index:?}");
}

#[test]
fn a_matrix_gives_the_same_as_its_answers() {
    let d = run(&model(&[]), exact());
    let k = d.plan.variables.len();
    let matrix = mimamsa_data::Matrix {
        kind: mimamsa_data::MatrixKind::Covariance,
        cases: 500,
        names: d.plan.variables.clone(),
        values: (0..k).map(|i| (0..k).map(|j| d.sample.correlations[(i, j)] * d.sample.deviations[i] * d.sample.deviations[j]).collect()).collect(),
        means: None,
        deviations: None,
    };
    let sample = Sample::of_matrix(&matrix, &d.plan.variables).unwrap();
    let e = estimate(&d.plan, &sample, &d.how).unwrap();
    for c in 0..d.plan.constructs() {
        assert!(e.paths[c].iter().zip(&d.e.paths[c]).all(|(a, b)| (a - b).abs() < 1e-10));
    }
    assert!(bootstrap(&d.plan, &sample, &d.how, &Bootstrap::default(), 1, &e, &Progress::default()).unwrap_err().contains("matrix"));
    assert!(scores(&d.plan, &sample, Units::Standardized, &e).is_err());
}

#[test]
fn scores_have_the_means_and_deviations_that_are_reported() {
    for units in Units::ALL {
        let d = run(&model(&[]), Pls { units, ..exact() });
        for (c, scores) in scores(&d.plan, &d.sample, units, &d.e).unwrap().iter().enumerate() {
            let n = scores.len() as f64;
            let mean = scores.iter().sum::<f64>() / n;
            let deviation = (scores.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
            assert!((mean - d.e.means[c]).abs() < 1e-10 && (deviation - d.e.deviations[c]).abs() < 1e-10, "{} in {units:?}", d.plan.names[c]);
            if units == Units::Unstandardized {
                assert!((1.0..=7.0).contains(&mean), "on the scale of the answers");
            }
        }
    }
}

#[test]
fn other_ways_to_weigh_indicators() {
    let sums = run(&model(&[]), Pls { iterations: 0, ..Pls::default() });
    assert!(sums.e.settled && sums.e.weights.iter().all(|w| w.iter().all(|x| (x - w[0]).abs() < 1e-12)));
    let pca = run(&model(&[]), Pls { scheme: Scheme::Pca, ..Pls::default() });
    // A principal component goes together with its indicators as it weighs them.
    for (w, l) in pca.e.weights.iter().zip(&pca.e.loadings) {
        let first = l[0] / w[0];
        assert!(w.iter().zip(l).all(|(w, l)| (l / w - first).abs() < 1e-9));
    }
    let pairs = run(&model(&[]), Pls { missing: Gaps::Pairwise, ..exact() });
    let means = run(&model(&[]), exact());
    assert!(pairs.e.paths.concat().iter().zip(means.e.paths.concat()).all(|(a, b)| (a - b).abs() < 0.02 && a != &b));
    let all = run(&model(&[]), Pls { consistent: true, connect_all: true, ..exact() });
    let some = run(&model(&[]), Pls { consistent: true, ..exact() });
    assert!(all.e.paths.concat().iter().zip(some.e.paths.concat()).all(|(a, b)| (a - b).abs() < 0.03));
}

#[test]
fn what_cannot_be_estimated_is_explained() {
    let mut data = survey();
    let trouble = |m: &Model, data: &Data, how: &Pls| {
        let plan = Plan::new(m).unwrap();
        match Sample::new(data, &Rows::All(data.rows), &plan.variables, how.missing, &Progress::default()) {
            Ok(sample) => estimate(&plan, &sample, how).unwrap_err(),
            Err(e) => e,
        }
    };
    let first = data.find("QUAL1").unwrap();
    data.columns[first + 1] = data.columns[first].clone();
    assert!(trouble(&model(&["QUAL"]), &data, &Pls::default()).contains("QUAL are made up of each other"));
    let (few, rows) = (survey(), Rows::These(std::sync::Arc::new(vec![1, 2])));
    let plan = Plan::new(&model(&[])).unwrap();
    assert!(Sample::new(&few, &rows, &plan.variables, Gaps::Mean, &Progress::default()).err().unwrap().contains("too few rows"));
    let rows = Rows::These(std::sync::Arc::new(vec![1, 2, 3, 5]));
    let sample = Sample::new(&few, &rows, &plan.variables, Gaps::Mean, &Progress::default());
    assert!(sample.and_then(|s| estimate(&plan, &s, &Pls::default())).is_err());
}

fn drawn(d: &Done, settings: &Bootstrap) -> Bootstrapped {
    bootstrap(&d.plan, &d.sample, &d.how, settings, 1, &d.e, &Progress::default()).unwrap()
}

#[test]
fn standard_errors_are_those_of_seminr() {
    let right = right("bootstrap.json");
    for (which, consistent) in [("plain", false), ("consistent", true)] {
        let d = run(&model(&[]), Pls { consistent, ..Pls::default() });
        let start = std::time::Instant::now();
        let b = drawn(&d, &Bootstrap { complete: true, ..Bootstrap::default() });
        println!("{which}: {:?}, {} failed", start.elapsed(), b.failed);
        let right = &right[which];
        // Both are only known as exactly as 10,000 samples tell. For consistent
        // PLS, seminr also leaves out samples with a loading above 1.
        // That changes those of SWITCH, where one is close to 1.
        let wide = if consistent { 2.5 } else { 1.0 };
        let check = |name: String, t: &mimamsa_stats::Tested, right: &Value| {
            if consistent && name.contains("SWITCH") {
                return;
            }
            let deviation = right["Bootstrap SD"].as_f64().unwrap();
            same(&name, t.deviation / deviation, &1.0.into(), 0.045 * wide);
            same(&name, t.mean, &right["Bootstrap Mean"], 0.06 * wide * deviation);
            same(&name, t.interval[0], &right["2.5% CI"], 0.15 * wide * deviation);
            same(&name, t.interval[1], &right["97.5% CI"], 0.15 * wide * deviation);
            if t.original.abs() > 0.1 && !name.starts_with("HTMT") {
                same(&name, t.t * deviation / t.original.abs(), &1.0.into(), 0.045 * wide);
            }
        };
        let mut paths = b.part(Part::Paths).unwrap().iter();
        for (to, before) in d.plan.before.iter().enumerate() {
            for from in before {
                let name = format!("{}  ->  {}", d.plan.node(*from), d.plan.names[to]);
                check(name.clone(), paths.next().unwrap(), &right["paths"][&name]);
                let total = &b.part(Part::Total).unwrap()[from * d.plan.constructs() + to];
                check(name.clone(), total, &right["total"][&name]);
            }
        }
        let mut loadings = b.part(Part::Loadings).unwrap().iter();
        for (c, items) in d.plan.items.iter().enumerate() {
            for v in items {
                let name = format!("{}  ->  {}", d.plan.variables[*v], d.plan.names[c]);
                check(name.clone(), loadings.next().unwrap(), &right["loadings"][&name]);
            }
        }
        let mut htmt = b.part(Part::Htmt).unwrap().iter();
        for (a, first) in d.plan.names.iter().enumerate() {
            for second in &d.plan.names[..a] {
                check(format!("HTMT {second} {first}"), htmt.next().unwrap(), &right["htmt"][format!("{second}  ->  {first}")]);
            }
        }
    }
}

#[test]
fn bounds_of_the_fit_are_those_of_csem() {
    let right = &right("bootstrap.json")["exact"];
    let d = run(&model(&[]), Pls::default());
    let fit = drawn(&d, &Bootstrap { samples: 5000, complete: true, ..Bootstrap::default() }).fit.unwrap();
    for (found, kind) in fit.iter().zip(["saturated", "estimated"]) {
        for (e, what) in found.iter().zip(["SRMR", "dL", "dG"]) {
            for (bound, percent) in e.bounds.iter().zip(["95%", "99%"]) {
                let right = right[kind][what][percent].as_f64().unwrap();
                println!("{kind} {what} {percent}: {bound:.4}, R {right:.4}");
                assert!((bound / right - 1.0).abs() < 0.06, "{kind} {what} {percent}: {bound} isn't {right}");
            }
        }
    }
}

#[test]
fn samples_do_not_depend_on_threads() {
    let mut m = model(&[]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    for missing in [Gaps::Mean, Gaps::Pairwise] {
        let d = run(&m, Pls { missing, ..Pls::default() });
        let settings = Bootstrap { samples: 400, ..Bootstrap::default() };
        let all = drawn(&d, &settings);
        let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| drawn(&d, &settings));
        // As text, because what can't be tested is NaN, which equals nothing.
        assert_eq!(format!("{:?}", all.parts), format!("{:?}", one.parts));
        let other = bootstrap(&d.plan, &d.sample, &d.how, &settings, 2, &d.e, &Progress::default()).unwrap();
        assert_ne!(all.part(Part::Paths), other.part(Part::Paths));
        // The moderator weakens the path, and that is no accident.
        let product = all.part(Part::Paths).unwrap().last().unwrap();
        assert!(product.original < -0.1 && product.p < 0.001 && product.interval[1] < 0.0, "{product:?}");
        assert_eq!(product.bins.iter().sum::<u32>(), 400);
        let slopes = all.part(Part::Slopes).unwrap();
        assert!(slopes[0].original > slopes[1].original && slopes[1].original > slopes[2].original);
    }
}

#[test]
fn intervals_of_every_kind_agree_where_they_should() {
    let d = run(&model(&[]), Pls::default());
    let settings = |interval, one_tailed| Bootstrap { samples: 1000, interval, one_tailed, ..Bootstrap::default() };
    let usual = drawn(&d, &settings(Interval::Percentile, false));
    for interval in Interval::ALL {
        let b = drawn(&d, &settings(interval, false));
        for (a, b) in usual.part(Part::Paths).unwrap().iter().zip(b.part(Part::Paths).unwrap()) {
            for side in 0..2 {
                assert!((a.interval[side] - b.interval[side]).abs() < 0.6 * a.deviation, "{interval:?}: {:?} and {:?}", a.interval, b.interval);
            }
        }
    }
    let one = drawn(&d, &settings(Interval::Percentile, true));
    for (two, one) in usual.part(Part::Paths).unwrap().iter().zip(one.part(Part::Paths).unwrap()) {
        assert!((one.p * 2.0 - two.p).abs() < 1e-12 && one.interval[0] > two.interval[0] && one.interval[1] < two.interval[1]);
    }
    let stop = Progress::default();
    stop.stop();
    assert!(bootstrap(&d.plan, &d.sample, &d.how, &Bootstrap::default(), 1, &d.e, &stop).is_err());
}

/// How long large data takes: `cargo test --release -p mimamsa-stats -- --ignored --nocapture`.
#[test]
#[ignore = "takes a while"]
fn many_rows() {
    let small = survey();
    let times = 2000;
    let mut data = small.clone();
    data.rows = small.rows * times;
    // The survey again and again, each time with a little more noise.
    data.columns = (0..small.columns.len())
        .map(|c| {
            let answers = small.answers(c);
            let noise = |i: usize| ((i as f64 * 0.754_877_666 + c as f64 * 0.569_840_29).fract() - 0.5) * 0.8;
            mimamsa_data::Column::from_numbers(&(0..data.rows).map(|i| answers.number(i % small.rows) + noise(i)).collect::<Vec<_>>())
        })
        .collect();
    let mut m = model(&[]);
    for products in [false, true] {
        if products {
            m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        }
        let plan = Plan::new(&m).unwrap();
        let start = std::time::Instant::now();
        let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, Gaps::Mean, &Progress::default()).unwrap();
        let read = start.elapsed();
        let e = estimate(&plan, &sample, &Pls::default()).unwrap();
        println!("{} rows, products: {products}: read in {read:?}, estimated after {:?}", data.rows, start.elapsed());
        for samples in [200, 1000] {
            let start = std::time::Instant::now();
            bootstrap(&plan, &sample, &Pls::default(), &Bootstrap { samples, ..Bootstrap::default() }, 1, &e, &Progress::default()).unwrap();
            println!("{samples} samples in {:?}", start.elapsed());
        }
    }
}
