//! What PLS-SEM and its bootstrap found, in the tables that SmartPLS's reports
//! have as well.

use mimamsa_data::{count, grouped};
use mimamsa_model::{Measurement, Model};
use mimamsa_stats::{Bootstrap, Bootstrapped, Conditional, Estimate, Explained, Fit, Hold, Indexed, Mat, Moderated, Part, Plan, Pls, Sample, Scheme, Tested, Units, normality, scores};

use crate::parts::{
    About, Judged, LARGE, QUALITY, RESULTS, algorithm, at_places, bars, details, drawing, finished, held, indicators, mark, method, missing, normal, on_paths, power_of_ten, row, section, table,
};
use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Rule, Section, Table};

/// Everything that tables are made from.
pub(crate) struct Made<'a> {
    pub plan: &'a Plan,
    pub model: &'a Model,
    pub e: &'a Estimate,
}

impl Made<'_> {
    pub fn arrow(&self, from: usize, to: usize) -> String {
        format!("{} → {}", self.plan.node(from), self.plan.names[to])
    }

    /// All paths, as node and construct.
    pub fn paths(&self) -> Vec<(usize, usize)> {
        self.plan.before.iter().enumerate().flat_map(|(to, before)| before.iter().map(move |from| (*from, to))).collect()
    }

    /// From where effects lead to where, in one or several steps.
    pub fn reached(&self, only_indirect: bool) -> Vec<(usize, usize)> {
        let mut found = vec![Vec::new(); self.plan.nodes() - self.plan.copulas.len()];
        for &to in &self.plan.order {
            for (from, found) in found.iter_mut().enumerate() {
                let before = &self.plan.before[to];
                let over = before.iter().any(|b| *b < self.plan.constructs() && found.iter().any(|(t, _)| t == b));
                if over || before.contains(&from) {
                    found.push((to, over));
                }
            }
        }
        let mut all: Vec<(usize, usize)> = found.iter().enumerate().flat_map(|(from, to)| to.iter().filter(|(_, over)| *over || !only_indirect).map(move |(to, _)| (from, *to))).collect();
        all.sort_unstable();
        all
    }

    pub fn chain(&self, at: usize) -> String {
        self.plan.chains[at].iter().map(|n| self.plan.node(*n)).collect::<Vec<_>>().join(" → ")
    }

    /// Each indicator with its construct, as an arrow in the direction of the model.
    pub fn arms(&self) -> Vec<String> {
        let of = |c: usize| {
            let sign = if self.plan.reflective[c] { "←" } else { "→" };
            self.plan.items[c].iter().map(move |v| format!("{} {sign} {}", self.plan.variables[*v], self.plan.names[c]))
        };
        (0..self.plan.constructs()).flat_map(of).collect()
    }

    /// A table of nodes and constructs, such as all paths. Empty where there is nothing.
    pub fn square(&self, title: &str, from: &[usize], to: &[usize], rule: Option<Rule>, of: impl Fn(usize, usize) -> Option<f64>) -> Option<Table> {
        if from.is_empty() || to.is_empty() || from.len() > LARGE || to.len() > LARGE {
            return None;
        }
        let columns = to.iter().map(|t| Column { title: self.plan.names[*t].clone(), rule, whole: false }).collect();
        let rows = from.iter().map(|f| Row { name: self.plan.node(*f).into_owned(), cells: to.iter().map(|t| of(*f, *t).and_then(Cell::number)).collect() }).collect();
        Some(table(title, "From", columns, rows))
    }

    pub fn effects(&self, title: &str, pairs: &[(usize, usize)], of: &Mat) -> Option<Table> {
        let nodes: Vec<usize> = (0..self.plan.nodes()).filter(|n| pairs.iter().any(|(from, _)| from == n)).collect();
        let reached: Vec<usize> = (0..self.plan.constructs()).filter(|c| pairs.iter().any(|(_, to)| to == c)).collect();
        self.square(title, &nodes, &reached, None, |from, to| pairs.contains(&(from, to)).then(|| of[(from, to)]))
    }

    /// Below the diagonal only, as both halves say the same.
    pub fn half(&self, title: &str, rule: Option<Rule>, diagonal: Option<&dyn Fn(usize) -> f64>, of: &Mat, which: &[usize]) -> Option<Table> {
        let mut t = self.square(title, which, which, rule, |a, b| match a.cmp(&b) {
            std::cmp::Ordering::Greater => Some(of[(a, b)]),
            std::cmp::Ordering::Equal => diagonal.map(|d| d(a)),
            std::cmp::Ordering::Less => None,
        })?;
        t.of = "Construct".into();
        Some(t)
    }

    /// Products and what moderates what, in words.
    pub fn slope(&self, at: usize) -> String {
        let m = &self.plan.moderated[at];
        if m.from == m.moderator { self.arrow(m.from, m.to) } else { format!("{}, moderated by {}", self.arrow(m.from, m.to), self.plan.names[m.moderator]) }
    }

    /// The names of `Estimate::slopes`, one after the other.
    pub fn slopes(&self) -> Vec<String> {
        let each = |(i, m): (usize, &Moderated)| self.plan.holds[m.moderator].iter().map(|h| format!("{}, at {}", self.slope(i), h.name())).collect::<Vec<_>>();
        self.plan.moderated.iter().enumerate().flat_map(each).collect()
    }

    /// The ways that depend on moderators, for every mix of their values: the
    /// name of each, and with the last moderator left out.
    pub fn conditional(&self) -> Vec<(String, String)> {
        let of = |c: &Conditional| {
            let one = |mix: &Vec<Hold>| {
                let (chain, all) = (self.chain(c.chain), c.moderators.iter().zip(mix).map(|(m, h)| format!("{} at {}", self.plan.names[*m], level(h))).collect::<Vec<_>>());
                let (last, others) = (&self.plan.names[c.moderators[all.len() - 1]], &all[..all.len() - 1]);
                let with = if others.is_empty() { String::new() } else { format!(", with {}", others.join(", ")) };
                (format!("{chain}, with {}", all.join(", ")), format!("{chain}, moderated by {last}{with}"))
            };
            c.mixes.iter().map(one).collect::<Vec<_>>()
        };
        self.plan.conditional.iter().flat_map(of).collect()
    }

    /// The names of `Plan::indices`.
    pub fn indices(&self) -> Vec<String> {
        let name = |c: &usize| self.plan.names[*c].as_str();
        let one = |i: &Indexed| {
            let held = i.held.as_ref().map(|(m, h)| format!(", with {} at {}", name(m), level(h)));
            format!("{}, by {}{}", self.chain(i.chain), i.by.iter().map(name).collect::<Vec<_>>().join(" × "), held.unwrap_or_default())
        };
        self.plan.indices.iter().map(one).collect()
    }

    /// Where the numbers of paths belong on the picture of the model.
    pub fn on_paths(&self, of: impl Fn(usize, usize) -> f64) -> Vec<Option<f64>> {
        on_paths(self.model, self.plan, of)
    }
}

