//! Necessary condition analysis.

use mimamsa_stats::{Condition, Necessities, Necessity, Needed, Scope};

use crate::parts::{About, DETAILS, QUALITY, RESULTS, bars, findings, lacking, row, section, settings, table};
use crate::{Cell, Chart, Column, Report, Row, Rule, Trace};

const NAMES: [&str; 2] = ["CE-FDH", "CR-FDH"];

/// How large an effect is, by the limits that Dul proposed.
fn size(effect: f64) -> &'static str {
    match effect {
        e if !e.is_finite() => "",
        e if e < 0.1 => "Small",
        e if e < 0.3 => "Medium",
        e if e < 0.5 => "Large",
        _ => "Very large",
    }
}

pub fn necessity_report(about: &About, how: &Necessity, n: &Necessities) -> Report {
    let y = &how.dependent;
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Effect sizes",
        &format!(
            "How much each condition is needed for {y}. The effect size d is the empty part above the data: 0 if a high {y} is there with any amount of the condition, and 1 if it never is without the most. Take a condition as necessary if theory says so, d is 0.1 or more, and its p value is small. CE-FDH follows the data in steps, which suits answers on a scale with few points. CR-FDH is a straight line through its corners, for finer scales."
        ),
    );
    let tested = how.permutations > 0;
    for (at, name) in NAMES.iter().enumerate() {
        let mut columns = vec![Column::new("Effect size d")];
        if tested {
            columns.push(Column::with("P value", Rule::P(how.level)));
        }
        columns.extend([Column::new("Size"), Column::new("Accuracy in percent")]);
        let line = |c: &Condition| {
            let e = &c.ceilings[at];
            let mut cells = vec![Cell::number(e.effect)];
            if tested {
                cells.push(e.p.and_then(Cell::number));
            }
            cells.extend([Cell::text(size(e.effect)), Cell::number(e.accuracy)]);
            Row { name: c.name.clone(), cells }
        };
        s.tables.push(table(&format!("Effect sizes, {name}"), "Condition", columns, n.conditions.iter().map(line).collect()));
    }
    for (at, name) in NAMES.iter().enumerate() {
        s.charts.push(bars(&format!("Effect size d, {name}"), n.conditions.iter().map(|c| (c.name.clone(), c.ceilings[at].effect)), None));
    }
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Ceiling lines",
        &format!(
            "Each dot is one row or more. Above the lines there is none, or nearly none: that much {y} doesn't happen with so little of the condition. The larger the empty corner at the upper left, the more the condition is needed."
        ),
    );
    let straight = n.conditions.iter().map(|c| row(&c.name, c.ceilings[1].straight.unwrap_or([f64::NAN; 2]))).collect();
    s.tables.push(table("The straight lines (CR-FDH)", "Condition", vec![Column::new("Intercept"), Column::new("Slope")], straight));
    for c in &n.conditions {
        let few = if c.rows.len() < n.rows { format!(" ({} rows by chance)", mimamsa_data::grouped(c.rows.len())) } else { String::new() };
        let lines = c.ceilings.iter().zip(NAMES).filter(|(e, _)| !e.line.is_empty()).map(|(e, name)| Trace::new(name, e.line.clone())).collect();
        s.charts.push(Chart::Plot { title: format!("{} and {y}{few}", c.name), across: c.name.clone(), up: y.clone(), dots: c.rows.clone(), lines });
    }
    sections.push(s);

    let steps: Vec<String> = n.levels.iter().enumerate().map(|(i, _)| format!("{}%", mimamsa_data::short((i as f64 / how.steps as f64 * 1e3).round() / 10.0))).collect();
    let mut s = section(
        RESULTS,
        "Bottlenecks",
        &format!(
            "How much of each condition is needed to get {y} up to a level. The levels go from its lowest to its highest value. NN means that the condition isn't necessary for that level. Look along the row of the level you want: every condition in it has to be there, and more of another one doesn't make up for it."
        ),
    );
    for (at, name) in NAMES.iter().enumerate() {
        let needed = |need: &Needed| match need {
            Needed::Nothing => Cell::text("NN"),
            Needed::AtLeast(v) => Cell::text(crate::number(*v, 3)),
            Needed::Never => Cell::text("Not reached"),
        };
        let columns = || [Column::new(format!("Value of {y}"))].into_iter().chain(n.conditions.iter().map(|c| Column::new(&c.name))).collect::<Vec<_>>();
        let line =
            |i: usize, cells: &dyn Fn(&Condition) -> Option<Cell>| Row { name: steps[i].clone(), cells: std::iter::once(Cell::number(n.levels[i])).chain(n.conditions.iter().map(cells)).collect() };
        let lines = (0..steps.len()).map(|i| line(i, &|c| needed(&c.ceilings[at].needed[i]))).collect();
        s.tables.push(table(&format!("What is needed, {name}"), &format!("Level of {y}"), columns(), lines));
        let lines = (0..steps.len()).map(|i| line(i, &|c| Cell::number(100.0 * c.ceilings[at].short[i] as f64 / n.rows as f64))).collect();
        s.tables.push(table(&format!("Percent of rows that lack it, {name}"), &format!("Level of {y}"), columns(), lines));
    }
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Sensitivity",
        "Whether an effect hangs on a few extreme rows (NCA-ESSE). Each line leaves out the rows with the rarest mixes of little condition and much outcome, up to that share of all rows, and measures d again with CE-FDH. The benchmark is what that alone does to d if the condition and the outcome have nothing to do with each other. An effect that grows well beyond the benchmark was held down by few rows, and one that only keeps up with it says little.",
    );
    for c in &n.conditions {
        let columns = vec![Column::whole("Rows left out"), Column::new("Effect size d"), Column::new("Benchmark"), Column::new("Difference")];
        let lines = c.sensitivity.iter().map(|w| row(format!("{}%", mimamsa_data::short((w.part * 1e4).round() / 1e2)), [w.left_out as f64, w.effect, w.benchmark, w.effect - w.benchmark]));
        s.tables.push(table(&c.name, "Left out up to", columns, lines.collect()));
        let trace = |get: fn(&mimamsa_stats::Without) -> f64| c.sensitivity.iter().map(|w| [100.0 * w.part, get(w)]).collect::<Vec<_>>();
        s.charts.push(Chart::Plot {
            title: c.name.clone(),
            across: "Left out up to this percentage".into(),
            up: "Effect size d, CE-FDH".into(),
            dots: Vec::new(),
            lines: vec![Trace::new("With these rows left out", trace(|w| w.effect)), Trace::dashed("Benchmark", trace(|w| w.benchmark))],
        });
    }
    sections.push(s);

    let mut s = section(
        DETAILS,
        "Ceiling zones",
        "The scope is all the room between the lowest and highest values, and the ceiling zone the empty part of it: d is the one divided by the other. Inefficiency says in which part of their ranges the condition doesn't hold the outcome back, and in which part the outcome doesn't need the condition.",
    );
    for (at, name) in NAMES.iter().enumerate() {
        let columns = vec![
            Column::new("Ceiling zone"),
            Column::new("Scope"),
            Column::new("Effect size d"),
            Column::whole("Rows above the line"),
            Column::new("Condition inefficiency in percent"),
            Column::new("Outcome inefficiency in percent"),
        ];
        let line = |c: &Condition| {
            let (e, [[left, right], [low, high]]) = (&c.ceilings[at], c.room);
            row(&c.name, [e.zone, (right - left) * (high - low), e.effect, e.above as f64, 100.0 * e.idle[0], 100.0 * e.idle[1]])
        };
        s.tables.push(table(&format!("Ceiling zones, {name}"), "Condition", columns, n.conditions.iter().map(line).collect()));
    }
    sections.push(s);

    let mut all = vec![
        ("Outcome", y.clone()),
        ("Conditions", how.independent.join(", ")),
        ("Ceiling lines", NAMES.join(", ")),
        ("Scope", if how.scope == Scope::Possible { "Between the lowest and highest possible answers" } else { "Between the lowest and highest answers that were given" }.into()),
        ("Steps of the outcome", how.steps.to_string()),
        ("Permutations", mimamsa_data::grouped(how.permutations as usize)),
    ];
    if tested {
        all.extend([("Seed", n.seed.to_string()), ("Significance level", mimamsa_data::short(how.level))]);
    }
    let mut used = settings(about, n.rows, all);
    let ranges = std::iter::once((y, n.conditions[0].room[1])).chain(n.conditions.iter().map(|c| (&c.name, c.room[0])));
    used.tables.push(table("Ranges", "Variable", vec![Column::new("Lowest"), Column::new("Highest")], ranges.map(|(name, r)| row(name, r)).collect()));
    sections.push(used);

    let mut notes = Vec::new();
    notes.extend(lacking(n.rows, n.left_out));
    if tested && how.permutations < 5000 {
        notes.push("With so few permutations, p values change a little from one seed to another. Use 10,000 for what you publish.".into());
    }
    if n.conditions.iter().any(|c| c.ceilings[1].accuracy < 95.0) {
        notes.push("For some conditions, more than 5% of the rows are above the straight line (CR-FDH). Use CE-FDH for these.".into());
    }
    findings(about, "Necessary condition analysis", format!("Necessary conditions for {y}"), notes, sections)
}
