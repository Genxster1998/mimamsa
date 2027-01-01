//! Compares the methods that build on PLS-SEM with what R finds.
//! `scripts/test-pls-more` makes the file with the right numbers.

mod common;

use std::sync::Arc;

use common::{model, right, same, survey};
use mimamsa_data::{Column, Data, Gaps, Progress, Rows, Variable};
use mimamsa_model::Model;
use mimamsa_stats::{
    Antecedents, Bootstrap, Compared, Fimix, Part, Permutation, Plan, Pls, Pos, Predict, Sample, akaike_weights, blindfold, components, estimate, fimix, ipma, multigroup, normality, permute, pos,
    predict, predict_both, scores, tetrads,
};

fn exact() -> Pls {
    Pls { stop: 11, ..Pls::default() }
}

fn sample(data: &Data, plan: &Plan, how: &Pls) -> Sample {
    Sample::weighted(data, &Rows::All(data.rows), &plan.variables, how.missing, how.weight.as_deref(), &Progress::default()).unwrap()
}

fn go() -> Progress {
    Progress::default()
}

fn named(plan: &Plan, name: &str) -> usize {
    plan.names.iter().position(|n| n == name).unwrap()
}

/// Runs something with one thread, and with all.
fn alike<T: std::fmt::Debug + Send>(work: impl Fn() -> T + Send + Sync) -> T {
    let all = work();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(&work);
    assert_eq!(format!("{all:?}"), format!("{one:?}"), "the number of threads doesn't matter");
    all
}

#[test]
fn predictions_are_those_of_seminr() {
    predicts_as("predict", Antecedents::Earliest);
    predicts_as("direct", Antecedents::Direct);
}

fn predicts_as(name: &str, antecedents: Antecedents) {
    let right = &right("more.json")[name];
    let (data, how) = (survey(), Pls { stop: 10, ..Pls::default() });
    let plan = Plan::new(&model(&[])).unwrap();
    let sample = sample(&data, &plan, &how);
    // With as many parts as rows, chance has no say.
    let found = alike(|| predict(&plan, &sample, &how, &Predict { folds: 500, repeats: 1, antecedents, seed: None }, 1, &go()).unwrap());
    assert_eq!(found.items.len(), 10);
    for item in &found.items {
        let name = &plan.variables[item.variable];
        for (what, errors) in [("pls", item.pls), ("lm", item.lm), ("ia", item.mean)] {
            same(&format!("{what} RMSE of {name}"), errors.rmse, &right[what]["rmse"][name], 1e-7);
            same(&format!("{what} MAE of {name}"), errors.mae, &right[what]["mae"][name], 1e-7);
        }
        same(&format!("Q² of {name}"), item.q2, &right["q2"][name], 1e-7);
    }
    for score in &found.scores {
        let right = &right["constructs"][&plan.names[score.construct]];
        same("RMSE", score.rmse, &right["rmse"], 1e-7);
        same("MAE", score.mae, &right["mae"], 1e-7);
        same("Q²", score.q2, &right["q2"], 1e-7);
    }
    let names: Vec<&str> = found.constructs.iter().map(|c| plan.names[*c].as_str()).chain(["Overall"]).collect();
    assert_eq!(names, ["TRUST", "SAT", "LOY", "Overall"]);
    for (which, against) in [("lm", &found.against_lm), ("ia", &found.against_mean)] {
        for (name, one) in names.iter().zip(against) {
            let right = &right["cvpat"][which][name];
            same("loss", one.loss, &right["loss"], 1e-7);
            same("other loss", one.other, &right["other"], 1e-7);
            same("t", one.t, &right["t"], 1e-5);
            same("p", one.p, &right["p"], 1e-7);
        }
    }
}

#[test]
fn congruence_and_goodness_of_fit_are_those_of_r() {
    let right = right("more.json");
    let (data, how) = (survey(), exact());
    let plan = Plan::new(&model(&[])).unwrap();
    let e = estimate(&plan, &sample(&data, &plan, &how), &how).unwrap();
    for (a, name) in plan.names.iter().enumerate() {
        for (b, other) in plan.names.iter().enumerate() {
            same(&format!("congruence of {name} and {other}"), e.congruence[(a, b)], &right["congruence"][name][other], 1e-7);
        }
    }
    same("GoF", e.gof(&plan), &right["gof"], 1e-7);
}

