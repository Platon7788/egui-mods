# Итоговые измерения, 2026-10-07

Исходники, конфигурация и gates: checks *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)*. Raw CSV, metadata, summaries и SHA-256: inventory *(артефакт удалён на этапе 2 аудита 2026-10-12; см. историю репозитория)*.

CPU ratio — candidate/baseline; меньше 1 означает меньшую стоимость. Control noise и verdict рассчитаны по заранее выбранной консервативной эвристике, не по доверительному интервалу. Каждый streaming scene имеет свой control в отдельном quiet window.

## Обычный renderer: frozen widgets/current

{'unresolved_within_control_noise': 5, 'win_outside_control_noise': 4, 'regression_outside_control_noise': 3}

| Scene | CPU ratio | Control noise | Baseline/candidate mean, µs | Bytes ratio | Verdict |
|---|---:|---:|---:|---:|---|
| unfocused-table-short | 1.1177 | 0.2237 | 22.63/25.43 | 1.0000 | unresolved_within_control_noise |
| unfocused-table-long | 0.3849 | 0.0398 | 85.55/33.06 | 0.3269 | win_outside_control_noise |
| unfocused-table-filtered-sort | 1.1454 | 0.0927 | 21.99/25.76 | 1.0000 | regression_outside_control_noise |
| unfocused-tree-short | 1.1710 | 0.1846 | 22.39/25.86 | 1.0000 | unresolved_within_control_noise |
| unfocused-tree-long | 0.3992 | 0.2593 | 96.81/40.72 | 0.3234 | win_outside_control_noise |
| unfocused-tree-filtered-sort | 1.1788 | 0.2800 | 22.39/26.65 | 1.0000 | unresolved_within_control_noise |
| focused-table-short | 1.1593 | 0.1253 | 34.22/38.89 | 1.0000 | regression_outside_control_noise |
| focused-table-long | 0.3907 | 0.1382 | 85.80/33.41 | 0.3269 | win_outside_control_noise |
| focused-table-filtered-sort | 1.0981 | 0.1801 | 22.44/24.98 | 1.0000 | unresolved_within_control_noise |
| focused-tree-short | 1.1314 | 0.2429 | 22.64/25.77 | 1.0000 | unresolved_within_control_noise |
| focused-tree-long | 0.3936 | 0.0555 | 86.47/33.97 | 0.3234 | win_outside_control_noise |
| focused-tree-filtered-sort | 1.2070 | 0.1301 | 20.88/24.81 | 1.0000 | regression_outside_control_noise |

## Table: borrowed FIFO/materialized reference

{'win_outside_control_noise': 19}

| Scene | CPU ratio | Control noise | Baseline/candidate mean, µs | Bytes ratio | Verdict |
|---|---:|---:|---:|---:|---|
| c100000-b1667-unfocused-short | 0.1188 | 0.0851 | 1991.65/235.31 | 0.0627 | win_outside_control_noise |
| c100000-b1667-focused-short | 0.1085 | 0.1594 | 2011.27/220.58 | 0.0627 | win_outside_control_noise |
| c100000-b8333-unfocused-short | 0.1865 | 0.1091 | 2319.43/449.69 | 0.0635 | win_outside_control_noise |
| c100000-b8333-focused-short | 0.2032 | 0.1337 | 2425.49/497.03 | 0.0635 | win_outside_control_noise |
| c100000-b16667-unfocused-short | 0.3050 | 0.2045 | 2696.21/795.67 | 0.0635 | win_outside_control_noise |
| c100000-b16667-focused-short | 0.3170 | 0.0931 | 2436.33/775.00 | 0.0635 | win_outside_control_noise |
| c1000000-b1667-unfocused-short | 0.0130 | 0.0649 | 17421.25/228.88 | 0.0066 | win_outside_control_noise |
| c1000000-b1667-focused-short | 0.0128 | 0.0438 | 17276.50/223.85 | 0.0066 | win_outside_control_noise |
| c1000000-b8333-unfocused-short | 0.0263 | 0.0525 | 18779.93/487.38 | 0.0067 | win_outside_control_noise |
| c1000000-b8333-focused-short | 0.0250 | 0.0578 | 17614.97/460.60 | 0.0067 | win_outside_control_noise |
| c1000000-b16667-unfocused-short | 0.0401 | 0.0556 | 17640.40/710.81 | 0.0067 | win_outside_control_noise |
| c1000000-b16667-focused-short | 0.0405 | 0.0834 | 18440.23/764.37 | 0.0067 | win_outside_control_noise |
| c100000-b1667-unfocused-filtered | 0.1079 | 0.0628 | 2401.38/261.95 | 0.1650 | win_outside_control_noise |
| c100000-b1667-focused-filtered | 0.1058 | 0.0748 | 2430.91/258.59 | 0.1650 | win_outside_control_noise |
| c100000-b1667-unfocused-sorted | 0.1761 | 0.0519 | 2341.99/420.11 | 0.2549 | win_outside_control_noise |
| c100000-b1667-focused-sorted | 0.1915 | 0.1320 | 2704.63/505.36 | 0.2549 | win_outside_control_noise |
| c100000-b1667-unfocused-long | 0.1227 | 0.0743 | 2015.50/245.82 | 0.1043 | win_outside_control_noise |
| c100000-b1667-focused-long | 0.1132 | 0.0919 | 2035.85/230.72 | 0.1043 | win_outside_control_noise |
| c100000-b8333-focused-bulk | 0.0850 | 0.0877 | 5501.56/466.89 | 0.0635 | win_outside_control_noise |

