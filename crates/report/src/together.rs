//! CB-SEM in several groups at once, tests for measurement invariance, and two
//! models that are compared by how well they fit.

use mimamsa_data::grouped;
use mimamsa_model::Model;
use mimamsa_stats::{Alike, CbEstimate, CbFit, CbFits, CbGroups, CbSem, Contrast, Difference, Estimated, Layout, Level, Reason, Relation, Rivals, Sample, Step};

use crate::cbsem::{KINDS, Kind, Made, Of, fitted, settings, size};
use crate::parts::{About, QUALITY, RESULTS, details, details_of, finished, mark, missing, row, section, table};
use crate::{Cell, Chart, Column, Mark, Marks, Report, Row, Rule, Section, Table};

/// Charts have a colour for so many groups.
const COLOURS: usize = 3;
/// A difference counts up to this p value.
const LEVEL: f64 = 0.05;
/// How much worse CFI and RMSEA may be at the next step (Cheung and Rensvold 2002, Chen 2007).
const WORSE: [f64; 2] = [0.010, 0.015];

fn beside(title: &str, names: &[String], bars: Vec<(String, Vec<f64>)>) -> Option<Chart> {
    let bars: Vec<_> = bars.into_iter().filter(|(_, v)| v.iter().all(|v| v.is_finite())).collect();
    (names.len() <= COLOURS && !bars.is_empty()).then(|| Chart::Groups { title: title.into(), names: names.to_vec(), bars })
}

/// Results that are compared between groups: how to get each row from a
/// group, and from how two groups differ.
struct Rows<'a> {
    title: &'a str,
    of: &'a str,
    names: Vec<String>,
    own: &'a dyn Fn(&CbEstimate, usize) -> Estimated,
    apart: &'a dyn Fn(&Contrast, usize) -> Estimated,
    rule: Option<Rule>,
}

impl Rows<'_> {
    fn add(&self, s: &mut Section, groups: &[String], e: &CbGroups) {
        if self.names.is_empty() {
            return;
        }
        let sure = |error: f64| if error > 0.0 { error } else { f64::NAN };
        let columns = groups.iter().flat_map(|g| {
            [Column { title: format!("Standardized ({g})"), rule: self.rule, whole: false }, Column::new(format!("Unstandardized ({g})")), Column::with(format!("P values ({g})"), Rule::P(LEVEL))]
        });
        let of = |i: usize| e.each.iter().map(move |e| (self.own)(e, i));
        let rows = self.names.iter().enumerate().map(|(i, name)| row(name, of(i).flat_map(|v| [v.standard, v.value, v.p()])));
        let each = table(&format!("{}: each group", self.title), self.of, columns.collect(), rows.collect());
        let mut apart = Vec::new();
        for c in &e.contrasts {
            let columns = vec![
                Column::new("Difference"),
                Column::new("Standard error"),
                Column::new("T values"),
                Column::with("P values", Rule::P(LEVEL)),
                Column::new("Difference, standardized"),
                Column::with("P values, standardized", Rule::P(LEVEL)),
            ];
            let rows = self.names.iter().enumerate().map(|(i, name)| {
                let d = (self.apart)(c, i);
                let even = Estimated { value: d.standard, error: d.standard_error, ..d };
                row(name, [d.value, sure(d.error), d.z(), d.p(), even.value, even.p()])
            });
            apart.push(table(&format!("{}: {} less {}", self.title, groups[c.groups[0]], groups[c.groups[1]]), self.of, columns, rows.collect()));
        }
        // How two groups differ is what one looks for first. With more, there are many such tables.
        let (first, then) = if apart.len() == 1 { (apart, vec![each]) } else { (vec![each], apart) };
        s.tables.extend(first.into_iter().chain(then));
        s.charts.extend(beside(self.title, groups, self.names.iter().enumerate().map(|(i, name)| (name.clone(), of(i).map(|v| v.standard).collect())).collect()));
    }
}

