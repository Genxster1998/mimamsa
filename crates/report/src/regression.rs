//! Linear and logistic regressions.

use mimamsa_model::{Kind, Model, Point};
use mimamsa_stats::{Bootstrap, Bootstrapped, Checked, Linear, Logistic, Logit, Part, Regression, Robust, Table as Rows};

use crate::parts::{About, DETAILS, Judged, LARGE, QUALITY, RESULTS, bars, drawing, findings, lacking, normal, percent, power_of_ten, row, section, settings, table};
use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Rule, Section, Trace, number};

/// More variables than this don't make a picture.
const DRAWN: usize = 24;

/// What a regression looks like: every variable with a path to the one that
/// is explained. Nothing if there are too many.
fn picture(dependent: &str, terms: &[String]) -> Model {
    let mut model = Model::new(Kind::PlsSem);
    if terms.len() > DRAWN || terms.iter().any(|t| t == dependent) {
        return model;
    }
    let mut all = terms.iter().map(String::as_str).chain([dependent]);
    let made = all.try_for_each(|name| model.add_construct(Some(name), &[], None).map(drop)).and_then(|()| terms.iter().try_for_each(|t| model.connect(t, dependent)));
    if made.is_err() || model.constructs.iter().zip(terms).any(|(c, t)| c.name != *t) {
        return Model::new(Kind::PlsSem);
    }
    // One below the other, in the order of the tables.
    let (high, middle) = (96.0, (terms.len().max(1) - 1) as f32 / 2.0);
    for (i, c) in model.constructs.iter_mut().enumerate() {
        c.at = if i < terms.len() { Point::new(0.0, (i as f32 - middle) * high) } else { Point::new(260.0, 0.0) };
    }
    model
}

/// One number for what is explained, in a picture of `terms` others.
fn on_last(name: &str, terms: usize, value: f64) -> Mark {
    Mark { name: name.into(), values: std::iter::repeat_n(None, terms).chain([Some(value)]).collect(), beside: None }
}

fn on_paths(name: &str, values: impl IntoIterator<Item = f64>, beside: Option<Vec<f64>>) -> Mark {
    Mark { name: name.into(), values: values.into_iter().map(Some).collect(), beside: beside.map(|b| b.into_iter().map(Some).collect()) }
}

fn ends(level: f64, one_tailed: bool) -> [Column; 2] {
    let out = if one_tailed { level } else { level / 2.0 };
    [out, 1.0 - out].map(|e| Column::new(percent(e)))
}

fn names(terms: &[String], intercept: bool) -> Vec<String> {
    intercept.then(|| "Intercept".to_string()).into_iter().chain(terms.iter().cloned()).collect()
}

fn compared(references: &[[String; 2]]) -> String {
    let all: Vec<String> = references.iter().map(|[name, value]| format!("{name} with {value}")).collect();
    if all.is_empty() { String::new() } else { format!(" The values of categories are compared with the first one: {}.", mimamsa_data::listed(&all)) }
}

fn tails(one_tailed: bool) -> String {
    if one_tailed { "One-tailed" } else { "Two-tailed" }.into()
}

fn listed(names: &[String]) -> String {
    if names.is_empty() { "None".into() } else { names.join(", ") }
}

fn collinearity(terms: &[String], vif: &[f64]) -> Section {
    let mut s = section(
        QUALITY,
        "Collinearity",
        "How much of each variable the others say already. Above 5, its coefficient is hard to tell apart from theirs, and its standard error grows. Then leave one of them out, or combine them.",
    );
    let columns = vec![Column::with("VIF", Rule::Vif), Column::new("Tolerance")];
    s.tables.push(table("VIF", "Variable", columns, terms.iter().zip(vif).map(|(name, v)| row(name, [*v, 1.0 / v])).collect()));
    s.charts.push(bars("VIF", terms.iter().cloned().zip(vif.iter().copied()), Some(Rule::Vif)));
    s
}

