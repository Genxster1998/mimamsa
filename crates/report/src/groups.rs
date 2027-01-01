//! How two groups of people differ: by putting them into groups at random
//! (permutation, with MICOM), and by bootstrapping each one (MGA).

use mimamsa_data::{grouped, short};
use mimamsa_model::Model;
use mimamsa_stats::{Between, Bootstrap, Compared, Estimate, Multigroup, Part, Permutation, Permuted, Plan, Pls, Sample, Tested};

use crate::parts::{About, QUALITY, RESULTS, algorithm, details, details_of, drawing, finished, mark, missing, percent, row, section, table};
use crate::pls::Made;
use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Rule, Section, Table};

/// Which results are compared, in the order of a report: their group and
/// section, what these are, and how its rows are named.
struct Compare {
    part: Part,
    group: &'static str,
    title: &'static str,
    of: &'static str,
    names: Vec<(usize, String)>,
}

/// Everything that can be compared, with the places of its numbers.
fn all(m: &Made, has: &dyn Fn(Part) -> bool) -> Vec<Compare> {
    let plan = m.plan;
    let every = |names: Vec<String>| names.into_iter().enumerate().collect::<Vec<_>>();
    let places = |only_indirect: bool| m.reached(only_indirect).into_iter().map(|(from, to)| (from * plan.constructs() + to, m.arrow(from, to))).collect::<Vec<_>>();
    let paths: Vec<String> = m.paths().iter().map(|(f, t)| m.arrow(*f, *t)).collect();
    let explained: Vec<String> = (0..plan.constructs()).filter(|c| plan.is_explained(*c)).map(|c| plan.names[c].clone()).collect();
    let pairs: Vec<String> = (0..plan.constructs()).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| format!("{} ↔ {}", plan.names[a], plan.names[b])).collect();
    let slopes: Vec<String> = (0..plan.moderated.len()).flat_map(|i| ["−1 SD", "the mean", "+1 SD"].map(|level| format!("{}, at {level}", m.slope(i)))).collect();
    let list = [
        (Part::Paths, RESULTS, "Path coefficients", "Path", every(paths.clone())),
        (Part::Specific, RESULTS, "Specific indirect effects", "Way", every((0..plan.chains.len()).map(|i| m.chain(i)).collect())),
        (Part::Indirect, RESULTS, "Total indirect effects", "From and to", places(true)),
        (Part::Total, RESULTS, "Total effects", "From and to", places(false)),
        (Part::Slopes, RESULTS, "Simple slopes", "Path", every(slopes)),
        (Part::Conditional, RESULTS, "Conditional indirect effects", "Way", every(m.conditional().into_iter().map(|(name, _)| name).collect())),
        (Part::Index, RESULTS, "Index of moderated mediation", "Way", every(m.indices())),
        (Part::Loadings, RESULTS, "Outer loadings", "Indicator", every(m.arms())),
        (Part::Weights, RESULTS, "Outer weights", "Indicator", every(m.arms())),
        (Part::R2, QUALITY, "R-square", "Construct", every(explained.clone())),
        (Part::R2Adjusted, QUALITY, "R-square adjusted", "Construct", every(explained)),
        (Part::F2, QUALITY, "f-square", "Path", every(paths)),
        (Part::Ave, QUALITY, "Average variance extracted (AVE)", "Construct", every(plan.names.clone())),
        (Part::Alpha, QUALITY, "Cronbach's alpha", "Construct", every(plan.names.clone())),
        (Part::RhoA, QUALITY, "Composite reliability (rho_a)", "Construct", every(plan.names.clone())),
        (Part::RhoC, QUALITY, "Composite reliability (rho_c)", "Construct", every(plan.names.clone())),
        (Part::Htmt, QUALITY, "Heterotrait-monotrait ratio (HTMT)", "Constructs", every(pairs.clone())),
        (Part::Congruence, QUALITY, "Congruence coefficient", "Constructs", every(pairs)),
    ];
    list.into_iter().filter(|(part, .., names)| has(*part) && !names.is_empty()).map(|(part, group, title, of, names)| Compare { part, group, title, of, names }).collect()
}

