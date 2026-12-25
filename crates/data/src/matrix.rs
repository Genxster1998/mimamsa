//! Covariance and correlation matrices, for when there are no answers of
//! single people, only what was published about them.
//!
//! Two layouts are read. SmartPLS has a row for each variable, `cov` or `cor`
//! in the corner, and the columns `#mean`, `#stddev` and `#cases` at the end.
//! AMOS says in the columns `rowtype_` and `varname_` what each row holds.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::export::quoted;
use crate::number::parse;
use crate::variable::{listed, tidy};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MatrixKind {
    Covariance,
    Correlation,
}

/// How variables go together, without the answers themselves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Matrix {
    pub kind: MatrixKind,
    /// How many people or things it comes from.
    pub cases: u64,
    pub names: Vec<String>,
    /// One row for each variable, in the order of the names.
    pub values: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub means: Option<Vec<f64>>,
    /// Standard deviations. A covariance matrix has them on its diagonal, squared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviations: Option<Vec<f64>>,
}

impl Matrix {
    /// As CSV, in SmartPLS's layout, which can be read again.
    pub fn csv(&self) -> String {
        let corner = if self.kind == MatrixKind::Covariance { "cov" } else { "cor" };
        let mut out = std::iter::once(corner.to_string()).chain(self.names.iter().map(|n| quoted(n))).collect::<Vec<_>>().join(",");
        let extras = [("#mean", &self.means), ("#stddev", &self.deviations)];
        extras.iter().filter(|(_, values)| values.is_some()).for_each(|(name, _)| out.extend([",", name]));
        out.push_str(",#cases\n");
        for (i, (name, values)) in self.names.iter().zip(&self.values).enumerate() {
            let own = extras.iter().filter_map(|(_, values)| Some(values.as_ref()?[i]));
            let cells = values.iter().copied().chain(own).chain([self.cases as f64]).map(crate::exact);
            out.push_str(&std::iter::once(quoted(name)).chain(cells).collect::<Vec<_>>().join(","));
            out.push('\n');
        }
        out
    }
}

/// Whether the first row of a table is that of a matrix.
pub(crate) fn is_matrix(first: &[String]) -> bool {
    let has = |name: &str| first.iter().any(|c| c.trim().eq_ignore_ascii_case(name));
    (has("rowtype_") && has("varname_")) || (corner(first.first()).is_some() && has("#cases"))
}

fn corner(cell: Option<&String>) -> Option<MatrixKind> {
    match cell?.trim().to_lowercase().as_str() {
        "cov" | "covariance" | "covariances" => Some(MatrixKind::Covariance),
        "cor" | "corr" | "correlation" | "correlations" => Some(MatrixKind::Correlation),
        _ => None,
    }
}

