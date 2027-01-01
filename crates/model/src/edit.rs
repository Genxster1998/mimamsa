//! Changes to a model. Each one leaves it whole: what hangs on something that
//! goes away goes with it. An error is a sentence for whoever asked.

use mimamsa_data::tidy;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Construct, Covariance, ErrorCovariance, Indicator, Kind, Model, Moderation, Path, Point, Rect, Side, name_for};

/// An indicator of one construct. Another one may have the same variable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct One {
    /// The construct it belongs to.
    pub construct: String,
    /// The variable's name.
    pub indicator: String,
}

/// Where a path starts and where it leads to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Ends {
    /// The construct it starts from.
    pub from: String,
    /// The construct it leads to.
    pub to: String,
}

/// Some parts of a model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Parts {
    /// Constructs by their names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constructs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub indicators: Vec<One>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<Ends>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moderations: Vec<Moderation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub covariances: Vec<Covariance>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub error_covariances: Vec<ErrorCovariance>,
    /// Notes by their numbers in the list of notes, from 1.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<usize>,
}

impl Parts {
    pub fn len(&self) -> usize {
        self.constructs.len() + self.indicators.len() + self.paths.len() + self.moderations.len() + self.covariances.len() + self.error_covariances.len() + self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Leaves out what isn't in the model any more.
    pub fn keep_known(&mut self, m: &Model) {
        self.constructs.retain(|c| m.construct(c).is_some());
        self.indicators.retain(|o| m.construct(&o.construct).is_some_and(|c| c.indicators.iter().any(|i| i.name == o.indicator)));
        self.paths.retain(|p| m.path(&p.from, &p.to).is_some());
        self.moderations.retain(|a| m.moderations.contains(a));
        self.covariances.retain(|a| m.covariances.iter().any(|b| b.is_of(&a.a, &a.b)));
        self.error_covariances.retain(|a| m.error_covariances.iter().any(|b| b.is_of(&a.a, &a.b)));
        self.notes.retain(|n| (1..=m.notes.len()).contains(n));
    }

    /// The first of them that isn't in the model, in words.
    pub fn unknown(&self, m: &Model) -> Option<String> {
        let mut known = self.clone();
        known.keep_known(m);
        fn first<'a, T: PartialEq>(all: &'a [T], known: &[T]) -> Option<&'a T> {
            all.iter().find(|a| !known.contains(a))
        }
        first(&self.constructs, &known.constructs)
            .map(|c| m.find(c).expect_err("it isn't known"))
            .or_else(|| first(&self.indicators, &known.indicators).map(|o| format!("{} has no indicator {}.", o.construct, o.indicator)))
            .or_else(|| first(&self.paths, &known.paths).map(|p| format!("There is no path from {} to {}.", p.from, p.to)))
            .or_else(|| first(&self.moderations, &known.moderations).map(|a| format!("There is no effect of {} on {}.", a.name(), a.to)))
            .or_else(|| first(&self.covariances, &known.covariances).map(|a| format!("There is no covariance of {} and {}.", a.a, a.b)))
            .or_else(|| first(&self.error_covariances, &known.error_covariances).map(|a| format!("The errors of {} and {} don't covary.", a.a, a.b)))
            .or_else(|| first(&self.notes, &known.notes).map(|n| format!("There is no note {n}.")))
    }

    /// What they are, for the name of a step that can be undone.
    pub fn in_words(&self) -> String {
        if self.len() == 1 {
            let one = self.constructs.first().cloned();
            let one = one.or_else(|| self.indicators.first().map(|o| format!("{} from {}", o.indicator, o.construct)));
            let one = one.or_else(|| self.paths.first().map(|p| format!("the path from {} to {}", p.from, p.to)));
            let one = one.or_else(|| self.moderations.first().map(|a| format!("the effect of {} on {}", a.name(), a.to)));
            let one = one.or_else(|| self.covariances.first().map(|a| format!("the covariance of {} and {}", a.a, a.b)));
            let one = one.or_else(|| self.error_covariances.first().map(|a| format!("the covariance of the errors of {} and {}", a.a, a.b)));
            return one.unwrap_or_else(|| "a note".into());
        }
        if self.len() == self.constructs.len() {
            return mimamsa_data::listed(&self.constructs);
        }
        format!("{} parts of the model", self.len())
    }
}

/// More constructs than this aren't multiplied with each other.
const FACTORS: usize = 4;

