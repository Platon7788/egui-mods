# Changelog

## Не выпущено

- `text::Filled` — та же подстановка `{ключ}` для `Display`, без выделения памяти: для текстов, которые пишутся каждый кадр.
- `text::fill` — подстановка `{ключ}` в шаблон подписи (перенесена из `egui-hex`).
- `stack`: общий порядок Esc для окон, панелей и диалогов.
- **Поведение:** `shortcut::consume_first` при вводе в поле пропускает функциональные клавиши и сочетания, которые полю не нужны (`Ctrl+Enter`, `Ctrl+Shift+C`), и не отдаёт сочетаниям `Shift`+буква. `Ctrl+V` срабатывает и на картинку в буфере.
- `text::FontZoom`: масштаб шрифта жестом не зависит от частоты кадров.
- Исправлено: `atlas_probe` хранит зонд отдельно для каждого окна — при двух окнах кэши текста больше не сбрасываются каждый кадр.
- Исправлено: `MultiSelection::retain_prefix_shift` сдвигает якорь и при пустом выделении.
- У крестика очистки `filter_bar` виден фокус с клавиатуры.
- `shortcut::format_shortcut(ctx, &sc)`: единая подпись сочетания, клавиши знаков — самим знаком («Ctrl+,»). Перенесена из `egui-menu`, ею же подписывают `egui-nav` и `egui-hex`.
- `color::brighten(c, factor)`: умножение каналов с насыщением — общая вместо копий в `egui-modal` и `egui-toast`.
- `NavigationHistory`: `retain(|a| …)` (убрать точки закрытой вкладки), обход `iter` / `iter_back` / `iter_forward`, необязательный общий предел обеих сторон `set_total_capacity(Some(n))` / `total_capacity` (по умолчанию — прежний предел на сторону), шаги с пропуском недоступных точек `back_resolved` / `forward_resolved` — пропущенные уходят на другую сторону и не теряются. Тесты `retain_removes_points_from_both_directions_and_keeps_order`, `total_capacity_limits_both_directions_together`, `resolved_steps_skip_dead_points_without_losing_them`.
- Новый модуль `scroll`: остаток колеса для внешней прокрутки (`wheel_leftover`, перенесён из `egui-vtable`, `wheel_rest`, `leave_wheel_y`/`leave_wheel_x`) и автопрокрутка по времени (`frame_dt`, `autoscroll_rows`). Тест `autoscroll_distance_depends_on_time_not_on_frame_count`.
- Зависимости обновлены 01.12.2026: egui/epaint/emath 0.38.0 (eframe 0.38 в примерах); зонд атласа (`glyphs`) — `ColorImage::width()/height()/pixels()` вместо приватных полей; `OverlaySkin` — `Visuals::code.bg_color` вместо удалённого `code_bg_color`.
### Скин оверлея в памяти `Context` (2026-11-11)

- **Новое:** `OverlaySkin` реализует `Eq` (чисел с плавающей точкой в нём нет: тень epaint — целые) — темы с полем скина (`EditorTheme` в `code-editor`) остаются `Eq`.
- **Новое:** `OverlaySkin::install(&ctx, skin)` / `uninstall` / `installed` / `current` — запасной путь для кода без доступа к теме виджета (хост, внешние оверлеи): один скин на `Context` в его временной памяти (между запусками не сохраняется), `current` без установки — `from_style(&ctx.global_style())`. Виджеты репозитория ctx-скин неявно не читают: их источник — поле `overlay` темы. Нельзя звать внутри замыканий `ctx.input`/`ctx.memory` (повторный захват блокировки). Тесты `ctx_install_roundtrip_current_and_uninstall`, `ctx_skin_is_per_context`, `ctx_skin_does_not_touch_widget_style`.

### Ревью API оверлеев (2026-11-11)

