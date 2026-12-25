//! Mimamsa's data: reading it from files, keeping it, and sorting, filtering
//! and describing it. Nothing here draws or knows about the app.

mod build;
mod column;
mod condition;
mod data;
mod dates;
mod derive;
mod excel;
mod export;
mod header;
mod number;
mod order;
mod progress;
mod relate;
mod spss;
mod stata;
mod summary;
mod text;
mod variable;
mod words;

pub mod import;
pub mod matrix;
pub mod store;

pub use column::Column;
pub use condition::{Condition, Group, Test, matching};
pub use data::{Answers, Data, Rows};
pub use derive::{Combine, Made, Others, Recode};
pub use export::{Written, export};
pub use header::{Decimal, Options, Separator};
pub use import::{Contents, Kind, Preview, preview, read};
pub use matrix::{Matrix, MatrixKind};
pub use number::{exact, short};
pub use order::{SortBy, sorted};
pub use progress::Progress;
pub use relate::{Gaps, Relations, relations};
pub use summary::{Counted, Spread, Summary, Tally, describe, describe_all, spread, tally};
pub use variable::{Scale, Value, ValueLabel, Variable, listed, tidy};

/// A number of things in words: "1 row" or "12,345 rows".
pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {many}", grouped(n)) }
}

/// A whole number with a comma after every three digits.
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_read_well() {
        assert_eq!(super::count(1, "row", "rows"), "1 row");
        assert_eq!(super::count(0, "row", "rows"), "0 rows");
        assert_eq!(super::count(5_000_000, "row", "rows"), "5,000,000 rows");
        assert_eq!((super::grouped(999), super::grouped(1000)), ("999".into(), "1,000".into()));
    }
}
