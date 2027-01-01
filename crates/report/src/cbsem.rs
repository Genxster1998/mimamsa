//! What CB-SEM and its bootstrap found.

use std::collections::HashMap;

use mimamsa_data::{grouped, short};
use mimamsa_model::{Covariance, ErrorCovariance, Model, Param};
use mimamsa_stats::{Bootstrap, Bootstrapped, CbEstimate, CbFit, CbSem, Change, Estimated, Layout, Part, Reason, Role, Sample, Tested};

use crate::parts::{About, DETAILS, Judged, LARGE, QUALITY, RESULTS, bars, details, drawing, indicators, mark, missing, power_of_ten, row, section, table};
use crate::{Cell, Column, FORMAT, Mark, Marks, Report, Row, Rule, Section, Table};

/// 95% of all normally distributed numbers are this many deviations around their mean.
const WIDE: f64 = 1.959_963_984_540_054;
/// More arcs between constructs than this hide the model.
const ARCS: usize = 15;
/// More changes than this are hardly of use.
const CHANGES: usize = 50;

/// Everything that tables are made from.
struct Made<'a> {
    layout: &'a Layout,
    model: &'a Model,
    /// The place of each number among `Layout::numbers`.
    at: HashMap<Param, usize>,
}

/// Kinds of numbers that have a table of their own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Path,
    Loading,
    Weight,
    /// Between constructs, or a construct and a formative indicator.
    Covariance,
    /// Between formative indicators, and between errors.
    Cause,
    Error,
    Variance,
    ErrorVariance,
    Mean,
    Intercept,
}

const KINDS: [(Kind, &str, &str, &str); 10] = [
    (Kind::Path, "Path coefficients", "path coefficients", "Path"),
    (Kind::Loading, "Outer loadings", "outer loadings", "Indicator"),
    (Kind::Weight, "Weights of formative indicators", "weights of formative indicators", "Indicator"),
    (Kind::Covariance, "Covariances of constructs", "covariances of constructs", "Between"),
    (Kind::Cause, "Covariances of formative indicators", "covariances of formative indicators", "Between"),
    (Kind::Error, "Covariances of errors", "covariances of errors", "Between"),
    (Kind::Variance, "Variances of constructs", "variances of constructs", "Construct"),
    (Kind::ErrorVariance, "Variances of errors", "variances of errors", "Indicator"),
    (Kind::Mean, "Means of constructs", "means of constructs", "Construct"),
    (Kind::Intercept, "Intercepts of indicators", "intercepts of indicators", "Indicator"),
];

impl<'a> Made<'a> {
    fn new(layout: &'a Layout, model: &'a Model) -> Self {
        Self { layout, model, at: layout.numbers.iter().enumerate().map(|(i, n)| (n.of.sorted(), i)).collect() }
    }

    fn kind(&self, of: &Param) -> Kind {
        let l = self.layout;
        let formative = |name: &String| l.names[..l.constructs].iter().zip(&l.reflective).any(|(n, r)| n == name && !r);
        let cause = |v: &String| (0..l.constructs).any(|c| !l.reflective[c] && l.items[c].iter().any(|i| l.variables[*i] == *v));
        match of {
            Param::Path { .. } => Kind::Path,
            Param::Loading { construct, .. } if formative(construct) => Kind::Weight,
            Param::Loading { .. } => Kind::Loading,
            Param::Covariance { .. } => Kind::Covariance,
            Param::ErrorCovariance { a, b } if cause(a) && cause(b) => Kind::Cause,
            Param::ErrorCovariance { .. } => Kind::Error,
            Param::Variance { .. } => Kind::Variance,
            Param::ErrorVariance { .. } => Kind::ErrorVariance,
            Param::Mean { .. } => Kind::Mean,
            Param::Intercept { .. } => Kind::Intercept,
        }
    }

    /// The numbers of a kind, with a name that suits a table of them alone.
    fn of(&self, kind: Kind) -> Vec<(String, usize)> {
        let name = |n: &mimamsa_stats::Number| match &n.of {
            Param::Variance { construct } if self.model.is_explained(construct) => format!("{construct} (unexplained)"),
            Param::Variance { construct } | Param::Mean { construct } => construct.clone(),
            Param::ErrorVariance { indicator } | Param::Intercept { indicator } => indicator.clone(),
            _ => n.name.clone(),
        };
        self.layout.numbers.iter().enumerate().filter(|(_, n)| self.kind(&n.of) == kind).map(|(i, n)| (name(n), i)).collect()
    }

    fn arrow(&self, from: usize, to: usize) -> String {
        format!("{} → {}", self.layout.names[from], self.layout.names[to])
    }

    fn chain(&self, at: usize) -> String {
        self.layout.chains[at].iter().map(|c| self.layout.names[*c].as_str()).collect::<Vec<_>>().join(" → ")
    }