- `OverlaySkin` — `Copy` (все поля — значения): скин захватывают в замыкания стиля без `clone`. Клиппи `clone_on_copy` у потребителей: `skin.clone()` → `*skin`/`skin`.
- `OverlayMetrics::content_width(outer)` / `outer_width(content)` — перевод между наружной шириной панели и шириной содержимого внутри рамки `frame_with` (отступ + обводка 1 px); `card_width` и `hint_max_width` документированы как наружные.

### Скин оверлеев (2026-11-10)

- `overlay::OverlaySkin` — единый скин подсказок и панелей как данные (`dark`, `light`, `from_style`), `apply(&mut Style)` красит локальный стиль дочернего `Ui` (шрифты и `spacing` не трогает, идемпотентно), `frame`/`frame_with` — рамка панели. Правило состояний кнопок: наведение — `hover_bg` и акцентный текст без акцентной заливки и без `expansion`, нажатие и фокус клавиатуры (одно состояние `active` у egui) — темнее, акцентный текст и рамка 1 px акцента внутри, без акцентной заливки.
- `overlay::OverlayMetrics` — отступ, зазор стека, ширины карточки и подсказки, отступ от края региона; `sanitized()` лечит `NaN`/`∞`/отрицательные.

### Общие сочетания клавиш (2026-11-01)

- `shortcut::consume_first(ctx, &[(KeyboardShortcut, T)]) -> Option<T>` — единая политика глобальных сочетаний пунктов, вынесенная из `egui-menu` без изменения поведения (теперь и у `egui-nav`): сначала больше Alt/Shift, `Ctrl+C/X/V` по `Event::Copy/Cut/Paste`, при фокусе в `TextEdit` сочетания без модификаторов и клавиши поля не перехватываются, сработавшее съедается.

### egui 0.37 (2026-10-17)

- Демо: eframe на wgpu (DX12, `wgpu_no_default_features` + wgpu `dx12`/`wgsl`, как у egui-host) вместо glow — OpenGL из графа примеров убран.
- Переход на egui/epaint/emath 0.37.0 (eframe 0.37 в примерах): `Id::unique` вместо устаревшего `Id::new`, `Ui::scope_id`/`UiBuilder::scope_id` вместо `id`, `egui::Role` вместо `WidgetType`.
- `filter_bar`: `TextEdit::align(Align2::LEFT_CENTER)` вместо устаревшего `vertical_align`; документация `take_copy_request_with`: в egui-winit 0.37 Ctrl+Shift+C приходит как `Key::C`, а не `Event::Copy`.

### Центрирование текста на пиксельной сетке (2026-10-14)

- **Ломающее:** `text::ink_centered` и `text::line_centered` принимают
  `pixels_per_point` и возвращают угол галлеи, привязанный к физическому пикселю.
  Дробный угол сдвигал уже выровненные глифы на долю пикселя: при 125 % и 150 %
  надпись стояла на физический пиксель выше или ниже середины (виден с
  шрифтами вроде Inter). Миграция: передать `painter.pixels_per_point()`.
- `text::caps_centered(painter, center, galley)` — центр по прописным буквам
  шрифта (чернила опорной «H»): подписи соседних кнопок делят базовую линию и
  стоят по оптической середине независимо от выносных элементов и метрик строки.

### Удаление legacy (2026-10-13)

- **Ломающее:** модуль `retention` удалён (`RetentionBuffer`, `EvictionReport`,
  `EvictionPolicy`, `FifoOldest`, `BucketedFifo`, `Custom`). Миграция:
  FIFO-поток — `egui_vtable::StreamSource` (на `RingBuffer`); нетипичное
  вытеснение — собственное хранилище.
- **Ломающее:** `MultiSelection::apply_eviction` и `retain_below_shift`
  удалены. Миграция: `retain_prefix_shift(1)` (или `retain_prefix_shift(n)`).
- **Ломающее:** `tsv::write_tsv` удалён, `tsv::write_cell` стал внутренним.
  Миграция: `BoundedTsv`.
- **Ломающее:** у `NavigationHistory<A>` нет параметра по умолчанию.
  Миграция: `NavigationHistory<Anchor>`.

