# Changelog

## Не выпущено

- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах).
### Подсказка по фокусу (2026-11-11)

- **Новое:** `HintOptions::on_focus(bool)` (по умолчанию `false`) — подсказка виджета, пока он в клавиатурном фокусе (фокус получен не нажатием указателя): после `tooltip_delay` стиля, под виджетом (`BOTTOM_START`, запасное — над ним), в той же области, что подсказка по наведению, — наведение и фокус не дают двух подсказок. Гаснет от нажатия указателя, ввода текста и любой клавиши, кроме `Tab`/стрелок, не показывается при открытом попапе egui; возвращается только после нового получения фокуса. Одна отложенная перерисовка на конец задержки, после показа простой без перерисовок. На `HintAt` не влияет. Тесты `tab_focus_shows_hint_after_delay_then_idles`, `focus_hint_is_off_by_default`, `mouse_click_focus_shows_no_hint`, `typing_dismisses_focus_hint_until_next_focus`, `hover_and_focus_give_one_hint`.
- **Исправлено (ревью этапа 12):** состояние подсказки по фокусу ведётся и пока открыта подсказка по наведению — раньше Tab-фокус, полученный под указателем, не взводился, а ввод под указателем её не гасил (после ухода указателя она возвращалась). Тест `typing_while_hovered_dismisses_focus_hint`.

### Ревью API (2026-11-11) — ломающие изменения

- **Ломающее:** `HintExt` цепочечный, как `on_hover_ui`: `hint(self, &skin, &Hint) -> Response`, `hint_opts`, `hint_text(self, &skin, impl Into<String>)` (строка собирается только при показе), `hint_ui`, `hint_ui_opts`; прежний результат `Option<InnerResponse<R>>` — у низкоуровневых `show_hint`/`show_hint_ui`. `hint_with`/`hint_with_opts` удалены. `ui.button("Save").hint(..).clicked()` компилируется. Тест `hint_ext_chains_and_keeps_the_response`, `hint_text_shows_text_in_skin_color`.
- **Ломающее:** `Hint` — переиспользуемый буфер: методы добавления берут `&mut self` и возвращают `&mut Self` (`title`/`text`/`dim`/`warning`/`kbd`/`push(HintKind, ..)`), `clear()` (строки; шрифт и префикс остаются), `take()` (забрать по значению из цепочки), поле `lines` открыто. `monospace(bool)` заменён на `font(HintFont::{Proportional, MonoTitle, Mono})`. Префикс `warning_prefix` приписывается строке `Warning` при сборке (`push`), а не `format!` в каждом кадре показа; действует на строки, добавленные после вызова. `HintKind`, `HintLine`, `HintFont` — `#[non_exhaustive]`. Эти типы реэкспортируют `egui-hex`, `egui-listing` и `egui-graph` вместо своих копий. Тесты `hint_buffer_clear_keeps_font_and_prefix`, `mono_title_font_only_affects_the_title`.
- **Новое:** `HintOptions::when(HintWhen::{Enabled, Disabled, Always})` — подсказка выключенного виджета (по умолчанию `Enabled`, как раньше). Тест `hint_when_controls_enabled_and_disabled_widgets`. Закрывает п. 17 `VECTRE-FEEDBACK.md`.
- **Новое:** `HintOptions::max_text_width` (ширина текста; наружная = текст + отступ и обводка скина) рядом с наружной `max_width`. Тест `max_text_width_adds_the_frame`.
- **Новое:** `HoverDelay<K>` — задержка наведения по ключу для `HintAt` (по умолчанию `style.interaction.tooltip_delay`, своя — `with_delay`/`set_delay`; смена ключа в пределах `tooltip_grace_time` после последней подсказки egui — без задержки; в ожидании ровно одна `request_repaint_after`). На нём `egui-hex`, `egui-listing`, `egui-graph`. Тест `hover_delay_waits_once_then_idles_and_honours_grace`.
- Исправлено: `HintAt::rect` в слое с трансформацией (превью, круговое меню) ставил подсказку по локальным координатам — теперь применяется `layer_transform_to_global`. Тест `hint_at_rect_applies_the_layer_transform`.
- **Новое:** `HintCache::get`/`insert`. Тест `hint_cache_get_and_insert`. `#[must_use]` на `HintAt`, `HintOptions`, `Hint::new`.
- Документация: `id` у `HintAt::pointer`/`rect` — роль, не содержимое (egui не освобождает слои подсказок).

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
