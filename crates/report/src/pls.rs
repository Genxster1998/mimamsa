//! What PLS-SEM and its bootstrap found, in the tables that SmartPLS's reports
//! have as well.

use mimamsa_data::{Gaps, count, grouped, short};
use mimamsa_model::{Measurement, Model};
use mimamsa_stats::{Bootstrap, Bootstrapped, Estimate, Fit, Mat, Part, Plan, Pls, Sample, Tested, Units};

use crate::{Cell, Chart, Column, FORMAT, Mark, Marks, Report, Row, Rule, Section, Table};

/// What a report says about where its numbers come from.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub model_name: String,
    pub data_name: String,
    /// Which rows were used, if not all: the name of the group, or the filter in words.
    pub group: Option<String>,
}

const RESULTS: &str = "Final results";
const QUALITY: &str = "Quality criteria";
const DETAILS: &str = "Details";
/// Matrices with more rows or columns are left out. Their lists say the same.
const LARGE: usize = 60;
/// More histograms than this in a section help nobody.
const HISTOGRAMS: usize = 40;

/// Everything that tables are made from.
struct Made<'a> {
    plan: &'a Plan,
    model: &'a Model,
    e: &'a Estimate,
}

fn table(title: &str, of: &str, columns: Vec<Column>, rows: Vec<Row>) -> Table {
    Table { title: title.into(), of: of.into(), columns, rows }
}

