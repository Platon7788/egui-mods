# Парный разбор benchmark

CPU ratio = candidate/baseline per repetition mean; report median of paired ratios. Control noise = nearest-rank p95(abs(control ratio - 1)). Bounds = median ratio * (1 +/- noise), lower clamped at 0. A win requires upper < 1; regression requires lower > 1; otherwise unresolved. Heuristic, NOT confidence interval/significance test.

Ratio < 1 означает меньшую CPU стоимость candidate. Verdict — консервативная конвенция по control, не статистическая значимость.

| Scene | Median CPU ratio | Control noise p95 | Verdict | Bytes ratio |
|---|---:|---:|---|---:|
| unfocused-tree-short | 1.171022 | 0.184593 | unresolved_within_control_noise | 1.000000 |

CPU значения (ns):

| Scene | Baseline mean | Candidate mean | Baseline p50/p95/p99 | Candidate p50/p95/p99 |
|---|---:|---:|---|---|
| unfocused-tree-short | 22390.3 | 25858.1 | n/a (repetition means) | n/a (repetition means) |

Allocation traffic (среднее на кадр, отдельные проходы):

| Scene | Calls baseline/candidate | Calls ratio | Requested bytes baseline/candidate | Bytes ratio |
|---|---:|---:|---:|---:|
| unfocused-tree-short | 122.0/122.0 | 1.000000 | 20598.0/20598.0 | 1.000000 |

Ограничения:

- ordinary CPU values are repetition averages, not individual-frame tails
- gross requested allocation traffic is not retained heap/RSS
- metadata validity is checked; finite compiler observation cannot exclude every transient competing workload
- no achieved rows/s, global FPS or universal performance conclusion
- ordinary metadata certifies initial/final binary stability