/// One number for each construct or indicator in each group.
fn in_groups(title: &str, of: &str, groups: &[String], names: &[(usize, String)], rule: Option<Rule>, value: &dyn Fn(usize, usize) -> f64) -> (Table, Option<Chart>) {
    let columns = groups.iter().map(|g| Column { title: g.clone(), rule, whole: false }).collect();
    let rows: Vec<(String, Vec<f64>)> = names.iter().map(|(at, name)| (name.clone(), (0..groups.len()).map(|g| value(g, *at)).collect())).collect();
    (table(title, of, columns, rows.iter().map(|(name, v)| row(name, v.iter().copied())).collect()), beside(title, groups, rows))
}

fn sizes(groups: &[String], samples: &[Sample]) -> Vec<(&'static str, String)> {
    groups.iter().zip(samples).map(|(g, s)| ("Group", format!("{g} ({} rows)", grouped(s.cases)))).collect()
}

fn about_groups(groups: &[String], samples: &[Sample], each: &[CbEstimate]) -> Vec<String> {
    let mut notes = Vec::new();
    for ((group, sample), e) in groups.iter().zip(samples).zip(each) {
        notes.extend(missing(sample).into_iter().chain(e.notes.iter().cloned()).map(|text| format!("{group}: {text}")));
    }
    notes
}

/// What stands on the picture of the model. With two groups, their
/// differences come first.
fn pictured(m: &Made, drawn: &Model, groups: &[String], e: &CbGroups) -> Marks {
    let names: Vec<String> = groups.iter().map(|name| format!("Standardized # of {name}")).collect();
    let standard: Vec<_> = e.each.iter().map(|e| move |i: usize| e.numbers[i].standard).collect();
    // What is the same in both groups has no difference to show.
    let differs = |i: usize| e.contrasts[0].numbers[i].error > 0.0;
    let apart = |i: usize| if differs(i) { e.contrasts[0].numbers[i].value } else { f64::NAN };
    let p = |i: usize| e.contrasts[0].numbers[i].p();
    let mut kinds: Vec<(&str, Of, Option<Of>)> = names.iter().zip(&standard).map(|(name, of)| (name.as_str(), of as Of, None)).collect();
    if groups.len() == 2 {
        let paths = m.of(Kind::Path);
        let first = paths.is_empty() || paths.iter().any(|(_, i)| differs(*i));
        kinds.insert(if first { 0 } else { kinds.len() }, ("Differences of unstandardized # and p values", &apart, Some(&p)));
    }
    let constructs: Vec<Mark> = groups.iter().zip(&e.each).map(|(g, e)| mark(&format!("R-square of {g}"), &e.r2)).collect();
    m.marks(drawn, constructs, &kinds, kinds.len())
}