/// What PLS-SEM found, or GSCA, which has a fit of its own.
#[allow(clippy::too_many_arguments)]
pub fn pls_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, e: &Estimate, fits: &[Fit; 2], whole: Option<&Explained>) -> Report {
    let m = Made { plan, model, e };
    let count_of = plan.constructs();
    let everyone: Vec<usize> = (0..count_of).collect();
    let explained: Vec<usize> = (0..count_of).filter(|c| plan.is_explained(*c)).collect();
    let factors: Vec<usize> = (0..count_of).filter(|c| plan.reflective[*c]).collect();
    let paths = m.paths();
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Path coefficients",
        match how.units {
            Units::Standardized => "How much a construct changes, in standard deviations, when the one before the arrow goes up by one standard deviation and the others stay as they are.",
            _ => "How much a construct changes, in the units of its indicators, when the one before the arrow goes up by 1 and the others stay as they are.",
        },
    );
    s.tables.push(table("Path coefficients", "Path", vec![Column::new("Path coefficient")], paths.iter().map(|(f, t)| row(m.arrow(*f, *t), [e.path(plan, *f, *t)])).collect()));
    let with_paths = Mat::from_fn(plan.nodes(), count_of, |from, to| e.path(plan, from, to));
    s.tables.extend(m.effects("As a matrix", &paths, &with_paths));
    if how.units == Units::Unstandardized || !plan.products.is_empty() {
        s.tables.push(table("Intercepts", "Construct", vec![Column::new("Intercept")], explained.iter().map(|c| row(&plan.names[*c], [e.intercepts[*c]])).collect()));
    }
    s.charts.push(bars("Path coefficients", paths.iter().map(|(f, t)| (m.arrow(*f, *t), e.path(plan, *f, *t))), None));
    sections.push(s);

    let over = m.reached(true);
    if !over.is_empty() {
        let mut s = section(
            RESULTS,
            "Indirect effects",
            "Effects that pass through other constructs. A specific indirect effect is the product of the paths along one way. The total adds up all ways from one construct to another.",
        );
        s.tables.push(table("Specific indirect effects", "Way", vec![Column::new("Specific indirect effect")], (0..plan.chains.len()).map(|i| row(m.chain(i), [e.specific[i]])).collect()));
        s.tables.push(table("Total indirect effects", "From and to", vec![Column::new("Total indirect effect")], over.iter().map(|(f, t)| row(m.arrow(*f, *t), [e.indirect[(*f, *t)]])).collect()));
        s.charts.push(bars("Specific indirect effects", (0..plan.chains.len()).map(|i| (m.chain(i), e.specific[i])), None));
        sections.push(s);
    }
    let all = m.reached(false);
    let mut s = section(RESULTS, "Total effects", "The path between two constructs and all indirect effects together.");
    s.tables.push(table("Total effects", "From and to", vec![Column::new("Total effect")], all.iter().map(|(f, t)| row(m.arrow(*f, *t), [e.total[(*f, *t)]])).collect()));
    s.tables.extend(m.effects("As a matrix", &all, &e.total));
    s.charts.push(bars("Total effects", all.iter().map(|(f, t)| (m.arrow(*f, *t), e.total[(*f, *t)])), None));
    sections.push(s);

    if !(plan.moderated.is_empty() && plan.conditional.is_empty()) {
        sections.push(slopes(&m, how));
    }
    if !plan.indices.is_empty() {
        let mut s = section(RESULTS, INDEX.0, INDEX.1);
        s.tables.push(table(INDEX.0, "Way", vec![Column::new("Index")], m.indices().into_iter().zip(&e.indices).map(|(name, v)| row(name, [*v])).collect()));
        sections.push(s);
    }

    sections.extend(higher(&m));
    sections.extend(copulas(&m, sample, how));

    let arms = m.arms();
    let (loadings, weights) = (e.loadings.concat(), e.weights.concat());
    let rules: Vec<bool> = plan.items.iter().enumerate().flat_map(|(c, items)| vec![plan.reflective[c]; items.len()]).collect();
    let mut s = section(
        RESULTS,
        "Outer loadings",
        "How strongly each indicator goes together with its construct: the correlation of the two. From 0.70 on, the construct explains about half of what the indicator says. This matters for reflective constructs.",
    );
    let split = |reflective: bool, values: &[f64]| -> Vec<Row> { arms.iter().zip(values).zip(&rules).filter(|(_, r)| **r == reflective).map(|((name, v), _)| row(name, [*v])).collect() };
    for (reflective, title, column) in [(true, "Reflective indicators", Column::with("Outer loading", Rule::Loading)), (false, "Formative indicators", Column::new("Outer loading"))] {
        let rows = split(reflective, &loadings);
        if !rows.is_empty() {
            s.tables.push(table(title, "Indicator", vec![column], rows));
        }
    }
    s.charts.push(bars("Outer loadings of reflective indicators", arms.iter().cloned().zip(loadings.iter().copied()).zip(&rules).filter(|(_, r)| **r).map(|(b, _)| b), Some(Rule::Loading)));
    sections.push(s);

    let mut s = section(RESULTS, "Outer weights", "How much each indicator adds to its construct's score. This matters for formative constructs.");
    s.tables.push(table("Outer weights", "Indicator", vec![Column::new("Outer weight")], arms.iter().zip(&weights).map(|(name, v)| row(name, [*v])).collect()));
    s.charts.push(bars("Outer weights", arms.iter().cloned().zip(weights.iter().copied()), None));
    sections.push(s);

    let mut s = section(RESULTS, "Constructs", "How the constructs go together, and their scores.");
    s.tables.extend(m.half("Correlations", None, Some(&|_| 1.0), &e.correlations, &everyone));
    s.tables.push(table("Scores", "Construct", vec![Column::new("Mean"), Column::new("Standard deviation")], everyone.iter().map(|c| row(&plan.names[*c], [e.means[*c], e.deviations[*c]])).collect()));
    sections.push(s);

    let mut s = section(QUALITY, "R-square", "How much of a construct's variance the constructs that lead to it explain. The adjusted one takes into account how many there are.");
    s.tables.push(table(
        "R-square",
        "Construct",
        vec![Column::new("R-square"), Column::new("R-square adjusted")],
        explained.iter().map(|c| row(&plan.names[*c], [e.r2[*c], e.r2_adjusted[*c]])).collect(),
    ));
    s.charts.push(bars("R-square", explained.iter().map(|c| (plan.names[*c].clone(), e.r2[*c])), None));
    sections.push(s);

    let mut s = section(
        QUALITY,
        "f-square",
        "How much a path adds to the explained variance. 0.02 is a small effect, 0.15 a medium one and 0.35 a large one. For moderators, 0.005, 0.01 and 0.025 count as small, medium and large.",
    );
    let each = |of: &[Vec<f64>]| paths.iter().map(|(f, t)| plan.before[*t].iter().position(|b| b == f).map_or(f64::NAN, |at| of[*t][at])).collect::<Vec<f64>>();
    let (f2, vif) = (each(&e.f2), each(&e.vif));
    s.tables.push(table("f-square", "Path", vec![Column::with("f-square", Rule::F2)], paths.iter().zip(&f2).map(|((f, t), v)| row(m.arrow(*f, *t), [*v])).collect()));
    s.charts.push(bars("f-square", paths.iter().zip(&f2).map(|((f, t), v)| (m.arrow(*f, *t), *v)), Some(Rule::F2)));
    sections.push(s);

    if !factors.is_empty() {
        let mut s = section(
            QUALITY,
            "Reliability and validity",
            "Whether the indicators of each reflective construct measure the same thing. Alpha and composite reliability should be 0.70 or more, and not much above 0.95. AVE is the part of the indicators' variance that the construct explains.",
        );
        let columns = [
            ("Cronbach's alpha", Rule::Reliability, &e.alpha),
            ("Composite reliability (rho_a)", Rule::Reliability, &e.rho_a),
            ("Composite reliability (rho_c)", Rule::Reliability, &e.rho_c),
            ("Average variance extracted (AVE)", Rule::Ave, &e.ave),
        ];
        // rho_a is only right for the weights of PLS-SEM.
        let columns: Vec<_> = columns.into_iter().filter(|(.., v)| factors.iter().any(|c| v[*c].is_finite())).collect();
        let rows = factors.iter().map(|c| row(&plan.names[*c], columns.iter().map(|(.., v)| v[*c]))).collect();
        s.tables.push(table("Reliability and validity", "Construct", columns.iter().map(|(title, rule, _)| Column::with(*title, *rule)).collect(), rows));
        s.charts.extend(columns.iter().map(|(title, rule, v)| bars(title, factors.iter().map(|c| (plan.names[*c].clone(), v[*c])), Some(*rule))));
        sections.push(s);
    }

    let mut s = section(
        QUALITY,
        "Discriminant validity",
        "Whether constructs differ from each other. The heterotrait-monotrait ratio (HTMT) should be 0.85 or less, or 0.90 for constructs that are alike. By Fornell and Larcker, the square root of AVE, on the diagonal, should be more than the correlations beside and below it. By the cross loadings, each indicator should go together best with its own construct. A congruence coefficient close to 1 says that two constructs go together with all constructs in the same way, so that they may be the same thing.",
    );
    if factors.len() > 1 {
        s.tables.extend(m.half("Heterotrait-monotrait ratio (HTMT)", Some(Rule::Htmt), None, &e.htmt, &factors));
        let pairs: Vec<(String, f64)> =
            factors.iter().flat_map(|a| factors.iter().filter(move |b| *b < a).map(move |b| (*a, *b))).map(|(a, b)| (format!("{} ↔ {}", plan.names[a], plan.names[b]), e.htmt[(a, b)])).collect();
        s.tables.push(table("HTMT as a list", "Constructs", vec![Column::with("HTMT", Rule::Htmt)], pairs.iter().map(|(name, v)| row(name, [*v])).collect()));
        s.charts.push(bars("Heterotrait-monotrait ratio (HTMT)", pairs, Some(Rule::Htmt)));
    }
    s.tables.extend(m.half("Fornell-Larcker criterion", None, Some(&|c| e.ave[c].sqrt()), &e.correlations, &everyone));
    if count_of > 2 {
        s.tables.extend(m.half("Congruence coefficient", None, None, &e.congruence, &everyone));
    }
    if plan.variables.len() * count_of <= 4000 {
        let columns = plan.names.iter().map(Column::new).collect();
        s.tables.push(table("Cross loadings", "Indicator", columns, plan.variables.iter().enumerate().map(|(v, name)| row(name, (0..count_of).map(|c| e.cross[(v, c)]))).collect()));
    }
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Collinearity (VIF)",
        "Whether predictors say nearly the same, so that their effects can't be told apart well. The variance inflation factor should be 3 or less, and 5 at most.",
    );
    s.tables.push(table("Inner model", "Path", vec![Column::with("VIF", Rule::Vif)], paths.iter().zip(&vif).map(|((f, t), v)| row(m.arrow(*f, *t), [*v])).collect()));
    s.tables.push(table("Outer model", "Indicator", vec![Column::with("VIF", Rule::Vif)], arms.iter().zip(e.item_vif.concat()).map(|(name, v)| row(name, [v])).collect()));
    sections.push(s);

    let mut s = whole.map(fit_of_gsca).unwrap_or_else(|| {
        let mut s = section(
        QUALITY,
        "Model fit",
        "How close the correlations that the model implies are to those in the data. An SRMR below 0.08 counts as a good fit, and an NFI above 0.90. Bootstrapping with all results tests SRMR, d_ULS and d_G. In the saturated model, all constructs go together freely. The GoF index can't tell right models from wrong ones, and only helps to compare groups.",
    );
    let fit = |name: &str, of: fn(&Fit) -> f64| row(name, [of(&fits[0]), of(&fits[1])]);
    let rows = vec![fit("SRMR", |f| f.srmr), fit("d_ULS", |f| f.d_uls), fit("d_G", |f| f.d_g), fit("Chi-square", |f| f.chi2), fit("NFI", |f| f.nfi)];
    s.tables.push(table("Model fit", "Measure", vec![Column::new("Saturated model"), Column::new("Estimated model")], rows));
    if e.gof(plan).is_finite() {
        s.tables.push(table("Goodness of fit index", "Measure", vec![Column::new("Estimated model")], vec![row("GoF", [e.gof(plan)])]));
    }
        s
    });
    if !plan.products.is_empty() {
        s.about += " Moderators and quadratic effects are left out.";
    }
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Model selection",
        "To compare models for the same construct and data. The model with the lower BIC is the better one. \"Compare two models\" also tests which one predicts better.",
    );
    s.tables.push(table("Model selection", "Construct", vec![Column::new("BIC")], explained.iter().map(|c| row(&plan.names[*c], [e.bic[*c]])).collect()));
    sections.push(s);
    if how.units == Units::Standardized && !paths.is_empty() {
        sections.push(rows_needed(&m, sample));
    }

    let mut settings = algorithm(how);
    settings.extend([("Most iterations", grouped(how.iterations as usize)), ("Stop criterion", power_of_ten(how.stop)), ("Iterations needed", grouped(e.iterations as usize))]);
    sections.push(details(about, sample, settings));
    sections.push(indicators(&plan.variables, sample));

    let mut notes = Vec::new();
    if !e.settled {
        notes.push(format!(
            "The weights still changed after {}, so these results are not final. Allow more iterations, or change the model.",
            count(how.iterations as usize, "iteration", "iterations")
        ));
    }
    notes.extend(explained_by_parts(&m));
    if how.consistent && !plan.products.is_empty() {
        notes.push("The products of constructs themselves are not corrected for measurement error.".into());
    }
    if let Some(weight) = &how.weight {
        notes.push(format!("Rows count as much as {weight} says (weighted PLS)."));
    }
    if how.consistent && loadings.iter().any(|l| l.abs() > 1.0) {
        notes.push("An outer loading is above 1, which can't be. Consistent PLS may not suit this model or data.".into());
    }
    if plan.more_chains {
        notes.push(format!("There are more than {} indirect ways. Only these are listed one by one.", grouped(plan.chains.len())));
    }
    notes.extend(unmixed(plan));
    notes.extend(missing(sample));

    let by_kind = |loading: bool| loadings.iter().zip(&weights).zip(&rules).map(|((l, w), r)| if *r == loading { *l } else { *w }).collect::<Vec<_>>();
    let marks = Marks {
        constructs: vec![mark("R-square", &e.r2), mark("R-square adjusted", &e.r2_adjusted), mark("AVE", &e.ave), mark("Cronbach's alpha", &e.alpha), mark("rho_a", &e.rho_a), mark("rho_c", &e.rho_c)],
        paths: vec![
            Mark { name: "Path coefficients".into(), values: m.on_paths(|f, t| e.path(plan, f, t)), beside: None },
            Mark { name: "f-square".into(), values: m.on_paths(|f, t| plan.before[t].iter().position(|b| *b == f).map_or(f64::NAN, |at| e.f2[t][at])), beside: None },
            Mark { name: "Total effects".into(), values: m.on_paths(|f, t| e.total[(f, t)]), beside: None },
        ],
        indicators: vec![mark("Loadings or weights", &by_kind(true)), mark("Outer loadings", &loadings), mark("Outer weights", &weights)],
        ..Marks::default()
    };
    finished(about, model, method(how), notes, marks, sections)
}

