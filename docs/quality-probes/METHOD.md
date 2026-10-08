# Парное измерение стоимости idle-кадра

`idle-cost.csv` содержит исходные квантили трёх чередующихся запусков до/после
для каждой сцены. Единицы — микросекунды; measured scope — весь кадр общего
headless Rig, без GPU presentation. Это локальное сравнение, не native FPS,
потребление RSS, allocation count или универсальный предел latency.

Dock завершает тайминг после возврата FrameOutput, до его Drop; Graph
включает Drop FrameOutput в тайминг. Внутри каждого модуля границы одинаковы
до и после. Сравнивать абсолютные значения между Dock и Graph как одинаковый
учёт destruction/allocations нельзя.

Исходный код — `egui-dock-lite/tests/idle_cost.rs` и
`egui-graph/tests/idle_cost.rs`. Для baseline
`ab1c3753ab685509790eb62914cc7d1567c00b7a` эти новые файлы копируются в отдельный
checkout; production остаётся исходным. Тела probe одинаковы до и после.

- Rust 1.99.0, Windows x64; release opt-level=3, debug=0,
  `CARGO_INCREMENTAL=0`. Graph — default + явная `listing`, Dock — `serde`.
- Dock: 1/10/50 групп, balanced/skewed дерево, native focus on/off,
  пустое/label содержимое. 60 warm-up и 400 sampled frames на сцену.
- Graph: 1/100 узлов, native и widget focus on/off. 20 warm-up и 1000 samples;
  проверяется отсутствие дополнительных layouts и galley rebuilds.
- Оба executable сначала собираются, затем выполняются без Cargo/rustc/link.
  Порядок трёх раундов: before→after, after→before, before→after.
  Каждый запуск: `--ignored --nocapture --test-threads=1`.
- Для сводки берётся медиана трёх значений p50/p95/p99 каждой сцены;
  CSV сохраняет каждый раунд, чтобы не скрывать разброс.

Первые непарные прогоны во время других сборок исключены из итогового
сравнения. Даже без компилятора фоновые процессы, частоты CPU и планировщик
могут влиять на результат; три раунда не являются статистическим доказательством
для любой машины или рабочей нагрузки.

Измерения выполнены 08.10.2026, Intel Core i7-11700, 8 cores/16 threads.
Наборы фич и все поля test-artifact profile сверены по Cargo JSON до запуска.
Сторонний `client-sdk-windows` Cargo test дождались до измерений. Первый
запуск протокола остановился до первого probe из-за активного Cargo; его
данные в CSV не входят. У каждого использованного executable отсутствие
Cargo/rustc/link проверялось перед и после запуска; прочий фоновый шум возможен.

SHA256 идентифицирует сохранённые локальные executable, а не обещает одинаковый
hash при сборке в другой директории:

| Probe | SHA256 |
|---|---|
| Dock before | CF916A979BA2D5D2A356E6E0D85ECFAD0532F5B9EB8210C33CE64C8E02E2A8BF |
| Dock after | 9169E0ED607B613481544F902227A06AF6D04B71D21B379AA2867A2C65270D72 |
| Graph before | 10FB3102C15EA4FCB3847F6EC40FE0FE636C42FA87E2AFAB9EFE35F7CC036E09 |
| Graph after | 70F5306EEF05AF7B4C77F6280CCB55DF7DE941FB42271413391EAD17DA87C3F9 |

Локальные raw journals сохранены в `.git/dock-lite-audit/` и
`.git/graph-modernization/`: `cost-{before,after}-paired-{1,2,3}.txt`.
CSV переносит все scene quantiles и counters из этих журналов.