### Заявка VectRE ADOPT-1 №4: режим счёта фильтра (2026-10-13)

- `filter_bar::FilterCount { WhenFiltered (по умолчанию), Always, Never }` и
  поле `FilterBarOptions::count`. Заменяет запрошенный `always_count: bool`:
  три состояния вместо пары взаимоисключающих флагов. Поведение по умолчанию
  прежнее.
- **Ломающее:** свободная функция `count_visible(text, shown, total)` удалена.
  Миграция: `FilterCount::WhenFiltered.is_visible(text, shown, total)`
  (или `options.count.is_visible(..)`).

### Аудит 2026-10-12, этап 2: дублирование, паритет, мёртвый код

Новые общие модули (до этого копировались в `egui-vtable` и `egui-vtree`):

- `pointer`: `first_release` / `first_release_in` — первое отпускание кнопки
  кадра (кнопка и авторитетная координата); `PrimaryRelease::of` — разбор для
  жестов основной кнопки (`primary` / `other`).
- `mask`: `same_mask` (маски `Arc<[bool]>` равны по указателю) и
  `MaskIdentity` для отметок актуальности (держит `Arc`, нет ABA).
- `nav`: `NAV_KEYS`, `nav_target` (↑ ↓ PgUp PgDn Home End → позиция в порядке
  показа), `ensure_visible`, `PositionCache` / `cached_position` (кэш позиции
  курсора), `first_editable_column`.
- `tsv`: `write_cell` стал публичным; добавлены `BoundedTsv`, `publish`,
  `bounded_count` и типы бюджета `CopyLimits`, `CopyLimitKind`,
  `CopyRejection`, `CopyOverflow`, `CopyTruncated` (раньше жили в
  `egui-vtable`, которая реэкспортирует прежние пути).

Миграция: только для кода, который брал `BoundedTsv` / `publish` /
`bounded_count` из `egui_vtable::clipboard`: `publish` и `bounded_count`
теперь `egui_mods_core::tsv::*` (`egui_vtable::clipboard::BoundedTsv` и типы
`Copy*` остались реэкспортом). Потребители (VectRE) используют только
`BoundedTsv` — менять нечего.

### Фокус и цвета на акценте (2026-10-12)

- `filter_bar`: рамка поля в фокусе — `widgets.active.bg_stroke` (акцент темы), а не
  `selection.stroke` (цвет текста на выделении — серый в паках); по-прежнему `Inside`.

### Заявки E-NxT №6, №8 (2026-10-12)

- Модуль `chrome`: метрики и рисование заголовка окна (`TITLE_H` 26,
  `TITLE_PAD_X`, `BTN_HIT`, `CORNER_RADIUS`, `TITLE_FONT_SIZE` 13.5, `close_rect`,
  `close_btn`, `focus_ring`, `paint_title_bar`) — единый источник для
  `egui-window` и `egui-modal` (`ModalHeader::Window`). Рамка фокуса кнопки
  заголовка — 1 px Inside по самому прямоугольнику (раньше `shrink(1)`).

### Заявка NxT-REDB Studio №5 (2026-10-12)

- `FilterBarOptions::char_limit: Option<usize>` — предел строки фильтра в
  символах (Unicode scalar), как `TextEdit::char_limit`: ввод и вставка
  обрезаются по границе символа. По умолчанию `None` — прежнее поведение.

### Заявка E-NxT `filter_bar` №3 (2026-10-12)

- `filter_bar`: текст и подсказка по центру поля по вертикали
  (`TextEdit::vertical_align(Align::Center)`). При `interact_size.y` больше
  естественной высоты строки они были прижаты к верху, а счёт и крестик — по
  центру. Тест `text_and_hint_are_centered_in_a_tall_bar`; в демо — строка с
  высоким полем.

### Заявки VectRE UI-4 №3–4 (2026-10-12)