/// What tells whether something that the regression lacks is behind a coefficient.
fn endogenous(r: &Linear) -> Option<Section> {
    let first = usize::from(r.intercept);
    let of = |term: usize| r.coefficients[term + first].value;
    let mut s = section(
        RESULTS,
        "Endogeneity",
        "Whether a coefficient may be distorted by causes that the variable shares with what is explained, and that the regression lacks. Gaussian copulas, called GC, stand for such causes. They only work for a variable that is not normally distributed: its p value has to be low here. Test the copula with bootstrapping. If it is significant, the coefficient without it can't be trusted; if not, take the copulas out again.",
    );
    let columns = ["Coefficient without copulas", "Coefficient", "Copula"].map(Column::new).to_vec();
    s.tables.push(table("Gaussian copulas", "Variable", columns, r.endogenous.iter().map(|e| row(&r.terms[e.term], [e.without, of(e.term), of(e.copula)])).collect()));
    s.tables.push(normal("Are the variables normally distributed?", "Variable", r.endogenous.iter().map(|e| (r.terms[e.term].clone(), e.normality))));
    (!r.endogenous.is_empty()).then_some(s)
}

/// The lowest and highest possible answer to a term, for a map.
pub type Range = (String, [f64; 2]);

/// A linear regression. `ranges` holds the variables whose possible answers
/// are known, the one that is explained among them or not.
pub fn regression_report(about: &About, how: &Regression, r: &Linear, rows: &Rows, ranges: &[Range]) -> Report {
    let k = r.terms.len();
    let first = usize::from(r.intercept);
    let y = &how.dependent;
    let mut sections = Vec::new();

    let robust = if how.errors == Robust::Usual { String::new() } else { format!(" Standard errors are robust ({}).", how.errors.name().trim_start_matches("Robust (").trim_end_matches(')')) };
    let mut s = section(
        RESULTS,
        "Coefficients",
        &format!(
            "By how much {y} changes if a variable rises by one and the others stay as they are. Standardized coefficients are in standard deviations, so they can be compared with each other.{}{robust}",
            compared(&r.references)
        ),
    );
    let mut columns = vec![Column::new("Coefficient"), Column::new("Standard error"), Column::new("Standardized"), Column::new("T value"), Column::with("P value", Rule::P(how.level))];
    columns.extend(ends(how.level, how.one_tailed));
    let lines = names(&r.terms, r.intercept).into_iter().zip(&r.coefficients).enumerate().map(|(i, (name, c))| {
        let standardized = i.checked_sub(first).map_or(f64::NAN, |i| r.standardized[i]);
        row(name, [c.value, c.error, standardized, c.t, c.p, c.interval[0], c.interval[1]])
    });
    s.tables.push(table("Coefficients", "Variable", columns, lines.collect()));
    s.charts.push(bars("Standardized coefficients", r.terms.iter().cloned().zip(r.standardized.iter().copied()), None));
    s.charts.push(Chart::Intervals {
        title: "Coefficients with their intervals".into(),
        across: "Coefficient".into(),
        points: r.terms.iter().zip(&r.coefficients[first..]).map(|(name, c)| (name.clone(), c.value, c.interval)).collect(),
        limit: Some(0.0),
    });
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Model summary",
        &format!("How much of {y} the variables explain together, and whether that is more than nothing. Lower AIC and BIC are better, among regressions of the same rows."),
    );
    let value = || vec![Column::new("Value")];
    let all = [("R-square", r.r2), ("R-square adjusted", r.r2_adjusted), ("R", r.r2.max(0.0).sqrt()), ("Standard error of the regression", r.spread), ("AIC", r.aic), ("BIC", r.bic)];
    s.tables.push(table("Model summary", "Result", value(), all.into_iter().map(|(name, v)| row(name, [v])).collect()));
    let columns = vec![Column::new("Sum of squares"), Column::whole("Degrees of freedom"), Column::new("Mean square"), Column::new("F"), Column::with("P value", Rule::P(how.level))];
    let [explained, left] = r.squares;
    let [a, b] = r.freedom;
    let lines = vec![
        row("Regression", [explained, a, explained / a, r.f, r.p]),
        row("Residuals", [left, b, left / b, f64::NAN, f64::NAN]),
        row("Total", [explained + left, a + b, f64::NAN, f64::NAN, f64::NAN]),
    ];
    s.tables.push(table("ANOVA", "Source", columns, lines));
    sections.push(s);

    sections.extend(endogenous(r));
    sections.extend(map(y, r, rows, ranges));
    sections.push(tangled(r));
    if r.look.rows.is_empty() {
        sections.push(section(QUALITY, "Residuals", "The regression fits all rows perfectly, so there are no residuals to check."));
    } else {
        sections.extend([checks(how, r), outliers(r, rows)]);
    }

    let mut s = section(DETAILS, "Descriptive statistics", "The variables in the rows that were used.");
    let all: Vec<String> = std::iter::once(y.clone()).chain(r.terms.iter().cloned()).collect();
    let columns = vec![Column::new("Mean"), Column::new("Standard deviation")];
    s.tables.push(table("Mean and spread", "Variable", columns, all.iter().enumerate().map(|(i, name)| row(name, [r.means[i], r.deviations[i]])).collect()));
    if k < LARGE {
        let half =
            |of: &dyn Fn(usize, usize) -> f64| (0..=k).map(|i| Row { name: all[i].clone(), cells: (0..=k).map(|j| if j <= i { Cell::number(of(i, j)) } else { None }).collect() }).collect::<Vec<_>>();
        let columns = || all.iter().map(Column::new).collect::<Vec<_>>();
        s.tables.push(table("Correlations", "Variable", columns(), half(&|i, j| r.between[(i, j)] / (r.deviations[i] * r.deviations[j]))));
        s.tables.push(table("Covariances", "Variable", columns(), half(&|i, j| r.between[(i, j)])));
        let all = names(&r.terms, r.intercept);
        let lines = (0..all.len()).map(|i| Row { name: all[i].clone(), cells: (0..all.len()).map(|j| if j <= i { Cell::number(r.covariances[(i, j)]) } else { None }).collect() });
        s.tables.push(table("Covariances of the coefficients", "Variable", all.iter().map(Column::new).collect(), lines.collect()));
    }
    sections.push(s);
    sections.push(settings(
        about,
        r.rows,
        vec![
            ("Dependent variable", y.clone()),
            ("Independent variables", listed(&how.independent)),
            ("Categories", listed(&how.categories)),
            ("Gaussian copulas", listed(&how.copulas)),
            ("Intercept", if how.intercept { "Yes" } else { "No" }.into()),
            ("Standard errors", how.errors.name().into()),
            ("Test", tails(how.one_tailed)),
            ("Significance level", mimamsa_data::short(how.level)),
        ],
    ));

    let mut notes = Vec::new();
    notes.extend(lacking(r.rows, r.left_out));
    // A copula says nearly the same as its variable, and that is no fault.
    let plain = r.endogenous.is_empty();
    if !plain {
        notes.push("With Gaussian copulas, these standard errors and p values are not right. Take those of a bootstrap of this regression.".into());
    }
    if plain && how.errors == Robust::Usual && r.breusch[0].p <= how.level {
        notes.push("The residuals don't spread evenly (Breusch and Pagan), so the usual standard errors may be wrong. Calculate again with robust ones, such as HC3.".into());
    }
    if plain && r.vif.iter().any(|v| *v > 5.0) {
        notes.push("Some variables say nearly the same as others. Look at their collinearity before you read anything into single coefficients.".into());
    }
    if !r.intercept {
        notes.push("Without an intercept, R-square compares with zero and not with the mean. It can't be compared with that of other regressions.".into());
    }
    // Copulas aren't variables, and come last.
    let shown = k - r.endogenous.len();
    let of = &r.coefficients[first..first + shown];
    let marks = Marks {
        constructs: vec![on_last("R-square", shown, r.r2), on_last("R-square adjusted", shown, r.r2_adjusted)],
        paths: vec![
            on_paths("Coefficients and p values", of.iter().map(|c| c.value), Some(of.iter().map(|c| c.p).collect())),
            on_paths("Coefficients", of.iter().map(|c| c.value), None),
            on_paths("Standardized coefficients", r.standardized[..shown].iter().copied(), None),
            on_paths("T values", of.iter().map(|c| c.t), None),
            on_paths("P values", of.iter().map(|c| c.p), None),
            on_paths("VIF", r.vif[..shown].iter().copied(), None),
        ],
        ..Marks::default()
    };
    Report { model: picture(y, &r.terms[..shown]), marks, ..findings(about, "Linear regression", format!("Linear regression of {y}"), notes, sections) }
}