/// The results of both groups beside each other.
fn beside(title: &str, groups: &[String; 2], rows: impl Iterator<Item = (String, [f64; 2])>) -> Chart {
    Chart::Groups { title: title.into(), names: groups.to_vec(), bars: rows.filter(|(_, v)| v.iter().any(|v| v.is_finite())).map(|(name, v)| (name, v.to_vec())).collect() }
}

fn sizes(groups: &[String; 2], rows: [usize; 2]) -> Vec<(&'static str, String)> {
    vec![("First group", format!("{} ({} rows)", groups[0], grouped(rows[0]))), ("Second group", format!("{} ({} rows)", groups[1], grouped(rows[1])))]
}

/// Groups of very different sizes, or small ones, in words.
fn sized(groups: &[String; 2], rows: [usize; 2]) -> Option<String> {
    let (small, large) = if rows[0] <= rows[1] { (0, 1) } else { (1, 0) };
    (rows[large] > 2 * rows[small]).then(|| {
        format!("{} has more than twice as many rows as {}. Differences are then harder to find, and a random part of the larger group would make a fairer comparison.", groups[large], groups[small])
    })
}

/// The differences on the paths, and how sure they are.
fn marks(m: &Made, groups: &[String; 2], of: &dyn Fn(usize) -> Option<[f64; 4]>) -> Marks {
    let order = m.paths();
    let at = |f: usize, t: usize, which: usize| order.iter().position(|p| *p == (f, t)).and_then(of).map_or(f64::NAN, |v| v[which]);
    let on = |which: usize| m.on_paths(|f, t| at(f, t, which));
    Marks {
        constructs: Vec::new(),
        paths: vec![
            Mark { name: "Differences and p values".into(), values: on(2), beside: Some(on(3)) },
            Mark { name: format!("Path coefficients of {}", groups[0]), values: on(0), beside: None },
            Mark { name: format!("Path coefficients of {}", groups[1]), values: on(1), beside: None },
        ],
        ..Marks::default()
    }
}

