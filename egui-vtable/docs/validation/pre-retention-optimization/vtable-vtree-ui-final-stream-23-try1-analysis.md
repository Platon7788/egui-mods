# Парный разбор benchmark

CPU ratio = candidate/baseline per repetition mean; report median of paired ratios. Control noise = nearest-rank p95(abs(control ratio - 1)). Bounds = median ratio * (1 +/- noise), lower clamped at 0. A win requires upper < 1; regression requires lower > 1; otherwise unresolved. Heuristic, NOT confidence interval/significance test.

Ratio < 1 означает меньшую CPU стоимость candidate. Verdict — консервативная конвенция по control, не статистическая значимость.

| Scene | Median CPU ratio | Control noise p95 | Verdict | Bytes ratio |
|---|---:|---:|---|---:|
| c1000000-b8333-unfocused-short | 0.024696 | 0.048879 | win_outside_control_noise | 0.006747 |

CPU значения (ns):

| Scene | Baseline mean | Candidate mean | Baseline p50/p95/p99 | Candidate p50/p95/p99 |
|---|---:|---:|---|---|
| c1000000-b8333-unfocused-short | 18202045.3 | 456535.2 | 18126800.0/19839400.0/20914300.0 | 433200.0/635700.0/756800.0 |

Allocation traffic (среднее на кадр, отдельные проходы):

| Scene | Calls baseline/candidate | Calls ratio | Requested bytes baseline/candidate | Bytes ratio |
|---|---:|---:|---:|---:|
| c1000000-b8333-unfocused-short | 704.2/700.2 | 0.994320 | 24163376.0/163036.0 | 0.006747 |

Ограничения:

- stream quantiles pool individual frames across repetitions; not independent-trial significance estimates
- gross requested allocation traffic is not retained heap/RSS
- metadata validity is checked; finite compiler observation cannot exclude every transient competing workload
- no achieved rows/s, global FPS or universal performance conclusion
- stream metadata explicitly certifies initial/final binary stability
