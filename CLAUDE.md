# Working on Mimamsa

`docs/plan.md` is the plan: what is built in which stage, and how each is checked.

## Never compile on the Mac
Compiling wears out its SSD. `scripts/rustc-guard` refuses it. The sources go to
a Linux workstation instead (address in the git-ignored `scripts/remote.env`):

- `scripts/remote check`: formatting, lints, tests. Run it before each commit.
- `scripts/remote cargo test -p mimamsa --test ai`: any cargo command.
- `scripts/remote shots`: a picture of every screen, in `dist/shots/`. Look at
  them after changing what the app shows.
- `scripts/remote sweep`: presses everything on every screen, types nonsense, drags
  and scrolls, and lists what broke as lines with `FOUND`. Run it after changing
  controls of the kit or adding screens.
- `scripts/remote mac`: the Mac app, in `dist/Mimamsa.app`.

`cargo fmt` may run on the Mac. The workstation builds in memory, in `/tmp`, and
keeps only downloaded packages on a drive (`scripts/on-workstation`); don't write
elsewhere there. After a restart the first check takes about four minutes. GitHub
Actions checks each push to `main` too, and builds the Mac app.

## Where things are
- `crates/ui`: buttons, fields, windows, lists. From Mapache, see `NOTICE.md`.
- `crates/data`: reading files, conditions, sorting, statistics, new variables.
  No interface code. Missing answers stay in a column and `Answers` hides them.
- `crates/model`: path models. Changing, checking, arranging and drawing them, as
  shapes that the canvas and the exported images share. `param.rs` names the
  numbers of a CB-SEM model and holds its constraints. `higher.rs` is about
  constructs that stand for others, and their two stages. No interface code.
- `crates/stats`: PLS-SEM, CB-SEM and bootstrapping. `plan.rs` turns a model into
  what has to be worked out, `sample.rs` goes through the rows, `pls.rs`
  estimates, `hold.rs` says where moderators are held, `gsca.rs` is another way to find weights, `fit.rs` is model fit, `bootstrap.rs` the samples. Each method that
  builds on PLS-SEM has a file: `predict.rs`, `groups.rs` (permutation, MICOM and
  MGA), `ipma.rs`, `fimix.rs`, `pos.rs`, `tetrads.rs`, `components.rs`, `copula.rs`
  and `blindfold.rs`. `process.rs` is mediation and moderation with regressions
  instead. No interface code.
- Methods on data alone are in `crates/stats`, too: `table.rs` reads variables into
  columns and turns categories into dummies, `linear.rs`, `logistic.rs`,
  `necessity.rs`, `describe.rs`, `crosstab.rs`, `correlate.rs`, `means.rs` (t-tests),
  `anova.rs`, `repeated.rs` (measures of the same rows), `factors.rs`,
  `reliability.rs`, `panel.rs`. `ranks.rs` has the rank tests and adjusts p values,
  `chance.rs` the distributions.
- `crates/stats/src/cb/`: CB-SEM. `layout.rs` turns a model into matrices of
  numbers, `start.rs` says where to begin, `solve.rs` finds the numbers closest to
  the data, `weigh.rs` says how much each covariance counts for an estimator, and
  `core.rs` how sure the numbers are. `fit.rs` is the fit indices, `results.rs` all
  that is derived, `again.rs` the bootstrap. `product.rs` is about moderators,
  `alike.rs` about what groups share, `versus.rs` about invariance and comparing
  two models. It follows lavaan's conventions.
- `crates/report`: results as sections of tables and charts, with SmartPLS's
  limits for colours (`Rule`). `pls.rs`, `cbsem.rs`, `predict.rs`, `groups.rs`,
  `segments.rs`, `more.rs`, `process.rs`, `together.rs` (several groups or models of CB-SEM),
  `basics.rs` (descriptions, frequencies, crosstabs, correlations, t-tests), `variance.rs`,
  `regression.rs`, `panel.rs`, `factors.rs` and `necessity.rs` write them from what `parts.rs`
  offers. `chart.rs` draws every chart once for the app, Excel and HTML. The app, Excel and HTML all show these.
  `copied.rs` writes a table for the clipboard, so that Word and Excel paste it as one.
  `beside.rs` puts the results of several groups, or several results, side by side, and
  `arrange.rs` sorts and filters a table and hides its columns.