Observed candidate worst frame (не гарантия worst-case): 1.536 ms. p50/p95/p99 каждого scene сохранены в отдельных analysis JSON/Markdown.

## Tree: batch retention/individual reference

{'regression_outside_control_noise': 4}

| Scene | CPU ratio | Control noise | Baseline/candidate mean, µs | Bytes ratio | Verdict |
|---|---:|---:|---:|---:|---|
| tree-r10000-g1-b100 | 2.5270 | 0.2075 | 143.48/344.90 | 1.7534 | regression_outside_control_noise |
| tree-r10000-g3-b100 | 2.1939 | 0.1847 | 299.73/617.73 | 2.4345 | regression_outside_control_noise |
| tree-r100000-g1-b100 | 3.3748 | 0.1099 | 1163.02/3925.01 | 1.7524 | regression_outside_control_noise |
| tree-r100000-g3-b100 | 2.2012 | 0.0551 | 3058.69/6722.35 | 2.4332 | regression_outside_control_noise |

Observed candidate worst frame (не гарантия worst-case): 8.062 ms. p50/p95/p99 каждого scene сохранены в отдельных analysis JSON/Markdown.

## Живые requested bytes между кадрами

Не RSS и не transient peak. Строки делят Arc text. After-Drop delta сохраняется без вычитания глобальных cache blocks.

| Domain/scene | Arm | Seed bytes | Steady bytes | Quiescent observed peak | After-Drop net |
|---|---|---:|---:|---:|---:|
| table/c100000-b1667-unfocused-short | baseline | 5297244 | 5380758 | 5380758 | 24 |
| table/c100000-b1667-unfocused-short | candidate | 2897188 | 2980702 | 2980702 | 0 |
| table/c100000-b1667-focused-short | baseline | 5297220 | 5380734 | 5380734 | 0 |
| table/c100000-b1667-focused-short | candidate | 2897188 | 2980702 | 2980702 | 0 |
| table/c100000-b8333-unfocused-short | baseline | 5617188 | 5705550 | 5705550 | 0 |
| table/c100000-b8333-unfocused-short | candidate | 3217156 | 3305518 | 3305518 | 0 |
| table/c100000-b8333-focused-short | baseline | 5617188 | 5705550 | 5705550 | 0 |
| table/c100000-b8333-focused-short | candidate | 3217156 | 3305518 | 3305518 | 0 |
| table/c100000-b16667-unfocused-short | baseline | 6017220 | 6105582 | 6105582 | 0 |
| table/c100000-b16667-unfocused-short | candidate | 3617188 | 3705550 | 3705550 | 0 |
| table/c100000-b16667-focused-short | baseline | 6017220 | 6105582 | 6105582 | 0 |
| table/c100000-b16667-focused-short | candidate | 3617188 | 3705550 | 3705550 | 0 |
| table/c1000000-b1667-unfocused-short | baseline | 48497220 | 48580734 | 48580734 | 0 |
| table/c1000000-b1667-unfocused-short | candidate | 24497188 | 24580702 | 24580702 | 0 |
| table/c1000000-b1667-focused-short | baseline | 48497220 | 48580734 | 48580734 | 0 |
| table/c1000000-b1667-focused-short | candidate | 24497188 | 24580702 | 24580702 | 0 |
| table/c1000000-b8333-unfocused-short | baseline | 48817188 | 48905742 | 48905742 | 0 |
| table/c1000000-b8333-unfocused-short | candidate | 24817156 | 24905710 | 24905710 | 0 |
| table/c1000000-b8333-focused-short | baseline | 48817188 | 48905742 | 48905742 | 0 |
| table/c1000000-b8333-focused-short | candidate | 24817156 | 24905710 | 24905710 | 0 |
| table/c1000000-b16667-unfocused-short | baseline | 49217220 | 49305774 | 49305774 | 0 |
| table/c1000000-b16667-unfocused-short | candidate | 25217188 | 25305742 | 25305742 | 0 |
| table/c1000000-b16667-focused-short | baseline | 49217220 | 49305774 | 49305774 | 0 |
| table/c1000000-b16667-focused-short | candidate | 25217188 | 25305742 | 25305742 | 0 |
| table/c100000-b1667-unfocused-filtered | baseline | 5821633 | 5905038 | 5905038 | 0 |
| table/c100000-b1667-unfocused-filtered | candidate | 3421601 | 4029294 | 4029294 | 0 |
| table/c100000-b1667-focused-filtered | baseline | 5821633 | 5905038 | 5905038 | 0 |
| table/c100000-b1667-focused-filtered | candidate | 3421601 | 4029294 | 4029294 | 0 |
| table/c100000-b1667-unfocused-sorted | baseline | 6112358 | 6136550 | 6136550 | 0 |
| table/c100000-b1667-unfocused-sorted | candidate | 3712326 | 3712518 | 3712518 | 0 |
| table/c100000-b1667-focused-sorted | baseline | 6112358 | 6136550 | 6136550 | 0 |
| table/c100000-b1667-focused-sorted | candidate | 3712326 | 3712518 | 3712518 | 0 |
| table/c100000-b1667-unfocused-long | baseline | 5321839 | 5405353 | 5405353 | 0 |
| table/c100000-b1667-unfocused-long | candidate | 2921807 | 3005321 | 3005321 | 0 |
| table/c100000-b1667-focused-long | baseline | 5321839 | 5405353 | 5405353 | 0 |
| table/c100000-b1667-focused-long | candidate | 2921807 | 3005321 | 3005321 | 0 |
| table/c100000-b8333-focused-bulk | baseline | 7465716 | 7554078 | 7554078 | 0 |
| table/c100000-b8333-focused-bulk | candidate | 4017140 | 4105502 | 4105502 | 0 |
| tree/tree-r10000-g1-b100 | baseline | 2306085 | 2306085 | 2306085 | 24 |
| tree/tree-r10000-g1-b100 | candidate | 2306061 | 2306061 | 2306061 | 0 |
| tree/tree-r10000-g3-b100 | baseline | 4079981 | 4079981 | 4079981 | 0 |
| tree/tree-r10000-g3-b100 | candidate | 4079981 | 4079981 | 4079981 | 0 |
| tree/tree-r100000-g1-b100 | baseline | 15676173 | 15676173 | 15676173 | 0 |
| tree/tree-r100000-g1-b100 | candidate | 15676173 | 15676173 | 15676173 | 0 |
| tree/tree-r100000-g3-b100 | baseline | 53491309 | 53491309 | 53491309 | 0 |
| tree/tree-r100000-g3-b100 | candidate | 53491309 | 53491309 | 53491309 | 0 |

