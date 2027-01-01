//! Results of several groups, each calculated by itself, or of other calculations:
//! a report for each of them, and their tables side by side.

use std::collections::HashMap;
use std::sync::Arc;

use mimamsa_data::listed;
use serde::{Deserialize, Serialize};

use crate::{Cell, Chart, Column, Report, Row, Rule, Section, Table};

/// Tables that would be wider than this are only there for each group.
const WIDEST: usize = 60;
/// A chart with more bars can't be read.
const BARS: usize = 30;
/// Charts have a colour for so many groups.
const COLOURS: usize = 3;

/// What was found in one of several groups.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Grouped {
    pub name: String,
    pub report: Arc<Report>,
}

/// One report of them all. Its own sections have the groups side by side.
pub fn side_by_side(groups: Vec<Grouped>) -> Report {
    beside(groups, false)
}

/// The same for results that were calculated at different times, perhaps of other
/// models or with other methods. Of two, it also says how much they differ.
pub fn compared(results: Vec<Grouped>) -> Report {
    let names: Vec<String> = results.iter().map(|r| r.name.clone()).collect();
    let short = short_names(&names);
    let several = |of: &dyn Fn(&Report) -> &String| {
        let mut all: Vec<&str> = Vec::new();
        for name in results.iter().map(|r| of(&r.report).as_str()).filter(|n| !n.is_empty()) {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        listed(&all)
    };
    let (model_name, data_name) = (several(&|r| &r.model_name), several(&|r| &r.data_name));
    let differ = results.len() == 2;
    let results = results.into_iter().zip(&short).map(|(r, name)| Grouped { name: name.clone(), ..r }).collect();
    let mut report = beside(results, differ);
    if differ {
        report.notes.insert(0, format!("Differences are {} minus {}.", short[1], short[0]));
    }
    Report { method: "Comparison".into(), title: format!("Comparison of {}", listed(&short)), model_name, data_name, ..report }
}

/// Names without what all of them begin or end with: "Loyalty, PLS-SEM" and
/// "Loyalty, Bootstrapping" are "PLS-SEM" and "Bootstrapping".
fn short_names(names: &[String]) -> Vec<String> {
    let mut parts: Vec<Vec<&str>> = names.iter().map(|n| n.split(", ").collect()).collect();
    for last in [false, true] {
        loop {
            let end = |p: &[&str]| if last { p.last() } else { p.first() }.map(|s| s.to_string());
            let first = parts.first().and_then(|p| end(p));
            if parts.iter().any(|p| p.len() < 2 || end(p) != first) {
                break;
            }
            for p in &mut parts {
                p.remove(if last { p.len() - 1 } else { 0 });
            }
        }
    }
    parts.iter().map(|p| p.join(", ")).collect()
}

fn beside(groups: Vec<Grouped>, differ: bool) -> Report {
    let Some(first) = groups.first().map(|g| g.report.clone()) else { return Report::default() };
    let mut sections: Vec<Section> = Vec::new();
    let all = groups.iter().flat_map(|g| &g.report.sections);
    for section in all {
        if !sections.iter().any(|s| s.title == section.title) {
            let found: Vec<(&str, &Section)> = groups.iter().filter_map(|g| Some((g.name.as_str(), g.report.sections.iter().find(|s| s.title == section.title)?))).collect();
            sections.push(together(section, &found, differ));
        }
    }
    // One that only some groups have comes last, but still with others of its kind.
    let mut kinds: Vec<String> = Vec::new();
    for s in &sections {
        if !kinds.contains(&s.group) {
            kinds.push(s.group.clone());
        }
    }
    sections.sort_by_key(|s| kinds.iter().position(|k| *k == s.group));
    sections.retain(|s| !s.tables.is_empty());
    Report { title: format!("{} by group", first.name()), notes: notes(&groups), sections, drawn: None, marks: crate::Marks::default(), segments: Vec::new(), groups, ..(*first).clone() }
}

/// What is true of all groups once, and the rest with the groups it is about.
fn notes(groups: &[Grouped]) -> Vec<String> {
    let mut all: Vec<(&String, Vec<&str>)> = Vec::new();
    for g in groups {
        for note in &g.report.notes {
            match all.iter_mut().find(|(n, _)| *n == note) {
                Some((_, of)) => of.push(&g.name),
                None => all.push((note, vec![&g.name])),
            }
        }
    }
    all.into_iter().map(|(note, of)| if of.len() == groups.len() { note.clone() } else { format!("{}: {note}", listed(&of)) }).collect()
}

/// A section with the tables that some groups have in common.
fn together(like: &Section, found: &[(&str, &Section)], differ: bool) -> Section {
    let mut tables: Vec<Table> = Vec::new();
    for table in found.iter().flat_map(|(_, s)| &s.tables) {
        if !tables.iter().any(|t| t.title == table.title) {
            let of: Vec<(&str, &Table)> = found.iter().filter_map(|(name, s)| Some((*name, s.tables.iter().find(|t| t.title == table.title)?))).collect();
            tables.extend(merged(table, &of, differ));
        }
    }
    // Only if all of the groups are in the first table.
    let has = |s: &Section, like: &Table| s.tables.iter().any(|t| t.title == like.title && t.columns.iter().zip(&like.columns).take(1).all(|(a, b)| a.title == b.title));
    let first = like.tables.first().filter(|l| !like.charts.is_empty() && found.len() <= COLOURS && found.iter().all(|(_, s)| has(s, l)));
    let charts = first.and_then(|l| bars(tables.iter().find(|t| t.title == l.title)?, &l.columns.first()?.title, found)).into_iter().collect();
    Section { group: like.group.clone(), title: like.title.clone(), about: like.about.clone(), tables, charts }
}

/// Where each row is. Some names may be there more than once.
fn places(table: &Table) -> Vec<(&str, usize)> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut count = |name| {
        let n = seen.entry(name).or_insert(0);
        *n += 1;
        *n - 1
    };
    table.rows.iter().map(|r| (r.name.as_str(), count(r.name.as_str()))).collect()
}