#[test]
fn predictions_with_parts_are_close_to_those_without() {
    let data = survey();
    let how = Pls::default();
    let mut m = model(&[]);
    let plan = Plan::new(&m).unwrap();
    let whole = sample(&data, &plan, &how);
    let with = |plan: &Plan, sample: &Sample, seed| predict(plan, sample, &how, &Predict::default(), seed, &go()).unwrap();
    let found = with(&plan, &whole, 1);
    assert_eq!((found.folds, found.repeats, found.seed), (10, 10, 1));
    let alone = predict(&plan, &whole, &how, &Predict { folds: 500, repeats: 1, ..Predict::default() }, 1, &go()).unwrap();
    for (a, b) in found.items.iter().zip(&alone.items) {
        assert!((a.pls.rmse / b.pls.rmse - 1.0).abs() < 0.01 && (a.lm.rmse / b.lm.rmse - 1.0).abs() < 0.01 && a.pls.rmse < a.lm.rmse, "{a:?} {b:?}");
        assert!(a.q2 > 0.05 && a.pls.mape > 10.0 && a.pls.mape < 60.0);
    }
    assert_ne!(format!("{:?}", with(&plan, &whole, 2).items), format!("{:?}", found.items));
    // The moderator is part of how the survey was made, and so it helps.
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let moderated = Plan::new(&m).unwrap();
    let better = with(&moderated, &whole, 1);
    let of = |found: &mimamsa_stats::Predictions| found.against_mean[2].loss;
    assert!(of(&better) < of(&found), "{} {}", of(&better), of(&found));
    // The comparison of the two comes to the same.
    let both = alike(|| predict_both([&moderated, &plan], &whole, &plan.variables, &how, &Predict::default(), 1, &go()).unwrap());
    assert_eq!(both.constructs, ["TRUST", "SAT", "LOY"]);
    assert!((both.against[2].loss - of(&better)).abs() < 1e-12 && (both.against[2].other - of(&found)).abs() < 1e-12);
    assert!(both.against[2].difference < 0.0 && both.against[0].difference.abs() < 1e-9, "{both:?}");
}

#[test]
fn a_simpler_model_predicts_worse() {
    let (data, how) = (survey(), Pls::default());
    let full = Plan::new(&model(&[])).unwrap();
    let mut less = model(&[]);
    less.paths.retain(|p| p.from != "SWITCH" && p.from != "SAT");
    less.constructs.retain(|c| c.name != "SWITCH");
    let less = Plan::new(&less).unwrap();
    let found = predict_both([&full, &less], &sample(&data, &full, &how), &full.variables, &how, &Predict::default(), 3, &go()).unwrap();
    let loyalty = &found.against[found.constructs.iter().position(|c| c == "LOY").unwrap()];
    assert!(loyalty.difference < -0.1 && loyalty.p < 0.001, "{loyalty:?}");
    let mut other = model(&[]);
    other.constructs.iter_mut().for_each(|c| c.name.push('2'));
    other.paths.iter_mut().for_each(|p| [&mut p.from, &mut p.to].into_iter().for_each(|n| n.push('2')));
    let other = Plan::new(&other).unwrap();
    assert!(predict_both([&full, &other], &sample(&data, &full, &how), &full.variables, &how, &Predict::default(), 3, &go()).unwrap_err().contains("can't be compared"));
}

/// Who is in the first group, and the survey without blanks.
fn customers(plan: &Plan) -> (Data, Vec<bool>, [Rows; 2]) {
    let data = survey();
    let at = data.find("customer").unwrap();
    let whole = Sample::new(&data, &Rows::All(data.rows), &plan.variables, Gaps::Casewise, &go()).unwrap();
    let rows: Vec<u32> = (0..whole.cases).map(|i| whole.used().unwrap().at(i) as u32).collect();
    let first: Vec<bool> = rows.iter().map(|r| data.answers(at).number(*r as usize) == 1.0).collect();
    let of = |which: bool| Rows::These(Arc::new(rows.iter().zip(&first).filter(|(_, f)| **f == which).map(|(r, _)| *r).collect()));
    let both = [of(true), of(false)];
    (data, first, both)
}

