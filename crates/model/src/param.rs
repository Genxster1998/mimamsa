//! The numbers that CB-SEM estimates, and what can be laid down about them
//! beforehand.

use mimamsa_data::tidy;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Measurement, Model, Numbers};

/// The errors of two indicators that vary together for reasons the model
/// doesn't say, such as nearly the same wording.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ErrorCovariance {
    /// The variable of one indicator.
    pub a: String,
    /// The variable of the other one.
    pub b: String,
}

impl ErrorCovariance {
    pub fn is_of(&self, a: &str, b: &str) -> bool {
        self.a == a && self.b == b || self.a == b && self.b == a
    }
}

/// One of the numbers of a CB-SEM model.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Param {
    /// Between a construct and one of its indicators. For a formative construct, the indicator's weight.
    Loading {
        construct: String,
        /// The variable's name.
        indicator: String,
    },
    /// The effect of one construct on another.
    Path { from: String, to: String },
    /// How two constructs vary together, or what paths leave unexplained of them.
    Covariance { a: String, b: String },
    /// How the errors of two indicators vary together, or two formative indicators themselves.
    ErrorCovariance { a: String, b: String },
    /// The variance of a construct, or what paths leave unexplained of it.
    Variance { construct: String },
    /// The variance of an indicator's error, or of a formative indicator itself.
    ErrorVariance { indicator: String },
    /// The mean of a construct, or its intercept if paths lead to it. Only with a mean structure.
    Mean { construct: String },
    /// The intercept of an indicator, or the mean of a formative one. Only with a mean structure.
    Intercept { indicator: String },
}

impl Param {
    /// The same whichever of two names comes first, where that doesn't matter.
    pub fn sorted(&self) -> Self {
        match self.clone() {
            Self::Covariance { a, b } if a > b => Self::Covariance { a: b, b: a },
            Self::ErrorCovariance { a, b } if a > b => Self::ErrorCovariance { a: b, b: a },
            other => other,
        }
    }

    pub fn is(&self, other: &Self) -> bool {
        self.sorted() == other.sorted()
    }

    /// What it is called, such as "QUAL → SAT". Formative indicators point to
    /// their construct.
    pub fn text(&self, formative: bool) -> String {
        match self {
            Self::Loading { construct, indicator } if formative => format!("{indicator} → {construct}"),
            Self::Loading { construct, indicator } => format!("{indicator} ← {construct}"),
            Self::Path { from, to } => format!("{from} → {to}"),
            Self::Covariance { a, b } | Self::ErrorCovariance { a, b } => format!("{a} ↔ {b}"),
            Self::Variance { construct } => format!("Variance of {construct}"),
            Self::ErrorVariance { indicator } => format!("Error variance of {indicator}"),
            Self::Mean { construct } => format!("Mean of {construct}"),
            Self::Intercept { indicator } => format!("Intercept of {indicator}"),
        }
    }

    pub(crate) fn constructs_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Loading { construct, .. } | Self::Variance { construct } | Self::Mean { construct } => vec![construct],
            Self::Path { from: a, to: b } | Self::Covariance { a, b } => vec![a, b],
            Self::ErrorCovariance { .. } | Self::ErrorVariance { .. } | Self::Intercept { .. } => Vec::new(),
        }
    }

    pub(crate) fn variables_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Loading { indicator, .. } | Self::ErrorVariance { indicator } | Self::Intercept { indicator } => vec![indicator],
            Self::ErrorCovariance { a, b } => vec![a, b],
            Self::Path { .. } | Self::Covariance { .. } | Self::Variance { .. } | Self::Mean { .. } => Vec::new(),
        }
    }
}

/// What is laid down about a number before it is estimated. With nothing but
/// what it is of, it is estimated freely, even if it usually has a fixed value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Constraint {
    /// The number it is about.
    pub of: Param,
    /// Has this value, and isn't estimated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<f64>,
    /// All numbers with the same label are estimated as equal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Where the estimation begins. Only needed if it finds no solution by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
}

impl Constraint {
    /// What stands on the model, such as "1" or "a".
    fn text(&self) -> String {
        match (self.fixed, &self.label) {
            (Some(value), _) => mimamsa_data::short(value),
            (None, Some(label)) => label.clone(),
            (None, None) => String::new(),
        }
    }
}

impl Model {
    pub fn constraint(&self, of: &Param) -> Option<&Constraint> {
        self.constraints.iter().find(|c| c.of.is(of))
    }

