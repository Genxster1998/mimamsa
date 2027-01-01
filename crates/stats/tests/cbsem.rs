//! Compares CB-SEM with what lavaan finds for the same model and data.
//! `scripts/test-cbsem` makes the files with the right numbers.

use std::path::Path;

use mimamsa_data::{Data, Gaps, Matrix, MatrixKind, Options, Progress, Rows, read};
use mimamsa_model::{Constraint, Kind, Measurement, Model, Param};
use mimamsa_stats::{Bootstrap, Bootstrapped, CbEstimate, CbSem, Interval, Layout, Means, Part, Reason, Role, Sample, Scale, Start, bootstrap_cb, estimate_cb, factor_scores};
use serde_json::Value;

fn here(file: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
}

fn right(file: &str) -> Value {
    serde_json::from_slice(&std::fs::read(here("tests/right").join(file)).unwrap()).unwrap()
}

fn survey() -> Data {
    match read(&here("../../examples/simulated-survey.csv"), &Options::default(), &Progress::default()).unwrap() {
        mimamsa_data::Contents::Rows(data, _) => data,
        mimamsa_data::Contents::Matrix(..) => panic!("this isn't a table"),
    }
}

fn model(constructs: &[(&str, &[&str])], paths: &[(&str, &str)]) -> Model {
    let mut m = Model::new(Kind::CbSem);
    for (name, items) in constructs {
        m.add_construct(Some(name), &items.iter().map(|i| (*i).to_string()).collect::<Vec<_>>(), None).unwrap();
    }
    paths.iter().for_each(|(from, to)| m.connect(from, to).unwrap());
    m
}