/// What to improve first, where the possible answers are known.
fn map(y: &str, r: &Linear, rows: &Rows, ranges: &[Range]) -> Option<Section> {
    let first = usize::from(r.intercept);
    // Dummy variables have no range that somebody could do better in.
    let known: Vec<(usize, [f64; 2])> = (0..rows.numbers.len() - 1).filter_map(|i| Some((i, ranges.iter().find(|(name, [low, high])| *name == r.terms[i] && high > low)?.1))).collect();
    if known.is_empty() {
        return None;
    }
    let of = |(i, [low, high]): &(usize, [f64; 2])| (r.terms[*i].clone(), [r.coefficients[i + first].value, 100.0 * (r.means[i + 1] - low) / (high - low)]);
    let points: Vec<(String, [f64; 2])> = known.iter().map(of).collect();
    let mut s = section(
        RESULTS,
        "Importance-performance map",
        &format!(
            "What matters most for {y}, and how well it does. Importance is the unstandardized coefficient, and performance the average answer on a scale from 0 for the lowest possible answer to 100 for the highest. Improve first what is far right and low in the map. The dashed lines are averages."
        ),
    );
    let lines = points.iter().zip(&known).map(|((name, [importance, performance]), (_, [low, high]))| row(name, [*importance, *performance, *low, *high]));
    let columns = vec![Column::new("Importance"), Column::new("Performance"), Column::new("Lowest possible answer"), Column::new("Highest possible answer")];
    s.tables.push(table("Importance and performance", "Variable", columns, lines.collect()));
    s.charts.push(Chart::Map { title: "Importance-performance map".into(), across: format!("Importance: coefficient for {y}"), up: "Performance, from 0 to 100".into(), points });
    Some(s)
}