/// Reads a matrix. The first row holds the names.
pub(crate) fn read(rows: &[Vec<String>], point: u8) -> Result<(Matrix, Vec<String>), String> {
    let rows: Vec<&Vec<String>> = rows.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let (first, rest) = rows.split_first().ok_or("There is nothing in it.")?;
    let head: Vec<String> = first.iter().map(|c| tidy(c)).collect();
    let mut raw = if head.iter().any(|h| h.eq_ignore_ascii_case("rowtype_")) { amos(&head, rest, point)? } else { smartpls(&head, rest, point)? };
    let mut notes = Vec::new();

    let n = raw.names.len();
    if n == 0 {
        return Err("The matrix has no variables.".into());
    }
    // One half is enough, as the other says the same.
    for i in 0..n {
        for j in 0..i {
            let (a, b) = (raw.values[i][j], raw.values[j][i]);
            let (x, y) = (&raw.names[i], &raw.names[j]);
            let one = match (a.is_nan(), b.is_nan()) {
                (true, true) => return Err(format!("The matrix has no value for {x} and {y}.")),
                (true, false) => b,
                (false, true) => a,
                (false, false) if (a - b).abs() > 1e-4 * (1.0 + a.abs().max(b.abs())) => return Err(format!("The matrix has two different values for {x} and {y}: {a} and {b}.")),
                _ => a,
            };
            (raw.values[i][j], raw.values[j][i]) = (one, one);
        }
        let own = raw.values[i][i];
        if own.is_nan() || own <= 0.0 {
            return Err(format!("The matrix has no variance for {}. The values from its upper left to its lower right corner have to be above 0.", raw.names[i]));
        }
        if raw.kind == MatrixKind::Correlation && (own - 1.0).abs() > 1e-6 {
            return Err(format!("{} correlates {own} with itself, which should be 1. If these are covariances, write `cov` and not `cor` in the file.", raw.names[i]));
        }
    }
    for i in 0..n {
        for j in 0..i {
            let r = raw.values[i][j] / (raw.values[i][i] * raw.values[j][j]).sqrt();
            if r.abs() > 1.0 + 1e-6 {
                return Err(format!("{} and {} can't go together that closely: their correlation would be {}.", raw.names[i], raw.names[j], crate::short(r)));
            }
        }
    }
    let cases = match raw.cases.iter().copied().filter(|c| !c.is_nan()).reduce(f64::min) {
        Some(cases) if cases >= 2.0 => cases,
        _ => return Err("The file doesn't say how many cases the matrix comes from. Add a column `#cases`, or a row `n` in the AMOS layout.".into()),
    };
    if raw.cases.iter().any(|c| !c.is_nan() && *c != cases) {
        notes.push(format!("The variables have different numbers of cases. The smallest, {}, is used for all of them.", crate::grouped(cases as usize)));
    }
    let all = |values: Vec<f64>| (values.len() == n && values.iter().all(|v| !v.is_nan())).then_some(values);
    let (means, deviations) = (all(raw.means), all(raw.deviations));
    if raw.kind == MatrixKind::Correlation && deviations.is_none() {
        notes.push("There are no standard deviations, so all variables are taken as standardized. To change that, add a column `#stddev`, or a row `stddev` in the AMOS layout.".into());
    }
    if let Some((which, _)) = deviations.iter().flatten().enumerate().find(|(_, d)| **d <= 0.0) {
        return Err(format!("The standard deviation of {} has to be above 0.", raw.names[which]));
    }
    if !is_possible(&raw.values) {
        notes.push("No answers could give exactly this matrix: some variables follow from others, or numbers were rounded too much. Some methods may refuse it.".into());
    }
    Ok((Matrix { kind: raw.kind, cases: cases as u64, names: raw.names, values: raw.values, means, deviations }, notes))
}

struct Raw {
    kind: MatrixKind,
    names: Vec<String>,
    values: Vec<Vec<f64>>,
    means: Vec<f64>,
    deviations: Vec<f64>,
    cases: Vec<f64>,
}

/// The number in a cell, NaN if it is empty.
fn number(row: &[String], column: usize, point: u8) -> Result<f64, String> {
    match row.get(column).map(|c| c.trim()).unwrap_or_default() {
        "" => Ok(f64::NAN),
        cell => parse(cell.as_bytes(), point).ok_or_else(|| format!("The matrix has `{cell}` where a number should be.")),
    }
}

/// The names of the variables, which stand above these columns.
fn names(head: &[String], columns: &[usize]) -> Result<Vec<String>, String> {
    let names: Vec<String> = columns.iter().map(|&c| head[c].clone()).collect();
    let mut seen = std::collections::HashSet::new();
    let twice: Vec<&String> = names.iter().filter(|name| !seen.insert(*name)).collect();
    if twice.is_empty() { Ok(names) } else { Err(format!("The matrix has more than one variable called {}. Give each its own name.", listed(&twice))) }
}

