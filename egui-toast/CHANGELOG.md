# Changelog

## Не выпущено

- `Toast::accent(color)` и `ToastEdit::set_accent(Option<Color32>)`: свой цвет полосы; по умолчанию — цвет вида.
- Срок стоит и пока клавиатурный фокус на кнопке действия или крестике (прежде — только под курсором): уведомление не исчезает под пользователем клавиатуры.
- Исправлено: огромный конечный срок (`duration`, `set_duration`, `default_duration`, `extend_timer`) приводил к панике `Duration::from_secs_f64`; теперь такое уведомление просто не будит окно.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах).
### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.

### Удаление устаревшего (2026-10-13)

- **Ломающее:** `Toast::closable` удалён -> `Toast::close_button`.
- **Ломающее:** `ToastInfo::action_label` удалён -> `info.actions.first().map(|a| a.label.as_str())`.
- **Ломающее:** `Toasts::visible(ctx)` удалён -> `toasts.queued().filter(|t| t.shown)`
  (то же содержимое и тот же `remaining`; нужен `&mut Toasts`).
- **Ломающее:** `Toasts::card_id` удалён -> `Toasts::card_rect(ctx, id)`.

### Заявки VectRE ADOPT-1 №6–8: очередь без кадра и данные кнопок (2026-10-13)

- `Toasts::queued(&mut self) -> impl Iterator<Item = ToastInfo>` — вся очередь
  по порядку (показанные и ждущие), без закрываемых; без `Context` и без
  рисования. Сначала забирает канал `ToastSender` тем же `drain`/`insert`, что и
  `show` (группировка, ids, правки), поэтому отправленное из потока видно без
  кадра. Кадр не запрашивается; следующий `show` ведёт себя как без `queued`.
- `ToastInfo::shown` (нарисовано в последнем кадре; у `visible` всегда `true`).
  `remaining`: у показанных — на момент последнего кадра (без часов не
  экстраполируется), у ждущих `None` (срок не идёт до показа), липкие тоже
  `None` — различайте по `shown`. Снимок строится одной функцией для `visible`
  и `queued`.
- `Toast::action_with(id, label, payload)` / `ToastEdit::add_action_with`;
  `ToastPayload` (`Arc<dyn Any + Send + Sync>`, `new`, `downcast_ref`,
  `downcast`, `Debug` = «ToastPayload(..)», равенство по `Arc::ptr_eq`);
  `ToastAction::payload`. Правка/слияние группы заменяют кнопки вместе с
  данными. Работает через `ToastSender` из других потоков.
- **Ломающее:** `ToastEvents::action` — `Option<ToastActionEvent>`
  (`#[non_exhaustive]`: `toast`, `id`, `payload`) вместо `Option<(ToastId, u64)>`.
  Миграция: `if let Some((toast, id)) = ev.action` →
  `if let Some(ToastActionEvent { toast, id, .. }) = ev.action`.
- **Ломающее:** `ToastInfo` и `ToastAction` стали `#[non_exhaustive]`
  (литералы вне крейта больше не собрать; чтение полей не меняется);
  `ToastAction` получил поле `payload`.

### Заявки VectRE ADOPT-1 (2026-10-13)

- **Правка на месте.** `Toasts::update(id, |t: &mut ToastEdit| ..) -> bool` и
  `update_in(ctx, ..)` (+ `request_repaint`). `ToastEdit`: `set_text`,
  `set_kind`, `set_detail`/`clear_detail`, `add_action`/`clear_actions`,
  `count`, и явный срок: `restart_timer` (полный срок с ближайшего кадра),
  `extend_timer(secs)`, `set_duration(secs)`, `set_sticky`. Карточка не
  пересоздаётся: место, порядок, кэш высоты и анимация появления прежние.
  Срок без явного вызова не трогается. `false` для неизвестного или уже
  закрываемого id.
- **Группировка повторов (opt-in).** `Toast::group_key(key)`: повтор с тем же
  ключом вливается в стоящее (или ждущее) уведомление группы — содержимое
  берётся из нового, место прежнее, срок заново, внутри карточки «×N»
  (приглушённым цветом в той же строке; в метку AccessKit тоже).
  `Toasts::push` возвращает id существующего; `push_outcome -> ToastPush
  { id, merged, count }` говорит, влилось ли (например, чтобы журналировать
  только первое). Без ключа поведение прежнее. Через `ToastSender` слияние
  происходит при разборе канала, возвращённый `send` id объединённого
  повтора отдельного уведомления не создаёт (события приходят с id
  стоящего).
- `ToastLabels::repeat` — шаблон счётчика, `{n}` → число, по умолчанию
  `×{n}` (поле добавлено; литералов `ToastLabels { .. }` в потребителях нет —
  использовать `..ToastLabels::ru()`).