fn fit_of_gsca(whole: &Explained) -> Section {
    let mut s = section(
        QUALITY,
        "Model fit",
        "FIT says how much of the variance of all indicators and constructs the model explains, which is what GSCA makes as large as it can. AFIT takes into account how many numbers that needs: of two models, the one with the higher AFIT is better. With more than 100 rows, a GFI of 0.93 or more and an SRMR of 0.08 or less count as a good fit.",
    );
    let rows = [
        ("FIT", whole.all),
        ("Adjusted FIT (AFIT)", whole.adjusted),
        ("FIT of the indicators (FIT_M)", whole.indicators),
        ("FIT of the constructs (FIT_S)", whole.constructs),
        ("GFI", whole.gfi),
        ("SRMR", whole.srmr),
    ];
    s.tables.push(table("Model fit", "Measure", vec![Column::new("Value")], rows.into_iter().map(|(name, v)| row(name, [v])).collect()));
    s
}

/// How many rows it takes to find a path of this size in 80 of 100 samples, at
/// a significance level of 5% (inverse square root method of Kock and Hadaya).
pub fn rows_for(path: f64) -> f64 {
    (2.486 / path.abs()).powi(2).ceil()
}

fn rows_needed(m: &Made, sample: &Sample) -> Section {
    let mut s = section(
        QUALITY,
        "Sample size",
        "How many rows it takes to find a path of this size in 80 of 100 studies, at a significance level of 5% (Kock and Hadaya's inverse square root method). Paths near zero need very many, so look at those that matter for your question. This says nothing about whether the sample stands for everyone it should.",
    );
    let paths: Vec<(String, f64)> = m.paths().iter().filter(|(from, _)| *from < m.plan.constructs() + m.plan.products.len()).map(|(f, t)| (m.arrow(*f, *t), m.e.path(m.plan, *f, *t))).collect();
    let text = |needed: f64| Cell::text(if needed <= sample.cases as f64 { "Yes" } else { "No" });
    let rows = paths.iter().map(|(name, path)| Row { name: name.clone(), cells: vec![Cell::number(*path), Cell::number(rows_for(*path)), text(rows_for(*path))] });
    s.tables.push(table("Rows needed", "Path", vec![Column::new("Path coefficient"), Column::whole("Rows needed"), Column::new("Enough rows")], rows.collect()));
    if let Some((name, path)) = paths.iter().filter(|(_, p)| p.is_finite()).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) {
        let all = vec![
            Row { name: "Technically required sample size".into(), cells: vec![Cell::number(rows_for(*path)), Cell::text(format!("For the smallest path, {name}"))] },
            Row { name: "Rows used".into(), cells: vec![Cell::number(sample.cases as f64), None] },
        ];
        s.tables.push(table("For all paths", "Number", vec![Column::whole("Rows"), Column::new("Note")], all));
    }
    s
}