#[test]
fn groups_differ_as_csem_says() {
    let right = &right("more.json")["groups"];
    let plan = Plan::new(&model(&[])).unwrap();
    let (data, first, _) = customers(&plan);
    let how = Pls { missing: Gaps::Casewise, ..exact() };
    let sample = sample(&data, &plan, &how);
    let settings = Permutation { samples: 2000, ..Permutation::default() };
    let found = permute(&plan, &sample, &how, &first, &settings, 1, &go()).unwrap();
    assert_eq!((found.rows, found.failed), ([243, 215], 0));
    let mut paths = found.part(Part::Paths).unwrap().iter();
    for (to, before) in plan.before.iter().enumerate() {
        for from in before {
            let (from, to) = (&*plan.node(*from), &plan.names[to]);
            let one = paths.next().unwrap();
            same(&format!("{from} > {to} in A"), one.a, &right["paths"]["A"][from][to], 1e-6);
            same(&format!("{from} > {to} in B"), one.b, &right["paths"]["B"][from][to], 1e-6);
            let p = right["permutation_p"][format!("{to} ~ {from}")].as_f64().unwrap();
            assert!((one.p - p).abs() < 0.015 + 2.5 * (p * (1.0 - p) * (1.0 / 2000.0 + 1.0 / 1999.0)).sqrt(), "{from} > {to}: p {} isn't {p}", one.p);
            assert!(one.mean.abs() < 0.02 && one.bounds[0] < 0.0 && one.bounds[1] > 0.0);
        }
    }
    for (one, name) in found.invariance.iter().zip(&plan.names) {
        println!("{name}: {one:?}");
        let micom = |what: &str| &right["micom"][what][name];
        same(name, one.correlation, micom("correlation"), 2e-4);
        same(name, one.mean.difference, micom("mean"), 1e-5);
        same(name, one.variance.difference, micom("variance"), 1e-5);
        same(name, one.mean.p, micom("mean_p"), 0.05);
        same(name, one.variance.p, micom("variance_p"), 0.05);
        assert!(one.low < one.correlation_mean && one.correlation_p > 0.05);
    }
    let one = alike(|| permute(&plan, &sample, &how, &first, &Permutation { samples: 200, one_tailed: true, ..settings.clone() }, 1, &go()).unwrap());
    let sat = |p: &[Compared]| p[4];
    assert!(sat(one.part(Part::Paths).unwrap()).p < 0.01, "{:?}", sat(one.part(Part::Paths).unwrap()));
}

#[test]
fn multigroup_tests_are_those_of_csem() {
    let right = &right("more.json")["groups"];
    let plan = Plan::new(&model(&[])).unwrap();
    let (data, _, rows) = customers(&plan);
    let how = Pls::default();
    let samples = rows.each_ref().map(|rows| Sample::new(&data, rows, &plan.variables, how.missing, &go()).unwrap());
    let settings = Bootstrap { samples: 5000, ..Bootstrap::default() };
    let found = multigroup(&plan, [&samples[0], &samples[1]], &how, &settings, 1, &go()).unwrap();
    assert_eq!(found.rows, [243, 215]);
    let mut paths = found.part(Part::Paths).unwrap().iter();
    for (to, before) in plan.before.iter().enumerate() {
        for from in before {
            let one = paths.next().unwrap();
            let name = format!("{} ~ {}", plan.names[to], plan.node(*from));
            println!("{name}: {one:?}");
            // Both only know the standard errors as well as their samples say.
            let t = right["keil_t"][&name].as_f64().unwrap();
            same(&name, one.parametric.t, &right["keil_t"][&name], 0.05 + 0.06 * t.abs());
            same(&name, one.parametric.p, &right["keil_p"][&name], 0.04);
            same(&name, one.welch.t, &right["nitzl_t"][&name], 0.05 + 0.06 * t.abs());
            same(&name, one.welch.p, &right["nitzl_p"][&name], 0.04);
            same(&name, one.larger, &right["henseler_p"][&name], 0.04);
            assert_eq!(one.parametric.freedom, 456.0);
            assert!(one.welch.freedom > 380.0 && one.welch.freedom <= 458.0);
        }
    }
}

