//! Descriptions, frequencies, t-tests, crosstabs and correlations.

use mimamsa_data::{Tally, count, grouped, listed};
use mimamsa_stats::{
    Adjust, Checked, CompareMeans, CompareWith, Correlate, Correlation, Correlations, CrossTabulate, Crossed, Describe, Described, Descriptions, Lacking, Mat, MeansCompared, MeansTested, Shape, Size,
    Strength, Tried,
};

use crate::chart::GROUPS;
use crate::parts::{About, HISTOGRAMS, LARGE, QUALITY, RESULTS, bars, findings, lacking, percent, row, section, settings, table};
use crate::{Boxed, Cell, Chart, Column, Report, Row, Rule, Trace, number};

/// Columns for both ends of an interval.
pub(crate) fn ends(level: f64, one_tailed: bool) -> [Column; 2] {
    let out = if one_tailed { level } else { level / 2.0 };
    [out, 1.0 - out].map(|e| Column::new(percent(e)))
}

/// How often values are in each step, next to a normal distribution.
pub(crate) fn histogram(title: String, across: &str, shape: &Shape, normal: Option<[f64; 2]>) -> Chart {
    Chart::Spread { title, across: across.into(), range: shape.range, counts: shape.counts.clone(), normal }
}

/// Values against those of a normal distribution.
pub(crate) fn against_normal(title: String, up: &str, shape: &Shape, mean: f64, deviation: f64) -> Chart {
    let [first, last] = [shape.quantiles.first(), shape.quantiles.last()].map(|p| p.map_or(0.0, |p| p[0]));
    Chart::Plot {
        title,
        across: "Standard deviations of a normal distribution".into(),
        up: up.into(),
        dots: shape.quantiles.clone(),
        lines: vec![Trace::new("", [first, last].map(|x| [x, mean + x * deviation]).to_vec())],
    }
}

pub(crate) fn boxed(name: impl Into<String>, five: [f64; 5], mean: f64, shape: &Shape) -> Boxed {
    Boxed { name: name.into(), five: [shape.whiskers[0], five[1], five[2], five[3], shape.whiskers[1]], mean, beyond: shape.beyond.clone() }
}

/// The value and the p value of a test that may not be there.
pub(crate) fn pair(test: Option<Checked>) -> [f64; 2] {
    test.map_or([f64::NAN; 2], |t| [t.value, t.p])
}