/// Constructs that are measured by other constructs.
/// What a formative construct of higher order hides from the paths to it.
fn explained_by_parts(m: &Made) -> Option<String> {
    let parts = |c: usize| m.model.lower_of(&m.plan.names[c]);
    let hidden = |c: &usize| !m.plan.reflective[*c] && !parts(*c).is_empty() && m.plan.before[*c].iter().any(|b| !parts(*c).contains(&m.plan.names[*b]));
    let all: Vec<&str> = (0..m.plan.constructs()).filter(hidden).map(|c| m.plan.names[c].as_str()).collect();
    let them = mimamsa_data::listed(&all);
    (!all.is_empty()).then(|| format!("The parts of {them} explain it completely, so other paths to it are near zero whatever is true. Make two stages to see them."))
}

fn higher(m: &Made) -> Option<Section> {
    let (plan, e) = (m.plan, m.e);
    let all: Vec<(usize, Vec<usize>)> = (0..plan.constructs())
        .filter_map(|c| {
            let lower: Vec<usize> = m.model.lower_of(&plan.names[c]).iter().filter_map(|name| plan.names.iter().position(|n| n == name)).collect();
            (!lower.is_empty()).then_some((c, lower))
        })
        .collect();
    if all.is_empty() {
        return None;
    }
    let mut s = section(
        RESULTS,
        "Higher-order constructs",
        "How the constructs of lower order go together with those that they are parts of. These paths are to be read as loadings where the higher-order construct is reflective, and as weights where it is formative. Discriminant validity doesn't matter between the two, as they share their indicators.",
    );
    let name = |c: usize| plan.names[c].clone();
    let rows = all.iter().flat_map(|(c, lower)| {
        lower.iter().map(move |l| {
            let (arrow, path) = if plan.before[*l].contains(c) { (m.arrow(*c, *l), e.path(plan, *c, *l)) } else { (m.arrow(*l, *c), e.path(plan, *l, *c)) };
            Row { name: arrow, cells: vec![Cell::number(path), Cell::number(e.correlations[(*c, *l)]), Cell::text(if plan.reflective[*c] { "Loading" } else { "Weight" })] }
        })
    });
    s.tables.push(table("Parts of higher-order constructs", "Path", vec![Column::new("Path coefficient"), Column::new("Correlation"), Column::new("To be read as")], rows.collect()));
    // The constructs of lower order are the indicators here.
    let rows: Vec<Row> = all
        .iter()
        .filter(|(c, _)| plan.reflective[*c])
        .map(|(c, lower)| {
            let (k, loadings) = (lower.len() as f64, lower.iter().map(|l| e.correlations[(*c, *l)]));
            let (sum, squares) = loadings.fold((0.0, 0.0), |(sum, squares), l| (sum + l, squares + l * l));
            let between: f64 = lower.iter().flat_map(|a| lower.iter().filter(move |b| a != *b).map(move |b| (*a, *b))).map(|(a, b)| e.correlations[(a, b)]).sum();
            row(name(*c), [k / (k - 1.0) * (1.0 - k / (k + between)), sum * sum / (sum * sum + k - squares), squares / k])
        })
        .collect();
    if !rows.is_empty() {
        let columns =
            vec![Column::with("Cronbach's alpha", Rule::Reliability), Column::with("Composite reliability (rho_c)", Rule::Reliability), Column::with("Average variance extracted (AVE)", Rule::Ave)];
        s.tables.push(table("Reliability and validity", "Construct", columns, rows));
    }
    Some(s)
}