/// What came out of putting people into the groups at random.
#[allow(clippy::too_many_arguments)]
pub fn permutation_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, groups: &[String; 2], settings: &Permutation, e: &Estimate, p: &Permuted) -> Report {
    let m = Made { plan, model, e };
    let level = settings.level;
    let ends = if settings.one_tailed { [level, 1.0 - level] } else { [level / 2.0, 1.0 - level / 2.0] }.map(percent);
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Measurement invariance (MICOM)",
        "Whether the constructs mean the same in both groups. Look at this first. Use the same indicators and settings for both groups (step 1, given here). In step 2, the original correlation must not be below the bound. Then path coefficients can be compared (partial invariance). If means and variances are also the same (steps 3a and 3b), both groups may be analyzed together (full invariance).",
    );
    let same = |c: &Compared| c.difference >= c.bounds[0] && c.difference <= c.bounds[1];
    let yes = |is: bool| Cell::text(if is { "Yes" } else { "No" });
    let rows = plan.names.iter().zip(&p.invariance).map(|(name, i)| {
        let (two, mean, variance) = (i.correlation >= i.low, same(&i.mean), same(&i.variance));
        let all = if !two {
            "None"
        } else if mean && variance {
            "Full"
        } else {
            "Partial"
        };
        Row { name: name.clone(), cells: vec![yes(two), yes(mean), yes(variance), Cell::text(all)] }
    });
    s.tables.push(table(
        "Measurement invariance",
        "Construct",
        ["Same composition (step 2)", "Equal means (step 3a)", "Equal variances (step 3b)", "Measurement invariance"].map(Column::new).to_vec(),
        rows.collect(),
    ));
    let rows = plan.names.iter().zip(&p.invariance).map(|(name, i)| row(name, [i.correlation, i.correlation_mean, i.low, i.correlation_p]));
    let columns = vec![Column::new("Original correlation"), Column::new("Mean of permutations"), Column::new(percent(level)), Column::new("P values")];
    s.tables.push(table("Step 2: same composition", "Construct", columns, rows.collect()));
    let step = |title: &str, of: &dyn Fn(usize) -> Compared| {
        let columns = ["Original difference", "Mean of permutations", &ends[0], &ends[1], "P values"].map(Column::new).to_vec();
        table(title, "Construct", columns, plan.names.iter().enumerate().map(|(c, name)| (name, of(c))).map(|(name, c)| row(name, [c.difference, c.mean, c.bounds[0], c.bounds[1], c.p])).collect())
    };
    s.tables.push(step("Step 3a: equal means", &|c| p.invariance[c].mean));
    s.tables.push(step("Step 3b: equal variances", &|c| p.invariance[c].variance));
    let partial = p.invariance.iter().filter(|i| i.correlation < i.low).count();
    sections.push(s);

    for c in all(&m, &|part| p.part(part).is_some()) {
        let found = p.part(c.part).unwrap_or_default();
        let rows: Vec<(&String, &Compared)> = c.names.iter().filter_map(|(at, name)| Some((name, found.get(*at)?))).filter(|(_, v)| v.a.is_finite() || v.b.is_finite()).collect();
        if rows.is_empty() {
            continue;
        }
        let mut s = section(
            c.group,
            c.title,
            "Whether the two groups differ by more than random groups do. The difference counts if its p value is at most the significance level. It then lies outside of the bounds.",
        );
        let mut columns = groups.iter().map(|g| Column::new(format!("Original ({g})"))).collect::<Vec<_>>();
        columns.extend(["Original difference", "Mean of permutations", &ends[0], &ends[1]].map(Column::new));
        columns.push(Column::with("P values", Rule::P(level)));
        s.tables.push(table(c.title, c.of, columns, rows.iter().map(|(name, v)| row(*name, [v.a, v.b, v.difference, v.mean, v.bounds[0], v.bounds[1], v.p])).collect()));
        s.charts.push(beside(c.title, groups, rows.iter().map(|(name, v)| ((*name).clone(), [v.a, v.b]))));
        sections.push(s);
    }

    let mut settings_used = sizes(groups, p.rows);
    settings_used.extend(algorithm(how));
    settings_used.extend([
        ("Permutations", grouped(p.samples as usize)),
        ("Seed", p.seed.to_string()),
        ("Test", if settings.one_tailed { "One-tailed" } else { "Two-tailed" }.into()),
        ("Significance level", short(level)),
    ]);
    sections.push(details(about, sample, settings_used));
    let mut notes = Vec::new();
    if partial > 0 {
        notes.push("Some constructs are not composed in the same way in both groups (step 2 of MICOM), so paths that start or end at them can't be compared with certainty.".into());
    }
    notes.extend(sized(groups, p.rows));
    if p.failed > 0 {
        notes.push(format!("The model couldn't be estimated in {} of {} permutations. They were left out.", grouped(p.failed as usize), grouped(p.samples as usize)));
    }
    if p.samples < 5000 {
        notes.push("With so few permutations, results change a little from one seed to another. Use 5,000 for what you publish.".into());
    }
    if let Some(gaps) = missing(sample) {
        notes.push(if sample.left_out == 0 { format!("{gaps} That is the mean of both groups together.") } else { gaps });
    }
    let paths = p.part(Part::Paths).unwrap_or_default();
    let marks = marks(&m, groups, &|at| paths.get(at).map(|c| [c.a, c.b, c.difference, c.p]));
    finished(about, model, "Permutation test", notes, marks, sections)
}

/// What a group's own bootstrap says, as SmartPLS lists it.
fn alone(group: &str, c: &Compare, found: &[Tested], settings: &Bootstrap) -> Table {
    let level = settings.level;
    let ends = if settings.one_tailed { [level, 1.0 - level] } else { [level / 2.0, 1.0 - level / 2.0] }.map(percent);
    let mut columns = ["Original", "Mean", "Standard deviation", "T statistics"].map(Column::new).to_vec();
    columns.push(Column::with("P values", Rule::P(level)));
    columns.extend(ends.map(Column::new));
    let rows = c.names.iter().filter_map(|(at, name)| Some((name, found.get(*at)?))).filter(|(_, t)| t.original.is_finite());
    table(&format!("Bootstrapping of {group}"), c.of, columns, rows.map(|(name, t)| row(name, [t.original, t.mean, t.deviation, t.t, t.p, t.interval[0], t.interval[1]])).collect())
}

