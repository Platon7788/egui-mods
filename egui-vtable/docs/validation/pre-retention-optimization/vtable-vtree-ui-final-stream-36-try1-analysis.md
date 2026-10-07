# Парный разбор benchmark

CPU ratio = candidate/baseline per repetition mean; report median of paired ratios. Control noise = nearest-rank p95(abs(control ratio - 1)). Bounds = median ratio * (1 +/- noise), lower clamped at 0. A win requires upper < 1; regression requires lower > 1; otherwise unresolved. Heuristic, NOT confidence interval/significance test.

Ratio < 1 означает меньшую CPU стоимость candidate. Verdict — консервативная конвенция по control, не статистическая значимость.

| Scene | Median CPU ratio | Control noise p95 | Verdict | Bytes ratio |
|---|---:|---:|---|---:|
| tree-r100000-g1-b100 | 8.495453 | 0.131015 | regression_outside_control_noise | 43.947568 |

CPU значения (ns):

| Scene | Baseline mean | Candidate mean | Baseline p50/p95/p99 | Candidate p50/p95/p99 |
|---|---:|---:|---|---|
| tree-r100000-g1-b100 | 969779.7 | 8283214.1 | 968500.0/1136200.0/1530000.0 | 8414600.0/9427200.0/9660900.0 |

Allocation traffic (среднее на кадр, отдельные проходы):

| Scene | Calls baseline/candidate | Calls ratio | Requested bytes baseline/candidate | Bytes ratio |
|---|---:|---:|---:|---:|
| tree-r100000-g1-b100 | 274.0/410.0 | 1.496350 | 18958.0/833158.0 | 43.947568 |

Ограничения:

- stream quantiles pool individual frames across repetitions; not independent-trial significance estimates
- gross requested allocation traffic is not retained heap/RSS
- metadata validity is checked; finite compiler observation cannot exclude every transient competing workload
- no achieved rows/s, global FPS or universal performance conclusion
- stream metadata explicitly certifies initial/final binary stability
