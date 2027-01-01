//! Other views on a PLS-SEM model: importance and performance, tetrads,
//! principal components and blindfolding.

use mimamsa_model::Model;
use mimamsa_stats::{Bootstrap, Components, Estimate, Filled, INDICATORS, Ipma, Plan, Pls, Sample, Tetrads};

use crate::parts::{About, LARGE, QUALITY, RESULTS, bars, details, finished, mark, missing, plain, row, section, table};
use crate::pls::Made;
use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Rule};

/// What matters for a construct, and how well that does.
#[allow(clippy::too_many_arguments)]
pub fn ipma_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, target: usize, direct: bool, ranges: &[[f64; 2]], i: &Ipma) -> Report {
    let m = Made { plan, model, e: &i.estimate };
    let to = &plan.names[target];
    let before: Vec<usize> = (0..plan.constructs()).filter(|c| if direct { plan.before[target].contains(c) } else { m.reached(false).contains(&(*c, target)) }).collect();
    let importance = |c: usize| if direct { i.estimate.path(plan, c, target) } else { i.importance[(c, target)] };
    let (across, up) = (format!("Importance: {} on {to}", if direct { "path" } else { "total effect" }), "Performance, from 0 to 100");
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Importance-performance map",
        &format!(
            "What matters most for {to}, and how well it does. Importance says by how many points {to} rises if a construct's performance does by one. Performance is the average score on a scale from 0 to 100. Improve first what is far right and low in the map. The dashed lines are averages."
        ),
    );
    let columns = || vec![Column::new("Importance"), Column::new("Performance")];
    s.tables.push(table("Constructs", "Construct", columns(), before.iter().map(|c| row(&plan.names[*c], [importance(*c), i.performance[*c]])).collect()));
    let items: Vec<(String, [f64; 2])> =
        before.iter().flat_map(|c| plan.items[*c].iter().zip(&i.weights[*c]).map(move |(v, w)| (plan.variables[*v].clone(), [w * importance(*c), i.items[*v]]))).collect();
    s.tables.push(table("Indicators", "Indicator", columns(), items.iter().map(|(name, v)| row(name, *v)).collect()));
    s.charts.push(Chart::Map {
        title: "Constructs".into(),
        across: across.clone(),
        up: up.into(),
        points: before.iter().map(|c| (plan.names[*c].clone(), [importance(*c), i.performance[*c]])).collect(),
    });
    s.charts.push(Chart::Map { title: "Indicators".into(), across, up: up.into(), points: items });
    sections.push(s);

    let mut s = section(RESULTS, "Performance", "The average scores of all constructs and indicators, on a scale from 0 for the lowest possible answer to 100 for the highest.");
    s.tables.push(table("Constructs", "Construct", vec![Column::new("Performance")], plan.names.iter().zip(&i.performance).map(|(name, v)| row(name, [*v])).collect()));
    s.tables.push(table("Indicators", "Indicator", vec![Column::new("Performance")], plan.variables.iter().zip(&i.items).map(|(name, v)| row(name, [*v])).collect()));
    s.charts.push(bars("Performance", plan.names.iter().cloned().zip(i.performance.iter().copied()), None));
    sections.push(s);

    let mut s = section(RESULTS, "Effects", "Paths and total effects between scores from 0 to 100, and how much each indicator counts in its construct's score.");
    s.tables.push(table("Path coefficients", "Path", vec![Column::new("Path coefficient")], m.paths().iter().map(|(f, t)| row(m.arrow(*f, *t), [i.estimate.path(plan, *f, *t)])).collect()));
    s.tables.push(table("Total effects", "From and to", vec![Column::new("Total effect")], m.reached(false).iter().map(|(f, t)| row(m.arrow(*f, *t), [i.importance[(*f, *t)]])).collect()));
    s.tables.push(table("Weights", "Indicator", vec![Column::new("Weight")], m.arms().into_iter().zip(i.weights.concat()).map(|(name, w)| row(name, [w])).collect()));
    sections.push(s);

    let mut used = details(
        about,
        sample,
        [("Target", to.clone()), ("Constructs in the map", if direct { "Those with a path to the target" } else { "All that lead to the target" }.into())].into_iter().chain(plain(how)).collect(),
    );
    used.tables.push(table(
        "Ranges",
        "Indicator",
        vec![Column::new("Lowest possible answer"), Column::new("Highest possible answer")],
        plan.variables.iter().zip(ranges).map(|(name, r)| row(name, *r)).collect(),
    ));
    sections.push(used);

    let mut notes = Vec::new();
    let negative: Vec<String> = plan.items.iter().zip(&i.weights).flat_map(|(items, w)| items.iter().zip(w)).filter(|(_, w)| **w < 0.0).map(|(v, _)| plan.variables[*v].clone()).collect();
    if !negative.is_empty() {
        notes.push(format!(
            "{} {} a negative weight, so scores may lie outside of 0 to 100. Reverse what is worded the other way round, or take it out.",
            mimamsa_data::listed(&negative),
            if negative.len() == 1 { "has" } else { "have" }
        ));
    }
    notes.push("Performance depends on the ranges of the indicators. Check in the settings that they are the lowest and highest possible answers, and not just those that were given.".into());
    notes.extend(missing(sample));
    let marks = Marks {
        constructs: vec![mark("Performance", &i.performance), mark("R-square", &i.estimate.r2)],
        paths: vec![
            Mark { name: "Path coefficients".into(), values: m.on_paths(|f, t| i.estimate.path(plan, f, t)), beside: None },
            Mark { name: "Total effects".into(), values: m.on_paths(|f, t| i.importance[(f, t)]), beside: None },
        ],
        indicators: vec![mark("Weights", &i.weights.concat()), mark("Performance", &plan.items.concat().iter().map(|v| i.items[*v]).collect::<Vec<_>>())],
        ..Marks::default()
    };
    finished(about, model, "Importance-performance map", notes, marks, sections)
}