fn tangled(r: &Linear) -> Section {
    let mut s = collinearity(&r.terms, &r.vif);
    if !r.tangles.is_empty() && r.terms.len() < LARGE {
        let columns = [Column::new("Eigenvalue"), Column::new("Condition index")].into_iter().chain(names(&r.terms, r.intercept).into_iter().map(Column::new)).collect();
        let lines = r.tangles.iter().enumerate().map(|(i, t)| row((i + 1).to_string(), [t.eigenvalue, t.index].into_iter().chain(t.parts.iter().copied())));
        s.tables.push(table("Condition index and parts of variance", "Dimension", columns, lines.collect()));
        s.about += " A condition index above 30 points to a problem if two or more variables have parts above 0.5 in that row.";
    }
    s
}

/// A test in a table of several: its value, what it has of freedom, its p value and what it says.
fn test(name: &str, c: &Checked, level: f64, fine: &str, not: &str) -> Row {
    let says = Cell::text(if c.p > level { fine } else { not }).filter(|_| c.p.is_finite());
    let free = c.freedom.iter().filter(|f| f.is_finite()).map(|f| mimamsa_data::short(*f)).collect::<Vec<_>>().join(", ");
    Row { name: name.into(), cells: vec![Cell::number(c.value), Cell::text(free).filter(|_| c.freedom[0].is_finite()), Cell::number(c.p), says] }
}

