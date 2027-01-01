//! Mediation and moderation with regressions (PROCESS).

use mimamsa_data::{grouped, listed};
use mimamsa_model::Model;
use mimamsa_stats::{Bootstrap, Coefficient, Held, Index, Part, Plan, Probed, Process, Processed, Robust, Slope};

use crate::parts::{About, Judged, QUALITY, RESULTS, drawing, finished, lacking, mark, normal, on_paths, percent, row, section, settings, table};
use crate::{Cell, Chart, Column, FORMAT, Mark, Marks, Report, Rule, Trace};

/// From this R² on, a construct is explained by parts of itself.
const NEARLY_ALL: f64 = 0.9999;

#[derive(Clone, Copy)]
struct Words<'a> {
    p: &'a Processed,
}

impl Words<'_> {
    fn name(&self, node: usize) -> &str {
        &self.p.names[node]
    }

    fn arrow(&self, nodes: &[usize]) -> String {
        nodes.iter().map(|n| self.name(*n)).collect::<Vec<_>>().join(" → ")
    }

    /// Such as "SWITCH −1 SD, PRICE Mean".
    fn held(&self, moderators: &[usize], at: &[Held]) -> String {
        moderators.iter().zip(at).map(|(m, h)| format!("{} {}", self.name(*m), if h.name == "Mean" { "at its mean" } else { &h.name })).collect::<Vec<_>>().join(", ")
    }

    fn by(&self, s: &Slope) -> String {
        format!("{} by {}", self.arrow(&[s.from, s.to]), listed(&s.moderators.iter().map(|m| self.name(*m).to_string()).collect::<Vec<_>>()))
    }
}

/// The predicted outcome by the cause, one line for each value of the first moderator.
fn lines(w: &Words, s: &Slope, charts: &mut Vec<Chart>) {
    let mut others: Vec<&[Held]> = Vec::new();
    for spot in &s.places {
        if !others.contains(&&spot.at[1..]) {
            others.push(&spot.at[1..]);
        }
    }
    for other in others {
        let of = |spot: &&Probed| spot.at[1..] == *other;
        let trace = |spot: &Probed| Some(Trace::new(w.held(&s.moderators[..1], &spot.at[..1]), spot.line?.to_vec()));
        let lines: Vec<Trace> = s.places.iter().filter(of).filter_map(trace).collect();
        if !lines.is_empty() {
            let more = if other.is_empty() { String::new() } else { format!(", {}", w.held(&s.moderators[1..], other)) };
            charts.push(Chart::Plot { title: format!("{}{more}", w.by(s)), across: w.name(s.from).into(), up: format!("Predicted {}", w.name(s.to)), dots: Vec::new(), lines });
        }
    }
}