impl Model {
    /// The name that was asked for, if no other construct has it. Without
    /// one, another that fits the indicators.
    pub fn new_name(&self, asked: Option<&str>, indicators: &[String]) -> Result<String, String> {
        let taken = |name: &str| self.construct(name).is_some();
        if let Some(name) = asked.map(tidy).filter(|n| !n.is_empty()) {
            return if taken(&name) { Err(format!("There is already a construct called {name}. Choose another name.")) } else { Ok(name) };
        }
        let free = |name: String| if taken(&name) { (2..).map(|n| format!("{name} {n}")).find(|n| !taken(n)).unwrap_or_default() } else { name };
        Ok(match name_for(indicators) {
            Some(name) => free(name),
            None => (1..).map(|n| format!("Construct {n}")).find(|n| !taken(n)).unwrap_or_default(),
        })
    }

    /// Adds a construct and says what it is called.
    pub fn add_construct(&mut self, name: Option<&str>, indicators: &[String], at: Option<Point>) -> Result<String, String> {
        let name = self.new_name(name, indicators)?;
        let all = self.bounds();
        let mut new = Construct { name: name.clone(), ..Construct::default() };
        new.indicators = checked(&name, indicators)?;
        let whole = crate::Place::of(&new, self.kind == Kind::CbSem).whole();
        // Without a place it goes below everything else.
        new.at = match at {
            Some(at) => at.rounded(),
            None if all.is_empty() => Point::default(),
            None => Point::new(all.min.x - whole.min.x, all.max.y + 40.0 - whole.min.y).rounded(),
        };
        // At the right end, its indicators are better out of the way there.
        let ends = self.constructs.iter().fold(Rect::NOTHING, |r, c| r.with(c.at));
        if !ends.is_empty() && new.at.x > ends.max.x + 60.0 {
            new.side = Side::Right;
        }
        self.constructs.push(new);
        Ok(name)
    }

    pub fn rename(&mut self, name: &str, new: &str) -> Result<(), String> {
        let (at, new) = (self.find(name)?, tidy(new));
        if new.is_empty() {
            return Err(format!("Give {name} a name."));
        }
        if self.constructs.iter().enumerate().any(|(i, c)| i != at && c.name == new) {
            return Err(format!("There is already a construct called {new}. Choose another name."));
        }
        let paths = self.paths.iter_mut().flat_map(|p| [&mut p.from, &mut p.to]);
        let covariances = self.covariances.iter_mut().flat_map(|c| [&mut c.a, &mut c.b]);
        let moderations = self.moderations.iter_mut().flat_map(|m| [&mut m.from, &mut m.to].into_iter().chain(&mut m.moderators));
        let constraints = self.constraints.iter_mut().flat_map(|c| c.of.constructs_mut());
        paths.chain(covariances).chain(moderations).chain(constraints).filter(|n| **n == name).for_each(|n| n.clone_from(&new));
        self.constructs[at].name = new;
        Ok(())
    }

    /// Gives a construct these indicators, in this order, in place of those it has.
    pub fn set_indicators(&mut self, name: &str, indicators: &[String]) -> Result<(), String> {
        let at = self.find(name)?;
        let mut new = checked(name, indicators)?;
        let c = &mut self.constructs[at];
        for one in &mut new {
            one.at = c.indicators.iter().find(|old| old.name == one.name).and_then(|old| old.at);
        }
        c.indicators = new;
        self.prune();
        Ok(())
    }

    /// Adds indicators behind those the construct has.
    pub fn add_indicators(&mut self, name: &str, indicators: &[String]) -> Result<(), String> {
        let c = &self.constructs[self.find(name)?];
        let all: Vec<String> = c.indicators.iter().map(|i| i.name.clone()).chain(indicators.iter().cloned()).collect();
        self.set_indicators(name, &all)
    }

    /// Moves indicators to another construct.
    pub fn move_indicators(&mut self, some: &[One], to: &str) -> Result<(), String> {
        self.find(to)?;
        self.remove(&Parts { indicators: some.to_vec(), ..Parts::default() })?;
        self.add_indicators(to, &some.iter().map(|o| o.indicator.clone()).collect::<Vec<_>>())
    }

    pub fn connect(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.find(from)?;
        self.find(to)?;
        if from == to {
            return Err(format!("A path has to lead to another construct, and not from {from} to itself."));
        }
        if self.path(from, to).is_some() {
            return Err(format!("There is already a path from {from} to {to}."));
        }
        self.paths.push(Path { from: from.into(), to: to.into(), ..Path::default() });
        Ok(())
    }

