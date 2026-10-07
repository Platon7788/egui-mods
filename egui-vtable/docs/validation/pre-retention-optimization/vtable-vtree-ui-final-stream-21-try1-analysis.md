# Парный разбор benchmark

CPU ratio = candidate/baseline per repetition mean; report median of paired ratios. Control noise = nearest-rank p95(abs(control ratio - 1)). Bounds = median ratio * (1 +/- noise), lower clamped at 0. A win requires upper < 1; regression requires lower > 1; otherwise unresolved. Heuristic, NOT confidence interval/significance test.

Ratio < 1 означает меньшую CPU стоимость candidate. Verdict — консервативная конвенция по control, не статистическая значимость.

| Scene | Median CPU ratio | Control noise p95 | Verdict | Bytes ratio |
|---|---:|---:|---|---:|
| c1000000-b1667-unfocused-short | 0.013309 | 0.146754 | win_outside_control_noise | 0.006644 |

CPU значения (ns):

| Scene | Baseline mean | Candidate mean | Baseline p50/p95/p99 | Candidate p50/p95/p99 |
|---|---:|---:|---|---|
| c1000000-b1667-unfocused-short | 17523143.0 | 229218.8 | 17540100.0/18863500.0/20011600.0 | 206200.0/370900.0/484300.0 |

Allocation traffic (среднее на кадр, отдельные проходы):

| Scene | Calls baseline/candidate | Calls ratio | Requested bytes baseline/candidate | Bytes ratio |
|---|---:|---:|---:|---:|
| c1000000-b1667-unfocused-short | 704.2/700.2 | 0.994320 | 24160856.0/160516.0 | 0.006644 |

Ограничения:

- stream quantiles pool individual frames across repetitions; not independent-trial significance estimates
- gross requested allocation traffic is not retained heap/RSS
- metadata validity is checked; finite compiler observation cannot exclude every transient competing workload
- no achieved rows/s, global FPS or universal performance conclusion
- stream metadata explicitly certifies initial/final binary stability
