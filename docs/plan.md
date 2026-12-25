# Mimamsa: a free, native alternative to SmartPLS

A fast Rust and egui desktop app that works like SmartPLS for PLS-SEM and CB-SEM, then grows to cover SPSS and Stata methods.

## What we reuse
- **[Mapache](https://github.com/oxcar/mapache):** its UI kit, command search, undo history and canvas handling.
- **[GridCraft](https://github.com/storytold/gridcraft)** (ArtCraft's sheets app): its grid drawing, selection and keyboard handling. We skip its storage and Excel reader; its own notes say 100 MB files fail to open.
- **R packages `seminr`, `seminrExtras`, `cSEM` and `lavaan`:** formulas, sample data and expected results. `seminr` passes CB-SEM to `lavaan`, so we write that engine ourselves in Rust.
- **Charts:** `egui_plot` on screen, [ruviz](https://github.com/Ameyanagi/ruviz) for PNG, SVG and PDF export. [charton](https://github.com/wangjiawen2013/charton) waits for a later chart builder.

## Speed with millions of rows
Measured on this Mac with generated data:
- **CSV:** Polars loaded 5M rows × 24 columns in 0.33 s.
- **Excel:** `calamine` read 1M rows × 20 columns of numbers in 2.5 s.
- **Reopening:** large imports are saved once in Arrow format, which reopened in under 10 ms.
- **Scrolling:** we write our own table widget. In my test it needed 0.34 ms of CPU per frame at 10M rows. egui's built-in scrolling, which `egui_table` also uses, gets stuck near 1M rows.
- **Analysis:** 10,000 bootstrap runs took 0.8 s on 10,000 rows and would take about 83 s on 1M. That was a simplified model, so the full version will be slower.
- **No freezing:** loading, sorting, filtering and analysis run in the background. Long jobs show progress and can be cancelled.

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
- **Mac app:** also built on the workstation, the way your FinderOpenWith project does it, with the Apple SDK already installed there. I copy only the finished app to your Mac and sign it here.
- Build files stay on its `opt` drive (30 GB free) in `build/mimamsa`, using a copy of your `cargo-on-opt` script.
- **GitHub Actions:** the backup for when the workstation is off, and a second check on real Apple tools. The free plan covers [$12 of build time a month](https://docs.github.com/en/billing/concepts/product-billing/github-actions), roughly 30 Mac builds.

## Stages
1. **Base:** create the private repo with `gh`, set up the workstation and GitHub Actions, clone Mapache and GridCraft into an ignored `refs/` folder, and move Mapache's UI kit to egui 0.38. Add the command list and the AI connection. Done when the app opens an empty window here and AI can control it.
2. **Data:** import CSV, TXT, Excel, SPSS, Stata and covariance matrices. Add scale types, missing values, groups and derived indicators. Done when 5M rows scroll, sort and filter smoothly.
3. **Model editor:** project explorer, drag indicators onto the canvas, connect constructs, reflective or formative, moderators, alignment, undo and image export.
4. **PLS-SEM core:** PLS, consistent PLS, bootstrapping, reliability, validity, model fit, mediation and moderation. Reports use SmartPLS's colour rules and export to Excel and HTML. This is the first usable version.
5. **CB-SEM core:** maximum likelihood, CFA, fit indices, constraints, mean structure, modification indices and bootstrapping.
6. **Rest of PLS-SEM:** PLSpredict, CVPAT, MICOM, MGA, permutation, IPMA, FIMIX, PLS-POS, CTA-PLS, higher-order and nonlinear models, model comparison, Gaussian copulas, weighted PLS, PCA, blindfolding and power analysis.
7. **Rest of CB-SEM:** the other eight estimators (MLM, MLMV, MLMVS, MLR, GLS, ULS, DWLS, WLS), multigroup analysis, invariance, model comparison and moderation.
8. **Beyond:** SmartPLS's regression, PROCESS, NCA and GSCA. Then descriptives, t-tests, ANOVA, nonparametric tests, factor analysis and panel models.

Each stage also adds its commands for AI.

Rough working time for me: about 4 hours for stages 1 to 5 and 4 more for 6 and 7, plus your reviews. It takes longer if the workstation is off, because GitHub's machines are slower.

## Checking the results
- Tests on the workstation compare our numbers with saved R results: PLS-SEM to 6 decimals, CB-SEM to 4. R itself runs on this Mac, and its packages are already here except `seminrExtras`, which I'd install for stage 6.
- I found no blindfolding or Gaussian copulas in those packages, so I'd check these two against published examples.
- After each stage I run the Mac app here, check every screen, repeat the main steps through the AI connection, and show you before moving on.

## Your call
I'll go with these unless you comment:
- **Licence:** GPL-3.0, because we reuse Mapache and `seminr` code. MIT or Apache would mean writing those parts from scratch.
- **"Identical":** the same views, steps, defaults and result tables, with our own name, icons and wording. [SmartPLS's terms](https://smartpls.com/terms/) bar decompiling it or publishing its screenshots, so I work from its [public docs](https://www.smartpls.com/documentation/algorithms-and-techniques/).
- **Platforms:** macOS first, with Linux built and tested along the way on the workstation. Windows follows after stage 5.
- **GitHub:** the private repo is `mimamsa` under your active `gh` account, `Genxster1998`. Making it public later would make builds free.
