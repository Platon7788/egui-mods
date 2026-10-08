# H02–H04 bounded RED/GREEN queue

Статус: H01 прошёл GREEN, independent review и явный stub RED; кандидат восстановлен. Root подтвердил compiled runtime RED H02 (3 failures), H03 (1 failure), H04 (2 failures) и дополнительный H04 native-blur RED (1 failure). Кандидат прошёл общий package GREEN Host/Core/Modal: 468 pass / 10 ignored (`.git/host-modernization/final-host-core-modal-green.log`). Явные stub RED подтверждены: H02 — 2 failures, H03 — 1 failure, H04 — 5 failures; после каждого восстановлен точный SHA исходников GREEN-кандидата. Итоговый workspace gate PASS (exit 0); результаты приведены ниже. Cargo централизован у root.

## H02: Pacer overflow

Файл h02_pacing_limits.rs — 4 private unit-oracle, включая уже запланированный focused кадр после перехода к huge background floor. Подключён cfg(test) child-module в pacing.rs. Команда root:
`cargo test -p egui-host --lib h02_pacing_limits -- --nocapture`

Выбранная политика: если `last_paint + background floor` не представим, background paint сейчас не разрешён. Не заменять overflow на `now`, первоначальный deadline или короткий retry: это обходит cap и может создать busy-spin. Absolute deferred deadline сохраняется в исходном виде и снова становится допустимым после возврата обычного focused floor. Первый paint без last_paint остаётся отдельным допустимым случаем. request/note_unchanged/deferred_due_at должны иметь одинаковую семантику. Default и все representable floor сохраняются.

RED baseline: requestZERO и note_unchanged вызывали panic; deferred path выдавал deadline без соблюдения huge floor. GREEN/stub: временно вернуть unchecked addition и overflow→deferred deadline для соответствующих оракулов; затем восстановить. Не вводить искусственный background polling.

## H03: shutdown ownership

Файл h03_shutdown_queue.rs — Driver oracle 100 payload Drop-count, external Sender retained, no callbacks at shutdown, rejected send returns caller-owned payload, repeat exit idempotent. h03_queue_ownership.rs добавляет receiver Drop/outside-lock и producer admission под mutex. Команда:
`cargo test -p egui-host --lib h03_shutdown_queue -- --nocapture`
`cargo test -p egui-host --lib h03_queue_ownership -- --nocapture`

Очередь после shutdown не принадлежит потребителю и должна освободить принятые, но недоставленные сообщения. Закрытие admission и take очереди должны сериализоваться с Sender.push на одном mutex; только атомарная проверка до lock + drain оставляет late push race. Drop payload выполнять вне lock (реентрантный Drop может читать/посылать). Не обещать доставку при конкурентном close; ошибки сохраняют владение в Closed<M>. Отдельный pure channel oracle должен проверить receiver destruction и post-close send; deterministic interleaving проверяется lock/barrier, без sleeps. Паника пользовательского Drop — отдельная прикладная граница, не расширять H03 произвольно.

## H04: ChromeStyle и press origin

Файл h04_chrome_input.rs — private Chrome tests с общим Rig. Команда:
`cargo test -p egui-host --lib h04_chrome_input -- --nocapture`

- Primary press на левом краю, затем PointerMoved в центр той же пачкой должен дать ровно BeginResize(West), согласно позиции начала действия. Hover cursor определяется конечной позицией отдельно. Вторичная кнопка не начинает resize; focus/ownership guards проверяются отдельными отрицательными случаями перед исправлением.
- Все 7 float полей ChromeStyle проверяются на NaN/±inf/-1/MAX через actual titlebar/resize painting и конечность response/shapes. Дополнительно нужен hovered icon/maxzoom и tiny strip fit oracle. Numeric defaults сохраняются; перед paint размеры ограничиваются доступной finite полосой, fade имеет документированный конечный предел, edge/corner ограничены окном. Не маскировать паники приложения и не менять Surface/IME.
- Native blur проверяется при фактическом Close focus и Enter/Space. Guard снимает только fake keyboard click, сохраняя click sense, логический focus, pointer CLICKED и независимый AccessKit Click. Дополнительный actual focused modified-key RED подтвердил опасную активацию CTRL/SHIFT/ALT+Enter/Space. Теперь shared core filter допускает только свежий plain Enter/Space при native focus либо независимый AccessKit Click; real held-key repeat fixture проверяет upstream repeat и сохранение чужих событий.

## Логические wake-счётчики

`tests/h01_idle_wake.rs` проверяет persistent focus provenance (Frame/InputState/raw), idle до и после одной пачки 100 сообщений и coalesced transport wake в трёх состояниях. Events не содержат Mouse/Key/Text. Hidden фон видит minimized=true и native focus=false; InputState последнего UI не объявляется новым native state. 60 секунд виртуального advance — не CPU/performance measurement.

Ресурсные утверждения пока отсутствуют. Root записал compiled baseline assertion/panic RED, candidate GREEN и явный stub RED: H02 2 fail, H03 1 fail, H04 5 fail. Точные candidate hashes восстановлены; совместный Host/Core/Modal GREEN дал 468 pass / 10 ignored, включая doctests. Invalid compile не считается RED. Подробные counts, логи и QA ограничения: [MODERNIZATION-2026-10-08.md](MODERNIZATION-2026-10-08.md).

## Итоговая приёмка

Полный `bash scripts/check.sh`: all/default/no-default — **1989/1896/1890 passed**, **28/27/27 ignored**; fmt, три Clippy `-D warnings`, rustdoc, полная ThemeKit feature matrix и Window persistence — PASS. Лог: `.git/dock-lite-audit/final-full-check.log`. Итог: [WIDGET-QUALITY-2026-10-08.md](../../docs/WIDGET-QUALITY-2026-10-08.md).
