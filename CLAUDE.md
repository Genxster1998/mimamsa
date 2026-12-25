# Working on Mimamsa

`docs/plan.md` is the plan: what is built in which stage, and how each is checked.

## Never compile on the Mac
Compiling wears out its SSD. `scripts/rustc-guard` refuses it. The sources go to
a Linux workstation instead (address in the git-ignored `scripts/remote.env`):

- `scripts/remote check`: formatting, lints, tests. Run it before each commit.
- `scripts/remote cargo test -p mimamsa --test ai`: any cargo command.
- `scripts/remote shots`: a picture of every screen, in `dist/shots/`. Look at
  them after changing what the app shows.
- `scripts/remote mac`: the Mac app, in `dist/Mimamsa.app`.

`cargo fmt` may run on the Mac. On the workstation everything stays on its build
drive (`scripts/on-build-drive`); don't write elsewhere there. GitHub Actions is
the backup, and its minutes cost money: start `Mac app` only when it's needed.

## Where things are
- `crates/ui`: buttons, fields, windows, lists. From Mapache, see `NOTICE.md`.
- `crates/app`: the app. `command.rs` and `commands.rs` are what it can do,
  `app.rs` its state and screens, `window.rs` its window, `control/` how AI uses it.
- `examples/`: a simulated survey whose right results are known, to check with.
- `refs/` (git-ignored): Mapache, GridCraft and the SmartPLS docs, to read.

## AI can do everything a person can
- Each action is a command in `commands.rs`, and its button runs that command
  (`App::ask`). Add the command first. Its description and the notes on its
  arguments are all that AI knows about it, so say what it does and when to use it.
- Each control has a name in words. The kit's functions ask for one. Text that is
  painted by hand needs `ui::names::name_text`.
- Add each new screen to `SCREENS` in `crates/app/tests/screens.rs`. The tests
  fail if a control on it has no name.
- "Let AI use windows I open" stays the person's alone: no command, and AI's
  presses on it are refused.
- MCP owns the standard output of `mimamsa mcp`. Notes go through `log`.

## Interface
- Use the kit instead of egui's own widgets; `tests/conventions.rs` checks it.
- Icons are Lucide names. `scripts/icon-font` explains why they were moved.
- Text is short, plain and in sentence case. Say what went wrong and what to do.
