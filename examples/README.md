# Simulated survey

`simulated-survey.csv` holds 500 customers' answers to 20 questions about a
company. **It is made up: nobody answered it.** That way the true results are
known, and an analysis or a program can be checked against them.

## Columns

Answers go from 1 (strongly disagree) to 7 (strongly agree). 46 of the 10,000
are blank, at random.

| Column | What it is |
| --- | --- |
| `id` | Row number |
| `customer` | 1 new, 2 returning |
| `region` | 1 to 4, affects nothing |
| `age` | In years, affects nothing |
| `QUAL1` to `QUAL4` | **Service quality:** helpful staff, on time, solves problems quickly, reliable |
| `PRICE1` to `PRICE3` | **Fair prices:** fair, good value, no hidden costs |
| `TRUST1` to `TRUST3` | **Trust:** keeps its promises, is honest, keeps my data safe |
| `SAT1` to `SAT3` | **Satisfaction:** satisfied overall, meets my expectations, was a good choice |
| `SWITCH1` to `SWITCH3` | **Switching costs:** leaving takes effort, costs money, loses benefits |
| `LOY1` to `LOY4` | **Loyalty:** will buy again, recommend it, first choice, would stay if prices rose |

## Model

The app's example comes with this model, drawn as **Loyalty**. All six
constructs are reflective.

- `QUAL` → `TRUST`
- `QUAL`, `PRICE`, `TRUST` → `SAT`
- `SAT`, `TRUST`, `SWITCH` → `LOY`

## What should come out

Standardised effects:

| Effect | True | CB-SEM | PLS-SEM |
| --- | --- | --- | --- |
| `QUAL` → `TRUST` | 0.55 | 0.564 | 0.492 |
| `QUAL` → `SAT` | 0.30 | 0.337 | 0.329 |
| `PRICE` → `SAT` | 0.25 | 0.290 | 0.270 |
| `TRUST` → `SAT` | 0.35 | 0.344 | 0.315 |
| `SAT` → `LOY` | 0.475 | 0.460 | 0.401 |
| `TRUST` → `LOY` | 0.20 | 0.186 | 0.190 |
| `SWITCH` → `LOY` | 0.30 | 0.359 | 0.303 |
| R² of `LOY` | | 0.446 | 0.351 |

CB-SEM is lavaan 0.7.3 with `missing = "ml"`: χ² 161.6 with 160 degrees of
freedom, p 0.449, CFI 1.000, RMSEA 0.004, SRMR 0.026. PLS-SEM is seminr 2.6.0
with path weighting and blanks replaced by the mean. It tends to find smaller
effects, because its scores include the answers' measurement error.

There is more in it for later steps:

- **Group difference:** `SAT` → `LOY` is 0.30 for new customers and 0.65 for
  returning ones. CB-SEM finds 0.28 and 0.64, PLS-SEM 0.23 and 0.57.
- **Moderation:** switching costs weaken the effect of satisfaction.
  `SAT` x `SWITCH` → `LOY` is -0.15. PLS-SEM finds -0.158 (two-stage).
- **A weak question:** `LOY4` has a loading of 0.50. CB-SEM finds 0.53 and
  PLS-SEM 0.66, under the usual limit of 0.70. The others are 0.74 to 0.90.

## Make it again, or bigger

```sh
scripts/simulate-survey > examples/simulated-survey.csv
scripts/simulate-survey 1000000 > survey.csv
```