/// What a model in several groups says. `paths` is how much worse it fits if
/// all paths are the same in all groups.
#[allow(clippy::too_many_arguments)]
pub fn cb_groups_report(about: &About, model: &Model, layouts: &[Layout], samples: &[Sample], how: &CbSem, alike: &Alike, groups: &[String], e: &CbGroups, paths: Option<&Difference>) -> Report {
    let layout = &layouts[0];
    let m = Made::new(layout, model);
    let k = layout.constructs;
    let mut sections = Vec::new();
    let of_kinds = |s: &mut Section, kinds: &[Kind]| {
        for (kind, title, _, of) in KINDS.iter().filter(|(kind, ..)| kinds.contains(kind)) {
            let (names, places): (Vec<String>, Vec<usize>) = m.of(*kind).into_iter().unzip();
            let (own, apart) = (|e: &CbEstimate, i: usize| e.numbers[places[i]], |c: &Contrast, i: usize| c.numbers[places[i]]);
            Rows { title, of, names, own: &own, apart: &apart, rule: (*kind == Kind::Loading).then_some(Rule::Loading) }.add(s, groups, e);
        }
    };

    if !m.of(Kind::Path).is_empty() {
        let mut s = section(
            RESULTS,
            "Path coefficients",
            "The paths in each group, and whether they differ by more than chance: they do if the p value of the difference is at most 0.05. Compare unstandardized paths, as standardized ones also depend on how much constructs vary in each group. That only means something if loadings are the same in all groups, which measurement invariance tests.",
        );
        of_kinds(&mut s, &[Kind::Path]);
        if let Some(d) = paths {
            let columns = vec![Column::new("Chi-square difference"), freedom([d.freedom]), Column::with("P values", Rule::P(LEVEL))];
            s.tables.push(table("All paths at once", "Test", columns, vec![row("The same in all groups", [d.chi2, d.freedom, d.p])]));
            s.about += " All paths at once tests whether any path differs: it compares this model with one whose paths are the same in all groups.";
        }
        sections.push(s);
    }
    let over = m.reached(true);
    if !over.is_empty() {
        let mut s = section(RESULTS, "Indirect effects", "Effects that pass through other constructs, in each group, and whether they differ.");
        let (own, apart) = (|e: &CbEstimate, i: usize| e.specific[i], |c: &Contrast, i: usize| c.specific[i]);
        Rows { title: "Specific indirect effects", of: "Way", names: (0..layout.chains.len()).map(|i| m.chain(i)).collect(), own: &own, apart: &apart, rule: None }.add(&mut s, groups, e);
        let (own, apart) = (|e: &CbEstimate, i: usize| e.indirect.0[over[i].0][over[i].1], |c: &Contrast, i: usize| c.indirect.0[over[i].0][over[i].1]);
        Rows { title: "Total indirect effects", of: "From and to", names: over.iter().map(|(f, t)| m.arrow(*f, *t)).collect(), own: &own, apart: &apart, rule: None }.add(&mut s, groups, e);
        sections.push(s);
    }
    let all = m.reached(false);
    if !all.is_empty() {
        let mut s = section(RESULTS, "Total effects", "The path between two constructs and all indirect effects together, in each group, and whether they differ.");
        let (own, apart) = (|e: &CbEstimate, i: usize| e.total.0[all[i].0][all[i].1], |c: &Contrast, i: usize| c.total.0[all[i].0][all[i].1]);
        Rows { title: "Total effects", of: "From and to", names: all.iter().map(|(f, t)| m.arrow(*f, *t)).collect(), own: &own, apart: &apart, rule: None }.add(&mut s, groups, e);
        sections.push(s);
    }
    if !layout.moderated.is_empty() {
        let mut s = section(
            RESULTS,
            "Simple slopes",
            "Interaction effects, and how strong each moderated path is while its moderator is low, average and high in the same group, or has one of its two answers. They show whether moderation itself differs between groups.",
        );
        let (at, names): (Vec<[usize; 2]>, Vec<String>) = m.slopes().into_iter().unzip();
        let (own, apart) = (|e: &CbEstimate, i: usize| e.slopes[at[i][0]][at[i][1]], |c: &Contrast, i: usize| c.slopes[at[i][0]][at[i][1]]);
        Rows { title: "Simple slopes", of: "Effect", names, own: &own, apart: &apart, rule: None }.add(&mut s, groups, e);
        sections.push(s);
    }
    for (title, text, kinds) in [
        ("Outer loadings", "How much each indicator shows of its construct in each group. What is the same in all groups has no difference that could be tested.", &[Kind::Loading, Kind::Weight][..]),
        ("Covariances", "What goes together for reasons that the model doesn't explain, in each group.", &[Kind::Covariance, Kind::Cause, Kind::Error]),
        ("Variances", "How much constructs vary in each group, and how much of each indicator is error.", &[Kind::Variance, Kind::ErrorVariance]),
        (
            "Means and intercepts",
            "The means of constructs, and what an indicator would be on average if its constructs were zero. Where intercepts are the same in all groups, the means of constructs say how far each group is from the first one.",
            &[Kind::Mean, Kind::Intercept],
        ),
    ] {
        let mut s = section(RESULTS, title, text);
        of_kinds(&mut s, kinds);
        if !s.tables.is_empty() {
            sections.push(s);
        }
    }

    let mut s = fitted(&e.fit, how.estimator);
    s.about = format!("This is the fit in all groups together. {}", s.about);
    let cases = samples.iter().map(|s| s.cases).sum();
    s.tables.push(size(&e.fit, cases));
    s.tables.push(table("By group", "Group", vec![Column::whole("Rows"), Column::new("Part of chi-square")], groups.iter().zip(&e.each).map(|(g, e)| row(g, [e.cases as f64, e.chi2])).collect()));
    sections.push(s);
    let of = |which: &dyn Fn(usize) -> bool| (0..k).filter(|c| which(*c)).map(|c| (c, layout.names[c].clone())).collect::<Vec<_>>();
    let explained = of(&|c| layout.is_explained(c));
    if !explained.is_empty() {
        let mut s = section(QUALITY, "R-square", "How much of a construct's variance the constructs that lead to it explain in each group.");
        let (t, c) = in_groups("R-square", "Construct", groups, &explained, None, &|g, c| e.each[g].r2[c]);
        s.tables.push(t);
        s.charts.extend(c);
        sections.push(s);
    }
    let factors = of(&|c| layout.reflective[c] && !layout.items[c].is_empty() && !layout.is_product(c));
    if !factors.is_empty() {
        let mut s = section(
            QUALITY,
            "Reliability and validity",
            "Whether the indicators of each reflective construct measure the same thing in each group. Alpha and rho_c should be 0.70 or more, and AVE 0.50 or more.",
        );
        for (title, rule, of) in [
            ("Cronbach's alpha (standardized)", Rule::Reliability, (|e| &e.alpha) as fn(&CbEstimate) -> &Vec<f64>),
            ("Composite reliability (rho_c)", Rule::Reliability, |e| &e.rho_c),
            ("Average variance extracted (AVE)", Rule::Ave, |e| &e.ave),
        ] {
            let (t, c) = in_groups(title, "Construct", groups, &factors, Some(rule), &|g, c| of(&e.each[g])[c]);
            s.tables.push(t);
            s.charts.extend(c);
        }
        sections.push(s);
    }
    sections.extend(released(groups, &e.each, how));

    let mut used = sizes(groups, samples);
    used.push(("Equal in all groups", if alike.paths { format!("{}, and paths", alike.level.equal()).replace("Nothing, and paths", "Paths") } else { alike.level.equal().into() }));
    let names = |some: &[mimamsa_model::Param]| some.iter().map(|p| model.name_of(p)).collect::<Vec<_>>();
    if !alike.except.is_empty() {
        used.push(("Differ all the same", names(&alike.except).join(", ")));
    }
    if !alike.also.is_empty() {
        used.push(("Equal as well", names(&alike.also).join(", ")));
    }
    used.extend(settings(layout, how));
    sections.push(details_of(about, &samples[0], cases, used));

    let mut notes = Vec::new();
    if alike.level == Level::Configural && !m.of(Kind::Path).is_empty() {
        notes.push("Loadings may differ between the groups here. Test measurement invariance first: without weak invariance, paths can't be compared.".into());
    }
    notes.extend(about_groups(groups, samples, &e.each));
    let drawn = m.drawn();
    let marks = pictured(&m, drawn.as_ref().unwrap_or(model), groups, e);
    Report { drawn, ..finished(about, model, "Multigroup CB-SEM", notes, marks, sections) }
}