    /// From where effects lead to where, in one or several steps.
    fn reached(&self, only_indirect: bool) -> Vec<(usize, usize)> {
        let (k, before) = (self.layout.constructs, &self.layout.before);
        let mut reach = vec![vec![false; k]; k];
        before.iter().enumerate().for_each(|(to, all)| all.iter().for_each(|from| reach[*from][to] = true));
        for over in 0..k {
            for from in 0..k {
                for to in 0..k {
                    reach[from][to] |= reach[from][over] && reach[over][to];
                }
            }
        }
        let fits = |(from, to): &(usize, usize)| from != to && if only_indirect { before[*to].iter().any(|b| reach[*from][*b]) } else { reach[*from][*to] };
        (0..k).flat_map(|from| (0..k).map(move |to| (from, to))).filter(fits).collect()
    }

    /// The model as it was calculated: with the covariances of constructs that
    /// are implied, and without paths that were left out.
    fn drawn(&self) -> Option<Model> {
        let mut m = self.model.clone();
        m.paths.retain(|p| self.at.contains_key(&Param::Path { from: p.from.clone(), to: p.to.clone() }));
        let known = |name: &String| self.layout.names[..self.layout.constructs].contains(name);
        let implied: Vec<Covariance> = self
            .layout
            .numbers
            .iter()
            .filter_map(|n| match &n.of {
                Param::Covariance { a, b } if known(a) && known(b) && n.role != Role::Fixed(0.0) && !m.covariances.iter().any(|c| c.is_of(a, b)) => Some(Covariance { a: a.clone(), b: b.clone() }),
                _ => None,
            })
            .collect();
        if m.covariances.len() + implied.len() <= ARCS {
            m.covariances.extend(implied);
        }
        (m != *self.model).then_some(m)
    }

    /// What stands on the picture of the model: for each choice, a name and how
    /// to get a number, and maybe one in brackets.
    fn marks(&self, m: &Model, constructs: Vec<Mark>, kinds: &[(&str, Of, Option<Of>)], between: usize) -> Marks {
        let of = |which: Of, of: Param| self.at.get(&of.sorted()).map(|i| which(*i)).filter(|v| v.is_finite());
        let one = |name: &str, value: Of, beside: Option<Of>, all: &[Param]| Mark {
            name: name.into(),
            values: all.iter().map(|p| of(value, p.clone())).collect(),
            beside: beside.map(|b| all.iter().map(|p| of(b, p.clone())).collect()),
        };
        let items = |of: &dyn Fn(&String, &String) -> Param| m.constructs.iter().flat_map(|c| c.indicators.iter().map(|i| of(&c.name, &i.name)).collect::<Vec<_>>()).collect::<Vec<_>>();
        let paths: Vec<Param> = m.paths.iter().map(|p| Param::Path { from: p.from.clone(), to: p.to.clone() }).collect();
        let arcs: Vec<Param> = m.covariances.iter().map(|c| Param::Covariance { a: c.a.clone(), b: c.b.clone() }).collect();
        let bows: Vec<Param> = m.error_covariances.iter().map(|c: &ErrorCovariance| Param::ErrorCovariance { a: c.a.clone(), b: c.b.clone() }).collect();
        let rests: Vec<Param> = m.constructs.iter().map(|c| Param::Variance { construct: c.name.clone() }).collect();
        let arms = items(&|c, i| Param::Loading { construct: c.clone(), indicator: i.clone() });
        let errors = items(&|_, i| Param::ErrorVariance { indicator: i.clone() });
        let list = |all: &[Param], title: &dyn Fn(&str) -> String| kinds.iter().map(|(name, value, beside)| one(&title(name), *value, *beside, all)).collect::<Vec<_>>();
        // Beside circles there is only room for a number.
        let small = |all: &[Param]| kinds.iter().take(between).map(|(name, value, _)| one(name, *value, None, all)).collect::<Vec<_>>();
        Marks {
            constructs,
            paths: list(&paths, &|n| n.replace('#', "coefficients")),
            covariances: list(&arcs, &|n| n.replace('#', "coefficients")),
            rests: small(&rests),
            indicators: list(&arms, &|n| n.replace('#', "loadings or weights")),
            errors: small(&errors),
            error_covariances: list(&bows, &|n| n.replace('#', "loadings or weights")),
        }
    }

    /// Below the diagonal only, as both halves say the same.
    fn half(&self, title: &str, names: &[String], which: &[usize], rule: Option<Rule>, diagonal: bool, of: &dyn Fn(usize, usize) -> f64) -> Option<Table> {
        if which.len() > LARGE || which.is_empty() {
            return None;
        }
        let columns = which.iter().map(|c| Column { title: names[*c].clone(), rule, whole: false }).collect();
        let cell = |i: usize, j: usize| if j < i || diagonal && i == j { Cell::number(of(which[i], which[j])) } else { None };
        Some(table(title, "", columns, (0..which.len()).map(|i| Row { name: names[which[i]].clone(), cells: (0..which.len()).map(|j| cell(i, j)).collect() }).collect()))
    }
}

/// Gives something about the number at this place.
type Of<'a> = &'a dyn Fn(usize) -> f64;