/// What bootstrapping both groups says about their differences.
#[allow(clippy::too_many_arguments)]
pub fn multigroup_report(about: &About, model: &Model, plan: &Plan, samples: [&Sample; 2], how: &Pls, groups: &[String; 2], settings: &Bootstrap, g: &Multigroup) -> Report {
    let m = Made { plan, model, e: &g.estimates[0] };
    let level = settings.level;
    let mut sections: Vec<Section> = Vec::new();
    for c in all(&m, &|part| g.part(part).is_some()) {
        let found = g.part(c.part).unwrap_or_default();
        let rows: Vec<(&String, &Between)> = c.names.iter().filter_map(|(at, name)| Some((name, found.get(*at)?))).filter(|(_, v)| v.difference.is_finite()).collect();
        if rows.is_empty() {
            continue;
        }
        let mut s = section(
            c.group,
            c.title,
            "Whether the results differ between the groups by more than chance. The PLS-MGA test compares all bootstrap samples of one group with those of the other, and needs no particular distribution. The one-tailed value is how likely the first group's result isn't the larger one: near 0 it is larger, and near 1 it is smaller. The parametric tests are there to compare with; Welch and Satterthwaite's allows for different spread.",
        );
        let mut columns = groups.iter().map(|g| Column::new(format!("Original ({g})"))).collect::<Vec<_>>();
        columns.push(Column::new("Difference"));
        columns.push(Column::new("One-tailed p value"));
        columns.push(Column::with("Two-tailed p value", Rule::P(level)));
        s.tables.push(table("Bootstrap MGA", c.of, columns, rows.iter().map(|(name, v)| row(*name, [v.a, v.b, v.difference, v.larger, v.p])).collect()));
        for (title, of) in [("Parametric test", (|v| v.parametric) as fn(&Between) -> mimamsa_stats::T), ("Welch-Satterthwaite test", |v| v.welch)] {
            let columns = vec![Column::new("Difference"), Column::new("T statistics"), Column::new("Degrees of freedom"), Column::with("P values", Rule::P(level))];
            let each = rows.iter().map(|(name, v)| (name, v.difference, of(v))).map(|(name, d, t)| row(*name, [d, t.t, t.freedom, t.p]));
            s.tables.push(table(title, c.of, columns, each.collect()));
        }
        for (group, b) in groups.iter().zip(&g.groups) {
            s.tables.push(alone(group, &c, b.part(c.part).unwrap_or_default(), settings));
        }
        s.charts.push(beside(c.title, groups, rows.iter().map(|(name, v)| ((*name).clone(), [v.a, v.b]))));
        sections.push(s);
    }
    let (drawn, mut notes) = drawing(settings, &g.groups[0]);
    let mut settings_used = sizes(groups, g.rows);
    settings_used.extend(algorithm(how));
    settings_used.extend(drawn);
    sections.push(details_of(about, samples[0], g.rows.iter().sum(), settings_used));
    notes.insert(0, "Look at the permutation test first: it says whether the constructs mean the same in both groups (MICOM), without which paths can't be compared.".into());
    notes.extend(sized(groups, g.rows));
    for (group, sample) in groups.iter().zip(samples) {
        notes.extend(missing(sample).map(|text| format!("{group}: {text}")));
    }
    let paths = g.part(Part::Paths).unwrap_or_default();
    let mut marks = marks(&m, groups, &|at| paths.get(at).map(|b| [b.a, b.b, b.difference, b.p]));
    marks.constructs = groups.iter().zip(&g.estimates).map(|(group, e)| mark(&format!("R-square of {group}"), &e.r2)).collect();
    finished(about, model, "Multigroup analysis", notes, marks, sections)
}
