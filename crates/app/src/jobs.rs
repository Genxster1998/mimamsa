//! Work that takes a while runs beside the window, which stays usable.
//!
//! A job does its work in a thread of its own and then hands over what is to
//! be done with the outcome, which happens in the window's own thread. Work
//! that is over in a moment is simply done at once.

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::sync::{Arc, LazyLock, mpsc};
use std::time::Instant;

use mimamsa_data::Progress;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::app::App;

/// Work on fewer cells than this is done at once.
const SMALL: usize = 300_000;

/// The threads that jobs beside the window share. What the window does itself
/// has others: it would wait for as long as a job keeps all threads busy.
static BESIDE: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| rayon::ThreadPoolBuilder::new().thread_name(|i| format!("job {i}")).build().ok());

/// How many outcomes are kept for whoever asks for them later.
const KEPT: usize = 8;

type End = Box<dyn FnOnce(&mut App) -> Result<Value, String> + Send>;

/// Whom something is done for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Who {
    /// Whoever ran the command gets the answer.
    #[default]
    Asker,
    /// A person pressed something, and has to be told if it fails.
    Person,
    /// The window shows it.
    Window,
}

pub struct Job {
    pub id: u64,
    /// What it does, such as "Importing survey.csv".
    pub title: String,
    pub progress: Arc<Progress>,
    pub started: Instant,
    pub(crate) who: Who,
    ends: mpsc::Receiver<Result<End, String>>,
}

#[derive(Default)]
pub struct Jobs {
    last: u64,
    pub running: Vec<Job>,
    done: VecDeque<(u64, Result<Value, String>)>,
}

/// The promise of a result.
#[derive(Debug)]
pub struct Later<O> {
    pub job: u64,
    result: PhantomData<O>,
}

impl<O> Later<O> {
    /// The result of a job that was started before.
    pub(crate) fn to(job: u64) -> Self {
        Self { job, result: PhantomData }
    }
}

/// What a command that can take long answers.
#[derive(Serialize, JsonSchema)]
pub struct Outcome<O> {
    /// Whether it is done. If not, it goes on: call `wait_for_job` with the job's number.
    finished: bool,
    /// The number of the job.
    job: u64,
    /// How much is done, in percent, if that is known.
    percent: Option<u8>,
    /// What came of it, once it is finished.
    result: Option<O>,
}

impl Jobs {
    /// How the job stands, once it is over.
    pub fn outcome(&self, id: u64) -> Option<Result<Value, String>> {
        self.done.iter().find(|(job, _)| *job == id).map(|(_, r)| r.clone().map(|result| json!({ "finished": true, "job": id, "percent": 100, "result": result })))
    }

    /// The answer for whoever doesn't want to wait any longer.
    pub fn unfinished(&self, id: u64) -> Value {
        let part = self.running.iter().find(|j| j.id == id).and_then(|j| j.progress.part());
        json!({ "finished": false, "job": id, "percent": part.map(|p| (p * 100.0) as u8), "result": null })
    }

    /// Whether there is or was such a job.
    pub fn knows(&self, id: u64) -> bool {
        self.running.iter().any(|j| j.id == id) || self.done.iter().any(|(job, _)| *job == id)
    }

    pub fn cancel(&self, id: u64) -> Result<(), String> {
        let job = self.running.iter().find(|j| j.id == id).ok_or_else(|| if self.knows(id) { format!("Job {id} is already over.") } else { format!("There is no job {id}.") })?;
        job.progress.stop();
        Ok(())
    }

    /// Ends all work, as nobody needs it any more.
    pub fn cancel_all(&mut self) {
        for job in self.running.drain(..) {
            job.progress.stop();
        }
    }

    fn keep(&mut self, id: u64, result: Result<Value, String>) {
        self.done.push_back((id, result));
        if self.done.len() > KEPT {
            self.done.pop_front();
        }
    }
}