/// Whether constructs are better measured reflectively or formatively.
#[allow(clippy::too_many_arguments)]
pub fn tetrads_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, settings: &Bootstrap, seed: u64, e: &Estimate, all: &[Tetrads]) -> Report {
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Reflective or formative",
        "If a construct is behind its indicators, certain differences of their covariances (tetrads) are zero. If one of them differs from zero by more than chance, a formative measurement fits better. What a construct means should decide before this test does.",
    );
    let rows = all.iter().map(|t| {
        let (c, apart) = (t.construct, t.all.iter().filter(|t| !t.vanishes()).count());
        let now = if plan.reflective[c] { "Reflective" } else { "Formative" };
        let fits = if t.reflective() { "Reflective" } else { "Formative" };
        Row { name: plan.names[c].clone(), cells: vec![Cell::number(t.all.len() as f64), Cell::number(apart as f64), Cell::text(fits), Cell::text(now)] }
    });
    let columns = vec![Column::whole("Tetrads tested"), Column::whole("Different from zero"), Column::new("What fits"), Column::new("In the model")];
    s.tables.push(table("Reflective or formative", "Construct", columns, rows.collect()));
    sections.push(s);
    for t in all {
        let name = &plan.names[t.construct];
        let mut s = section(
            RESULTS,
            &format!("Tetrads of {name}"),
            "Each tetrad is the product of two covariances less that of two others. It differs from zero if its adjusted interval doesn't hold zero. The interval is corrected for bias, and for testing several tetrads at once.",
        );
        let named = |v: [usize; 4]| v.map(|v| plan.variables[v].as_str()).join(", ");
        let columns =
            ["Original sample (O)", "Sample mean (M)", "Standard deviation (STDEV)", "T statistics (|O/STDEV|)", "P values", "Bias", "Adjusted interval, low", "Adjusted interval, high", "Zero is"];
        let rows = t.all.iter().map(|one| {
            let b = &one.tested;
            let mut row = row(named(one.variables), [b.original, b.mean, b.deviation, b.t, b.p, one.bias, one.interval[0], one.interval[1]]);
            row.cells.push(Cell::text(if one.vanishes() { "inside" } else { "outside" }));
            row
        });
        s.tables.push(table("Tetrads", "Indicators", columns.map(Column::new).to_vec(), rows.collect()));
        sections.push(s);
    }
    let used = vec![
        ("Samples", mimamsa_data::grouped(settings.samples as usize)),
        ("Seed", seed.to_string()),
        ("Test", if settings.one_tailed { "One-tailed" } else { "Two-tailed" }.into()),
        ("Significance level", mimamsa_data::short(settings.level)),
        ("Corrected for testing many at once", "Bonferroni".into()),
    ];
    sections.push(details(about, sample, used));
    let mut notes = Vec::new();
    let skipped: Vec<String> = (0..plan.constructs()).filter(|c| !INDICATORS.contains(&plan.items[*c].len())).map(|c| plan.names[c].clone()).collect();
    if !skipped.is_empty() {
        notes.push(format!("{} {} left out: the test needs 4 to 25 indicators.", mimamsa_data::listed(&skipped), if skipped.len() == 1 { "was" } else { "were" }));
    }
    notes.extend(missing(sample));
    finished(about, model, "Tetrad analysis (CTA-PLS)", notes, Marks { indicators: vec![mark("Outer loadings", &e.loadings.concat())], ..Marks::default() }, sections)
}