/// The same table of several groups as one. Nothing if it would be too wide, or
/// if its rows are others in each group, such as those of outliers. With
/// `differ`, a column says how far apart the first numbers of two groups are.
fn merged(like: &Table, of: &[(&str, &Table)], differ: bool) -> Option<Table> {
    let mut columns: Vec<&Column> = Vec::new();
    for column in of.iter().flat_map(|(_, t)| &t.columns) {
        if !columns.iter().any(|c| c.title == column.title) {
            columns.push(column);
        }
    }
    if of.len() < 2 || columns.len() * of.len() > WIDEST {
        return None;
    }
    let mut names: Vec<(&str, usize)> = Vec::new();
    let mut known: HashMap<(&str, usize), usize> = HashMap::new();
    let mut at: Vec<HashMap<(&str, usize), usize>> = Vec::new();
    for (_, table) in of {
        let rows = places(table);
        for name in &rows {
            let times = known.entry(*name).or_insert(0);
            *times += 1;
            if *times == 1 {
                names.push(*name);
            }
        }
        at.push(rows.into_iter().enumerate().map(|(i, name)| (name, i)).collect());
    }
    if !known.values().any(|n| *n > 1) {
        return None;
    }
    // Which column it is in each of the tables. Some have columns that others lack.
    let wanted = columns.iter().flat_map(|c| of.iter().enumerate().filter_map(|(group, (_, t))| Some((*c, group, t.columns.iter().position(|o| o.title == c.title)?))));
    let wanted: Vec<(&Column, usize, usize)> = wanted.collect();
    let cell = |name: &(&str, usize), group: usize, column: usize| -> Option<Cell> { of[group].1.rows[*at[group].get(name)?].cells.get(column)?.clone() };
    let mut titles: Vec<Column> = wanted.iter().map(|(c, group, _)| Column { title: format!("{} ({})", c.title, of[*group].0), ..(*c).clone() }).collect();
    let mut rows: Vec<Row> = names.iter().map(|name| Row { name: name.0.into(), cells: wanted.iter().map(|(_, group, column)| cell(name, *group, *column)).collect() }).collect();
    let numbers = |at: usize| move |r: &Row| if let (Some(Some(Cell::Number(a))), Some(Some(Cell::Number(b)))) = (r.cells.get(at), r.cells.get(at + 1)) { Some(b - a) } else { None };
    // How far apart two p values or numbers of rows are says nothing.
    let tells = |c: &Column| !c.whole && !matches!(c.rule, Some(Rule::P(_) | Rule::Holds(_)));
    let pair = || (0..wanted.len().saturating_sub(1)).find(|i| wanted[*i].0.title == wanted[*i + 1].0.title && tells(wanted[*i].0) && rows.iter().any(|r| numbers(*i)(r).is_some()));
    if let Some(at) = differ.then(pair).flatten() {
        let apart: Vec<Option<f64>> = rows.iter().map(numbers(at)).collect();
        titles.insert(at + 2, Column::new("Difference"));
        for (row, apart) in rows.iter_mut().zip(apart) {
            row.cells.insert(at + 2, apart.and_then(Cell::number));
        }
    }
    Some(Table { title: like.title.clone(), of: like.of.clone(), columns: titles, rows })
}

