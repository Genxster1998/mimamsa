//! How far a long job has come, and whether it should stop.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Shared between a job and whoever waits for it.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    /// If the same is done several times: how often, and how often it was.
    rounds: AtomicU64,
    over: AtomicU64,
    stopped: AtomicBool,
}

impl Progress {
    /// Starts a stretch of work of this size, in whatever unit suits it.
    pub fn begin(&self, total: u64) {
        self.done.store(0, Relaxed);
        self.total.store(total, Relaxed);
    }

    pub fn add(&self, done: u64) {
        self.done.fetch_add(done, Relaxed);
    }

    /// What begins from now on is one of so many rounds.
    pub fn rounds(&self, rounds: u64) {
        self.over.store(0, Relaxed);
        self.rounds.store(rounds, Relaxed);
    }

    /// Another round is over.
    pub fn round(&self) {
        self.begin(0);
        self.over.fetch_add(1, Relaxed);
    }

    /// How much is done, from 0 to 1, once that is known.
    pub fn part(&self) -> Option<f32> {
        let (total, rounds) = (self.total.load(Relaxed), self.rounds.load(Relaxed));
        let own = (total > 0).then(|| (self.done.load(Relaxed) as f64 / total as f64).min(1.0));
        if rounds == 0 {
            return own.map(|p| p as f32);
        }
        Some(((self.over.load(Relaxed) as f64 + own.unwrap_or(0.0)) / rounds as f64).min(1.0) as f32)
    }

    /// Asks the job to stop. It does so soon, not at once.
    pub fn stop(&self) {
        self.stopped.store(true, Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Relaxed)
    }

    /// Called often by the job itself, which ends with this error if it should stop.
    pub fn check(&self) -> Result<(), String> {
        if self.stopped() { Err("It was cancelled.".into()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_count_together() {
        let p = Progress::default();
        assert_eq!(p.part(), None);
        p.begin(4);
        p.add(1);
        assert_eq!(p.part(), Some(0.25));
        p.rounds(2);
        p.begin(4);
        p.add(2);
        assert_eq!(p.part(), Some(0.25));
        p.round();
        assert_eq!(p.part(), Some(0.5));
        p.begin(2);
        p.add(2);
        assert_eq!(p.part(), Some(1.0));
    }
}