/// What explains the indicators, without the model: principal components of all
/// of them, and of each construct's own.
pub fn components_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, keep: Option<usize>, whole: &Components, own: &[Option<Components>]) -> Report {
    let k = plan.variables.len();
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Components",
        "How many things the indicators measure, whatever the model says. Each component explains as much of them as it can of what those before it leave. An eigenvalue above 1 means that it explains more than one indicator does. In the scree plot, what comes after the bend is of little use.",
    );
    let mut sum = 0.0;
    let rows = whole.values.iter().enumerate().map(|(i, v)| {
        sum += v;
        row((i + 1).to_string(), [*v, v / k as f64 * 100.0, sum / k as f64 * 100.0])
    });
    s.tables.push(table("Eigenvalues", "Component", ["Eigenvalue", "Explained variance (%)", "Added up (%)"].map(Column::new).to_vec(), rows.collect()));
    s.charts.push(Chart::Steps { title: "Scree plot".into(), across: "Component".into(), steps: whole.values.iter().enumerate().map(|(i, v)| ((i + 1).to_string(), *v)).collect(), limit: Some(1.0) });
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Component loadings",
        "How strongly each indicator goes together with the components that are kept, and how much of it they explain together (communality). They are not rotated.",
    );
    let columns = (1..=whole.kept()).map(|i| Column::new(format!("Component {i}"))).chain([Column::new("Communality")]).collect();
    let rows = plan.variables.iter().enumerate().map(|(v, name)| row(name, whole.loadings.row(v).iter().copied().chain([whole.explained(v)])));
    s.tables.push(table("Component loadings", "Indicator", columns, rows.collect()));
    if k <= LARGE {
        s.charts.extend((0..whole.kept().min(6)).map(|i| bars(&format!("Component {}", i + 1), plan.variables.iter().cloned().zip((0..k).map(|v| whole.loadings[(v, i)])), None)));
    }
    sections.push(s);

    let mut s = section(
        QUALITY,
        "One thing for each construct",
        "Whether the indicators of each construct measure one thing. They do if only the first eigenvalue is above 1. This matters for reflective constructs.",
    );
    let rows = own.iter().enumerate().filter_map(|(c, own)| Some((c, own.as_ref()?))).map(|(c, own)| {
        let (first, second) = (own.values[0], own.values.get(1).copied().unwrap_or(f64::NAN));
        Row {
            name: plan.names[c].clone(),
            cells: vec![Cell::number(first), Cell::number(second), Cell::number(first / own.values.len() as f64 * 100.0), Cell::text(if second > 1.0 { "No" } else { "Yes" })],
        }
    });
    let rows: Vec<Row> = rows.collect();
    if !rows.is_empty() {
        s.tables.push(table("Components of each construct", "Construct", ["First eigenvalue", "Second eigenvalue", "Explained by the first (%)", "One thing"].map(Column::new).to_vec(), rows));
        sections.push(s);
    }
    let kept = keep.map_or("Those with an eigenvalue above 1".into(), |n| n.to_string());
    sections.push(details(about, sample, vec![("Components to keep", kept), ("From", "Correlations of the indicators".into())]));
    finished(about, model, "Principal components (PCA)", missing(sample).into_iter().collect(), Marks::default(), sections)
}

/// How well the model fills in answers that were taken out.
#[allow(clippy::too_many_arguments)]
pub fn blindfold_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, distance: u32, e: &Estimate, all: &[Filled]) -> Report {
    let m = Made { plan, model, e };
    let mut sections = Vec::new();
    for (title, text, of) in [
        (
            "Cross-validated redundancy",
            "How well the paths fill in answers that were taken out (Stone and Geisser's Q²). Above 0, the constructs that lead to a construct have predictive relevance for it: 0.02 counts as small, 0.15 as medium and 0.35 as large.",
            (|f| (f.redundancy_sse, f.redundancy)) as fn(&Filled) -> (f64, f64),
        ),
        ("Cross-validated communality", "How well a construct's own score fills in answers to its indicators that were taken out. Above 0, its measurement has predictive relevance.", |f| {
            (f.communality_sse, f.communality)
        }),
    ] {
        let mut s = section(QUALITY, title, text);
        let rows = all.iter().map(|f| row(&plan.names[f.construct], [f.sso, of(f).0, of(f).1]));
        s.tables.push(table(title, "Construct", vec![Column::new("SSO"), Column::new("SSE"), Column::with("Q² (=1−SSE/SSO)", Rule::Above)], rows.collect()));
        s.charts.push(bars(title, all.iter().map(|f| (plan.names[f.construct].clone(), of(f).1)), None));
        sections.push(s);
    }
    sections.push(details(about, sample, plain(how).into_iter().chain([("Omission distance", distance.to_string())]).collect()));
    let mut notes = vec!["PLSpredict has replaced blindfolding, as it predicts answers of people that the model wasn't estimated from. Use this to compare with older studies.".to_string()];
    notes.extend(missing(sample));
    let mut q2 = vec![f64::NAN; plan.constructs()];
    all.iter().for_each(|f| q2[f.construct] = f.redundancy);
    let marks = Marks {
        constructs: vec![mark("Q² (redundancy)", &q2), mark("R-square", &e.r2)],
        paths: vec![Mark { name: "Path coefficients".into(), values: m.on_paths(|f, t| e.path(plan, f, t)), beside: None }],
        ..Marks::default()
    };
    finished(about, model, "Blindfolding", notes, marks, sections)
}
