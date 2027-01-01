//! Constructs of higher order: more general ones that are measured by other
//! constructs, their parts. As long as they share the indicators of these, a
//! model shows both. In the second of two stages, the scores of the parts are
//! the indicators.

use crate::{Construct, Ends, Measurement, Model, Parts, Point};

impl Model {
    /// The constructs that are parts of this one: paths connect them, and
    /// together they have the very indicators that it has.
    pub fn lower_of(&self, name: &str) -> Vec<String> {
        let Some(whole) = self.construct(name) else { return Vec::new() };
        let has = |c: &Construct, variable: &str| c.indicators.iter().any(|i| i.name == variable);
        let connected = |c: &&Construct| self.path(name, &c.name).is_some() || self.path(&c.name, name).is_some();
        let parts = self.constructs.iter().filter(connected).filter(|c| !c.indicators.is_empty() && c.indicators.len() < whole.indicators.len() && c.indicators.iter().all(|i| has(whole, &i.name)));
        let parts: Vec<&Construct> = parts.collect();
        let complete = parts.len() > 1 && whole.indicators.iter().all(|i| parts.iter().any(|c| has(c, &i.name)));
        if complete { parts.into_iter().map(|c| c.name.clone()).collect() } else { Vec::new() }
    }

    /// Those that have parts, with these.
    pub fn higher(&self) -> Vec<(String, Vec<String>)> {
        self.constructs.iter().map(|c| (c.name.clone(), self.lower_of(&c.name))).filter(|(_, lower)| !lower.is_empty()).collect()
    }

    /// Adds a construct that stands for others, and says what it is called. It
    /// repeats their indicators. Paths lead from it to them if it is
    /// reflective, and from them to it if they form it.
    pub fn add_higher(&mut self, name: Option<&str>, lower: &[String], measurement: Measurement, at: Option<Point>) -> Result<String, String> {
        let mut indicators: Vec<String> = Vec::new();
        for (i, part) in lower.iter().enumerate() {
            let c = &self.constructs[self.find(part)?];
            if lower[..i].contains(part) {
                return Err(format!("{part} is named twice."));
            }
            if c.indicators.is_empty() {
                return Err(format!("{part} has no indicators yet. Add them first."));
            }
            let new: Vec<String> = c.indicators.iter().map(|i| i.name.clone()).filter(|name| !indicators.contains(name)).collect();
            indicators.extend(new);
        }
        if lower.len() < 2 {
            return Err("A higher-order construct needs two or more constructs as its parts.".into());
        }
        let name = match name {
            Some(name) => name.into(),
            None => (1..).map(|n| format!("Higher order {n}")).find(|n| self.construct(n).is_none()).unwrap_or_default(),
        };
        let name = self.add_construct(Some(&name), &indicators, at)?;
        if let Some(c) = self.constructs.last_mut() {
            c.measurement = measurement;
        }
        for part in lower {
            if measurement == Measurement::Formative { self.connect(part, &name)? } else { self.connect(&name, part)? }
        }
        Ok(name)
    }

    /// The model of the first of two stages (disjoint approach): without the
    /// constructs of higher order, whose parts take over their paths.
    pub fn first_stage(&self) -> Result<Self, String> {
        let higher = self.in_two_orders()?;
        let mut m = self.clone();
        for (whole, lower) in &higher {
            let around: Vec<(String, String)> = m.paths.iter().map(|p| (p.from.clone(), p.to.clone())).filter(|(from, to)| from == whole || to == whole).collect();
            for (from, to) in around.iter().filter(|(from, to)| !lower.contains(from) && !lower.contains(to)) {
                for part in lower {
                    let (from, to) = if from == whole { (part, to) } else { (from, part) };
                    if from != to && m.path(from, to).is_none() {
                        m.connect(from, to)?;
                    }
                }
            }
            m.remove(&Parts { constructs: vec![whole.clone()], ..Parts::default() })?;
        }
        Ok(m)
    }

    /// The model of the second stage, where the scores of the parts are the
    /// indicators of each construct of higher order. `score` names the variable
    /// that has a construct's score. In the embedded approach, all others are
    /// measured by their scores as well.
    pub fn second_stage(&self, score: &dyn Fn(&str) -> String, embedded: bool) -> Result<Self, String> {
        let higher = self.in_two_orders()?;
        let mut m = self.clone();
        let parts: Vec<String> = higher.iter().flat_map(|(_, lower)| lower.clone()).collect();
        for (whole, lower) in &higher {
            m.set_indicators(whole, &lower.iter().map(|l| score(l)).collect::<Vec<_>>())?;
        }
        if embedded {
            let others: Vec<String> = m.constructs.iter().map(|c| c.name.clone()).filter(|c| !parts.contains(c) && !higher.iter().any(|(whole, _)| whole == c)).collect();
            for name in others {
                m.set_indicators(&name, &[score(&name)])?;
            }
        }
        m.remove(&Parts { constructs: parts, ..Parts::default() })?;
        Ok(m)
    }