/// What would make the model fit better in each group, and what shouldn't be
/// the same in all.
fn released(groups: &[String], each: &[CbEstimate], how: &CbSem) -> Option<Section> {
    let mut s = section(
        QUALITY,
        "Modification indices",
        "By how much chi-square would fall at least if one more number were estimated, and what that number would be. Numbers that are equal in all groups could differ instead. Only make a change that theory agrees with, and one at a time.",
    );
    let columns = || vec![Column::new("Modification index"), Column::new("P values"), Column::new("Expected change"), Column::new("Expected change, standardized")];
    let equal = freed(groups, each);
    if !equal.is_empty() {
        let rows = equal.iter().take(50).map(|(name, c)| row(name, [c.index, c.p, c.change, c.standard])).collect();
        s.tables.push(table("If they could differ", "Number", columns(), rows));
    }
    for (group, e) in groups.iter().zip(each) {
        let rows: Vec<Row> = e.changes.iter().filter(|c| c.reason != Reason::Equal).take(50).map(|c| row(&c.name, [c.index, c.p, c.change, c.standard])).collect();
        if !rows.is_empty() {
            s.tables.push(table(&format!("In {group}"), "Number", columns(), rows));
        }
    }
    if how.changes_from > 0.0 {
        s.about += &format!(" Only those from {} are listed.", mimamsa_data::short(how.changes_from));
    }
    (!s.tables.is_empty()).then_some(s)
}