fn checks(how: &Regression, r: &Linear) -> Section {
    let mut s = section(
        QUALITY,
        "Residuals",
        "Whether the p values can be trusted. Residuals should spread evenly around zero, without any pattern, and about like a normal distribution. With hundreds of rows, small deviations are significant but harmless, so look at the charts, too.",
    );
    let columns = vec![Column::new("Statistic"), Column::new("Degrees of freedom"), Column::with("P value", Rule::Holds(how.level)), Column::new("What it says")];
    let level = how.level;
    let mut lines = vec![
        test("Even spread (Breusch-Pagan, Koenker)", &r.breusch[0], level, "Residuals spread evenly", "They spread unevenly: use robust standard errors"),
        test("Even spread (Breusch-Pagan)", &r.breusch[1], level, "Residuals spread evenly", "They spread unevenly: use robust standard errors"),
        test("Normal distribution (Jarque-Bera)", &r.jarque, level, "They are normally distributed", "They aren't normally distributed"),
        test("No pattern from row to row (Durbin-Watson)", &r.durbin, level, "Rows don't depend on those before", "Rows depend on those before"),
    ];
    lines.extend(r.reset.iter().map(|c| test("Straight lines are enough (RESET)", c, level, "Nothing is missing", "Something is curved, or missing")));
    s.tables.push(table("Tests of the residuals", "Test", columns, lines));
    let look = &r.look;
    let y = &how.dependent;
    let few = if look.rows.len() < r.rows { format!(" ({} rows by chance)", mimamsa_data::grouped(look.rows.len())) } else { String::new() };
    let low_high = |at: usize| look.rows.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), r| (l.min(r[at]), h.max(r[at])));
    let (low, high) = low_high(0);
    s.charts.push(Chart::Plot {
        title: format!("Residuals by prediction{few}"),
        across: format!("Predicted {y}"),
        up: "Standardized residual".into(),
        dots: look.rows.iter().map(|r| [r[0], r[1]]).collect(),
        lines: vec![Trace::dashed("", vec![[low, 0.0], [high, 0.0]])],
    });
    s.charts.push(Chart::Plot {
        title: format!("Real answers by prediction{few}"),
        across: format!("Predicted {y}"),
        up: y.clone(),
        dots: look.rows.iter().map(|r| [r[0], r[2]]).collect(),
        lines: vec![Trace::dashed("", vec![[low, low], [high, high]])],
    });
    let (from, to) = look.quantiles.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), q| (l.min(q[0]), h.max(q[0])));
    s.charts.push(Chart::Plot {
        title: "Normal quantiles (Q-Q plot)".into(),
        across: "What a normal distribution has".into(),
        up: "Standardized residual".into(),
        dots: look.quantiles.clone(),
        lines: vec![Trace::dashed("", vec![[from, from], [to, to]])],
    });
    s.charts.push(Chart::Spread {
        title: "Residuals and a normal distribution".into(),
        across: "Standardized residual".into(),
        range: look.range,
        counts: look.counts.clone(),
        normal: Some([0.0, 1.0]),
    });
    if look.echoes.len() > 1 {
        let steps = look.echoes.iter().enumerate().map(|(i, v)| ((i + 1).to_string(), *v)).collect();
        s.charts.push(Chart::Steps { title: "Correlation with rows before (autocorrelation)".into(), across: "How many rows before".into(), steps, limit: Some(0.0) });
    }
    s
}

fn outliers(r: &Linear, rows: &Rows) -> Section {
    let mut s = section(
        QUALITY,
        "Outliers",
        "The rows that move the coefficients most. Look at them if Cook's distance is above 1, or much larger than that of the others. Residuals beyond 3 are rare. Leave rows out only for a reason that has nothing to do with the result.",
    );
    let columns = ["Real answer", "Predicted", "Standardized residual", "Leverage", "Cook's distance"].map(Column::new).into();
    let lines = r.outliers.iter().map(|o| row(format!("Row {}", mimamsa_data::grouped(rows.row(o.place) + 1)), [o.actual, o.predicted, o.standardized, o.leverage, o.distance]));
    s.tables.push(table("Outliers", "Row", columns, lines.collect()));
    s
}