/// Numbers with what can be said about them. The second table is about the
/// standardized ones.
fn estimates(title: &str, lower: &str, of: &str, rows: &[(String, Estimated)], rule: Option<Rule>) -> Vec<Table> {
    let bounds = ["2.5%", "97.5%"].map(Column::new);
    let tested = [Column::new("Standard error"), Column::new("T values"), Column::with("P values", Rule::P(0.05))];
    let ends = |value: f64, error: f64| if error > 0.0 { [value - WIDE * error, value + WIDE * error] } else { [f64::NAN; 2] };
    let sure = |error: f64| if error > 0.0 { error } else { f64::NAN };
    let first = rows.iter().map(|(name, e)| {
        let [low, high] = ends(e.value, e.error);
        row(name, [e.standard, e.value, sure(e.error), e.z(), e.p(), low, high])
    });
    let even = |e: &Estimated| Estimated { value: e.standard, error: e.standard_error, ..*e };
    let second = rows.iter().map(|(name, e)| {
        let e = even(e);
        let [low, high] = ends(e.value, e.error);
        row(name, [e.value, sure(e.error), e.z(), e.p(), low, high])
    });
    let standard = Column { title: "Standardized".into(), rule, whole: false };
    vec![
        table(title, of, [standard.clone(), Column::new("Unstandardized")].into_iter().chain(tested.clone()).chain(bounds.clone()).collect(), first.collect()),
        table(&format!("Standardized {lower}"), of, [standard].into_iter().chain(tested).chain(bounds).collect(), second.collect()),
    ]
}

/// What a covariance-based model is called that is calculated this way.
fn method(layout: &Layout) -> &'static str {
    if layout.before.iter().all(Vec::is_empty) { "CFA" } else { "CB-SEM" }
}

