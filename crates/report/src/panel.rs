//! Regressions of panel data.

use mimamsa_data::{count, listed, short};
use mimamsa_stats::{Checked, Panel, PanelFit, PanelModel, RegressPanel};

use crate::basics::{ends, histogram};
use crate::parts::{About, DETAILS, QUALITY, RESULTS, findings, lacking, row, section, settings, table};
use crate::{Cell, Chart, Column, Report, Row, Rule, Trace};

/// What Hausman's test says, in words, for the model that was chosen.
fn advice(how: &RegressPanel, p: &Panel) -> Option<String> {
    let test = p.hausman?;
    let random = matches!(how.model, PanelModel::Random);
    let fixed = matches!(how.model, PanelModel::Fixed | PanelModel::FixedBoth);
    match test.p <= how.level {
        true if random => {
            Some("Hausman's test speaks against random effects: units differ in ways that go together with the variables, which distorts these results. Fixed effects are the safe choice.".into())
        }
        false if fixed => Some("Hausman's test finds no difference between fixed and random effects. Random effects are more precise here, and can also tell effects of what never changes.".into()),
        _ => None,
    }
}

pub fn panel_report(about: &About, how: &RegressPanel, p: &Panel) -> Report {
    let y = &how.dependent;
    let fit = &p.fits[0];
    let ratio = if fit.model == PanelModel::Random { "Z value" } else { "T value" };
    let mut sections = Vec::new();

    let what = match fit.model {
        PanelModel::Fixed => format!("By how much {y} changes within a unit if a variable rises by one and the others stay as they are. What never changes about a unit doesn't count."),
        PanelModel::FixedBoth => format!("By how much {y} changes within a unit, beyond what happened to all units at the same time, if a variable rises by one and the others stay as they are."),
        PanelModel::Random => format!("By how much {y} changes if a variable rises by one and the others stay as they are. Changes within units and differences between them both count."),
        PanelModel::Pooled => format!(
            "By how much {y} changes if a variable rises by one and the others stay as they are. That several rows are about the same unit isn't taken into account, except in the standard errors if they are clustered."
        ),
        PanelModel::Between => format!("By how much the mean of {y} differs between units if that of a variable is higher by one and the others are the same."),
        PanelModel::Differences => format!("By how much {y} changes from one time to the next if a variable changes by one and the others don't. The intercept is the change without any."),
    };
    let compared: Vec<String> = p.references.iter().map(|[name, value]| format!("{name} with {value}")).collect();
    let compared = if compared.is_empty() { String::new() } else { format!(" The values of categories are compared with the first one: {}.", listed(&compared)) };
    let errors = if how.clustered { " Standard errors are clustered by unit." } else { "" };
    let mut s = section(RESULTS, "Coefficients", &format!("{what}{compared}{errors}"));
    let mut columns = vec![Column::new("Coefficient"), Column::new("Standard error"), Column::new(ratio), Column::with("P value", Rule::P(how.level))];
    columns.extend(ends(how.level, how.one_tailed));
    let line = |name: &str, c: Option<mimamsa_stats::Coefficient>| row(name, c.map_or([f64::NAN; 6], |c| [c.value, c.error, c.t, c.p, c.interval[0], c.interval[1]]));
    // What this model can't tell is in a note.
    let terms = p.terms.iter().zip(&fit.coefficients).filter(|(_, c)| c.is_some()).map(|(n, c)| line(n, *c));
    s.tables.push(table("Coefficients", "Variable", columns, fit.intercept.map(|c| line("Intercept", Some(c))).into_iter().chain(terms).collect()));
    let points = p.terms.iter().zip(&fit.coefficients).filter_map(|(n, c)| c.map(|c| (n.clone(), c.value, c.interval))).collect();
    s.charts.push(Chart::Intervals { title: "Coefficients with their intervals".into(), across: "Coefficient".into(), points, limit: Some(0.0) });
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Model summary",
        &format!(
            "How much of {y} the variables explain: of the changes within units, of the differences between the means of units, and of everything. For fixed effects, the first one counts. The test says whether all coefficients together are more than nothing."
        ),
    );
    let names = ["R-square within units", "R-square between units", "R-square overall"];
    let mut lines: Vec<Row> = names.iter().zip(fit.r2).map(|(n, v)| row(*n, [v])).collect();
    lines.push(row("Standard error of the regression", [fit.spread]));
    s.tables.push(table("Explained", "Result", vec![Column::new("Value")], lines));
    let random = fit.model == PanelModel::Random;
    let columns =
        vec![Column::new(if random { "Wald chi²" } else { "F" }), Column::whole("First degrees of freedom"), Column::whole("Second degrees of freedom"), Column::with("P value", Rule::P(how.level))];
    s.tables.push(table("All coefficients", "Test", columns, vec![row("All are zero", [fit.test.value, fit.test.freedom[0], if random { f64::NAN } else { fit.test.freedom[1] }, fit.test.p])]));
    let columns = || vec![Column::new("Spread of units"), Column::new("Spread of the rest"), Column::new("Part of units")];
    let lines: Vec<Row> = [("Random effects", p.parts), ("Fixed effects", p.parts_fixed)].into_iter().filter_map(|(n, v)| v.map(|v| row(n, v))).collect();
    if !lines.is_empty() {
        s.about += " The last table says how much units differ beyond the variables, in standard deviations, and which part of all that is left this makes up (rho).";
        s.tables.push(table("Units and the rest", "From", columns(), lines));
    }
    sections.push(s);

    let mut s = section(
        RESULTS,
        "All models",
        "The coefficients of the same variables in every model. If fixed and random effects differ a lot, units differ in ways that go together with the variables, and only the fixed ones can be trusted. If first differences say something else than fixed effects, effects may take time, or a variable may be measured badly.",
    );
    let heads = || p.fits.iter().map(|f| Column::new(f.model.name())).collect::<Vec<_>>();
    let all = |get: &dyn Fn(&mimamsa_stats::Coefficient) -> f64| -> Vec<Row> {
        let constant = row("Intercept", p.fits.iter().map(|f| f.intercept.as_ref().map_or(f64::NAN, get)));
        let own = p.terms.iter().enumerate().map(|(t, n)| row(n, p.fits.iter().map(|f| f.coefficients[t].as_ref().map_or(f64::NAN, get))));
        std::iter::once(constant).chain(own).collect()
    };
    s.tables.push(table("Coefficients of all models", "Variable", heads(), all(&|c| c.value)));
    s.tables.push(table("Standard errors of all models", "Variable", heads(), all(&|c| c.error)));
    let mut tinted = heads();
    tinted.iter_mut().for_each(|c| c.rule = Some(Rule::P(how.level)));
    s.tables.push(table("P values of all models", "Variable", tinted, all(&|c| c.p)));
    let measure = |name: &str, get: &dyn Fn(&PanelFit) -> f64| row(name, p.fits.iter().map(get));
    let lines = vec![measure("Rows", &|f| f.rows as f64), measure("R-square within units", &|f| f.r2[0]), measure("R-square between units", &|f| f.r2[1]), measure("R-square overall", &|f| f.r2[2])];
    s.tables.push(table("How well each model explains", "Result", heads(), lines));
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Which model",
        "Tests that help to choose. If units don't differ (the first two), pooled is enough. If Hausman's p value is small, random effects are distorted, so use fixed ones. If times differ, add fixed effects of times. If the rest of a row goes together with that of the time before, usual standard errors are too small, so leave them clustered.",
    );
    let verdict = |t: &Checked, small: &str, large: &str| Cell::text(if t.p <= how.level { small } else { large });
    let tests = [
        ("Units differ (F test)", p.units_differ, "Units differ", "Pooled is enough"),
        ("Units differ (Breusch–Pagan)", p.lagrange, "Units differ", "Pooled is enough"),
        ("Times differ (F test)", p.times_differ, "Times differ", "Times don't matter"),
        ("Fixed against random effects (Hausman)", p.hausman, "Fixed effects", "Random effects"),
        ("Serial correlation (Wooldridge)", p.serial, "There is some", "None found"),
    ];
    let line = |(name, test, small, large): (&str, Option<Checked>, &str, &str)| {
        test.map(|t| {
            let second = if t.freedom[1] > 0.0 { t.freedom[1] } else { f64::NAN };
            Row { name: name.into(), cells: vec![Cell::number(t.value), Cell::number(t.freedom[0]), Cell::number(second), Cell::number(t.p), verdict(&t, small, large)] }
        })
    };
    let columns = vec![Column::new("Value"), Column::whole("First degrees of freedom"), Column::whole("Second degrees of freedom"), Column::new("P value"), Column::new("What it says")];
    s.tables.push(table("Tests", "Test", columns, tests.into_iter().filter_map(line).collect()));
    if let Some([least, most]) = p.theta {
        s.about += " Theta says how near random effects are to fixed ones: 0 is the same as pooled, and 1 as fixed.";
        s.tables.push(table(
            "Theta",
            "Units",
            vec![Column::new("Theta")],
            if least == most { vec![row("All", [most])] } else { vec![row("With the fewest rows", [least]), row("With the most rows", [most])] },
        ));
    }
    sections.push(s);

    let mut s = section(DETAILS, "The panel", "Who was seen when, and where the variables vary. A variable that varies little within units has little to say in a model with fixed effects.");
    let lines =
        vec![row("Units", [p.units as f64]), row("Times", [p.times.len() as f64]), row("Rows", [p.rows as f64]), row("Fewest rows of a unit", [p.each[0]]), row("Most rows of a unit", [p.each[2]])];
    s.tables.push(table("Size", "What", vec![Column::whole("Number")], lines));
    let columns = vec![Column::new("Mean"), Column::new("Standard deviation"), Column::new("Between units"), Column::new("Within units")];
    let lines = std::iter::once(y).chain(&p.terms).zip(&p.varies).map(|(n, v)| row(n, [v.mean, v.overall, v.between, v.within])).collect();
    s.tables.push(table("Where variables vary", "Variable", columns, lines));
    if p.times.len() <= 500 {
        s.tables.push(table(
            &format!("{y} over time"),
            &how.time,
            vec![Column::whole("Rows"), Column::new(format!("Mean of {y}"))],
            p.times.iter().map(|t| row(&t.name, [t.rows as f64, t.mean])).collect(),
        ));
    }
    let lines = vec![Trace::new("", p.times.iter().enumerate().map(|(i, t)| [i as f64, t.mean]).collect())];
    s.charts.push(Chart::Profile { title: format!("Mean of {y} over time"), across: how.time.clone(), up: format!("Mean of {y}"), names: p.times.iter().map(|t| t.name.clone()).collect(), lines });
    if !p.effects.counts.is_empty() {
        s.charts.push(histogram("What is special about each unit, from fixed effects".into(), &format!("Above or below the average unit, in {y}"), &p.effects, None));
    }
    sections.push(s);

    let mut all = vec![
        ("Dependent variable", y.clone()),
        ("Independent variables", how.independent.iter().chain(&how.categories).cloned().collect::<Vec<_>>().join(", ")),
        ("Units", how.unit.clone()),
        ("Times", how.time.clone()),
        ("Model", how.model.name().into()),
    ];
    if how.model == PanelModel::Random {
        all.push(("Variances", "Swamy–Arora".into()));
    }
    all.extend([
        ("Standard errors", if how.clustered { "Clustered by unit" } else { "Usual" }.to_string()),
        ("Test", if how.one_tailed { "One-tailed" } else { "Two-tailed" }.into()),
        ("Significance level", short(how.level)),
    ]);
    sections.push(settings(about, p.rows, all));

    let mut notes: Vec<String> = lacking(p.rows, p.left_out).into_iter().collect();
    let still: Vec<String> = p.terms.iter().zip(&fit.coefficients).filter(|(_, c)| c.is_none()).map(|(n, _)| n.clone()).collect();
    if !still.is_empty() {
        notes.push(format!(
            "{} never {} within a unit, so this model can't tell {} effect. Random effects can.",
            listed(&still),
            if still.len() == 1 { "changes" } else { "change" },
            if still.len() == 1 { "its" } else { "their" }
        ));
    }
    notes.extend(advice(how, p));
    if how.clustered && p.units < 30 {
        notes.push(format!("{} are few for clustered standard errors, which may be too small.", count(p.units, "unit", "units")));
    }
    findings(about, "Panel regression", format!("Panel regression of {y}"), notes, sections)
}
