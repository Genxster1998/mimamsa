//! Tries everything out on every screen, as somebody who presses whatever there
//! is, and says what broke. It takes minutes, so it only runs when asked to:
//! `scripts/remote sweep`, or `scripts/remote sweep "change group"` for one screen.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Instant;

use egui::accesskit::{Action, Node, Role};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2, pos2, vec2};

use super::*;

/// How often a control is tried that many screens have.
const OFTEN: usize = 3;
/// What is typed into fields: numbers that are too much, and things that aren't numbers.
const TYPED: [&str; 7] = ["", "-1", "0", "1e999", "99999999999999999999", "x ÷ \u{1F600}", "NaN"];
const KEYS: [Key; 18] = [
    Key::ArrowDown,
    Key::ArrowUp,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Enter,
    Key::Escape,
    Key::Tab,
    Key::Space,
    Key::Delete,
    Key::Backspace,
    Key::Home,
    Key::End,
    Key::PageDown,
    Key::PageUp,
    Key::A,
    Key::Z,
    Key::C,
    Key::F2,
];

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Press(String, PointerButton, usize),
    Type(String, &'static str),
    Key(Key, Modifiers),
    Drag(Pos2, Pos2),
    Click(Pos2, PointerButton, usize),
    Turn(Pos2, Vec2),
}

/// Opens a window of the system, or puts something in the Trash.
fn forbidden(name: &str) -> bool {
    ["Browse", "Choose…", "Move to the Trash", "Delete project"].iter().any(|n| name.contains(n))
}

/// What can be pressed: each control once, by what it is and where.
fn pressable(h: &mut Headless) -> Vec<(String, Pos2)> {
    let nodes: Vec<Node> = tree(h).nodes.into_iter().map(|(_, n)| n).collect();
    let mut found: Vec<(String, Pos2)> = Vec::new();
    for n in &nodes {
        let (Some(b), role) = (n.bounds(), n.role()) else { continue };
        if matches!(role, Role::Window | Role::Label | Role::Pane | Role::GenericContainer | Role::ScrollView | Role::Unknown) && !n.supports_action(Action::Click) {
            continue;
        }
        let name = n.label().or(n.value()).or(n.placeholder()).unwrap_or("?");
        let pos = pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
        let name = format!("{role:?} {}", name.chars().take(60).collect::<String>());
        if !forbidden(&name) && h.ctx.content_rect().contains(pos) && !found.iter().any(|(n, _)| *n == name) {
            found.push((name, pos));
        }
    }
    found
}

/// Whether there is something at this place that had better be left alone.
fn hands_off(h: &mut Headless, pos: Pos2) -> bool {
    tree(h).nodes.iter().any(|(_, n)| n.bounds().is_some_and(|b| b.contains(egui::accesskit::Point::new(pos.x.into(), pos.y.into()))) && n.label().is_some_and(forbidden))
}

/// Does a step. Says whether it could be done.
fn take(h: &mut Headless, step: &Step) -> bool {
    let click = |h: &mut Headless, pos, button, times| {
        let pressed = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        h.person(vec![Event::PointerMoved(pos)]);
        h.person((0..times).flat_map(|_| [pressed(true), pressed(false)]).collect());
    };
    match step {
        Step::Press(name, button, times) => {
            let Some((_, pos)) = pressable(h).into_iter().find(|(n, _)| n == name) else { return false };
            click(h, pos, *button, *times);
        }
        Step::Type(name, text) => {
            let Some((_, pos)) = pressable(h).into_iter().find(|(n, _)| n == name) else { return false };
            click(h, pos, PointerButton::Primary, 1);
            key(h, Key::A, Modifiers::COMMAND);
            key(h, Key::Backspace, Modifiers::NONE);
            h.person(vec![Event::Text((*text).into())]);
            key(h, Key::Enter, Modifiers::NONE);
        }
        Step::Key(what, with) => key(h, *what, *with),
        Step::Click(pos, button, times) => {
            if hands_off(h, *pos) {
                return false;
            }
            click(h, *pos, *button, *times);
        }
        Step::Drag(from, to) => {
            if hands_off(h, *from) || hands_off(h, *to) {
                return false;
            }
            let pressed = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            h.person(vec![Event::PointerMoved(*from), pressed(*from, true), Event::PointerMoved(*from + (*to - *from) * 0.5), Event::PointerMoved(*to), pressed(*to, false)]);
        }
        Step::Turn(pos, delta) => {
            let turned = Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: *delta, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE };
            h.person(vec![Event::PointerMoved(*pos), turned]);
        }
    }
    true
}