#[test]
fn importance_and_performance_are_those_of_r() {
    let right = &right("more.json")["ipma"];
    let (data, how) = (survey(), exact());
    let plan = Plan::new(&model(&[])).unwrap();
    let found = ipma(&plan, &sample(&data, &plan, &how), &how, &vec![[1.0, 7.0]; 20]).unwrap();
    let target = named(&plan, "LOY");
    for (c, name) in plan.names.iter().enumerate() {
        same(name, found.performance[c], &right["performance"][name], 1e-7);
        same(name, found.importance[(c, target)], &right["importance"][name], 1e-8);
        assert!((found.weights[c].iter().sum::<f64>() - 1.0).abs() < 1e-12);
        let mean: f64 = found.weights[c].iter().zip(&plan.items[c]).map(|(w, v)| w * found.items[*v]).sum();
        assert!((mean - found.performance[c]).abs() < 1e-9);
    }
    assert!(ipma(&plan, &sample(&data, &plan, &how), &how, &vec![[7.0, 7.0]; 20]).unwrap_err().contains("QUAL1"));
}

#[test]
fn segments_are_those_of_r() {
    let right = &right("more.json")["fimix"];
    let (data, how) = (survey(), exact());
    let plan = Plan::new(&model(&[])).unwrap();
    let sample = sample(&data, &plan, &how);
    let start = std::time::Instant::now();
    let found = fimix(&plan, &sample, &how, &Fimix { segments: 3, starts: 200, intercepts: true, stop: 13, rounds: 20_000, seed: None }, 1, &go()).unwrap();
    println!("{:?}", start.elapsed());
    for (one, right) in found[1..].iter().zip([&right["two"], &right["three"]]) {
        println!("{:?} {:?}", one.shares, one.criteria);
        same("the likelihood", one.criteria.ln_l, &right["lnL"], 1e-4);
        assert_eq!(one.parameters as u64, right["parameters"].as_u64().unwrap());
        let c = &one.criteria;
        for (what, ours) in [("AIC", c.aic), ("AIC3", c.aic3), ("AIC4", c.aic4), ("BIC", c.bic), ("CAIC", c.caic), ("HQ", c.hq), ("EN", c.en)] {
            same(what, ours, &right["criteria"][what], 1e-3);
        }
        for (k, segment) in one.paths.iter().enumerate() {
            same("share", one.shares[k], &right["shares"][k], 1e-4);
            let right = &right["segments"][k];
            for (to, paths) in segment.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
                let to_name = &plan.names[to];
                for (from, path) in plan.before[to].iter().zip(paths) {
                    same(to_name, *path, &right["paths"][&*plan.node(*from)][to_name], 1e-3);
                }
                same(to_name, one.intercepts[k][to], &right["intercepts"][to_name], 1e-3);
                same(to_name, one.variances[k][to], &right["variances"][to_name], 1e-3);
            }
        }
        assert!(one.settled && one.of.len() == 500 && one.sizes.iter().sum::<usize>() == 500);
    }
    // One segment is the model itself.
    let e = estimate(&plan, &sample, &how).unwrap();
    assert!(found[0].paths[0].concat().iter().zip(e.paths.concat()).all(|(a, b)| (a - b).abs() < 1e-9));
    assert!((found[0].r2[0][5] - e.r2[5]).abs() < 1e-9 && found[0].criteria.en.is_nan());
    let few = alike(|| fimix(&plan, &sample, &how, &Fimix { segments: 3, starts: 4, ..Fimix::default() }, 1, &go()).unwrap());
    assert_eq!(few[1].parameters, 1 + 2 * (7 + 3));
}

/// Two kinds of people whose paths are the opposite of each other.
fn divided(rows: usize) -> (Data, Model, Vec<u8>) {
    let mut chance = {
        let mut state = 7u64;
        move || {
            // Something close to a normal distribution is good enough here.
            let mut sum = 0.0;
            for _ in 0..12 {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                sum += (state >> 33) as f64 / (1u64 << 31) as f64;
            }
            sum - 6.0
        }
    };
    let (mut columns, mut kinds) = (vec![Vec::new(); 6], Vec::new());
    for row in 0..rows {
        let kind = u8::from(row % 5 < 2);
        let (a, b) = (chance(), chance());
        let (x, y) = if kind == 0 { (0.8, 0.1) } else { (-0.1, -0.8) };
        let c = x * a + y * b + 0.25 * chance();
        for (i, v) in [a, a, b, b, c, c].into_iter().enumerate() {
            columns[i].push(v + 0.15 * chance());
        }
        kinds.push(kind);
    }
    let names = ["a1", "a2", "b1", "b2", "c1", "c2"];
    let data = Data { rows, variables: names.iter().map(|n| Variable::new(*n)).collect(), columns: columns.iter().map(|c| Column::from_numbers(c)).collect() };
    let mut m = Model::new(mimamsa_model::Kind::PlsSem);
    for (name, items) in [("A", &names[..2]), ("B", &names[2..4]), ("C", &names[4..])] {
        m.add_construct(Some(name), &items.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>(), None).unwrap();
    }
    m.connect("A", "C").unwrap();
    m.connect("B", "C").unwrap();
    (data, m, kinds)
}

