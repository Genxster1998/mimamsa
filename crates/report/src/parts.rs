//! What the reports of all methods are put together from.

use mimamsa_data::{Gaps, count, grouped, short};
use mimamsa_model::Model;
use mimamsa_stats::{Bootstrap, Bootstrapped, Hold, Normality, Part, Plan, Pls, Sample, Scheme, Tested, USUAL, Units};

use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Rule, Section, Table};

/// What a report says about where its numbers come from.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub model_name: String,
    pub data_name: String,
    /// Which rows were used, if not all: the name of the group, or the filter in words.
    pub group: Option<String>,
}

pub(crate) const RESULTS: &str = "Final results";
pub(crate) const QUALITY: &str = "Quality criteria";
pub(crate) const DETAILS: &str = "Details";
/// Matrices with more rows or columns are left out. Their lists say the same.
pub(crate) const LARGE: usize = 60;
/// More histograms than this in a section help nobody.
pub(crate) const HISTOGRAMS: usize = 40;

pub(crate) fn table(title: &str, of: &str, columns: Vec<Column>, rows: Vec<Row>) -> Table {
    Table { title: title.into(), of: of.into(), columns, rows }
}

pub(crate) fn row(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Row {
    Row { name: name.into(), cells: values.into_iter().map(Cell::number).collect() }
}

/// What depends on a moderator, with a column for each place where that is
/// held. Moderators that are held at other places get a table of their own.
pub(crate) fn at_places(title: &str, of: &str, rows: impl IntoIterator<Item = (Row, Vec<Hold>)>) -> Vec<Table> {
    let mut all: Vec<(Vec<Hold>, Vec<Row>)> = Vec::new();
    for (row, holds) in rows {
        match all.iter_mut().find(|(places, _)| *places == holds) {
            Some((_, own)) => own.push(row),
            None => all.push((holds, vec![row])),
        }
    }
    let one = |(holds, rows): (Vec<Hold>, Vec<Row>)| {
        let names: Vec<String> = holds.iter().map(Hold::name).collect();
        let title = if holds == USUAL { title.to_string() } else { format!("{title} at {}", names.join(" and ")) };
        table(&title, of, names.iter().map(|n| Column::new(format!("At {n}"))).collect(), rows)
    };
    all.into_iter().map(one).collect()
}

/// A moderator and where it is held, as on a line of a chart.
pub(crate) fn held(name: &str, hold: &Hold) -> String {
    match hold {
        Hold::Deviations(by) if *by != 0.0 => format!("{name} {}", hold.name()),
        _ => format!("{name} at {}", hold.name()),
    }
}

/// How far something is from being normally distributed.
pub(crate) fn normal(title: &str, of: &str, all: impl IntoIterator<Item = (String, Normality)>) -> Table {
    let columns = ["Cramér-von Mises statistic", "P values", "Skewness", "Excess kurtosis"].map(Column::new).to_vec();
    table(title, of, columns, all.into_iter().map(|(name, n)| row(name, [n.w, n.p, n.skewness, n.kurtosis])).collect())
}

pub(crate) fn section(group: &str, title: &str, about: &str) -> Section {
    Section { group: group.into(), title: title.into(), about: about.into(), ..Section::default() }
}

pub(crate) fn bars(title: &str, bars: impl IntoIterator<Item = (String, f64)>, rule: Option<Rule>) -> Chart {
    Chart::Bars { title: title.into(), bars: bars.into_iter().filter(|(_, v)| v.is_finite()).collect(), rule }
}

/// One number for each construct, where there is one.
pub(crate) fn mark(name: &str, values: &[f64]) -> Mark {
    Mark { name: name.into(), values: values.iter().map(|v| Some(*v).filter(|v| v.is_finite())).collect(), beside: None }
}

pub(crate) fn missing(sample: &Sample) -> Option<String> {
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

pub(crate) fn details(about: &About, sample: &Sample, settings: Vec<(&str, String)>) -> Section {
    details_of(about, sample, sample.cases, settings)
}

/// The same for several samples, which have this many rows together.
pub(crate) fn details_of(about: &About, sample: &Sample, cases: usize, settings: Vec<(&str, String)>) -> Section {
    let mut s = section(DETAILS, "Settings", "What was calculated, and how.");
    let mut all = vec![("Model", about.model_name.clone()), ("Data", about.data_name.clone())];
    if let Some(group) = &about.group {
        all.push(("Rows", group.clone()));
    }
    all.push(("Rows", grouped(cases)));
    if sample.has_rows() {
        all.push(("Missing answers", sample.gaps.name().into()));
    }
    all.extend(settings);
    s.tables.push(table("Settings", "Setting", vec![Column::new("Value")], all.into_iter().map(|(name, value)| Row { name: name.into(), cells: vec![Cell::text(value)] }).collect()));
    s
}

pub(crate) fn indicators(names: &[String], sample: &Sample) -> Section {
    let mut s = section(DETAILS, "Indicators", "The indicators in the rows that were used.");
    let rows = names.iter().enumerate().map(|(i, name)| row(name, [sample.means[i], sample.deviations[i]])).collect();
    s.tables.push(table("Mean and spread", "Indicator", vec![Column::new("Mean"), Column::new("Standard deviation")], rows));
    let k = names.len();
    if k <= LARGE {
        let half = |i: usize| Row { name: names[i].clone(), cells: (0..k).map(|j| if j <= i { Cell::number(sample.correlations[(i, j)]) } else { None }).collect() };
        s.tables.push(table("Correlations", "Indicator", names.iter().map(Column::new).collect(), (0..k).map(half).collect()));
    }
    s
}

/// Such as "2.5%".
pub(crate) fn percent(part: f64) -> String {
    format!("{}%", short((part * 1e5).round() / 1e3))
}

/// What estimates a model in this way.
pub(crate) fn method(how: &Pls) -> &'static str {
    match how.scheme {
        Scheme::Gsca => "GSCA",
        _ if how.consistent => "Consistent PLS-SEM",
        _ => "PLS-SEM",
    }
}

/// How a PLS-SEM model is estimated, for the settings of all that is made from it.
pub(crate) fn algorithm(how: &Pls) -> Vec<(&'static str, String)> {
    let mut all = vec![("Algorithm", method(how).to_string())];
    if how.iterations == 0 || how.scheme != Scheme::Gsca {
        all.push(("Weighting scheme", if how.iterations == 0 { "None (sum scores)" } else { how.scheme.name() }.into()));
    }
    if how.consistent {
        all.push(("Weights are found with", if how.connect_all { "All constructs connected" } else { "The paths of the model" }.into()));
    }
    if let Some(weight) = &how.weight {
        all.push(("Rows are weighted by", weight.clone()));
    }
    // By value, as most constructs have one indicator that counts and others that don't.
    let mut starts: Vec<(f64, Vec<&str>)> = Vec::new();
    for s in how.starting_weights.iter().filter(|s| s.weight != 1.0) {
        match starts.iter_mut().find(|(w, _)| *w == s.weight) {
            Some((_, names)) => names.push(&s.indicator),
            None => starts.push((s.weight, vec![&s.indicator])),
        }
    }
    if !starts.is_empty() {
        let of = |(weight, names): (f64, Vec<&str>)| format!("{} for {}", short(weight), names.join(", "));
        all.push(("Starting weights", format!("{}; 1 for all others", starts.into_iter().map(of).collect::<Vec<_>>().join("; "))));
    }
    all.push(("Results", how.units.name().into()));
    all
}

/// The same for methods that only know standardized results of plain PLS-SEM.
pub(crate) fn plain(how: &Pls) -> Vec<(&'static str, String)> {
    algorithm(&Pls { consistent: false, units: Units::Standardized, ..how.clone() })
}

pub(crate) fn finished(about: &About, model: &Model, method: &str, notes: Vec<String>, marks: Marks, mut sections: Vec<Section>) -> Report {
    for s in &mut sections {
        s.charts = std::mem::take(&mut s.charts).into_iter().filter_map(Chart::whole).collect();
    }
    Report {
        format: 2,
        method: method.into(),
        title: String::new(),
        model_name: about.model_name.clone(),
        data_name: about.data_name.clone(),
        notes,
        model: model.clone(),
        drawn: None,
        marks,
        sections,
        segments: Vec::new(),
        groups: Vec::new(),
    }
}

/// Results that are of data alone, without a model that somebody drew.
pub(crate) fn findings(about: &About, method: &str, title: String, notes: Vec<String>, sections: Vec<Section>) -> Report {
    Report { format: 3, title, ..finished(about, &Model::default(), method, notes, Marks::default(), sections) }
}

/// The settings of results that come from rows with all answers.
pub(crate) fn settings(about: &About, rows: usize, all: Vec<(&str, String)>) -> Section {
    let mut s = section(DETAILS, "Settings", "What was calculated, and how.");
    let model = Some(&about.model_name).filter(|m| !m.is_empty());
    let mut lines: Vec<_> = model.map(|m| ("Model", m.clone())).into_iter().chain([("Data", about.data_name.clone())]).collect();
    lines.extend(about.group.iter().map(|group| ("Rows", group.clone())));
    lines.push(("Rows", grouped(rows)));
    lines.extend(all);
    s.tables.push(table("Settings", "Setting", vec![Column::new("Value")], lines.into_iter().map(|(name, value)| Row { name: name.into(), cells: vec![Cell::text(value)] }).collect()));
    s
}

/// Where the numbers of paths belong on the picture of a model: its paths, then
/// its moderators.
pub(crate) fn on_paths(model: &Model, plan: &Plan, of: impl Fn(usize, usize) -> f64) -> Vec<Option<f64>> {
    let node = |name: &str| plan.names.iter().position(|n| n == name);
    let some = |from: Option<usize>, to: &str| from.zip(node(to)).map(|(from, to)| of(from, to)).filter(|v| v.is_finite());
    let paths = model.paths.iter().map(|p| some(node(&p.from), &p.to));
    let products = model.moderations.iter().map(|m| {
        let mut wanted: Vec<Option<usize>> = m.factors().map(|f| node(f)).collect();
        wanted.sort_unstable();
        let product = plan.products.iter().position(|p| {
            let mut factors: Vec<Option<usize>> = p.factors.iter().copied().map(Some).collect();
            factors.sort_unstable();
            factors == wanted
        });
        some(product.map(|p| p + plan.constructs()), &m.to)
    });
    paths.chain(products).collect()
}

/// What to know about rows that lack an answer.
pub(crate) fn lacking(rows: usize, left_out: usize) -> Option<String> {
    let all = |n: usize| count(n, "row", "rows");
    let were = |n: usize| if n == 1 { "was" } else { "were" };
    (left_out > 0).then(|| format!("{} with missing answers {} left out. {} {} used.", all(left_out), were(left_out), all(rows), were(rows)))
}

/// What the bootstrap says about these results, by their names.
#[derive(Clone, Copy)]
pub(crate) struct Judged<'a> {
    pub level: f64,
    pub ends: [f64; 2],
    pub b: &'a Bootstrapped,
}