fn row(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Row {
    Row { name: name.into(), cells: values.into_iter().map(Cell::number).collect() }
}

fn section(group: &str, title: &str, about: &str) -> Section {
    Section { group: group.into(), title: title.into(), about: about.into(), ..Section::default() }
}

fn bars(title: &str, bars: impl IntoIterator<Item = (String, f64)>, rule: Option<Rule>) -> Chart {
    Chart::Bars { title: title.into(), bars: bars.into_iter().filter(|(_, v)| v.is_finite()).collect(), rule }
}

impl Made<'_> {
    fn arrow(&self, from: usize, to: usize) -> String {
        format!("{} → {}", self.plan.node(from), self.plan.names[to])
    }

    /// All paths, as node and construct.
    fn paths(&self) -> Vec<(usize, usize)> {
        self.plan.before.iter().enumerate().flat_map(|(to, before)| before.iter().map(move |from| (*from, to))).collect()
    }

    /// From where effects lead to where, in one or several steps.
    fn reached(&self, only_indirect: bool) -> Vec<(usize, usize)> {
        let mut found = vec![Vec::new(); self.plan.nodes()];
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

    fn chain(&self, at: usize) -> String {
        self.plan.chains[at].iter().map(|n| self.plan.node(*n)).collect::<Vec<_>>().join(" → ")
    }

    /// Each indicator with its construct, as an arrow in the direction of the model.
    fn arms(&self) -> Vec<String> {
        let of = |c: usize| {
            let sign = if self.plan.reflective[c] { "←" } else { "→" };
            self.plan.items[c].iter().map(move |v| format!("{} {sign} {}", self.plan.variables[*v], self.plan.names[c]))
        };
        (0..self.plan.constructs()).flat_map(of).collect()
    }

    /// A table of nodes and constructs, such as all paths. Empty where there is nothing.
    fn square(&self, title: &str, from: &[usize], to: &[usize], rule: Option<Rule>, of: impl Fn(usize, usize) -> Option<f64>) -> Option<Table> {
        if from.is_empty() || to.is_empty() || from.len() > LARGE || to.len() > LARGE {
            return None;
        }
        let columns = to.iter().map(|t| Column { title: self.plan.names[*t].clone(), rule, whole: false }).collect();
        let rows = from.iter().map(|f| Row { name: self.plan.node(*f).into(), cells: to.iter().map(|t| of(*f, *t).and_then(Cell::number)).collect() }).collect();
        Some(table(title, "From", columns, rows))
    }

    fn effects(&self, title: &str, pairs: &[(usize, usize)], of: &Mat) -> Option<Table> {
        let nodes: Vec<usize> = (0..self.plan.nodes()).filter(|n| pairs.iter().any(|(from, _)| from == n)).collect();
        let reached: Vec<usize> = (0..self.plan.constructs()).filter(|c| pairs.iter().any(|(_, to)| to == c)).collect();
        self.square(title, &nodes, &reached, None, |from, to| pairs.contains(&(from, to)).then(|| of[(from, to)]))
    }

    /// Below the diagonal only, as both halves say the same.
    fn half(&self, title: &str, rule: Option<Rule>, diagonal: Option<&dyn Fn(usize) -> f64>, of: &Mat, which: &[usize]) -> Option<Table> {
        let mut t = self.square(title, which, which, rule, |a, b| match a.cmp(&b) {
            std::cmp::Ordering::Greater => Some(of[(a, b)]),
            std::cmp::Ordering::Equal => diagonal.map(|d| d(a)),
            std::cmp::Ordering::Less => None,
        })?;
        t.of = "Construct".into();
        Some(t)
    }

    /// Products and what moderates what, in words.
    fn slope(&self, at: usize) -> String {
        let m = &self.plan.moderated[at];
        if m.from == m.moderator { self.arrow(m.from, m.to) } else { format!("{}, moderated by {}", self.arrow(m.from, m.to), self.plan.names[m.moderator]) }
    }

    /// Where the numbers of paths belong on the picture of the model.
    fn on_paths(&self, of: impl Fn(usize, usize) -> f64) -> Vec<Option<f64>> {
        let node = |name: &str| self.plan.names.iter().position(|n| n == name);
        let some = |from: Option<usize>, to: &str| from.zip(node(to)).map(|(from, to)| of(from, to)).filter(|v| v.is_finite());
        let paths = self.model.paths.iter().map(|p| some(node(&p.from), &p.to));
        let products = self.model.moderations.iter().map(|m| {
            let mut wanted: Vec<Option<usize>> = m.factors().map(|f| node(f)).collect();
            wanted.sort_unstable();
            let product = self.plan.products.iter().position(|p| {
                let mut factors: Vec<Option<usize>> = p.factors.iter().copied().map(Some).collect();
                factors.sort_unstable();
                factors == wanted
            });
            some(product.map(|p| p + self.plan.constructs()), &m.to)
        });
        paths.chain(products).collect()
    }
}

/// One number for each construct, where there is one.
fn mark(name: &str, values: &[f64]) -> Mark {
    Mark { name: name.into(), values: values.iter().map(|v| Some(*v).filter(|v| v.is_finite())).collect(), beside: None }
}

/// What PLS-SEM found.
#[allow(clippy::too_many_arguments)]
pub fn pls_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, e: &Estimate, fits: &[Fit; 2]) -> Report {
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

    if !plan.moderated.is_empty() {
        sections.push(slopes(&m, how));
    }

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
            "Whether the indicators of each reflective construct measure the same thing. Alpha, rho_a and rho_c should be 0.70 or more, and not much above 0.95. AVE is the part of the indicators' variance that the construct explains.",
        );
        let columns = [
            ("Cronbach's alpha", Rule::Reliability, &e.alpha),
            ("Composite reliability (rho_a)", Rule::Reliability, &e.rho_a),
            ("Composite reliability (rho_c)", Rule::Reliability, &e.rho_c),
            ("Average variance extracted (AVE)", Rule::Ave, &e.ave),
        ];
        let rows = factors.iter().map(|c| row(&plan.names[*c], columns.iter().map(|(.., v)| v[*c]))).collect();
        s.tables.push(table("Reliability and validity", "Construct", columns.iter().map(|(title, rule, _)| Column::with(*title, *rule)).collect(), rows));
        s.charts.extend(columns.iter().map(|(title, rule, v)| bars(title, factors.iter().map(|c| (plan.names[*c].clone(), v[*c])), Some(*rule))));
        sections.push(s);
    }

    let mut s = section(
        QUALITY,
        "Discriminant validity",
        "Whether constructs differ from each other. The heterotrait-monotrait ratio (HTMT) should be 0.85 or less, or 0.90 for constructs that are alike. By Fornell and Larcker, the square root of AVE, on the diagonal, should be more than the correlations beside and below it. By the cross loadings, each indicator should go together best with its own construct.",
    );
    if factors.len() > 1 {
        s.tables.extend(m.half("Heterotrait-monotrait ratio (HTMT)", Some(Rule::Htmt), None, &e.htmt, &factors));
        let pairs: Vec<(String, f64)> =
            factors.iter().flat_map(|a| factors.iter().filter(move |b| *b < a).map(move |b| (*a, *b))).map(|(a, b)| (format!("{} ↔ {}", plan.names[a], plan.names[b]), e.htmt[(a, b)])).collect();
        s.tables.push(table("HTMT as a list", "Constructs", vec![Column::with("HTMT", Rule::Htmt)], pairs.iter().map(|(name, v)| row(name, [*v])).collect()));
        s.charts.push(bars("Heterotrait-monotrait ratio (HTMT)", pairs, Some(Rule::Htmt)));
    }
    s.tables.extend(m.half("Fornell-Larcker criterion", None, Some(&|c| e.ave[c].sqrt()), &e.correlations, &everyone));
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

    let mut s = section(
        QUALITY,
        "Model fit",
        "How close the correlations that the model implies are to those in the data. An SRMR below 0.08 counts as a good fit, and an NFI above 0.90. Bootstrapping with all results tests SRMR, d_ULS and d_G. In the saturated model, all constructs go together freely.",
    );
    let fit = |name: &str, of: fn(&Fit) -> f64| row(name, [of(&fits[0]), of(&fits[1])]);
    let rows = vec![fit("SRMR", |f| f.srmr), fit("d_ULS", |f| f.d_uls), fit("d_G", |f| f.d_g), fit("Chi-square", |f| f.chi2), fit("NFI", |f| f.nfi)];
    s.tables.push(table("Model fit", "Measure", vec![Column::new("Saturated model"), Column::new("Estimated model")], rows));
    if !plan.products.is_empty() {
        s.about += " Moderators and quadratic effects are left out.";
    }
    sections.push(s);

    let mut s = section(QUALITY, "Model selection", "To compare models for the same construct and data. The model with the lower BIC is the better one.");
    s.tables.push(table("Model selection", "Construct", vec![Column::new("BIC")], explained.iter().map(|c| row(&plan.names[*c], [e.bic[*c]])).collect()));
    sections.push(s);

    let mut settings = vec![
        ("Algorithm", if how.consistent { "Consistent PLS-SEM" } else { "PLS-SEM" }.to_string()),
        ("Weighting scheme", if how.iterations == 0 { "None (sum scores)" } else { how.scheme.name() }.into()),
    ];
    if how.consistent {
        settings.push(("Weights are found with", if how.connect_all { "All constructs connected" } else { "The paths of the model" }.into()));
    }
    settings.extend([
        ("Results", how.units.name().into()),
        ("Most iterations", grouped(how.iterations as usize)),
        ("Stop criterion", format!("10⁻{}", how.stop.to_string().chars().map(|c| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(c as usize - 48).unwrap_or(c)).collect::<String>())),
        ("Iterations needed", grouped(e.iterations as usize)),
    ]);
    sections.push(details(about, sample, settings));
    sections.push(indicators(plan, sample));

    let mut notes = Vec::new();
    if !e.settled {
        notes.push(format!(
            "The weights still changed after {}, so these results are not final. Allow more iterations, or change the model.",
            count(how.iterations as usize, "iteration", "iterations")
        ));
    }
    if how.consistent && !plan.products.is_empty() {
        notes.push("The products of constructs themselves are not corrected for measurement error.".into());
    }
    if how.consistent && loadings.iter().any(|l| l.abs() > 1.0) {
        notes.push("An outer loading is above 1, which can't be. Consistent PLS may not suit this model or data.".into());
    }
    if plan.more_chains {
        notes.push(format!("There are more than {} indirect ways. Only these are listed one by one.", grouped(plan.chains.len())));
    }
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
    };
    Report {
        format: FORMAT,
        method: if how.consistent { "Consistent PLS-SEM" } else { "PLS-SEM" }.into(),
        model_name: about.model_name.clone(),
        data_name: about.data_name.clone(),
        notes,
        model: model.clone(),
        marks,
        sections,
    }
}

