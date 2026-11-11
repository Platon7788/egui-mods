# Changelog

## Не выпущено

- Исправлено: у интерактивной подсказки (`interactive(true)`) с включённым по умолчанию `suppress_while_pressed` нажатие внутри неё прятало подсказку — кнопку или ссылку в ней нельзя было нажать, текст — выделить. Теперь нажатие, начатое внутри открытой интерактивной подсказки, её не прячет; нажатие снаружи прячет, как раньше (`HintExt` и `HintAt`). Тест `button_inside_interactive_hint_is_clickable`.
- Тест `delayed_hint_wakes_by_timer_not_every_frame`: ожидание задержки будит отложенным `request_repaint_after`, а не перерисовкой каждого кадра.
- Второй потребитель — `egui-listing` (подсказки токенов и аннотаций через `HintAt::show_with`). README: превью вкладок `egui-tabs` на подсказки не переводится (живой масштабированный слой со своими режимами перерисовки).
- Исправлено: `HintAt::rect` с нефинитным прямоугольником ронял egui в отладочной сборке — теперь подсказки нет. Тесты `hint_at_non_finite_rect_stays_finite`, `disabled_widget_shows_no_hint`.
- Демо `examples/overlay_demo.rs` (`cargo run -p egui-hint --example overlay-demo`): все паки kit, подсказки всех видов, `HintAt` + `HintCache`, `Popup`, `CardStack`, контекстное меню; снимки `OVERLAY_DEMO_SHOT`/`OVERLAY_DEMO_SCENE`/`OVERLAY_DEMO_PACK`. Dev-зависимости: `egui-popup`, `egui-theme-kit` (`packs`, `overlay`), `eframe`, `wgpu`.
- Тест `interactive`: при `interactive(true)` подсказка остаётся открытой, когда курсор перешёл внутрь неё, при `false` — закрывается (`tests/hint.rs`). Первый потребитель — `egui-hex` (подсказка ячейки).

### Новый крейт

- `Hint` — содержимое подсказки как данные: строки `Title`/`Text`/`Dim`/`Warning`/`Kbd` (`HintKind`, `HintLine`), `monospace`, `warning_prefix` (глиф значка передаёт вызывающий), `is_empty`, `lines`. `Kbd` рисуется «клавишей» внутри своего прямоугольника.
- `HintCache<K>` — кэш по ключу: `get_or_build` собирает содержимое только при смене ключа, `clear`.
- `HintExt` для `egui::Response`: `hint`, `hint_opts`, `hint_with`, `hint_with_opts` — подсказка по наведению на `egui::Tooltip` со штатной задержкой `tooltip_delay` (своих таймеров нет).
- `HintAt::pointer` / `HintAt::rect` + `show` / `show_with` — ручной показ «всегда открыта», когда наведение определяет вызывающий.
- `HintOptions`: `max_width` (наружная, по умолчанию `OverlayMetrics::hint_max_width`), `suppress_while_pressed` (по умолчанию `true`), `interactive` (по умолчанию `false`), `metrics`.
- Скин красит только дочерний `Ui`, `Style` контекста не меняется; числа — через `sanitize`; открытая подсказка в простое не просит перерисовок.
