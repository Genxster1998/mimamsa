//! Groups of people that nobody knew of: FIMIX-PLS and PLS-POS.

use mimamsa_data::{count, grouped};
use mimamsa_model::Model;
use mimamsa_stats::{Criteria, Estimate, Fimix, Mixture, Plan, Pls, Pos, Sample, Segments};

use crate::chart::GROUPS;
use crate::parts::{About, RESULTS, bars, details, finished, mark, missing, plain, power_of_ten, row, section, table};
use crate::pls::Made;
use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Section, Segmented};

fn segment(at: usize) -> String {
    format!("Segment {}", at + 1)
}

/// The same results in all segments: in one chart if there are few, or else in
/// one for each.
fn drawn(title: &str, rows: &[(String, Vec<f64>)]) -> Vec<Chart> {
    let segments = rows.first().map_or(0, |(_, v)| v.len());
    if segments <= GROUPS {
        return vec![Chart::Groups { title: title.into(), names: (0..segments).map(segment).collect(), bars: rows.to_vec() }];
    }
    (0..segments).map(|s| bars(&format!("{title}, {}", segment(s).to_lowercase()), rows.iter().map(|(name, v)| (name.clone(), v[s])), None)).collect()
}

fn listed(rows: &[(String, Vec<f64>)], before: impl Fn(usize) -> Vec<f64>) -> Vec<Row> {
    rows.iter().enumerate().map(|(i, (name, values))| row(name, before(i).into_iter().chain(values.iter().copied()))).collect()
}