fn slopes(m: &Made, how: &Pls) -> Section {
    let (plan, e) = (m.plan, m.e);
    let mut s = section(
        RESULTS,
        "Simple slopes",
        "How strong a path is while its moderator is one standard deviation below its mean, at its mean, and one above. Lines that aren't parallel show moderation. For a quadratic effect, it is how steep the curve is at these values of the construct itself.",
    );
    let columns = ["At −1 SD", "At the mean", "At +1 SD"].map(Column::new).to_vec();
    s.tables.push(table("Conditional direct effects", "Path", columns.clone(), (0..plan.moderated.len()).map(|i| row(m.slope(i), e.slopes[i])).collect()));
    // Ways that hold a moderated path, with the path as it is at each value.
    let mut rows = Vec::new();
    for (i, one) in plan.moderated.iter().enumerate().filter(|(_, one)| one.from != one.moderator) {
        for (chain, effect) in plan.chains.iter().zip(&e.specific) {
            let direct = e.path(plan, one.from, one.to);
            if chain.windows(2).any(|w| w == [one.from, one.to]) && direct != 0.0 {
                let name = format!("{}, moderated by {}", chain.iter().map(|n| plan.node(*n)).collect::<Vec<_>>().join(" → "), plan.names[one.moderator]);
                rows.push(row(name, e.slopes[i].map(|slope| effect / direct * slope)));
            }
        }
    }
    if !rows.is_empty() {
        s.tables.push(table("Conditional indirect effects", "Way", columns, rows));
    }
    for (i, one) in plan.moderated.iter().enumerate().filter(|(_, one)| one.from != one.moderator) {
        let (x, w) = (one.from, one.moderator);
        let ends = [-1.0, 1.0].map(|off| e.means[x] + off * e.deviations[x]);
        // All others are at their means.
        let line = |at: usize| {
            let mut scores = e.means.clone();
            scores[w] += (at as f64 - 1.0) * e.deviations[w];
            ends.map(|v| {
                scores[x] = v;
                [v, e.expected(plan, one.to, &scores)]
            })
        };
        let unit = if how.units == Units::Standardized { ", in standard deviations" } else { "" };
        let lines = [0, 1, 2].map(line);
        // What isn't a number can't be drawn, or saved.
        if lines.as_flattened().as_flattened().iter().any(|v| !v.is_finite()) {
            continue;
        }
        s.charts.push(Chart::Slopes {
            title: m.slope(i),
            across: format!("{}{unit}", plan.names[x]),
            up: format!("{}{unit}", plan.names[one.to]),
            names: ["−1 SD", "at the mean", "+1 SD"].map(|level| format!("{} {level}", plan.names[w])),
            lines,
        });
    }
    s
}