/// A linear regression with what bootstrap samples say about it.
pub fn regression_bootstrap_report(about: &About, how: &Regression, settings_of: &Bootstrap, r: &Linear, b: &Bootstrapped) -> Report {
    let judged = Judged::new(settings_of, b);
    let y = &how.dependent;
    let all = names(&r.terms, r.intercept);
    let one = [y.clone()];
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Coefficients",
        &format!(
            "By how much {y} changes if a variable rises by one and the others stay as they are, and how that varies from sample to sample. It is significant if the interval leaves out zero.{}",
            compared(&r.references)
        ),
    );
    judged.add(&mut s, "Coefficients", "Variable", &judged.named(Part::Numbers, &all), true);
    sections.push(s);
    sections.extend(endogenous(r));
    let mut s = section(RESULTS, "Standardized coefficients", "The same in standard deviations, so that they can be compared with each other.");
    judged.add(&mut s, "Standardized coefficients", "Variable", &judged.named(Part::Standardized, &r.terms), true);
    sections.push(s);
    let mut s = section(QUALITY, "R-square", &format!("How much of {y} the variables explain together."));
    judged.add(&mut s, "R-square", "Variable", &judged.named(Part::R2, &one), true);
    judged.add(&mut s, "R-square adjusted", "Variable", &judged.named(Part::R2Adjusted, &one), true);
    sections.push(s);
    let mut s = section(QUALITY, "Collinearity", "How much of each variable the others say already (VIF). Above 5, its coefficient is hard to tell apart from theirs.");
    judged.add(&mut s, "VIF", "Variable", &judged.named(Part::Vif, &r.terms), false);
    sections.push(s);
    let (drawn, mut notes) = drawing(settings_of, b);
    let mut used = vec![
        ("Dependent variable", y.clone()),
        ("Independent variables", listed(&how.independent)),
        ("Categories", listed(&how.categories)),
        ("Gaussian copulas", listed(&how.copulas)),
        ("Intercept", if how.intercept { "Yes" } else { "No" }.into()),
    ];
    used.extend(drawn);
    sections.push(settings(about, r.rows, used));
    notes.extend(lacking(r.rows, r.left_out));
    if !r.endogenous.is_empty() {
        notes.push("Gaussian copulas are among the coefficients, as GC. If one is significant, something that the regression lacks is behind its variable.".into());
    }
    let shown = r.terms.len() - r.endogenous.len();
    let first = usize::from(r.intercept);
    let of = |part: Part, get: fn(&mimamsa_stats::Tested) -> f64| {
        let many = shown + if part == Part::Numbers { first } else { 0 };
        b.part(part).unwrap_or_default().iter().take(many).map(get).collect::<Vec<_>>()
    };
    let of_terms = |get: fn(&mimamsa_stats::Tested) -> f64| of(Part::Numbers, get).split_off(first);
    let marks = Marks {
        constructs: vec![on_last("R-square", shown, r.r2), on_last("R-square adjusted", shown, r.r2_adjusted)],
        paths: vec![
            on_paths("Coefficients and p values", of_terms(|t| t.original), Some(of_terms(|t| t.p))),
            on_paths("Standardized coefficients and p values", of(Part::Standardized, |t| t.original), Some(of(Part::Standardized, |t| t.p))),
            on_paths("T values", of_terms(|t| t.t), None),
            on_paths("P values", of_terms(|t| t.p), None),
        ],
        ..Marks::default()
    };
    Report { model: picture(y, &r.terms[..shown]), marks, ..findings(about, "Regression bootstrapping", format!("Bootstrapped regression of {y}"), notes, sections) }
}

