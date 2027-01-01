//! Factor analysis and reliability.

use mimamsa_data::{count, listed, short};
use mimamsa_stats::{CheckReliability, Extraction, Factors, FindFactors, Keep, Mat, RANDOM, Reliability, Rotation};

use crate::basics::{ends, half, titled_by};
use crate::parts::{About, DETAILS, LARGE, QUALITY, RESULTS, bars, findings, lacking, percent, row, section, settings, table};
use crate::{Cell, Chart, Column, Report, Row, Rule, Table, Trace};

/// How good the KMO measure is, in Kaiser's words, or nearly.
fn adequate(kmo: f64) -> &'static str {
    match kmo {
        k if !k.is_finite() => "",
        k if k < 0.5 => "Not usable",
        k if k < 0.6 => "Poor",
        k if k < 0.7 => "Mediocre",
        k if k < 0.8 => "Fair",
        k if k < 0.9 => "Good",
        _ => "Very good",
    }
}

pub fn factors_report(about: &About, how: &FindFactors, f: &Factors) -> Report {
    let names = &how.variables;
    let (p, k) = (names.len(), f.loadings.columns);
    let one = if how.extraction == Extraction::Components { "Component" } else { "Factor" };
    let many = if how.extraction == Extraction::Components { "components" } else { "factors" };
    let called = |c: usize| format!("{one} {}", c + 1);
    let heads = || (0..k).map(|c| Column::new(called(c))).collect::<Vec<_>>();
    let mut sections = Vec::new();

    // Each variable stands with the factor it belongs to, the strongest first.
    let of = |v: usize| (0..k).max_by(|a, b| f.loadings[(v, *a)].abs().total_cmp(&f.loadings[(v, *b)].abs()).then(b.cmp(a))).unwrap_or(0);
    let mut order: Vec<usize> = (0..p).collect();
    order.sort_by(|a, b| of(*a).cmp(&of(*b)).then(f.loadings[(*b, of(*b))].abs().total_cmp(&f.loadings[(*a, of(*a))].abs())));
    let matrix = |title: &str, m: &Mat, more: Option<(&str, &[f64])>| {
        let mut columns = heads();
        columns.extend(more.map(|(name, _)| Column::new(name)));
        let lines = order.iter().map(|v| row(&names[*v], m.row(*v).iter().copied().chain(more.map(|(_, all)| all[*v])))).collect();
        table(title, "Variable", columns, lines)
    };
    let related = if f.between.is_some() {
        " Factors may go together, so a loading says what a factor adds to a variable while the others stay the same (pattern matrix), and correlations with factors are in a table of their own."
    } else {
        ""
    };
    let mut s = section(
        RESULTS,
        "Loadings",
        &format!(
            "How strongly each variable shows each of the {many}. Variables are sorted by where they belong. Name the {many} by the variables that load high on them. Loadings from about 0.4 on count, and a variable that loads high on two belongs to neither.{related} The last column says how much of a variable all {many} explain together."
        ),
    );
    s.tables.push(matrix(if f.between.is_some() { "Loadings (pattern matrix)" } else { "Loadings" }, &f.loadings, Some(("Communality", &f.shared))));
    for c in 0..k.min(12) {
        s.charts.push(bars(&format!("Loadings on {}", called(c).to_lowercase()), order.iter().map(|v| (names[*v].clone(), f.loadings[(*v, c)])), None));
    }
    s.tables.extend(f.structure.as_ref().map(|m| matrix("Correlations of variables with factors (structure matrix)", m, None)));
    sections.push(s);

    if let Some(between) = &f.between {
        let mut s = section(
            RESULTS,
            &format!("Correlations of {many}"),
            &format!("How the {many} go together. If all of them are near 0, a varimax rotation gives the same with simpler results. Above about 0.8, two may be one."),
        );
        let all: Vec<String> = (0..k).map(called).collect();
        s.tables.push(Table { of: one.into(), ..half(&format!("Correlations of {many}"), &all, between) });
        sections.push(s);
    }

    let mut s = section(
        RESULTS,
        "Explained variance",
        &format!(
            "How many variables each of the {many} is worth, and how much of all variance it explains.{}",
            if f.between.is_some() { " They go together, so what each one explains is told only roughly." } else { "" }
        ),
    );
    let mut sum = 0.0;
    let lines = (0..k).map(|c| {
        sum += f.explained[c];
        row(called(c), [f.first[c], f.explained[c], 100.0 * f.explained[c] / p as f64, 100.0 * sum / p as f64])
    });
    let columns = vec![Column::new("Worth before rotation"), Column::new("Worth after rotation"), Column::new("Percent of variance"), Column::new("Percent so far")];
    s.tables.push(table("Explained variance", one, columns, lines.collect()));
    sections.push(s);

    let mut s = section(
        QUALITY,
        &format!("Number of {many}"),
        &format!(
            "How many {many} there are in the data. The eigenvalue of a component says how many variables it is worth. Random data with as many rows and variables have some above 1, too, so only those above the line of random data count (parallel analysis). {} {} used here.",
            count(k, &one.to_lowercase(), many),
            if k == 1 { "is" } else { "are" }
        ),
    );
    let more = f.values.iter().zip(&f.random).take_while(|(v, r)| v > r).count();
    let whole: f64 = f.values.iter().sum();
    let mut sum = 0.0;
    let lines = f.values.iter().zip(&f.random).enumerate().map(|(i, (v, r))| {
        sum += v;
        Row {
            name: (i + 1).to_string(),
            cells: vec![Cell::number(*v), Cell::number(*r), Cell::text(if i < more { "Yes" } else { "No" }), Cell::number(100.0 * v / whole), Cell::number(100.0 * sum / whole)],
        }
    });
    let columns = vec![Column::new("Eigenvalue"), Column::new("In random data (95%)"), Column::new("More than chance"), Column::new("Percent of variance"), Column::new("Percent so far")];
    s.tables.push(table("Eigenvalues", "Component", columns, lines.collect()));
    let trace = |all: &[f64]| all.iter().enumerate().map(|(i, v)| [(i + 1) as f64, *v]).collect::<Vec<_>>();
    s.charts.push(Chart::Plot {
        title: "Scree plot".into(),
        across: "Component".into(),
        up: "Eigenvalue".into(),
        dots: Vec::new(),
        lines: vec![Trace::new("Your data", trace(&f.values)), Trace::dashed("Random data", trace(&f.random))],
    });
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Suitable data",
        "Whether the variables have enough in common for a factor analysis. The measure of Kaiser, Meyer and Olkin (KMO) should be 0.6 or more, better 0.8. Leave out variables whose own value is below 0.5. Bartlett's p value should be small. Otherwise, the variables have nothing to do with each other.",
    );
    s.tables.push(table(
        "All variables",
        "Measure",
        vec![Column::new("Value"), Column::new("In words")],
        vec![Row { name: "KMO".into(), cells: vec![Cell::number(f.kmo), Cell::text(adequate(f.kmo))] }],
    ));
    let b = &f.bartlett;
    s.tables.push(table(
        "Bartlett's test",
        "Test",
        vec![Column::new("Chi²"), Column::whole("Degrees of freedom"), Column::with("P value", Rule::P(0.05))],
        vec![row("Bartlett", [b.value, b.freedom[0], b.p])],
    ));
    let lines = names.iter().zip(&f.adequacy).map(|(n, a)| Row { name: n.clone(), cells: vec![Cell::number(*a), Cell::text(adequate(*a))] }).collect();
    s.tables.push(table("Each variable", "Variable", vec![Column::new("KMO"), Column::new("In words")], lines));
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Fit",
        &format!(
            "How well the {many} explain the correlations of the variables. The mean residual (RMSR) should be 0.05 or less.{}",
            if f.fit.is_some() {
                " RMSEA should be 0.06 or less, and TLI 0.95 or more. A small p value says that more factors are needed, in large samples also for differences that don't matter."
            } else {
                ""
            }
        ),
    );
    let mut lines = vec![row("RMSR", [f.residual])];
    if let Some(fit) = &f.fit {
        lines.extend([
            row("Chi²", [fit.chi2.value]),
            row("Degrees of freedom", [fit.chi2.freedom[0]]),
            row("P value", [fit.chi2.p]),
            row("RMSEA", [fit.rmsea]),
            row("TLI", [fit.tli]),
            row("BIC", [fit.bic]),
        ]);
    }
    s.tables.push(table("Fit", "Measure", vec![Column::new("Value")], lines));
    sections.push(s);

    let mut s = section(
        DETAILS,
        "Score weights",
        &format!("The score of a row on each of the {many} is the sum of its standardized answers times these weights (regression method). \"Add scores to the data\" saves them as new variables."),
    );
    s.tables.push(table("Score weights", "Variable", heads(), names.iter().enumerate().map(|(v, n)| row(n, f.weights.row(v).iter().copied())).collect()));
    sections.push(s);

    let mut s = section(DETAILS, "Variables", "The variables in the rows that were used.");
    s.tables.push(table("Mean and spread", "Variable", vec![Column::new("Mean"), Column::new("Standard deviation")], (0..p).map(|v| row(&names[v], [f.means[v], f.deviations[v]])).collect()));
    if p <= LARGE {
        s.tables.push(half("Correlations", names, &f.correlations));
    }
    sections.push(s);

    let mut all = vec![
        ("Variables", names.join(", ")),
        ("Method", how.extraction.name().to_string()),
        (if one == "Factor" { "Number of factors" } else { "Number of components" }, format!("{k} ({})", how.keep.name().to_lowercase())),
    ];
    all.push(("Rotation", if k > 1 { how.rotation.name() } else { Rotation::None.name() }.into()));
    if how.rotation != Rotation::None && k > 1 && how.rotation != Rotation::Promax {
        all.push(("Kaiser's normalization", "Yes".into()));
    }
    all.push(("Random data sets", RANDOM.to_string()));
    if how.extraction != Extraction::Components {
        all.push(("Rounds", mimamsa_data::grouped(f.rounds as usize)));
    }
    sections.push(settings(about, f.rows, all));

    let mut notes: Vec<String> = lacking(f.rows, f.left_out).into_iter().collect();
    if !f.over.is_empty() {
        let over: Vec<String> = f.over.iter().map(|v| names[*v].clone()).collect();
        notes.push(format!("The factors explain all of {} or more, which can't be (a Heywood case). Try fewer factors, or leave out variables.", listed(&over)));
    } else if !f.settled {
        notes.push("The search for factors didn't come to an end, so these results are only near the right ones. Try another number of factors.".into());
    }
    if how.keep != Keep::Parallel && k > more.max(1) {
        notes.push(format!("Parallel analysis finds only {}.", count(more, &one.to_lowercase(), many)));
    }
    if f.rows < 100 || f.rows < 5 * p {
        notes.push(format!("{} are few for {p} variables. The {many} may be different in another sample.", count(f.rows, "row", "rows")));
    }
    let title = format!("{} of {}", if one == "Factor" { "Factor analysis" } else { "Principal components" }, if p <= 3 { listed(names) } else { count(p, "variable", "variables") });
    findings(about, "Factor analysis", title, notes, sections)
}