fn agree(of: &[u8], kinds: &[u8]) -> f64 {
    let same = of.iter().zip(kinds).filter(|(a, b)| a == b).count() as f64 / kinds.len() as f64;
    same.max(1.0 - same)
}

#[test]
fn hidden_segments_are_found() {
    let (data, m, kinds) = divided(400);
    let (plan, how) = (Plan::new(&m).unwrap(), Pls::default());
    let sample = sample(&data, &plan, &how);
    let mixture = fimix(&plan, &sample, &how, &Fimix::default(), 1, &go()).unwrap();
    let two = &mixture[1];
    println!("FIMIX: {:?} {:?} agree {}", two.shares, two.paths, agree(&two.of, &kinds));
    assert!((two.shares[0] - 0.6).abs() < 0.05 && agree(&two.of, &kinds) > 0.85);
    assert!(two.paths[0][2][0] > 0.6 && two.paths[1][2][1] < -0.5);
    let best = (0..mixture.len()).min_by(|a, b| mixture[*a].criteria.caic.total_cmp(&mixture[*b].criteria.caic)).unwrap();
    assert_eq!(best, 1, "CAIC finds that there are two");

    let start = std::time::Instant::now();
    let found = alike(|| pos(&plan, &sample, &how, &Pos { starts: 4, ..Pos::default() }, 1, &go()).unwrap());
    println!("POS: {:?} {:?} agree {} in {:?}", found.sizes, found.objectives, agree(&found.of, &kinds), start.elapsed());
    assert!(agree(&found.of, &kinds) > 0.85 && found.sizes[0] >= found.sizes[1]);
    assert!(found.estimates.iter().all(|e| e.r2[2] > found.whole.r2[2] + 0.2));
    assert!((found.estimates.iter().map(|e| e.r2[2]).sum::<f64>() - found.objective).abs() < 1e-6);
    let target = Pos { starts: 2, target: Some("C".into()), weighted: true, depth: Some(50), ..Pos::default() };
    let weighted = pos(&plan, &sample, &how, &target, 1, &go()).unwrap();
    let share = |k: usize| weighted.sizes[k] as f64 / 400.0 * weighted.estimates[k].r2[2];
    assert!((share(0) + share(1) - weighted.objective).abs() < 1e-6);
    assert!(pos(&plan, &sample, &how, &Pos { target: Some("A".into()), ..Pos::default() }, 1, &go()).unwrap_err().contains("No path leads to A"));
}

#[test]
fn tetrads_are_those_of_r() {
    let right = &right("more.json")["tetrads"];
    let (data, how) = (survey(), Pls::default());
    let plan = Plan::new(&model(&[])).unwrap();
    let sample = sample(&data, &plan, &how);
    let found = tetrads(&plan, &sample, &Bootstrap { level: 0.1, ..Bootstrap::default() }, 1, &go()).unwrap();
    assert_eq!(found.iter().map(|t| plan.names[t.construct].as_str()).collect::<Vec<_>>(), ["QUAL", "LOY"]);
    for one in &found {
        let right = &right[&plan.names[one.construct]];
        assert_eq!((one.all.len(), one.level), (2, 0.05));
        for (i, t) in one.all.iter().enumerate() {
            same("tetrad", t.tested.original, &right["value"][i], 1e-8);
            same("its deviation", t.tested.deviation, &right["deviation"][i], 0.005);
            assert!(t.interval[0] < t.tested.original && t.interval[1] > t.tested.original);
        }
        assert!(one.reflective(), "the survey was made that way");
    }
}

