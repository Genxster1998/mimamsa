//! The menus at the top of a Mac's screen. They offer what the toolbar and the
//! search do, and run the same commands.
//!
//! A Mac gives the keys of an entry to its menu, and the window never sees
//! them. So an entry with keys hands them on, and what they do is decided where
//! it always is: while somebody types, undo is about the last words.

use std::sync::{Arc, mpsc};

use egui::{Event, Key, KeyboardShortcut, Modifiers};
use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use serde_json::json;

use crate::app::App;
use crate::jobs::wake;
use crate::view::actions::{ABOUT, Action, MENUS, SETTINGS};

const PROJECT: &str = "project ";
const CODE: &str = env!("CARGO_PKG_REPOSITORY");

/// What an entry does. Its place among them is the entry's name.
#[derive(Clone, Copy)]
enum Does {
    Action(&'static Action),
    Cut,
    Copy,
    Paste,
    /// What these keys do.
    Keys(KeyboardShortcut),
    /// Opens a page of this address below that of the code.
    Page(&'static str),
}

enum Entry {
    Plain(MenuItem),
    /// It can be switched on and off.
    Switch(CheckMenuItem),
    Opens(Submenu),
}

pub struct MenuBar {
    /// Held on to, or it would be gone.
    _menu: Menu,
    does: Vec<Does>,
    /// Those that depend on what is open.
    entries: Vec<(Entry, &'static Action)>,
    projects: Submenu,
    /// The names of the projects that it lists, and the open one.
    listed: (Vec<String>, Option<String>),
    chosen: mpsc::Receiver<MenuEvent>,
    /// What was chosen and has no keys, until the next frame.
    waiting: Vec<Chosen>,
}

enum Chosen {
    Action(&'static Action),
    Project(String),
    Page(&'static str),
}

impl MenuBar {
    pub fn new(ctx: &egui::Context) -> muda::Result<Self> {
        let (send, chosen) = mpsc::channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = send.send(event);
            wake(&ctx);
        })));
        let projects = Submenu::new("Open project", false);
        let mut bar = Self { _menu: Menu::new(), does: Vec::new(), entries: Vec::new(), projects, listed: Default::default(), chosen, waiting: Vec::new() };

        let line = PredefinedMenuItem::separator;
        let own = Submenu::new("Mimamsa", true);
        bar.action(&own, &ABOUT)?;
        own.append(&line())?;
        bar.action(&own, &SETTINGS)?;
        let (hide, others, show) = (PredefinedMenuItem::hide(Some("Hide Mimamsa")), PredefinedMenuItem::hide_others(Some("Hide others")), PredefinedMenuItem::show_all(Some("Show all")));
        own.append_items(&[&line(), &PredefinedMenuItem::services(Some("Services")), &line(), &hide, &others, &show, &line(), &PredefinedMenuItem::quit(Some("Quit Mimamsa"))])?;
        bar._menu.append(&own)?;

        for (title, groups) in MENUS {
            let menu = Submenu::new(title, true);
            bar.groups(&menu, groups)?;
            match *title {
                // Behind those that make a new project.
                "File" => menu.insert(&bar.projects, 2)?,
                "Edit" => {
                    menu.append(&line())?;
                    bar.edit(&menu, "Cut", "Cmd+X", Does::Cut)?;
                    bar.edit(&menu, "Copy", "Cmd+C", Does::Copy)?;
                    bar.edit(&menu, "Paste", "Cmd+V", Does::Paste)?;
                    bar.edit(&menu, "Select all", "Cmd+A", Does::Keys(KeyboardShortcut::new(Modifiers::COMMAND, Key::A)))?;
                    menu.append(&line())?;
                    bar.edit(&menu, "Find anything", "Cmd+K", Does::Keys(KeyboardShortcut::new(Modifiers::COMMAND, Key::K)))?;
                }
                "View" => menu.append_items(&[&line(), &PredefinedMenuItem::fullscreen(Some("Full screen"))])?,
                _ => {}
            }
            bar._menu.append(&menu)?;
        }

        let window = Submenu::with_items(
            "Window",
            true,
            &[&PredefinedMenuItem::minimize(Some("Minimize")), &PredefinedMenuItem::maximize(Some("Zoom")), &line(), &PredefinedMenuItem::bring_all_to_front(Some("Bring all to front"))],
        )?;
        let help = Submenu::new("Help", true);
        bar.edit(&help, "Mimamsa on GitHub", "", Does::Page(""))?;
        bar.edit(&help, "Report a problem", "", Does::Page("/issues"))?;
        bar._menu.append_items(&[&window, &help])?;
        bar._menu.init_for_nsapp();
        window.set_as_windows_menu_for_nsapp();
        help.set_as_help_menu_for_nsapp();
        log::debug!(
            "The menus have {} entries: {}",
            bar.does.len(),
            bar._menu.items().iter().filter_map(|m| m.as_submenu()).map(|m| format!("{} ({})", m.text(), m.items().len())).collect::<Vec<_>>().join(", ")
        );
        Ok(bar)
    }

    fn name(&mut self, does: Does) -> String {
        self.does.push(does);
        (self.does.len() - 1).to_string()
    }

    /// An entry that is always there.
    fn edit(&mut self, menu: &Submenu, title: &str, keys: &str, does: Does) -> muda::Result<()> {
        let name = self.name(does);
        menu.append(&MenuItem::with_id(name, title, true, accelerator(keys)))
    }

    fn action(&mut self, menu: &Submenu, action: &'static Action) -> muda::Result<()> {
        let keys = action.chord().and_then(|_| accelerator(action.keys));
        let entry = if !action.opens.is_empty() {
            let inner = Submenu::new(action.title, true);
            self.groups(&inner, action.opens)?;
            Entry::Opens(inner)
        } else {
            let name = self.name(Does::Action(action));
            if action.can_be_on() { Entry::Switch(CheckMenuItem::with_id(name, action.title, true, false, keys)) } else { Entry::Plain(MenuItem::with_id(name, action.title, true, keys)) }
        };
        let item: &dyn IsMenuItem = match &entry {
            Entry::Plain(item) => item,
            Entry::Switch(item) => item,
            Entry::Opens(item) => item,
        };
        menu.append(item)?;
        self.entries.push((entry, action));
        Ok(())
    }

    fn groups(&mut self, menu: &Submenu, groups: &[&[&'static Action]]) -> muda::Result<()> {
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                menu.append(&PredefinedMenuItem::separator())?;
            }
            for action in *group {
                self.action(menu, action)?;
            }
        }
        Ok(())
    }

    /// Hands on the keys of what was chosen, before a frame.
    pub fn keys(&mut self, app: &mut App, input: &mut egui::RawInput) {
        while let Ok(event) = self.chosen.try_recv() {
            if let Some(name) = event.id.0.strip_prefix(PROJECT) {
                self.waiting.push(Chosen::Project(name.to_string()));
                continue;
            }
            let Some(does) = event.id.0.parse().ok().and_then(|n: usize| self.does.get(n)) else { continue };
            match *does {
                Does::Cut => input.events.push(Event::Cut),
                Does::Copy => input.events.push(Event::Copy),
                Does::Paste => input.events.extend(app.clipboard.text().map(Event::Paste)),
                Does::Keys(keys) => input.events.extend(pressed(keys)),
                Does::Page(page) => self.waiting.push(Chosen::Page(page)),
                Does::Action(action) => match action.chord() {
                    Some(keys) => input.events.extend(pressed(keys)),
                    None => self.waiting.push(Chosen::Action(action)),
                },
            }
        }
    }

    /// Does what was chosen and has no keys.
    pub fn run(&mut self, app: &mut App, ctx: &egui::Context) {
        for chosen in self.waiting.drain(..) {
            match chosen {
                Chosen::Action(action) => app.press(action),
                Chosen::Project(name) => app.ask("open_project", json!({ "project": name })),
                Chosen::Page(page) => ctx.open_url(egui::OpenUrl::new_tab(format!("{CODE}{page}"))),
            }
        }
    }

    /// Shows what can be done now, after a frame.
    pub fn show(&mut self, app: &App, ctx: &egui::Context) {
        // A pop-up window wants an answer first.
        let busy = !app.dialogs.is_empty() || ctx.memory(|m| m.top_modal_layer().is_some());
        let typing = ctx.egui_wants_keyboard_input();
        for (entry, action) in &self.entries {
            let able = (typing && action.goes_through_steps()) || !busy && app.lacks(action).is_none();
            match entry {
                Entry::Plain(item) if item.is_enabled() != able => item.set_enabled(able),
                Entry::Opens(item) if item.is_enabled() != able => item.set_enabled(able),
                Entry::Switch(item) => {
                    if item.is_enabled() != able {
                        item.set_enabled(able);
                    }
                    // Choosing it switches it by itself, whatever came of that.
                    let on = action.is_on(app).unwrap_or_default();
                    if item.is_checked() != on {
                        item.set_checked(on);
                    }
                }
                _ => {}
            }
        }
        let open = app.project.as_ref().map(|p| p.name());
        let same = self.listed.1 == open && self.listed.0.iter().eq(app.shelf.list.iter().map(|p| &p.name));
        if !same {
            while self.projects.remove_at(0).is_some() {}
            for project in &app.shelf.list {
                let here = open.as_deref() == Some(&project.name);
                if let Err(e) = self.projects.append(&CheckMenuItem::with_id(format!("{PROJECT}{}", project.name), &project.name, !here, here, None)) {
                    log::warn!("The menu can't list {}: {e}", project.name);
                }
            }
            self.listed = (app.shelf.list.iter().map(|p| p.name.clone()).collect(), open);
        }
        let able = !busy && !self.listed.0.is_empty();
        if self.projects.is_enabled() != able {
            self.projects.set_enabled(able);
        }
    }
}

/// `Cmd+Shift+Z` as a menu needs it.
fn accelerator(keys: &str) -> Option<Accelerator> {
    if keys.is_empty() {
        return None;
    }
    keys.parse().inspect_err(|e| log::warn!("The menu can't show the keys {keys}: {e}")).ok()
}

/// As if somebody pressed these keys in the window.
fn pressed(keys: KeyboardShortcut) -> [Event; 2] {
    let modifiers = Modifiers { mac_cmd: keys.modifiers.command, ..keys.modifiers };
    [true, false].map(|pressed| Event::Key { key: keys.logical_key, physical_key: None, pressed, repeat: false, modifiers })
}
