//! Models for several groups of rows at once, and what the groups share.

use std::collections::HashMap;

use mimamsa_model::{Model, Param};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::layout::{Layout, Role};
use super::{CbSem, Means};

/// What is equal in all groups, so that differences between them mean what
/// they seem to mean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Nothing. Each group has the same model, with numbers of its own.
    #[default]
    Configural,
    /// The loadings. Then paths can be compared.
    Weak,
    /// The loadings and intercepts of indicators. Then means of constructs can be compared: they are 0 in the first group and free in the others.
    Strong,
    /// The loadings, intercepts and means of constructs.
    StrongMeans,
    /// The loadings, intercepts and error variances of indicators. Means are 0 in the first group and free in the others.
    Strict,
    /// The loadings, intercepts, error variances and means of constructs.
    StrictMeans,
}

impl Level {
    pub const ALL: [Self; 6] = [Self::Configural, Self::Weak, Self::Strong, Self::StrongMeans, Self::Strict, Self::StrictMeans];
    /// The steps that are usually tested one after the other.
    pub const BASIC: [Self; 4] = [Self::Configural, Self::Weak, Self::Strong, Self::StrongMeans];
    /// The same up to error variances.
    pub const STRICT: [Self; 5] = [Self::Configural, Self::Weak, Self::Strong, Self::Strict, Self::StrictMeans];

    pub fn name(self) -> &'static str {
        match self {
            Self::Configural => "Configural",
            Self::Weak => "Weak",
            Self::Strong => "Strong",
            Self::StrongMeans => "Strong, with means",
            Self::Strict => "Strict",
            Self::StrictMeans => "Strict, with means",
        }
    }

    /// What is equal in all groups.
    pub fn equal(self) -> &'static str {
        match self {
            Self::Configural => "Nothing",
            Self::Weak => "Loadings",
            Self::Strong => "Loadings and intercepts",
            Self::StrongMeans => "Loadings, intercepts and construct means",
            Self::Strict => "Loadings, intercepts and error variances",
            Self::StrictMeans => "Loadings, intercepts, error variances and construct means",
        }
    }

    fn intercepts(self) -> bool {
        !matches!(self, Self::Configural | Self::Weak)
    }

    fn means(self) -> bool {
        matches!(self, Self::StrongMeans | Self::StrictMeans)
    }

    fn errors(self) -> bool {
        matches!(self, Self::Strict | Self::StrictMeans)
    }
}

/// What several groups have in common.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Alike {
    /// What is equal in all groups.
    pub level: Level,
    /// Whether the paths between constructs are equal as well.
    pub paths: bool,
    /// Numbers that differ between groups all the same (partial invariance).
    pub except: Vec<Param>,
    /// More numbers that are equal in all groups.
    pub also: Vec<Param>,
}

/// How a group's model differs from that of a single group.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Loose {
    /// The means of constructs are estimated, as intercepts are those of the
    /// first group.
    pub means: bool,
    /// The same for their variances, as loadings are those of the first group.
    pub variances: bool,
}

impl Layout {
    /// The same model for each of some groups. What they share has the same
    /// place among the numbers that are estimated.
    pub fn alike(model: &Model, how: &CbSem, groups: usize, alike: &Alike) -> Result<Vec<Self>, String> {
        let level = alike.level;
        let usual = matches!(how.means, Means::None | Means::Indicators);
        let how = CbSem { means: if level.intercepts() && how.means == Means::None { Means::Indicators } else { how.means }, ..how.clone() };
        let loose = Loose { means: usual && level.intercepts() && !level.means(), variances: level != Level::Configural };
        let mut all = (0..groups).map(|g| Self::loose(model, &how, if g == 0 { Loose::default() } else { loose })).collect::<Result<Vec<_>, _>>()?;
        let first = &all[0];
        let sorted = |list: &[Param]| list.iter().map(Param::sorted).collect::<Vec<_>>();
        let (except, also) = (sorted(&alike.except), sorted(&alike.also));
        for of in except.iter().chain(&also) {
            if !first.numbers.iter().any(|n| n.of.sorted() == *of) {
                return Err(format!("{} isn't a number of this model.", of.text(false)));
            }
        }
        // Indicators that cause a construct have means of their own, which say
        // nothing about how it is measured.
        let measures = |name: &String| (0..first.constructs).any(|c| first.reflective[c] && first.items[c].iter().any(|v| first.variables[*v] == *name));
        let shared: Vec<bool> = first
            .numbers
            .iter()
            .map(|n| {
                let usual = match &n.of {
                    Param::Loading { .. } => level != Level::Configural,
                    Param::Intercept { indicator } => level.intercepts() && measures(indicator),
                    Param::ErrorVariance { indicator } => level.errors() && measures(indicator),
                    Param::Mean { .. } => level.means(),
                    Param::Path { from, .. } => {
                        // Constructs without indicators are measured by others, which are their loadings.
                        let second = first.names.iter().position(|c| c == from).is_some_and(|c| first.items[c].is_empty());
                        alike.paths || second && level != Level::Configural
                    }
                    _ => false,
                };
                let of = n.of.sorted();
                usual && !except.contains(&of) || also.contains(&of)
            })
            .collect();
        join(&mut all, &shared);
        Ok(all)
    }
}