#[test]
fn principal_components_are_those_of_r() {
    let right = &right("more.json")["components"];
    let data = survey();
    let plan = Plan::new(&model(&[])).unwrap();
    let found = components(&sample(&data, &plan, &exact()).correlations, None).unwrap();
    assert_eq!(found.kept(), 5);
    for (i, value) in found.values.iter().enumerate() {
        same("eigenvalue", *value, &right["values"][i], 1e-8);
    }
    for (v, name) in plan.variables.iter().enumerate() {
        for c in 0..5 {
            same(name, found.loadings[(v, c)], &right["loadings"][name][format!("PC{}", c + 1)], 1e-7);
        }
        assert!(found.explained(v) > 0.4 && found.explained(v) < 1.0);
    }
    assert_eq!(components(&sample(&data, &plan, &exact()).correlations, Some(2)).unwrap().kept(), 2);
}

#[test]
fn copulas_are_those_of_r() {
    let right = &right("more.json")["copulas"];
    let (data, how) = (survey(), Pls { stop: 10, ..Pls::default() });
    let with = |paths: &[(&str, &str)]| {
        let mut m = model(&[]);
        paths.iter().for_each(|(from, to)| m.set_copula(from, to, true).unwrap());
        let plan = Plan::new(&m).unwrap();
        let sample = sample(&data, &plan, &how);
        let e = estimate(&plan, &sample, &how).unwrap();
        (plan, sample, e)
    };
    for (which, to, paths) in [("one", "LOY", &[("SAT", "LOY")][..]), ("two", "LOY", &[("SAT", "LOY"), ("TRUST", "LOY")][..]), ("alone", "TRUST", &[("QUAL", "TRUST")][..])] {
        let (plan, _, e) = with(paths);
        let (to, right) = (named(&plan, to), &right[which]);
        for (from, path) in plan.before[to].iter().zip(&e.paths[to]) {
            let name = plan.node(*from).replace("GC (", "GC_").replace(')', "");
            same(&format!("{which}: {name}"), *path, &right[&name], 1e-6);
        }
        same("intercept", e.intercepts[to], &right["(Intercept)"], 1e-6);
        same("R²", e.r2[to], &right["r2"], 1e-6);
    }
    let (plan, sample, e) = with(&[("SAT", "LOY")]);
    for (name, scores) in plan.names.iter().zip(scores(&plan, &sample, mimamsa_stats::Units::Standardized, &e).unwrap()) {
        let found = normality(&scores);
        same(name, found.w, &right["normality"][name]["w"], 1e-7);
        same(name, found.p, &right["normality"][name]["p"], 1e-7);
    }
    let b = alike(|| mimamsa_stats::bootstrap(&plan, &sample, &how, &Bootstrap { samples: 300, ..Bootstrap::default() }, 1, &e, &go()).unwrap());
    let copula = b.part(Part::Paths).unwrap().last().unwrap();
    assert!((copula.original - e.paths[5][3]).abs() < 1e-9 && copula.deviation > 0.02 && copula.p > 0.05, "{copula:?}");
}

#[test]
fn blindfolding_is_that_of_r() {
    let right = &right("more.json")["blindfold"];
    let (data, how) = (survey(), Pls { stop: 10, ..Pls::default() });
    let plan = Plan::new(&model(&[])).unwrap();
    let sample = sample(&data, &plan, &how);
    let found = alike(|| blindfold(&plan, &sample, &how, 7, &go()).unwrap());
    for one in &found {
        let right = &right[&plan.names[one.construct]];
        same("SSO", one.sso, &right["sso"], 1e-6);
        same("SSE", one.redundancy_sse, &right["sse_redundancy"], 1e-5);
        same("SSE", one.communality_sse, &right["sse_communality"], 1e-5);
        same("Q²", one.redundancy, &right["redundancy"], 1e-8);
        same("Q²", one.communality, &right["communality"], 1e-8);
    }
    assert!(blindfold(&plan, &sample, &how, 10, &go()).unwrap_err().contains("can be divided"));
}