pub fn describe_report(about: &About, how: &Describe, d: &Descriptions) -> Report {
    let grouped_by = !d.groups.is_empty();
    let of = if grouped_by { "Variable and group" } else { "Variable" };
    let called = |one: &Described| one.group.map_or_else(|| one.variable.clone(), |g| format!("{}, {}", one.variable, d.groups[g]));
    let mut sections = Vec::new();

    let mut s = section(
        RESULTS,
        "Descriptive statistics",
        "Where the middle of the answers is, and how far they spread. Half of all answers lie between the lower and the upper quartile. The mean moves with a few extreme answers, and the median doesn't. The interval says where the mean of all people is likely to be, if these rows are a random sample of them.",
    );
    let columns = vec![
        Column::whole("Rows"),
        Column::whole("Missing"),
        Column::new("Mean"),
        Column::new("Standard deviation"),
        Column::new("Lowest"),
        Column::new("Lower quartile"),
        Column::new("Median"),
        Column::new("Upper quartile"),
        Column::new("Highest"),
    ];
    let line = |one: &Described| {
        let (s, [low, first, median, third, high]) = (&one.spreading, one.spreading.five);
        row(called(one), [s.rows as f64, one.missing as f64, s.mean, s.deviation, low, first, median, third, high])
    };
    s.tables.push(table("Middle and spread", of, columns, d.all.iter().map(line).collect()));
    let [low, high] = ends(how.level, false);
    let line = |one: &Described| row(called(one), [one.spreading.mean, one.spreading.error, one.spreading.interval[0], one.spreading.interval[1], one.spreading.deviation.powi(2)]);
    s.tables.push(table("How sure the mean is", of, vec![Column::new("Mean"), Column::new("Standard error"), low, high, Column::new("Variance")], d.all.iter().map(line).collect()));
    if grouped_by {
        for all in d.all.chunk_by(|a, b| a.variable == b.variable).take(HISTOGRAMS) {
            let variable = &all[0].variable;
            let some = all.iter().filter(|o| o.spreading.rows > 0);
            s.charts.push(Chart::Boxes {
                title: format!("{variable} by {}", how.by),
                across: variable.clone(),
                boxes: some.map(|o| boxed(o.group.map_or("", |g| &d.groups[g]), o.spreading.five, o.spreading.mean, &o.shape)).collect(),
            });
        }
    }
    sections.push(s);

    let some: Vec<&Described> = d.all.iter().filter(|o| o.spreading.rows > 0).take(HISTOGRAMS).collect();
    let mut s = section(
        RESULTS,
        "Distributions",
        "How often there are which answers. The line is the normal distribution with the same mean and standard deviation. In the box plots, half of all answers lie in the box, the line in it is the median, and dots are answers that are far out.",
    );
    for one in &some {
        s.charts.push(histogram(called(one), &one.variable, &one.shape, Some([one.spreading.mean, one.spreading.deviation])));
        if !grouped_by {
            s.charts.push(Chart::Boxes { title: format!("{}, box plot", one.variable), across: one.variable.clone(), boxes: vec![boxed("", one.spreading.five, one.spreading.mean, &one.shape)] });
        }
    }
    sections.push(s);

    let mut s = section(
        QUALITY,
        "Normal distribution",
        "Whether answers are normally distributed. Skewness is above 0 if the longer tail is on the high side, and kurtosis is above 0 if there are more answers far out. Small p values speak against a normal distribution. In large samples they do so for differences that don't matter, so look at the charts, too: dots on the line are normally distributed. Answers on a scale with few points never are, strictly speaking.",
    );
    let columns = vec![
        Column::new("Skewness"),
        Column::new("Standard error of skewness"),
        Column::new("Kurtosis"),
        Column::new("Standard error of kurtosis"),
        Column::new("Shapiro–Wilk W"),
        Column::with("P value of W", Rule::Holds(how.level)),
        Column::new("Kolmogorov–Smirnov D"),
        Column::with("P value of D", Rule::Holds(how.level)),
    ];
    let line = |one: &Described| {
        let (s, [w, pw], [k, pk]) = (&one.spreading, pair(one.spreading.shapiro), pair(one.spreading.lilliefors));
        row(called(one), [s.skewness[0], s.skewness[1], s.kurtosis[0], s.kurtosis[1], w, pw, k, pk])
    };
    s.tables.push(table("Shape and tests", of, columns, d.all.iter().map(line).collect()));
    s.charts.extend(some.iter().filter(|o| o.spreading.deviation > 0.0).map(|o| against_normal(called(o), "Answer", &o.shape, o.spreading.mean, o.spreading.deviation)));
    sections.push(s);

    let mut all = vec![("Significance level", mimamsa_data::short(how.level)), ("Quartiles", "As in R and Excel".into()), ("Kolmogorov–Smirnov test", "With Lilliefors's correction".into())];
    if grouped_by {
        all.insert(0, ("Groups", how.by.clone()));
    }
    sections.push(settings(about, d.rows, all));
    let mut notes = Vec::new();
    if d.without > 0 {
        notes.push(format!("{} without a value for {} left out.", if d.without == 1 { "1 row was".into() } else { format!("{} rows were", grouped(d.without)) }, how.by));
    }
    if d.all.iter().any(|o| o.spreading.rows > 5000) {
        notes.push("Shapiro and Wilk's test isn't made for more than 5,000 rows, so it is left out there.".into());
    }
    findings(about, "Descriptive statistics", titled_by("Descriptive statistics", &how.variables, &how.by), notes, sections)
}

/// Such as "T-tests of SAT1 by region".
pub(crate) fn titled_by(what: &str, variables: &[String], by: &str) -> String {
    let of = match variables {
        all if all.len() <= 3 => listed(all),
        all => count(all.len(), "variable", "variables"),
    };
    if by.is_empty() { format!("{what} of {of}") } else { format!("{what} of {of} by {by}") }
}

/// How often there are which values of a variable.
#[derive(Clone, Debug, Default)]
pub struct Counts {
    pub variable: String,
    /// The label of the variable, or nothing.
    pub label: String,
    pub tally: Tally,
    /// What each value stands for, or nothing.
    pub labels: Vec<String>,
    pub missing: usize,
}

