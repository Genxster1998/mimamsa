//! Builds a column from cells of any kind, one after the other.

use crate::column::{Column, NO_WORD, Piece, join};
use crate::number::{exact, parse};
use crate::words::Words;

/// Numbers as long as all cells are, and else text.
pub(crate) enum Builder {
    Numbers(Vec<f64>),
    Text(Vec<i32>, Words),
}

impl Default for Builder {
    fn default() -> Self {
        Self::Numbers(Vec::new())
    }
}

impl Builder {
    pub fn nothing(&mut self) {
        match self {
            Self::Numbers(values) => values.push(f64::NAN),
            Self::Text(codes, _) => codes.push(NO_WORD),
        }
    }

    pub fn number(&mut self, value: f64) {
        match self {
            Self::Numbers(values) => values.push(value),
            Self::Text(codes, _) if value.is_nan() => codes.push(NO_WORD),
            Self::Text(codes, words) => codes.push(words.number(&exact(value))),
        }
    }

    /// Text that may be a number.
    pub fn cell(&mut self, text: &str, point: u8) {
        if let Self::Numbers(values) = self {
            if let Some(value) = parse(text.as_bytes(), point) {
                return values.push(value);
            }
            let mut words = Words::default();
            let codes = values.iter().map(|v| if v.is_nan() { NO_WORD } else { words.number(&exact(*v)) }).collect();
            *self = Self::Text(codes, words);
        }
        self.text(text);
    }

    /// Text, even if it looks like a number.
    pub fn text(&mut self, text: &str) {
        if let Self::Text(codes, words) = self {
            codes.push(words.number(text));
        }
    }

    pub fn finish(self) -> Result<Column, String> {
        match self {
            Self::Numbers(values) => Ok(Column::from_numbers(&values)),
            Self::Text(codes, words) => join(vec![Piece::Text(codes, words)]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_makes_it_text() {
        let mut b = Builder::default();
        b.number(1.0);
        b.nothing();
        b.cell("2.5", b'.');
        b.cell("old", b'.');
        b.number(3.0);
        let column = b.finish().unwrap();
        let read: Vec<Option<&str>> = (0..column.len()).map(|r| column.text(r)).collect();
        assert_eq!(read, [Some("1"), None, Some("2.5"), Some("old"), Some("3")]);
    }
}
