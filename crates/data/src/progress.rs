//! How far a long job has come, and whether it should stop.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Shared between a job and whoever waits for it.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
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

    /// How much is done, from 0 to 1, once that is known.
    pub fn part(&self) -> Option<f32> {
        let total = self.total.load(Relaxed);
        (total > 0).then(|| (self.done.load(Relaxed) as f64 / total as f64).min(1.0) as f32)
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
