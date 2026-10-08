# H01: focus и metadata — RED/GREEN план

Статус: baseline полного workspace gate прошёл; root подтвердил compiled RED трёх Harness и двух исходных metadata-оракулов, затем GREEN трёх public и трёх private tests. Явный stub RED дал 2 focus failures и 3 metadata failures; кандидат восстановлен побайтно с проверкой SHA256. Повторный package GREEN и финальный workspace gate PASS подтверждены координатором. Этот автор Cargo не запускал.

## Оракулы

- `h01_focus_parity.rs`: три public Harness-теста. Проверяют фактические UI-вызовы и согласованность Frame.focused / InputState.focused / raw.focused / Presence после начального прогрева, потери/возврата фокуса и same-size restore без мыши.
- `h01_logic_metadata.rs`: три private Driver-теста. Один настоящий Driver UI-проход создаёт независимые title/DPI/rect/focus metadata; hidden background и пустой repaint-rearm обязаны сохранить их. Дельты текстур очищаются до assert. Это не новый local Rig/RawInput loop.
- Дополнительный private Driver-тест проверяет обновление metadata после последнего UI: новые title/DPI/minimized доходят до фона, queued Text и viewport Close остаются неизменными у backend. Harness и Driver не заменяют native ignored-тест DPI/IME.

## Активация после baseline-complete

Integration oracle установлен в `egui-host/tests/h01_focus_parity.rs`; private oracle — в `egui-host/src/h01_logic_metadata.rs`, подключён в driver.rs через cfg(test)+path module. Root запускает:

```text
cargo test -p egui-host --features testing --test h01_focus_parity -- --nocapture
cargo test -p egui-host --features testing --lib h01_logic_metadata -- --nocapture
```

Логи: `.git/host-modernization/h01-focus-red.log`, `h01-metadata-red.log`. Ожидаем assertion failures, не compile failure. До подтверждённого RED production не исправляем.

## Кандидат после RED

1. Harness начальное native focus=true; set_focused и restore синхронно обновляют Driver.state.focused. RawInput.focused и ROOT ViewportInfo.focused берутся из того же состояния.
2. Driver logic получает window-only input snapshot (viewports+focused); он не повторяет input events/time, не запускает UI, не очищает editor focus. Оба run_logic пути используют одну функцию.
3. Native Runner перед скрытой логикой обновляет ROOT metadata через egui_winit::update_viewport_info; input events остаются в egui_winit для следующего UI. Focus обновляется до доставки/background. Не выводить minimized из Presence::Hidden: tray/session/occlusion — разные причины.
4. Не вводить heartbeat и новые unconditional repaint requests. Не копировать события/текстурные дельты.

Альтернатива только сохранить последний ctx.raw решает corruption, но не свежесть hidden native transition; недостаточна для полного H01.

## Явный stub RED

После candidate GREEN root временно подменил window-only logic snapshot на RawInput::default(): три metadata-теста дали 0 pass / 3 fail. Отдельно initial-focus mismatch Harness дал 1 pass / 2 fail. Candidate восстановлен по точным backup bytes/hashes; повторный совместный Host/Core/Modal GREEN — 468 pass / 10 ignored, включая doctests. Stub проверяет чувствительность oracle, это не baseline defect evidence. Итоговые границы и counts: [MODERNIZATION-2026-10-08.md](MODERNIZATION-2026-10-08.md).

## Границы

InputState.focused при run_logic остаётся последним UI state по upstream-контракту; актуальный native focus читается из raw.focused/viewport info и WindowCtl. Нельзя объявлять ошибкой сохранение UI input, editor focus или гарантировать native DPI/IME на основании headless-тестов.

## Итоговая приёмка

Полный `bash scripts/check.sh` завершён с exit 0: all/default/no-default — **1989/1896/1890 passed**, **28/27/27 ignored**. Fmt, три Clippy `-D warnings`, rustdoc, полная ThemeKit feature matrix и Window persistence — PASS. Лог: `.git/dock-lite-audit/final-full-check.log`. Итог: [WIDGET-QUALITY-2026-10-08.md](../../docs/WIDGET-QUALITY-2026-10-08.md).
