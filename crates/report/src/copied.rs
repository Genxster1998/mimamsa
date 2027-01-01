//! A table, or a part of it, for the clipboard: as HTML, which Word, Excel and
//! the like paste as a table, and as text with tabs for everything else.

use std::fmt::Write as _;
use std::ops::Range;

use crate::html::escaped;
use crate::{Cell, Table};

/// The same cells twice. An app takes what it understands best.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copied {
    pub html: String,
    pub text: String,
}

/// Some cells of a table. The names of its rows are column 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub rows: Range<usize>,
    pub columns: Range<usize>,
    /// With the titles of the columns above.
    pub titled: bool,
}

/// What a cell holds, as far as Excel has to know.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Words,
    Whole,
    Number,
}

impl Table {
    /// All of it, with its titles.
    pub fn all(&self) -> Part {
        Part { rows: 0..self.rows.len(), columns: 0..self.columns.len() + 1, titled: true }
    }

    pub fn copied(&self, part: &Part, digits: usize) -> Copied {
        let columns = part.columns.start..part.columns.end.min(self.columns.len() + 1);
        let rows = part.rows.start..part.rows.end.min(self.rows.len());
        // Above a column of numbers, its title stands on the right as well.
        let worded = |c: usize| c == 0 || self.rows.iter().any(|r| matches!(r.cells.get(c - 1), Some(Some(Cell::Text(_)))));
        let words: Vec<bool> = columns.clone().map(worded).collect();
        let mut out = Copied { html: "<table style=\"border-collapse:collapse\">".into(), text: String::new() };
        if part.titled {
            let titles = columns.clone().map(|c| c.checked_sub(1).map_or(&self.of, |c| &self.columns[c].title));
            out.html.push_str("<thead>");
            out.line(titles.zip(&words).map(|(title, words)| (title.clone(), Kind::Words, !words)), "border-top:1pt solid black;border-bottom:.5pt solid black;", digits);
            out.html.push_str("</thead>");
        }
        out.html.push_str("<tbody>");
        for row in rows.clone() {
            let cells = columns.clone().zip(&words).map(|(c, words)| {
                let Some(c) = c.checked_sub(1) else { return (self.rows[row].name.clone(), Kind::Words, false) };
                let (column, cell) = (&self.columns[c], self.rows[row].cells.get(c).unwrap_or(&None));
                let kind = match cell {
                    Some(Cell::Number(_)) if column.whole => Kind::Whole,
                    Some(Cell::Number(_)) => Kind::Number,
                    _ => Kind::Words,
                };
                (column.show(cell, digits), kind, !words)
            });
            let line = if part.titled && row + 1 == rows.end { "border-bottom:1pt solid black;" } else { "" };
            out.line(cells, line, digits);
        }
        out.html.push_str("</tbody></table>");
        out
    }
}

impl Copied {
    /// One row: what its cells say, what that is, and whether it stands on the right.
    fn line(&mut self, cells: impl Iterator<Item = (String, Kind, bool)>, style: &str, digits: usize) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.html.push_str("<tr>");
        for (at, (text, kind, right)) in cells.enumerate() {
            if at > 0 {
                self.text.push('\t');
            }
            // A cell is one cell, whatever its name has in it.
            self.text.extend(text.chars().map(|c| if c.is_control() { ' ' } else { c }));
            // Excel would show 0.500 as 0.5, and take a name such as 1-2 for a date.
            let format = match kind {
                Kind::Words => "\\@".into(),
                Kind::Whole => "\\#\\,\\#\\#0".into(),
                Kind::Number if digits == 0 => "0".into(),
                Kind::Number => format!("0\\.{}", "0".repeat(digits)),
            };
            let side = if right { "right" } else { "left" };
            // Some understand the side of a title only as an attribute.
            let _ = write!(self.html, "<td align=\"{side}\" valign=\"bottom\" style=\"{style}padding:2pt 6pt;text-align:{side};mso-number-format:'{format}'\">{}</td>", escaped(&text));
        }
        self.html.push_str("</tr>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Column, Row, Rule};

    fn table() -> Table {
        let row = |name: &str, cells: [Option<Cell>; 3]| Row { name: name.into(), cells: cells.into() };
        Table {
            title: "Paths".into(),
            of: "Path".into(),
            columns: vec![Column::with("p", Rule::P(0.05)), Column::whole("Rows"), Column::new("Kind")],
            rows: vec![
                row("A -> B", [Some(Cell::Number(0.5)), Some(Cell::Number(1234.0)), Some(Cell::Text("1-2".into()))]),
                row("B & C\tnew", [None, Some(Cell::Number(7.0)), Some(Cell::Text("direct".into()))]),
            ],
        }
    }

    #[test]
    fn all_of_a_table_has_its_titles() {
        let copied = table().copied(&table().all(), 3);
        assert_eq!(copied.text, "Path\tp\tRows\tKind\nA -> B\t0.500\t1,234\t1-2\nB & C new\t\t7\tdirect");
        assert_eq!(copied.html.matches("<tr>").count(), 3);
        assert_eq!(copied.html.matches("<td").count(), 12, "empty cells keep their place");
        assert!(copied.html.contains("mso-number-format:'0\\.000'\">0.500</td>"), "{}", copied.html);
        assert!(copied.html.contains("text-align:left;mso-number-format:'\\@'\">1-2</td>"), "no date: {}", copied.html);
        assert!(copied.html.contains("A -&gt; B") && copied.html.contains("B &amp; C"), "{}", copied.html);
    }

    #[test]
    fn a_part_is_only_what_was_selected() {
        let part = Part { rows: 0..9, columns: 1..3, titled: false };
        assert_eq!(table().copied(&part, 2).text, "0.50\t1,234\n\t7");
        assert!(!table().copied(&part, 2).html.contains("border-top"));
        let part = Part { rows: 1..2, columns: 2..3, titled: true };
        assert_eq!(table().copied(&part, 0).text, "Rows\n7");
    }
}