/// What CB-SEM found.
pub fn cbsem_report(about: &About, model: &Model, layout: &Layout, sample: &Sample, how: &CbSem, e: &CbEstimate) -> Report {
    let m = Made::new(layout, model);
    let k = layout.constructs;
    let names = &layout.names[..k];
    let everyone: Vec<usize> = (0..k).collect();
    let factors: Vec<usize> = (0..k).filter(|c| layout.reflective[*c] && !layout.items[*c].is_empty()).collect();
    let explained: Vec<usize> = (0..k).filter(|c| layout.is_explained(*c)).collect();
    let mut sections = Vec::new();
    let of_kind = |kind: Kind| m.of(kind).into_iter().map(|(name, i)| (name, e.numbers[i])).collect::<Vec<_>>();
    let add = |s: &mut Section, wanted: Kind| {
        let rows = of_kind(wanted);
        if let Some((_, title, lower, of)) = KINDS.iter().find(|(kind, ..)| *kind == wanted).filter(|_| !rows.is_empty()) {
            s.tables.extend(estimates(title, lower, of, &rows, (wanted == Kind::Loading).then_some(Rule::Loading)));
        }
    };
    let standard = |rows: &[(String, Estimated)]| rows.iter().map(|(name, e)| (name.clone(), e.standard)).collect::<Vec<_>>();

    let paths = of_kind(Kind::Path);
    if !paths.is_empty() {
        let mut s = section(
            RESULTS,
            "Path coefficients",
            "How much a construct changes when the one before the arrow goes up and the others stay as they are. Standardized, both are measured in standard deviations. Unstandardized, they are in the units of their first indicators. A path differs from zero by more than chance if its p value is at most 0.05.",
        );
        add(&mut s, Kind::Path);
        s.charts.push(bars("Standardized path coefficients", standard(&paths), None));
        sections.push(s);
    }
    let over = m.reached(true);
    let chains: Vec<(String, Estimated)> = (0..layout.chains.len()).map(|i| (m.chain(i), e.specific[i])).collect();
    if !over.is_empty() {
        let mut s = section(
            RESULTS,
            "Indirect effects",
            "Effects that pass through other constructs. A specific indirect effect is the product of the paths along one way. The total adds up all ways from one construct to another. Bootstrapping tests them better than the standard errors here.",
        );
        if !chains.is_empty() {
            s.tables.extend(estimates("Specific indirect effects", "specific indirect effects", "Way", &chains, None));
            s.charts.push(bars("Standardized specific indirect effects", standard(&chains), None));
        }
        let all: Vec<_> = over.iter().map(|(f, t)| (m.arrow(*f, *t), e.indirect.0[*f][*t])).collect();
        s.tables.extend(estimates("Total indirect effects", "total indirect effects", "From and to", &all, None));
        sections.push(s);
    }
    let all: Vec<_> = m.reached(false).iter().map(|(f, t)| (m.arrow(*f, *t), e.total.0[*f][*t])).collect();
    if !all.is_empty() {
        let mut s = section(RESULTS, "Total effects", "The path between two constructs and all indirect effects together.");
        s.tables.extend(estimates("Total effects", "total effects", "From and to", &all, None));
        s.charts.push(bars("Standardized total effects", standard(&all), None));
        sections.push(s);
    }

    let mut s = section(
        RESULTS,
        "Outer loadings",
        "How much each indicator shows of its construct. Standardized loadings of 0.70 or more mean that the construct explains about half of what the indicator says. One loading of each construct is usually 1, which gives the construct its scale. Formative indicators have weights instead, which say how much they add to their construct.",
    );
    add(&mut s, Kind::Loading);
    add(&mut s, Kind::Weight);
    s.charts.push(bars("Standardized outer loadings", standard(&of_kind(Kind::Loading)), Some(Rule::Loading)));
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Covariances",
        "What goes together for reasons that the model doesn't explain. Standardized, covariances are correlations. For constructs that paths lead to, it is about what these leave unexplained.",
    );
    [Kind::Covariance, Kind::Cause, Kind::Error].into_iter().for_each(|kind| add(&mut s, kind));
    if !s.tables.is_empty() {
        sections.push(s);
    }
    let mut s = section(
        RESULTS,
        "Variances",
        "How much constructs vary, and how much of each indicator is error. For constructs that paths lead to, it is what these leave unexplained. Standardized, it is a part of the whole variance.",
    );
    add(&mut s, Kind::Variance);
    add(&mut s, Kind::ErrorVariance);
    sections.push(s);
    if layout.means {
        let mut s = section(RESULTS, "Means and intercepts", "The means of constructs, and what an indicator would be on average if its constructs were zero.");
        add(&mut s, Kind::Mean);
        add(&mut s, Kind::Intercept);
        sections.push(s);
    }
    let mut s = section(RESULTS, "Constructs", "How the constructs go together in all, as the model implies, and how their scores are made from the indicators.");
    s.tables.extend(m.half("Correlations", names, &everyone, None, true, &|a, b| e.correlations[(a, b)]));
    s.tables.extend(m.half("Covariances", names, &everyone, None, true, &|a, b| e.covariances[(a, b)]));
    if layout.variables.len() * k <= 4000 {
        let rows = layout.variables.iter().enumerate().map(|(v, name)| row(name, (0..k).map(|c| e.scoring[(c, v)]))).collect();
        s.tables.push(table("Score weights", "Indicator", names.iter().map(Column::new).collect(), rows));
    }
    s.tables.iter_mut().filter(|t| t.of.is_empty()).for_each(|t| t.of = "Construct".into());
    sections.push(s);

    let fit = &e.fit;
    let mut s = section(
        QUALITY,
        "Model fit",
        "How close the covariances that the model implies are to those in the data. The chi-square test asks whether the model fits exactly, which large samples nearly always deny. The other measures say how closely it fits. In the null model, nothing goes together.",
    );
    let each =
        |name: &str, of: fn(&CbFit) -> f64, limit: &str| Row { name: name.into(), cells: vec![Cell::number(of(&fit[0])), Cell::number(of(&fit[1])), Cell::text(limit).filter(|_| !limit.is_empty())] };
    let rows = vec![
        each("Chi-square", |f| f.chi2, ""),
        each("P value of chi-square", |f| f.p, "0.05 or more"),
        each("Chi-square/df", |f| f.chi2 / f.freedom, "3 or less"),
        each("RMSEA", |f| f.rmsea, "0.06 or less"),
        each("RMSEA, lower end of 90%", |f| f.rmsea_range[0], ""),
        each("RMSEA, upper end of 90%", |f| f.rmsea_range[1], "0.08 or less"),
        each("P value of a close fit", |f| f.close, "0.05 or more"),
        each("SRMR", |f| f.srmr, "0.08 or less"),
        each("CFI", |f| f.cfi, "0.95 or more"),
        each("TLI", |f| f.tli, "0.95 or more"),
        each("NFI", |f| f.nfi, "0.90 or more"),
        each("GFI", |f| f.gfi, "0.90 or more"),
        each("AGFI", |f| f.agfi, "0.90 or more"),
        each("PGFI", |f| f.pgfi, ""),
        each("Log-likelihood", |f| f.log_likelihood, ""),
        each("AIC", |f| f.aic, ""),
        each("BIC", |f| f.bic, ""),
        each("Sample-size adjusted BIC", |f| f.abic, ""),
    ];
    s.tables.push(table("Model fit", "Measure", vec![Column::new("Estimated model"), Column::new("Null model"), Column::new("A good fit")], rows));
    let size = vec![row("Numbers that are estimated", fit.map(|f| f.parameters)), row("Degrees of freedom", fit.map(|f| f.freedom)), row("Rows", [sample.cases as f64; 2])];
    s.tables.push(table("Size", "Count", vec![Column::whole("Estimated model"), Column::whole("Null model")], size));
    sections.push(s);

    let mut s = section(QUALITY, "R-square", "How much of a construct's variance the constructs that lead to it explain, and how much of an indicator's variance its constructs explain.");
    if !explained.is_empty() {
        s.tables.push(table("Constructs", "Construct", vec![Column::new("R-square")], explained.iter().map(|c| row(&names[*c], [e.r2[*c]])).collect()));
        s.charts.push(bars("R-square of constructs", explained.iter().map(|c| (names[*c].clone(), e.r2[*c])), None));
    }
    s.tables.push(table("Indicators", "Indicator", vec![Column::new("R-square")], layout.variables.iter().zip(&e.item_r2).map(|(name, v)| row(name, [*v])).collect()));
    sections.push(s);

    if !factors.is_empty() {
        let mut s = section(
            QUALITY,
            "Reliability and validity",
            "Whether the indicators of each reflective construct measure the same thing. Alpha and rho_c should be 0.70 or more, and not much above 0.95. AVE is the part of the indicators' variance that the construct explains.",
        );
        let columns = [
            ("Cronbach's alpha (standardized)", Rule::Reliability, &e.alpha),
            ("Cronbach's alpha (unstandardized)", Rule::Reliability, &e.raw_alpha),
            ("Composite reliability (rho_c)", Rule::Reliability, &e.rho_c),
            ("Average variance extracted (AVE)", Rule::Ave, &e.ave),
        ];
        let rows = factors.iter().map(|c| row(&names[*c], columns.iter().map(|(.., v)| v[*c]))).collect();
        s.tables.push(table("Reliability and validity", "Construct", columns.iter().map(|(title, rule, _)| Column::with(*title, *rule)).collect(), rows));
        s.charts.extend(columns.iter().map(|(title, rule, v)| bars(title, factors.iter().map(|c| (names[*c].clone(), v[*c])), Some(*rule))));
        sections.push(s);
    }
    if factors.len() > 1 {
        let mut s = section(
            QUALITY,
            "Discriminant validity",
            "Whether constructs differ from each other. The heterotrait-monotrait ratio (HTMT) should be 0.85 or less, or 0.90 for constructs that are alike. By Fornell and Larcker, the square root of AVE, on the diagonal, should be more than the correlations beside and below it.",
        );
        s.tables.extend(m.half("Heterotrait-monotrait ratio (HTMT)", names, &factors, Some(Rule::Htmt), false, &|a, b| e.htmt[(a, b)]));
        let pairs: Vec<(String, f64)> =
            factors.iter().flat_map(|a| factors.iter().filter(move |b| *b < a).map(move |b| (*a, *b))).map(|(a, b)| (format!("{} ↔ {}", names[a], names[b]), e.htmt[(a, b)])).collect();
        s.tables.push(table("HTMT as a list", "Constructs", vec![Column::with("HTMT", Rule::Htmt)], pairs.iter().map(|(name, v)| row(name, [*v])).collect()));
        s.charts.push(bars("Heterotrait-monotrait ratio (HTMT)", pairs, Some(Rule::Htmt)));
        s.tables.extend(m.half("Fornell-Larcker criterion", names, &factors, None, true, &|a, b| if a == b { e.ave[a].sqrt() } else { e.correlations[(a, b)] }));
        s.tables.iter_mut().filter(|t| t.of.is_empty()).for_each(|t| t.of = "Construct".into());
        sections.push(s);
    }
    sections.extend(changes(&e.changes, how));
    sections.extend(residuals(&m, e));
    if let Some(t) = &e.mardia {
        let mut s = section(
            QUALITY,
            "Normality",
            "Whether the answers are normally distributed together (Mardia's test). Maximum likelihood supposes it. If they are far from it, such as with a z value above 5 for the kurtosis, chi-square is too large and standard errors are too small. Bootstrapping doesn't need it.",
        );
        let columns = ["Value", "Test statistic", "Degrees of freedom", "P values"].map(Column::new).to_vec();
        let rows = vec![row("Skewness", [t.skewness, t.skewness_chi2, t.skewness_freedom, t.skewness_p]), row("Kurtosis", [t.kurtosis, t.kurtosis_z, f64::NAN, t.kurtosis_p])];
        s.tables.push(table("Mardia's test", "Measure", columns, rows));
        sections.push(s);
    }

    let mut s = details(about, sample, settings(layout, how));
    s.tables[0].rows.push(Row { name: "Rounds needed".into(), cells: vec![Cell::text(grouped(e.rounds as usize))] });
    sections.push(s);
    sections.push(numbers(layout, e));
    sections.push(indicators(&layout.variables, sample));
    sections.extend(covariances(&m, e));

    let mut notes = e.notes.clone();
    if e.mardia.is_some_and(|t| t.kurtosis_z > 5.0) {
        notes.push("The answers are far from normally distributed, so chi-square is likely too large and standard errors too small. Bootstrapping gives better ones.".into());
    }
    notes.extend(more(layout, sample));

    let drawn = m.drawn();
    let value = |i: usize| e.numbers[i].value;
    let even = |i: usize| e.numbers[i].standard;
    let p = |i: usize| e.numbers[i].p();
    let z = |i: usize| e.numbers[i].z();
    let of_constructs = vec![mark("R-square", &e.r2), mark("AVE", &e.ave), mark("Cronbach's alpha", &e.alpha), mark("rho_c", &e.rho_c)];
    let kinds: [(&str, Of, Option<Of>); 6] = [
        ("Standardized #", &even, None),
        ("Unstandardized #", &value, None),
        ("Standardized # and p values", &even, Some(&p)),
        ("Unstandardized # and p values", &value, Some(&p)),
        ("P values", &p, None),
        ("T values", &z, None),
    ];
    let marks = m.marks(drawn.as_ref().unwrap_or(model), of_constructs, &kinds, 2);
    Report {
        format: FORMAT,
        method: method(layout).into(),
        model_name: about.model_name.clone(),
        data_name: about.data_name.clone(),
        notes,
        model: model.clone(),
        drawn,
        marks,
        sections,
        segments: Vec::new(),
    }
}

