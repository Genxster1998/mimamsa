//! What keeps a model from being calculated.

use mimamsa_data::Scale;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{Kind, Measurement, Model, Moderation};

/// What is known about a model's data.
pub struct Known<'a> {
    /// The scale of a variable, if there is one of this name.
    pub scale: &'a dyn Fn(&str) -> Option<Scale>,
    /// It has rows of answers, and isn't a matrix.
    pub rows: bool,
}

/// Something that has to be put right first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Problem {
    /// The construct it is about, if it is about one.
    pub construct: Option<String>,
    /// What is wrong, and what to do about it.
    pub text: String,
}

/// What is wrong with an indicator, if anything.
pub fn trouble(name: &str, known: &Known) -> Option<String> {
    match (known.scale)(name) {
        None => Some(format!("{name} isn't in the data any more.")),
        Some(Scale::Text) => Some(format!("{name} holds text, which can't be calculated with.")),
        Some(Scale::Categorical) => Some(format!("{name} is categorical. Make dummy variables from it, and use those.")),
        Some(_) => None,
    }
}

impl Model {
    /// Everything that is in the way of calculating it. Nothing is known
    /// about the data if none is chosen.
    pub fn problems(&self, data: Option<&Known>) -> Vec<Problem> {
        let mut all = Vec::new();
        let general = |text: &str| Problem { construct: None, text: text.into() };
        if self.constructs.is_empty() {
            all.push(general("The model is empty. Add constructs with their indicators."));
        }
        let Some(data) = data else {
            all.push(general("The model has no data. Choose the data it is for."));
            return all;
        };
        let pls = self.kind == Kind::PlsSem;
        for c in &self.constructs {
            let mut about = |text: String| all.push(Problem { construct: Some(c.name.clone()), text });
            let leads = self.paths.iter().filter(|p| p.from == c.name).count();
            if c.indicators.is_empty() && pls {
                about(format!("{} has no indicators. Drag variables onto it.", c.name));
            } else if c.indicators.is_empty() && leads < 2 {
                about(format!("{} has no indicators. Drag variables onto it, or let paths lead from it to other constructs, which then measure it.", c.name));
            }
            if !pls && c.measurement == Measurement::Formative && !c.indicators.is_empty() {
                if leads == 0 {
                    about(format!("{} is formative, and no path leads on from it. CB-SEM can't estimate it then. Make it reflective, or connect it.", c.name));
                }
                if let Some(other) = self.covariances.iter().find(|v| v.a == c.name || v.b == c.name).map(|v| if v.a == c.name { &v.b } else { &v.a }) {
                    about(format!("{} is formative, so its indicators covary with other constructs, but not it itself. Delete its covariance with {other}.", c.name));
                }
            }
            for text in c.indicators.iter().filter_map(|i| trouble(&i.name, data)) {
                about(text);
            }
            if pls && !self.paths.iter().any(|p| p.from == c.name || p.to == c.name) {
                about(format!("{} isn't connected to any other construct.", c.name));
            }
        }
        if pls && let Some(circle) = self.circle() {
            all.push(general(&format!("Paths can't lead back to where they started: {}.", circle.join(" → "))));
        }
        if !pls {
            all.extend(self.moderations.iter().filter_map(|m| self.cannot_multiply(m)).map(|text| general(&text)));
        }
        if !data.rows && !self.moderations.is_empty() {
            all.push(general("Moderators and quadratic effects need rows of answers. This data is a matrix."));
        }
        if pls && !data.rows && self.paths.iter().any(|p| p.copula) {
            all.push(general("Gaussian copulas need rows of answers. This data is a matrix."));
        }
        all
    }

    /// Why CB-SEM can't measure the product of a moderation, if it can't.
    fn cannot_multiply(&self, m: &Moderation) -> Option<String> {
        if m.factors().count() > 2 {
            return Some(format!("{} has more than two constructs. CB-SEM can only multiply two. Delete it, or make a copy of the model for PLS-SEM.", m.name()));
        }
        m.factors().filter_map(|name| self.construct(name)).find_map(|c| match c.measurement {
            // Its own lack of indicators is a problem that is listed already, unless others measure it.
            _ if c.indicators.is_empty() => {
                let second = self.paths.iter().filter(|p| p.from == c.name).count() > 1;
                second.then(|| format!("{} has no indicators of its own, so {} can't be measured in CB-SEM. Delete that effect, or make a copy of the model for PLS-SEM.", c.name, m.name()))
            }
            Measurement::Formative => Some(format!("{} is formative, so {} can't be measured in CB-SEM. Make it reflective, or delete that effect.", c.name, m.name())),
            Measurement::Reflective => None,
        })
    }

