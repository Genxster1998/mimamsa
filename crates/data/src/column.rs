//! One variable's values, for every row.

use arrow_array::StringArray;
use arrow_buffer::{ArrowNativeType, ScalarBuffer};
use rayon::prelude::*;

use crate::words::Words;

/// A row that has no text.
pub(crate) const NO_WORD: i32 = -1;

/// The kinds of number that values are kept as. One value of each stands for
/// "nothing here", so that no list beside it is needed.
pub(crate) trait Number: ArrowNativeType {
    const NOTHING: Self;
    /// NaN if there is nothing.
    fn get(self) -> f64;
    /// A value that is known to fit, or NaN for nothing.
    fn put(value: f64) -> Self;
    fn is_nothing(self) -> bool;
}

macro_rules! whole_number {
    ($($t:ty),*) => {$(
        impl Number for $t {
            const NOTHING: Self = <$t>::MIN;
            #[inline]
            fn get(self) -> f64 {
                if self == Self::NOTHING { f64::NAN } else { f64::from(self) }
            }
            #[inline]
            fn put(value: f64) -> Self {
                if value.is_nan() { Self::NOTHING } else { value as $t }
            }
            #[inline]
            fn is_nothing(self) -> bool {
                self == Self::NOTHING
            }
        }
    )*};
}
whole_number!(i8, i16, i32);

impl Number for f64 {
    const NOTHING: Self = f64::NAN;
    #[inline]
    fn get(self) -> f64 {
        self
    }
    #[inline]
    fn put(value: f64) -> Self {
        value
    }
    #[inline]
    fn is_nothing(self) -> bool {
        self.is_nan()
    }
}

/// Values for every row, in as little room as holds them exactly. Copies are
/// free: they share the values.
#[derive(Clone, Debug)]
pub enum Column {
    I8(ScalarBuffer<i8>),
    I16(ScalarBuffer<i16>),
    I32(ScalarBuffer<i32>),
    F64(ScalarBuffer<f64>),
    /// For each row the place of its text among the different ones, or -1.
    Text(ScalarBuffer<i32>, StringArray),
}

/// Runs the same code for each kind of number.
macro_rules! numbers {
    ($column:expr, $values:ident => $numbers:expr, $codes:ident, $words:ident => $text:expr) => {
        match $column {
            $crate::column::Column::I8($values) => $numbers,
            $crate::column::Column::I16($values) => $numbers,
            $crate::column::Column::I32($values) => $numbers,
            $crate::column::Column::F64($values) => $numbers,
            $crate::column::Column::Text($codes, $words) => $text,
        }
    };
}
pub(crate) use numbers;