/// Notes that the estimate and its bootstrap share.
fn more(layout: &Layout, sample: &Sample) -> Vec<String> {
    let many = layout.more_chains.then(|| format!("There are more than {} indirect ways. Only these are listed one by one.", grouped(layout.chains.len())));
    many.into_iter().chain(missing(sample)).collect()
}

fn settings(layout: &Layout, how: &CbSem) -> Vec<(&'static str, String)> {
    let yes = |on: bool| if on { "Yes" } else { "No" }.to_string();
    vec![
        ("Estimator", "Maximum likelihood".into()),
        ("Model", if how.measurement_only { "Only how constructs are measured" } else { "The whole model" }.into()),
        ("Scale of constructs", how.scale.name().into()),
        ("Exogenous constructs covary", yes(how.correlate_exogenous || how.measurement_only)),
        ("Formative indicators covary", yes(how.correlate_formative)),
        ("Means", how.means.name().into()),
        ("Start values", how.start.name().into()),
        ("Most rounds", grouped(how.iterations as usize)),
        ("Stop criterion", power_of_ten(how.stop)),
        ("Numbers that are estimated", grouped(layout.free)),
    ]
}

/// Whether a change belongs to a table.
type Which = fn(&Change) -> bool;

fn changes(all: &[Change], how: &CbSem) -> Option<Section> {
    let mut s = section(
        QUALITY,
        "Modification indices",
        "By how much chi-square would fall at least if one more number were estimated, and what that number would be. 3.84 is significant at 5%. Only make a change that theory agrees with, and one at a time, as all indices change with it.",
    );
    let groups: [(&str, &str, Which); 6] = [
        ("Cross loadings", "Indicator", |c| c.reason == Reason::Missing && matches!(c.of, Param::Loading { .. })),
        ("Covariances of errors", "Between", |c| c.reason == Reason::Missing && matches!(c.of, Param::ErrorCovariance { .. })),
        ("Paths", "Path", |c| c.reason == Reason::Missing && matches!(c.of, Param::Path { .. })),
        ("Covariances of constructs", "Between", |c| c.reason == Reason::Missing && matches!(c.of, Param::Covariance { .. })),
        ("Fixed numbers", "Number", |c| c.reason == Reason::Fixed),
        ("Equal numbers", "Number", |c| c.reason == Reason::Equal),
    ];
    for (title, of, which) in groups {
        let columns = vec![Column::new("Modification index"), Column::new("P values"), Column::new("Expected change"), Column::new("Expected change, standardized")];
        let rows: Vec<Row> = all.iter().filter(|c| which(c)).take(CHANGES).map(|c| row(&c.name, [c.index, c.p, c.change, c.standard])).collect();
        if !rows.is_empty() {
            s.tables.push(table(title, of, columns, rows));
        }
    }
    if s.tables.is_empty() {
        return None;
    }
    if how.changes_from > 0.0 {
        s.about += &format!(" Only those from {} are listed.", short(how.changes_from));
    }
    s.charts.push(bars("The largest modification indices", all.iter().take(20).map(|c| (c.name.clone(), c.index)), None));
    Some(s)
}