- `input::take_copy_request_with(&Ui) -> Option<Modifiers>`: модификаторы
  команды копирования (голый `Event::Copy` — а именно так egui-winit присылает и
  Ctrl+C, и Ctrl+Shift+C — даёт удерживаемые сейчас `InputState::modifiers`,
  меню без клавиш — `NONE`; аккорд — модификаторы события; несколько команд сливаются, `shift` побеждает), чтобы хост отличал
  Ctrl+C от Ctrl+Shift+C. `take_copy_request` — обёртка над ним; потребляемые
  события и `consume_key_exact` / `consume_digit_exact` не изменены.
- Модуль `filter_bar`: `filter_bar(ui, &mut String, FilterBarOptions)` — поле
  фильтра с вектором-лупой, подсказкой, «N из M» внутри поля (когда фильтр задан
  или строки скрыты) и кнопкой очистки. Подписи не зашиты: `FilterBarLabels`
  (`RU` по умолчанию, `EN`, либо свой `count: fn(shown, total) -> String`).
  Ничего не просит перерисовать сам. Курсор `Ui` встаёт за всем полем и в горизонтальной раскладке (`ui.place`);
  `Id` кнопки очистки выводится из выделенного ответа, два поля в одном `Ui` не
  конфликтуют; кнопка очистки — `WidgetType::Button` с `labels.clear`, счёт
  отдан скринридеру меткой самого поля; на узкой ширине сначала скрывается
  счёт, затем сжимается поле (не заходит под крестик); Esc в поле очищает
  текст, в пустом — снимает фокус. Реэкспортируется из `egui-vtable` и
  `egui-vtree`.
- `input::consume_key_exact(&mut InputState, Modifiers, Key) -> bool` — съесть
  нажатие клавиши только при точных модификаторах (`matches_exact`), в отличие
  от `consume_key`, терпящего лишние Alt/Shift; текст того же нажатия
  (`Alt+1` → `"1"`) съедается вместе с ним.
- `input::consume_digit_exact` — то же, но совпадает и по физической клавише
  (цифры на AZERTY / QWERTZ приходят логически как `{`, `Minus` и т. п.).
- `atlas_probe` теперь возвращает непрозрачное поколение по удерживаемой Arc зонда вместо хэша UV. Обнаруживает детерминированное пересоздание Fonts с теми же UV, смену TextOptions/DPI/Context; исключён stale retained text cache. Общий Rig проверяет смену содержимого по старому UV; повторный запрос прохода остаётся memo hit.

- `input::filter_button_activation` пропускает только свежий plain Enter/Space
  при native focus либо независимый AccessKit Click; отсекает modified/repeat
  fake-click без потребления ввода и без изменения pointer click/UI-фокуса.
  Без fake-флага не читает InputState; более строгая native-blur политика
  остаётся у вызывающего виджета.

### Исправлено (C01 — диапазоны и ветвление истории, 2026-10-08)

- `visible_rows` гарантирует упорядоченный ограниченный диапазон при NaN/±∞
  и предельных конечных значениях; невалидные размеры дают пустой диапазон.
  NaN/−∞ прокрутки означают начало, +∞ — конец при корректных размерах.
- `NavigationHistory::push` очищает redo даже при дедупликации вершины back:
  новый переход больше не сохраняет старую ветку вперёд вопреки контракту.

- `input::take_copy_request` объединяет native `Event::Copy` и Ctrl/Command+C
  в одну потребленную команду; AltGr и unrelated события сохраняются даже
  в смешанном кадре. Permission/focus/selection/editor gates остаются у caller.

- MultiSelection::retain_prefix_shift: пакетный FIFO сдвиг по сжатым интервалам,
  без обхода каждого выбранного индекса; старый single-eviction helper делегирует ему.

### Индексированные закладки (2026-10-07)

- `Bookmarks::indexed_addresses` возвращает разделяемый неизменный Arc-снимок
  отсортированных адресов. Первый запрос после изменения состава — O(N),
  повторные — O(1); смена слота не перестраивает индекс. Мутации, clone и
  замена store проверены моделью, прежний Debug вывод сохранен.

