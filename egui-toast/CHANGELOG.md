# Changelog

## Не выпущено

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
