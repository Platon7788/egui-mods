# Итоговые измерения, 2026-10-07

Исходники, конфигурация и gates: [checks](checks.json). Raw CSV, metadata, summaries и SHA-256: [inventory](measurement-index.json).

CPU ratio — candidate/baseline; меньше 1 означает меньшую стоимость. Control noise и verdict рассчитаны по заранее выбранной консервативной эвристике, не по доверительному интервалу. Каждый streaming scene имеет свой control в отдельном quiet window.

## Обычный renderer: frozen widgets/current

{'regression_outside_control_noise': 4, 'win_outside_control_noise': 4, 'unresolved_within_control_noise': 4}

| Scene | CPU ratio | Control noise | Baseline/candidate mean, µs | Bytes ratio | Verdict |
|---|---:|---:|---:|---:|---|
| unfocused-table-short | 1.1897 | 0.0652 | 21.50/24.55 | 1.0000 | regression_outside_control_noise |
| unfocused-table-long | 0.3973 | 0.0532 | 83.68/33.24 | 0.3269 | win_outside_control_noise |
| unfocused-table-filtered-sort | 1.1435 | 0.1992 | 26.80/30.92 | 1.0000 | unresolved_within_control_noise |
| unfocused-tree-short | 1.2168 | 0.1389 | 21.47/26.72 | 1.0000 | regression_outside_control_noise |
| unfocused-tree-long | 0.3948 | 0.1653 | 90.12/35.39 | 0.3234 | win_outside_control_noise |
| unfocused-tree-filtered-sort | 1.1751 | 0.1224 | 29.09/34.55 | 1.0000 | regression_outside_control_noise |
| focused-table-short | 1.1347 | 0.1735 | 24.92/28.94 | 1.0000 | unresolved_within_control_noise |
| focused-table-long | 0.3811 | 0.0993 | 85.88/32.39 | 0.3269 | win_outside_control_noise |
| focused-table-filtered-sort | 1.0956 | 0.1296 | 21.99/24.13 | 1.0000 | unresolved_within_control_noise |
| focused-tree-short | 1.1481 | 0.1419 | 21.15/23.96 | 1.0000 | unresolved_within_control_noise |
| focused-tree-long | 0.3836 | 0.0563 | 82.96/31.81 | 0.3234 | win_outside_control_noise |
| focused-tree-filtered-sort | 1.1536 | 0.1035 | 22.23/24.51 | 1.0000 | regression_outside_control_noise |

## Table: borrowed FIFO/materialized reference

{'win_outside_control_noise': 19}

| Scene | CPU ratio | Control noise | Baseline/candidate mean, µs | Bytes ratio | Verdict |
|---|---:|---:|---:|---:|---|
| c100000-b1667-unfocused-short | 0.1094 | 0.0586 | 2019.51/221.17 | 0.0627 | win_outside_control_noise |
| c100000-b1667-focused-short | 0.1145 | 0.0833 | 2159.29/248.96 | 0.0627 | win_outside_control_noise |
| c100000-b8333-unfocused-short | 0.2080 | 0.0325 | 2139.63/448.99 | 0.0635 | win_outside_control_noise |
| c100000-b8333-focused-short | 0.2180 | 0.0952 | 2747.96/594.63 | 0.0635 | win_outside_control_noise |
| c100000-b16667-unfocused-short | 0.3066 | 0.0911 | 2468.19/749.69 | 0.0635 | win_outside_control_noise |
| c100000-b16667-focused-short | 0.3117 | 0.2267 | 2635.51/816.26 | 0.0635 | win_outside_control_noise |
| c1000000-b1667-unfocused-short | 0.0133 | 0.1468 | 17523.14/229.22 | 0.0066 | win_outside_control_noise |
| c1000000-b1667-focused-short | 0.0129 | 0.0937 | 16887.40/220.67 | 0.0066 | win_outside_control_noise |
| c1000000-b8333-unfocused-short | 0.0247 | 0.0489 | 18202.05/456.54 | 0.0067 | win_outside_control_noise |
| c1000000-b8333-focused-short | 0.0262 | 0.0271 | 17163.66/443.67 | 0.0067 | win_outside_control_noise |
| c1000000-b16667-unfocused-short | 0.0407 | 0.0902 | 17818.61/753.18 | 0.0067 | win_outside_control_noise |
| c1000000-b16667-focused-short | 0.0403 | 0.0386 | 17563.79/713.02 | 0.0067 | win_outside_control_noise |
| c100000-b1667-unfocused-filtered | 0.1170 | 0.0856 | 2165.09/248.78 | 0.1650 | win_outside_control_noise |
| c100000-b1667-focused-filtered | 0.1101 | 0.0942 | 2179.74/244.56 | 0.1650 | win_outside_control_noise |
| c100000-b1667-unfocused-sorted | 0.1776 | 0.0760 | 2086.53/373.63 | 0.2549 | win_outside_control_noise |
| c100000-b1667-focused-sorted | 0.1777 | 0.0899 | 2083.22/362.62 | 0.2549 | win_outside_control_noise |
| c100000-b1667-unfocused-long | 0.1150 | 0.0874 | 2067.89/240.67 | 0.1043 | win_outside_control_noise |
| c100000-b1667-focused-long | 0.1095 | 0.0783 | 2277.85/251.17 | 0.1043 | win_outside_control_noise |
| c100000-b8333-focused-bulk | 0.0832 | 0.0536 | 6071.28/502.74 | 0.0635 | win_outside_control_noise |