    /// Paths between parts of higher-order constructs and others. They are
    /// lost in the second stage, where there are no parts any more.
    pub fn paths_of_parts(&self) -> Vec<Ends> {
        let higher = self.higher();
        let lower = |name: &str| higher.iter().any(|(_, lower)| lower.iter().any(|l| l == name));
        let own = |a: &str, b: &str| higher.iter().any(|(whole, lower)| (whole == a && lower.iter().any(|l| l == b)) || (whole == b && lower.iter().any(|l| l == a)));
        self.paths.iter().filter(|p| (lower(&p.from) || lower(&p.to)) && !own(&p.from, &p.to)).map(|p| Ends { from: p.from.clone(), to: p.to.clone() }).collect()
    }

    fn in_two_orders(&self) -> Result<Vec<(String, Vec<String>)>, String> {
        let higher = self.higher();
        if higher.is_empty() {
            return Err("This model has no higher-order construct. Make one from the constructs that are its parts first.".into());
        }
        if let Some((whole, _)) = higher.iter().find(|(_, lower)| lower.iter().any(|l| higher.iter().any(|(other, _)| other == l))) {
            return Err(format!("{whole} has parts that are of higher order themselves. Two stages only work for one level of them."));
        }
        Ok(higher)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn texts(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).into()).collect()
    }

    fn model(measurement: Measurement) -> Model {
        let mut m = Model::new(Kind::PlsSem);
        for (name, n) in [("QUAL", 2), ("PRICE", 2), ("SAT", 2), ("LOY", 1)] {
            m.add_construct(Some(name), &(1..=n).map(|i| format!("{name}{i}")).collect::<Vec<_>>(), None).unwrap();
        }
        m.connect("SAT", "LOY").unwrap();
        m.add_higher(Some("VALUE"), &texts(&["QUAL", "PRICE"]), measurement, None).unwrap();
        m.connect("VALUE", "SAT").unwrap();
        m
    }

    fn arrows(m: &Model) -> Vec<String> {
        let mut all: Vec<String> = m.paths.iter().map(|p| format!("{}>{}", p.from, p.to)).collect();
        all.sort();
        all
    }

    #[test]
    fn a_higher_order_construct_repeats_indicators() {
        let m = model(Measurement::Reflective);
        assert_eq!(m.construct("VALUE").unwrap().indicators.len(), 4);
        assert_eq!(arrows(&m), ["SAT>LOY", "VALUE>PRICE", "VALUE>QUAL", "VALUE>SAT"]);
        assert_eq!(m.higher(), [("VALUE".to_string(), texts(&["QUAL", "PRICE"]))]);
        assert_eq!(arrows(&model(Measurement::Formative)), ["PRICE>VALUE", "QUAL>VALUE", "SAT>LOY", "VALUE>SAT"]);
        let mut m = m;
        assert!(m.add_higher(None, &texts(&["SAT"]), Measurement::Reflective, None).unwrap_err().contains("two or more"));
        assert!(m.add_higher(None, &texts(&["SAT", "SAT"]), Measurement::Reflective, None).unwrap_err().contains("twice"));
        assert_eq!(m.add_higher(None, &texts(&["SAT", "LOY"]), Measurement::Reflective, None).unwrap(), "Higher order 1");
        // Without one of its parts it is a construct like any other.
        m.remove(&Parts { constructs: texts(&["QUAL"]), ..Parts::default() }).unwrap();
        assert!(m.lower_of("VALUE").is_empty());
    }

    #[test]
    fn two_stages_take_over_the_paths() {
        let mut m = model(Measurement::Formative);
        m.connect("QUAL", "LOY").unwrap();
        assert_eq!(arrows(&m.first_stage().unwrap()), ["PRICE>SAT", "QUAL>LOY", "QUAL>SAT", "SAT>LOY"]);
        let score = |name: &str| format!("{name} score");
        let second = m.second_stage(&score, false).unwrap();
        assert_eq!(arrows(&second), ["SAT>LOY", "VALUE>SAT"]);
        let of = |m: &Model, name: &str| m.construct(name).unwrap().indicators.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        assert_eq!((of(&second, "VALUE"), of(&second, "SAT")), (texts(&["QUAL score", "PRICE score"]), texts(&["SAT1", "SAT2"])));
        assert_eq!(second.construct("VALUE").unwrap().measurement, Measurement::Formative);
        assert_eq!(of(&m.second_stage(&score, true).unwrap(), "SAT"), ["SAT score"]);
        assert_eq!(m.paths_of_parts(), [Ends { from: "QUAL".into(), to: "LOY".into() }]);
        assert!(second.first_stage().unwrap_err().contains("no higher-order"));
    }
}