pub fn frequencies_report(about: &About, by_count: bool, rows: usize, all: &[Counts]) -> Report {
    let mut sections = Vec::new();
    let mut few = Vec::new();
    for c in all {
        let about = if c.label.is_empty() { String::new() } else { format!("{}. ", c.label.trim_end_matches('.')) };
        let mut s = section(
            RESULTS,
            &c.variable,
            &format!("{about}How many rows have which value. Valid percentages are of the rows that have a value{}.", if by_count { "" } else { ", and the last column adds them up from the top" }),
        );
        let valid = (rows - c.missing) as f64;
        let shown = |i: usize| {
            let value = c.tally.values[i].value.exact();
            if c.labels[i].is_empty() || c.labels[i] == value { value } else { format!("{value} {}", c.labels[i]) }
        };
        let mut order: Vec<usize> = (0..c.tally.values.len()).collect();
        if by_count {
            order.sort_by_key(|i| std::cmp::Reverse(c.tally.values[*i].count));
        }
        let (mut sum, mut lines) = (0.0, Vec::new());
        for i in &order {
            let n = c.tally.values[*i].count as f64;
            sum += n;
            lines.push(row(shown(*i), [n, 100.0 * n / rows as f64, 100.0 * n / valid, 100.0 * sum / valid]));
        }
        let listed = sum;
        if listed < valid {
            few.push(c.variable.clone());
            lines.push(row("All other values", [valid - listed, 100.0 * (valid - listed) / rows as f64, 100.0 * (valid - listed) / valid, 100.0]));
        }
        if c.missing > 0 {
            lines.push(row("Missing", [c.missing as f64, 100.0 * c.missing as f64 / rows as f64, f64::NAN, f64::NAN]));
        }
        lines.push(row("All rows", [rows as f64, 100.0, if valid > 0.0 { 100.0 } else { f64::NAN }, f64::NAN]));
        let columns = vec![Column::whole("Rows"), Column::new("Percent"), Column::new("Valid percent"), Column::new("Percent so far")];
        s.tables.push(table(&format!("Values of {}", c.variable), "Value", columns, lines));
        s.charts.push(bars(&format!("{}, valid percent", c.variable), order.iter().map(|i| (shown(*i), 100.0 * c.tally.values[*i].count as f64 / valid)), None));
        sections.push(s);
    }
    sections.push(settings(about, rows, vec![("Order of the values", if by_count { "Most frequent first" } else { "From low to high" }.into())]));
    let notes = (!few.is_empty()).then(|| format!("{} {} many different values. Only the most frequent are listed.", listed(&few), if few.len() == 1 { "has" } else { "have" }));
    let names: Vec<String> = all.iter().map(|c| c.variable.clone()).collect();
    findings(about, "Frequencies", titled_by("Frequencies", &names, ""), notes.into_iter().collect(), sections)
}

/// How large a difference in standard deviations is (Cohen).
fn large(d: f64) -> &'static str {
    match d.abs() {
        d if !d.is_finite() => "",
        d if d < 0.2 => "Very small",
        d if d < 0.5 => "Small",
        d if d < 0.8 => "Medium",
        _ => "Large",
    }
}

fn differences(how: &CompareMeans) -> Vec<Column> {
    let mut all = vec![Column::new("Mean difference"), Column::new("Standard error"), Column::new("T value"), Column::new("Degrees of freedom"), Column::with("P value", Rule::P(how.level))];
    all.extend(ends(how.level, how.one_tailed));
    all
}

fn tried(name: &str, t: &Tried) -> Row {
    let d = &t.difference;
    row(name, [d.value, d.error, d.t, t.freedom, d.p, d.interval[0], d.interval[1]])
}

