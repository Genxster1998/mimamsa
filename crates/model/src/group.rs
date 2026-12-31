//! Which variables belong together, going by their names.

use mimamsa_data::tidy;

/// The name without the number at its end, and whether there was one.
fn stem(name: &str) -> (&str, bool) {
    let without = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let numbered = without.len() < name.len();
    let stem = without.trim_end_matches(['_', '-', '.', ' ']);
    if stem.is_empty() { (name, false) } else { (stem, numbered) }
}

/// Variables that are named alike and numbered, such as `SAT1` to `SAT3`, are
/// most likely the indicators of one construct. Gives a name and the variables
/// for each. What stands alone is left out.
pub fn by_name<'a>(variables: impl IntoIterator<Item = &'a str>) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for name in variables {
        let (stem, true) = stem(name) else { continue };
        match found.iter_mut().find(|(s, _)| s == stem) {
            Some((_, some)) => some.push(name.into()),
            None => found.push((stem.into(), vec![name.into()])),
        }
    }
    found.retain(|(_, some)| some.len() > 1);
    found
}

/// What a construct with these indicators is best called: what their names
/// have in common.
pub fn name_for(indicators: &[String]) -> Option<String> {
    let (first, rest) = indicators.split_first()?;
    if rest.is_empty() {
        return Some(tidy(first));
    }
    let same = rest.iter().fold(first.as_str(), |same, name| {
        let end = same.char_indices().zip(name.chars()).find(|((_, a), b)| a != b).map_or(same.len().min(name.len()), |((at, _), _)| at);
        &same[..end]
    });
    // `item1` and `item10` have the 1 in common, too.
    let same = same.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches(['_', '-', '.', ' ']);
    Some(tidy(same)).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_are_grouped_by_their_names() {
        let names = ["id", "age", "QUAL1", "QUAL2", "comp_1", "comp_2", "comp_3", "QUAL3", "alone1", "1", "2"];
        let found = by_name(names);
        let found: Vec<(&str, usize)> = found.iter().map(|(name, some)| (name.as_str(), some.len())).collect();
        assert_eq!(found, [("QUAL", 3), ("comp", 3)]);
    }

    #[test]
    fn a_construct_is_named_after_its_indicators() {
        let name = |some: &[&str]| name_for(&some.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(name(&["SAT1", "SAT2"]), Some("SAT".into()));
        assert_eq!(name(&["comp_1", "comp_10", "comp_11"]), Some("comp".into()));
        assert_eq!(name(&["age"]), Some("age".into()));
        assert_eq!((name(&["age", "income"]), name(&[])), (None, None));
        assert_eq!(name(&["Müde 1", "Müde 2"]), Some("Müde".into()));
        assert_eq!(name(&["é1", "è1"]), None, "letters aren't cut in half");
    }
}