fn key(h: &mut Headless, key: Key, modifiers: Modifiers) {
    let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    h.person(vec![Event::ModifiersChanged(modifiers), event(true), event(false), Event::ModifiersChanged(Modifiers::NONE)]);
}

#[derive(Default)]
struct Found {
    wrong: Mutex<Vec<String>>,
    often: Mutex<HashMap<String, usize>>,
    done: AtomicUsize,
    missed: AtomicUsize,
}

impl Found {
    fn tell(&self, screen: &str, steps: &[Step], what: String) {
        self.wrong.lock().unwrap().push(format!("{what} | on `{screen}` after {steps:?}"));
    }

    /// Whether this was tried enough.
    fn enough(&self, step: &Step) -> bool {
        let mut often = self.often.lock().unwrap();
        let n = often.entry(format!("{step:?}")).or_default();
        *n += 1;
        *n > OFTEN
    }

    /// The screen as it is at first, after these steps.
    fn fresh(&self, (screen, show): &Screen, steps: &[Step]) -> Option<Headless> {
        let make = || {
            let mut h = Headless::for_person(Home::passing());
            show(&mut h);
            for step in steps {
                take(&mut h, step);
            }
            h.warnings.clear();
            h
        };
        // With this much going on, a screen may not be ready in time at first.
        let made = (0..3).find_map(|_| catch_unwind(AssertUnwindSafe(make)).ok());
        if made.is_none() {
            self.tell(screen, steps, "BROKE: it can't be shown".into());
        }
        made
    }

    /// Does the last of these steps and looks at what it led to. Nothing comes
    /// back if it broke.
    fn look(&self, screen: &str, h: &mut Headless, steps: &[Step]) -> Option<()> {
        let looked = catch_unwind(AssertUnwindSafe(|| {
            h.app.message = None;
            let start = Instant::now();
            if !take(h, steps.last().unwrap()) {
                self.missed.fetch_add(1, Ordering::Relaxed);
                return;
            }
            self.done.fetch_add(1, Ordering::Relaxed);
            if start.elapsed().as_secs_f32() > 4.0 {
                self.tell(screen, steps, format!("SLOW: {:.1} s", start.elapsed().as_secs_f32()));
            }
            for unnamed in mimamsa_ui::names::unnamed(&tree(h)) {
                self.tell(screen, steps, format!("UNNAMED: {unnamed}"));
            }
            if let Some(message) = &h.app.message {
                self.tell(screen, steps, format!("SAYS: {}", message.text));
            }
            for warning in h.warnings.drain(..) {
                self.tell(screen, steps, format!("WARNING: {warning}"));
            }
        }));
        match looked {
            Ok(()) => Some(()),
            Err(broke) => {
                let what = broke.downcast_ref::<String>().cloned().or_else(|| broke.downcast_ref::<&str>().map(|s| s.to_string()));
                self.tell(screen, steps, format!("BROKE: {}", what.unwrap_or_default()));
                None
            }
        }
    }