/// Gives each number its place among those of all groups.
fn join(all: &mut [Layout], shared: &[bool]) {
    let own = all[0].numbers.iter().filter_map(|n| if let Role::Free(at) = n.role { Some(at + 1) } else { None }).max().unwrap_or(0);
    let most = all.iter().map(|l| l.free).max().unwrap_or(0).max(own);
    // Groups of places that are the same, each known by one of them.
    let mut same: Vec<usize> = (0..most * all.len()).collect();
    fn root(same: &[usize], mut at: usize) -> usize {
        while same[at] != at {
            at = same[at];
        }
        at
    }
    for g in 1..all.len() {
        for i in (0..shared.len()).filter(|i| shared[*i]) {
            if let (Role::Free(a), Role::Free(b)) = (all[0].numbers[i].role, all[g].numbers[i].role) {
                let (a, b) = (root(&same, a), root(&same, g * most + b));
                same[a.max(b)] = a.min(b);
            }
        }
    }
    let mut places: HashMap<usize, usize> = HashMap::new();
    for (g, layout) in all.iter_mut().enumerate() {
        for n in &mut layout.numbers {
            if let Role::Free(at) = n.role {
                let next = places.len();
                n.role = Role::Free(*places.entry(root(&same, g * most + at)).or_insert(next));
            }
        }
    }
    all.iter_mut().for_each(|l| l.free = places.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::tests::survey;
    use crate::{Scale, Spot};
    use mimamsa_model::{Constraint, Kind};

    fn free(level: Level, alike: impl FnOnce(&mut Alike), how: &CbSem) -> usize {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        let mut a = Alike { level, ..Alike::default() };
        alike(&mut a);
        let all = Layout::alike(&m, how, 3, &a).unwrap();
        assert!(all.iter().all(|l| l.free == all[0].free));
        all[0].free
    }

    #[test]
    fn groups_share_what_is_equal() {
        // 14 loadings, 20 intercepts and errors, 7 paths, 6 constructs.
        let usual = CbSem::default();
        assert_eq!(free(Level::Configural, |_| (), &usual), 150);
        assert_eq!(free(Level::Weak, |_| (), &usual), 150 - 28);
        assert_eq!(free(Level::Weak, |_| (), &CbSem { scale: Scale::Variance, ..usual.clone() }), 150 - 28);
        assert_eq!(free(Level::Strong, |_| (), &usual), 150 - 28 + 20 + 12);
        assert_eq!(free(Level::StrongMeans, |_| (), &usual), 150 - 28 + 20);
        assert_eq!(free(Level::Strict, |_| (), &usual), 150 - 28 + 20 + 12 - 40);
        assert_eq!(free(Level::StrictMeans, |_| (), &usual), 150 - 28 + 20 - 40);
        let loading = |i: &str| Param::Loading { construct: "QUAL".into(), indicator: i.into() };
        assert_eq!(free(Level::Weak, |a| a.paths = true, &usual), 150 - 28 - 14);
        assert_eq!(free(Level::Weak, |a| a.except = vec![loading("QUAL2")], &usual), 150 - 28 + 2);
        assert_eq!(free(Level::Configural, |a| a.also = vec![loading("QUAL2")], &usual), 150 - 2);
    }

    #[test]
    fn labels_hold_within_each_group() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        for i in ["QUAL2", "QUAL3"] {
            m.constrain(Constraint { of: Param::Loading { construct: "QUAL".into(), indicator: i.into() }, fixed: None, label: Some("a".into()), start: None }).unwrap();
        }
        let all = Layout::alike(&m, &CbSem::default(), 2, &Alike::default()).unwrap();
        let at = |g: usize, i: usize| all[g].numbers[i].role;
        assert!(at(0, 1) == at(0, 2) && at(1, 1) == at(1, 2) && at(0, 1) != at(1, 1));
        let all = Layout::alike(&m, &CbSem::default(), 2, &Alike { level: Level::Weak, ..Alike::default() }).unwrap();
        assert_eq!((all[0].numbers[1].role, all[0].free), (all[1].numbers[2].role, 49 * 2 - 13));
        let none = Alike { except: vec![Param::Path { from: "LOY".into(), to: "QUAL".into() }], ..Alike::default() };
        assert!(Layout::alike(&m, &CbSem::default(), 2, &none).unwrap_err().contains("isn't a number"));
        assert!(all[0].numbers.iter().all(|n| !matches!(n.spot, Spot::Nu(_))));
    }
}