const QUAL: (&str, &[&str]) = ("QUAL", &["QUAL1", "QUAL2", "QUAL3", "QUAL4"]);
const PRICE: (&str, &[&str]) = ("PRICE", &["PRICE1", "PRICE2", "PRICE3"]);
const TRUST: (&str, &[&str]) = ("TRUST", &["TRUST1", "TRUST2", "TRUST3"]);
const SAT: (&str, &[&str]) = ("SAT", &["SAT1", "SAT2", "SAT3"]);
const SWITCH: (&str, &[&str]) = ("SWITCH", &["SWITCH1", "SWITCH2", "SWITCH3"]);
const LOY: (&str, &[&str]) = ("LOY", &["LOY1", "LOY2", "LOY3", "LOY4"]);
const PATHS: [(&str, &str); 7] = [("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("SAT", "LOY"), ("TRUST", "LOY"), ("SWITCH", "LOY")];

fn whole() -> Model {
    model(&[QUAL, PRICE, TRUST, SAT, SWITCH, LOY], &PATHS)
}

fn exact() -> CbSem {
    CbSem { stop: 9, changes_from: 1.0, ..CbSem::default() }
}

fn rule(of: Param, fixed: Option<f64>, label: Option<&str>) -> Constraint {
    Constraint { of, fixed, label: label.map(Into::into), start: None }
}

fn loading(c: &str, i: &str) -> Param {
    Param::Loading { construct: c.into(), indicator: i.into() }
}

fn path(from: &str, to: &str) -> Param {
    Param::Path { from: from.into(), to: to.into() }
}

struct Done {
    layout: Layout,
    sample: Sample,
    how: CbSem,
    e: CbEstimate,
}

fn run(m: &Model, how: CbSem) -> Done {
    let data = survey();
    let layout = Layout::new(m, &how).unwrap();
    let sample = Sample::new(&data, &Rows::All(data.rows), &layout.variables, how.missing, &Progress::default()).unwrap();
    let e = estimate_cb(&layout, &sample, &how, &Progress::default()).unwrap();
    Done { layout, sample, how, e }
}

#[track_caller]
fn same(what: &str, ours: f64, right: &Value, off: f64) {
    match right.as_f64() {
        Some(right) => assert!((ours - right).abs() <= off * right.abs().max(1.0), "{what}: {ours} isn't {right}"),
        None => panic!("{what}: there is nothing to compare {ours} with"),
    }
}

/// What lavaan calls a number. Paths from constructs without indicators are loadings there.
fn keys(of: &Param) -> Vec<String> {
    let both = |a: &String, b: &String| vec![format!("{a}~~{b}"), format!("{b}~~{a}")];
    match of {
        Param::Loading { construct, indicator } => vec![format!("{construct}=~{indicator}"), format!("{construct}~{indicator}")],
        Param::Path { from, to } => vec![format!("{to}~{from}"), format!("{from}=~{to}")],
        Param::Covariance { a, b } | Param::ErrorCovariance { a, b } => both(a, b),
        Param::Variance { construct } => vec![format!("{construct}~~{construct}")],
        Param::ErrorVariance { indicator } => vec![format!("{indicator}~~{indicator}")],
        Param::Mean { construct } => vec![format!("{construct}~1")],
        Param::Intercept { indicator } => vec![format!("{indicator}~1")],
    }
}

const OFF: f64 = 1e-5;

/// Compares all that lavaan reports with an estimate.
fn compare(d: &Done, right: &Value) {
    let (l, e) = (&d.layout, &d.e);
    let mut seen = 0;
    for (n, v) in l.numbers.iter().zip(&e.numbers) {
        let Some(right) = keys(&n.of).iter().find_map(|k| right["estimates"].get(k)) else { panic!("lavaan has no {}", n.name) };
        seen += 1;
        same(&n.name, v.value, &right["est"], OFF);
        same(&format!("error of {}", n.name), v.error, &right["se"], OFF);
        // A variance of zero has no standardized value.
        if right["std"].is_number() && v.standard.is_finite() {
            // lavaan stops a little early, which shows where a variance is close to zero.
            same(&format!("{}, standardized", n.name), v.standard, &right["std"], 3e-5);
            if right["std_se"].is_number() {
                same(&format!("error of {}, standardized", n.name), v.standard_error, &right["std_se"], 1e-4);
            }
        }
    }
    let all = right["estimates"].as_object().unwrap();
    assert!(all.len() - seen <= 1, "{seen} of {}", all.len());
    for (i, a) in l.variables.iter().enumerate() {
        for (j, b) in l.variables.iter().enumerate() {
            same(&format!("implied {a} {b}"), e.implied[(i, j)], &right["implied"][a][b], OFF);
        }
        if right["r2"][a].is_number() {
            same(&format!("R² of {a}"), e.item_r2[i], &right["r2"][a], OFF);
        }
    }
    for (c, name) in l.names[..l.constructs].iter().enumerate().filter(|(c, _)| l.is_explained(*c)) {
        same(&format!("R² of {name}"), e.r2[c], &right["r2"][name], OFF);
    }
    let fit = &e.fit[0];
    let of = |what: &str, ours: f64| same(what, ours, &right["fit"][what], OFF);
    for (what, ours) in [
        ("npar", fit.parameters),
        ("chisq", fit.chi2),
        ("df", fit.freedom),
        ("pvalue", fit.p),
        ("baseline.chisq", e.fit[1].chi2),
        ("baseline.df", e.fit[1].freedom),
        ("cfi", fit.cfi),
        ("tli", fit.tli),
        ("nfi", fit.nfi),
        ("logl", fit.log_likelihood),
        ("aic", fit.aic),
        ("bic", fit.bic),
        ("bic2", fit.abic),
        ("rmsea", fit.rmsea),
        ("rmsea.ci.lower", fit.rmsea_range[0]),
        ("rmsea.ci.upper", fit.rmsea_range[1]),
        ("rmsea.pvalue", fit.close),
        ("srmr", fit.srmr),
    ] {
        of(what, ours);
    }
    if !l.means {
        of("gfi_lisrel", fit.gfi);
        of("agfi_lisrel", fit.agfi);
    }
    for (i, a) in l.variables.iter().enumerate() {
        for (j, b) in l.variables.iter().enumerate() {
            let Some(z) = right["residuals"]["standardized"][a][b].as_f64() else { continue };
            let size = (e.observed[(i, i)] * e.observed[(j, j)]).sqrt();
            same(&format!("residual {a} {b}"), (e.observed[(i, j)] - e.implied[(i, j)]) / size, &right["residuals"]["correlation"][a][b], OFF);
            // Their standard errors. Where nothing is left, those are only noise.
            let (ours, theirs) = (e.observed[(i, j)] - e.implied[(i, j)], right["residuals"]["correlation"][a][b].as_f64().unwrap() * size);
            if z.abs() > 0.05 {
                assert!((ours / e.residuals[(i, j)] / (theirs / z) - 1.0).abs() < 1e-4, "residual of {a} {b} in standard errors: {} isn't {z}", e.residuals[(i, j)]);
            }
        }
    }
}

fn compare_changes(d: &Done, right: &Value) {
    let all = right["indices"].as_array().unwrap();
    assert!(!all.is_empty());
    for change in d.e.changes.iter().filter(|c| c.reason == Reason::Missing) {
        // lavaan doesn't list all that are the same as others.
        let Some(right) = all.iter().find(|i| keys(&change.of).iter().any(|k| i["of"] == k.as_str())) else {
            assert!(matches!(change.of, Param::Path { .. } | Param::Covariance { .. }), "lavaan doesn't list {}", change.name);
            continue;
        };
        same(&format!("index of {}", change.name), change.index, &right["mi"], 1e-4);
        same(&format!("change of {}", change.name), change.change, &right["epc"], 1e-4);
        same(&format!("standardized change of {}", change.name), change.standard, &right["sepc"], 1e-4);
    }
    let ours = |of: &Value| d.e.changes.iter().any(|c| keys(&c.of).iter().any(|k| of == k.as_str()));
    let measures = |of: &str| of.contains("=~") || of.contains(|c: char| c.is_ascii_digit());
    for index in all.iter().filter(|i| i["mi"].as_f64().unwrap() > 1.001 && measures(i["of"].as_str().unwrap())) {
        assert!(ours(&index["of"]), "{} is missing", index["of"]);
    }
}

#[test]
fn a_whole_model_is_that_of_lavaan() {
    let right = right("cbsem.json");
    let d = run(&whole(), exact());
    println!("{} rounds", d.e.rounds);
    compare(&d, &right["plain"]);
    compare_changes(&d, &right["plain"]);
    assert!(d.e.notes.is_empty(), "{:?}", d.e.notes);

    // Effects, and how sure they are.
    let at = |name: &str| d.layout.names.iter().position(|n| n == name).unwrap();
    let specific = |way: &[&str]| &d.e.specific[d.layout.chains.iter().position(|c| c.iter().map(|i| d.layout.names[*i].as_str()).eq(way.iter().copied())).unwrap()];
    let (q, s, l) = (at("QUAL"), at("SAT"), at("LOY"));
    for (what, ours) in [
        ("q_t_s", specific(&["QUAL", "TRUST", "SAT"])),
        ("q_t_s_l", specific(&["QUAL", "TRUST", "SAT", "LOY"])),
        ("q_s_l", specific(&["QUAL", "SAT", "LOY"])),
        ("indirect_q_l", &d.e.indirect.0[q][l]),
        ("total_q_s", &d.e.total.0[q][s]),
    ] {
        same(what, ours.value, &right["effects"][what]["est"], OFF);
        same(&format!("error of {what}"), ours.error, &right["effects"][what]["se"], OFF);
    }

    let reliable = &right["reliability"];
    for (c, name) in d.layout.names.iter().enumerate() {
        for (what, ours) in [("alpha", &d.e.raw_alpha), ("ave", &d.e.ave), ("rho_c", &d.e.rho_c)] {
            same(&format!("{what} of {name}"), ours[c], &reliable[what][name], OFF);
        }
    }
    let mardia = d.e.mardia.unwrap();
    for (what, ours) in [
        ("skewness", mardia.skewness),
        ("skew_chi2", mardia.skewness_chi2),
        ("skew_df", mardia.skewness_freedom),
        ("skew_p", mardia.skewness_p),
        ("kurtosis", mardia.kurtosis),
        ("kurt_z", mardia.kurtosis_z),
    ] {
        same(what, ours, &right["mardia"][what], 1e-7);
    }
    let scores = factor_scores(&d.layout, &d.sample, &d.e).unwrap();
    for (c, name) in d.layout.names.iter().enumerate() {
        for row in 0..5 {
            same(&format!("score of {name}"), scores[c][row], &right["scores"][name][row], OFF);
        }
    }
}

#[test]
fn settings_lead_to_what_lavaan_finds() {
    let right = right("cbsem.json");
    let casewise = run(&whole(), CbSem { missing: Gaps::Casewise, ..exact() });
    assert_eq!(casewise.sample.cases, 458);
    compare(&casewise, &right["casewise"]);
    let cfa = run(&whole(), CbSem { measurement_only: true, ..exact() });
    compare(&cfa, &right["cfa"]);
    compare_changes(&cfa, &right["cfa"]);
    compare(&run(&whole(), CbSem { scale: Scale::Variance, ..exact() }), &right["variance"]);
    let means = run(&whole(), CbSem { means: Means::Indicators, ..exact() });
    compare(&means, &right["means"]);
    compare_changes(&means, &right["means"]);
}

#[test]
fn constraints_are_kept() {
    let right = right("cbsem.json");
    let mut m = whole();
    for of in [loading("QUAL", "QUAL2"), loading("QUAL", "QUAL3")] {
        m.constrain(rule(of, None, Some("a"))).unwrap();
    }
    for to in ["TRUST", "SAT"] {
        m.constrain(rule(path("QUAL", to), None, Some("p"))).unwrap();
    }
    m.constrain(rule(path("PRICE", "SAT"), Some(0.25), None)).unwrap();
    m.covary_errors("QUAL1", "QUAL2").unwrap();
    m.covary_errors("LOY1", "SAT3").unwrap();
    let d = run(&m, exact());
    compare(&d, &right["equal"]);
    let released: Vec<f64> = d.e.changes.iter().filter(|c| c.reason == Reason::Equal).map(|c| c.index).collect();
    let mut wanted: Vec<f64> = right["released"].as_array().unwrap().iter().map(|r| r["mi"].as_f64().unwrap()).collect();
    wanted.sort_by(|a, b| b.total_cmp(a));
    assert!(released.len() == 2 && released.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < 1e-3), "{released:?} and {wanted:?}");
    assert!(d.e.changes.iter().all(|c| c.reason != Reason::Fixed) || d.e.changes.iter().any(|c| c.name == "PRICE → SAT"));
}

#[test]
fn unusual_models_are_those_of_lavaan() {
    let right = right("cbsem.json");
    // Growth: two constructs share their indicators, and have means.
    let items: &[&str] = &["QUAL1", "QUAL2", "QUAL3", "QUAL4"];
    let mut m = model(&[("level", items), ("slope", items), PRICE], &[("level", "PRICE")]);
    for (i, item) in items.iter().enumerate() {
        m.constrain(rule(loading("level", item), Some(1.0), None)).unwrap();
        m.constrain(rule(loading("slope", item), Some(i as f64), None)).unwrap();
    }
    m.covary("slope", "PRICE").unwrap();
    m.constrain(rule(Param::Covariance { a: "slope".into(), b: "PRICE".into() }, Some(0.0), None)).unwrap();
    compare(&run(&m, CbSem { means: Means::Constructs, ..exact() }), &right["growth"]);

    let second = model(&[QUAL, TRUST, SAT, LOY, ("GOOD", &[])], &[("GOOD", "QUAL"), ("GOOD", "TRUST"), ("GOOD", "SAT"), ("GOOD", "LOY")]);
    compare(&run(&second, exact()), &right["second"]);

    let mut both = model(&[QUAL, PRICE, TRUST, SAT, SWITCH, LOY], &[("QUAL", "TRUST"), ("QUAL", "SAT"), ("PRICE", "SAT"), ("TRUST", "SAT"), ("LOY", "SAT"), ("SAT", "LOY"), ("SWITCH", "LOY")]);
    both.covary("SAT", "LOY").unwrap();
    compare(&run(&both, exact()), &right["both"]);

    let cross = model(&[("SAT", &["SAT1", "SAT2", "SAT3", "LOY1"]), ("LOY", &["LOY2", "LOY1", "LOY3", "LOY4"]), ("AGE", &["QUAL1"])], &[("SAT", "LOY"), ("AGE", "LOY")]);
    compare(&run(&cross, exact()), &right["cross"]);

    let mut formative = model(&[QUAL, SAT, LOY, PRICE], &[("QUAL", "SAT"), ("PRICE", "SAT"), ("SAT", "LOY"), ("PRICE", "LOY")]);
    formative.constructs[3].measurement = Measurement::Formative;
    compare(&run(&formative, exact()), &right["formative"]);
}

fn classic() -> (Model, Matrix) {
    let given = &right("cbsem.json")["matrix"];
    let list = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
    let matrix = Matrix {
        kind: MatrixKind::Covariance,
        cases: 301,
        names: given["names"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().into()).collect(),
        values: given["values"].as_array().unwrap().iter().map(list).collect(),
        means: None,
        deviations: None,
    };
    (model(&[("visual", &["x1", "x2", "x3"]), ("textual", &["x4", "x5", "x6"]), ("speed", &["x7", "x8", "x9"])], &[]), matrix)
}

#[test]
fn a_matrix_is_enough() {
    let (m, matrix) = classic();
    let how = exact();
    let layout = Layout::new(&m, &how).unwrap();
    let sample = Sample::of_matrix(&matrix, &layout.variables).unwrap();
    let e = estimate_cb(&layout, &sample, &how, &Progress::default()).unwrap();
    assert!((e.fit[0].chi2 - 85.3055).abs() < 1e-3);
    assert!(factor_scores(&layout, &sample, &e).is_err() && e.mardia.is_none());
    assert!(bootstrap_cb(&layout, &sample, &how, &Bootstrap::default(), 1, &e, &Progress::default()).unwrap_err().contains("matrix"));
    let d = Done { layout, sample, how, e };
    let right = &right("cbsem.json")["classic"];
    compare(&d, right);
    compare_changes(&d, right);
    let how = CbSem { means: Means::Indicators, ..CbSem::default() };
    assert!(estimate_cb(&Layout::new(&m, &how).unwrap(), &d.sample, &how, &Progress::default()).unwrap_err().contains("without means"));
}

#[test]
fn the_start_makes_no_difference() {
    let usual = run(&whole(), exact());
    let plain = run(&whole(), CbSem { start: Start::OneZero, ..exact() });
    assert!(plain.e.rounds > usual.e.rounds && usual.e.rounds < 12, "{} and {} rounds", plain.e.rounds, usual.e.rounds);
    let mut m = whole();
    m.constrain(Constraint { of: path("QUAL", "SAT"), fixed: None, label: None, start: Some(-2.0) }).unwrap();
    let odd = run(&m, exact());
    assert_eq!(odd.e.began[odd.layout.numbers.iter().position(|n| n.name == "QUAL → SAT").unwrap()], -2.0);
    for other in [&plain, &odd] {
        assert!(usual.e.numbers.iter().zip(&other.e.numbers).all(|(a, b)| (a.value - b.value).abs() < 1e-6));
    }
}

#[test]
fn what_cannot_be_estimated_is_explained() {
    let trouble = |m: &Model, how: &CbSem| {
        let data = survey();
        let layout = match Layout::new(m, how) {
            Ok(layout) => layout,
            Err(e) => return e,
        };
        let sample = Sample::new(&data, &Rows::All(data.rows), &layout.variables, how.missing, &Progress::default()).unwrap();
        estimate_cb(&layout, &sample, how, &Progress::default()).unwrap_err()
    };
    // Two indicators alone say too little.
    let few = trouble(&model(&[("QUAL", &["QUAL1", "QUAL2"])], &[]), &CbSem::default());
    assert!(few.contains("4 numbers") && few.contains("3 variances"), "{few}");
    // There are enough in all, but nothing gives this construct a scale.
    let mut m = whole();
    m.constrain(rule(Param::Variance { construct: "QUAL".into() }, None, None)).unwrap();
    for i in QUAL.1 {
        m.constrain(rule(loading("QUAL", i), None, None)).unwrap();
    }
    let loose = trouble(&m, &CbSem::default());
    assert!(loose.contains("can't tell these numbers apart") && loose.contains("QUAL"), "{loose}");
    // Means of constructs and intercepts of all their indicators.
    let both = trouble(&whole(), &CbSem { means: Means::Both, ..CbSem::default() });
    assert!(both.contains("can't tell these numbers apart") && both.contains("Intercept of") && both.contains("Mean of"), "{both}");
    let small = survey();
    let rows = Rows::These(std::sync::Arc::new((0..15).collect()));
    let layout = Layout::new(&whole(), &CbSem::default()).unwrap();
    let sample = Sample::new(&small, &rows, &layout.variables, Gaps::Mean, &Progress::default()).unwrap();
    let error = estimate_cb(&layout, &sample, &CbSem::default(), &Progress::default()).unwrap_err();
    assert!(error.contains("only 15 rows for 20 indicators"), "{error}");
}

fn drawn(d: &Done, settings: &Bootstrap) -> Bootstrapped {
    bootstrap_cb(&d.layout, &d.sample, &d.how, settings, 1, &d.e, &Progress::default()).unwrap()
}

#[test]
fn standard_errors_are_those_of_lavaans_bootstrap() {
    let right = right("cbsem-bootstrap.json");
    let d = run(&whole(), CbSem::default());
    let start = std::time::Instant::now();
    let b = drawn(&d, &Bootstrap { complete: true, samples: 5000, ..Bootstrap::default() });
    println!("{:?}, {} failed", start.elapsed(), b.failed);
    assert!(b.failed < 5);
    // Both are only known as exactly as their samples tell, 2,000 of lavaan's.
    for (part, before) in [(Part::Numbers, ""), (Part::Standardized, "std:")] {
        for (n, t) in d.layout.numbers.iter().zip(b.part(part).unwrap()).filter(|(n, t)| matches!(n.role, Role::Free(_)) && t.deviation > 0.0) {
            let Some(key) = keys(&n.of).into_iter().map(|k| format!("{before}{k}")).find(|k| right["se"].get(k).is_some()) else { panic!("no {}", n.name) };
            let se = right["se"][&key].as_f64().unwrap();
            let low = right["low"][&key].as_f64().unwrap();
            let high = right["high"][&key].as_f64().unwrap();
            assert!((t.deviation / se - 1.0).abs() < 0.09, "{key}: {} isn't {se}", t.deviation);
            assert!((t.interval[0] - low).abs() < 0.25 * se && (t.interval[1] - high).abs() < 0.25 * se, "{key}: {:?} isn't {low} to {high}", t.interval);
        }
    }
    let (ours, theirs) = (b.chi2.unwrap(), &right["chisq"]);
    println!("{ours:?}, {theirs}");
    assert!((ours.mean / theirs["mean"].as_f64().unwrap() - 1.0).abs() < 0.02);
    assert!((ours.p - theirs["p"].as_f64().unwrap()).abs() < 0.05);
    assert!((ours.bounds[0] / theirs["q95"].as_f64().unwrap() - 1.0).abs() < 0.03);
}

#[test]
fn samples_do_not_depend_on_threads() {
    let d = run(&whole(), CbSem { means: Means::Indicators, ..CbSem::default() });
    let settings = Bootstrap { samples: 200, complete: true, interval: Interval::BiasCorrected, ..Bootstrap::default() };
    let all = drawn(&d, &settings);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| drawn(&d, &settings));
    assert_eq!(format!("{:?}{:?}", all.parts, all.chi2), format!("{:?}{:?}", one.parts, one.chi2));
}