fn smartpls(head: &[String], rows: &[&Vec<String>], point: u8) -> Result<Raw, String> {
    let kind = corner(head.first()).ok_or("The first cell has to be `cov` or `cor`.")?;
    let extra = |name: &str| head.iter().position(|h| h.eq_ignore_ascii_case(name));
    let columns: Vec<usize> = (1..head.len()).filter(|&c| !head[c].is_empty() && !head[c].starts_with('#')).collect();
    let names = names(head, &columns)?;
    // The rows may come in another order than the columns.
    let mut place = vec![None; names.len()];
    for row in rows {
        let name = tidy(&row[0]);
        let at = names.iter().position(|n| *n == name).ok_or_else(|| format!("The matrix has a row for {name}, but no column."))?;
        place[at] = Some(*row);
    }
    let missing: Vec<&String> = names.iter().zip(&place).filter(|(_, row)| row.is_none()).map(|(name, _)| name).collect();
    if !missing.is_empty() {
        return Err(format!("The matrix has a column for {}, but no row.", listed(&missing)));
    }
    let rows: Vec<&Vec<String>> = place.into_iter().flatten().collect();
    let values = rows.iter().map(|row| columns.iter().map(|&c| number(row, c, point)).collect()).collect::<Result<_, _>>()?;
    let of = |name: &str| extra(name).map_or(Ok(Vec::new()), |c| rows.iter().map(|row| number(row, c, point)).collect::<Result<Vec<_>, _>>());
    Ok(Raw { kind, names, values, means: of("#mean")?, deviations: of("#stddev")?, cases: of("#cases")? })
}

fn amos(head: &[String], rows: &[&Vec<String>], point: u8) -> Result<Raw, String> {
    let find = |name: &str| head.iter().position(|h| h.eq_ignore_ascii_case(name)).ok_or_else(|| format!("The file has no column `{name}`."));
    let (kinds, whose) = (find("rowtype_")?, find("varname_")?);
    let columns: Vec<usize> = (0..head.len()).filter(|&c| c != kinds && c != whose && !head[c].is_empty()).collect();
    let names = names(head, &columns)?;
    let mut raw = Raw { kind: MatrixKind::Covariance, values: vec![vec![f64::NAN; names.len()]; names.len()], names, means: Vec::new(), deviations: Vec::new(), cases: Vec::new() };
    let mut found = false;
    for row in rows {
        let kind = row.get(kinds).map(|k| k.trim().to_lowercase()).unwrap_or_default();
        let values: Vec<f64> = columns.iter().map(|&c| number(row, c, point)).collect::<Result<_, _>>()?;
        match kind.as_str() {
            "n" => raw.cases = values,
            "mean" => raw.means = values,
            "stddev" | "sd" => raw.deviations = values,
            "cov" | "corr" => {
                raw.kind = if kind == "cov" { MatrixKind::Covariance } else { MatrixKind::Correlation };
                let name = row.get(whose).map(|n| tidy(n)).unwrap_or_default();
                let at = raw.names.iter().position(|n| *n == name).ok_or_else(|| format!("The matrix has a row for {name}, but no column."))?;
                raw.values[at] = values;
                found = true;
            }
            _ => return Err(format!("The file has a row of the type `{kind}`. Mimamsa knows `n`, `cov`, `corr`, `stddev` and `mean`.")),
        }
    }
    if found { Ok(raw) } else { Err("The file has neither `cov` nor `corr` rows.".into()) }
}