/// Above this many rows, any score is found not to be normally distributed.
const NORMAL: usize = 100_000;

/// What tells whether causes that the model lacks are behind a path.
fn copulas(m: &Made, sample: &Sample, how: &Pls) -> Option<Section> {
    let plan = m.plan;
    let before: Vec<usize> = (0..plan.constructs()).filter(|c| plan.before.iter().any(|b| b.contains(c))).collect();
    if before.is_empty() || !sample.has_rows() || (plan.copulas.is_empty() && sample.cases > NORMAL) {
        return None;
    }
    let scores = scores(plan, sample, how.units, m.e).ok()?;
    let mut s = section(
        RESULTS,
        "Endogeneity",
        "Whether a path may be distorted by causes that it shares with what it leads to, and that the model lacks. Gaussian copulas stand for such causes. They only work for a construct whose scores are not normally distributed: its p value has to be low here. Then test the copula with bootstrapping. If it is significant, the path without it can't be trusted; if not, take the copulas out again.",
    );
    if !plan.copulas.is_empty() {
        let first = plan.constructs() + plan.products.len();
        let rows = plan.copulas.iter().enumerate().map(|(i, c)| row(m.arrow(c.from, c.to), [m.e.path(plan, c.from, c.to), m.e.path(plan, first + i, c.to)]));
        s.tables.push(table("Gaussian copulas", "Path", vec![Column::new("Path coefficient"), Column::new("Copula")], rows.collect()));
    }
    s.tables.push(normal("Are the scores normally distributed?", "Construct", before.iter().map(|c| (plan.names[*c].clone(), normality(&scores[*c])))));
    Some(s)
}