    /// Corrects a path for causes that both constructs share and the model
    /// doesn't have, or leaves it as it is.
    pub fn set_copula(&mut self, from: &str, to: &str, on: bool) -> Result<(), String> {
        let path = self.paths.iter_mut().find(|p| p.from == from && p.to == to).ok_or_else(|| format!("There is no path from {from} to {to}."))?;
        if path.copula == on {
            return Err(format!("The path from {from} to {to} {} a Gaussian copula.", if on { "already has" } else { "doesn't have" }));
        }
        path.copula = on;
        Ok(())
    }

    /// Lets a path lead the other way.
    pub fn reverse(&mut self, from: &str, to: &str) -> Result<(), String> {
        let at = self.paths.iter().position(|p| p.from == from && p.to == to).ok_or_else(|| format!("There is no path from {from} to {to}."))?;
        if self.path(to, from).is_some() {
            return Err(format!("There is already a path from {to} to {from}."));
        }
        if self.moderations.iter().any(|m| m.from == from && m.to == to) {
            return Err(format!("The path from {from} to {to} has moderators. Delete them before you reverse it."));
        }
        let path = &mut self.paths[at];
        std::mem::swap(&mut path.from, &mut path.to);
        path.bends.reverse();
        // What is laid down about it goes along.
        for of in self.constraints.iter_mut().map(|c| &mut c.of) {
            if let crate::Param::Path { from: a, to: b } = of
                && a == from
                && b == to
            {
                std::mem::swap(a, b);
            }
        }
        Ok(())
    }

    /// Lets constructs change how strong a path is. Adds the paths and the
    /// products of fewer constructs that such an effect needs to be estimated
    /// rightly. With the construct that the path starts from, this gives its
    /// quadratic effect.
    pub fn moderate(&mut self, from: &str, to: &str, moderators: &[String]) -> Result<Moderation, String> {
        self.find(from)?;
        self.find(to)?;
        for name in moderators {
            self.find(name)?;
        }
        if self.path(from, to).is_none() {
            return Err(format!("There is no path from {from} to {to}. Add it first."));
        }
        let wanted = Moderation { from: from.into(), to: to.into(), moderators: moderators.to_vec() };
        if moderators.is_empty() {
            return Err(format!("Say which construct moderates the path from {from} to {to}."));
        }
        if self.moderations.iter().any(|m| m.is_same(&wanted)) {
            return Err(format!("The effect of {} on {to} is there already.", wanted.name()));
        }
        if wanted.is_square() {
            self.moderations.push(wanted.clone());
            return Ok(wanted);
        }
        let all: Vec<String> = wanted.factors().cloned().collect();
        if all.iter().any(|name| name == to) {
            return Err(format!("{to} can't moderate a path that leads to it."));
        }
        if all.iter().enumerate().any(|(i, name)| all[..i].contains(name)) {
            return Err("Each construct can only be in a product once.".into());
        }
        if all.len() > FACTORS {
            return Err(format!("No more than {FACTORS} constructs can be multiplied."));
        }
        for name in &all {
            if self.path(name, to).is_none() {
                self.connect(name, to)?;
            }
        }
        // First the products of two, then those of three, and so on.
        let mut sets: Vec<u32> = (0..1u32 << all.len()).filter(|set| set.count_ones() > 1).collect();
        sets.sort_by_key(|set| (set.count_ones(), set.trailing_zeros(), *set));
        for set in sets {
            let mut some = all.iter().enumerate().filter(|(i, _)| set & (1 << i) != 0).map(|(_, name)| name.clone());
            let one = Moderation { from: some.next().unwrap_or_default(), to: to.into(), moderators: some.collect() };
            if !self.moderations.iter().any(|m| m.is_same(&one)) {
                self.moderations.push(one);
            }
        }
        Ok(wanted)
    }

    pub fn covary(&mut self, a: &str, b: &str) -> Result<(), String> {
        self.find(a)?;
        self.find(b)?;
        if self.kind != Kind::CbSem {
            return Err("Only CB-SEM models have covariances. PLS-SEM models only have paths.".into());
        }
        if a == b {
            return Err("A covariance is between two different constructs.".into());
        }
        if self.covariances.iter().any(|c| c.is_of(a, b)) {
            return Err(format!("{a} and {b} already have a covariance."));
        }
        self.covariances.push(Covariance { a: a.into(), b: b.into() });
        Ok(())
    }