fn missing(sample: &Sample) -> Option<String> {
    let rows = |n: usize| count(n, "row", "rows");
    if sample.left_out > 0 {
        Some(format!(
            "{} with missing answers {} left out. {} {} used.",
            rows(sample.left_out),
            if sample.left_out == 1 { "was" } else { "were" },
            rows(sample.cases),
            if sample.cases == 1 { "was" } else { "were" }
        ))
    } else if sample.missing > 0 {
        let what = count(sample.missing, "missing answer", "missing answers");
        Some(if sample.gaps == Gaps::Pairwise { format!("{what} left out, pair by pair.") } else { format!("{what} replaced with the mean of the indicator.") })
    } else {
        None
    }
}

fn details(about: &About, sample: &Sample, settings: Vec<(&str, String)>) -> Section {
    let mut s = section(DETAILS, "Settings", "What was calculated, and how.");
    let mut all = vec![("Model", about.model_name.clone()), ("Data", about.data_name.clone())];
    if let Some(group) = &about.group {
        all.push(("Rows", group.clone()));
    }
    all.push(("Rows", grouped(sample.cases)));
    if sample.has_rows() {
        all.push(("Missing answers", sample.gaps.name().into()));
    }
    all.extend(settings);
    s.tables.push(table("Settings", "Setting", vec![Column::new("Value")], all.into_iter().map(|(name, value)| Row { name: name.into(), cells: vec![Cell::text(value)] }).collect()));
    s
}

fn indicators(plan: &Plan, sample: &Sample) -> Section {
    let mut s = section(DETAILS, "Indicators", "The indicators in the rows that were used.");
    let rows = plan.variables.iter().enumerate().map(|(i, name)| row(name, [sample.means[i], sample.deviations[i]])).collect();
    s.tables.push(table("Mean and spread", "Indicator", vec![Column::new("Mean"), Column::new("Standard deviation")], rows));
    let k = plan.variables.len();
    if k <= LARGE {
        let half = |i: usize| Row { name: plan.variables[i].clone(), cells: (0..k).map(|j| if j <= i { Cell::number(sample.correlations[(i, j)]) } else { None }).collect() };
        s.tables.push(table("Correlations", "Indicator", plan.variables.iter().map(Column::new).collect(), (0..k).map(half).collect()));
    }
    s
}

/// Such as "2.5%".
fn percent(part: f64) -> String {
    format!("{}%", short((part * 1e5).round() / 1e3))
}

/// What the bootstrap says about these results, by their names.
#[derive(Clone, Copy)]
struct Judged<'a> {
    level: f64,
    ends: [f64; 2],
    b: &'a Bootstrapped,
}