fn residuals(m: &Made, e: &CbEstimate) -> Option<Section> {
    let names = &m.layout.variables;
    let mut s = section(
        QUALITY,
        "Residuals",
        "How far the covariances in the data are from those that the model implies. In standard errors, values beyond 2.58 show what the model doesn't explain well. As correlations, values beyond 0.10 do.",
    );
    let size = |i: usize, j: usize| (e.observed[(i, i)] * e.observed[(j, j)]).sqrt();
    let gap = |i: usize, j: usize| (e.observed[(i, j)] - e.implied[(i, j)]) / size(i, j);
    let mut pairs: Vec<(usize, usize)> = (0..names.len()).flat_map(|i| (0..i).map(move |j| (j, i))).collect();
    pairs.sort_by(|a, b| e.residuals[*b].abs().total_cmp(&e.residuals[*a].abs()));
    pairs.retain(|p| e.residuals[*p].is_finite());
    if pairs.is_empty() {
        return None;
    }
    let rows = pairs.iter().take(20).map(|&(i, j)| row(format!("{} ↔ {}", names[i], names[j]), [e.residuals[(i, j)], gap(i, j), e.observed[(i, j)] / size(i, j), e.implied[(i, j)] / size(i, j)]));
    let columns = vec![Column::with("In standard errors", Rule::Residual), Column::new("As a correlation"), Column::new("Correlation in the data"), Column::new("As the model implies")];
    s.tables.push(table("The largest residuals", "Between", columns, rows.collect()));
    let all: Vec<usize> = (0..names.len()).collect();
    s.tables.extend(m.half("In standard errors", names, &all, Some(Rule::Residual), true, &|i, j| e.residuals[(i, j)]));
    s.tables.extend(m.half("As correlations", names, &all, None, true, &gap));
    s.tables.iter_mut().filter(|t| t.of.is_empty()).for_each(|t| t.of = "Indicator".into());
    Some(s)
}