    /// Lets the errors of two indicators vary together.
    pub fn covary_errors(&mut self, a: &str, b: &str) -> Result<(), String> {
        if self.kind != Kind::CbSem {
            return Err("Only CB-SEM models have errors that covary.".into());
        }
        if let Some(name) = [a, b].into_iter().find(|v| self.uses(v) == 0) {
            return Err(format!("{name} isn't an indicator in this model."));
        }
        if a == b {
            return Err("A covariance is between the errors of two different indicators.".into());
        }
        if self.error_covariances.iter().any(|c| c.is_of(a, b)) {
            return Err(format!("The errors of {a} and {b} already covary."));
        }
        self.error_covariances.push(ErrorCovariance { a: a.into(), b: b.into() });
        Ok(())
    }

    /// Makes it a model for another method. Says what had to go for that.
    pub fn set_kind(&mut self, kind: Kind) -> Option<String> {
        self.kind = kind;
        if kind == Kind::CbSem {
            let n = self.paths.iter_mut().map(|p| std::mem::take(&mut p.copula)).filter(|had| *had).count();
            return (n > 0).then(|| format!("{} {} removed, as CB-SEM has none.", mimamsa_data::count(n, "Gaussian copula", "Gaussian copulas"), if n == 1 { "was" } else { "were" }));
        }
        let n = [self.covariances.len() + self.error_covariances.len(), self.constraints.len()];
        if n == [0, 0] {
            return None;
        }
        self.covariances.clear();
        self.error_covariances.clear();
        self.constraints.clear();
        let what = [(n[0], "covariance", "covariances"), (n[1], "constraint", "constraints")].into_iter().filter(|(n, ..)| *n > 0);
        let what = what.map(|(n, one, many)| mimamsa_data::count(n, one, many)).collect::<Vec<_>>().join(" and ");
        Some(format!("{what} {} removed, as PLS-SEM has none.", if n[0] + n[1] == 1 { "was" } else { "were" }))
    }

    /// Takes parts out of the model, and what hangs on them.
    pub fn remove(&mut self, parts: &Parts) -> Result<(), String> {
        if let Some(problem) = parts.unknown(self) {
            return Err(problem);
        }
        for one in &parts.indicators {
            let at = self.find(&one.construct)?;
            self.constructs[at].indicators.retain(|i| i.name != one.indicator);
        }
        self.constructs.retain(|c| !parts.constructs.contains(&c.name));
        self.paths.retain(|p| !parts.paths.iter().any(|e| e.from == p.from && e.to == p.to));
        self.moderations.retain(|m| !parts.moderations.contains(m));
        self.covariances.retain(|c| !parts.covariances.iter().any(|o| o.is_of(&c.a, &c.b)));
        for gone in &parts.covariances {
            self.release(&crate::Param::Covariance { a: gone.a.clone(), b: gone.b.clone() });
        }
        self.error_covariances.retain(|c| !parts.error_covariances.iter().any(|o| o.is_of(&c.a, &c.b)));
        let mut n = 0;
        self.notes.retain(|_| {
            n += 1;
            !parts.notes.contains(&n)
        });
        self.prune();
        Ok(())
    }

    /// Takes away what has lost something it needs.
    fn prune(&mut self) {
        let names: Vec<String> = self.constructs.iter().map(|c| c.name.clone()).collect();
        self.paths.retain(|p| names.contains(&p.from) && names.contains(&p.to));
        self.covariances.retain(|c| names.contains(&c.a) && names.contains(&c.b));
        loop {
            let before = self.moderations.clone();
            let paths = &self.paths;
            self.moderations.retain(|m| {
                let path = |from: &String| paths.iter().any(|p| p.from == *from && p.to == m.to);
                // A product of three needs all products of two of them.
                let parts = m.moderators.len() < 2
                    || (0..=m.moderators.len()).all(|out| {
                        let mut some = m.factors().enumerate().filter(|(i, _)| *i != out).map(|(_, name)| name.clone());
                        let fewer = Moderation { from: some.next().unwrap_or_default(), to: m.to.clone(), moderators: some.collect() };
                        before.iter().any(|o| o.is_same(&fewer))
                    });
                m.factors().all(path) && parts
            });
            if self.moderations.len() == before.len() {
                break;
            }
        }
        let used: Vec<String> = self.constructs.iter().flat_map(|c| c.indicators.iter().map(|i| i.name.clone())).collect();
        self.error_covariances.retain(|c| used.contains(&c.a) && used.contains(&c.b));
        let mut constraints = std::mem::take(&mut self.constraints);
        constraints.retain(|c| self.has(&c.of).is_ok());
        self.constraints = constraints;
    }