impl Column {
    pub fn len(&self) -> usize {
        numbers!(self, values => values.len(), codes, _words => codes.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_text(&self) -> bool {
        matches!(self, Self::Text(..))
    }

    /// The number in a row. NaN if there is none, or text.
    #[inline]
    pub fn number(&self, row: usize) -> f64 {
        numbers!(self, values => values[row].get(), _codes, _words => f64::NAN)
    }

    /// The text in a row, if there is any.
    pub fn text(&self, row: usize) -> Option<&str> {
        match self {
            Self::Text(codes, words) if codes[row] != NO_WORD => Some(words.value(codes[row] as usize)),
            _ => None,
        }
    }

    /// Copies the numbers of the rows from `from` on. NaN where there is none.
    pub fn copy(&self, from: usize, into: &mut [f64]) {
        let rows = from..from + into.len();
        numbers!(self, values => {
            for (to, value) in into.iter_mut().zip(&values[rows]) {
                *to = value.get();
            }
        }, _codes, _words => into.fill(f64::NAN));
    }

    /// Copies the numbers of these rows. NaN where there is none.
    pub fn pick(&self, rows: &[u32], into: &mut [f64]) {
        numbers!(self, values => {
            for (to, &row) in into.iter_mut().zip(rows) {
                *to = values[row as usize].get();
            }
        }, _codes, _words => into.fill(f64::NAN));
    }

    /// How many rows have nothing in them.
    pub fn nothing(&self) -> usize {
        fn count<T: Number>(values: &[T]) -> usize {
            values.par_chunks(1 << 16).map(|part| part.iter().filter(|v| v.is_nothing()).count()).sum()
        }
        numbers!(self, values => count(values), codes, _words => codes.par_iter().filter(|c| **c == NO_WORD).count())
    }

    /// From numbers, where NaN means nothing.
    pub fn from_numbers(values: &[f64]) -> Self {
        let pieces = values.par_chunks(1 << 16).map(Piece::numbers).collect();
        join(pieces).unwrap_or_else(|_| Self::F64(values.to_vec().into()))
    }

    /// From texts, where `None` means nothing.
    pub fn from_texts<'a>(texts: impl IntoIterator<Item = Option<&'a str>>) -> Result<Self, String> {
        let mut words = Words::default();
        let codes = texts.into_iter().map(|text| text.map_or(NO_WORD, |t| words.number(t))).collect();
        join(vec![Piece::Text(codes, words)])
    }
}

/// A stretch of a column, as one thread read it.
pub(crate) enum Piece {
    I8(Vec<i8>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    F64(Vec<f64>),
    Text(Vec<i32>, Words),
}

impl Piece {
    /// Takes as little room as holds the numbers exactly.
    pub fn numbers(values: &[f64]) -> Self {
        fn all<T: Number>(values: &[f64]) -> Vec<T> {
            values.iter().map(|&v| T::put(v)).collect()
        }
        let (mut whole, mut low, mut high) = (true, 0f64, 0f64);
        for &v in values {
            whole &= v == v.trunc() || v.is_nan();
            low = low.min(v);
            high = high.max(v);
        }
        // The lowest number of each kind stands for nothing.
        let within = |lowest: f64, highest: f64| whole && low > lowest && high <= highest;
        if within(f64::from(i8::MIN), f64::from(i8::MAX)) {
            Self::I8(all(values))
        } else if within(f64::from(i16::MIN), f64::from(i16::MAX)) {
            Self::I16(all(values))
        } else if within(f64::from(i32::MIN), f64::from(i32::MAX)) {
            Self::I32(all(values))
        } else {
            Self::F64(values.to_vec())
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::I8(v) => v.len(),
            Self::I16(v) => v.len(),
            Self::I32(v) => v.len(),
            Self::F64(v) => v.len(),
            Self::Text(v, _) => v.len(),
        }
    }

    pub fn is_text(&self) -> bool {
        matches!(self, Self::Text(..))
    }

    fn size(&self) -> u8 {
        match self {
            Self::I8(_) => 1,
            Self::I16(_) => 2,
            Self::I32(_) => 4,
            _ => 8,
        }
    }
}

/// Puts the pieces of a column together. They are all numbers or all text.
pub(crate) fn join(pieces: Vec<Piece>) -> Result<Column, String> {
    fn all<T: Number>(pieces: Vec<Piece>, rows: usize) -> ScalarBuffer<T> {
        fn add<A: Number, B: Number>(from: &[A], to: &mut Vec<B>) {
            to.extend(from.iter().map(|v| B::put(v.get())));
        }
        let mut values = Vec::with_capacity(rows);
        for piece in pieces {
            match &piece {
                Piece::I8(v) => add(v, &mut values),
                Piece::I16(v) => add(v, &mut values),
                Piece::I32(v) => add(v, &mut values),
                Piece::F64(v) => add(v, &mut values),
                Piece::Text(..) => unreachable!("text among numbers"),
            }
        }
        values.into()
    }
    let rows = pieces.iter().map(Piece::len).sum();
    if pieces.iter().any(Piece::is_text) {
        return join_text(pieces, rows);
    }
    Ok(match pieces.iter().map(Piece::size).max().unwrap_or(1) {
        1 => Column::I8(all(pieces, rows)),
        2 => Column::I16(all(pieces, rows)),
        4 => Column::I32(all(pieces, rows)),
        _ => Column::F64(all(pieces, rows)),
    })
}

fn join_text(pieces: Vec<Piece>, rows: usize) -> Result<Column, String> {
    let mut words = Words::default();
    let mut codes = Vec::with_capacity(rows);
    for piece in pieces {
        let Piece::Text(theirs, its) = piece else { unreachable!("numbers among text") };
        if codes.is_empty() {
            (codes, words) = (theirs, its);
            codes.reserve(rows - codes.len());
            continue;
        }
        let ours: Vec<i32> = its.iter().map(|word| words.number(word)).collect();
        codes.extend(theirs.iter().map(|&c| if c == NO_WORD { NO_WORD } else { ours[c as usize] }));
    }
    Ok(Column::Text(codes.into(), words.into_array()?))
}

#[cfg(test)]
mod tests {
    use arrow_array::Array as _;