/// A model with regressions, and what goes through and depends on what.
pub fn process_report(about: &About, model: &Model, plan: &Plan, how: &Process, set: &Bootstrap, p: &Processed) -> Report {
    let w = Words { p };
    let judged = Judged::new(set, &p.tested);
    let ends = judged.ends.map(|e| Column::new(percent(e)));
    let test = [Column::new("Standard error"), Column::new("T value"), Column::with("P value", Rule::P(set.level))];
    let sure = |c: &Coefficient| [c.value, c.error, c.t, c.p, c.interval[0], c.interval[1]];
    let moderated = !p.slopes.is_empty();
    let mut sections = Vec::new();

    let robust = if how.errors == Robust::Usual { String::new() } else { format!(" Standard errors are robust: {}.", how.errors.name()) };
    let products = if moderated { " Where a moderator is part of it, the coefficient of a path is its effect while the moderator is zero in the units that were chosen." } else { "" };
    let mut s = section(
        RESULTS,
        "Coefficients",
        &format!("What explains each construct, in a regression of its own. A coefficient says by how much it changes if the other one rises by one and the rest stays as it is.{products}{robust}"),
    );
    for e in &p.equations {
        // A product's own standard deviation says nothing that could be compared.
        let whole = e.terms.iter().any(|t| *t >= p.constructs && *t < p.constructs + plan.products.len());
        let mut columns = vec![Column::new("Coefficient")];
        columns.extend(test.clone());
        columns.extend(ends.clone());
        if !whole {
            columns.push(Column::new("Standardized"));
        }
        let all = std::iter::once("Intercept").chain(e.terms.iter().map(|t| w.name(*t))).zip(&e.fit.coefficients).enumerate();
        let line = |(i, (name, c)): (usize, (&str, &Coefficient))| row(name, sure(c).into_iter().chain((!whole).then(|| if i == 0 { f64::NAN } else { e.fit.standardized[i - 1] })));
        s.tables.push(table(w.name(e.construct), "Explained by", columns, all.map(line).collect()));
        let points = e.terms.iter().zip(&e.fit.coefficients[1..]).map(|(t, c)| (w.name(*t).to_string(), c.value, c.interval));
        s.charts.push(Chart::Intervals { title: format!("What explains {}", w.name(e.construct)), across: "Coefficient".into(), points: points.collect(), limit: Some(0.0) });
    }
    sections.push(s);

    let mut s = section(RESULTS, "Model summary", "How much of each construct is explained, and whether that is more than nothing.");
    let columns = vec![
        Column::new("R-square"),
        Column::new("R-square adjusted"),
        Column::new("F"),
        Column::whole("Degrees of freedom, first"),
        Column::whole("Degrees of freedom, second"),
        Column::with("P value", Rule::P(set.level)),
    ];
    let line = |e: &mimamsa_stats::Equation| row(w.name(e.construct), [e.fit.r2, e.fit.r2_adjusted, e.fit.f, e.fit.freedom[0], e.fit.freedom[1], e.fit.p]);
    s.tables.push(table("Model summary", "Construct", columns, p.equations.iter().map(line).collect()));
    let added = p
        .equations
        .iter()
        .flat_map(|e| e.changes.iter().map(move |c| row(format!("{} → {}", w.name(c.term), w.name(e.construct)), [c.r2, c.test.value, c.test.freedom[0], c.test.freedom[1], c.test.p])));
    if moderated {
        s.about += " A moderator matters if its product with the cause adds to R-square. That is the test of the moderation.";
        let columns =
            vec![Column::new("R-square added"), Column::new("F"), Column::whole("Degrees of freedom, first"), Column::whole("Degrees of freedom, second"), Column::with("P value", Rule::P(set.level))];
        s.tables.push(table("What moderation adds", "Product", columns, added.collect()));
    }
    sections.push(s);

    if !plan.copulas.is_empty() {
        let mut s = section(
            RESULTS,
            "Endogeneity",
            "Whether a path may be distorted by causes that it shares with what it leads to, and that the model lacks. Gaussian copulas, called GC, stand for such causes. They only work for a construct whose scores are not normally distributed: its p value has to be low here. Look at the bootstrapped interval of the copula among the coefficients. If it leaves out zero, the path without the copula can't be trusted; if not, take the copulas out again.",
        );
        let of = |from: usize, to: usize, copula: bool| {
            let e = p.equations.iter().find(|e| e.construct == to)?;
            let name = format!("GC ({})", w.name(from));
            let at = e.terms.iter().position(|t| if copula { w.name(*t) == name } else { *t == from })?;
            Some(e.fit.coefficients[at + 1].value)
        };
        let line = |c: &mimamsa_stats::Copula| row(w.arrow(&[c.from, c.to]), [false, true].map(|copula| of(c.from, c.to, copula).unwrap_or(f64::NAN)));
        s.tables.push(table("Gaussian copulas", "Path", vec![Column::new("Coefficient"), Column::new("Copula")], plan.copulas.iter().map(line).collect()));
        s.tables.push(normal("Are the scores normally distributed?", "Construct", p.normality.iter().map(|(c, n)| (w.name(*c).to_string(), *n))));
        sections.push(s);
    }

    if moderated {
        let mut s = section(
            RESULTS,
            "Moderated paths",
            "How strong a path is while its moderator is low, average or high, and whether it differs from zero there. Everything else is held at its mean in the charts.",
        );
        for slope in &p.slopes {
            let mut columns: Vec<Column> = slope.moderators.iter().map(|m| Column::new(w.name(*m))).collect();
            columns.push(Column::new("Effect"));
            columns.extend(test.clone());
            columns.extend(ends.clone());
            let line = |spot: &Probed| row(w.held(&slope.moderators, &spot.at), spot.at.iter().map(|h| h.value).chain(sure(&spot.effect)));
            if !slope.places.is_empty() {
                s.tables.push(table(&w.by(slope), "While", columns, slope.places.iter().map(line).collect()));
            }
            lines(&w, slope, &mut s.charts);
        }
        sections.push(s);
        let ranged: Vec<&Slope> = p.slopes.iter().filter(|s| !s.curve.is_empty()).collect();
        if !ranged.is_empty() {
            let mut s = section(
                RESULTS,
                "Regions of significance",
                "From which value of the moderator on a path differs from zero (Johnson and Neyman). In the charts, that is where the interval leaves out zero. If no value is listed, the path is significant everywhere or nowhere.",
            );
            let mut lines = Vec::new();
            for slope in ranged {
                let moderator = w.name(slope.moderators[0]);
                for [value, below] in &slope.bounds {
                    // Just below it, as the curve says.
                    let before = slope.curve.iter().rev().find(|c| c[0] < *value).is_some_and(|c| c[2] > 0.0 || c[3] < 0.0);
                    let mut line = row(w.arrow(&[slope.from, slope.to]), [*value, 100.0 * below, 100.0 * (1.0 - below)]);
                    line.cells.insert(0, Cell::text(moderator));
                    line.cells.push(Cell::text(if before { "Up to this value" } else { "From this value on" }));
                    lines.push(line);
                }
                let curve = |at: usize| slope.curve.iter().map(|c| [c[0], c[at]]).collect::<Vec<_>>();
                let zero = slope.curve.iter().map(|c| [c[0], 0.0]).collect();
                s.charts.push(Chart::Plot {
                    title: w.by(slope),
                    across: moderator.into(),
                    up: format!("Effect of {} on {}", w.name(slope.from), w.name(slope.to)),
                    dots: Vec::new(),
                    lines: vec![Trace::new("Effect", curve(1)), Trace::dashed(percent(judged.ends[0]), curve(2)), Trace::dashed(percent(judged.ends[1]), curve(3)), Trace::dashed("Zero", zero)],
                });
            }
            let columns = ["Moderator", "Value", "Percent of rows below", "Percent of rows above", "Significant"].map(Column::new).into();
            s.tables.push(table("Regions of significance", "Path", columns, lines));
            sections.push(s);
        }
    }

    let ways: Vec<String> = p.ways.iter().map(|way| w.arrow(&way.nodes)).collect();
    if !ways.is_empty() {
        let at_mean = if moderated { " Moderators are at their means here." } else { "" };
        let mut s = section(
            RESULTS,
            "Indirect effects",
            &format!(
                "Whether constructs in between carry an effect on. This is the test for mediation, and the intervals from the bootstrap decide: an effect is there if its interval leaves out zero.{at_mean}"
            ),
        );
        judged.add(&mut s, "Specific indirect effects", "Way", &judged.named(Part::Specific, &ways), true);
        let pairs: Vec<String> = p.pairs.iter().map(|pair| w.arrow(&[pair.from, pair.to])).collect();
        judged.add(&mut s, "Total indirect effects", "From and to", &judged.named(Part::Indirect, &pairs), true);
        sections.push(s);
        let names: Vec<String> = p.ways.iter().zip(&ways).flat_map(|(way, name)| way.places.iter().map(move |at| format!("{name}, {}", w.held(&way.moderators, at)))).collect();
        if !names.is_empty() {
            let mut s = section(
                RESULTS,
                "Conditional indirect effects",
                "The indirect effects while moderators are low, average or high. If some of them are there and others aren't, the mediation itself is moderated.",
            );
            judged.add(&mut s, "Conditional indirect effects", "Way", &judged.named(Part::Conditional, &names), true);
            sections.push(s);
        }
        let index = |i: &Index| {
            let by = i.by.iter().map(|m| w.name(*m)).collect::<Vec<_>>().join(" × ");
            let held = i.held.as_ref().map(|(m, held)| format!(", {}", w.held(&[*m], std::slice::from_ref(held))));
            format!("{}, by {by}{}", ways[i.way], held.unwrap_or_default())
        };
        let names: Vec<String> = p.indices.iter().map(index).collect();
        if !names.is_empty() {
            let mut s = section(
                RESULTS,
                "Index of moderated mediation",
                "By how much an indirect effect changes if its moderator rises by one. If the interval leaves out zero, the mediation depends on the moderator (Hayes). With two moderators that also change each other, there is an index for both together (moderated moderated mediation), and one for each of them while the other is low, average or high (conditional moderated mediation).",
            );
            judged.add(&mut s, "Index of moderated mediation", "Way", &judged.named(Part::Index, &names), true);
            sections.push(s);
        }
    }
    let pairs: Vec<String> = p.pairs.iter().map(|pair| w.arrow(&[pair.from, pair.to])).collect();
    let mut s = section(
        RESULTS,
        "Total effects",
        if moderated {
            "The path between two constructs and all indirect effects together, with moderators at their means."
        } else {
            "The path between two constructs and all indirect effects together."
        },
    );
    judged.add(&mut s, "Total effects", "From and to", &judged.named(Part::Total, &pairs), true);
    sections.push(s);

    let mut s =
        section(QUALITY, "Reliability", "Scores are the means of the indicators. That only makes sense if these go together: Cronbach's alpha should be 0.70 or more for reflective constructs.");
    let columns = vec![Column::whole("Indicators"), Column::with("Cronbach's alpha", Rule::Reliability), Column::new("Mean"), Column::new("Standard deviation")];
    let line = |c: usize| row(w.name(c), [plan.items[c].len() as f64, p.alpha[c].unwrap_or(f64::NAN), p.means[c], p.deviations[c]]);
    s.tables.push(table("Reliability", "Construct", columns, (0..p.constructs).map(line).collect()));
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Collinearity",
        "How much of each cause the others say already (VIF). Above 5, its coefficient is hard to tell apart from theirs. A product always goes together with its factors, which does no harm: mean-centred scores lower its VIF but change nothing else.",
    );
    let line = |(e, t, v): (&mimamsa_stats::Equation, &usize, &f64)| row(w.arrow(&[*t, e.construct]), [*v]);
    let all = p.equations.iter().flat_map(|e| e.terms.iter().zip(&e.fit.vif).map(move |(t, v)| (e, t, v)));
    s.tables.push(table("VIF", "Path", vec![Column::with("VIF", Rule::Vif)], all.map(line).collect()));
    sections.push(s);

    let mut s =
        section(QUALITY, "Residuals", "Whether the p values of the coefficients can be trusted. If residuals spread unevenly, choose robust standard errors. The bootstrap doesn't need any of this.");
    let level = Rule::Holds(set.level);
    let columns = vec![
        Column::with("Even spread, p value (Breusch-Pagan)", level),
        Column::with("Normal distribution, p value (Jarque-Bera)", level),
        Column::with("Straight lines are enough, p value (RESET)", level),
    ];
    let line = |e: &mimamsa_stats::Equation| row(w.name(e.construct), [e.fit.breusch[0].p, e.fit.jarque.p, e.fit.reset.map_or(f64::NAN, |r| r.p)]);
    // A perfect fit leaves no residuals.
    s.tables.push(table("Tests of the residuals", "Construct", columns, p.equations.iter().filter(|e| e.fit.r2 < NEARLY_ALL).map(line).collect()));
    sections.push(s);

    let (drawn, mut notes) = drawing(set, &p.tested);
    let mut used = vec![
        ("Scores", "Means of the indicators".to_string()),
        ("Units", how.metric.name().into()),
        ("Control variables", if how.controls.is_empty() { "None".into() } else { how.controls.join(", ") }),
        ("Standard errors", how.errors.name().into()),
    ];
    if moderated {
        used.push(("Values of moderators", how.probe.name().into()));
    }
    used.extend(drawn);
    sections.push(settings(about, p.rows, used));
    notes.extend(lacking(p.rows, p.left_out));
    let uneven: Vec<String> = p.equations.iter().filter(|e| e.fit.r2 < NEARLY_ALL && e.fit.breusch[0].p <= set.level).map(|e| w.name(e.construct).to_string()).collect();
    if how.errors == Robust::Usual && !uneven.is_empty() {
        notes.push(format!("The residuals of {} don't spread evenly (Breusch and Pagan), so the usual standard errors may be wrong. Calculate again with robust ones, such as HC3.", listed(&uneven)));
    }
    let weak: Vec<String> = (0..p.constructs).filter(|c| plan.reflective[*c] && p.alpha[*c].is_some_and(|a| a < 0.7)).map(|c| w.name(c).to_string()).collect();
    if !weak.is_empty() {
        notes.push(format!("Cronbach's alpha is below 0.70 for {}, so the mean of its indicators is a weak score.", listed(&weak)));
    }
    let same: Vec<String> = p.equations.iter().filter(|e| e.fit.r2 >= NEARLY_ALL).map(|e| w.name(e.construct).to_string()).collect();
    if !same.is_empty() {
        notes.push(format!("{} is explained completely, because it has the same indicators as what explains it. Look at the other constructs only.", listed(&same)));
    }
    if p.too_many {
        notes.push("Some effects depend on so many moderators that they aren't listed for each mix of their values.".into());
    }
    if p.more_ways {
        notes.push(format!("There are more than {} indirect ways. Only these are listed.", grouped(p.ways.len())));
    }

    // On the picture of the model.
    let found = |f: usize, t: usize| {
        let e = p.equations.iter().find(|e| e.construct == t)?;
        let at = e.terms.iter().position(|term| *term == f)?;
        Some((&e.fit, at))
    };
    let of = |get: &dyn Fn(&mimamsa_stats::Linear, usize) -> f64| on_paths(model, plan, |f, t| found(f, t).map_or(f64::NAN, |(fit, at)| get(fit, at)));
    let total = |f: usize, t: usize| p.pairs.iter().position(|pair| (pair.from, pair.to) == (f, t)).and_then(|at| p.tested.part(Part::Total)?.get(at)).map_or(f64::NAN, |t| t.original);
    let explained = |get: fn(&mimamsa_stats::Linear) -> f64| (0..p.constructs).map(|c| p.equations.iter().find(|e| e.construct == c).map_or(f64::NAN, |e| get(&e.fit))).collect::<Vec<_>>();
    let alpha: Vec<f64> = p.alpha.iter().map(|a| a.unwrap_or(f64::NAN)).collect();
    let paths = |name: &str, values, beside| Mark { name: name.into(), values, beside };
    let marks = Marks {
        constructs: vec![mark("R-square", &explained(|f| f.r2)), mark("R-square adjusted", &explained(|f| f.r2_adjusted)), mark("Cronbach's alpha", &alpha), mark("Mean", &p.means)],
        paths: vec![
            paths("Coefficients and p values", of(&|f, i| f.coefficients[i + 1].value), Some(of(&|f, i| f.coefficients[i + 1].p))),
            paths("Coefficients", of(&|f, i| f.coefficients[i + 1].value), None),
            paths("T values", of(&|f, i| f.coefficients[i + 1].t), None),
            paths("P values", of(&|f, i| f.coefficients[i + 1].p), None),
            paths("Total effects", on_paths(model, plan, total), None),
        ],
        ..Marks::default()
    };
    Report { format: FORMAT, ..finished(about, model, "Mediation and moderation", notes, marks, sections) }
}
