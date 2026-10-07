# Основной packet stress pilot, 2026-10-07

По уточнению пользователя измеряется один источник; 20/30/100 вкладок в этой поставке не проверялись.

Это headless pilot с одной видимой таблицей и последовательным обслуживанием всех источников. 16/17/17 пакетов за три виртуальных 60 Hz ticks означает 1000 предложенных пакетов на источник за виртуальную секунду. Подача не доказывает достигнутую сетевую скорость или native frame rate.

Измеренные интервалы elapsed включают создание пакетов, queue send/drain, source append/eviction, один Rig frame и output Drop. Это не проценты CPU. Счётчики callbacks и владельцев добавляют instrument overhead. Один прогон на сцену; percentiles относятся к индивидуальным ticks. Initial filter/sort preparation измерена отдельно одним sample. Observed worst — максимум наблюдений, не гарантия worst-case.

Payload modes владеют настоящими выделенными байтами; metadata mode их не выделяет. Data preview ограничен 32 байтами; парсинг, capture, native compositor и GPU не включены. Этот ограниченный preview в pilot является примером consumer logic, не packet feature ядра.

| Tabs | Retained/tab | Payload bytes/row | Phase | Samples | p50 / p95 / p99, ms | Observed worst, ms |
|---:|---:|---:|---|---:|---:|---:|
| 1 | 22000 | 0 | active_identity | 600 | 0.200/0.310/0.336 | 0.438 |
| 1 | 22000 | 0 | idle_identity_prepare | 1 | 0.049/0.049/0.049 | 0.049 |
| 1 | 22000 | 0 | idle_identity | 60 | 0.039/0.040/0.066 | 0.066 |
| 1 | 22000 | 0 | idle_filter_prepare | 1 | 0.224/0.224/0.224 | 0.224 |
| 1 | 22000 | 0 | idle_filter | 60 | 0.039/0.044/0.061 | 0.061 |
| 1 | 22000 | 0 | active_filter_prepare | 1 | 0.064/0.064/0.064 | 0.064 |
| 1 | 22000 | 0 | active_filter | 60 | 0.118/0.134/0.143 | 0.143 |
| 1 | 22000 | 0 | idle_sorted_prepare | 1 | 1.057/1.057/1.057 | 1.057 |
| 1 | 22000 | 0 | idle_sorted | 60 | 0.042/0.071/0.088 | 0.088 |
| 1 | 22000 | 0 | active_sorted_prepare | 1 | 0.085/0.085/0.085 | 0.085 |
| 1 | 22000 | 0 | active_sorted | 60 | 0.794/0.819/0.870 | 0.870 |
| 1 | 100000 | 0 | active_identity | 600 | 0.200/0.237/0.346 | 0.404 |
| 1 | 100000 | 0 | idle_identity_prepare | 1 | 0.042/0.042/0.042 | 0.042 |
| 1 | 100000 | 0 | idle_identity | 60 | 0.038/0.041/0.054 | 0.054 |
| 1 | 100000 | 0 | idle_filter_prepare | 1 | 0.503/0.503/0.503 | 0.503 |
| 1 | 100000 | 0 | idle_filter | 60 | 0.039/0.042/0.063 | 0.063 |
| 1 | 100000 | 0 | active_filter_prepare | 1 | 0.078/0.078/0.078 | 0.078 |
| 1 | 100000 | 0 | active_filter | 60 | 0.121/0.140/0.152 | 0.152 |
| 1 | 100000 | 0 | idle_sorted_prepare | 1 | 5.483/5.483/5.483 | 5.483 |
| 1 | 100000 | 0 | idle_sorted | 60 | 0.039/0.043/0.086 | 0.086 |
| 1 | 100000 | 0 | active_sorted_prepare | 1 | 0.061/0.061/0.061 | 0.061 |
| 1 | 100000 | 0 | active_sorted | 60 | 5.397/6.170/7.731 | 7.731 |

Данные: [CSV](validation/vtable-vtree-ui-final-scale-38-try1.csv), [metadata](validation/vtable-vtree-ui-final-scale-38-try1-metadata.json), [oracles](validation/vtable-vtree-ui-final-scale-38-try1.stderr).