/// How long large models and data take: `cargo test --release -p mimamsa-stats --test cbsem -- --ignored --nocapture`.
#[test]
#[ignore = "takes a while"]
fn many_indicators() {
    let small = survey();
    for (constructs, times) in [(6, 2000), (25, 4)] {
        let mut data = small.clone();
        data.rows = small.rows * times;
        let noise = |i: usize, c: usize| ((i as f64 * 0.754_877_666 + c as f64 * 0.569_840_29).fract() - 0.5) * 0.8;
        // Later constructs have the answers of other people, so they are new.
        let column = |c: usize, turn: usize| {
            let answers = small.answers(c);
            mimamsa_data::Column::from_numbers(&(0..data.rows).map(|i| answers.number((i + turn * 37) % small.rows) + noise(i, c + 50 * turn)).collect::<Vec<_>>())
        };
        let mut m = Model::new(Kind::CbSem);
        let first = small.find("QUAL1").unwrap();
        (data.columns, data.variables) = (Vec::new(), Vec::new());
        for c in 0..constructs {
            let items: Vec<String> = (0..4).map(|i| format!("v{c}_{i}")).collect();
            for (i, item) in items.iter().enumerate() {
                data.columns.push(column(first + i, c));
                let mut v = small.variables[first + i].clone();
                v.name = item.clone();
                data.variables.push(v);
            }
            m.add_construct(Some(&format!("C{c}")), &items, None).unwrap();
            if c > 0 {
                m.connect(&format!("C{}", (c - 1) / 2), &format!("C{c}")).unwrap();
            }
        }
        let how = CbSem::default();
        let layout = Layout::new(&m, &how).unwrap();
        let start = std::time::Instant::now();
        let sample = Sample::new(&data, &Rows::All(data.rows), &layout.variables, Gaps::Mean, &Progress::default()).unwrap();
        let read = start.elapsed();
        let e = estimate_cb(&layout, &sample, &how, &Progress::default()).unwrap();
        println!("{} rows, {} indicators, {} numbers: read in {read:?}, estimated after {:?} in {} rounds", data.rows, layout.variables.len(), layout.free, start.elapsed(), e.rounds);
        let start = std::time::Instant::now();
        let b = bootstrap_cb(&layout, &sample, &how, &Bootstrap { samples: 500, ..Bootstrap::default() }, 1, &e, &Progress::default()).unwrap();
        println!("500 samples in {:?}, {} failed", start.elapsed(), b.failed);
    }
}
