//! Analyses of variance, of groups and of repeated measures.

use mimamsa_data::{listed, short};
use mimamsa_stats::{Adjust, AnalyzeVariance, CompareMeasures, Distance, Distances, Margins, Measures, Moved, Order, PostHoc, Share, Variances};

use crate::basics::{against_normal, boxed, ends, histogram, pair};
use crate::chart::LINES;
use crate::parts::{About, QUALITY, RESULTS, findings, lacking, row, section, settings, table};
use crate::{Chart, Column, Report, Row, Rule, Section, Table, Trace, number};

fn compared(level: f64) -> Vec<Column> {
    let mut all = vec![Column::new("Mean difference"), Column::new("Standard error"), Column::new("T value"), Column::new("Degrees of freedom"), Column::with("Adjusted p value", Rule::P(level))];
    all.extend(ends(level, false));
    all
}

fn distance(names: &[String], d: &Distance) -> Row {
    row(format!("{} − {}", names[d.pair[0]], names[d.pair[1]]), [d.difference, d.error, d.t, d.freedom, d.p, d.interval[0], d.interval[1]])
}

fn intervals(title: String, names: &[String], all: &[Distance]) -> Chart {
    let points = all.iter().map(|d| (format!("{} − {}", names[d.pair[0]], names[d.pair[1]]), d.difference, d.interval)).collect();
    Chart::Intervals { title, across: "Mean difference".into(), points, limit: Some(0.0) }
}

/// Mean ranks, and their comparisons two by two.
fn by_rank(names: &[String], order: &Order, of: &str, level: f64) -> [Table; 2] {
    let line = |p: &mimamsa_stats::Apart| row(format!("{} − {}", names[p.pair[0]], names[p.pair[1]]), [p.difference, p.z, p.p, p.adjusted]);
    let columns = vec![Column::new("Difference of mean ranks"), Column::new("Z value"), Column::new("P value"), Column::with("Adjusted p value", Rule::P(level))];
    [
        table("Mean ranks", of, vec![Column::new("Mean rank")], names.iter().zip(&order.means).map(|(n, m)| row(n, [*m])).collect()),
        table("Comparisons of ranks (Dunn)", of, columns, order.pairs.iter().map(line).collect()),
    ]
}

/// Means of groups as lines: across one factor, with a line for each level of another.
fn profile(how: &AnalyzeVariance, v: &Variances, m: &Margins) -> Option<Chart> {
    let y = &how.dependent;
    let chart = |across: usize, lines| Chart::Profile {
        title: format!("Means of {y} by {}", m.factors.iter().map(|f| how.factors[*f].as_str()).collect::<Vec<_>>().join(" and ")),
        across: how.factors[across].clone(),
        up: format!("Mean of {y}"),
        names: v.levels[across].clone(),
        lines,
    };
    match m.factors[..] {
        [one] => Some(chart(one, vec![Trace::new("", m.means.iter().map(|a| [a.at[0] as f64, a.mean]).collect())])),
        [a, b] => {
            // The factor with fewer levels gives the lines.
            let (across, own) = if v.levels[b].len() <= v.levels[a].len() { (0, 1) } else { (1, 0) };
            let levels = &v.levels[m.factors[own]];
            if levels.len() > LINES {
                return None;
            }
            let line = |l: usize| Trace::new(format!("{}: {}", how.factors[m.factors[own]], levels[l]), m.means.iter().filter(|a| a.at[own] == l).map(|a| [a.at[across] as f64, a.mean]).collect());
            Some(chart(m.factors[across], (0..levels.len()).map(line).collect()))
        }
        _ => None,
    }
}