#[test]
fn weights_count_rows_more_often() {
    // A whole number as weight is the same as having the row that often.
    let data = survey();
    let times = |row: usize| 1 + row % 3;
    let mut weighted = data.clone();
    weighted.variables.push(Variable::new("weight"));
    weighted.columns.push(Column::from_numbers(&(0..data.rows).map(|r| times(r) as f64).collect::<Vec<_>>()));
    let often: Vec<u32> = (0..data.rows).flat_map(|r| std::iter::repeat_n(r as u32, times(r))).collect();
    let mut m = model(&["PRICE"]);
    m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
    let plan = Plan::new(&m).unwrap();
    for missing in [Gaps::Mean, Gaps::Casewise] {
        let how = Pls { weight: Some("weight".into()), missing, ..exact() };
        let a = estimate(&plan, &sample(&weighted, &plan, &how), &how).unwrap();
        let repeated = Sample::new(&data, &Rows::These(Arc::new(often.clone())), &plan.variables, missing, &go()).unwrap();
        let b = estimate(&plan, &repeated, &how).unwrap();
        // Products also depend on how scores are standardized, which differs
        // in the third digit for so few rows. Paths hardly do.
        let off = a.paths.concat().iter().zip(b.paths.concat()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(off < 2e-4, "{off}");
        let off = a.weights.concat().iter().zip(b.weights.concat()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(off < 1e-9, "{off}");
    }
    let how = Pls { weight: Some("weight".into()), ..Pls::default() };
    let some = sample(&weighted, &plan, &how);
    let e = estimate(&plan, &some, &how).unwrap();
    let b = mimamsa_stats::bootstrap(&plan, &some, &how, &Bootstrap { samples: 500, ..Bootstrap::default() }, 1, &e, &go()).unwrap();
    let paths = b.part(Part::Paths).unwrap();
    assert!(paths.iter().all(|p| (p.mean - p.original).abs() < 0.3 * p.deviation), "{paths:?}");
    assert!(predict(&plan, &some, &how, &Predict::default(), 1, &go()).unwrap_err().contains("weighting variable"));
    let wrong = |missing, weight: &str| Sample::weighted(&weighted, &Rows::All(500), &plan.variables, missing, Some(weight), &go()).err().unwrap();
    assert!(wrong(Gaps::Pairwise, "weight").contains("pairwise") && wrong(Gaps::Mean, "wieght").contains("wieght"));
}

#[test]
fn a_higher_order_construct_is_two_stages() {
    // As the app does it: the scores of the first stage are the indicators of
    // the second one.
    let right = &right("more.json")["higher"];
    let (mut data, how) = (survey(), Pls { stop: 10, ..Pls::default() });
    let parts = ["QUAL".to_string(), "PRICE".to_string()];
    // A model where VALUE has taken over the paths of its two parts.
    let of = |formative: bool| {
        let mut m = Model::new(mimamsa_model::Kind::PlsSem);
        for (name, n) in [("QUAL", 4), ("PRICE", 3), ("TRUST", 3), ("SAT", 3), ("SWITCH", 3), ("LOY", 4)] {
            m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
        }
        let measurement = if formative { mimamsa_model::Measurement::Formative } else { mimamsa_model::Measurement::Reflective };
        m.add_higher(Some("VALUE"), &parts, measurement, None).unwrap();
        for (from, to) in [("VALUE", "TRUST"), ("VALUE", "SAT"), ("TRUST", "SAT"), ("TRUST", "LOY"), ("SAT", "LOY"), ("SWITCH", "LOY")] {
            m.connect(from, to).unwrap();
        }
        m
    };
    let first = of(false).first_stage().unwrap();
    let plan = Plan::new(&first).unwrap();
    let sample_of = |data: &Data, plan: &Plan| sample(data, plan, &how);
    let before = sample_of(&data, &plan);
    let e = estimate(&plan, &before, &how).unwrap();
    for (name, values) in plan.names.iter().zip(scores(&plan, &before, mimamsa_stats::Units::Standardized, &e).unwrap()) {
        data.variables.push(Variable::new(format!("{name} score")));
        data.columns.push(Column::from_numbers(&values));
    }
    for (mode, formative) in [("a", false), ("b", true)] {
        let m = of(formative).second_stage(&|name| format!("{name} score"), false).unwrap();
        let plan = Plan::new(&m).unwrap();
        let e = estimate(&plan, &sample_of(&data, &plan), &how).unwrap();
        let right = &right[mode];
        for (to, before) in plan.before.iter().enumerate() {
            for (from, path) in before.iter().zip(&e.paths[to]) {
                same(&plan.names[to], *path, &right["paths"][&*plan.node(*from)][&plan.names[to]], 1e-7);
            }
        }
        let value = named(&plan, "VALUE");
        for (i, name) in parts.iter().enumerate() {
            same(name, e.weights[value][i], &right["weights"][name], 1e-7);
            same(name, e.loadings[value][i], &right["loadings"][name], 1e-7);
        }
    }
}

#[test]
fn akaike_weights_are_those_of_seminr() {
    let right = &right("more.json")["akaike"];
    for (i, ours) in akaike_weights(&[-10.2, -14.9, -13.3]).iter().enumerate() {
        same("weight", *ours, &right[i], 1e-9);
    }
}

#[test]
fn what_a_matrix_cannot_do_is_explained() {
    let (data, how) = (survey(), Pls::default());
    let plan = Plan::new(&model(&[])).unwrap();
    let whole = sample(&data, &plan, &how);
    let k = plan.variables.len();
    let values: Vec<Vec<f64>> = (0..k).map(|i| (0..k).map(|j| whole.correlations[(i, j)]).collect()).collect();
    let matrix = mimamsa_data::Matrix { kind: mimamsa_data::MatrixKind::Correlation, cases: 500, names: plan.variables.clone(), values, means: None, deviations: None };
    let m = Sample::of_matrix(&matrix, &plan.variables).unwrap();
    let all: Vec<Option<String>> = vec![
        predict(&plan, &m, &how, &Predict::default(), 1, &go()).err(),
        permute(&plan, &m, &how, &[], &Permutation::default(), 1, &go()).err(),
        multigroup(&plan, [&m, &m], &how, &Bootstrap::default(), 1, &go()).err(),
        fimix(&plan, &m, &how, &Fimix::default(), 1, &go()).err(),
        pos(&plan, &m, &how, &Pos::default(), 1, &go()).err(),
        tetrads(&plan, &m, &Bootstrap::default(), 1, &go()).err(),
        blindfold(&plan, &m, &how, 7, &go()).err(),
        ipma(&plan, &m, &how, &vec![[1.0, 7.0]; k]).err(),
    ];
    for one in all {
        assert!(one.as_ref().is_some_and(|e| e.contains("matrix")), "{one:?}");
    }
}

/// How long large data takes: `cargo test --release -p mimamsa-stats --test more -- --ignored --nocapture`.
#[test]
#[ignore = "takes a while"]
fn many_rows_more() {
    let (small, times) = (survey(), 2000);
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
    let (plan, how, go) = (Plan::new(&model(&[])).unwrap(), Pls::default(), Progress::default());
    let sample = Sample::new(&data, &Rows::All(data.rows), &plan.variables, Gaps::Mean, &go).unwrap();
    let timed = |name: &str, work: &dyn Fn()| {
        let start = std::time::Instant::now();
        work();
        println!("{} rows, {name}: {:.2?}", data.rows, start.elapsed());
    };
    timed("PLSpredict, 10 folds, 10 times", &|| drop(predict(&plan, &sample, &how, &Predict::default(), 1, &go).unwrap()));
    let first: Vec<bool> = (0..sample.cases).map(|i| i % 2 == 0).collect();
    timed("1,000 permutations", &|| drop(permute(&plan, &sample, &how, &first, &Permutation::default(), 1, &go).unwrap()));
    let halves = [0, 1].map(|half| {
        let rows = Rows::These(std::sync::Arc::new((0..data.rows as u32).filter(|i| i % 2 == half).collect()));
        Sample::new(&data, &rows, &plan.variables, Gaps::Mean, &go).unwrap()
    });
    let thousand = Bootstrap { samples: 1000, ..Bootstrap::default() };
    timed("multigroup analysis, 1,000 samples", &|| drop(multigroup(&plan, [&halves[0], &halves[1]], &how, &thousand, 1, &go).unwrap()));
    timed("importance and performance", &|| drop(ipma(&plan, &sample, &how, &vec![[0.0, 8.0]; plan.variables.len()]).unwrap()));
    timed("tetrads, 1,000 samples", &|| drop(tetrads(&plan, &sample, &thousand, 1, &go).unwrap()));
    timed("blindfolding", &|| drop(blindfold(&plan, &sample, &how, 7, &go).unwrap()));
    timed("FIMIX-PLS, up to 2 segments, 2 starts", &|| drop(fimix(&plan, &sample, &how, &Fimix { segments: 2, starts: 2, rounds: 100, ..Fimix::default() }, 1, &go).unwrap()));
    timed("PLS-POS, 2 segments, 1 start, 100 tried", &|| drop(pos(&plan, &sample, &how, &Pos { starts: 1, depth: Some(100), ..Pos::default() }, 1, &go).unwrap()));
}