### Интервальное выделение (2026-10-07)

- `MultiSelection::replace_ranges` заменяет множество объединением диапазонов
  без обхода отдельных индексов; объединяет пересечения/соседство, сохраняет
  допустимый якорь и возвращает фактическое изменение. Поколение, как у
  `replace`, растет всегда. Добавлены randomized/model и MAX проверки.

### История переходов (2026-10-06)

- `NavigationHistory::set_capacity` меняет глубину обоих направлений без
  сброса истории. При уменьшении сохраняются ближайшие точки и их порядок;
  нулевая глубина приводится к 1, как в конструкторе. Метод не требует
  `Clone` или `PartialEq` от типа якоря.

### Зависимости (2026-10-06)

- Минимальная версия Rust — 1.99; зависимости workspace и dev-зависимости
  приведены к актуальным стабильным выпускам.

### Правило `unsafe`

- Безусловный `forbid(unsafe_code)` заменён на `deny(unsafe_code)`:
  допустимы обоснованные локальные исключения по правилам workspace.

### Изменено (профилировщик)

- `history::NavigationHistory<A = Anchor>` обобщена по типу якоря: `A` —
  любая точка (адрес, окно времени, путь в дереве); `push` требует
  `A: PartialEq`, остальное — без ограничений. Параметр по умолчанию —
  прежний адресный `Anchor`, поэтому `NavigationHistory` без параметра и
  весь прежний код (`egui-hex`, `egui-listing`) компилируются без правок.
  Новые методы: `capacity`, `peek_back`, `peek_forward`.
- `glyphs::atlas_probe` запоминает отпечаток на проход контекста (память
  `egui::Context` по шрифту, ключ — номер прохода, вьюпорт, масштаб):
  атлас пересоздаётся только в `Fonts::begin_pass`, поэтому повторные
  вызовы за проход отдают значение без раскладки зонда и без аллокаций;
  раскладка — один раз на проход на шрифт. API прежний.

### Добавлено

- Модуль `text`: `elided_job` (однострочная `LayoutJob` с многоточием
  средствами egui), вертикальное центрирование галлеи двумя способами —
  по чернилам (`ink_center_y`, `ink_centered`; у галлеи без видимых
  глифов — центр строки вместо `NaN`) и по метрикам строки
  (`line_center_y`, `line_centered`), шаг масштаба шрифта
  `zoomed_font_size`. Заменяет копии в `egui-tabs`, `egui-window`,
  `egui-modal`, `egui-vtable`, `egui-listing`, `egui-hex`.
- Модуль `sanitize`: `finite_or`, `non_negative_or`, `positive_or`,
  `clamp_or` (обобщены по `f32`/`f64` через запечатанный трейт `Real`),
  `is_positive_size`. Заменяют однострочные санитайзеры (`nonneg`, `fin`,
  `secs`, `if v.is_finite() { … } else { … }`) в виджетах.
- Модуль `fmt`: `push_hex_byte`, `push_hex_bytes` — hex-запись байтов
  через разделитель без `fmt::Write` (общая для `egui-hex` и
  `egui-listing`).
- Модуль `paint`: `cross` — крестик «закрыть» двумя диагоналями (общий
  для `egui-window`, `egui-modal`, `egui-tabs`).
- `color`: `blend_opaque` (была копией в `egui-listing` и `egui-window`),
  `with_alpha` (две копии в `egui-graph`), `mix_toward` (приглушение в
  `egui-listing`, осветление пульса в `egui-graph`).
- Модуль `color`: `relative_luminance`, `contrast_ratio` (WCAG 2.x),
  `best_ink`, `best_ink_on`, `contrast_ink`, `readable_on`, константы
  `DARK_INK`/`LIGHT_INK`/`AA_TEXT`/`AA_NON_TEXT`. Общий источник для
  `egui-vtable`, `egui-tabs`, `egui-modal` (раньше — три копии, часть по
  порогу BT.601).