impl Judged<'_> {
    fn add(&self, s: &mut Section, title: &str, of: &str, results: &[(String, &Tested)], test: bool) {
        if results.is_empty() {
            return;
        }
        let bounds = self.ends.map(|e| Column::new(percent(e)));
        let mut columns = vec![Column::new("Original sample (O)"), Column::new("Sample mean (M)"), Column::new("Standard deviation (STDEV)")];
        if test {
            columns.extend([Column::new("T statistics (|O/STDEV|)"), Column::with("P values", Rule::P(self.level))]);
        }
        columns.extend(bounds.clone());
        let rows = results.iter().map(|(name, t)| {
            let tests = if test { vec![t.t, t.p] } else { Vec::new() };
            row(name, [t.original, t.mean, t.deviation].into_iter().chain(tests).chain(t.interval))
        });
        s.tables.push(table(title, of, columns, rows.collect()));
        let columns = vec![Column::new("Original sample (O)"), Column::new("Sample mean (M)"), Column::new("Bias")].into_iter().chain(bounds).collect();
        let rows = results.iter().map(|(name, t)| row(name, [t.original, t.mean, t.mean - t.original].into_iter().chain(t.corrected))).collect();
        s.tables.push(table(&format!("{title}: intervals corrected for bias"), of, columns, rows));
        for (name, t) in results.iter().filter(|(_, t)| !t.bins.is_empty() && t.range.iter().chain(&t.interval).all(|v| v.is_finite())).take(HISTOGRAMS) {
            s.charts.push(Chart::Histogram { title: name.clone(), range: t.range, counts: t.bins.clone(), original: t.original, interval: t.interval });
        }
    }

    fn named<'b>(&'b self, part: Part, names: &[String]) -> Vec<(String, &'b Tested)> {
        names.iter().cloned().zip(self.b.part(part).unwrap_or_default()).filter(|(_, t)| t.original.is_finite()).collect()
    }
}

/// What the bootstrap found.
#[allow(clippy::too_many_arguments)]
pub fn bootstrap_report(about: &About, model: &Model, plan: &Plan, sample: &Sample, how: &Pls, settings: &Bootstrap, e: &Estimate, b: &Bootstrapped) -> Report {
    let m = Made { plan, model, e };
    let count_of = plan.constructs();
    let ends = if settings.one_tailed { [settings.level, 1.0 - settings.level] } else { [settings.level / 2.0, 1.0 - settings.level / 2.0] };
    let judged = Judged { level: settings.level, ends, b };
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
        let mut s = section(RESULTS, "Simple slopes", "Whether each moderated path differs from zero while its moderator is one standard deviation below its mean, at its mean, and one above.");
        let names: Vec<String> = (0..plan.moderated.len()).flat_map(|i| ["−1 SD", "the mean", "+1 SD"].map(|level| format!("{}, at {level}", m.slope(i)))).collect();
        judged.add(&mut s, "Conditional direct effects", "Path", &judged.named(Part::Slopes, &names), true);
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

    let mut all = vec![
        ("Algorithm", if how.consistent { "Consistent PLS-SEM" } else { "PLS-SEM" }.to_string()),
        ("Weighting scheme", if how.iterations == 0 { "None (sum scores)" } else { how.scheme.name() }.into()),
        ("Results", how.units.name().into()),
        ("Samples", grouped(b.samples as usize)),
        ("Seed", b.seed.to_string()),
        ("Confidence intervals", settings.interval.name().into()),
        ("Test", if settings.one_tailed { "One-tailed" } else { "Two-tailed" }.into()),
        ("Significance level", short(settings.level)),
    ];
    if how.consistent {
        all.insert(2, ("Weights are found with", if how.connect_all { "All constructs connected" } else { "The paths of the model" }.into()));
    }
    sections.push(details(about, sample, all));

    let mut notes = Vec::new();
    if b.failed > 0 {
        notes.push(format!("The model couldn't be estimated in {} of {}. They were left out.", grouped(b.failed as usize), count(b.samples as usize, "sample", "samples")));
    }
    if settings.samples < 5000 {
        notes.push("With so few samples, results change a little from one seed to another. Use 10,000 for what you publish.".into());
    }
    notes.extend(missing(sample));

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
    };
    Report {
        format: FORMAT,
        method: if how.consistent { "Consistent bootstrapping" } else { "Bootstrapping" }.into(),
        model_name: about.model_name.clone(),
        data_name: about.data_name.clone(),
        notes,
        model: model.clone(),
        marks,
        sections,
    }
}
