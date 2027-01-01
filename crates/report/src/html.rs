//! A report as one HTML file that needs nothing else: to open in a browser,
//! to send to others, and to print.

use std::fmt::Write as _;

use crate::{Chosen, Report, Section, Table, Tint};

const STYLE: &str = include_str!("report.css");
const SCRIPT: &str = include_str!("report.js");

pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The file. `made_with` names the app, and `cite` says how to cite it.
pub fn html(report: &Report, chosen: Chosen, digits: usize, made_with: &str, cite: &str) -> String {
    let title = escaped(&report.name());
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n<nav aria-label=\"Contents\">\n"
    );
    let _ = writeln!(out, "<input id=\"find\" type=\"search\" placeholder=\"Filter rows\" aria-label=\"Filter rows\">");
    // Groups come one after another, behind what compares them.
    let parts = || std::iter::once(("", "", report)).chain(report.groups.iter().map(|g| (g.name.as_str(), ": ", &*g.report))).enumerate();
    for (p, (of, colon, part)) in parts() {
        if part.has_picture() {
            let _ = writeln!(out, "<a href=\"#model{p}\">{}{colon}Model</a>", escaped(of));
        }
        let mut group = "";
        for (i, section) in part.sections.iter().enumerate() {
            if section.group != group {
                group = &section.group;
                let _ = writeln!(out, "<h2>{}{colon}{}</h2>", escaped(of), escaped(group));
            }
            let _ = writeln!(out, "<a href=\"#s{p}-{i}\">{}</a>", escaped(&section.title));
        }
    }
    let _ = writeln!(out, "</nav>\n<main>\n<header><h1>{title}</h1><p>{}</p></header>", escaped(made_with));
    for (p, (of, _, part)) in parts() {
        if p > 0 {
            let _ = writeln!(out, "<header><h1>{}</h1></header>", escaped(of));
        }
        // The first one says what there is to know about all of them.
        for note in part.notes.iter().filter(|_| p == 0) {
            let _ = writeln!(out, "<p class=\"note\">{}</p>", escaped(note));
        }
        if part.has_picture() {
            let _ = writeln!(out, "<section id=\"model{p}\"><h2>Model</h2><figure class=\"model\">{}</figure></section>", part.picture(chosen, digits).0);
        }
        for (i, one) in part.sections.iter().enumerate() {
            section(&mut out, &format!("s{p}-{i}"), one, digits);
        }
    }
    let _ = write!(out, "<footer><h2>How to cite</h2><p>{}</p></footer>\n</main>\n<script>\n{SCRIPT}</script>\n</body>\n</html>\n", escaped(cite));
    out
}

fn section(out: &mut String, id: &str, section: &Section, digits: usize) {
    let _ = writeln!(out, "<section id=\"{id}\"><h2>{}</h2><p class=\"about\">{}</p>", escaped(&section.title), escaped(&section.about));
    section.tables.iter().for_each(|t| table(out, t, t.title != section.title, digits));
    if !section.charts.is_empty() {
        // Many charts are only looked at by those who want to.
        let many = section.charts.len() > 4;
        let _ = writeln!(out, "{}<div class=\"charts\">", if many { format!("<details><summary>{} charts</summary>", section.charts.len()) } else { String::new() });
        for chart in &section.charts {
            let _ = writeln!(out, "<figure><figcaption>{}</figcaption>{}</figure>", escaped(chart.title()), chart.svg(560.0, digits));
        }
        let _ = writeln!(out, "</div>{}", if many { "</details>" } else { "" });
    }
    out.push_str("</section>\n");
}

fn table(out: &mut String, table: &Table, titled: bool, digits: usize) {
    if titled {
        let _ = writeln!(out, "<h3>{}</h3>", escaped(&table.title));
    }
    if table.rows.is_empty() {
        out.push_str("<p class=\"about\">There is nothing to show here.</p>\n");
        return;
    }
    if let Some(colours) = table.colours() {
        let _ = writeln!(out, "<p class=\"about\">{}</p>", escaped(&colours));
    }
    let _ = write!(out, "<div class=\"scroll\"><table><thead><tr><th scope=\"col\">{}</th>", escaped(&table.of));
    for column in &table.columns {
        let _ = write!(out, "<th scope=\"col\">{}</th>", escaped(&column.title));
    }
    out.push_str("</tr></thead><tbody>\n");
    for row in &table.rows {
        let _ = write!(out, "<tr><th scope=\"row\">{}</th>", escaped(&row.name));
        for (column, cell) in table.columns.iter().zip(&row.cells) {
            let class = match (column.tint(cell), cell) {
                (Some(Tint::Good), _) => " class=\"good\"",
                (Some(Tint::Bad), _) => " class=\"bad\"",
                (None, Some(crate::Cell::Text(_))) => " class=\"text\"",
                _ => "",
            };
            let _ = write!(out, "<td{class}>{}</td>", escaped(&column.show(cell, digits)));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table></div>\n");
}
