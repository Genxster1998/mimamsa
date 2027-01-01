# Mimamsa

A free, native desktop app for statistics in social science. It starts with
what SmartPLS does, PLS-SEM and CB-SEM, and then grows to cover methods from
SPSS and Stata.

It is written in Rust with [egui](https://github.com/emilk/egui). **It is young:**
it does nearly all that SmartPLS does for PLS-SEM and CB-SEM, and the everyday
methods of SPSS and Stata.
[docs/plan.md](docs/plan.md) says what comes next.

## What it can do now

- **Open data:** CSV and text files, Excel (`.xlsx`, `.xls`, `.xlsb`),
  OpenDocument sheets, SPSS, Stata, and correlation or covariance matrices.
- **Browse millions of rows:** scrolling, sorting and filtering stay smooth with
  5 million rows.
- **Describe it:** scales, labels, missing values, statistics, charts and
  correlations.
- **Prepare it:** groups, and new variables that are reversed, recoded,
  combined, calculated with a fixed number or made into dummies. Changes to a project can be undone.
- **Export it** as CSV.
- **Draw models** for PLS-SEM and CB-SEM: drag variables onto the canvas, connect
  constructs, and add moderators and quadratic effects. Constructs can be
  reflective or formative. The app lists what is still missing, and arranges the
  model tidily.
- **Calculate PLS-SEM:** PLS and consistent PLS, with path, factor or PCA
  weighting, or generalized structured component analysis (GSCA) instead. It gives
  direct, indirect and total effects, simple slopes, conditional indirect effects
  and the index of moderated mediation, reliability, AVE, HTMT, Fornell-Larcker,
  congruence, VIF, R², f² and model fit, in SmartPLS's colours.
- **Predict:** PLSpredict and CVPAT say how well a model predicts people it wasn't
  estimated from, and which of two models is the better one. Constructs are
  predicted from their earliest or their direct antecedents.
- **Go through several groups at once:** most methods calculate each group by
  itself, and show the results side by side or one group at a time.
- **Compare groups:** permutation test with measurement invariance (MICOM), and
  multigroup analysis (PLS-MGA, parametric and Welch-Satterthwaite).
- **Find segments** that nobody knew of, with FIMIX-PLS and PLS-POS, and save them
  as groups.
- **Go further with PLS-SEM:** importance-performance maps, higher-order constructs
  with repeated indicators or two stages, Gaussian copulas, tetrad analysis
  (CTA-PLS), principal components, survey weights, the sample size that paths
  need, and blindfolding.
- **Calculate CB-SEM** for a whole model or only its measurement (CFA). It gives
  all effects with standard errors, chi-square, CFI, TLI, RMSEA, SRMR and other
  fit indices, modification indices, residuals, reliability and validity. Numbers
  can be fixed or estimated as equal, errors can covary, means can be part of the
  model, and constructs can moderate paths.
- **Choose how it is estimated:** ML, MLR, MLM, MLMV, MLMVS, GLS, WLS, DWLS or
  ULS.
- **Compare with CB-SEM:** measurement invariance step by step, also partial,
  several groups in one model, and two models by their fit.
- **Bootstrap both:** percentile, bias-corrected or studentized intervals, and
  the Bollen-Stine test for CB-SEM. 10,000 samples of a survey of 500 take about
  a second.
- **Mediation and moderation with regressions,** as with PROCESS, for any model you
  draw: conditional and indirect effects, regions of significance
  (Johnson-Neyman) and the index of moderated mediation, all bootstrapped.
- **Describe and compare:** descriptive statistics with tests of a normal
  distribution, frequencies, crosstabs (chi², Fisher, Cramér's V, kappa),
  correlations with tests, t-tests, analyses of variance and covariance with
  comparisons two by two, and repeated measures. Each comes with its effect sizes
  and with the rank test for the same question.
- **Find factors:** exploratory factor analysis and principal components with
  parallel analysis and five rotations, reliability (alpha, omega) and agreement of
  raters (ICC).
- **Follow people or companies over time:** panel regressions with fixed effects,
  random effects or first differences, clustered standard errors, and the tests
  that help to choose.
- **Explain with regressions:** linear regression with robust standard errors,
  categories, Gaussian copulas and checks of the residuals, regression
  bootstrapping, logistic regression with ROC curves, and necessary conditions
  (NCA) with bottleneck tables. A linear regression can become a PLS-SEM or CB-SEM
  model, to go on from there.
- **Export models** as PNG, SVG or PDF, and **results** as Excel or HTML.
- **Sort and filter tables of results,** hide their columns, and put two or more results
  side by side to see what a change to a model did.
- **Copy any table of results,** or a part of it, and paste it into Word or Excel as
  a table.
- **Use the scores:** add the scores of constructs or factors to your data as new
  variables, or the predictions and residuals of a regression.

**Open the example** on the start screen is a good first try. Projects are
folders in `Mimamsa` in your home folder; Settings can change that. Your own
files are only ever read.

## Let AI use it

Every action in the app is also a command for AI apps, over
[MCP](https://modelcontextprotocol.io). To connect Claude Code, run this once:

```sh
claude mcp add mimamsa -- /Applications/Mimamsa.app/Contents/MacOS/mimamsa mcp
```

Settings in the app shows the same command with the right path, and the
settings for other AI apps. AI opens a Mimamsa window of its own. To let it use
a window you opened, turn on **Let AI use windows I open** in Settings.

| Command | What it does |
| --- | --- |
| `mimamsa` | opens the app |
| `mimamsa mcp` | lets an AI app use Mimamsa, in a window you can watch |
| `mimamsa mcp --no-window` | the same, without any window |
| `mimamsa commands` | lists everything AI can have it do, as JSON |

## Are the numbers right?

The tests compare them with R: estimates with
[seminr](https://github.com/sem-in-r/seminr), model fit with
[cSEM](https://github.com/FloSchuberth/cSEM). They agree to 6 decimals or more.
Predictions, group tests, importance and performance, tetrads and other methods
are compared with these packages too, or with their formulas worked out in R.
CB-SEM is compared with [lavaan](https://lavaan.ugent.be), and with
[semTools](https://github.com/simsem/semTools) for moderation. It agrees to 4
decimals or more. Everything that needs no model is compared with R's own functions
and with packages such as car, emmeans, afex, psych, plm and NCA, to 6 decimals or
more. Bootstrapping draws by chance, so its standard errors and
intervals agree within what chance allows. The same seed always gives the same results.

## Build it

With Rust 1.95 or later: `cargo run --release -p mimamsa`. On Linux it also
needs the development packages listed in
[the checks](.github/workflows/checks.yml).

This project's own Macs never compile it. [CLAUDE.md](CLAUDE.md) says how it is
built on a Linux workstation instead, and `scripts/rustc-guard` enforces it: to
compile on a Mac of yours, remove the `rustc-wrapper` line from
`.cargo/config.toml`.

## Licence

GPL-3.0-or-later. [NOTICE.md](NOTICE.md) credits the work of others in it.