- `RingBuffer::sort_unstable_by` — сортировка без аллокаций.
- `RingBuffer`: `impl Debug`, `IntoIterator` для `&RingBuffer` /
  `&mut RingBuffer`; `Iter` / `IterMut` — `DoubleEndedIterator` и
  `FusedIterator`, `Iter` — `Clone`.
- `EvictionReport::len_before()`, `EvictionReport::iter()` (обход жертв без
  аллокаций), `EvictionReport::contains(old)`.
- `MultiSelection::replace_range(range)` — «выбрать всё» за O(1);
  `MultiSelection::ranges()` — обход выделения сплошными отрезками.

### Исправлено

- `RingBuffer`: двойной drop (UB) при панике в `Drop` элемента. Паника во
  время вытеснения в `push` или во время `clear` раскручивала стек в
  `Drop for RingBuffer`, который дропал тот же слот повторно. Буфер
  переписан без `unsafe` (см. «Изменено»); элемент теперь сначала
  изымается и только потом дропается, буфер консистентен в момент паники.
- `RetentionBuffer::push` с политикой (`Custom` и любой своей), вернувшей
  индексы `>= len` (например `0..k` при `k > len`), паниковал в
  `drain(..k)`, а выход за границу попадал в `EvictionReport` и портил
  `remap_index` / `apply_eviction`. Такие индексы теперь отбрасываются
  (вместе с сортировкой и удалением повторов).
- `Bookmarks::next_after(u64::MAX)` — переполнение `addr + 1` (паника в
  debug). Теперь сразу циклический переход к первой закладке.
- `NavigationHistory::forward` не ограничивал стек «назад» по `cap`
  (симметрично `back`).
- Документация: `RingBuffer` обещал «ни одной аллокации кроме `new`», хотя
  стабильная `sort_by` берёт временный буфер; неверная intra-doc ссылка
  `TableState::shift_indices_for_eviction` в `RingBuffer::push`; описание
  крейта упоминало несуществующий «кэш галлей». README утверждал, что
  `atlas_probe` — единственная часть крейта на типах egui и что крейт «без
  цветов» (модуль `color` уже работал с `Color32`); раздел про `color` был
  написан по-русски среди английского текста; в разделе «Не выпущено» было
  два подраздела «Добавлено».

### Изменено

- `RingBuffer` реализован на `VecDeque`, заранее выделенном под
  `capacity`: при заполненном буфере `push` = `pop_front` + `push_back`,
  перевыделения не бывает (покрыто тестом) — O(1) без аллокаций, как и
  раньше. `remove` стал O(min(i, n − i)) вместо O(n). Ручные
  `unsafe impl Send/Sync` убраны — auto traits выводятся сами (`IterMut`
  теперь тоже `Send`/`Sync` при подходящем `T`).
- Крейт целиком под `#![forbid(unsafe_code)]`.
- `MultiSelection` хранит выделение интервалами (`BTreeMap<start, last>`)
  вместо `BTreeSet<usize>`: Shift+click / «выбрать всё» на 1 млн строк —
  O(1) памяти, `len` — O(1), `retain_below` (вызывается каждый кадр) —
  O(log k) без обхода всего множества, `retain_below_shift` — O(k) вместо
  O(n log n). Семантика всех публичных методов (порядок обхода, якорь,
  поколение, возвращаемые флаги) сохранена и сверяется рандомизированным
  тестом с прежней реализацией.
- `EvictionReport` от `RetentionBuffer::clear` / `set_capacity` хранит
  диапазон жертв, а не вектор: очистка 1 млн строк больше не выделяет 8 МБ.
  `victims()` для таких отчётов материализует срез лениво при первом вызове.
- `RetentionBuffer`: удаление произвольного набора жертв — один проход
  `retain` со слиянием по сортированному списку вместо `HashSet`.
- `tsv::write_cell` копирует куски без управляющих символов целиком.
- Из зависимостей убраны неиспользуемые `epaint` и `emath`.
