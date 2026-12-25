//! The door AI comes in by: a socket in the app's own folder, which only
//! programs of the same user can open. Nothing listens on the network.

use std::collections::VecDeque;
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use egui::{ViewportCommand, ViewportId};
use egui_inspection::InspectionPlugin;
use egui_inspection::protocol::{Request, read_message, write_message};

use super::{AFTER, Answer, Ask, acts, without_repeats};
use crate::app::{Ai, App};
use crate::command::{self, Effect, Object};

/// How long the window may take over a request about the screen.
const PATIENCE: Duration = Duration::from_secs(20);

/// The first thing said on each connection, so that two different versions of
/// the app don't misunderstand each other.
pub fn hello() -> String {
    format!("Mimamsa {}", env!("CARGO_PKG_VERSION"))
}

struct Asked {
    name: String,
    arguments: Object,
    reply: mpsc::Sender<Answer>,
}

#[derive(Default)]
struct Shared {
    asked: Mutex<VecDeque<Asked>>,
    connected: AtomicUsize,
    /// Presses and typing on their way into a frame.
    pressing: AtomicUsize,
    /// Requests read but not answered yet.
    unanswered: AtomicUsize,
    closed: AtomicBool,
    streams: Mutex<Vec<UnixStream>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Door {
    path: PathBuf,
    shared: Arc<Shared>,
}

impl Door {
    pub fn open(ctx: &egui::Context, path: PathBuf) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        sweep(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        // Describes the window and presses things in it. Only once AI may
        // come in: describing every frame has a cost.
        ctx.add_plugin(InspectionPlugin::new(Some("Mimamsa".into())));
        let shared = Arc::new(Shared::default());
        let (ctx, inside) = (ctx.clone(), shared.clone());
        std::thread::Builder::new().name("ai door".into()).spawn(move || {
            for stream in listener.incoming() {
                if inside.closed.load(SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (ctx, inside) = (ctx.clone(), inside.clone());
                let talks = std::thread::Builder::new().name("ai".into()).spawn(move || {
                    if let Ok(copy) = stream.try_clone() {
                        lock(&inside.streams).push(copy);
                    }
                    let mut counted = false;
                    if let Err(e) = talk(stream, &ctx, &inside, &mut counted)
                        && e.kind() != io::ErrorKind::UnexpectedEof
                    {
                        log::warn!("The connection to an AI app broke: {e}");
                    }
                    if counted {
                        inside.connected.fetch_sub(1, SeqCst);
                        wake(&ctx);
                    }
                });
                if let Err(e) = talks {
                    log::warn!("No room for another AI connection: {e}");
                }
            }
        })?;
        Ok(Self { path, shared })
    }

    /// Who came in by this door.
    pub fn ai(&self) -> Ai {
        Ai { connected: self.shared.connected.load(SeqCst), pressing: self.shared.pressing.load(SeqCst) > 0 }
    }

    /// Runs what AI asked for since the last frame.
    pub fn serve(&self, app: &mut App) {
        loop {
            let Some(Asked { name, arguments, reply }) = lock(&self.shared.asked).pop_front() else { break };
            let _ = reply.send(command::run(app, &name, arguments).map_or_else(Answer::Failed, Answer::Done));
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.shared.closed.store(true, SeqCst);
        // What was asked just now can't be done any more. Its askers hear so,
        // and the last answers get out.
        lock(&self.shared.asked).clear();
        for _ in 0..100 {
            if self.shared.unanswered.load(SeqCst) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        for stream in lock(&self.shared.streams).drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        // Lets the listening thread see that it is over.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn talk(mut stream: UnixStream, ctx: &egui::Context, shared: &Arc<Shared>, counted: &mut bool) -> io::Result<()> {
    write_message(&mut stream, &hello())?;
    loop {
        let ask = read_message(&mut stream)?;
        // Not before it asks for something: others only look who is there.
        if !std::mem::replace(counted, true) {
            shared.connected.fetch_add(1, SeqCst);
        }
        shared.unanswered.fetch_add(1, SeqCst);
        let (answer, acted) = match ask {
            Ask::Command { name, arguments } => {
                let acted = command::find(&name).is_some_and(|c| c.effect != Effect::Reads);
                let (reply, answer) = mpsc::channel();
                lock(&shared.asked).push_back(Asked { name, arguments, reply });
                wake(ctx);
                (answer.recv().unwrap_or(Answer::Gone), acted)
            }
            Ask::Screen(request) => {
                let acted = acts(&request);
                (screen(request, ctx, shared), acted)
            }
        };
        let written = write_message(&mut stream, &answer);
        shared.unanswered.fetch_sub(1, SeqCst);
        written?;
        // Asked for one by one, as a hidden window draws nothing by itself.
        for _ in 0..if acted { AFTER } else { 0 } {
            submit(ctx, Request::Settle { max_steps: 1 }, || {});
        }
    }
}

fn screen(request: Request, ctx: &egui::Context, shared: &Arc<Shared>) -> Answer {
    let presses = matches!(request, Request::ApplyEvents { .. });
    if presses {
        shared.pressing.fetch_add(1, SeqCst);
    }
    let inside = shared.clone();
    submit(ctx, request, move || {
        if presses {
            inside.pressing.fetch_sub(1, SeqCst);
        }
    })
}

/// Hands a request to the plugin and waits for the window to answer it.
fn submit(ctx: &egui::Context, request: Request, then: impl FnOnce() + Send + Sync + 'static) -> Answer {
    let (reply, answer) = mpsc::channel();
    ctx.with_plugin::<InspectionPlugin, _>(|p| {
        p.submit(request, move |response| {
            then();
            let _ = reply.send(response);
        });
    });
    wake(ctx);
    match answer.recv_timeout(PATIENCE) {
        Ok(response) => Answer::Screen(without_repeats(response)),
        Err(_) => Answer::Failed(format!("The window gave no answer in {} seconds.", PATIENCE.as_secs())),
    }
}

/// Clears away the doors of windows that were killed and couldn't do it.
fn sweep(new: &Path) {
    let _ = std::fs::remove_file(new);
    for entry in new.parent().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten() {
        if UnixStream::connect(entry.path()).is_err_and(|e| e.kind() == io::ErrorKind::ConnectionRefused) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Has the window draw a frame, even while it is hidden.
fn wake(ctx: &egui::Context) {
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
}