/// Every number of the model, and where its value comes from.
fn numbers(layout: &Layout, e: &CbEstimate) -> Section {
    let mut s = section(DETAILS, "Numbers of the model", "Everything that the model consists of: what is fixed, what is equal, and where the estimation began.");
    let rows = layout.numbers.iter().zip(&e.numbers).zip(&e.began).map(|((n, v), began)| {
        let how = match (n.role, &n.label) {
            (Role::Fixed(_), _) if n.given => "Fixed by a constraint".into(),
            (Role::Fixed(_), _) => "Fixed".into(),
            (Role::Free(_), Some(label)) => format!("Estimated, equal: {label}"),
            (Role::Free(_), None) => "Estimated".into(),
        };
        Row { name: n.name.clone(), cells: vec![Cell::text(how), Cell::number(*began).filter(|_| matches!(n.role, Role::Free(_))), Cell::number(v.value)] }
    });
    s.tables.push(table("Numbers", "Number", vec![Column::new("How"), Column::new("Start"), Column::new("Result")], rows.collect()));
    s
}

fn covariances(m: &Made, e: &CbEstimate) -> Option<Section> {
    let names = &m.layout.variables;
    let all: Vec<usize> = (0..names.len()).collect();
    let mut s = section(DETAILS, "Covariances of indicators", "What the model was estimated from, over all rows, and what it implies.");
    for (title, which) in [("In the data", &e.observed), ("As the model implies", &e.implied)] {
        s.tables.extend(m.half(title, names, &all, None, true, &|i, j| which[(i, j)]));
    }
    if m.layout.means {
        let rows = names.iter().enumerate().map(|(i, name)| row(name, [e.observed_means[i], e.implied_means[i]])).collect();
        s.tables.push(table("Means", "Indicator", vec![Column::new("In the data"), Column::new("As the model implies")], rows));
    }
    s.tables.iter_mut().filter(|t| t.of.is_empty()).for_each(|t| t.of = "Indicator".into());
    (!s.tables.is_empty()).then_some(s)
}