pub fn logistic_report(about: &About, how: &Logistic, l: &Logit) -> Report {
    let k = l.terms.len();
    let first = usize::from(l.intercept);
    let y = &how.dependent;
    let [other, focal] = &l.outcomes;
    let (n, [null, model]) = (l.rows as f64, l.likelihood);
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Coefficients",
        &format!(
            "What makes it more likely that {y} is {focal} and not {other}. The odds ratio, Exp(B), says by what the odds are multiplied if a variable rises by one: above 1 it makes {focal} more likely, below 1 less.{}",
            compared(&l.references)
        ),
    );
    let bounds = ends(how.level, how.one_tailed).map(|c| Column::new(format!("Odds ratio, {}", c.title)));
    let mut columns =
        vec![Column::new("Coefficient"), Column::new("Standard error"), Column::new("Z value"), Column::new("Wald"), Column::with("P value", Rule::P(how.level)), Column::new("Odds ratio")];
    columns.extend(bounds);
    let lines =
        names(&l.terms, l.intercept).into_iter().zip(&l.coefficients).map(|(name, c)| row(name, [c.value, c.error, c.t, c.t * c.t, c.p, c.value.exp(), c.interval[0].exp(), c.interval[1].exp()]));
    s.tables.push(table("Coefficients", "Variable", columns, lines.collect()));
    s.charts.push(Chart::Intervals {
        title: "Coefficients with their intervals".into(),
        across: "Coefficient".into(),
        points: l.terms.iter().zip(&l.coefficients[first..]).map(|(name, c)| (name.clone(), c.value, c.interval)).collect(),
        limit: Some(0.0),
    });
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Model fit",
        "How much better the variables predict than the share of each outcome alone does. There are several counterparts of R-square; say which one you report. The test of Hosmer and Lemeshow should not be significant.",
    );
    let snell = 1.0 - (2.0 / n * (null - model)).exp();
    let nagelkerke = snell / (1.0 - (2.0 / n * null).exp());
    let mcfadden = 1.0 - model / null;
    s.tables.push(table("Counterparts of R-square", "Measure", vec![Column::new("Value")], vec![row("Cox and Snell", [snell]), row("Nagelkerke", [nagelkerke]), row("McFadden", [mcfadden])]));
    let of = |likelihood: f64, count: usize| [likelihood, -2.0 * likelihood, count as f64, 2.0 * count as f64 - 2.0 * likelihood, n.ln() * count as f64 - 2.0 * likelihood];
    let columns = vec![Column::new("Log-likelihood"), Column::new("Deviance (−2LL)"), Column::whole("Parameters"), Column::new("AIC"), Column::new("BIC")];
    s.tables.push(table("With and without the variables", "Model", columns, vec![row("With the variables", of(model, l.parameters[1])), row("Without them", of(null, l.parameters[0]))]));
    let mut tested = |title: &str, name: &str, c: &Checked, rule: Rule| {
        let columns = vec![Column::new("Chi-square"), Column::whole("Degrees of freedom"), Column::with("P value", rule)];
        s.tables.push(table(title, "Test", columns, vec![row(name, [c.value, c.freedom[0], c.p])]));
    };
    tested("All coefficients together", "Likelihood ratio", &l.omnibus, Rule::P(how.level));
    if let Some(hosmer) = &l.hosmer {
        tested("Hosmer and Lemeshow", "Hosmer and Lemeshow", hosmer, Rule::Holds(how.level));
    }
    sections.push(s);

    let [[right_not, false_yes], [false_not, right_yes]] = l.classes;
    let share = |a: usize, b: usize| a as f64 / b as f64;
    let mut s = section(
        RESULTS,
        "Predictions",
        &format!(
            "How often the right outcome is predicted, if {focal} is taken from a probability of {} on. Compare the accuracy with {}, which is what you get by always saying the more frequent outcome.",
            mimamsa_data::short(how.cutoff),
            percent((l.counts[0].max(l.counts[1]) as f64 / n * 1e3).round() / 1e3)
        ),
    );
    let columns = vec![Column::whole(format!("Predicted {other}")), Column::whole(format!("Predicted {focal}")), Column::new("Percent right")];
    let lines = vec![
        row(format!("{y}: {other}"), [right_not as f64, false_yes as f64, 100.0 * share(right_not, right_not + false_yes)]),
        row(format!("{y}: {focal}"), [false_not as f64, right_yes as f64, 100.0 * share(right_yes, false_not + right_yes)]),
        row("All", [(right_not + false_not) as f64, (false_yes + right_yes) as f64, 100.0 * share(right_not + right_yes, l.rows)]),
    ];
    s.tables.push(table("Real and predicted outcomes", "Real outcome", columns, lines));
    let lines = vec![
        row("Accuracy: right of all", [share(right_not + right_yes, l.rows)]),
        row(format!("Sensitivity: right of all that are {focal}"), [share(right_yes, false_not + right_yes)]),
        row(format!("Specificity: right of all that are {other}"), [share(right_not, right_not + false_yes)]),
        row(format!("Precision: right of all predicted to be {focal}"), [share(right_yes, false_yes + right_yes)]),
    ];
    s.tables.push(table("How good the predictions are", "Measure", vec![Column::new("Value")], lines));
    let line = |at: usize, name: &str| Trace::new(name, l.cutoffs.iter().map(|c| [c[0], c[at]]).collect());
    let mut precision = line(4, "Precision");
    precision.dashed = true;
    s.charts.push(Chart::Plot {
        title: "How the cutoff changes them".into(),
        across: format!("Probability from which {focal} is predicted"),
        up: "Share that is right".into(),
        dots: Vec::new(),
        lines: vec![line(1, "Accuracy"), line(2, "Sensitivity"), line(3, "Specificity"), precision],
    });
    for (counts, name) in l.spread.iter().zip(&l.outcomes) {
        s.charts.push(Chart::Spread { title: format!("Rows that are {name}"), across: format!("Predicted probability of {focal}"), range: [0.0, 1.0], counts: counts.clone(), normal: None });
    }
    sections.push(s);

    let mut s = section(
        QUALITY,
        "ROC curve",
        &format!(
            "How well the probabilities tell {focal} from {other}, whatever the cutoff. The area under the curve (AUC) is 0.5 if they say nothing, and 1 if they are always right. From 0.7 it is acceptable, from 0.8 good."
        ),
    );
    let [area, error] = l.auc;
    let far = mimamsa_stats::normal_quantile(1.0 - how.level / 2.0) * error;
    let columns = [Column::new("AUC"), Column::new("Standard error")].into_iter().chain(ends(how.level, false)).collect();
    s.tables.push(table("Area under the curve", "Result", columns, vec![row("AUC", [area, error, (area - far).max(0.0), (area + far).min(1.0)])]));
    s.charts.push(Chart::Plot {
        title: "ROC curve".into(),
        across: format!("Share of {other} that is taken for {focal} (1 − specificity)"),
        up: "Sensitivity".into(),
        dots: Vec::new(),
        lines: vec![Trace::new(format!("AUC {}", number(area, 3)), l.roc.clone()), Trace::dashed("By chance", vec![[0.0, 0.0], [1.0, 1.0]])],
    });
    sections.push(s);
    sections.push(collinearity(&l.terms, &l.vif));

    let mut s = settings(
        about,
        l.rows,
        vec![
            ("Dependent variable", y.clone()),
            ("Value that is explained", focal.clone()),
            ("Compared with", other.clone()),
            ("Independent variables", listed(&how.independent)),
            ("Categories", listed(&how.categories)),
            ("Intercept", if how.intercept { "Yes" } else { "No" }.into()),
            ("Cutoff", mimamsa_data::short(how.cutoff)),
            ("Test", tails(how.one_tailed)),
            ("Significance level", mimamsa_data::short(how.level)),
            ("Most iterations", mimamsa_data::grouped(how.iterations as usize)),
            ("Stops at a change below", power_of_ten(how.stop)),
        ],
    );
    let columns = vec![Column::new("Value")];
    let lines = vec![row("Iterations", [f64::from(l.rounds)]), row("Last change of the log-likelihood", [l.change])];
    s.tables.push(table("Estimation", "Result", columns, lines));
    sections.push(s);

    let mut notes = Vec::new();
    notes.extend(lacking(l.rows, l.left_out));
    if l.separated {
        notes.push("Some variables tell the outcomes apart perfectly, or nearly so. Then their coefficients grow without end, and neither they nor their p values mean anything. Leave them out, or combine their values.".into());
    } else if !l.converged {
        notes.push("The coefficients hadn't settled after the last iteration. Allow more iterations, or look for variables that say nearly the same.".into());
    }
    let few = l.counts[0].min(l.counts[1]);
    if few < 10 * k {
        notes.push(format!("Only {} the less frequent outcome. Ten or more for each variable are usually asked for.", mimamsa_data::count(few, "row has", "rows have")));
    }
    let of_terms = || l.coefficients[first..].iter();
    let marks = Marks {
        constructs: vec![on_last("Cox and Snell's R-square", k, snell), on_last("Nagelkerke's R-square", k, nagelkerke), on_last("McFadden's R-square", k, mcfadden)],
        paths: vec![
            on_paths("Coefficients and p values", of_terms().map(|c| c.value), Some(of_terms().map(|c| c.p).collect())),
            on_paths("Odds ratios", of_terms().map(|c| c.value.exp()), None),
            on_paths("Coefficients", of_terms().map(|c| c.value), None),
            on_paths("P values", of_terms().map(|c| c.p), None),
            on_paths("VIF", l.vif.iter().copied(), None),
        ],
        ..Marks::default()
    };
    Report { model: picture(y, &l.terms), marks, ..findings(about, "Logistic regression", format!("Logistic regression of {y}"), notes, sections) }
}