pub fn reliability_report(about: &About, how: &CheckReliability, r: &Reliability) -> Report {
    let names = &how.variables;
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Reliability",
        "How far the variables measure the same thing, so that their sum or mean can be used as one scale. From 0.7 on it is acceptable, from 0.8 good, and above 0.95 the questions may be too much alike. Omega lets questions count differently and is the better measure if their loadings differ. It supposes that all of them show one thing. Alpha is exact only if all count the same.",
    );
    let value = || Column::with("Value", Rule::Reliability);
    let mut lines = vec![row("Cronbach's alpha", [r.alpha]), row("Standardized alpha", [r.standardized])];
    lines.extend(r.omega.map(|o| row("McDonald's omega", [o])));
    lines.extend([row("Guttman's lambda 2", [r.lambda]), row("Split half (Spearman–Brown)", [r.halves])]);
    s.tables.push(table("Reliability", "Measure", vec![value()], lines));
    let [low, high] = ends(how.level, false);
    s.tables.push(table(&format!("Interval of alpha, {}", percent(1.0 - how.level)), "Measure", vec![value(), low, high], vec![row("Cronbach's alpha", [r.alpha, r.interval[0], r.interval[1]])]));
    let line = vec![row("The scale", [names.len() as f64, r.between, r.sum[0], r.sum[1], r.sum[0] / names.len() as f64])];
    let columns = vec![
        Column::whole("Variables"),
        Column::new("Mean correlation of two variables"),
        Column::new("Mean of the sum"),
        Column::new("Standard deviation of the sum"),
        Column::new("Mean of the mean"),
    ];
    s.tables.push(table("The scale", "Scale", columns, line));
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Variables",
        "How well each variable fits the others. Its correlation with the sum of the others should be 0.3 or more. If alpha rises without a variable, think about leaving it out. If the correlation is below 0, the question may have been asked the other way round. Then reverse it first.",
    );
    let columns = vec![Column::new("Correlation with the others"), Column::new("Alpha without it"), Column::new("Explained by the others"), Column::new("Mean"), Column::new("Standard deviation")];
    s.tables.push(table("Variables", "Variable", columns, names.iter().zip(&r.items).map(|(n, i)| row(n, [i.rest, i.without, i.explained, i.mean, i.deviation])).collect()));
    s.charts.push(bars("Correlation with the others", names.iter().zip(&r.items).map(|(n, i)| (n.clone(), i.rest)), None));
    if names.len() > 2 {
        s.charts.push(bars("Alpha without it", names.iter().zip(&r.items).map(|(n, i)| (n.clone(), i.without)), None));
    }
    sections.push(s);

    if r.agreement.iter().any(Option::is_some) {
        let mut s = section(
            RESULTS,
            "Agreement of raters",
            "For variables that are ratings of the same things by several raters (intraclass correlations). From 0.5 on agreement is moderate, from 0.75 good and from 0.9 excellent. Take absolute agreement if the ratings themselves matter, and consistency if only their order does. \"Different raters\" is for when each row was rated by other people. Single ratings say how far you can rely on one rater, and mean ratings on the mean of all.",
        );
        let kinds = ["Different raters, ICC(1)", "Absolute agreement, ICC(2)", "Consistency, ICC(3)"];
        for (title, from) in [("Single ratings", 0), ("Mean ratings", 3)] {
            let [low, high] = ends(how.level, false);
            let columns = vec![Column::new("Correlation"), low, high, Column::new("F"), Column::with("P value", Rule::P(how.level))];
            let lines = kinds.iter().zip(&r.agreement[from..from + 3]).filter_map(|(n, a)| a.map(|a| row(*n, [a.value, a.interval[0], a.interval[1], a.test.value, a.test.p]))).collect();
            s.tables.push(table(title, "Kind", columns, lines));
        }
        sections.push(s);
    }
    sections.push(settings(about, r.rows, vec![("Variables", names.join(", ")), ("Significance level", short(how.level))]));

    let mut notes: Vec<String> = lacking(r.rows, r.left_out).into_iter().collect();
    let turned: Vec<String> = names.iter().zip(&r.items).filter(|(_, i)| i.rest < 0.0).map(|(n, _)| n.clone()).collect();
    if !turned.is_empty() {
        notes.push(format!(
            "{} {} against the others. If {} asked the other way round, reverse {} first.",
            listed(&turned),
            if turned.len() == 1 { "goes" } else { "go" },
            if turned.len() == 1 { "it was" } else { "they were" },
            if turned.len() == 1 { "it" } else { "them" }
        ));
    }
    findings(about, "Reliability", titled_by("Reliability", names, ""), notes, sections)
}