    use super::*;

    fn back(column: &Column) -> Vec<Option<f64>> {
        (0..column.len()).map(|row| Some(column.number(row)).filter(|v| !v.is_nan())).collect()
    }

    #[test]
    fn numbers_take_little_room_and_come_back_exactly() {
        const NO: f64 = f64::NAN;
        let kind = |values: &[f64]| {
            let column = Column::from_numbers(values);
            let expected: Vec<Option<f64>> = values.iter().map(|v| Some(*v).filter(|v| !v.is_nan())).collect();
            assert_eq!(back(&column), expected);
            let mut copied = vec![0.0; values.len()];
            column.copy(0, &mut copied);
            assert!(copied.iter().zip(values).all(|(a, b)| a == b || (a.is_nan() && b.is_nan())));
            assert_eq!(column.nothing(), values.iter().filter(|v| v.is_nan()).count());
            match column {
                Column::I8(_) => 1,
                Column::I16(_) => 2,
                Column::I32(_) => 4,
                Column::F64(_) => 8,
                Column::Text(..) => 0,
            }
        };
        assert_eq!(kind(&[1.0, 7.0, NO, -127.0, 127.0]), 1);
        assert_eq!(kind(&[NO, NO]), 1);
        assert_eq!(kind(&[]), 1);
        assert_eq!(kind(&[-128.0]), 2, "the lowest number stands for nothing");
        assert_eq!(kind(&[128.0, NO]), 2);
        assert_eq!(kind(&[-32768.0]), 4);
        assert_eq!(kind(&[2_147_483_647.0, NO]), 4);
        assert_eq!(kind(&[-2_147_483_648.0]), 8);
        assert_eq!(kind(&[2_147_483_648.0]), 8);
        assert_eq!(kind(&[0.5, NO, 3.0]), 8);
    }

    #[test]
    fn pieces_of_different_kinds_fit_together() {
        let pieces = vec![Piece::numbers(&[1.0, f64::NAN]), Piece::numbers(&[300.0]), Piece::numbers(&[f64::NAN, 2.5]), Piece::numbers(&[70_000.0])];
        assert_eq!(back(&join(pieces).unwrap()), [Some(1.0), None, Some(300.0), None, Some(2.5), Some(70_000.0)]);

        let text = |words: &[Option<&str>]| {
            let mut all = Words::default();
            let codes = words.iter().map(|w| w.map_or(NO_WORD, |w| all.number(w))).collect();
            Piece::Text(codes, all)
        };
        let column = join(vec![text(&[None, None]), text(&[Some("b"), None, Some("a")]), text(&[Some("a"), Some("c"), Some("b")])]).unwrap();
        let read: Vec<Option<&str>> = (0..column.len()).map(|row| column.text(row)).collect();
        assert_eq!(read, [None, None, Some("b"), None, Some("a"), Some("a"), Some("c"), Some("b")]);
        let Column::Text(_, words) = &column else { panic!("not text") };
        assert_eq!(words.len(), 3, "each text is kept once");
    }
}