pub fn variance_report(about: &About, how: &AnalyzeVariance, v: &Variances) -> Report {
    let y = &how.dependent;
    let p = || Column::with("P value", Rule::P(how.level));
    let mut sections = Vec::new();

    let covariates = if how.covariates.is_empty() { String::new() } else { format!(" {} {} held constant.", listed(&how.covariates), if how.covariates.len() == 1 { "is" } else { "are" }) };
    let interactions = if how.factors.len() > 1 && how.interactions {
        " An effect with × says whether that of one factor depends on the other. If it is significant, look at the means of both together rather than at each factor alone."
    } else {
        ""
    };
    let mut s = section(
        RESULTS,
        "Analysis of variance",
        &format!(
            "Whether the means of {y} differ between groups by more than chance would explain. Partial eta² says how much of what the other effects leave this one explains: about 0.01 is small, 0.06 medium and 0.14 large. Omega² doesn't grow by chance alone.{covariates}{interactions}"
        ),
    );
    let columns = vec![
        Column::new("Sum of squares"),
        Column::whole("Degrees of freedom"),
        Column::new("Mean square"),
        Column::new("F"),
        p(),
        Column::new("Partial eta²"),
        Column::new("Eta²"),
        Column::new("Omega²"),
    ];
    let mut lines: Vec<Row> = v.effects.iter().map(|e| row(&e.name, [e.squares, e.test.freedom[0], e.squares / e.test.freedom[0], e.test.value, e.test.p, e.partial_eta, e.eta, e.omega])).collect();
    lines.push(row("Residuals", [v.left[0], v.left[1], v.left[0] / v.left[1]]));
    lines.push(row("Total", [v.total[0], v.total[1]]));
    lines.iter_mut().for_each(|l| l.cells.resize(columns.len(), None));
    s.tables.push(table(&format!("Effects on {y}"), "Effect", columns, lines));
    s.tables.push(table("Explained variance", "Result", vec![Column::new("Value")], vec![row("R-square", [v.r2]), row("R-square adjusted", [v.r2_adjusted])]));
    sections.push(s);

    let held = if how.covariates.is_empty() {
        String::new()
    } else {
        format!(" Covariates are at their means: {}.", listed(&how.covariates.iter().zip(&v.held).map(|(n, m)| format!("{n} {}", number(*m, 2))).collect::<Vec<_>>()))
    };
    let mut s = section(
        RESULTS,
        "Means",
        &format!(
            "The mean of {y} in each group, as it would be if the groups of other factors were equally large (estimated marginal means).{held} Two intervals that overlap don't say that there is no difference. Look at the comparisons for that."
        ),
    );
    for m in &v.margins {
        let name = m.factors.iter().map(|f| how.factors[*f].as_str()).collect::<Vec<_>>().join(" × ");
        let called = |at: &[usize]| m.factors.iter().zip(at).map(|(f, l)| v.levels[*f][*l].as_str()).collect::<Vec<_>>().join(", ");
        let [low, high] = ends(how.level, false);
        s.tables.push(table(
            &format!("Means by {name}"),
            &name,
            vec![Column::new("Mean"), Column::new("Standard error"), low, high],
            m.means.iter().map(|a| row(called(&a.at), [a.mean, a.error, a.interval[0], a.interval[1]])).collect(),
        ));
        if m.factors.len() == 1 {
            s.charts.push(Chart::Intervals {
                title: format!("Means of {y} by {name}, with intervals"),
                across: format!("Mean of {y}"),
                points: m.means.iter().map(|a| (called(&a.at), a.mean, a.interval)).collect(),
                limit: None,
            });
        } else {
            s.charts.extend(profile(how, v, m));
        }
    }
    sections.push(s);

    let adjusted = match how.post_hoc {
        PostHoc::Unadjusted => "The p values aren't adjusted for the number of comparisons. With more than three groups, some are small by chance alone.".to_string(),
        PostHoc::Holm => "The p values make up for the number of comparisons (Holm). The intervals are those of Bonferroni, which are a bit wider.".into(),
        other => format!("The p values and the intervals make up for the number of comparisons ({}).", other.name()),
    };
    let titled = |d: &Distances| match d.within {
        None => how.factors[d.factor].clone(),
        Some([other, at]) => format!("{} where {} is {}", how.factors[d.factor], how.factors[other], v.levels[other][at]),
    };
    let add = |s: &mut Section, d: &Distances| {
        let names = &v.levels[d.factor];
        s.tables.push(table(&titled(d), "Groups", compared(how.level), d.all.iter().map(|one| distance(names, one)).collect()));
        if d.all.len() <= 30 {
            s.charts.push(intervals(titled(d), names, &d.all));
        }
    };
    let mut s = section(RESULTS, "Comparisons", &format!("Which groups differ from which. {adjusted}"));
    v.distances.iter().filter(|d| d.within.is_none()).for_each(|d| add(&mut s, d));
    sections.push(s);
    if v.distances.iter().any(|d| d.within.is_some()) {
        let mut s = section(RESULTS, "Comparisons within groups", &format!("The same within each group of the other factor. Look here if the interaction is significant. {adjusted}"));
        v.distances.iter().filter(|d| d.within.is_some()).for_each(|d| add(&mut s, d));
        sections.push(s);
    }

    if let Some(order) = &v.ranks {
        let mut s = section(
            RESULTS,
            "Kruskal–Wallis test",
            "The same question with ranks: does a group tend to have higher answers than others? It doesn't suppose normally distributed answers. Epsilon² goes from 0 to 1. The comparisons are Dunn's, and their p values are adjusted by Holm's method.",
        );
        let t = &order.test;
        s.tables.push(table(
            "Test",
            "Test",
            vec![Column::new("H"), Column::whole("Degrees of freedom"), p(), Column::new("Epsilon²")],
            vec![row("Kruskal–Wallis", [t.value, t.freedom[0], t.p, order.effect])],
        ));
        s.tables.extend(by_rank(&v.levels[0], order, &how.factors[0], how.level));
        sections.push(s);
    }

    let mut s = section(
        QUALITY,
        "Equal spread",
        "An analysis of variance supposes that answers spread alike in all groups. If Levene's p value is small, they don't. With groups of about the same size that matters little. Otherwise, with one factor, go by Welch's test and compare the groups with Games and Howell's.",
    );
    if let Some([mean, median]) = &v.levene {
        let columns = vec![Column::new("F"), Column::whole("First degrees of freedom"), Column::whole("Second degrees of freedom"), Column::with("P value", Rule::Holds(how.level))];
        let lines = [("By distances from the means", mean), ("By distances from the medians", median)].map(|(n, t)| row(n, [t.value, t.freedom[0], t.freedom[1], t.p]));
        s.tables.push(table("Levene's test", "Test", columns, lines.to_vec()));
    }
    if let Some(tests) = &v.welch {
        let columns = vec![Column::new("F"), Column::whole("First degrees of freedom"), Column::new("Second degrees of freedom"), p()];
        let lines = ["Welch", "Brown–Forsythe"].iter().zip(tests).map(|(n, t)| row(*n, [t.value, t.freedom[0], t.freedom[1], t.p])).collect();
        s.tables.push(table("Tests that don't need equal spread", "Test", columns, lines));
    }
    sections.push(s);
    if let Some(t) = &v.slopes {
        let mut s = section(
            QUALITY,
            "Equal slopes",
            "An analysis with covariates supposes that these have the same effect in all groups. If the p value is small, they don't, and the means of groups can't be compared at one value of the covariates alone.",
        );
        let columns = vec![Column::new("F"), Column::whole("First degrees of freedom"), Column::whole("Second degrees of freedom"), Column::with("P value", Rule::Holds(how.level))];
        s.tables.push(table("Whether covariates act alike in all groups", "Test", columns, vec![row("Factors × covariates", [t.value, t.freedom[0], t.freedom[1], t.p])]));
        sections.push(s);
    }
    let r = &v.residuals;
    let mut s = section(
        QUALITY,
        "Residuals",
        "What the groups leave unexplained. It should be normally distributed, which matters less the more rows there are. Dots on the line are. Small p values speak against it, in large samples also for differences that don't matter.",
    );
    let columns = vec![Column::new("Value"), Column::with("P value", Rule::Holds(how.level))];
    s.tables.push(table("Tests of a normal distribution", "Test", columns, vec![row("Shapiro–Wilk W", pair(r.shapiro)), row("Kolmogorov–Smirnov D (Lilliefors)", pair(r.lilliefors))]));
    s.charts.push(histogram("Residuals".into(), "Residual", &v.look, Some([r.mean, r.deviation])));
    s.charts.push(against_normal("Residuals against a normal distribution".into(), "Residual", &v.look, r.mean, r.deviation));
    sections.push(s);

    let mut s = section("Details", "Groups", &format!("The answers to {y} in each group, as they are."));
    let of = how.factors.join(", ");
    let name = |at: &[usize]| at.iter().enumerate().map(|(f, l)| v.levels[f][*l].as_str()).collect::<Vec<_>>().join(", ");
    let columns = vec![Column::whole("Rows"), Column::new("Mean"), Column::new("Standard deviation"), Column::new("Median"), Column::new("Lowest"), Column::new("Highest")];
    let lines = v.cells.iter().map(|c| row(name(&c.at), [c.spreading.rows as f64, c.spreading.mean, c.spreading.deviation, c.spreading.five[2], c.spreading.five[0], c.spreading.five[4]])).collect();
    s.tables.push(table("Groups", &of, columns, lines));
    if v.cells.len() <= 60 {
        s.charts.push(Chart::Boxes {
            title: format!("{y} by {}", listed(&how.factors)),
            across: y.clone(),
            boxes: v.cells.iter().map(|c| boxed(name(&c.at), c.spreading.five, c.spreading.mean, &c.shape)).collect(),
        });
    }
    sections.push(s);

    let mut all = vec![("Dependent variable", y.clone()), ("Factors", how.factors.join(", "))];
    if !how.covariates.is_empty() {
        all.push(("Covariates", how.covariates.join(", ")));
    }
    if how.factors.len() > 1 {
        all.push(("Interactions", if how.interactions { "Included" } else { "Left out" }.into()));
    }
    all.extend([("Sums of squares", how.squares.name().into()), ("Comparisons", how.post_hoc.name().into()), ("Significance level", short(how.level))]);
    sections.push(settings(about, v.rows, all));
    let title = format!("{} of {y} by {}", if how.covariates.is_empty() { "ANOVA" } else { "ANCOVA" }, listed(&how.factors));
    findings(about, "Analysis of variance", title, lacking(v.rows, v.left_out).into_iter().collect(), sections)
}

