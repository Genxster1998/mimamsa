//! Where a moderator is held to see how strong a path is there.

use crate::sample::Sample;

#[derive(Clone, Debug, PartialEq)]
pub enum Hold {
    /// So many standard deviations above its mean.
    Deviations(f64),
    /// At one of the two answers that its only indicator has, and what that
    /// answer means if it is known.
    Answer(f64, Option<String>),
}

/// Where a moderator is held if it has more than two answers.
pub const USUAL: [Hold; 3] = [Hold::Deviations(-1.0), Hold::Deviations(0.0), Hold::Deviations(1.0)];

impl Hold {
    /// Such as "−1 SD", "the mean" or "1 (returning)".
    pub fn name(&self) -> String {
        match self {
            Self::Deviations(by) if *by == 0.0 => "the mean".into(),
            Self::Deviations(by) => format!("{}{} SD", if *by < 0.0 { "−" } else { "+" }, mimamsa_data::short(by.abs())),
            Self::Answer(answer, None) => mimamsa_data::short(*answer),
            Self::Answer(answer, Some(label)) => format!("{} ({label})", mimamsa_data::short(*answer)),
        }
    }

    /// Where to hold a construct with these indicators. One with a single
    /// indicator that only has two answers in all samples, such as yes and no,
    /// is held at these: nobody is at its mean.
    pub(crate) fn of(items: &[usize], samples: &[&Sample]) -> Vec<Self> {
        let two = |v: usize| {
            let mut all = samples.iter().map(|s| s.two_answers(v));
            let first = all.next()??;
            all.all(|other| other == Some(first)).then_some(first)
        };
        match items {
            [v] => two(*v).map_or(USUAL.to_vec(), |both| both.map(|answer| Self::Answer(answer, samples[0].label(*v, answer))).to_vec()),
            _ => USUAL.to_vec(),
        }
    }
}