/// The title of the index of moderated mediation, and what it says.
const INDEX: (&str, &str) = (
    "Index of moderated mediation",
    "By how much an indirect effect changes if its moderator rises by one, which is one standard deviation if results are standardized (Hayes). Only for ways on which a single path is moderated. With two moderators that also change each other, there is an index for both together (moderated moderated mediation), and one for each of them while the other is low, average or high (conditional moderated mediation).",
);

/// Where a moderator is held, in words.
fn level(hold: &Hold) -> String {
    if *hold == Hold::Deviations(0.0) { "its mean".into() } else { hold.name() }
}

/// Says that not all ways that depend on moderators are listed.
pub(crate) fn unmixed(plan: &Plan) -> Option<String> {
    plan.more_conditional.then(|| "Some indirect effects depend on too many moderators, or there are too many of them, to list their conditional indirect effects.".into())
}

pub(crate) const SLOPES: &str = "How strong a path is while its moderator is one standard deviation below its mean, at its mean, and one above. A moderator with only two answers, such as yes and no, is at these instead. Lines that aren't parallel show moderation. For a quadratic effect, it is how steep the curve is at these values of the construct itself.";

fn slopes(m: &Made, how: &Pls) -> Section {
    let (plan, e) = (m.plan, m.e);
    let mut s = section(RESULTS, "Simple slopes", SLOPES);
    let places = |moderator: usize| plan.holds[moderator].clone();
    s.tables.extend(at_places("Conditional direct effects", "Path", plan.moderated.iter().enumerate().map(|(i, one)| (row(m.slope(i), e.slopes[i].iter().copied()), places(one.moderator)))));
    // The last moderator changes from column to column, others from row to row.
    let mut names = m.conditional().into_iter();
    let mut rows = Vec::new();
    for (one, effects) in plan.conditional.iter().zip(&e.conditional) {
        let places = one.moderators.last().map(|m| places(*m)).unwrap_or_default();
        for effects in effects.chunks(places.len().max(1)) {
            let name = names.by_ref().take(effects.len()).last().map(|(_, name)| name);
            rows.push((row(name.unwrap_or_default(), effects.iter().copied()), places.clone()));
        }
    }
    s.tables.extend(at_places("Conditional indirect effects", "Way", rows));
    for (i, one) in plan.moderated.iter().enumerate().filter(|(_, one)| one.from != one.moderator) {
        let (x, w) = (one.from, one.moderator);
        let ends = [e.held[x][0], e.held[x][e.held[x].len() - 1]];
        // All others are at their means.
        let line = |at: &f64| {
            let mut scores = e.means.clone();
            scores[w] = *at;
            ends.map(|v| {
                scores[x] = v;
                [v, e.expected(plan, one.to, &scores)]
            })
        };
        let unit = if how.units == Units::Standardized { ", in standard deviations" } else { "" };
        let lines: Vec<_> = e.held[w].iter().map(line).collect();
        // What isn't a number can't be drawn, or saved.
        if lines.as_flattened().as_flattened().iter().any(|v| !v.is_finite()) {
            continue;
        }
        s.charts.push(Chart::Slopes {
            title: m.slope(i),
            across: format!("{}{unit}", plan.names[x]),
            up: format!("{}{unit}", plan.names[one.to]),
            names: plan.holds[w].iter().map(|h| held(&plan.names[w], h)).collect(),
            lines,
        });
    }
    s
}