/// Whether some answers could give this matrix (it is positive definite).
fn is_possible(values: &[Vec<f64>]) -> bool {
    let n = values.len();
    let mut l = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let known: f64 = (0..j).map(|k| l[i][k] * l[j][k]).sum();
            let left = values[i][j] - known;
            if i == j {
                if left <= 1e-10 * values[i][i] {
                    return false;
                }
                l[i][i] = left.sqrt();
            } else {
                l[i][j] = left / l[j][j];
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<String>> {
        text.lines().map(|l| l.split(',').map(String::from).collect()).collect()
    }

    fn read_text(text: &str) -> Result<(Matrix, Vec<String>), String> {
        let rows = rows(text);
        assert!(is_matrix(&rows[0]), "{text}");
        read(&rows, b'.')
    }

    #[test]
    fn both_layouts_say_the_same() {
        let full = read_text("cov,a,b,#mean,#cases\na,4,1.2,3,100\nb,1.2,9,5,100").unwrap();
        assert_eq!(
            full.0,
            Matrix { kind: MatrixKind::Covariance, cases: 100, names: vec!["a".into(), "b".into()], values: vec![vec![4.0, 1.2], vec![1.2, 9.0]], means: Some(vec![3.0, 5.0]), deviations: None }
        );
        assert!(full.1.is_empty(), "{:?}", full.1);
        for text in [
            "cov,a,b,#mean,#cases\nb,1.2,9,5,100\na,4,,3,100",
            "rowtype_,varname_,a,b\nn,,100,100\ncov,a,4,1.2\ncov,b,1.2,9\nmean,,3,5",
            "ROWTYPE_,VARNAME_,a,b\nmean,,3,5\nCOV,b,1.2,9\ncov,a,4,\nN,,100,100\n,,,",
        ] {
            assert_eq!(read_text(text).unwrap(), full, "{text}");
        }
        let half = read_text("cor,a,b,#mean,#stddev,#cases\na,1,,3,2,90\nb,0.2,1,5,3,100").unwrap();
        assert_eq!((half.0.kind, half.0.cases, half.0.deviations), (MatrixKind::Correlation, 90, Some(vec![2.0, 3.0])));
        assert!(half.1[0].contains("smallest, 90"), "{:?}", half.1);
        let bare = read_text("rowtype_,varname_,a,b\nn,,50,50\ncorr,a,1,\ncorr,b,.2,1").unwrap();
        assert!(bare.0.deviations.is_none() && bare.1[0].contains("standardized"));
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        for deviations in [None, Some(vec![2.0, 3.25])] {
            let values = vec![vec![1.0, 1.0 / 3.0], vec![1.0 / 3.0, 1.0]];
            let m = Matrix { kind: MatrixKind::Correlation, cases: 1234, names: vec!["a".into(), "b c".into()], values, means: Some(vec![0.1, -5.0]), deviations };
            assert_eq!(read_text(&m.csv()).unwrap().0, m, "{}", m.csv());
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, about) in [
            ("cov,a,b,#cases\na,4,1,9\nb,2,9,9", "two different values for b and a: 2 and 1"),
            ("cov,a,b,#cases\na,4,,9\nb,,9,9", "no value for b and a"),
            ("cov,a,b,#cases\na,4,1,9", "a column for b, but no row"),
            ("cov,a,#cases\na,4,9\nb,2,9", "a row for b, but no column"),
            ("cov,a,b,#cases\na,-4,1,9\nb,1,9,9", "no variance for a"),
            ("cov,a,b,#cases\na,4,7,9\nb,7,9,9", "can't go together"),
            ("cor,a,b,#cases\na,4,1,9\nb,1,9,9", "covariances"),
            ("cov,a,b,#cases\na,4,1,\nb,1,9,", "#cases"),
            ("cov,a,b,#cases\na,4,x,9\nb,1,9,9", "`x`"),
            ("cov,a,a,#cases\na,4,1,9\na,1,9,9", "more than one variable called a"),
            ("rowtype_,varname_,a\nn,,5\nskew,,1", "`skew`"),
            ("rowtype_,varname_,a\nn,,5", "neither"),
        ] {
            let problem = read_text(text).unwrap_err();
            assert!(problem.contains(about), "{text}\n{problem}");
        }
        assert!(!is_matrix(&["cov".into(), "a".into()]) && !is_matrix(&["a".into(), "#cases".into()]));
        let singular = read_text("cov,a,b,c,#cases\na,1,1,0,9\nb,1,1,0,9\nc,0,0,1,9").unwrap();
        assert!(singular.1[0].contains("No answers could give"));
    }
}
