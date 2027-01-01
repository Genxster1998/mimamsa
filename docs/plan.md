# Mimamsa: a free, native alternative to SmartPLS

A fast Rust and egui desktop app that works like SmartPLS for PLS-SEM and CB-SEM, then grows to cover SPSS and Stata methods.

## What we reuse
- **[Mapache](https://github.com/oxcar/mapache):** its UI kit, command search, undo history and canvas handling.
- **[GridCraft](https://github.com/storytold/gridcraft)** (ArtCraft's sheets app): its grid drawing, selection and keyboard handling. We skip its storage and Excel reader; its own notes say 100 MB files fail to open.
- **R packages `seminr`, `seminrExtras`, `cSEM` and `lavaan`:** formulas, sample data and expected results. `seminr` passes CB-SEM to `lavaan`, so we write that engine ourselves in Rust.
- **Charts:** our own small ones in reports, so that the app, Excel and HTML show the same. [ruviz](https://github.com/Ameyanagi/ruviz) and [charton](https://github.com/wangjiawen2013/charton) wait for a later chart builder.

## Speed with millions of rows
Measured on this Mac in the finished stage 2, with 5M rows × 24 columns (354 MB):
- **CSV:** our own reader, importing and saving in 0.25 to 0.36 s. It replaces Polars, which I had planned: it is as fast, much smaller, and tells you what it left out.
- **Excel:** `calamine` read 1M rows × 20 columns of numbers in 2.5 s in an early test.
- **Reopening:** imports are saved once in Arrow format, and the project reopened in 5 to 15 ms.
- **Scrolling:** our own table widget. A frame takes 0.3 ms of work, and the slowest took 3.6 ms; a 120 Hz screen allows 8.3 ms. egui's built-in scrolling, which `egui_table` also uses, gets stuck near 1M rows.
- **Sorting and filtering:** a filter took 5 ms, a sort 31 to 65 ms, all correlations 0.2 s.
- **Memory:** about 400 MB with that data open.
- **Analysis:** measured on the workstation in the finished stage 4, with 1M rows × 20 indicators. A PLS-SEM model takes 0.03 s and 1,000 bootstrap runs 2.8 s, so 10,000 would take about half a minute. In stage 5, a CB-SEM model with 24 indicators takes 0.14 s and 500 bootstrap runs 2 s. In stage 6, PLSpredict with 10 × 10 folds takes 0.6 s, 1,000 permutations 5.8 s and a multigroup analysis with 1,000 samples 2.8 s. In stage 7, the other CB-SEM estimators take up to 1.5 s.
- **No freezing:** loading, sorting, filtering and analysis run in the background. Long jobs show progress and can be cancelled.

## The main window
Arranged like VS Code, with Mapache's look:
- **Icon strip** on the far left: Projects, Data, Models and Results, with Settings at the bottom. Clicking the one that is open folds its sidebar away.
- **Left sidebar:** what the strip has chosen, such as all projects, or the open project's data and variables.
- **Right sidebar:** details and settings of whatever is selected.
- Both sidebars fold away and can be made wider. The app remembers how you left them.
- **Toolbar** on top, full of icons: import, export, undo, filter, sort, groups and new variables. Pointing at one shows its name and shortcut. The search field in the middle finds any command, data or variable.
- **Middle:** a tab for each thing you have open.
- **Status bar** at the bottom: project, number of rows, what is selected, running jobs with Cancel, and whether AI is connected.
- **Pop-up windows** for dialogs, as in Mapache: you can move them, have several open and keep working behind them. Only questions like "Delete this project?" have to be answered first.
- **Dense spacing:** small rows and narrow margins, so that more data fits.
- AI can switch views, fold the sidebars and open the pop-ups too.

## Code layout
- Six crates: `data`, `model`, `stats`, `report`, `ui` and `app`. `stats` has no interface code, so each method can be tested on its own.
- Each method describes its settings and result tables. The app builds the dialog, report and export from that, so new methods plug in the same way.

## AI can run the whole app
- Every action is a named command with clear inputs and results: import data, draw a model, run an analysis, read a result table. Buttons, menus and AI all use the same commands, so AI can do anything you can.
- `mimamsa mcp` connects Claude and other AI apps through MCP, the standard way AI apps control other programs. It works in an open window while you watch, or with no window at all.
- AI can also read the screen as text, press any control by its fixed name and take a picture. Tests fail if a control has no name.
- AI can start its own window at any time. It can join a window you opened only after you allow that in Settings, and the window shows when AI is connected.

## Building: your workstation first, never your Mac
- Nothing compiles on your Mac, not even quick checks. A rule in the project blocks local `cargo` builds, so later sessions can't forget.
- **Workstation** (i5-12400F with 12 threads, 32 GB RAM): all everyday work, meaning compiling, tests, million-row file tests and pictures of each screen.
- **Mac app:** also built on the workstation, with the Apple SDK already installed there. I copy only the finished app to your Mac and sign it here.
- It builds in memory, in `/tmp`, which takes about 5 GB and wears out no drive. Only downloaded packages stay on its `opt` drive.
- **GitHub Actions:** checks each push to `main` and builds the Mac app with real Apple tools. This is free once the repo is public.

## Stages
1. **Base:** create the private repo with `gh`, set up the workstation and GitHub Actions, clone Mapache and GridCraft into an ignored `refs/` folder, and move Mapache's UI kit to egui 0.38. Add the command list and the AI connection. Done when the app opens an empty window here and AI can control it. **Built.**
2. **Data and the main window:** build the window described above. Import CSV, TXT, Excel, SPSS, Stata and covariance matrices. Add scale types, missing values, groups and derived indicators. Done when 5M rows scroll, sort and filter smoothly. **Built.**
3. **Model editor:** models in the left sidebar, drag indicators onto the canvas, connect constructs, reflective or formative, moderators, alignment, undo and image export. **Built.**
4. **PLS-SEM core:** PLS, consistent PLS, bootstrapping, reliability, validity, model fit, mediation and moderation. Reports use SmartPLS's colour rules and export to Excel and HTML. This is the first usable version. **Built.**
5. **CB-SEM core:** maximum likelihood, CFA, fit indices, constraints, mean structure, modification indices and bootstrapping. **Built.**
6. **Rest of PLS-SEM:** PLSpredict, CVPAT, MICOM, MGA, permutation, IPMA, FIMIX, PLS-POS, CTA-PLS, higher-order and nonlinear models, model comparison, Gaussian copulas, weighted PLS, PCA, blindfolding and power analysis. **Built.**
7. **Rest of CB-SEM:** the other eight estimators (MLM, MLMV, MLMVS, MLR, GLS, ULS, DWLS, WLS), multigroup analysis, invariance, model comparison and moderation. **Built.**
8. **Beyond:** SmartPLS's regression, PROCESS, NCA and GSCA. Then descriptives, t-tests, ANOVA, nonparametric tests, factor analysis and panel models. **Built.**

### After stage 8
In this order:
1. Done. **Status bar and Mac menus:** what matters about what is open, and every action in a menu.
2. Done. **Calculations:** simple slopes at 0 and 1 for yes/no moderators, and GSCA with moderators checked against R.
3. Done. **Result tables:** sort, filter and hide columns, and compare two results side by side.
4. **Model styling:** colours, shapes, line styles, movable labels, highlighted paths, formatted notes and pictures.
5. **Charts** that can be customized.
6. **Ideas and libraries from elsewhere**, only once all of the above is done: what to take over from [henad](https://github.com/micfong-z/henad), and a wide search of the internet for Rust and egui libraries that help.

Not for now: Windows, colour-blind themes, other languages, and opening SmartPLS projects.

Each stage also adds its commands for AI.

Rough working time for me: about 4 hours for stages 1 to 5 and 4 more for 6 and 7, plus your reviews. It takes longer if the workstation is off, because GitHub's machines are slower.

## Checking the results
- Tests on the workstation compare our numbers with saved R results: PLS-SEM to 6 decimals, CB-SEM to 4. R itself runs on this Mac, and its packages are already here except `seminrExtras`, which I'd install for stage 6.
- I found no blindfolding or Gaussian copulas in those packages, so I'd check these two against published examples.
- After each stage I run the Mac app here, check every screen, repeat the main steps through the AI connection, and show you before moving on.

## Your call
I'll go with these unless you comment:
- **Licence:** GPL-3.0, because we reuse Mapache and `seminr` code. MIT or Apache would mean writing those parts from scratch.
- **"Identical":** the same steps, defaults and result tables, in the main window described above and with our own name, icons and wording. [SmartPLS's terms](https://smartpls.com/terms/) bar decompiling it or publishing its screenshots, so I work from its [public docs](https://www.smartpls.com/documentation/algorithms-and-techniques/).
- **Platforms:** macOS first, with Linux built and tested along the way on the workstation. Windows comes after stage 8.
- **GitHub:** the repo is `mimamsa` under your active `gh` account, `Genxster1998`. You chose to make it public.