pub fn means_report(about: &About, how: &CompareMeans, m: &MeansTested) -> Report {
    let named = |c: &MeansCompared| c.names.join(" − ");
    let of = if how.against == CompareWith::Pairs { "Variables" } else { "Variable" };
    let mut sections = Vec::new();
    let (title, text) = match how.against {
        CompareWith::Groups => (
            "T-tests",
            format!(
                "Whether the means of {} and {} differ by more than chance would explain. The difference is the first group minus the second. Welch's test is right whether or not the groups spread alike, so prefer it. Student's test supposes that they do.",
                m.groups[0], m.groups[1]
            ),
        ),
        CompareWith::Pairs => ("T-tests", "Whether the means of two variables of the same rows differ by more than chance would explain. The difference is the first one minus the second.".into()),
        CompareWith::Value => ("T-tests", format!("Whether means differ from {} by more than chance would explain.", mimamsa_data::short(how.value))),
    };
    let mut s = section(RESULTS, title, &text);
    if how.against == CompareWith::Groups {
        s.tables.push(table("Welch's t-test", of, differences(how), m.all.iter().filter_map(|c| Some(tried(&named(c), c.welch.as_ref()?))).collect()));
        s.tables.push(table("Student's t-test", of, differences(how), m.all.iter().map(|c| tried(&named(c), &c.test)).collect()));
    } else {
        s.tables.push(table(if how.against == CompareWith::Pairs { "Paired t-tests" } else { "One-sample t-tests" }, of, differences(how), m.all.iter().map(|c| tried(&named(c), &c.test)).collect()));
    }
    let point = |c: &MeansCompared| {
        let d = c.welch.as_ref().unwrap_or(&c.test).difference;
        (named(c), d.value, d.interval)
    };
    s.charts.push(Chart::Intervals { title: "Differences with their intervals".into(), across: "Mean difference".into(), points: m.all.iter().map(point).collect(), limit: Some(0.0) });
    sections.push(s);

    let mut s = section(RESULTS, "Means", "The means that were compared, and how far the answers spread around them.");
    let mut lines = Vec::new();
    for c in &m.all {
        for (i, side) in c.sides.iter().enumerate() {
            let name = match how.against {
                CompareWith::Groups => format!("{}, {}", c.names[0], m.groups[i]),
                CompareWith::Pairs if m.all.len() > 1 => format!("{} ({})", c.names[i], named(c)),
                _ => c.names[i].clone(),
            };
            lines.push(row(name, [side.rows as f64, side.mean, side.deviation, side.error, side.median]));
        }
    }
    let columns = vec![Column::whole("Rows"), Column::new("Mean"), Column::new("Standard deviation"), Column::new("Standard error"), Column::new("Median")];
    s.tables.push(table("Means", if how.against == CompareWith::Groups { "Variable and group" } else { "Variable" }, columns, lines));
    if how.against == CompareWith::Pairs {
        let lines = m.all.iter().map(|c| row(named(c), [c.correlation.unwrap_or(f64::NAN)])).collect();
        s.tables.push(table("How the variables go together", of, vec![Column::new("Correlation")], lines));
    }
    if how.against == CompareWith::Groups && m.all.len() <= LARGE {
        let pairs = m.all.iter().map(|c| (c.names[0].clone(), c.sides.iter().map(|s| s.mean).collect())).collect();
        s.charts.push(Chart::Groups { title: "Means of both groups".into(), names: m.groups.clone(), bars: pairs });
    }
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Effect sizes",
        "How large the differences are, in standard deviations. About 0.2 is small, 0.5 medium and 0.8 large, unless your field has limits of its own. Cohen's d is a bit too large in small samples. Hedges's g is corrected for that.",
    );
    for (i, name) in ["Cohen's d", "Hedges's g"].iter().enumerate() {
        let [low, high] = ends(how.level, false);
        let line = |c: &MeansCompared| {
            let Size { value, interval } = c.effect[i];
            Row { name: named(c), cells: vec![Cell::number(value), Cell::number(interval[0]), Cell::number(interval[1]), Cell::text(large(value))] }
        };
        s.tables.push(table(name, of, vec![Column::new(*name), low, high, Column::new("Size")], m.all.iter().map(line).collect()));
    }
    sections.push(s);

    let groups = how.against == CompareWith::Groups;
    let mut s = section(
        RESULTS,
        "Rank tests",
        &(if groups {
            "The same question without supposing normally distributed answers: does one group tend to have higher answers? (Mann and Whitney's U test, also called Wilcoxon's rank sum test.) "
                .to_string()
        } else {
            "The same question without supposing normally distributed answers: are more and larger differences above zero than below? (Wilcoxon's signed rank test.) ".to_string()
        } + "The effect goes from -1 to 1, and 0 is none. Exact p values are there for small samples without equal values. Then prefer them. P values are two-tailed."),
    );
    let columns = if groups {
        vec![
            Column::new("U"),
            Column::new("Z value"),
            Column::with("P value", Rule::P(how.level)),
            Column::with("Exact p value", Rule::P(how.level)),
            Column::new("Effect"),
            Column::new(format!("Mean rank of {}", m.groups[0])),
            Column::new(format!("Mean rank of {}", m.groups[1])),
        ]
    } else {
        vec![
            Column::new("V"),
            Column::new("Z value"),
            Column::with("P value", Rule::P(how.level)),
            Column::with("Exact p value", Rule::P(how.level)),
            Column::new("Effect"),
            Column::new("Mean rank above"),
            Column::new("Mean rank below"),
        ]
    };
    let line = |c: &MeansCompared| c.ranks.map(|r| row(named(c), [r.value, r.z, r.p, r.exact.unwrap_or(f64::NAN), r.effect, r.means[0], r.means[1]]));
    s.tables.push(table(if groups { "Mann–Whitney U test" } else { "Wilcoxon signed rank test" }, of, columns, m.all.iter().filter_map(line).collect()));
    sections.push(s);

    let mut s = section(
        QUALITY,
        "What t-tests suppose",
        if groups {
            "T-tests suppose normally distributed answers in both groups, which matters less the more rows there are. From about 30 rows in each group on, they are right in most cases. Student's test also supposes that both groups spread alike. If Levene's p value is small, they don't, and Welch's test is the right one."
        } else {
            "T-tests suppose that the differences are normally distributed, which matters less the more rows there are. From about 30 rows on, they are right in most cases. Otherwise look at the rank tests."
        },
    );
    if groups {
        let line = |c: &MeansCompared| c.levene.map(|[mean, median]| row(named(c), [mean.value, mean.freedom[0], mean.freedom[1], mean.p, median.value, median.p]));
        let columns = vec![
            Column::new("F by means"),
            Column::whole("First degrees of freedom"),
            Column::whole("Second degrees of freedom"),
            Column::with("P value by means", Rule::Holds(how.level)),
            Column::new("F by medians"),
            Column::with("P value by medians", Rule::Holds(how.level)),
        ];
        s.tables.push(table("Whether the groups spread alike (Levene)", of, columns, m.all.iter().filter_map(line).collect()));
    }
    let columns = vec![Column::new("W"), Column::with("P value", Rule::Holds(how.level))];
    let lines = if groups {
        m.all.iter().flat_map(|c| c.sides.iter().zip(&m.groups).map(|(s, g)| row(format!("{}, {g}", c.names[0]), pair(s.shapiro)))).collect()
    } else {
        m.all.iter().map(|c| row(named(c), pair(c.shapiro))).collect()
    };
    s.tables.push(table("Whether answers are normally distributed (Shapiro–Wilk)", if groups { "Variable and group" } else { of }, columns, lines));
    sections.push(s);

    let rows = m.all.iter().map(|c| c.sides[0].rows + if groups { c.sides[1].rows } else { 0 }).max().unwrap_or(0);
    let mut all = match how.against {
        CompareWith::Groups => vec![("Compared", "Two groups".to_string()), ("Groups are in", how.by.clone()), ("First group", m.groups[0].clone()), ("Second group", m.groups[1].clone())],
        CompareWith::Pairs => vec![("Compared", "Two variables of the same rows".into())],
        CompareWith::Value => vec![("Compared", "With a value".into()), ("Value", mimamsa_data::short(how.value))],
    };
    all.extend([("Test", if how.one_tailed { "One-tailed" } else { "Two-tailed" }.to_string()), ("Significance level", mimamsa_data::short(how.level))]);
    sections.push(settings(about, rows, all));
    let gaps = m.all.iter().filter(|c| c.left_out > 0).count();
    let notes = (gaps > 0).then(|| "Each comparison uses all rows that have answers to its own variables, so their numbers of rows differ.".to_string()).filter(|_| m.all.len() > 1);
    let single = m.all.first().filter(|_| m.all.len() == 1).and_then(|c| lacking(rows, c.left_out)).filter(|_| !groups);
    findings(about, "T-tests", titled_by("T-tests", &how.variables, if groups { &how.by } else { "" }), notes.into_iter().chain(single).collect(), sections)
}