    /// Whether the model has this number, or else why not.
    pub fn has(&self, of: &Param) -> Result<(), String> {
        let used = |variable: &String| if self.uses(variable) > 0 { Ok(()) } else { Err(format!("{variable} isn't an indicator in this model.")) };
        match of {
            Param::Loading { construct, indicator } => {
                let c = &self.constructs[self.find(construct)?];
                if c.indicators.iter().any(|i| i.name == *indicator) { Ok(()) } else { Err(format!("{construct} has no indicator {indicator}.")) }
            }
            Param::Path { from, to } => self.path(from, to).map(|_| ()).ok_or_else(|| format!("There is no path from {from} to {to}.")),
            Param::Covariance { a, b } => {
                self.find(a)?;
                self.find(b)?;
                if a == b { Err("A covariance is between two different constructs.".into()) } else { Ok(()) }
            }
            Param::ErrorCovariance { a, b } => {
                used(a)?;
                used(b)?;
                let formative = |v: &String| self.constructs.iter().any(|c| c.measurement == Measurement::Formative && c.indicators.iter().any(|i| i.name == *v));
                if self.error_covariances.iter().any(|e| e.is_of(a, b)) || a != b && formative(a) && formative(b) {
                    Ok(())
                } else {
                    Err(format!("The errors of {a} and {b} don't covary in this model. Add that first."))
                }
            }
            Param::Variance { construct } | Param::Mean { construct } => self.find(construct).map(|_| ()),
            Param::ErrorVariance { indicator } | Param::Intercept { indicator } => used(indicator),
        }
    }

    /// Lays something down about a number, in place of what was laid down before.
    pub fn constrain(&mut self, mut new: Constraint) -> Result<(), String> {
        if self.kind != crate::Kind::CbSem {
            return Err("Only CB-SEM models have constraints.".into());
        }
        self.has(&new.of)?;
        new.label = new.label.map(|l| tidy(&l)).filter(|l| !l.is_empty());
        let name = self.name_of(&new.of);
        if new.fixed.is_some() && new.label.is_some() {
            return Err(format!("{name} can be fixed or have a label, but not both."));
        }
        if new.fixed.iter().chain(&new.start).any(|v| !v.is_finite()) {
            return Err(format!("{name} needs a number."));
        }
        if new.label.as_ref().is_some_and(|l| l.parse::<f64>().is_ok()) {
            return Err("A label can't be a number. To give it that value, fix it.".into());
        }
        if matches!(new.of, Param::Variance { .. } | Param::ErrorVariance { .. }) && new.fixed.is_some_and(|v| v < 0.0) {
            return Err(format!("{name} can't be below zero."));
        }
        match self.constraints.iter_mut().find(|c| c.of.is(&new.of)) {
            Some(old) => *old = new,
            None => self.constraints.push(new),
        }
        Ok(())
    }

    /// Takes back what was laid down. False if there was nothing.
    pub fn release(&mut self, of: &Param) -> bool {
        let before = self.constraints.len();
        self.constraints.retain(|c| !c.of.is(of));
        self.constraints.len() < before
    }

    /// What a number is called, such as "QUAL → SAT".
    pub fn name_of(&self, of: &Param) -> String {
        of.text(matches!(of, Param::Loading { construct, .. } if self.construct(construct).is_some_and(|c| c.measurement == Measurement::Formative)))
    }

    /// What is laid down, to write it on the model.
    pub fn laid_down(&self) -> Numbers {
        if self.constraints.is_empty() {
            return Numbers::default();
        }
        let text = |of: Param| self.constraint(&of).map(Constraint::text).unwrap_or_default();
        let named = |sign: &str, text: String| if text.is_empty() { None } else { Some(format!("{sign} {text}")) };
        let of_construct = |name: &String, rest: bool| {
            let variance = text(Param::Variance { construct: name.clone() });
            let mean = text(Param::Mean { construct: name.clone() });
            // What stands beside its error isn't repeated inside it.
            [named("σ²", variance).filter(|_| !rest), named("μ", mean)].into_iter().flatten().collect::<Vec<_>>().join(", ")
        };
        Numbers {
            constructs: self.constructs.iter().map(|c| of_construct(&c.name, self.is_explained(&c.name))).collect(),
            paths: self.paths.iter().map(|p| text(Param::Path { from: p.from.clone(), to: p.to.clone() })).collect(),
            moderations: Vec::new(),
            arms: self.constructs.iter().map(|c| c.indicators.iter().map(|i| text(Param::Loading { construct: c.name.clone(), indicator: i.name.clone() })).collect()).collect(),
            covariances: self.covariances.iter().map(|c| text(Param::Covariance { a: c.a.clone(), b: c.b.clone() })).collect(),
            error_covariances: self.error_covariances.iter().map(|c| text(Param::ErrorCovariance { a: c.a.clone(), b: c.b.clone() })).collect(),
            errors: self.constructs.iter().map(|c| c.indicators.iter().map(|i| text(Param::ErrorVariance { indicator: i.name.clone() })).collect()).collect(),
            rests: self.constructs.iter().map(|c| text(Param::Variance { construct: c.name.clone() })).collect(),
            spread: false,
        }
    }