Observed candidate worst frame (не гарантия worst-case): 1.350 ms. p50/p95/p99 каждого scene сохранены в отдельных analysis JSON/Markdown.

## Tree: batch retention/individual reference

{'regression_outside_control_noise': 4}

| Scene | CPU ratio | Control noise | Baseline/candidate mean, µs | Bytes ratio | Verdict |
|---|---:|---:|---:|---:|---|
| tree-r10000-g1-b100 | 5.1028 | 0.1457 | 185.17/918.77 | 5.9752 | regression_outside_control_noise |
| tree-r10000-g3-b100 | 5.4197 | 0.3161 | 284.36/1463.60 | 5.2142 | regression_outside_control_noise |
| tree-r100000-g1-b100 | 8.4955 | 0.1310 | 969.78/8283.21 | 43.9476 | regression_outside_control_noise |
| tree-r100000-g3-b100 | 5.8005 | 0.0859 | 3153.51/18181.92 | 31.0968 | regression_outside_control_noise |

Observed candidate worst frame (не гарантия worst-case): 25.286 ms. p50/p95/p99 каждого scene сохранены в отдельных analysis JSON/Markdown.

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
| burst64-budget16-unfocused | cold_frame | 0 | 0 | 1117.50 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | steady_frame | 0 | 0 | 10.50 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_frame | 0 | 48 | 290.00 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_frame | 1 | 32 | 82.40 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_frame | 2 | 16 | 64.00 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | drain_edit_eviction_frame | 3 | 0 | 76.70 | 0.00/0.00/0.00 |
| burst64-budget16-unfocused | artificial_burst_queue_lag | 0 | 64 | 0.00 | 1081.90/2724.50/2724.60 |
| burst1024-budget128-unfocused | cold_frame | 0 | 0 | 733.30 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | steady_frame | 0 | 0 | 10.60 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 0 | 896 | 330.80 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 1 | 768 | 40.40 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 2 | 640 | 33.90 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 3 | 512 | 44.40 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 4 | 384 | 32.60 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 5 | 256 | 32.40 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_frame | 6 | 128 | 32.40 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | drain_edit_eviction_frame | 7 | 0 | 41.50 | 0.00/0.00/0.00 |
| burst1024-budget128-unfocused | artificial_burst_queue_lag | 0 | 1024 | 0.00 | 1135.90/1647.10/1647.50 |
| burst64-budget16-focused | cold_frame | 0 | 0 | 681.80 | 0.00/0.00/0.00 |
| burst64-budget16-focused | steady_frame | 0 | 0 | 10.10 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_frame | 0 | 48 | 289.10 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_frame | 1 | 32 | 43.40 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_frame | 2 | 16 | 37.20 | 0.00/0.00/0.00 |
| burst64-budget16-focused | drain_edit_eviction_frame | 3 | 0 | 37.10 | 0.00/0.00/0.00 |
| burst64-budget16-focused | artificial_burst_queue_lag | 0 | 64 | 0.00 | 449.60/939.70/939.70 |
| burst1024-budget128-focused | cold_frame | 0 | 0 | 663.10 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | steady_frame | 0 | 0 | 9.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 0 | 896 | 301.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 1 | 768 | 45.10 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 2 | 640 | 43.60 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 3 | 512 | 55.40 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 4 | 384 | 35.00 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 5 | 256 | 62.50 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_frame | 6 | 128 | 42.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | drain_edit_eviction_frame | 7 | 0 | 39.80 | 0.00/0.00/0.00 |
| burst1024-budget128-focused | artificial_burst_queue_lag | 0 | 1024 | 0.00 | 1096.30/1957.20/1957.60 |

Lag включает вручную вызванные предшествующие кадры и diagnostic output. Проверены Full ownership, FIFO/count/cap, wake без ввода и one-shot recovery вытесненного draft. Native event-loop latency, producer contention и attained rows/s не измерены. Ordinary наблюдения — средние repetitions, их tails не выводятся. Все CPU интервалы включают output Drop; GPU/tessellation вне этой области.
