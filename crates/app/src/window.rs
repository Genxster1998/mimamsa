//! The app in a window of its own.

use std::path::PathBuf;

use crate::app::App;
use crate::clipboard::Clipboard;
#[cfg(target_os = "macos")]
use crate::menu_bar::MenuBar;
use crate::settings;
#[cfg(unix)]
use crate::{
    app::Ai,
    control::{link, socket::Door},
};

/// Opens the window and returns when it is closed. AI that opens it says
/// where its own door should be.
pub fn open(own: Option<PathBuf>) -> eframe::Result {
    let viewport = egui::ViewportBuilder::default().with_title("Mimamsa").with_app_id("mimamsa").with_icon(icon()).with_inner_size([1280.0, 800.0]).with_min_inner_size([640.0, 420.0]);
    // On a Mac the toolbar is in the title bar. This does nothing elsewhere.
    let viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Mimamsa", options, Box::new(move |cc| Ok(Box::new(Window::new(&cc.egui_ctx, own)))))
}

/// On a Mac the app's bundle has it, in every size. An empty one keeps that;
/// none at all would show egui's logo.
fn icon() -> egui::IconData {
    if cfg!(target_os = "macos") { egui::IconData::default() } else { eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default() }
}

struct Window {
    app: App,
    /// The menus at the top of the screen.
    #[cfg(target_os = "macos")]
    menus: Option<MenuBar>,
    /// For the AI app that opened this window, if one did.
    #[cfg(unix)]
    own: Option<Door>,
    /// For any AI app, while the person allows it.
    #[cfg(unix)]
    shared: Option<Door>,
    /// That door couldn't be opened, and the person was told.
    #[cfg(unix)]
    stuck: bool,
}

#[cfg(unix)]
impl Window {
    fn new(ctx: &egui::Context, own: Option<PathBuf>) -> Self {
        let mut app = App::new(ctx, settings::Home::usual());
        app.clipboard = Clipboard::computers();
        app.in_title_bar = cfg!(target_os = "macos");
        app.open_last();
        let own = own.and_then(|path| open_door(&mut app, ctx, path));
        Self {
            app,
            #[cfg(target_os = "macos")]
            menus: MenuBar::new(ctx).inspect_err(|e| log::warn!("There are no menus: {e}")).ok(),
            own,
            shared: None,
            stuck: false,
        }
    }

    fn doors(&mut self, ctx: &egui::Context) {
        if !self.app.settings.ai_may_join {
            (self.shared, self.stuck) = (None, false);
        } else if self.shared.is_none() && !self.stuck {
            self.shared = open_door(&mut self.app, ctx, link::door());
            self.stuck = self.shared.is_none();
        }
        let doors = || [&self.own, &self.shared].into_iter().flatten();
        self.app.set_ai(doors().map(Door::ai).fold(Ai::default(), |a, b| Ai { connected: a.connected + b.connected, pressing: a.pressing || b.pressing }));
        for door in doors() {
            door.serve(&mut self.app);
        }
    }
}

#[cfg(unix)]
fn open_door(app: &mut App, ctx: &egui::Context, path: PathBuf) -> Option<Door> {
    Door::open(ctx, path).map_err(|e| app.report(format!("AI can't use this window: {e}"))).ok()
}

#[cfg(not(unix))]
impl Window {
    fn new(ctx: &egui::Context, _: Option<PathBuf>) -> Self {
        let mut app = App::new(ctx, settings::Home::usual());
        app.clipboard = Clipboard::computers();
        app.open_last();
        Self { app }
    }

    fn doors(&mut self, _: &egui::Context) {}
}

impl eframe::App for Window {
    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(menus) = &mut self.menus {
            menus.keys(&mut self.app, input);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.app.tick();
        #[cfg(target_os = "macos")]
        if let Some(menus) = &mut self.menus {
            menus.run(&mut self.app, ctx);
        }
        self.doors(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // To see how smooth it is: RUST_LOG=mimamsa=trace
        log::trace!("The last frame took {:.2} ms", frame.info().cpu_usage.unwrap_or_default() * 1000.0);
        self.app.ui(ui);
        #[cfg(target_os = "macos")]
        if let Some(menus) = &mut self.menus {
            menus.show(&self.app, ui.ctx());
        }
    }
}
