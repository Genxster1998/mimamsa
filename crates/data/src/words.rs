//! Different texts, each with a number. A column of text keeps those numbers,
//! which take little room and are quick to compare.

use std::hash::BuildHasher as _;

use arrow_array::StringArray;
use arrow_buffer::{Buffer, OffsetBuffer, ScalarBuffer};
use hashbrown::{DefaultHashBuilder, HashTable};

/// Texts in the order they came, one after the other in `all`.
#[derive(Clone, Default)]
pub(crate) struct Words {
    all: String,
    ends: Vec<usize>,
    table: HashTable<u32>,
    hasher: DefaultHashBuilder,
}

fn word<'a>(all: &'a str, ends: &[usize], n: usize) -> &'a str {
    let from = if n == 0 { 0 } else { ends[n - 1] };
    &all[from..ends[n]]
}

impl Words {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn get(&self, n: usize) -> &str {
        word(&self.all, &self.ends, n)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|n| self.get(n))
    }

    /// The number of a text, which is a new one if it hasn't come yet.
    pub fn number(&mut self, text: &str) -> i32 {
        let Self { all, ends, table, hasher } = self;
        let hash = hasher.hash_one(text);
        if let Some(&n) = table.find(hash, |&n| word(all, ends, n as usize) == text) {
            return n as i32;
        }
        let n = ends.len() as u32;
        table.insert_unique(hash, n, |&n| hasher.hash_one(word(all, ends, n as usize)));
        all.push_str(text);
        ends.push(all.len());
        n as i32
    }

    pub fn into_array(self) -> Result<StringArray, String> {
        if self.all.len() > i32::MAX as usize {
            return Err("One column holds more than 2 GB of text, which is too much. Leave it out of the file and import it again.".into());
        }
        let offsets: Vec<i32> = std::iter::once(0).chain(self.ends.iter().map(|&end| end as i32)).collect();
        Ok(StringArray::new(OffsetBuffer::new(ScalarBuffer::from(offsets)), Buffer::from_vec(self.all.into_bytes()), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_keeps_its_number() {
        let mut words = Words::default();
        let many: Vec<String> = (0..5000).map(|i| format!("word {}", i % 1700)).collect();
        for (i, w) in many.iter().enumerate() {
            assert_eq!(words.number(w), (i % 1700) as i32);
        }
        assert_eq!((words.number(""), words.len()), (1700, 1701));
        let array = words.clone().into_array().unwrap();
        assert!(words.iter().eq(array.iter().flatten()));
    }
}