- `crates/app`: the app. `command.rs` and `commands/` are what it can do,
  `app.rs` its state, `project.rs` projects on disk and undo, `tabs.rs` what is
  open, `board.rs` how an open model is shown, `image.rs` models as image files,
  `results.rs` calculating and which results are open, `analysis.rs` the methods
  that build on a model, `together.rs` those with several groups or models of
  CB-SEM, `stages.rs` what goes from results into the data or becomes a model, `jobs.rs` work in the
  background, `clipboard.rs` where copied tables go (not the computer's in tests),
  `window.rs` its window, `menu_bar.rs` the Mac's menus (`MENUS` in `view/actions.rs`), `control/` how AI uses it.
- `crates/app/src/procedures/`: methods that need data but no model. Each describes
  itself as a `Procedure`, and its command, window, menu entry and results come from
  that. A new one needs that, a `Dialog` of the same name, a place in `OFFERS` and
  in `ANALYZE` in `view/actions.rs`, and its screens in the tests.
- `crates/app/src/view/`: the screens. `mod.rs` arranges them, `actions.rs` lists
  the buttons of the toolbar and search, `dialogs/` are the pop-ups. `tab_row.rs` is
  the row of open tabs, `canvas.rs` the model's canvas, `moves.rs` its geometry, tested on its own, and
  `results.rs` the pages of results.
- `examples/`: a simulated survey and a simulated panel whose right results are
  known, to check with.
- `scripts/test-*` make the files and right results that tests compare with.
  `test-pls` needs R with seminr and cSEM, `test-yes-no` with seminr and lavaan, `test-pls-more` also seminrExtras,
  `test-cbsem` R with lavaan, and `test-cbsem-more` also semTools.
  `test-regression` needs car, lmtest and sandwich, `test-process` sandwich,
  `test-necessity` NCA, `test-gsca` gesca and cSEM, `test-basics` nortest,
  effectsize, car and psych, `test-variance` car, emmeans and afex, `test-factors`
  psych and GPArotation, and `test-panel` plm. R may run on the Mac.
- `refs/` (git-ignored): Mapache, GridCraft and the SmartPLS docs, to read.

## AI can do everything a person can
- Each action is a command in `commands/`, and its button runs that command
  (`App::ask`). Add the command first. Its description and the notes on its
  arguments are all that AI knows about it, so say what it does and when to use it.
- Each control has a name in words. The kit's functions ask for one. Text that is
  painted by hand needs `ui::names::name_text`.
- Add each new screen to `SCREENS` in `crates/app/tests/screens.rs`. The tests
  fail if a control on it has no name.
- "Let AI use windows I open" stays the person's alone: no command, and AI's
  presses on it are refused.
- MCP owns the standard output of `mimamsa mcp`. Notes go through `log`.

## Data and projects
- Anything that goes through many answers runs with `App::start`, never in the
  window's own thread. Results must not depend on the number of threads. Jobs
  share threads that the window doesn't use, or it would wait for them.
- Data files are written once and never changed; `project.json` says which are
  used. The person's own files are only read.
- Results keep the model and settings they were made with. Calculating again adds
  new ones, and isn't a step that undo takes back.
- `RUST_LOG=mimamsa=trace` shows how long each frame took.

## Interface
- Use the kit instead of egui's own widgets; `tests/conventions.rs` checks it.
- A control in a settings row needs a width of its own. One that is cut to its
  room shrinks in every frame.
- Nothing that asks egui something, such as `response.clicked()`, belongs inside
  `ui.data_mut(|d| …)`, `ui.input(|i| …)` and the like. Both take the same lock, and
  the window freezes for good.
- Commands don't go through what is drawn. Test what the mouse does in
  `crates/app/tests/hands.rs`.
- Icons are Lucide names. `scripts/icon-font` explains why they were moved.
- Text is short, plain and in sentence case. Say what went wrong and what to do.