/// What the bootstrap found.
#[allow(clippy::too_many_arguments)]
pub fn bootstrap_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, settings: &Bootstrap, e: &Estimate, b: &Bootstrapped) -> Report {
    let m = Made { plan, model, e };
    let count_of = plan.constructs();
    let judged = Judged::new(settings, b);
    let mut sections = Vec::new();
    let pair = |(from, to): &(usize, usize)| m.arrow(*from, *to);
    // Of a table from nodes to constructs, only these places.
    let places =
        |part: Part, pairs: &[(usize, usize)]| -> Vec<(String, &Tested)> { pairs.iter().filter_map(|(from, to)| Some((pair(&(*from, *to)), b.part(part)?.get(from * count_of + to)?))).collect() };

    let paths: Vec<String> = m.paths().iter().map(pair).collect();
    let mut s = section(
        RESULTS,
        "Path coefficients",
        "Whether each path differs from zero by more than chance. It does if its p value is at most the significance level, and then its confidence interval doesn't hold zero either.",
    );
    judged.add(&mut s, "Path coefficients", "Path", &judged.named(Part::Paths, &paths), true);
    sections.push(s);
    let over = m.reached(true);
    if !over.is_empty() {
        let mut s = section(RESULTS, "Indirect effects", "Whether constructs in between carry an effect on. This is the test for mediation.");
        judged.add(&mut s, "Specific indirect effects", "Way", &judged.named(Part::Specific, &(0..plan.chains.len()).map(|i| m.chain(i)).collect::<Vec<_>>()), true);
        judged.add(&mut s, "Total indirect effects", "From and to", &places(Part::Indirect, &over), true);
        sections.push(s);
    }
    let mut s = section(RESULTS, "Total effects", "The path between two constructs and all indirect effects together.");
    judged.add(&mut s, "Total effects", "From and to", &places(Part::Total, &m.reached(false)), true);
    sections.push(s);
    if !plan.moderated.is_empty() {
        let mut s = section(
            RESULTS,
            "Simple slopes",
            "Whether each moderated path differs from zero while its moderator is one standard deviation below its mean, at its mean, and one above, or has one of its two answers.",
        );
        judged.add(&mut s, "Conditional direct effects", "Path", &judged.named(Part::Slopes, &m.slopes()), true);
        sections.push(s);
    }
    if !plan.conditional.is_empty() {
        let mut s = section(
            RESULTS,
            "Conditional indirect effects",
            "The indirect effects while moderators are one standard deviation below their means, at their means, and one above, or have one of their two answers. If some of them are there and others aren't, the mediation itself is moderated.",
        );
        let names: Vec<String> = m.conditional().into_iter().map(|(name, _)| name).collect();
        judged.add(&mut s, "Conditional indirect effects", "Way", &judged.named(Part::Conditional, &names), true);
        sections.push(s);
    }
    if !plan.indices.is_empty() {
        let mut s = section(RESULTS, INDEX.0, &format!("{} If the interval leaves out zero, the mediation depends on the moderator.", INDEX.1));
        judged.add(&mut s, INDEX.0, "Way", &judged.named(Part::Index, &m.indices()), true);
        sections.push(s);
    }
    let arms = m.arms();
    for (part, title, about) in [
        (Part::Loadings, "Outer loadings", "Whether each indicator goes together with its construct by more than chance."),
        (Part::Weights, "Outer weights", "Whether each indicator adds to its construct's score by more than chance. This matters for formative constructs."),
    ] {
        let mut s = section(RESULTS, title, about);
        judged.add(&mut s, title, "Indicator", &judged.named(part, &arms), true);
        sections.push(s);
    }

    let explained: Vec<String> = (0..count_of).filter(|c| plan.is_explained(*c)).map(|c| plan.names[c].clone()).collect();
    let pairs: Vec<String> = (0..count_of).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| format!("{} ↔ {}", plan.names[a], plan.names[b])).collect();
    if settings.complete {
        let mut s = section(QUALITY, "R-square", "How sure the explained variance is.");
        judged.add(&mut s, "R-square", "Construct", &judged.named(Part::R2, &explained), true);
        judged.add(&mut s, "R-square adjusted", "Construct", &judged.named(Part::R2Adjusted, &explained), true);
        sections.push(s);
        let mut s = section(QUALITY, "f-square", "How sure the effect sizes are.");
        judged.add(&mut s, "f-square", "Path", &judged.named(Part::F2, &paths), true);
        sections.push(s);
        let mut s = section(QUALITY, "Reliability and validity", "How sure the reliability of the reflective constructs is. An interval that lies above 0.70, or 0.50 for AVE, leaves little doubt.");
        for (part, title) in
            [(Part::Alpha, "Cronbach's alpha"), (Part::RhoA, "Composite reliability (rho_a)"), (Part::RhoC, "Composite reliability (rho_c)"), (Part::Ave, "Average variance extracted (AVE)")]
        {
            judged.add(&mut s, title, "Construct", &judged.named(part, &plan.names), true);
        }
        sections.push(s);
        let mut s = section(
            QUALITY,
            "Discriminant validity",
            "Two constructs differ if the upper end of their HTMT interval is below 0.90, or below 0.85 if they are quite different things. This is best tested in one direction.",
        );
        judged.add(&mut s, "Heterotrait-monotrait ratio (HTMT)", "Constructs", &judged.named(Part::Htmt, &pairs), false);
        if plan.constructs() > 2 {
            judged.add(&mut s, "Congruence coefficient", "Constructs", &judged.named(Part::Congruence, &pairs), false);
        }
        judged.add(&mut s, "Correlations of the constructs", "Constructs", &judged.named(Part::Correlations, &pairs), true);
        sections.push(s);
        let mut s = section(QUALITY, "Collinearity (VIF)", "How sure the variance inflation factors are.");
        judged.add(&mut s, "Inner model", "Path", &judged.named(Part::Vif, &paths), false);
        judged.add(&mut s, "Outer model", "Indicator", &judged.named(Part::ItemVif, &arms), false);
        s.charts.clear();
        sections.push(s);
        if let Some(fit) = &b.fit {
            let mut s = section(
                QUALITY,
                "Model fit",
                "How badly the model would fit by chance alone if it were right (Bollen-Stine bootstrap). If the original value is above the 95% bound, the model misses something that is in the data.",
            );
            for (model, title) in fit.iter().zip(["Saturated model", "Estimated model"]) {
                let columns = vec![Column::new("Original sample (O)"), Column::new("Sample mean (M)"), Column::new("95%"), Column::new("99%"), Column::new("P values")];
                let rows = model.iter().zip(["SRMR", "d_ULS", "d_G"]).map(|(f, name)| row(name, [f.original, f.mean, f.bounds[0], f.bounds[1], f.p]));
                s.tables.push(table(title, "Measure", columns, rows.collect()));
            }
            if !plan.products.is_empty() {
                s.about += " Moderators and quadratic effects are left out.";
            }
            sections.push(s);
        }
    }

    let mut all = algorithm(how);
    let (more, mut notes) = drawing(settings, b);
    all.extend(more);
    sections.push(details(about, sample, all));
    notes.extend(missing(sample));

    notes.extend(explained_by_parts(&m));
    if !plan.copulas.is_empty() {
        notes.push("Gaussian copulas are among the paths, as GC. If one is significant, its path is distorted by causes that the model lacks.".into());
    }
    let tested = b.part(Part::Paths).unwrap_or_default();
    let order = m.paths();
    let of_path = |f: usize, t: usize, of: fn(&Tested) -> f64| order.iter().position(|p| *p == (f, t)).and_then(|at| tested.get(at)).map_or(f64::NAN, of);
    let on = |of: fn(&Tested) -> f64| m.on_paths(|f, t| of_path(f, t, of));
    // Weights for formative constructs and loadings for reflective ones.
    let rules: Vec<bool> = model.constructs.iter().flat_map(|c| vec![c.measurement == Measurement::Reflective; c.indicators.len()]).collect();
    let (loadings, weights) = (b.part(Part::Loadings).unwrap_or_default(), b.part(Part::Weights).unwrap_or_default());
    let arm = |of: fn(&Tested) -> f64| -> Vec<Option<f64>> { rules.iter().enumerate().map(|(i, r)| (if *r { loadings } else { weights }).get(i).map(of).filter(|v| v.is_finite())).collect() };
    let marks = Marks {
        constructs: vec![mark("R-square", &e.r2), mark("R-square adjusted", &e.r2_adjusted)],
        paths: vec![
            Mark { name: "Path coefficients and p values".into(), values: on(|t| t.original), beside: Some(on(|t| t.p)) },
            Mark { name: "Path coefficients and t values".into(), values: on(|t| t.original), beside: Some(on(|t| t.t)) },
            Mark { name: "P values".into(), values: on(|t| t.p), beside: None },
            Mark { name: "T values".into(), values: on(|t| t.t), beside: None },
        ],
        indicators: vec![
            Mark { name: "P values".into(), values: arm(|t| t.p), beside: None },
            Mark { name: "T values".into(), values: arm(|t| t.t), beside: None },
            Mark { name: "Loadings or weights".into(), values: arm(|t| t.original), beside: None },
        ],
        ..Marks::default()
    };
    let name = match how.scheme {
        Scheme::Gsca => "GSCA bootstrapping",
        _ if how.consistent => "Consistent bootstrapping",
        _ => "Bootstrapping",
    };
    finished(about, model, name, notes, marks, sections)
}