/// What stands at the ends of a table: behind its rows, below its columns, and in the corner.
type Ends = Option<([Vec<f64>; 2], f64)>;

/// A table of numbers, all of which are like those of this column.
fn cells(title: &str, of: &str, names: &[Vec<String>; 2], like: &Column, get: impl Fn(usize, usize) -> f64, ends: Ends) -> crate::Table {
    let mut columns: Vec<Column> = names[1].iter().map(|n| Column { title: n.clone(), ..like.clone() }).collect();
    let mut lines: Vec<Row> = names[0].iter().enumerate().map(|(i, name)| row(name, (0..names[1].len()).map(|j| get(i, j)))).collect();
    if let Some(([rows, sums], last)) = ends {
        columns.push(Column { title: "All".into(), rule: None, whole: like.whole });
        lines.iter_mut().zip(rows).for_each(|(l, v)| l.cells.push(Cell::number(v)));
        lines.push(row("All", sums.into_iter().chain([last])));
    }
    table(title, of, columns, lines)
}

pub fn crosstab_report(about: &About, how: &CrossTabulate, c: &Crossed) -> Report {
    let all = c.rows as f64;
    let [rows, columns] = &c.totals;
    let of = format!("{} (rows), {} (columns)", how.rows, how.columns);
    let mut sections = Vec::new();

    let mut s = section(RESULTS, "Counts", &format!("How many rows have which value of {} (from top to bottom) together with which value of {} (from left to right).", how.rows, how.columns));
    s.tables.push(cells("Counts", &of, &c.names, &Column::whole(""), |i, j| c.counts[(i, j)], Some(([rows.clone(), columns.clone()], all))));
    sections.push(s);

    let mut s = section(RESULTS, "Percentages", &format!("To see what {} does to {}, compare percentages of rows with each other from top to bottom.", how.rows, how.columns));
    let share = |v: &[f64]| v.iter().map(|v| 100.0 * v / all).collect::<Vec<_>>();
    s.tables.push(cells(
        &format!("Percent of each row ({})", how.rows),
        &of,
        &c.names,
        &Column::new(""),
        |i, j| 100.0 * c.counts[(i, j)] / rows[i],
        Some(([vec![100.0; rows.len()], share(columns)], 100.0)),
    ));
    s.tables.push(cells(
        &format!("Percent of each column ({})", how.columns),
        &of,
        &c.names,
        &Column::new(""),
        |i, j| 100.0 * c.counts[(i, j)] / columns[j],
        Some(([share(rows), vec![100.0; columns.len()]], 100.0)),
    ));
    s.tables.push(cells("Percent of all rows", &of, &c.names, &Column::new(""), |i, j| 100.0 * c.counts[(i, j)] / all, Some(([share(rows), share(columns)], 100.0))));
    if columns.len() <= GROUPS && rows.len() <= LARGE {
        let bars = (0..rows.len()).map(|i| (c.names[0][i].clone(), (0..columns.len()).map(|j| 100.0 * c.counts[(i, j)] / rows[i]).collect())).collect();
        s.charts.push(Chart::Groups { title: format!("{} by {}, in percent", how.columns, how.rows), names: c.names[1].clone(), bars });
    } else if rows.len() <= GROUPS && columns.len() <= LARGE {
        let bars = (0..columns.len()).map(|j| (c.names[1][j].clone(), (0..rows.len()).map(|i| 100.0 * c.counts[(i, j)] / rows[i]).collect())).collect();
        s.charts.push(Chart::Groups { title: format!("{} by {}, in percent", how.columns, how.rows), names: c.names[0].clone(), bars });
    }
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Tests",
        "Whether both variables have anything to do with each other. A small p value says that the counts are further from what chance gives than they would be without any relation. If more than a fifth of the cells are expected to have less than 5 rows, the chi² test isn't exact. Then use Fisher's test, or combine some values.",
    );
    let chi2 = || vec![Column::new("Value"), Column::whole("Degrees of freedom"), Column::with("P value", Rule::P(how.level))];
    let line = |name: &str, t: &Checked| row(name, [t.value, t.freedom[0], t.p]);
    let mut lines = vec![line("Pearson's chi²", &c.chi2), line("Likelihood ratio (G²)", &c.likelihood)];
    if let Some(f) = &c.fourfold {
        lines.insert(1, line("Chi² with Yates's correction", &f.corrected));
        lines.push(row("Fisher's exact test", [f64::NAN, f64::NAN, f.fisher]));
    }
    lines.extend(c.linear.iter().map(|t| line("Linear trend (Mantel–Haenszel)", t)));
    s.tables.push(table("Tests", "Test", chi2(), lines));
    s.tables.push(table(
        "Small cells",
        "What",
        vec![Column::new("Value")],
        vec![row("Percent of cells where less than 5 rows are expected", [100.0 * c.few[0]]), row("Least that is expected in a cell", [c.few[1]])],
    ));
    sections.push(s);

    let mut s = section(
        RESULTS,
        "Strength",
        "How strongly both variables go together. Cramér's V goes from 0 to 1: about 0.1 is weak, 0.3 medium and 0.5 strong. Gamma and tau-b go from -1 to 1 and only make sense if the values of both variables have an order.",
    );
    let small = rows.len() == 2 && columns.len() == 2;
    s.tables.push(table(
        "For any values",
        "Measure",
        vec![Column::new("Value")],
        vec![row(if small { "Cramér's V (phi)" } else { "Cramér's V" }, [c.cramer]), row("Contingency coefficient", [c.contingency])],
    ));
    let strong = |first: &str| {
        let [low, high] = ends(how.level, false);
        vec![Column::new(first), Column::new("Standard error"), low, high]
    };
    let measured = |name: &str, v: &Strength| row(name, [v.value, v.error, v.interval[0], v.interval[1]]);
    if let Some([gamma, tau]) = &c.ordered {
        s.tables.push(table("For values with an order", "Measure", strong("Value"), vec![measured("Gamma", gamma), measured("Kendall's tau-b", tau)]));
    }
    if let Some(f) = &c.fourfold {
        let (first, [a, b]) = (&c.names[1][0], [&c.names[0][0], &c.names[0][1]]);
        s.about += &format!(
            " The ratios compare {a} with {b}: how much larger the odds and the chance of {first} are. Above 1 they are larger, and an interval without 1 is significant. Their standard errors are those of the logarithms."
        );
        s.tables.push(table("Ratios", "Measure", strong("Value"), vec![measured("Odds ratio", &f.odds), measured("Relative risk", &f.risk)]));
    }
    sections.push(s);

    if let Some(a) = &c.agreed {
        let mut s = section(
            RESULTS,
            "Agreement",
            "Both variables have the same values, so they can agree: two people who judge the same things, or the same question asked twice. Kappa is 0 if they agree as often as by chance, and 1 if always. From 0.6 on, agreement is good. A small p value of the second test says that rows move to one side rather than to the other.",
        );
        s.tables.push(table("Cohen's kappa", "Measure", strong("Value"), vec![measured("Kappa", &a.kappa)]));
        if let Some(moved) = &a.moved {
            s.tables.push(table("Change to one side", "Test", chi2(), vec![line(if small { "McNemar's test" } else { "Bowker's test" }, moved)]));
        }
        sections.push(s);
    }

    let mut s = section(
        QUALITY,
        "Cells",
        "Where the relation is. Each residual says how far a count is from what is expected without a relation, in standard errors. Beyond 2 in either direction the cell stands out, and beyond 2.58 clearly.",
    );
    s.tables.push(cells("Adjusted residuals", &of, &c.names, &Column::with("", Rule::Residual), |i, j| c.residuals[(i, j)], None));
    s.tables.push(cells("Expected counts", &of, &c.names, &Column::new(""), |i, j| c.expected[(i, j)], Some(([rows.clone(), columns.clone()], all))));
    sections.push(s);

    sections.push(settings(about, c.rows, vec![("Rows of the table", how.rows.clone()), ("Columns of the table", how.columns.clone()), ("Significance level", mimamsa_data::short(how.level))]));
    let mut notes: Vec<String> = lacking(c.rows, c.left_out).into_iter().collect();
    if c.few[0] > 0.2 {
        notes.push(format!("{}% of the cells are expected to have less than 5 rows, so the chi² test isn't exact.", number(100.0 * c.few[0], 0)));
    }
    findings(about, "Crosstab", format!("Crosstab of {} and {}", how.rows, how.columns), notes, sections)
}