/// What the bootstrap found.
#[allow(clippy::too_many_arguments)]
pub fn cb_bootstrap_report(about: &About, model: &Model, layout: &Layout, sample: &Sample, how: &CbSem, set: &Bootstrap, e: &CbEstimate, b: &Bootstrapped) -> Report {
    let m = Made::new(layout, model);
    let k = layout.constructs;
    let names = &layout.names[..k];
    let judged = Judged::new(set, b);
    let mut sections = Vec::new();
    let of = |part: Part, kind: Kind| -> Vec<(String, &Tested)> {
        // What is fixed can't be tested, but its standardized value can.
        let free = |i: usize| part != Part::Numbers || matches!(layout.numbers[i].role, Role::Free(_));
        m.of(kind).into_iter().filter(|(_, i)| free(*i)).filter_map(|(name, i)| Some((name, b.part(part)?.get(i)?))).filter(|(_, t)| t.original.is_finite()).collect()
    };
    let places = |part: Part, pairs: &[(usize, usize)]| -> Vec<(String, &Tested)> { pairs.iter().filter_map(|(f, t)| Some((m.arrow(*f, *t), b.part(part)?.get(f * k + t)?))).collect() };
    let both = |s: &mut Section, lower: &str, of: &str, even: &[(String, &Tested)], raw: &[(String, &Tested)]| {
        judged.add(s, &format!("Standardized {lower}"), of, even, true);
        let charts = s.charts.len();
        judged.add(s, &format!("Unstandardized {lower}"), of, raw, true);
        // The standardized ones are easier to compare.
        s.charts.truncate(charts);
    };
    let mut add = |title: &str, text: &str, kinds: &[Kind]| {
        let mut s = section(RESULTS, title, text);
        for (kind, _, lower, what) in KINDS.iter().filter(|(kind, ..)| kinds.contains(kind)) {
            both(&mut s, lower, what, &of(Part::Standardized, *kind), &of(Part::Numbers, *kind));
        }
        if !s.tables.is_empty() {
            sections.push(s);
        }
    };
    add(
        "Path coefficients",
        "Whether each path differs from zero by more than chance. It does if its p value is at most the significance level, and then its confidence interval doesn't hold zero either.",
        &[Kind::Path],
    );
    add("Outer loadings", "Whether each indicator shows something of its construct by more than chance.", &[Kind::Loading, Kind::Weight]);
    add("Covariances", "Whether what the model doesn't explain goes together by more than chance.", &[Kind::Covariance, Kind::Cause, Kind::Error]);
    add("Variances", "How sure the variances are.", &[Kind::Variance, Kind::ErrorVariance]);
    add("Means and intercepts", "How sure the means and intercepts are.", &[Kind::Mean, Kind::Intercept]);
    let (over, all) = (m.reached(true), m.reached(false));
    if !all.is_empty() {
        let mut s = section(RESULTS, "Total effects", "The path between two constructs and all indirect effects together.");
        both(&mut s, "total effects", "From and to", &places(Part::TotalStandardized, &all), &places(Part::Total, &all));
        sections.insert(1, s);
    }
    if !over.is_empty() {
        let mut s = section(RESULTS, "Indirect effects", "Whether constructs in between carry an effect on. This is the test for mediation.");
        let ways: Vec<String> = (0..layout.chains.len()).map(|i| m.chain(i)).collect();
        both(&mut s, "specific indirect effects", "Way", &judged.named(Part::SpecificStandardized, &ways), &judged.named(Part::Specific, &ways));
        both(&mut s, "total indirect effects", "From and to", &places(Part::IndirectStandardized, &over), &places(Part::Indirect, &over));
        sections.insert(1, s);
    }

    if set.complete {
        if let Some(c) = &b.chi2 {
            let mut s = section(
                QUALITY,
                "Model fit",
                "How large chi-square would be by chance alone if the model were right (Bollen-Stine bootstrap). It doesn't need answers that are normally distributed. A p value of 0.05 or more means that the model may well be right.",
            );
            let columns = ["Original sample (O)", "Sample mean (M)", "95%", "99%", "P values"].map(Column::new).to_vec();
            s.tables.push(table("Chi-square", "Measure", columns, vec![row("Chi-square", [c.original, c.mean, c.bounds[0], c.bounds[1], c.p])]));
            sections.push(s);
        }
        let mut s = section(QUALITY, "R-square", "How sure the explained variance is.");
        judged.add(&mut s, "R-square", "Construct", &judged.named(Part::R2, names), true);
        if !s.tables.is_empty() {
            sections.push(s);
        }
        let mut s = section(QUALITY, "Reliability and validity", "How sure the reliability of the reflective constructs is. An interval that lies above 0.70, or 0.50 for AVE, leaves little doubt.");
        for (part, title) in [(Part::Alpha, "Cronbach's alpha (standardized)"), (Part::RhoC, "Composite reliability (rho_c)"), (Part::Ave, "Average variance extracted (AVE)")] {
            judged.add(&mut s, title, "Construct", &judged.named(part, names), true);
        }
        if !s.tables.is_empty() {
            sections.push(s);
        }
        let pairs: Vec<String> = (0..k).flat_map(|a| (0..a).map(move |b| (a, b))).map(|(a, b)| format!("{} ↔ {}", names[a], names[b])).collect();
        let mut s = section(
            QUALITY,
            "Discriminant validity",
            "Two constructs differ if the upper end of their HTMT interval is below 0.90, or below 0.85 if they are quite different things. This is best tested in one direction.",
        );
        judged.add(&mut s, "Heterotrait-monotrait ratio (HTMT)", "Constructs", &judged.named(Part::Htmt, &pairs), false);
        judged.add(&mut s, "Correlations of the constructs", "Constructs", &judged.named(Part::Correlations, &pairs), true);
        if !s.tables.is_empty() {
            sections.push(s);
        }
    }
    let (more_settings, mut notes) = drawing(set, b);
    sections.push(details(about, sample, settings(layout, how).into_iter().chain(more_settings).collect()));
    notes.extend(more(layout, sample));
    notes.extend(e.notes.iter().cloned());

    let drawn = m.drawn();
    let get = |part: Part, of: fn(&Tested) -> f64| move |i: usize| b.part(part).and_then(|p| p.get(i)).map_or(f64::NAN, of);
    let (raw, even) = (get(Part::Numbers, |t| t.original), get(Part::Standardized, |t| t.original));
    let (raw_p, even_p, even_t) = (get(Part::Numbers, |t| t.p), get(Part::Standardized, |t| t.p), get(Part::Standardized, |t| t.t));
    let kinds: [(&str, Of, Option<Of>); 4] =
        [("Standardized # and p values", &even, Some(&even_p)), ("Unstandardized # and p values", &raw, Some(&raw_p)), ("P values", &even_p, None), ("T values", &even_t, None)];
    let marks = m.marks(drawn.as_ref().unwrap_or(model), vec![mark("R-square", &e.r2)], &kinds, 0);
    Report {
        format: FORMAT,
        method: format!("{} bootstrapping", method(layout)),
        model_name: about.model_name.clone(),
        data_name: about.data_name.clone(),
        notes,
        model: model.clone(),
        drawn,
        marks,
        sections,
        segments: Vec::new(),
    }
}