    /// A variable has another name now.
    pub fn rename_variable(&mut self, old: &str, new: &str) {
        for one in self.constructs.iter_mut().flat_map(|c| &mut c.indicators).filter(|i| i.name == old) {
            one.name = new.into();
        }
        let covariances = self.error_covariances.iter_mut().flat_map(|c| [&mut c.a, &mut c.b]);
        let constraints = self.constraints.iter_mut().flat_map(|c| c.of.variables_mut());
        covariances.chain(constraints).filter(|n| **n == old).for_each(|n| *n = new.into());
    }
}

fn checked(construct: &str, indicators: &[String]) -> Result<Vec<Indicator>, String> {
    for (i, name) in indicators.iter().enumerate() {
        if indicators[..i].contains(name) {
            return Err(format!("{construct} already has {name} as an indicator."));
        }
    }
    Ok(indicators.iter().map(|name| Indicator { name: name.clone(), at: None }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::survey;

    fn names(some: &[&str]) -> Vec<String> {
        some.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn constructs_get_a_name_and_a_place() {
        let mut m = Model::default();
        assert_eq!(m.add_construct(None, &names(&["SAT1", "SAT2"]), None).unwrap(), "SAT");
        assert_eq!(m.add_construct(None, &names(&["SAT3", "SAT4"]), None).unwrap(), "SAT 2");
        assert_eq!(m.add_construct(None, &names(&["age", "x"]), Some(Point::new(500.4, -20.6))).unwrap(), "Construct 1");
        assert_eq!(m.add_construct(None, &[], None).unwrap(), "Construct 2");
        assert_eq!((m.constructs[2].at, m.constructs[2].side), (Point::new(500.0, -21.0), Side::Right));
        assert!(m.add_construct(Some(" SAT "), &[], None).unwrap_err().contains("already a construct"));
        assert!(m.add_construct(Some("X"), &names(&["a", "a"]), None).unwrap_err().contains("already has a"));
        let boxes: Vec<Rect> = m.places().constructs.iter().map(|p| p.whole()).collect();
        assert!(!boxes[0].meets(boxes[1]) && !boxes[0].meets(boxes[3]) && !boxes[1].meets(boxes[3]), "none covers another: {boxes:?}");
    }

    #[test]
    fn a_new_name_counts_everywhere() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &names(&["SWITCH"])).unwrap();
        m.kind = Kind::CbSem;
        m.covary("PRICE", "SWITCH").unwrap();
        m.rename("SWITCH", " Switching  costs ").unwrap();
        assert!(m.path("Switching costs", "LOY").is_some());
        assert_eq!((m.moderations[0].name(), m.covariances[0].b.as_str()), ("SAT × Switching costs".into(), "Switching costs"));
        assert!(m.rename("SAT", "LOY").is_err() && m.rename("SAT", " ").is_err() && m.rename("SAT", "SAT").is_ok());
        m.rename_variable("SAT1", "happy");
        assert_eq!((m.uses("SAT1"), m.uses("happy")), (0, 1));
    }

    #[test]
    fn indicators_are_ordered_and_moved() {
        let mut m = survey();
        m.constructs[3].indicators[2].at = Some(Point::new(5.0, 90.0));
        m.set_indicators("SAT", &names(&["SAT3", "SAT1"])).unwrap();
        assert_eq!(m.construct("SAT").unwrap().indicators, [Indicator { name: "SAT3".into(), at: Some(Point::new(5.0, 90.0)) }, Indicator { name: "SAT1".into(), at: None }]);
        assert!(m.add_indicators("SAT", &names(&["SAT1"])).unwrap_err().contains("already has SAT1"));
        m.move_indicators(&[One { construct: "LOY".into(), indicator: "LOY4".into() }], "SAT").unwrap();
        assert_eq!((m.construct("LOY").unwrap().indicators.len(), m.construct("SAT").unwrap().indicators.len()), (3, 3));
    }

    #[test]
    fn paths_lead_from_one_construct_to_another() {
        let mut m = survey();
        assert!(m.connect("SAT", "SAT").is_err() && m.connect("SAT", "LOY").is_err() && m.connect("SAT", "MOOD").is_err());
        m.paths[4].bends = vec![Point::new(1.0, 0.0), Point::new(2.0, 0.0)];
        m.reverse("SAT", "LOY").unwrap();
        assert_eq!(m.path("LOY", "SAT").unwrap().bends[0].x, 2.0);
        m.moderate("QUAL", "SAT", &names(&["PRICE"])).unwrap();
        assert!(m.reverse("QUAL", "SAT").unwrap_err().contains("moderators"));
        assert!(m.covary("QUAL", "PRICE").unwrap_err().contains("CB-SEM"));
    }

    #[test]
    fn a_moderator_brings_what_it_needs() {
        let mut m = survey();
        m.remove(&Parts { paths: vec![Ends { from: "SWITCH".into(), to: "LOY".into() }], ..Parts::default() }).unwrap();
        let before = m.paths.len();
        m.moderate("SAT", "LOY", &names(&["SWITCH"])).unwrap();
        assert_eq!(m.paths.len(), before + 1, "its own path, too");
        assert!(m.moderate("SWITCH", "LOY", &names(&["SAT"])).unwrap_err().contains("already"), "it is the same product");
        m.moderate("SAT", "LOY", &names(&["SAT"])).unwrap();
        m.moderate("SAT", "LOY", &names(&["SWITCH", "PRICE"])).unwrap();
        let all: Vec<String> = m.moderations.iter().map(Moderation::name).collect();
        assert_eq!(all, ["SAT × SWITCH", "SAT²", "SAT × PRICE", "SWITCH × PRICE", "SAT × SWITCH × PRICE"]);
        for wrong in [&["LOY"][..], &["SWITCH", "SWITCH"], &["SAT", "SWITCH"], &[], &["MOOD"]] {
            assert!(m.moderate("SAT", "LOY", &names(wrong)).is_err(), "{wrong:?}");
        }
        assert!(m.moderate("PRICE", "TRUST", &names(&["SAT"])).unwrap_err().contains("There is no path"));

        // Without one of its parts, a product of three can't stay.
        let gone = m.moderations[3].clone();
        m.remove(&Parts { moderations: vec![gone], ..Parts::default() }).unwrap();
        assert_eq!(m.moderations.len(), 3);
        m.remove(&Parts { paths: vec![Ends { from: "SWITCH".into(), to: "LOY".into() }], ..Parts::default() }).unwrap();
        assert_eq!(m.moderations.iter().map(Moderation::name).collect::<Vec<_>>(), ["SAT²", "SAT × PRICE"]);
    }

    #[test]
    fn what_hangs_on_a_part_goes_with_it() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &names(&["SWITCH"])).unwrap();
        m.notes = vec![Default::default(); 3];
        m.notes[1].text = "stays".into();
        let parts = Parts { constructs: names(&["SAT"]), notes: vec![1, 3], ..Parts::default() };
        assert_eq!(parts.in_words(), "3 parts of the model");
        m.remove(&parts).unwrap();
        assert_eq!((m.constructs.len(), m.paths.len(), m.moderations.len(), m.notes.len(), m.notes[0].text.as_str()), (5, 3, 0, 1, "stays"));
        let before = m.clone();
        let unknown = Parts { constructs: names(&["QUAL", "SAT"]), ..Parts::default() };
        assert!(m.remove(&unknown).unwrap_err().contains("no construct called SAT"));
        assert_eq!(m, before, "an error changes nothing");
        let mut some = Parts { notes: vec![1, 2], ..unknown };
        some.keep_known(&m);
        assert_eq!((some.constructs, some.notes), (names(&["QUAL"]), vec![1]));
    }

    #[test]
    fn another_method_keeps_what_it_can() {
        let mut m = survey();
        assert_eq!(m.set_kind(Kind::CbSem), None);
        m.covary("QUAL", "PRICE").unwrap();
        m.covary("SWITCH", "PRICE").unwrap();
        assert!(m.covary("PRICE", "QUAL").is_err());
        assert_eq!(m.set_kind(Kind::PlsSem).unwrap(), "2 covariances were removed, as PLS-SEM has none.");
        assert_eq!((m.paths.len(), m.covariances.len()), (7, 0));
    }
}