/// A criterion: its name, its number, and whether the largest one is best.
type Criterion = (&'static str, fn(&Criteria) -> f64, bool);

const CRITERIA: [Criterion; 11] = [
    ("AIC (Akaike)", |c| c.aic, false),
    ("AIC3 (modified AIC with factor 3)", |c| c.aic3, false),
    ("AIC4 (modified AIC with factor 4)", |c| c.aic4, false),
    ("BIC (Bayes)", |c| c.bic, false),
    ("CAIC (consistent AIC)", |c| c.caic, false),
    ("HQ (Hannan-Quinn)", |c| c.hq, false),
    ("MDL5 (minimum description length with factor 5)", |c| c.mdl5, false),
    ("LnL (log likelihood)", |c| c.ln_l, true),
    ("EN (normed entropy)", |c| c.en, true),
    ("NFI (non-fuzzy index)", |c| c.nfi, true),
    ("NEC (normalized entropy criterion)", |c| c.nec, false),
];

/// How many segments a criterion speaks for.
fn best(all: &[Mixture], of: fn(&Criteria) -> f64, largest: bool) -> Option<usize> {
    let values = all.iter().enumerate().map(|(i, m)| (i + 1, of(&m.criteria))).filter(|(_, v)| v.is_finite());
    values.min_by(|a, b| if largest { b.1.total_cmp(&a.1) } else { a.1.total_cmp(&b.1) }).map(|(segments, _)| segments)
}

/// The segments that a mixture of regressions found, for 1, 2, 3 and so on.
#[allow(clippy::too_many_arguments)]
pub fn fimix_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, settings: &Fimix, seed: u64, e: &Estimate, all: &[Mixture]) -> Report {
    let m = Made { plan, model, e };
    let name = |n: usize| count(n, "segment", "segments");
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Number of segments",
        "Which number of segments fits best. The smaller a criterion, the better, but for LnL, EN and NFI. If AIC3 and CAIC speak for the same number, that is usually right; AIC4 and BIC also do well. AIC speaks for too many and MDL5 for too few. An EN above 0.5 says that people clearly belong to one segment. The segments must also be large enough, and make sense.",
    );
    let columns = (1..=all.len()).map(|n| Column::new(name(n))).chain([Column::new("Best")]).collect();
    let rows = CRITERIA.iter().map(|(title, of, largest)| {
        // The likelihood always grows, and one segment is always clear.
        let speaks = if title.starts_with("LnL") || title.starts_with("EN") || title.starts_with("NFI") || title.starts_with("NEC") { None } else { best(all, *of, *largest) };
        Row { name: (*title).into(), cells: all.iter().map(|m| Cell::number(of(&m.criteria))).chain([speaks.and_then(|n| Cell::text(name(n)))]).collect() }
    });
    s.tables.push(table("Criteria", "Criterion", columns, rows.collect()));
    let most = all.len();
    let rows = all.iter().map(|m| {
        let cells = (0..most).map(|i| m.shares.get(i).and_then(|v| Cell::number(v * 100.0))).chain([m.sizes.iter().min().and_then(|n| Cell::number(*n as f64))]);
        Row { name: name(m.shares.len()), cells: cells.collect() }
    });
    s.tables.push(table("Sizes", "Solution", (0..most).map(|i| Column::new(format!("{} (%)", segment(i)))).chain([Column::whole("Rows in the smallest")]).collect(), rows.collect()));
    if most > 1 {
        for (title, of, _) in CRITERIA.iter().filter(|(t, ..)| ["AIC3", "AIC4", "BIC", "CAIC"].iter().any(|c| t.starts_with(c))) {
            let short = title.split(' ').next().unwrap_or(title);
            s.charts.push(Chart::Steps { title: short.into(), across: "Segments".into(), steps: all.iter().enumerate().map(|(i, m)| ((i + 1).to_string(), of(&m.criteria))).collect(), limit: None });
        }
    }
    sections.push(s);

    let arrows: Vec<(usize, usize, String)> =
        plan.before.iter().enumerate().flat_map(|(to, before)| (0..before.len()).map(move |at| (to, at))).map(|(to, at)| (to, at, m.arrow(plan.before[to][at], to))).collect();
    let goals: Vec<usize> = (0..plan.constructs()).filter(|c| plan.is_explained(*c)).collect();
    for found in all.iter().skip(1) {
        let segments = found.shares.len();
        let mut s = section(RESULTS, &name(segments), "The paths in each segment, and how much they explain there. The first segment is the largest one.");
        let each = |of: &dyn Fn(usize) -> f64| (0..segments).map(of).collect::<Vec<f64>>();
        let columns = |whole: bool| whole.then(|| Column::new("Everyone")).into_iter().chain((0..segments).map(|i| Column::new(segment(i)))).collect::<Vec<_>>();
        let paths: Vec<(String, Vec<f64>)> = arrows.iter().map(|(to, at, arrow)| (arrow.clone(), each(&|g| found.paths[g][*to][*at]))).collect();
        s.tables.push(table("Path coefficients", "Path", columns(true), listed(&paths, |i| vec![all[0].paths[0][arrows[i].0][arrows[i].1]])));
        let r2: Vec<(String, Vec<f64>)> = goals.iter().map(|c| (plan.names[*c].clone(), each(&|g| found.r2[g][*c]))).collect();
        s.tables.push(table("R-square", "Construct", columns(true), listed(&r2, |i| vec![all[0].r2[0][goals[i]]])));
        let rest: Vec<(String, Vec<f64>)> = goals.iter().map(|c| (plan.names[*c].clone(), each(&|g| found.variances[g][*c]))).collect();
        s.tables.push(table("Unexplained variance", "Construct", columns(false), listed(&rest, |_| Vec::new())));
        if settings.intercepts {
            let rows: Vec<(String, Vec<f64>)> = goals.iter().map(|c| (plan.names[*c].clone(), each(&|g| found.intercepts[g][*c]))).collect();
            s.tables.push(table("Intercepts", "Construct", columns(false), listed(&rows, |_| Vec::new())));
        }
        let rows = (0..segments).map(|g| Row { name: segment(g), cells: vec![Cell::number(found.shares[g] * 100.0), Cell::number(found.sizes[g] as f64)] });
        s.tables.push(table("Sizes", "Segment", vec![Column::new("Share (%)"), Column::whole("Rows")], rows.collect()));
        s.charts.extend(drawn("Path coefficients", &paths));
        sections.push(s);
    }

    let mut used = plain(how);
    used.extend([
        ("Most segments", settings.segments.to_string()),
        ("Starts for each number", grouped(settings.starts as usize)),
        ("Most iterations", grouped(settings.rounds as usize)),
        ("Stop criterion", power_of_ten(settings.stop)),
        ("Intercepts", if settings.intercepts { "One in each segment" } else { "None" }.into()),
        ("Seed", seed.to_string()),
    ]);
    sections.push(details(about, sample, used));
    let mut notes = Vec::new();
    let by = |title: &str| CRITERIA.iter().find(|(t, ..)| t.split(' ').next() == Some(title)).and_then(|(_, of, largest)| best(all, *of, *largest));
    if most > 1 {
        notes.push(match (by("AIC3"), by("CAIC"), by("AIC4"), by("BIC")) {
            (Some(a), Some(b), ..) if a == b => format!("AIC3 and CAIC both speak for {}.", name(a)),
            (.., Some(a), Some(b)) if a == b => format!("AIC4 and BIC both speak for {}.", name(a)),
            _ => "The criteria don't agree on a number of segments. Choose one that makes sense and has enough rows in each segment.".into(),
        });
    }
    // More segments can always fit at least as well as fewer.
    let worse = all.windows(2).find(|w| w[1].criteria.ln_l < w[0].criteria.ln_l - 1e-6 * w[0].criteria.ln_l.abs());
    if let Some([fewer, more]) = worse {
        notes.push(format!("{} fit worse than {}, so the best solution wasn't found. Use more starts.", name(more.shares.len()), name(fewer.shares.len())));
    }
    let unsettled: Vec<String> = all.iter().filter(|m| !m.settled).map(|m| name(m.shares.len())).collect();
    if !unsettled.is_empty() {
        notes.push(format!("The results for {} still changed when the iterations ran out. Allow more.", mimamsa_data::listed(&unsettled)));
    }
    notes.extend(missing(sample));
    notes.push("Add the segments to the data to find out who is in them, or to calculate the model for each.".into());
    let marks =
        Marks { constructs: vec![mark("R-square", &e.r2)], paths: vec![Mark { name: "Path coefficients".into(), values: m.on_paths(|f, t| e.path(plan, f, t)), beside: None }], ..Marks::default() };
    let segments = all.iter().skip(1).map(|m| Segmented::new(m.shares.len(), sample.used(), &m.of)).collect();
    Report { segments, ..finished(about, model, "FIMIX-PLS", notes, marks, sections) }
}