impl<'a> Judged<'a> {
    pub fn new(settings: &Bootstrap, b: &'a Bootstrapped) -> Self {
        let level = settings.level;
        Self { level, ends: if settings.one_tailed { [level, 1.0 - level] } else { [level / 2.0, 1.0 - level / 2.0] }, b }
    }

    pub fn add(&self, s: &mut Section, title: &str, of: &str, results: &[(String, &Tested)], test: bool) {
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

    pub fn named<'b>(&'b self, part: Part, names: &[String]) -> Vec<(String, &'b Tested)> {
        names.iter().cloned().zip(self.b.part(part).unwrap_or_default()).filter(|(_, t)| t.original.is_finite()).collect()
    }
}

/// The settings of a bootstrap, and what to know about it.
pub(crate) fn drawing(settings: &Bootstrap, b: &Bootstrapped) -> (Vec<(&'static str, String)>, Vec<String>) {
    let all = vec![
        ("Samples", grouped(b.samples as usize)),
        ("Seed", b.seed.to_string()),
        ("Confidence intervals", settings.interval.name().into()),
        ("Test", if settings.one_tailed { "One-tailed" } else { "Two-tailed" }.into()),
        ("Significance level", short(settings.level)),
    ];
    let mut notes = Vec::new();
    if b.failed > 0 {
        notes.push(format!("The model couldn't be estimated in {} of {}. They were left out.", grouped(b.failed as usize), count(b.samples as usize, "sample", "samples")));
    }
    if settings.samples < 5000 {
        notes.push("With so few samples, results change a little from one seed to another. Use 10,000 for what you publish.".into());
    }
    (all, notes)
}

/// Such as "10⁻⁷".
pub(crate) fn power_of_ten(stop: u32) -> String {
    format!("10⁻{}", stop.to_string().chars().map(|c| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(c as usize - 48).unwrap_or(c)).collect::<String>())
}