- **Список показанных.** `Toasts::visible(ctx) -> impl Iterator<Item =
  ToastInfo>`: `id`, `kind`, `text`, `detail`, `action_label`, `actions`,
  `remaining` (на время последнего кадра, на паузе стоит; `None` — липкое),
  `count`. Чистое чтение: не рисует, не просит кадров.
- Перерисовка: срок продлён — ближайший `show` пересчитывает единственный
  `request_repaint_after` под новый срок; уведомление истекает вовремя без
  ввода (проверено прыжками по заказанным задержкам).
- Тесты (`src/tests/adopt1.rs`): `update_edits_in_place_without_moving_or_replaying_entrance`,
  `update_unknown_or_closing_id_is_false`,
  `update_changes_tone_detail_and_action_visible_in_listing`,
  `update_extend_timer_expires_on_time_without_input`,
  `update_restart_timer_counts_full_duration_from_next_frame`,
  `update_sticky_to_timed_and_back_keeps_event_driven`, `update_in_requests_repaint`,
  `group_key_coalesces_repeats_and_counts`, `group_merge_takes_latest_content_and_keeps_slot`,
  `group_merge_extends_timer_and_expires_on_time_without_input`,
  `merge_under_hover_keeps_pause_and_resumes`,
  `without_group_key_repeats_are_separate_and_default_unchanged`,
  `group_does_not_merge_into_closing_toast`, `queued_toast_merges_too`,
  `sender_with_group_key_merges_on_drain`,
  `repeat_label_is_localizable_and_counter_is_in_accesskit_label`, `count_saturates`,
  `visible_lists_shown_toasts_in_queue_order_with_remaining`,
  `visible_is_a_pure_read_without_repaint_side_effects`,
  `visible_remaining_is_frozen_while_paused`, `visible_drops_dismissed_and_expired`.

### Фокус и цвета на акценте (2026-10-12)

- Крестик закрытия при клавиатурном фокусе рисует рамку 1 px `Inside` ровно по
  зоне нажатия (`egui_mods_core::chrome::focus_ring`, цвет — `ToastTheme::info`,
  в мосте палитры это акцент); раньше фокус отличался только яркостью глифа.

### Новый крейт (VectRE UI-5 №2, UI-6 №6, 2026-10-12)

- Очередь уведомлений `Toasts` / `Toast`: виды Info/Success/Warning/Error,
  пояснение, кнопки действий (`ToastEvents::action`), крестик, автозакрытие
  с паузой под курсором, угол привязки, лимит видимых, тема `ToastTheme`,
  подписи `ToastLabels::{ru, en}`, узлы AccessKit (`Alert`/`Status`).
- Событийная перерисовка: ни одного кадра при пустой очереди и при липких
  или наведённых уведомлениях; иначе один `request_repaint_after` до ближайшего
  срока (проверено тестами: задержка перерисовки — `Duration::MAX`).
- Мост темы: `egui_theme_kit::widgets::toast_theme` (фича `toast`).

### Доработка по ревью (2026-10-12)

- Событие `action`/`dismissed` сообщается один раз — в проходе, где случилось
  (раньше в двухпроходном кадре повторялось: `frame_events`-реплей убран).
- Раскладка стека: по `Area` на карточку по кэшу высот (угол привязки +
  накопленные смещения). Новая карточка измеряется и встаёт на место в том же
  кадре (`request_discard`, иначе `request_repaint`); цикл ограничен: высоты
  зависят только от содержимого. Зазоры между карточками не перехватывают
  клики и прокрутку (раньше один `Area` на весь стек).
- `Toasts::sender(&ctx) -> ToastSender` (`Clone + Send`): `send(toast)`
  кладёт в канал и будит UI; `show` забирает канал. Ids общие с `push`.
- Узлы AccessKit карточек стабильны (`id_salt(("card", id))`).
- Скачок времени (кадр позже пробуждения больше чем на 1 с) и окно не в фокусе
  ставят сроки на паузу; уведомления не истекают невидимыми.
- Наведение на любую карточку ставит на паузу весь стек.
- Переименования: `Toast::closable` -> `close_button` (`closable` оставлен
  устаревшим псевдонимом); `DismissReason` -> `ToastDismissReason`.
- `Toasts::card_rect(ctx, id)` / `close_button_rect(ctx, id)` для тестов
  приложения (как в `egui-modal`).
- Документировано: тосты (`Order::Tooltip`) остаются кликабельными над модалками.
- Меньше аллокаций за кадр: тема не клонируется, подпись AccessKit
  собирается только при включённом AccessKit, без временных `Vec`.
- Тесты: `multipass_frame_reports_action_once`,
  `push_into_visible_stack_lays_out_in_one_frame`, `close_relayouts_in_one_frame`,
  `gap_between_cards_does_not_block_underlying`, `sender_from_thread_delivers_and_wakes`,
  `accesskit_ids_are_stable_when_stack_changes`, `time_jump_does_not_expire_unseen`,
  `unfocused_window_pauses_expiry`, `hover_pauses_whole_stack`.