    /// Constructs whose paths lead round in a circle, the first one again at the end.
    pub fn circle(&self) -> Option<Vec<String>> {
        fn go<'a>(m: &'a Model, at: &'a str, way: &mut Vec<&'a str>, done: &mut Vec<&'a str>) -> bool {
            if way.contains(&at) {
                way.push(at);
                return true;
            }
            if done.contains(&at) {
                return false;
            }
            way.push(at);
            if m.paths.iter().filter(|p| p.from == at).any(|p| go(m, &p.to, way, done)) {
                return true;
            }
            way.pop();
            done.push(at);
            false
        }
        let mut done = Vec::new();
        for c in &self.constructs {
            let mut way = Vec::new();
            if go(self, &c.name, &mut way, &mut done) {
                let last = way[way.len() - 1];
                let from = way.iter().position(|w| *w == last).unwrap_or(0);
                return Some(way[from..].iter().map(|w| w.to_string()).collect());
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::survey;

    fn texts(m: &Model, rows: bool) -> Vec<String> {
        let scale = |name: &str| match name {
            "region" => Some(Scale::Categorical),
            "comment" => Some(Scale::Text),
            "customer" => Some(Scale::Binary),
            name if name.ends_with(|c: char| c.is_ascii_digit()) => Some(Scale::Metric),
            _ => None,
        };
        m.problems(Some(&Known { scale: &scale, rows })).into_iter().map(|p| p.text).collect()
    }

    #[test]
    fn a_whole_model_has_no_problems() {
        let mut m = survey();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        assert_eq!(texts(&m, true), Vec::<String>::new());
        assert!(texts(&m, false)[0].contains("matrix"));
        assert!(m.problems(None)[0].text.contains("no data"));
        assert_eq!(Model::default().problems(None).len(), 2);
    }

    #[test]
    fn problems_say_what_to_do() {
        let mut m = survey();
        m.set_indicators("SAT", &["mood".into(), "region".into(), "comment".into(), "customer".into()]).unwrap();
        m.add_construct(Some("AGE"), &[], None).unwrap();
        m.connect("LOY", "TRUST").unwrap();
        let all = texts(&m, true);
        assert_eq!(all.len(), 6, "{all:?}");
        assert!(all[0].contains("mood isn't in the data") && all[1].contains("dummy") && all[2].contains("text"));
        assert!(all[3].contains("AGE has no indicators") && all[4].contains("AGE isn't connected"));
        assert_eq!(all[5], "Paths can't lead back to where they started: TRUST → SAT → LOY → TRUST.");
        // Covariance-based models can have circles and single constructs.
        m.set_kind(Kind::CbSem);
        assert_eq!(texts(&m, true).len(), 4);
    }

    #[test]
    fn covariance_based_models_have_problems_of_their_own() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        assert_eq!(texts(&m, true), Vec::<String>::new());
        m.add_construct(Some("GOOD"), &[], None).unwrap();
        assert!(texts(&m, true)[0].contains("which then measure it"));
        for to in ["QUAL", "PRICE", "SWITCH"] {
            m.connect("GOOD", to).unwrap();
        }
        assert_eq!(texts(&m, true), Vec::<String>::new(), "others can measure a construct");
        for name in ["PRICE", "LOY"] {
            let at = m.find(name).unwrap();
            m.constructs[at].measurement = Measurement::Formative;
        }
        m.covary("PRICE", "LOY").unwrap();
        m.moderate("SAT", "LOY", &["SWITCH".into()]).unwrap();
        let all = texts(&m, true);
        assert!(all.len() == 3 && all[0].contains("Delete its covariance with LOY") && all[1].contains("no path leads on"), "{all:?}");
        // Two reflective constructs can be multiplied, and nothing else.
        m.moderate("SAT", "LOY", &["PRICE".into()]).unwrap();
        m.moderate("SAT", "LOY", &["GOOD".into()]).unwrap();
        m.moderate("SAT", "LOY", &["SWITCH".into(), "TRUST".into()]).unwrap();
        let all = texts(&m, true)[3..].join("\n");
        for part in ["PRICE is formative, so SAT × PRICE", "GOOD has no indicators of its own", "SAT × SWITCH × TRUST has more than two"] {
            assert!(all.contains(part), "{part}: {all}");
        }
    }
}