impl App {
    /// Has something done that can take long. `cells` is about how many
    /// values it goes through: with few of them, it is over right away.
    /// `then` gets what came of it and can change the app.
    pub(crate) fn start<T, O>(
        &mut self,
        title: impl Into<String>,
        cells: usize,
        work: impl FnOnce(&Progress) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut App, T) -> Result<O, String> + Send + 'static,
    ) -> Result<Later<O>, String>
    where
        T: Send + 'static,
        O: Serialize,
    {
        self.start_for(self.who, title, cells, work, then)
    }

    pub(crate) fn start_for<T, O>(
        &mut self,
        who: Who,
        title: impl Into<String>,
        cells: usize,
        work: impl FnOnce(&Progress) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut App, T) -> Result<O, String> + Send + 'static,
    ) -> Result<Later<O>, String>
    where
        T: Send + 'static,
        O: Serialize,
    {
        self.jobs.last += 1;
        let id = self.jobs.last;
        let written = |r: O| serde_json::to_value(r).map_err(|e| format!("The result can't be written out: {e}"));
        if cells <= SMALL {
            // A failure counts as one of the command itself.
            let result = work(&Progress::default()).and_then(|t| then(self, t)).and_then(written)?;
            self.jobs.keep(id, Ok(result));
            return Ok(Later::to(id));
        }
        let progress = Arc::new(Progress::default());
        let (send, ends) = mpsc::channel();
        let (inside, ctx) = (progress.clone(), self.ctx.clone());
        let title = title.into();
        std::thread::Builder::new()
            .name(title.clone())
            .spawn(move || {
                // A job that breaks down must not leave others waiting for it.
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &*BESIDE {
                    Some(threads) => threads.install(|| work(&inside)),
                    None => work(&inside),
                }));
                let end =
                    done.unwrap_or_else(|_| Err("Something went wrong inside Mimamsa. Your data is unchanged.".into())).map(|t| Box::new(move |app: &mut App| then(app, t).and_then(written)) as End);
                let _ = send.send(end);
                wake(&ctx);
            })
            .map_err(|e| format!("The computer has no room for another job: {e}"))?;
        self.jobs.running.push(Job { id, title, progress, started: Instant::now(), who, ends });
        Ok(Later::to(id))
    }

    /// Finishes the jobs whose work is done. Called on every frame.
    pub fn finish_jobs(&mut self) {
        let mut at = 0;
        while let Some(job) = self.jobs.running.get(at) {
            let end = match job.ends.try_recv() {
                Ok(end) => end,
                Err(mpsc::TryRecvError::Empty) => {
                    at += 1;
                    continue;
                }
                Err(mpsc::TryRecvError::Disconnected) => Err("The job ended without a result.".into()),
            };
            let job = self.jobs.running.remove(at);
            let stopped = job.progress.stopped();
            let result = if stopped { Err("It was cancelled.".into()) } else { end.and_then(|end| end(self)) };
            if let Err(problem) = &result
                && job.who == Who::Person
                && !stopped
                && !self.is_awaited(job.id)
            {
                self.report(problem.clone());
            }
            self.jobs.keep(job.id, result);
        }
        if !self.jobs.running.is_empty() {
            // Their progress is shown.
            self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// Waits until a job is over. For tests, and where there is no window.
    pub fn wait_for(&mut self, job: u64, longest: std::time::Duration) -> Option<Result<Value, String>> {
        let start = Instant::now();
        loop {
            self.finish_jobs();
            if let Some(outcome) = self.jobs.outcome(job) {
                return Some(outcome);
            }
            if start.elapsed() > longest || !self.jobs.knows(job) {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

/// Has the window draw a frame, even while it is hidden.
pub(crate) fn wake(ctx: &egui::Context) {
    ctx.request_repaint();
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::RequestPaintWhileHidden);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use rayon::prelude::*;

    use super::*;
    use crate::settings::Home;

    #[test]
    fn a_long_job_does_not_hold_up_a_short_one() {
        let mut app = App::new(&egui::Context::default(), Home::passing());
        let over = Arc::new(AtomicBool::new(false));
        let busy = |over: &AtomicBool| {
            let start = Instant::now();
            while !over.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(20) {
                std::hint::spin_loop();
            }
        };
        // It has more to do than there are threads, and none of it ends soon.
        let (all, until) = (rayon::current_num_threads() * 4, over.clone());
        let long = app.start("Long", SMALL + 1, move |_| Ok((0..all).into_par_iter().map(|_| busy(&until)).count()), |_, count| Ok(count)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        let short = app.start("Short", 1, |_| Ok((0..10_000_u64).into_par_iter().sum::<u64>()), |_, sum| Ok(sum)).unwrap();
        assert_eq!(app.jobs.outcome(short.job).unwrap().unwrap()["result"], json!(49_995_000));
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
        over.store(true, Ordering::Relaxed);
        assert!(app.wait_for(long.job, Duration::from_secs(30)).unwrap().is_ok());
    }
}
