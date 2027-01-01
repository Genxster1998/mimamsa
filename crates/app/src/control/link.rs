//! The AI side of the connection: finds a window to use, opens one, or runs
//! the app without any.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use egui_inspection::protocol::{Request, Response};
use egui_inspection_tools::{BoxFuture, Transport};

use super::{Answer, Ask, GONE, headless::Headless};
use crate::clipboard::Clipboard;
use crate::settings;

/// How to reach the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// A window: one that is open and lets AI in, or else a new one.
    Window,
    /// Always a new window.
    NewWindow,
    /// No window: the app runs inside this process.
    NoWindow,
}

/// Something that answers for the app. Asking waits for the answer.
pub trait Link: Send + Sync {
    fn ask(&self, ask: Ask) -> Result<Answer, String>;
}

/// The app inside this process.
pub struct Here(Mutex<Headless>);

impl Here {
    pub fn new(app: Headless) -> Arc<Self> {
        Arc::new(Self(Mutex::new(app)))
    }

    pub fn with<T>(&self, look: impl FnOnce(&mut Headless) -> T) -> T {
        look(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Link for Here {
    fn ask(&self, ask: Ask) -> Result<Answer, String> {
        Ok(self.with(|app| app.ask(ask)))
    }
}

/// Uses the screen through a link, for egui's screen tools.
pub struct Screen(pub Arc<dyn Link>);

impl Transport for Screen {
    fn request(&self, request: Request) -> BoxFuture<'_, Result<Response, String>> {
        let link = self.0.clone();
        Box::pin(async move {
            match ask(link, Ask::Screen(request)).await? {
                Answer::Screen(response) => Ok(response),
                Answer::Failed(problem) => Err(problem),
                Answer::Gone => Err(GONE.into()),
                Answer::Done(_) => Err("The app answered something else.".into()),
            }
        })
    }
}

/// Asks without holding up anything else that is going on.
pub async fn ask(link: Arc<dyn Link>, ask: Ask) -> Result<Answer, String> {
    tokio::task::spawn_blocking(move || link.ask(ask)).await.map_err(|e| format!("The request was dropped: {e}"))?
}

pub fn connect(way: Way) -> Result<Arc<dyn Link>, String> {
    match way {
        Way::NoWindow => {
            let mut app = Headless::new(settings::Home::usual());
            app.app.clipboard = Clipboard::computers();
            Ok(Here::new(app))
        }
        #[cfg(unix)]
        Way::Window => match unix::join() {
            Some(link) => Ok(link),
            None => unix::open(),
        },
        #[cfg(unix)]
        Way::NewWindow => unix::open(),
        #[cfg(not(unix))]
        Way::Window | Way::NewWindow => Err("Using a window isn't possible on this system yet. Run `mimamsa mcp --no-window` instead.".into()),
    }
}

/// The folder for the doors of all open windows.
pub fn doors() -> PathBuf {
    settings::home().join("control")
}

/// The door of this window for any AI app, while the person allows it. A
/// window that AI opened also has one that only its opener knows.
pub fn door() -> PathBuf {
    doors().join(format!("{}.sock", std::process::id()))
}

#[cfg(unix)]
mod unix {
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use egui_inspection::protocol::{read_message, write_message};

    use super::*;
    use crate::control::socket::hello;

    struct Window(Mutex<UnixStream>);

    impl Link for Window {
        fn ask(&self, ask: Ask) -> Result<Answer, String> {
            let mut stream = self.0.lock().unwrap_or_else(|e| e.into_inner());
            write_message(&mut *stream, &ask).and_then(|()| read_message(&mut *stream)).map_err(|_| GONE.into())
        }
    }

    enum No {
        /// Nobody opens: the window is closing, was killed, or isn't there yet.
        Closed,
        /// It is another version of the app, which may understand things differently.
        Version(String),
    }

    fn enter(path: &Path) -> Result<Window, No> {
        let mut stream = UnixStream::connect(path).map_err(|_| No::Closed)?;
        let theirs: String = read_message(&mut stream).map_err(|_| No::Closed)?;
        if theirs != hello() {
            return Err(No::Version(theirs));
        }
        Ok(Window(Mutex::new(stream)))
    }

    /// The newest open window that lets AI in.
    pub fn join() -> Option<Arc<dyn Link>> {
        let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(doors())
            .ok()?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "sock"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        found.sort();
        for (_, path) in found.into_iter().rev() {
            match enter(&path) {
                Ok(window) => return Some(Arc::new(window)),
                Err(No::Closed) => {}
                Err(No::Version(theirs)) => log::warn!("The open window is {theirs} and this is {}, so it isn't used.", hello()),
            }
        }
        None
    }

    pub fn open() -> Result<Arc<dyn Link>, String> {
        static OPENED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nth = OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = doors().join(format!("{}-{nth}.own", std::process::id()));
        let program = std::env::current_exe().map_err(|e| format!("Can't find Mimamsa itself: {e}"))?;
        // In a group of its own: it stays open when the AI app stops.
        let mut window = Command::new(program)
            .arg("--control")
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("Mimamsa's window can't be opened: {e}"))?;
        for _ in 0..600 {
            match enter(&path) {
                Ok(link) => {
                    // Someone has to notice when it closes, or it stays listed as running.
                    std::thread::spawn(move || window.wait());
                    return Ok(Arc::new(link));
                }
                Err(No::Version(theirs)) => {
                    let _ = window.kill();
                    let _ = window.wait();
                    return Err(format!("Mimamsa was replaced while this connection was open: it is now {theirs}, and this is still {}. Connect to it again, in Claude Code with /mcp.", hello()));
                }
                Err(No::Closed) => {}
            }
            if let Ok(Some(status)) = window.try_wait() {
                return Err(format!("Mimamsa's window closed as soon as it opened ({status}). If this computer has no screen, run `mimamsa mcp --no-window` instead."));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("Mimamsa's window took more than 30 seconds to open.".into())
    }
}