/// Equal numbers that would rather differ, with the largest first. Each is
/// there once, for the group that it suits least.
fn freed<'a>(groups: &[String], each: &'a [CbEstimate]) -> Vec<(String, &'a mimamsa_stats::Change)> {
    let mut all: Vec<(usize, &mimamsa_stats::Change)> = each.iter().enumerate().flat_map(|(g, e)| e.changes.iter().filter(|c| c.reason == Reason::Equal).map(move |c| (g, c))).collect();
    all.sort_by(|a, b| b.1.index.total_cmp(&a.1.index));
    let mut seen = Vec::new();
    all.retain(|(_, c)| {
        let new = !seen.contains(&&c.name);
        seen.push(&c.name);
        new
    });
    // With two groups, it doesn't matter which of them is meant.
    all.into_iter().map(|(g, c)| (if groups.len() > 2 { format!("{} in {}", c.name, groups[g]) } else { c.name.clone() }, c)).collect()
}

/// Degrees of freedom are whole numbers for all estimators but one.
fn freedom(of: impl IntoIterator<Item = f64>) -> Column {
    Column { whole: of.into_iter().all(|v| !v.is_finite() || v.fract() == 0.0), ..Column::new("Degrees of freedom") }
}

/// The CFI and RMSEA to go by: robust ones if there are any.
fn closeness(fit: &CbFits) -> [f64; 2] {
    let robust = fit.scaled.as_ref().and_then(|s| s.robust).filter(|f| f.cfi.is_finite() && f.rmsea.is_finite());
    let best = robust.as_ref().unwrap_or_else(|| fit.best());
    [best.cfi, best.rmsea]
}