/// The first numbers of a table that has several groups, with a bar for each.
fn bars(merged: &Table, title: &str, groups: &[(&str, &Section)]) -> Option<Chart> {
    // An intercept is on a scale of its own.
    let rows = merged.rows.iter().filter(|r| r.name != "Intercept");
    let values = |r: &Row| r.cells.iter().take(groups.len()).map(|c| if let Some(Cell::Number(v)) = c { Some(*v) } else { None }).collect::<Option<Vec<_>>>();
    let bars: Vec<(String, Vec<f64>)> = rows.filter_map(|r| Some((r.name.clone(), values(r)?))).collect();
    let names = groups.iter().map(|(name, _)| name.to_string()).collect();
    // "Path coefficients: Path coefficient" says nothing new.
    let same = merged.title.to_lowercase().starts_with(&title.to_lowercase());
    let title = if same { merged.title.clone() } else { format!("{}: {title}", merged.title) };
    (1..=BARS).contains(&bars.len()).then_some(Chart::Groups { title, names, bars })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(note: &str, rows: &[(&str, f64)], more: bool) -> Arc<Report> {
        let rows: Vec<Row> = rows.iter().map(|(name, v)| Row { name: name.to_string(), cells: vec![Cell::number(*v), Cell::text("x")] }).collect();
        let table = Table { title: "Paths".into(), of: "Path".into(), columns: vec![Column::new("Value"), Column::new("Word")], rows };
        let section = |title: &str, group: &str, tables| Section {
            title: title.into(),
            group: group.into(),
            tables,
            charts: vec![Chart::Groups { title: String::new(), names: Vec::new(), bars: Vec::new() }],
            ..Section::default()
        };
        let mut sections = vec![section("Paths", "Results", vec![table.clone()]), section("Settings", "Details", vec![table.clone()])];
        if more {
            sections.push(section("Slopes", "Results", vec![table]));
        }
        Arc::new(Report { method: "PLS-SEM".into(), model_name: "M".into(), notes: vec!["Same".into(), note.into()], sections, ..Report::default() })
    }

    #[test]
    fn tables_of_groups_stand_side_by_side() {
        let groups = vec![
            Grouped { name: "A".into(), report: report("Few rows", &[("x", 1.0), ("x", 2.0), ("y", 3.0)], false) },
            Grouped { name: "B".into(), report: report("Many rows", &[("z", 7.0), ("x", 5.0)], true) },
        ];
        let all = side_by_side(groups);
        assert_eq!((all.name().as_str(), all.has_picture()), ("M, PLS-SEM by group", false));
        assert_eq!(all.notes, ["Same", "A: Few rows", "B: Many rows"]);
        // What only one group has can't be compared, and is left to that group.
        assert_eq!(all.sections.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Paths", "Settings"]);
        let t = &all.sections[0].tables[0];
        assert_eq!(t.columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Value (A)", "Value (B)", "Word (A)", "Word (B)"]);
        let first = |i: usize| (t.rows[i].name.as_str(), t.rows[i].cells[0].clone(), t.rows[i].cells[1].clone());
        assert_eq!(first(0), ("x", Cell::number(1.0), Cell::number(5.0)));
        assert_eq!(first(1), ("x", Cell::number(2.0), None));
        assert_eq!(first(3), ("z", None, Cell::number(7.0)));
        let Chart::Groups { names, bars, .. } = &all.sections[0].charts[0] else { panic!("bars") };
        // Only rows that all groups have, and each of them once.
        assert_eq!((names.len(), bars.as_slice()), (2, &[("x".to_string(), vec![1.0, 5.0])][..]));
    }

    #[test]
    fn rows_that_no_two_groups_share_are_not_compared() {
        let groups = [("A", "1"), ("B", "2")].map(|(name, row)| Grouped { name: name.into(), report: report("", &[(row, 1.0)], false) });
        assert!(side_by_side(groups.into()).sections.is_empty());
    }

    #[test]
    fn two_results_are_compared() {
        let named = |name: &str, report: Arc<Report>| Grouped { name: name.into(), report };
        let mut other = Report::clone(&report("", &[("y", 4.5), ("x", 1.0)], false));
        other.model_name = "N".into();
        // Another method has other columns.
        other.sections[0].tables[0].columns[1].title = "P values".into();
        let all = compared(vec![named("M, PLS-SEM", report("", &[("x", 1.5), ("y", 3.0)], false)), named("N, PLS-SEM", Arc::new(other))]);
        assert_eq!((all.name().as_str(), all.method.as_str(), all.model_name.as_str()), ("Comparison of M and N", "Comparison", "M and N"));
        assert_eq!(all.notes[0], "Differences are N minus M.");
        let t = &all.sections[0].tables[0];
        assert_eq!(t.columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Value (M)", "Value (N)", "Difference", "Word (M)", "P values (N)"]);
        assert_eq!(t.rows[0].cells[..3], [Cell::number(1.5), Cell::number(1.0), Cell::number(-0.5)]);
        let Chart::Groups { bars, .. } = &all.sections[0].charts[0] else { panic!("bars") };
        assert_eq!(bars[1], ("y".to_string(), vec![3.0, 4.5]));
    }

    #[test]
    fn names_lose_what_all_have_in_common() {
        let short = |names: &[&str]| short_names(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(short(&["Loyalty, PLS-SEM", "Loyalty, Bootstrapping"]), ["PLS-SEM", "Bootstrapping"]);
        assert_eq!(short(&["Loyalty, PLS-SEM", "Theory, PLS-SEM"]), ["Loyalty", "Theory"]);
        assert_eq!(short(&["Loyalty, PLS-SEM", "Loyalty, PLS-SEM 2"]), ["PLS-SEM", "PLS-SEM 2"]);
        assert_eq!(short(&["First look", "Second look"]), ["First look", "Second look"]);
    }
}
