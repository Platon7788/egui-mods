# Парный разбор benchmark

CPU ratio = candidate/baseline per repetition mean; report median of paired ratios. Control noise = nearest-rank p95(abs(control ratio - 1)). Bounds = median ratio * (1 +/- noise), lower clamped at 0. A win requires upper < 1; regression requires lower > 1; otherwise unresolved. Heuristic, NOT confidence interval/significance test.

Ratio < 1 означает меньшую CPU стоимость candidate. Verdict — консервативная конвенция по control, не статистическая значимость.

| Scene | Median CPU ratio | Control noise p95 | Verdict | Bytes ratio |
|---|---:|---:|---|---:|
| tree-r10000-g3-b100 | 5.419681 | 0.316116 | regression_outside_control_noise | 5.214178 |

CPU значения (ns):

| Scene | Baseline mean | Candidate mean | Baseline p50/p95/p99 | Candidate p50/p95/p99 |
|---|---:|---:|---|---|
| tree-r10000-g3-b100 | 284364.1 | 1463600.8 | 247900.0/443000.0/651300.0 | 1410500.0/1789200.0/2435200.0 |

Allocation traffic (среднее на кадр, отдельные проходы):

| Scene | Calls baseline/candidate | Calls ratio | Requested bytes baseline/candidate | Bytes ratio |
|---|---:|---:|---:|---:|
| tree-r10000-g3-b100 | 482.0/640.0 | 1.327801 | 27790.0/144902.0 | 5.214178 |

Ограничения:

- stream quantiles pool individual frames across repetitions; not independent-trial significance estimates
- gross requested allocation traffic is not retained heap/RSS
- metadata validity is checked; finite compiler observation cannot exclude every transient competing workload
- no achieved rows/s, global FPS or universal performance conclusion
- stream metadata explicitly certifies initial/final binary stability