/// The segments that explain the most, each with a model of its own.
#[allow(clippy::too_many_arguments)]
pub fn pos_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, settings: &Pos, seed: u64, p: &Segments) -> Report {
    let m = Made { plan, model, e: &p.whole };
    let segments = p.sizes.len();
    let all = p.sizes.iter().sum::<usize>().max(1) as f64;
    let each = |of: &dyn Fn(&Estimate) -> f64| p.estimates.iter().map(of).collect::<Vec<f64>>();
    let columns = |last: Option<&str>| [Column::new("Everyone")].into_iter().chain((0..segments).map(|i| Column::new(segment(i)))).chain(last.map(Column::new)).collect::<Vec<_>>();
    let goals: Vec<usize> = (0..plan.constructs()).filter(|c| plan.is_explained(*c)).collect();
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Segments",
        "People were put into segments so that the model explains as much as possible in each (PLS-POS). R-square in the segments is higher than for everyone if there are groups for whom paths differ. It always rises a little, so only large gains count.",
    );
    let rows = p.sizes.iter().enumerate().map(|(i, n)| Row { name: segment(i), cells: vec![Cell::number(*n as f64), Cell::number(*n as f64 / all * 100.0)] });
    s.tables.push(table("Sizes", "Segment", vec![Column::whole("Rows"), Column::new("Share (%)")], rows.collect()));
    let r2: Vec<(String, Vec<f64>)> = goals.iter().map(|c| (plan.names[*c].clone(), each(&|e| e.r2[*c]))).collect();
    let rows = goals.iter().zip(&r2).map(|(c, (name, values))| {
        let average = values.iter().zip(&p.sizes).map(|(v, n)| v * *n as f64).sum::<f64>() / all;
        row(name, [p.whole.r2[*c]].into_iter().chain(values.iter().copied()).chain([average]))
    });
    s.tables.push(table("R-square", "Construct", columns(Some("Average of the segments")), rows.collect()));
    let mut starts: Vec<f64> = p.objectives.clone();
    starts.sort_by(|a, b| b.total_cmp(a));
    let rows = starts.iter().enumerate().map(|(i, v)| row((i + 1).to_string(), [*v]));
    s.tables.push(table("Solutions of all starts", "Place", vec![Column::new("Explained variance, added up")], rows.collect()));
    s.charts.extend(drawn("R-square", &r2));
    sections.push(s);

    let paths: Vec<(String, Vec<f64>)> = m.paths().iter().map(|(f, t)| (m.arrow(*f, *t), each(&|e| e.path(plan, *f, *t)))).collect();
    let mut s: Section = section(RESULTS, "Path coefficients", "The paths for everyone and in each segment. Large differences show what sets the segments apart.");
    let order = m.paths();
    s.tables.push(table("Path coefficients", "Path", columns(None), listed(&paths, |i| vec![p.whole.path(plan, order[i].0, order[i].1)])));
    s.charts.extend(drawn("Path coefficients", &paths));
    sections.push(s);
    for (title, of) in [("Outer loadings", (|e| &e.loadings) as fn(&Estimate) -> &Vec<Vec<f64>>), ("Outer weights", |e| &e.weights)] {
        let mut s = section(RESULTS, title, "The measurement of the constructs for everyone and in each segment. If it differs much, the constructs don't mean the same in all segments.");
        let places: Vec<(usize, usize)> = plan.items.iter().enumerate().flat_map(|(c, items)| (0..items.len()).map(move |i| (c, i))).collect();
        let rows: Vec<(String, Vec<f64>)> = m.arms().into_iter().zip(&places).map(|(name, (c, i))| (name, each(&|e| of(e)[*c][*i]))).collect();
        s.tables.push(table(title, "Indicator", columns(None), listed(&rows, |at| vec![of(&p.whole)[places[at].0][places[at].1]])));
        sections.push(s);
    }

    let mut used = plain(how);
    used.extend([
        ("Segments", segments.to_string()),
        ("Starts", grouped(settings.starts as usize)),
        ("People tried before it stops", settings.depth.map_or("All".into(), |d| grouped(d as usize))),
        ("Explains as much as possible of", settings.target.clone().unwrap_or_else(|| "All constructs".into())),
        ("Segments count", if settings.weighted { "By their size" } else { "All the same" }.into()),
        ("Seed", seed.to_string()),
    ]);
    sections.push(details(about, sample, used));
    let mut notes = Vec::new();
    let same = p.objectives.iter().filter(|o| (*o - p.objective).abs() < 1e-6).count();
    if p.objectives.len() > 1 && same < 2 {
        notes.push("Only one of the starts led to the best solution. There may be a better one: try more starts.".into());
    }
    notes.extend(missing(sample));
    notes.push("Add the segments to the data to find out who is in them, or to calculate the model for each.".into());
    let marks = Marks {
        constructs: vec![mark("R-square", &p.whole.r2)].into_iter().chain(p.estimates.iter().enumerate().map(|(i, e)| mark(&format!("R-square, {}", segment(i).to_lowercase()), &e.r2))).collect(),
        paths: [("Path coefficients".to_string(), &p.whole)]
            .into_iter()
            .chain(p.estimates.iter().enumerate().map(|(i, e)| (format!("Path coefficients, {}", segment(i).to_lowercase()), e)))
            .map(|(name, e)| Mark { name, values: m.on_paths(|f, t| e.path(plan, f, t)), beside: None })
            .collect(),
        ..Marks::default()
    };
    Report { segments: vec![Segmented::new(segments, sample.used(), &p.of)], ..finished(about, model, "PLS-POS", notes, marks, sections) }
}