    /// Tries everything there is after these steps. Gives what leads on to more.
    fn try_all(&self, screen: &Screen, steps: &[Step], known: &HashSet<String>) -> Vec<(Vec<Step>, HashSet<String>)> {
        let mut onward = Vec::new();
        let Some(mut h) = self.fresh(screen, steps) else { return onward };
        let all: Vec<String> = pressable(&mut h).into_iter().map(|(n, _)| n).collect();
        let here: HashSet<String> = all.iter().cloned().collect();
        let mut ways = Vec::new();
        for name in all.iter().filter(|n| !known.contains(*n)) {
            if name.starts_with("TextInput") || name.starts_with("SearchInput") || name.starts_with("SpinButton") {
                ways.extend(TYPED.map(|t| Step::Type(name.clone(), t)));
            }
            ways.extend([(PointerButton::Primary, 1), (PointerButton::Secondary, 1), (PointerButton::Primary, 2)].map(|(b, n)| Step::Press(name.clone(), b, n)));
        }
        if known.is_empty() {
            ways.extend(KEYS.iter().flat_map(|k| [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND].map(|m| Step::Key(*k, m))));
        }
        for step in ways {
            if !matches!(step, Step::Key(..)) && self.enough(&step) {
                continue;
            }
            let path: Vec<Step> = steps.iter().cloned().chain([step]).collect();
            let went = self.look(screen.0, &mut h, &path);
            let now: HashSet<String> = went.map(|()| pressable(&mut h).into_iter().map(|(n, _)| n).collect()).unwrap_or_default();
            if went.is_some() && now.iter().any(|n| !here.contains(n)) {
                onward.push((path, here.clone()));
            }
            if now != here || egui::Popup::is_any_open(&h.ctx) {
                let Some(again) = self.fresh(screen, steps) else { return onward };
                h = again;
            }
        }
        onward
    }

    /// Does one thing after the other, wherever that leads.
    fn wander(&self, screen: &Screen, seed: u64, many: usize) {
        let Some(mut h) = self.fresh(screen, &[]) else { return };
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut dice = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as usize % n
        };
        let mut steps: Vec<Step> = Vec::new();
        for _ in 0..many {
            let size = h.ctx.content_rect().size();
            let mut place = || pos2(dice(size.x.max(1.0) as usize) as f32, dice(size.y.max(1.0) as usize) as f32);
            let (at, to) = (place(), place());
            steps.push(match dice(10) {
                0..=3 => Step::Click(at, PointerButton::Primary, 1),
                4 => Step::Click(at, PointerButton::Primary, 2),
                5 => Step::Click(at, PointerButton::Secondary, 1),
                6 => Step::Drag(at, to),
                7 => Step::Turn(at, vec2(dice(400) as f32 - 200.0, dice(2000) as f32 - 1000.0)),
                _ => Step::Key(KEYS[dice(KEYS.len())], [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND][dice(3)]),
            });
            // Only the last few are told: the rest can be had again from the seed.
            let from = steps.len().saturating_sub(12);
            if self.look(screen.0, &mut h, &steps[from..]).is_none() {
                return;
            }
        }
    }
}

/// Lets all processors go through a list.
fn together<T: Sync>(list: &[T], each: impl Fn(usize, &T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let Some((at, one)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|at| list.get(at).map(|one| (at, one))) {
                    each(at, one);
                }
            });
        }
    });
}

#[test]
#[ignore = "takes minutes"]
fn everything_can_be_tried() {
    let only = std::env::var("MIMAMSA_SWEEP").unwrap_or_default();
    let screens: Vec<&Screen> = SCREENS.iter().filter(|(name, _)| only.is_empty() || *name == only).collect();
    let (found, start) = (Found::default(), Instant::now());
    let mut todo: Vec<(&Screen, Vec<Step>, HashSet<String>)> = screens.iter().map(|s| (*s, Vec::new(), HashSet::new())).collect();
    // For one screen, windows that open from windows are tried as well.
    for depth in 1..=if only.is_empty() { 2 } else { 3 } {
        let next = Mutex::new(Vec::new());
        together(&todo, |_, (screen, steps, known)| {
            let onward = found.try_all(screen, steps, known);
            next.lock().unwrap().extend(onward.into_iter().map(|(steps, known)| (*screen, steps, known)));
        });
        println!("{} steps, {} missed, after {depth} at {:.0} s", found.done.load(Ordering::Relaxed), found.missed.load(Ordering::Relaxed), start.elapsed().as_secs_f32());
        todo = next.into_inner().unwrap();
    }
    together(&screens, |at, screen| found.wander(screen, at as u64 + 1, 200));
    println!("{} steps, {} missed, in {:.0} s", found.done.into_inner(), found.missed.into_inner(), start.elapsed().as_secs_f32());
    let mut wrong = found.wrong.into_inner().unwrap();
    wrong.sort();
    wrong.dedup();
    for line in &wrong {
        println!("FOUND {line}");
    }
    assert!(!wrong.iter().any(|w| ["BROKE", "UNNAMED", "WARNING"].iter().any(|k| w.starts_with(k))), "something broke");
}