/// Which steps of a test for measurement invariance hold.
pub fn invariance_report(about: &About, model: &Model, samples: &[Sample], how: &CbSem, except: &[mimamsa_model::Param], groups: &[String], steps: &[Step]) -> Report {
    let first = &steps[0];
    let m = Made::new(&first.layouts[0], model);
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Measurement invariance",
        "Whether constructs are measured in the same way in all groups. Each step makes more numbers equal. It holds if the model then doesn't fit much worse: by chi-square, if the p value of the difference is above 0.05. Large samples find even tiny differences, so many go by the other rule: CFI falls by 0.010 at most, and RMSEA rises by 0.015 at most. Weak invariance lets you compare paths, and strong invariance also the means of constructs.",
    );
    let columns = vec![
        Column::new("Equal in all groups"),
        Column::new("Chi-square"),
        freedom(steps.iter().map(|s| s.found.fit.best().freedom)),
        Column::new("P values"),
        Column::new("CFI"),
        Column::new("RMSEA"),
        Column::new("SRMR"),
        Column::new("BIC"),
    ];
    let rows = steps.iter().map(|step| {
        let (fit, [cfi, rmsea]) = (&step.found.fit, closeness(&step.found.fit));
        let best = fit.best();
        let numbers = [best.chi2, best.freedom, best.p, cfi, rmsea, fit[0].srmr, fit[0].bic].map(Cell::number);
        Row { name: step.level.name().into(), cells: std::iter::once(Cell::text(step.level.equal())).chain(numbers).collect() }
    });
    s.tables.push(table("Steps", "Step", columns, rows.collect()));
    let (mut rows, mut verdicts, mut apart) = (Vec::new(), Vec::new(), Vec::new());
    for pair in steps.windows(2) {
        let (before, after) = (&pair[0].found.fit, &pair[1].found.fit);
        let test = before.against(after);
        let [a, b] = [closeness(before), closeness(after)];
        let change = [b[0] - a[0], b[1] - a[1]];
        let holds = [test.and_then(|t| t.p.is_finite().then_some(t.p > LEVEL)), Some(change[0] >= -WORSE[0] && change[1] <= WORSE[1])];
        let d = test.unwrap_or(Difference { chi2: f64::NAN, freedom: f64::NAN, p: f64::NAN, factor: None });
        let numbers = [d.chi2, d.freedom, d.p, change[0], change[1], after[0].srmr - before[0].srmr].map(Cell::number);
        let told = holds.map(|h| h.and_then(|h| Cell::text(if h { "Holds" } else { "Doesn't hold" })));
        rows.push(Row { name: format!("{} after {}", pair[1].level.name(), pair[0].level.name().to_lowercase()), cells: told.into_iter().chain(numbers).collect() });
        verdicts.push(holds);
        apart.push(d.freedom);
    }
    let mut columns = ["By chi-square", "By CFI and RMSEA", "Chi-square difference", "Degrees of freedom", "P values", "Change in CFI", "Change in RMSEA", "Change in SRMR"].map(Column::new).to_vec();
    columns[3] = freedom(apart);
    s.tables.insert(0, table("Each step after the one before", "Step", columns, rows));
    let columns = groups.iter().map(Column::new).collect();
    s.tables.push(table("Chi-square by group", "Step", columns, steps.iter().map(|step| row(step.level.name(), step.found.each.iter().map(|e| e.chi2))).collect()));
    sections.push(s);

    // Means say something from strong invariance on.
    let means = steps.iter().find(|s| matches!(s.level, Level::Strong | Level::Strict));
    if let Some(step) = means {
        let own: Vec<Made> = step.layouts.iter().map(|l| Made::new(l, model)).collect();
        let names = own[0].of(Kind::Mean);
        let rows: Vec<Row> = names
            .iter()
            .filter(|(_, i)| step.found.each.iter().any(|e| e.numbers[*i].error > 0.0))
            .map(|(name, i)| {
                let each = step.found.each.iter().skip(1).flat_map(|e| {
                    let v = e.numbers[*i];
                    [v.value, if v.error > 0.0 { v.error } else { f64::NAN }, v.p()]
                });
                row(name, each)
            })
            .collect();
        if !rows.is_empty() {
            let mut s = section(
                RESULTS,
                "Means of constructs",
                &format!(
                    "How far the constructs of the other groups are from those of {}, where they are 0. This comes from the step with equal loadings and intercepts, and only counts if that step holds. They are in the units of the first indicators.",
                    groups[0]
                ),
            );
            let columns =
                groups.iter().skip(1).flat_map(|g| [Column::new(format!("Mean ({g})")), Column::new(format!("Standard error ({g})")), Column::with(format!("P values ({g})"), Rule::P(LEVEL))]);
            s.tables.push(table("Means of constructs", "Construct", columns.collect(), rows));
            sections.push(s);
        }
    }

    let mut s = section(
        QUALITY,
        "What differs",
        "If a step doesn't hold, these are the numbers that the groups would rather not share, with the largest modification index first. Let the first one differ and test again. If most of a construct's loadings and intercepts stay equal, groups can still be compared (partial invariance).",
    );
    for step in &steps[1..] {
        let all = freed(groups, &step.found.each);
        let rows: Vec<Row> = all.iter().take(20).map(|(name, c)| row(name, [c.index, c.p, c.change])).collect();
        if !rows.is_empty() {
            s.tables.push(table(step.level.name(), "Number", ["Modification index", "P values", "Expected change"].map(Column::new).to_vec(), rows));
        }
    }
    if !s.tables.is_empty() {
        sections.push(s);
    }
    let mut used = sizes(groups, samples);
    if !except.is_empty() {
        used.push(("Differ all the same", except.iter().map(|p| model.name_of(p)).collect::<Vec<_>>().join(", ")));
    }
    used.extend(settings(&first.layouts[0], how).into_iter().filter(|(name, _)| !matches!(*name, "Numbers that are estimated" | "Means")));
    sections.push(details_of(about, &samples[0], samples.iter().map(|s| s.cases).sum(), used));

    let mut notes = Vec::new();
    let reached = |which: usize| verdicts.iter().take_while(|v| v[which] == Some(true)).count();
    let up_to = |which: usize| match reached(which) {
        0 => "not even weak invariance holds".to_string(),
        n => format!("invariance holds up to {}", steps[n].level.name().to_lowercase()),
    };
    notes.push(if reached(0) == reached(1) { format!("By both rules, {}.", up_to(0)) } else { format!("By chi-square, {}. By CFI and RMSEA, {}.", up_to(0), up_to(1)) });
    if closeness(&first.found.fit)[1] > 0.1 {
        notes.push("The model doesn't even fit well if nothing is equal. Improve it first, as the steps mean little otherwise.".into());
    }
    notes.extend(about_groups(groups, samples, &first.found.each));
    let drawn = m.drawn();
    let marks = pictured(&m, drawn.as_ref().unwrap_or(model), groups, &first.found);
    Report { drawn, ..finished(about, model, "Measurement invariance", notes, marks, sections) }
}