pub fn measures_report(about: &About, how: &CompareMeasures, m: &Measures) -> Report {
    let names = &how.variables;
    let groups = !m.groups.is_empty();
    let p = |name: &str| Column::with(name, Rule::P(how.level));
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Tests",
        &format!(
            "Whether the means of the measures differ by more than chance would explain.{} With three measures or more, the plain p value supposes sphericity: that the differences of any two measures spread alike. Go by the p value of Greenhouse and Geisser if Mauchly's test speaks against it, or always, to be safe. Generalized eta² can be compared with that of studies in which each person was asked once.",
            if groups { format!(" The line with × says whether they differ in another way from group to group of {}.", how.by) } else { String::new() }
        ),
    );
    let corrected = names.len() > 2;
    let mut columns = vec![Column::new("Sum of squares"), Column::whole("Degrees of freedom"), Column::whole("Of the residuals"), Column::new("F"), p("P value")];
    if corrected {
        columns.extend([p("P value (Greenhouse–Geisser)"), p("P value (Huynh–Feldt)")]);
    }
    columns.extend([Column::new("Partial eta²"), Column::new("Generalized eta²")]);
    let line = |name: String, s: &Share, moved: Option<&Moved>| {
        let mut all = vec![s.squares, s.test.freedom[0], s.test.freedom[1], s.test.value, s.test.p];
        if corrected {
            all.extend(moved.map_or([f64::NAN; 2], |m| [m.corrected[0], m.corrected[1]]));
        }
        all.extend([s.partial_eta, s.general_eta]);
        row(name, all)
    };
    let mut lines = vec![line("Measures".into(), &m.within.share, Some(&m.within))];
    lines.extend(m.both.iter().map(|b| line(format!("Measures × {}", how.by), &b.share, Some(b))));
    lines.extend(m.between.iter().map(|b| line(how.by.clone(), b, None)));
    s.tables.push(table("Effects", "Effect", columns, lines));
    let many: Vec<Row> = [("Measures".to_string(), Some(&m.within)), (format!("Measures × {}", how.by), m.both.as_ref())]
        .into_iter()
        .filter_map(|(name, moved)| moved.and_then(|m| m.pillai).map(|t| row(name, [t.value, t.freedom[0], t.freedom[1], t.p])))
        .collect();
    if corrected && !many.is_empty() {
        s.tables.push(table(
            "Without supposing sphericity (Pillai's trace)",
            "Effect",
            vec![Column::new("F"), Column::new("First degrees of freedom"), Column::new("Second degrees of freedom"), p("P value")],
            many,
        ));
    }
    sections.push(s);

    let mut s = section(RESULTS, "Means", &format!("The mean of each measure{}.", if groups { ", in all rows as if the groups were equally large, and in each group" } else { "" }));
    let columns = || {
        let [low, high] = ends(how.level, false);
        vec![Column::whole("Rows"), Column::new("Mean"), Column::new("Standard deviation"), Column::new("Standard error"), low, high]
    };
    let lines =
        |group: Option<usize>| m.means.iter().filter(|a| a.group == group).map(|a| row(&names[a.measure], [a.rows as f64, a.mean, a.deviation, a.error, a.interval[0], a.interval[1]])).collect();
    s.tables.push(table("All rows", "Measure", columns(), lines(None)));
    s.tables.extend(m.groups.iter().enumerate().map(|(g, name)| table(&format!("{}: {name}", how.by), "Measure", columns(), lines(Some(g)))));
    let trace = |group: Option<usize>, name: String| Trace::new(name, m.means.iter().filter(|a| a.group == group).map(|a| [a.measure as f64, a.mean]).collect());
    let drawn = if groups && m.groups.len() <= LINES { m.groups.iter().enumerate().map(|(g, name)| trace(Some(g), format!("{}: {name}", how.by))).collect() } else { vec![trace(None, String::new())] };
    s.charts.push(Chart::Profile { title: "Means of the measures".into(), across: "Measure".into(), up: "Mean".into(), names: names.clone(), lines: drawn });
    let whole = m.means.iter().filter(|a| a.group.is_none()).map(|a| (names[a.measure].clone(), a.mean, a.interval)).collect();
    s.charts.push(Chart::Intervals { title: "Means with their intervals".into(), across: "Mean".into(), points: whole, limit: None });
    sections.push(s);

    let adjusted = match how.adjust {
        Adjust::None => "The p values aren't adjusted for the number of comparisons.".to_string(),
        Adjust::Holm => "The p values make up for the number of comparisons (Holm). The intervals are those of Bonferroni, which are a bit wider.".into(),
        Adjust::Bonferroni => "The p values and the intervals make up for the number of comparisons (Bonferroni).".into(),
    };
    let mut s = section(RESULTS, "Comparisons", &format!("Which measures differ from which. {adjusted}"));
    s.tables.push(table("Comparisons of measures", "Measures", compared(how.level), m.pairs.iter().map(|d| distance(names, d)).collect()));
    if m.pairs.len() <= 30 {
        s.charts.push(intervals("Differences with their intervals".into(), names, &m.pairs));
    }
    sections.push(s);

    if let Some(order) = &m.ranks {
        let mut s = section(
            RESULTS,
            "Friedman test",
            &format!(
                "The same question with the order of the measures in each row, without supposing normally distributed answers{}. Kendall's W goes from 0 to 1: how far the rows agree on that order.",
                if groups { " and without regard to groups" } else { "" }
            ),
        );
        let t = &order.test;
        s.tables.push(table(
            "Test",
            "Test",
            vec![Column::new("Chi²"), Column::whole("Degrees of freedom"), p("P value"), Column::new("Kendall's W")],
            vec![row("Friedman", [t.value, t.freedom[0], t.p, order.effect])],
        ));
        s.tables.extend(by_rank(names, order, "Measure", how.level));
        sections.push(s);
    }

    if corrected {
        let mut s = section(
            QUALITY,
            "Sphericity",
            "Whether the differences of any two measures spread alike. If Mauchly's p value is small, they don't. Epsilon says how far: 1 is perfect. Degrees of freedom are multiplied by it for the corrected p values.",
        );
        if let Some(t) = &m.sphericity {
            s.tables.push(table(
                "Mauchly's test",
                "Test",
                vec![Column::new("W"), Column::whole("Degrees of freedom"), Column::with("P value", Rule::Holds(how.level))],
                vec![row("Mauchly", [t.value, t.freedom[0], t.p])],
            ));
        }
        let lines = ["Greenhouse–Geisser", "Huynh–Feldt", "Lowest possible"].iter().zip(m.epsilon).map(|(n, e)| row(*n, [e])).collect();
        s.tables.push(table("Epsilon", "Estimate", vec![Column::new("Epsilon")], lines));
        sections.push(s);
    }

    let mut all = vec![("Measures", names.join(", "))];
    if groups {
        all.push(("Groups", how.by.clone()));
    }
    all.extend([("Adjustment for many comparisons", how.adjust.name().into()), ("Significance level", short(how.level))]);
    sections.push(settings(about, m.rows, all));
    findings(about, "Repeated measures", crate::basics::titled_by("Repeated measures", names, &how.by), lacking(m.rows, m.left_out).into_iter().collect(), sections)
}
