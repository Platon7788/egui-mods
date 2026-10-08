# egui-host: H01–H04, 2026-10-08

Изменения закрывают конкретные RED по focus/window metadata, переполнению
Pacer deadlines, владельцам shutdown queue и chrome input/числам. Surface,
рендерер, IME и recovery pipeline не переписаны. Ниже фактические результаты
кандидата и завершённого координатором общего workspace/feature gate.

## Результат проверки

`.git/host-modernization/final-host-core-modal-green.log`:
**468 passed, 0 failed, 10 ignored**, включая doctests.

| Пакет | Unit + integration passed | Doctests passed | Ignored всего |
| --- | ---: | ---: | ---: |
| egui-host | 297 | 1 | 10 |
| egui-mods-core | 121 | 0 | 0 |
| egui-modal | 48 | 1 | 0 |

Это совместный all-features targeted/regression прогон трёх пакетов,
не доказательство итогового default/no-default/Clippy/rustdoc workspace gate.
Ignored native/manual tests не объявляются выполненными.

Финальный `bash scripts/check.sh` — **PASS, exit 0**: all/default/no-default — **1989/1896/1890 passed**, **28/27/27 ignored**. Fmt, три Clippy `-D warnings`, rustdoc, полная ThemeKit feature matrix и Window persistence — PASS. Лог: `.git/dock-lite-audit/final-full-check.log`. Сводный отчёт: [WIDGET-QUALITY-2026-10-08.md](../../docs/WIDGET-QUALITY-2026-10-08.md).

## H01: focus provenance и background metadata

Harness теперь обновляет один фактический native focus в Driver/WindowState,
RawInput.focused и ROOT viewport metadata. Native Runner перед скрытой логикой
делает window-only snapshot через egui-winit, не забирая накопленные события
через `take_egui_input`. Background и rearm `run_logic` используют этот снимок,
не `RawInput::default()`.

Три публичных focus-проверки и три private metadata-проверки включают
настоящий UI-проход, focused/unfocused переходы, minimize/restore без мыши,
текущий native metadata после предыдущего UI и сохранение backend text/
viewport событий для следующего кадра. Гипотеза о потере editor focus самим
`run_logic` отвергнута: pinned egui сохраняет UI/editor InputState; актуальные
оконные сведения находятся в raw.focused/viewports и WindowCtl.

Compiled RED предшествовал исправлению. Отдельный stub заменял window-only
metadata на defaults и возвращал Harness initial-focus mismatch; root получил
focus **1 pass / 2 fail**, metadata **0 pass / 3 fail**, затем восстановил
точные candidate bytes и повторил GREEN. Это проверка чувствительности
оракулов, а не отдельное измерение native поведения.

## H02: непредставимые сроки не становятся early retry

`request`, `note_unchanged`, `deferred_due_at` и смена focus проверяют
`last_paint.checked_add(floor)`. Если huge background floor не представим,
background paint пока запрещён: deadline не заменяется `now` либо исходным
ранним сроком. Absolute deferred slot сохраняется до возврата представимого
floor. Первый paint без last_paint и обычные представимые интервалы сохраняются.

Actual baseline RED: 3 failures. После candidate GREEN явный stub снова дал
**2 failures** в `.git/host-modernization/h02_pacing_limits-stub-red.log`.
Различие количества не скрывается: stub проверяет выбранные возвращённые
ошибки, не обязан воспроизводить каждую baseline ветку.

## H03: terminal queue ownership

Normal exit, poison и уничтожение Inbox закрывают admission под тем же mutex,
который проверяет Sender, и извлекают недоставленные сообщения. Payload Drop
происходит после отпускания mutex. Живой внешний Sender не удерживает queue
payload после закрытия приёмника; `Closed` возвращает новые сообщения caller.

Проверены 100 pending payload с Drop-count, отсутствие доставки при exit,
idempotent exit, receiver Drop вне lock и blocked producer/closed admission.
Baseline и explicit stub оба дали **1 failure** для normal-exit ownership;
лог `.git/host-modernization/h03_shutdown_queue-stub-red.log`.

Shutdown не гарантирует доставку уже принятого сообщения: send мог успеть
до закрытия, но сообщение будет освобождено недоставленным. Очередь по-прежнему
не ограничивает число/байты пользовательских payload; backpressure до shutdown
остаётся прикладной политикой. Не заявляется bounded producer memory.

## H04: chrome геометрия и активация

ChromeStyle нормализует public numeric fields и сохраняет defaults/colors/zero.
Размеры ограничены 4096 points, fade — 10 s, hover zoom — 16; фактические
кнопки/иконки и resize зоны дополнительно помещаются в доступную геометрию.
Начало resize использует actual Primary press position, проверяет её слой
и разрешение взаимодействия, а cursor использует последний hover отдельно.

Shared `input::filter_button_activation` пропускает fresh plain Enter/Space
при native focus либо независимый AccessKit Click. Modified/repeat keys и
unfocused fake clicks не исполняют window command; pointer CLICKED и remembered
focus не меняются. Helper не читает input на idle без fake-флага. Modal
переиспользует фильтр после более строгого native-focus запрета всех действий.

Отдельные actual-focus RED подтверждали nativeblur и modified activation.
Repeat fixture сначала действительно держит клавишу и проверяет upstream
repeat. Tiny-hover idle oracle посылает один PointerMoved, затем пустой input;
fixture с новым PointerMoved каждый кадр не была idle-проверкой и исправлена.
Primary press→later move требовал layer-hit именно в точке press, а не final
Response pointer ownership.

После GREEN explicit H04 stub отключил shared-filter/normalization/press-origin
и дал **2 pass / 5 fail** в
`.git/host-modernization/h04_chrome_input-stub-red.log`. Candidate восстановлен.

## Восстановление после stub

Точные backup SHA-256 `.git/host-modernization/h02-h04-stub/candidate-hashes.json`:

| Файл | SHA-256 |
| --- | --- |
| pacing.rs | 2CB8974C764096C32453746524D1371E04BAFD77FCC75D3B8E0E985AA7399660 |
| driver.rs | 833F00FBB973588D546CBDF30B8E172F954C15EB97F2D79E39B73402C569C598 |
| chrome.rs | F9A13115012A860FC105422D8D5B6C17C80ADC7130573C054EDC2EDA6721CE13 |

Финальный read-only review повторно сверил текущие hashes с backup;
stub не остаётся в production. Все runtime assertions выполнял root.

## Idle/wake: доказанная логика и пределы

`tests/h01_idle_wake.rs` прошёл одним тестом с тремя состояниями:
Focused / Background / Hidden. Он проверяет actual Frame/InputState/raw focus
provenance, пустые UI events, 60 виртуальных секунд idle, одну пачку 100 ordered
сообщений, один coalesced posted/wake и отсутствие дальнейшей работы без данных.
Скрытая логика видит текущие native focus/minimized сведения; hidden не
отождествляется с tray или native minimized автоматически.

Это логические counters при управляемом времени, не elapsed CPU, allocation,
RSS, native latency либо FPS. Безмышечная реактивность проверена headless,
а не визуальным native наблюдением. Windows DPI/IME, AltTab/RDP, display/session
transitions и Narrator/native AccessKit остаются отдельной ручной QA.

Финальное source-review изменённых window snapshot, queue close/admission,
Pacer overflow и chrome guard путей не обнаружило нового подтверждённого
data-loss/lifecycle blocker. Это self-review автора Host; peer review и общий
gate — отдельные свидетельства координатора, не подменяются этим выводом.