    /// Whether paths lead to this construct.
    pub fn is_explained(&self, name: &str) -> bool {
        self.paths.iter().any(|p| p.to == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, tests::survey};

    fn fixed(of: Param, value: f64) -> Constraint {
        Constraint { of, fixed: Some(value), label: None, start: None }
    }

    #[test]
    fn constraints_follow_their_model() {
        let mut m = survey();
        let path = Param::Path { from: "QUAL".into(), to: "SAT".into() };
        assert!(m.constrain(fixed(path.clone(), 0.5)).unwrap_err().contains("Only CB-SEM"));
        m.set_kind(Kind::CbSem);
        m.constrain(fixed(path.clone(), 0.5)).unwrap();
        m.constrain(fixed(path.clone(), 0.25)).unwrap();
        let loading = Param::Loading { construct: "SAT".into(), indicator: "SAT2".into() };
        m.constrain(Constraint { of: loading.clone(), fixed: None, label: Some(" a ".into()), start: Some(1.0) }).unwrap();
        m.covary("QUAL", "PRICE").unwrap();
        m.constrain(fixed(Param::Covariance { a: "PRICE".into(), b: "QUAL".into() }, 0.0)).unwrap();
        m.covary_errors("SAT1", "LOY1").unwrap();
        m.constrain(fixed(Param::ErrorCovariance { a: "LOY1".into(), b: "SAT1".into() }, 0.1)).unwrap();
        assert_eq!(m.constraints.len(), 4, "the second one took the place of the first");
        let words = m.laid_down();
        assert_eq!((words.paths[1].as_str(), words.arms[3][1].as_str(), words.covariances[0].as_str(), words.error_covariances[0].as_str()), ("0.25", "a", "0", "0.1"));

        m.rename("SAT", "Happiness").unwrap();
        m.rename_variable("SAT2", "happy2");
        assert!(m.constraint(&Param::Loading { construct: "Happiness".into(), indicator: "happy2".into() }).is_some());
        m.reverse("QUAL", "Happiness").unwrap();
        assert_eq!(m.constraint(&Param::Path { from: "Happiness".into(), to: "QUAL".into() }).unwrap().fixed, Some(0.25));
        m.remove(&crate::Parts { constructs: vec!["Happiness".into()], ..crate::Parts::default() }).unwrap();
        assert_eq!((m.constraints.len(), m.error_covariances.len()), (1, 0), "what they were about is gone");
        assert!(m.release(&Param::Covariance { a: "QUAL".into(), b: "PRICE".into() }) && m.constraints.is_empty());
        assert!(!m.release(&path));
    }

    #[test]
    fn constraints_have_to_make_sense() {
        let mut m = survey();
        m.set_kind(Kind::CbSem);
        let wrong = |m: &mut Model, c: Constraint| m.constrain(c).unwrap_err();
        assert!(wrong(&mut m, fixed(Param::Path { from: "SAT".into(), to: "QUAL".into() }, 1.0)).contains("no path from SAT to QUAL"));
        assert!(wrong(&mut m, fixed(Param::ErrorVariance { indicator: "SAT1".into() }, -1.0)).contains("below zero"));
        assert!(wrong(&mut m, fixed(Param::ErrorCovariance { a: "SAT1".into(), b: "SAT2".into() }, 1.0)).contains("Add that first"));
        assert!(wrong(&mut m, Constraint { of: Param::Variance { construct: "SAT".into() }, fixed: None, label: Some("1".into()), start: None }).contains("can't be a number"));
        assert!(wrong(&mut m, Constraint { of: Param::Variance { construct: "SAT".into() }, fixed: Some(1.0), label: Some("a".into()), start: None }).contains("not both"));
        assert!(m.constraints.is_empty());
    }

    #[test]
    fn numbers_read_like_sentences() {
        let text = serde_json::to_string(&fixed(Param::Loading { construct: "SAT".into(), indicator: "SAT1".into() }, 1.0)).unwrap();
        assert_eq!(text, r#"{"of":{"kind":"loading","construct":"SAT","indicator":"SAT1"},"fixed":1.0}"#);
        let mut m = survey();
        m.constructs[1].measurement = Measurement::Formative;
        let name = |c: &str, i: &str| m.name_of(&Param::Loading { construct: c.into(), indicator: i.into() });
        assert_eq!((name("SAT", "SAT1"), name("PRICE", "PRICE1")), ("SAT1 ← SAT".into(), "PRICE1 → PRICE".into()));
    }
}