Первая baseline fixture может оставить +24 B: source inspection указывает на два static-held Box в ahash 0.8.12 RAND_SOURCE (8+16 B Win64). Это атрибуция по исходникам, не allocation stack trace. Нулевой net delta не доказывает отсутствие всех возможных утечек.

## Ingress: искусственный одиночный burst

| Scene | Kind | Frame | Pending | CPU µs | Lag p50/p95/p99 µs |
|---|---|---:|---:|---:|---|
| burst64-budget16-unfocused | cold_frame | 0 | 0 | 1279.70 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | steady_frame | 0 | 0 | 9.90 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_frame | 0 | 48 | 511.90 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_frame | 1 | 32 | 143.80 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_frame | 2 | 16 | 82.60 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_edit_eviction_frame | 3 | 0 | 93.90 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | artificial_burst_queue_lag | 0 | 64 | 0.00 | 21753.60/65357.40/65357.50 |
| burst1024-budget128-unfocused | cold_frame | 0 | 0 | 749.10 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | steady_frame | 0 | 0 | 10.20 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 0 | 896 | 300.00 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 1 | 768 | 66.10 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 2 | 640 | 57.30 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 3 | 512 | 59.30 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 4 | 384 | 41.80 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 5 | 256 | 60.60 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 6 | 128 | 47.20 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_edit_eviction_frame | 7 | 0 | 85.90 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | artificial_burst_queue_lag | 0 | 1024 | 0.00 | 1748.90/2992.80/2993.10 |
| burst64-budget16-focused | cold_frame | 0 | 0 | 853.80 | 0.00/0.00/0.00 |
| burst64-budget16-focused | steady_frame | 0 | 0 | 10.20 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_frame | 0 | 48 | 296.90 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_frame | 1 | 32 | 47.60 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_frame | 2 | 16 | 30.30 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_edit_eviction_frame | 3 | 0 | 40.20 | 0.00/0.00/0.00 |
| burst64-budget16-focused | artificial_burst_queue_lag | 0 | 64 | 0.00 | 576.40/880.80/880.80 |
| burst1024-budget128-focused | cold_frame | 0 | 0 | 721.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | steady_frame | 0 | 0 | 9.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 0 | 896 | 268.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 1 | 768 | 38.90 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 2 | 640 | 33.30 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 3 | 512 | 30.90 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 4 | 384 | 30.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 5 | 256 | 30.70 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 6 | 128 | 30.70 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_edit_eviction_frame | 7 | 0 | 37.20 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | artificial_burst_queue_lag | 0 | 1024 | 0.00 | 677.20/1169.40/1169.80 |

Lag включает вручную вызванные предшествующие кадры и diagnostic output. Проверены Full ownership, FIFO/count/cap, wake без ввода и one-shot recovery вытесненного draft. Native event-loop latency, producer contention и attained rows/s не измерены. Ordinary наблюдения — средние repetitions, их tails не выводятся. Все CPU интервалы включают output Drop; GPU/tessellation вне этой области.