| 1 | 22000 | 1024 | active_identity | 600 | 0.438/0.575/0.763 | 0.994 |
| 1 | 22000 | 1024 | idle_identity_prepare | 1 | 0.064/0.064/0.064 | 0.064 |
| 1 | 22000 | 1024 | idle_identity | 60 | 0.055/0.066/0.133 | 0.133 |
| 1 | 22000 | 1024 | idle_filter_prepare | 1 | 0.549/0.549/0.549 | 0.549 |
| 1 | 22000 | 1024 | idle_filter | 60 | 0.059/0.066/0.110 | 0.110 |
| 1 | 22000 | 1024 | active_filter_prepare | 1 | 0.148/0.148/0.148 | 0.148 |
| 1 | 22000 | 1024 | active_filter | 60 | 0.272/0.322/0.413 | 0.413 |
| 1 | 22000 | 1024 | idle_sorted_prepare | 1 | 0.480/0.480/0.480 | 0.480 |
| 1 | 22000 | 1024 | idle_sorted | 60 | 0.055/0.060/0.084 | 0.084 |
| 1 | 22000 | 1024 | active_sorted_prepare | 1 | 0.104/0.104/0.104 | 0.104 |
| 1 | 22000 | 1024 | active_sorted | 60 | 0.528/0.568/0.615 | 0.615 |

Данные: [CSV](validation/vtable-vtree-ui-final-scale-39-try1.csv), [metadata](validation/vtable-vtree-ui-final-scale-39-try1-metadata.json), [oracles](validation/vtable-vtree-ui-final-scale-39-try1.stderr).

| 1 | 22000 | 65536 | active_identity | 600 | 0.493/0.718/0.846 | 1.006 |
| 1 | 22000 | 65536 | idle_identity_prepare | 1 | 0.086/0.086/0.086 | 0.086 |
| 1 | 22000 | 65536 | idle_identity | 60 | 0.049/0.083/0.103 | 0.103 |
| 1 | 22000 | 65536 | idle_filter_prepare | 1 | 0.802/0.802/0.802 | 0.802 |
| 1 | 22000 | 65536 | idle_filter | 60 | 0.057/0.096/0.127 | 0.127 |
| 1 | 22000 | 65536 | active_filter_prepare | 1 | 0.106/0.106/0.106 | 0.106 |
| 1 | 22000 | 65536 | active_filter | 60 | 0.342/0.456/0.510 | 0.510 |
| 1 | 22000 | 65536 | idle_sorted_prepare | 1 | 0.461/0.461/0.461 | 0.461 |
| 1 | 22000 | 65536 | idle_sorted | 60 | 0.048/0.050/0.096 | 0.096 |
| 1 | 22000 | 65536 | active_sorted_prepare | 1 | 0.093/0.093/0.093 | 0.093 |
| 1 | 22000 | 65536 | active_sorted | 60 | 0.606/0.755/0.914 | 0.914 |

Данные: [CSV](validation/vtable-vtree-ui-final-scale-40-try1.csv), [metadata](validation/vtable-vtree-ui-final-scale-40-try1-metadata.json), [oracles](validation/vtable-vtree-ui-final-scale-40-try1.stderr).

## Что доказано и что остаётся у приложения

Retained FIFO проверен по всем строкам. В этих single-source runs нет скрытых вкладок; проверка hidden callbacks для них не является отдельным доказательством. После identity-фазы проверены удаление вытесненного selected packet и сохранение surviving packet после синхронизации состояния. Payload проверен по длине/крайним sentinels; created/dropped accounting проверяет владельцев после вытеснения и уничтожения вкладок. Это не RSS, не byte-by-byte comparison всей нагрузки и не доказательство отсутствия всех утечек.

Count guard равен 64 × tabs и растёт с количеством вкладок. Эти сцены не переполняют очереди и не проверяют fairness, реальное contention или фиксированный общий time budget. Обслуживание всех скрытых очередей, байтовый memory budget, счётчики refusal/drop, остановка producers и освобождение Arc владельцев задаются приложением.

Аналитический максимум: 22 000 × 65 536 = 1,343 GiB payload на вкладку, 134,277 GiB для 100 вкладок. При среднем 1 KiB это около 2,098 GiB для 100 вкладок. При stress 100k × 65 536 — 6,104 GiB на вкладку, 610,352 GiB для 100. Это расчёт payload bytes, не наблюдаемое потребление процесса.

Сортировка на каждом поступлении остаётся полным rebuild; FIFO без сортировки и unchanged filter имеют другую стоимость. В payload modes все пакеты одного размера, а sequence уже упорядочена: такой sort не моделирует mixed-size/unordered worst case. Metadata mode использует переменные размеры. Native packet consumer требует отдельной проверки с реальной capture/parsing/payload distribution и жизненным циклом вкладок.

Также: [migration](MIGRATION.md), [воспроизводимый pilot](../benches/SCALE-PILOT.md).