/// Which of two models fits better.
pub fn fit_report(about: &About, models: [&Model; 2], other: &str, layouts: [&Layout; 2], sample: &Sample, how: &CbSem, r: &Rivals) -> Report {
    let names = [about.model_name.clone(), other.to_string()];
    let both = [Made::new(layouts[0], models[0]), Made::new(layouts[1], models[1])];
    let mut sections = Vec::new();
    let mut s = section(
        RESULTS,
        "Which model fits better",
        "If one model is the other with fewer numbers to estimate, it can't fit better. The chi-square difference test asks whether it fits worse by more than chance. If the p value is at most 0.05, keep the model with more numbers. Otherwise the simpler one is good enough.",
    );
    let fits = [&r.each[0].fit, &r.each[1].fit];
    let verdict = match (r.relation, &r.test) {
        (Relation::Within(special), test) => {
            let (simple, full) = (&names[special], &names[1 - special]);
            let d = test.unwrap_or(Difference { chi2: f64::NAN, freedom: f64::NAN, p: f64::NAN, factor: None });
            let mut columns = vec![Column::new("Chi-square difference"), freedom([d.freedom]), Column::with("P values", Rule::P(LEVEL))];
            let mut values = vec![d.chi2, d.freedom, d.p];
            if let Some(factor) = d.factor {
                columns.push(Column::new("Scaling factor"));
                values.push(factor);
            }
            s.tables.push(table("Chi-square difference test", "Test", columns, vec![row(format!("{simple} against {full}"), values)]));
            if d.p <= LEVEL {
                format!("{simple} is a special case of {full}, and fits worse by more than chance. {full} is the better model.")
            } else if d.p.is_finite() {
                format!("{simple} is a special case of {full}, and doesn't fit worse by more than chance. As it is simpler, it is the better model.")
            } else {
                format!("{simple} is a special case of {full}, but the scaled test has no answer for these two. Compare the other measures of fit, or use maximum likelihood.")
            }
        }
        (Relation::Same, _) => "Both models always fit equally well, whatever the answers are. Only theory can say which one is right.".into(),
        (Relation::Apart, _) => {
            let bic = fits.map(|f| f[0].bic);
            let lower = if bic.iter().all(|b| b.is_finite()) { format!(" By BIC, {} is the better model.", names[usize::from(bic[1] < bic[0])]) } else { " Compare CFI, RMSEA and SRMR.".into() };
            format!("Neither model is a special case of the other, so there is no chi-square difference test.{lower}")
        }
    };
    let line = |name: &str, of: &dyn Fn(&CbFits) -> f64| {
        let [a, b] = fits.map(of);
        row(name, [a, b, b - a])
    };
    let plain = |of: fn(&CbFit) -> f64| move |f: &CbFits| of(&f[0]);
    let best = |of: fn(&CbFit) -> f64| move |f: &CbFits| of(f.best());
    let rows = vec![
        line("Chi-square", &best(|f| f.chi2)),
        line("Degrees of freedom", &plain(|f| f.freedom)),
        line("P value of chi-square", &best(|f| f.p)),
        line("CFI", &|f| closeness(f)[0]),
        line("TLI", &best(|f| f.tli)),
        line("RMSEA", &|f| closeness(f)[1]),
        line("SRMR", &plain(|f| f.srmr)),
        line("AIC", &plain(|f| f.aic)),
        line("BIC", &plain(|f| f.bic)),
        line("Sample-size adjusted BIC", &plain(|f| f.abic)),
        line("Numbers that are estimated", &plain(|f| f.parameters)),
    ];
    let columns = vec![Column::new(&names[0]), Column::new(&names[1]), Column::new("Difference")];
    s.tables.push(table("Fit of both models", "Measure", columns, rows.into_iter().filter(|r| r.cells.iter().any(Option::is_some)).collect()));
    s.about += " AIC and BIC also suit models that have nothing to do with each other. The lower one is better.";
    sections.push(s);

    let mut add = |group: &str, title: &str, text: &str, of: &str, all: [Vec<(String, Vec<f64>)>; 2], what: &[&str]| {
        let mut order: Vec<&String> = Vec::new();
        for (name, _) in all.iter().flatten() {
            if !order.contains(&name) {
                order.push(name);
            }
        }
        if order.is_empty() {
            return;
        }
        let of_model = |which: usize, name: &String| all[which].iter().find(|(n, _)| n == name).map_or_else(|| vec![f64::NAN; what.len()], |(_, v)| v.clone());
        let columns = names.iter().flat_map(|n| what.iter().map(move |w| if w.starts_with('P') { Column::with(format!("{w} ({n})"), Rule::P(LEVEL)) } else { Column::new(format!("{w} ({n})")) }));
        let mut s = section(group, title, text);
        s.tables.push(table(title, of, columns.collect(), order.iter().map(|name| row(*name, [0, 1].into_iter().flat_map(|i| of_model(i, name)))).collect()));
        // What only one of them has, is nothing in the other.
        let size = |v: f64| if v.is_finite() { v } else { 0.0 };
        s.charts.extend(beside(title, &names, order.iter().map(|name| ((*name).clone(), vec![size(of_model(0, name)[0]), size(of_model(1, name)[0])])).collect()));
        sections.push(s);
    };
    let paths = [0, 1].map(|i| {
        let e = &r.each[i];
        both[i].of(Kind::Path).into_iter().map(|(name, at)| (name, vec![e.numbers[at].standard, e.numbers[at].p()])).collect()
    });
    add(RESULTS, "Path coefficients", "The standardized paths of both models beside each other.", "Path", paths, &["Standardized", "P values"]);
    let squares = [0, 1].map(|i| {
        let l = layouts[i];
        (0..l.constructs).filter(|c| l.is_explained(*c)).map(|c| (l.names[c].clone(), vec![r.each[i].r2[c]])).collect()
    });
    add(QUALITY, "R-square", "How much of each construct the models explain.", "Construct", squares, &["R-square"]);

    let mut used = settings(layouts[0], how);
    used.insert(0, ("Compared with", other.into()));
    used.retain(|(name, _)| *name != "Numbers that are estimated");
    sections.push(details(about, sample, used));
    let mut notes = vec![verdict];
    for (name, e) in names.iter().zip(&r.each) {
        notes.extend(e.notes.iter().map(|text| format!("{name}: {text}")));
    }
    notes.extend(missing(sample));
    let m = &both[0];
    let (drawn, e) = (m.drawn(), &r.each[0]);
    let (even, p) = (|i: usize| e.numbers[i].standard, |i: usize| e.numbers[i].p());
    let marks = m.marks(drawn.as_ref().unwrap_or(models[0]), vec![mark("R-square", &e.r2)], &[("Standardized #", &even, None), ("Standardized # and p values", &even, Some(&p))], 2);
    Report { drawn, ..finished(about, models[0], "Comparison of fit", notes, marks, sections) }
}