/// Numbers of pairs, in the lower half of a table.
pub(crate) fn half(title: &str, names: &[String], values: &Mat) -> crate::Table {
    let k = names.len();
    let line = |i: usize| Row { name: names[i].clone(), cells: (0..k).map(|j| if j <= i { Cell::number(values[(i, j)]) } else { None }).collect() };
    table(title, "Variable", names.iter().map(Column::new).collect(), (0..k).map(line).collect())
}

pub fn correlations_report(about: &About, how: &Correlate, c: &Correlations) -> Report {
    let names = &how.variables;
    let mut sections = Vec::new();
    let beyond = if how.beyond.is_empty() { String::new() } else { format!(" What both share with {} is taken out first, so these are partial correlations.", listed(&how.beyond)) };
    let what = match how.method {
        Correlation::Pearson => "How close each two variables are to a straight line (Pearson).",
        Correlation::Spearman => "How far each two variables put the rows into the same order (Spearman). It doesn't matter whether the relation is a straight line, and outliers don't either.",
        Correlation::Kendall => "How much more pairs of rows are in the same order in both variables than in the other (Kendall's tau-b). Values are smaller than Pearson's for the same strength.",
    };
    let mut s = section(
        RESULTS,
        "Correlations",
        &format!("{what} 1 is as close as can be, 0 is no relation, and below 0 one falls while the other rises. About 0.1 is weak, 0.3 medium and 0.5 strong.{beyond}"),
    );
    if names.len() <= LARGE {
        s.tables.push(half("Correlations", names, &c.values));
    }
    if names.len() <= 12 {
        s.charts.push(bars("Correlations", c.pairs.iter().map(|p| (format!("{}, {}", names[p.pair[0]], names[p.pair[1]]), p.value)), None));
    }
    sections.push(s);

    let adjusted = how.adjust != Adjust::None && c.pairs.len() > 1;
    let mut s = section(
        RESULTS,
        "Tests",
        &format!(
            "Whether a correlation is more than chance. {}The intervals say where the correlation of all people is likely to be.",
            if adjusted {
                format!("The more pairs are tested, the more of them have small p values by chance alone. The adjusted ones make up for that ({}), so go by these. ", how.adjust.name())
            } else {
                String::new()
            }
        ),
    );
    let mut columns = vec![Column::new("Correlation")];
    columns.extend(ends(how.level, how.one_tailed));
    columns.extend([Column::new(if how.method == Correlation::Kendall { "Z value" } else { "T value" }), Column::with("P value", Rule::P(how.level))]);
    if adjusted {
        columns.push(Column::with("Adjusted p value", Rule::P(how.level)));
    }
    columns.push(Column::whole("Rows"));
    let line = |p: &mimamsa_stats::Correlated| {
        let mut all = vec![p.value, p.interval[0], p.interval[1], p.t, p.p];
        all.extend(adjusted.then_some(p.adjusted));
        all.push(p.rows as f64);
        row(format!("{}, {}", names[p.pair[0]], names[p.pair[1]]), all)
    };
    s.tables.push(table("Tests of correlations", "Variables", columns, c.pairs.iter().map(line).collect()));
    if c.pairs.len() <= LARGE {
        let points = c.pairs.iter().map(|p| (format!("{}, {}", names[p.pair[0]], names[p.pair[1]]), p.value, p.interval)).collect();
        s.charts.push(Chart::Intervals { title: "Correlations with their intervals".into(), across: "Correlation".into(), points, limit: Some(0.0) });
    }
    sections.push(s);

    let mut all = vec![("Correlation", how.method.name().to_string())];
    if !how.beyond.is_empty() {
        all.push(("Taken into account", how.beyond.join(", ")));
    }
    all.extend([
        ("Missing answers", if how.missing == Lacking::Pairwise { "Left out pair by pair" } else { "Rows with any are left out" }.to_string()),
        ("Adjustment for many tests", how.adjust.name().into()),
        ("Test", if how.one_tailed { "One-tailed" } else { "Two-tailed" }.into()),
        ("Significance level", mimamsa_data::short(how.level)),
    ]);
    sections.push(settings(about, c.rows, all));
    let notes = lacking(c.rows, c.left_out).into_iter().collect();
    findings(about, "Correlations", titled_by("Correlations", names, ""), notes, sections)
}
