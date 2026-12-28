# Обратная связь от VectRE (потребитель крейтов)

Живой список: VectRE подключает крейты как path-dep (`../egui-custom-mods/<crate>`, без пина) и
записывает сюда, что мешает при интеграции. Пункты с ☐ открыты, ☑ — закрыты на вашей стороне.

## egui-vtable (интеграция 2026-09-19, VectRE задачи A7/A8 — Сегменты и Функции)

- ☑ **Сетка при дробном скролле.** Строки рисовались с `- scroll_y` (`widget.rs` ≈403), горизонтальные линии —
  без него (`draw_grid`); при колесе (`scroll_row -= dy / row_h`) текст оказывался между линиями. По отчёту
  исполнителя исправлено 01:15. Остаток — п. 7.
- ☑ 1. **Нет контекста таблицы в `TableRow::cell`.** Разрядность образа (8/16 hex-цифр VA) приходится хранить в
  каждой строке (`FunctionRow.bits`) и держать равной вкладке; для Сегментов — обёртка на кадр. Просьба:
  `virtual_table_with<C>(…, ctx: &C, …)` / `TableRow<Ctx>` — чтобы строка не носила per-table данные.
- ☑ 2. **`Sizing::Auto` меряет только подпись заголовка.** Колонка с VA (16 моноширинных цифр) под `Auto` обрезалась
  бы в «…». VectRE считает `min` сам: `glyph_width('0')·digits + 2·CELL_PAD_X + arrow_w`, копируя приватные
  константы. Просьба: `Sizing::Chars(n)` (ширина по n символам моноширинного шрифта) или content-aware `Auto`;
  `CELL_PAD_X`/ширину стрелки сортировки — сделать `pub`.
- ☑ 3. **`TableState` не отдаёт число/индексы видимых (отфильтрованных) строк** — `state.index` `pub(crate)`,
  хотя `IndexCache` сам `pub` с `len()/iter()/source_at()`. Нужно для подсказки «показано N из M» у поля фильтра.
  Просьба: `TableState::visible_len()` и `visible() -> &IndexCache` (или итератор).
- ☑ 4. **`compare` без направления.** Виджет переворачивает `Ordering` при убывающей сортировке, поэтому «`None`
  (неизвестная длина) всегда последними» недостижимо: при убывании они первые. Просьба: `compare(&self, other,
  col, asc: bool)` или подсказка `nulls_last` в `ColumnDef`.
- ☑ 5. **`SCROLLBAR_W` приватная** — тест VectRE «полоса не поверх текста» хардкодит 10. Просьба: `pub const`.
- ☑ 6. **Контекстное меню шапки:** подпись «Колонки» зашита по-русски; меню показывается даже когда ни одна
  колонка не `hideable` (у VectRE все `hideable(false)`). Просьба: не вешать меню без скрываемых колонок;
  подпись — через `TableTheme`/`TableConfig` (у VectRE есть RU/EN).
- ☑ 7. **`scroll_to_row` даёт дробный `scroll_row`** (`pos - rows_fitting/2`, `rows_fitting` не округлён) → строки
  на дробных пикселях, текст мылится. Просьба: округлять `scroll_row` в `scroll_to_row` и при шаге колеса
  (IDA-подобный построчный скролл; либо `TableConfig::snap_scroll: bool`).
- ☑ 8. **`IndexCache::rebuild` сортирует дважды** (сначала без tie-break, потом с ним) — первая сортировка лишняя.
- ☑ 9. **`cargo fmt --all` из потребителя ходит в path-dep** (`--all` = «все пакеты и их локальные path-зависимости»)
  и находит не-rustfmt-чистые файлы крейтов. VectRE перевёл свои ворота на `cargo fmt --check` без `--all`;
  на вашей стороне — прогнать `cargo fmt` по репозиторию, чтобы `--all --check` у потребителей был зелёным.

### Добавлено после A8b (Импорты по DLL, Экспорты, Типы — 2026-09-19 02:30)

- ☑ 10. **Группировка / внешний порядок.** Сгруппированный список (Импорты по DLL) приходится сплющивать
  на стороне потребителя и гасить `compare`/`matches` (`Equal`/`true`), а заголовок всё равно крутит два
  `sort_by` по всем-`Equal` строкам (`index.rs` ≈104–118: первый проход избыточен, второй повторяет его с
  тай-брейком). Просьба: режим «сортировка внешняя» — `ColumnDef::sort_external(true)` (стрелка и
  `sort_changed` есть, индекс тождественный) или готовые строки-группы (`RowKind::Group { expanded }` +
  событие `group_toggled`).
- ☑ 11. **Hover-текст на строку.** Нет `TableRow::row_hover(&self) -> Option<&str>` или
  `TableEvents::hovered: Option<usize>` — подсказки «перейти к IAT-слоту / экспорту / сегменту» потеряны.
- ☑ 12. **Выделение по номеру строки.** При пересборке списка потребителем (свернуть группу, внешний фильтр)
  выделение уезжает на чужую строку — VectRE переносит его вручную. Помог бы
  `TableState::remap_selection(impl Fn(usize) -> Option<usize>)` или выделение по ключу строки
  (`TableRow::key(&self) -> u64`).
- ☑ 13. **Индекс наружу не отдаётся** (`IndexCache::ensure` — `pub(crate)`): «верхняя строка как нарисована»
  и `shown / total` дублируются на нашей стороне тем же компаратором. `TableState::view() -> &[usize]`
  после кадра или `TableEvents::shown: usize` сняли бы дубли (см. п. 3).
- ☑ 14. `ColumnDef.mono` применяется и к подписи заголовка — кириллическая подпись mono-колонки идёт
  fallback-глифами; шрифт заголовка per-column (или всегда `font_ui`) читался бы ровнее.

Закрыто 19.09.2026 (egui-vtable): 1 — `TableRowCtx<C>` + `virtual_table_with(…, &ctx, …)`; 2 —
`Sizing::Chars(n)` / `ColumnDef::chars`, `CELL_PAD_X`/`SORT_ARROW_W`/`HEADER_PAD_X` публичны;
3/13 — `TableState::visible_len()`, `view()`, `cursor()`, `TableEvents::shown`; 4 —
`TableRow::compare_dir(other, col, asc)` (по умолчанию reverse; переопределить для «None последними»);
5 — `SCROLLBAR_W` pub; 6 — меню только при `hideable`, подпись `TableConfig::columns_menu_title`;
7 — `snap_scroll` (рисуем по целой строке, колесо накапливается дробно) + `scroll_to_row` по целым;
8 — одна сортировка с тай-брейком; 9 — `cargo fmt --all` прогнан; 10 — `ColumnDef::sort_external(true)`
(строки-группы `RowKind::Group` — не делали: сплющивание у потребителя + внешняя сортировка покрывают
кейс, вернёмся, если понадобится expand/collapse внутри таблицы); 11 — `TableRow::hover_text(col)` +
`TableEvents::hovered`; 12 — `TableRow::key()` (авто-перенос выделения/курсора при смене
`rows_version`) + `TableState::remap_selection(f)`; 14 — заголовок всегда `font_ui`.
То же в `egui-vtree` (паритет): `snap_scroll`, `hovered`/`shown`, `hover_text`, `Sizing::Chars`,
меню скрытия колонок, заголовок `font_ui`, `SCROLLBAR_W` pub.
Headless-тесты: `egui-vtable/tests/basic.rs` t12–t15. Попутно исправлены два бага, найденных при
аудите egui-listing: фокус клавиатуры терялся через кадр и Enter отменял инлайн-правку вместо коммита
(vtable и vtree, тесты t10/t11).

## egui-window (интеграция 2026-09-19, VectRE задача A9 — все 11 инструментальных окон)

В целом API удобный: одна цепочка, `.open(&mut bool)` без возни с `still_open`, `default_pos/size`
принимают `[f32; 2]`. Что мешало:

- ☑ 1. **Body `Ui` без clip.** `ui.new_child(UiBuilder::new().max_rect(body_rect))` наследует clip
  `Area` (весь экран): содержимое шире/выше тела (`TableBuilder`, длинные строки) рисуется поверх
  соседних панелей. Ожидали `body_ui.set_clip_rect(body_rect)` (так делает `egui::Window` через
  `Resize`). VectRE обошёл на своей стороне (`windows::fill_body`), но это место крейта.
- ☑ 2. **Нет режима «размер по содержимому».** `egui::Window` с `default_size([w, 1])` рос под контент;
  здесь размер всегда из state. Для HUD/диалогов нужен `.auto_height()` / `.fit_content()`.
- ☑ 3. **Кламп размера под viewport сохраняется в state.** Окно, впервые показанное в маленьком viewport,
  запоминает урезанный размер навсегда. Лучше клампить только при отрисовке, а хранить запрошенный
  размер; либо не трогать `state.size`, если его не менял пользователь.
- ☑ 4. **Свёрнутость недоступна снаружи.** `WindowResponse.collapsed` читается, но развернуть/свернуть из
  кода (горячей клавишей F3/F6) нельзя — `StateBits` приватен. Нужен `.collapsed(&mut bool)` или
  `set_collapsed(ctx, id, bool)`.
- ☑ 5. **Шрифт иконки захардкожен `FontId::proportional(15)`.** У VectRE сработало через fallback
  Material-шрифта в `Proportional`; тем, у кого иконки только в именованном семействе, нужен
  `.icon_font(FontId)`.
- ☑ 6. Штриховка ресайз-угла `blend(bg, white α60)` на тёмной теме почти не видна; заметнее — или брать
  `bg_stroke`.
- ☑ 7. Первый кадр новой `Area` — sizing pass (пусто) + fade-in ~0.1 с: в headless-тестах цвета первых
  кадров с примесью α. Поведение egui, но README стоит это упомянуть для тестирующих.
- ☑ 8. При `min_size.x == max_size.x` (окно фиксированной ширины, ресайз только по высоте) крейт всё равно
  регистрирует правую грань (`ResizeHorizontal`-курсор, который ничего не делает) и рисует штриховку
  угла. Просьба: пропускать ось, у которой min == max.
- ☑ 9. Свёрнутость сохраняется и после закрытия окна: закрыл свёрнутым → открыл горячей клавишей → одна
  полоска заголовка (см. п. 4 — нужен способ сбросить/задать `collapsed` снаружи).

Закрыто 19.09.2026 (egui-window): `body_ui.set_clip_rect(body)`; `.auto_height(bool)` (рамка рисуется
отложенно по фактической высоте содержимого); в `ctx.data` хранится запрошенный размер, кламп под
viewport — только при отрисовке; `.collapsed(&mut bool)` + `WindowPanel::set_collapsed/is_collapsed`;
`.icon_font(FontId)`; штриховка угла — от цвета текста с α120; README про sizing pass/fade-in;
хэндлы только по свободным осям; `.open_expanded(true)` по умолчанию — закрытое свёрнутым окно
открывается развёрнутым. Headless-тесты: `egui-window/tests/basic.rs`.

## egui-modal (интеграция 2026-09-19, VectRE задача A10 — настройки на egui-window; «Проект», «Образ открыт», confirm на egui-modal)

- ☑ 1. *(21.09.2026)* **Ширина кнопки фиксирована 75 px** (`paint_modal_button`: `allocate_exact_size(vec2(75, 24))`, текст рисуется без
  клипа по центру). Подписи шире ~70 px вылезают («Не сохранять», «Автоанализ», «Autoanalyze»). Просьба:
  `max(75, galley.width() + 2·pad)` через `layout_no_wrap`, или `.min_width(..)` на билдере/`FooterSide`.
  **Сделано:** ширина = `max(75, текст + 2×12)` по `layout_no_wrap`; тест `long_button_labels_are_not_clipped`.
- ☑ 2. *(21.09.2026)* **Enter читается до контента и не потребляется** (`ctx.input(|i| i.key_pressed(Key::Enter))`): `TextEdit` внутри
  карточки не может оставить Enter себе — `.primary()` срабатывает во время набора. VectRE защищается
  `ctx.egui_wants_keyboard_input()`; крейт мог бы пропускать Enter при фокусе в текстовом поле или дать
  `enter_when_typing(bool)`.
  **Сделано:** Enter не трогается, пока сфокусировано текстовое поле (`Context::text_edit_focused()`
  — именно поле, а не любой сфокусированный виджет, иначе чекбокс отменял бы подтверждение);
  вернуть прежнее поведение — `.enter_when_typing(true)`. Тесты
  `enter_yields_to_focused_text_edit`, `enter_triggers_primary_without_text_focus`.
- ☑ 3. *(21.09.2026)* **Esc закрывает безусловно** (`want_close |= key_esc`), даже без `.cancel()`-кнопки и даже если вызывающий уже
  использовал Esc; `clicked_cancel` ставится только при наличии cancel-кнопки. Лучше закрывать по Esc только через
  `.cancel()` или явный `close_on_escape(bool)`. Клавиши не потребляются — открытые одновременно модалка и другое
  окно с Enter/Esc реагируют на одно нажатие вдвоём.
  **Сделано:** как в штатном `egui::Modal` — Esc и Enter идут через `InputState::consume_key`, поэтому
  окно под карточкой то же нажатие уже не видит; обрабатывает их только **верхняя** модалка
  (`Memory::set_modal_layer` + `top_modal_layer`), и Esc игнорируется, пока открыт popup
  (`Popup::is_any_open`). Выключается `.close_on_escape(false)` — тогда клавиша и не потребляется.
  Esc и клик по затемнению теперь выставляют `clicked_cancel`, даже если кнопки `.cancel()` нет.
  Тесты `escape_closes_and_is_consumed`, `escape_ignored_when_disabled`.
- ☑ 4. *(21.09.2026)* **Авто-высота + `Align2::CENTER_CENTER`**: карточка позиционируется по размеру прошлого кадра, а `available_height()`
  контента — это тот же устаревший размер: всё, что заполняет доступную высоту (`ScrollArea::auto_shrink(false)`,
  `set_min_height(available)`), растит карточку кадр за кадром (VectRE: «Проект» рос на 20 px/кадр, обошли фиксированной
  высотой списков). Нужен `max_rect` контента по высоте экрана или предупреждение в доке. Sizing-pass отдаёт более узкую
  карточку — первый реальный кадр смещён на (real − sizing)/2.
  **Сделано:** содержимое получает `set_max_height(потолок)`, где потолок — константа кадра
  (`content_rect().height() − 2×16`, либо `.max_height(px)`). «Доступная высота» больше не равна
  размеру прошлого кадра, поэтому `auto_shrink(false)` / `set_min_height(available)` сходятся за
  кадр. Содержимое выше потолка обрезается — если оно неограниченное, нужен `ScrollArea`
  (написано в доке `max_height`). Тест `greedy_content_does_not_grow_the_card`.
- ☑ 5. *(21.09.2026)* `ModalMediator::button` считает `(bg, fg)` и тут же отбрасывает (`let _ = (bg, fg);`) — мёртвый код.
  Убрано; цвета считает один `button_colors(visuals, kind)`, и он берёт акцент из `selection.stroke`, «опасное» —
  из `error_fg_color`, контраст текста — по яркости заливки. Модалка теперь следует теме приложения
  (в т. ч. пакам `Theme/`), захардкоженных `rgb(58,120,214)`/`rgb(200,60,70)` больше нет.
- ☑ 6. *(21.09.2026)* `ModalOutcome::was_open` = `false`, когда модалка закрылась *в этом* кадре — читается как «не была открыта»;
  `still_open` (как в `egui-window`) точнее.
  **Сделано:** `was_open` = «была открыта в начале кадра» (в кадре закрытия остаётся `true`),
  добавлено поле `still_open`. Это смена смысла существующего поля — см. CHANGELOG крейта.
- ☑ 7. *(21.09.2026)* Разделитель заголовка берёт `ui.max_rect()` при `set_width(card_w)` — при клампе `max_width` линия может выйти за
  карточку; безопаснее `ui.min_rect()` после заголовка. **Сделано:** `ui.min_rect()`.
- ☑ 8. *(21.09.2026)* **Focus trap обещан в доке, но `Memory::set_modal_layer` не вызывается** (штатный `egui::Modal` вызывает); Tab ходит
  по виджетам под подложкой. `Area::kind(UiKind::Modal)` сам по себе этого не делает.
  **Сделано:** вызывается. `top_modal_layer()` отдаёт значение прошлого кадра, поэтому `None`
  («модалок не было») трактуется как «верхняя — мы»: иначе первый кадр новой модалки был бы глухим
  к Esc и Enter.
- ☑ 9. *(21.09.2026)* (egui-window, из A10) `default_pos_centered()` на билдере избавил бы от ручного вычисления центра при первом показе.
  **Сделано:** `WindowPanel::default_pos_centered()`; центр считается по `default_size`, явный
  `default_pos` приоритетнее. Тест `centered_default_position`.

## egui-listing (интеграция 2026-09-19, VectRE задача L1a — ListingSource над документом; L1b — виджет)

- ☑ 1. *(21.09.2026)* **Префикс без своего слота.** `LineBuilder::mnemonic` принимает одну строку; `rep`/`lock` складываются в текст
  мнемоники — паддинг в порядке, но `Knowledge::arrow_kind(mnemonic, …)` и любые lookup'ы по мнемонике увидят
  `"rep movsb"`, а не `"movsb"`. Нужен класс токена `prefix()` (или задокументировать, что префикс — часть мнемоники).
  **Сделано:** `LineBuilder::prefix(&str)`, `TokenClass::Prefix`, `Line::prefix`, цвет
  `ListingTheme::prefix` (по умолчанию как у ключевого слова). Префикс печатается в колонке
  мнемоники через пробел, но `mnemonic_str()` остаётся чистым. Тест
  `compose_prefix_is_its_own_token`.
- ☑ 2. *(21.09.2026)* **Разделители токенов.** `label()` / `symbol_ref()` / `keyword(" proc near")` — билдер не разделяет токены,
  ведущий пробел живёт в тексте keyword (как в `tests/basic.rs` и демо). Заметка в доке билдера или `space()`.
  **Сделано:** `LineBuilder::space()` плюс объяснение в доке (`punct`, `space`): билдер не
  разделяет токены намеренно — так спан токена точно совпадает с его текстом и клик по слову не
  попадает в пробел.
- ☑ 3. *(21.09.2026)* **Нет флага «уверенности/принадлежности» строки** (инструкция линейной развёртки vs известной функции): старый
  вид VectRE приглушал код развёртки. Можно через `Token::color`, но естественнее line-level подсказка (`line_tag`).
  **Сделано:** `LineBuilder::dim()` / `Line::dim` + `ListingTheme::dim_mix`. Смешивается каждая
  секция галлеи (и адрес с байтами), поэтому раскраска токенов сохраняется — это не «серый цвет на
  всю строку». Тест `dim_moves_every_section_towards_background`.
- ☑ 4. *(21.09.2026)* **`build_line` — единственный путь отдать строку**: источник, который уже хранит `Line`, платит полный
  `clone_from` (≈1 КБ: `SmallVec<[Token; 12]>` + два `Option<Token>`) на видимую строку на кадр. Быстрый путь
  `fn stored_line(&self, i) -> Option<&Line>`, из которого виджет копирует сам, снял бы двойную работу (≈50 строк/кадр —
  не блокер).
  **Сделано иначе — и радикальнее.** `stored_line` не добавляли: копия из него стоила бы ровно
  столько же, сколько `build_line` в готовый скретч, — выигрыш был бы только на виртуальном вызове.
  Вместо этого виджет перестал переспрашивать: `LineCache` хранит построенное между кадрами,
  при прокрутке переставляет слоты вращением (буферы `SmallVec`/`String` сохраняют ёмкость) и
  зовёт `build_line` **только для строк, въехавших в окно**. Статичный кадр не трогает источник
  вообще — ноль вызовов вместо ≈50. Кэш сбрасывается при смене `version()` или полей раскладки
  `ListingConfig`. Тест `lines_are_built_once_and_reused_between_frames`.
  **Важно для источника:** из-за этого `version()` обязана меняться при **любом** видимом
  изменении (переименование символа, правка комментария), а не только при сдвиге индексов строк.
  Контракт уточнён в доке трейта.
- ☑ 5. *(21.09.2026)* **`line_arrows` получает только диапазон строк**: источникам с ключом по адресу приходится маппить оба конца
  каждый кадр. Подсказка `visible_addresses: Range<u64>` рядом позволила бы пред-фильтровать без lookup'ов.
  **Сделано:** сигнатура теперь `line_arrows(&VisibleLines, &mut Vec<JumpArrow>)`, где
  `VisibleLines { lines: Range<usize>, addresses: Option<RangeInclusive<u64>> }` плюс
  `contains_address(addr)`. Адреса берутся из уже построенного кэша строк — лишних вызовов
  источника нет. Прежний диапазон — `visible.lines`. Тест
  `line_arrows_window_carries_addresses`.
- ☑ 6. *(21.09.2026)* `LineKind::Separator` рисуется как `; ----…` независимо от `address`/`segment` — это то, что нужно; адрес всё
  равно полезен для якоря курсора (VectRE ставит начало секции).
  **Без изменений — так и задумано:** адрес разделителя не печатается, но хранится в `Line` и
  используется как якорь курсора/прокрутки. Оставляем как есть.

## Правки VectRE в крейтах — ревизия 21.09.2026

В рабочем дереве лежали незакоммиченные правки со стороны потребителя. Что с ними сделано.

**Принято как есть (по смыслу верно):**

- Заливка снятого чекбокса (`egui-vtable`, `egui-vtree`) — на тёмной и «дырчатой» подложке
  прозрачный квадрат сливался с фоном. Оставлено; галочка вдобавок получила контрастный цвет по
  яркости заливки (на светлом акценте темы белая была не видна).
- Ленивое раскрытие (`TreeArena::set_expandable`, `Node::expandable`) — нужная вещь для деревьев,
  которые создают детей после первого раскрытия. Оставлено; убрана только установка
  `p.expandable = true` в `add_child`: флаг там залипал, и узел, у которого всех детей удалили,
  показывал бы треугольник впустую (`!children.is_empty()` это и так покрывает).
- Иконка-текстура в ячейке (`cell_texture`) — приняли как функциональность, но переписали, см. ниже.
- Ресайз за левую грань (`egui-window`) — приняли как функциональность, переписали, см. ниже.

**Переделано:**

- **Стрелка направления по тексту ячейки.** Было: в `CellKind::Icon` сравнивался текст ячейки с
  `"↑" | "^" | "up" | "UP"` / `"↓" | "v" | "V" | "down" | "DOWN"` и вместо глифа рисовался
  треугольник. Проблема не в рисовании (исходная причина верная — в UI-шрифтах без этих глифов
  выходит «тофу»), а в том, что смысл ячейки угадывался по её тексту: ячейка с легитимной буквой
  `V` превращалась в стрелку. Стало: отдельный тип ячейки `CellKind::Arrow(Dir)` с
  `Dir::{Up, Down, Left, Right}`, рисование — общей функцией `draw_arrow` (и в `egui-vtree` тоже).
- **`cell_texture`.** Было: в `egui-vtable` только для `CellKind::Text`, в `egui-vtree` — и для
  `Text`, и для `Icon`, двумя разными копиями кода; иконка рисовалась без проверки ширины колонки
  (в узкой колонке заезжала к соседям) и не учитывалась при расчёте обрезки текста и подсказки.
  Стало: общие `draw_leading_texture` / `draw_icon_texture` в `egui-vtable`, одинаковое поведение в
  обоих крейтах, иконка ужимается по доступной ширине и не рисуется, если места нет; ширина под
  текст уменьшается на занятую иконкой. Документация — по-русски, как в остальном коде.
- **Ресайз за левую грань (`egui-window`).** Было: `pos += pos_delta` до клампа размера — на
  `min_size` окно переставало сужаться, но продолжало ехать вправо. Плюс несимметрично: добавлена
  только левая грань, без верхней и без углов NW/NE/SW. Стало: `handle_resize` возвращает сдвиги
  всех четырёх граней; размер клампится первым, позиция считается от противоположной
  (якорной) грани. Хэндлы — на всех гранях и всех углах; ось с `min == max` по-прежнему без
  хэндла. Тест `left_edge_resize_anchors_right_and_stops_at_min_width`.
- **Комментарии и документация.** Английские комментарии в правках переведены на русский (в
  остальном коде комментарии русские), в доке `TreeNode::cell_texture` убран залетевший управляющий
  символ `0x1B` внутри intra-doc-ссылки и исправлено имя крейта (`gui_vtable` → `egui_vtable`).

Тесты: `egui-vtable/tests/basic.rs` t16–t17, `egui-window/tests/basic.rs`
(`all_edges_and_corners_are_registered_when_free`, `left_edge_resize_anchors_right_and_stops_at_min_width`,
`centered_default_position`), юнит-тесты `egui-vtable/src/paint.rs`.

## egui-tabs (интеграция 2026-09-21, VectRE задача A13 — вкладки образцов)

- ☑ 1. *(21.09.2026)* **Событие «попросили закрыть» без немедленного удаления.** Сейчас в `widget.rs`
  ветка `want_close` при `confirm_close: false` вызывает `self.remove(id)` и **потом**
  выстреливает `TabAction::Closed(id)`. Потребителю с собственным подтверждением (у
  VectRE `dirty_tabs: HashSet<u64>` и модалка `ConfirmKind::CloseTabDirty` — «есть
  несохранённые правки, закрыть?») это не подходит: к моменту события вкладка уже
  ушла, восстанавливать её `add()`-ом — новая `TabId`, порядок ломается,
  `active`/`by_iid` рассинхронизируется. Собственный модал через `confirm_close: true`
  тоже не годится — он рисует свой русский `egui-modal` с зашитым текстом «Закрыть
  вкладку?», обходит нашу `ConfirmState` и i18n (RU/EN). Просьба:
  `TabControlConfig::defer_close: bool` — при `true` виджет отдаёт
  `TabAction::CloseRequested(TabId)` **вместо** `Closed` и **не** удаляет вкладку;
  потребитель после своего подтверждения зовёт `TabControl::close(id)` (или
  существующий `remove(id)`), что и удалит её и вернёт `TabAction::Closed(id)` на
  следующий кадр (или просто удалит без события — VectRE-у достаточно первого).
  `defer_close` по умолчанию `false`, поведение крейта не меняется. Пока флаг не
  появится, A13 в VectRE стоит.
  **Сделано:** `TabControlConfig::defer_close: bool` (default `false`) +
  вариант `TabAction::CloseRequested(TabId)`. При `defer_close = true` клик
  по крестику эмиттит `CloseRequested` и **не** удаляет вкладку; потребитель
  сам зовёт `TabControl::remove(id)` (тихая мутация, без follow-up-события —
  симметрично `add()`). Приоритет: `defer_close` перекрывает `confirm_close`.
  Повторный клик по крестику пока модалка потребителя открыта даёт новое
  `CloseRequested` с тем же `TabId` — дедуп на стороне потребителя (пропускать,
  если модалка для этого id уже открыта). Тесты
  `defer_close_emits_close_requested_without_removing`,
  `defer_close_takes_priority_over_confirm_close`,
  `default_close_removes_and_emits_closed`.
- ☑ 2. *(21.09.2026)* **Публичный `TabId` по `image_id` без линейного скана.** У VectRE ключ строки —
  `image_id: u64` (не переиспользуемый в проекте), а `TabId` виджета — свой
  автоинкремент. Синхронизация `TabControl<T>` c внешним `Vec<T>` каждый кадр требует
  искать `TabId` по полю `T::image_id` через `iter()` — линейно. Достаточно
  публичного `TabControl::iter_ids()` / `position_of(|item| bool) -> Option<TabId>`
  или отдельного `add_with_key<K>(K, T)` + `set_active_by_key(K)`. Не блокер (у нас
  уже есть свой `HashMap<u64, TabId>` в обёртке), но повторится у следующего
  потребителя.
  **Сделано:** `TabControl::find_id(|&T| -> bool) -> Option<TabId>` —
  симметрично `get(id)`, линейный поиск `O(n)`, возвращает первое совпадение.
  Без `HashMap<K, TabId>` внутри виджета: `TabId` — стабильный ключ, `add()`
  его уже отдаёт; потребитель может хранить связь `image_id → TabId` у себя,
  либо (проще) искать `find_id` там, где раньше сканировал `iter()`. Тест
  `find_id_returns_matching_tab`.
- ☑ 3. *(21.09.2026)* **Порядок `entries` наружу.** После `TabAction::Reordered(TabId)` потребителю
  нужно повторить перестановку в собственном `Vec<ImageTab>` (источник правды в
  VectRE — `ViewState::images`). Сейчас порядок читается только через `iter()` —
  придётся собирать `Vec<TabId>` и сравнивать с прошлым. Помог бы
  `TabControl::order() -> impl Iterator<Item = TabId>` (короткий, безaллокационный) и
  документированная гарантия, что после `Reordered` итератор уже отражает новый
  порядок.
  **Сделано:** `TabControl::order() -> impl Iterator<Item = TabId>` —
  тонкая обёртка над `iter().map(|(id, _)| id)`, без аллокаций. Контракт «порядок
  после `Reordered` уже отражает новое состояние в том же кадре» уже соблюдался
  кодом (`want_reorder`-блок применяет перестановку до возврата `TabAction`) —
  теперь явно записан в rustdoc над `TabAction::Reordered` и `order()`. Тест
  `order_matches_insertion_order`.

Закрыто 21.09.2026 (egui-tabs): 1 — `defer_close`/`CloseRequested` (внешнее
подтверждение перекрывает `confirm_close`; `remove` — тихая мутация без события);
2 — `find_id(pred)`; 3 — `order()` + документированный контракт «порядок обновлён
до эмита `Reordered`». Первые headless-тесты для крейта: `egui-tabs/tests/basic.rs`
(5 тестов, все зелёные).

## 2026-09-22 — egui-vtable

Обнаружено при миграции VectRE-consoles на `virtual_table` (задача A14
плана `ida-parity`).

1. ☑ *(22.09.2026)* **`CellKind::Badge { fg, bg, corner_radius }`** — сейчас чтобы
   нарисовать «pill» из уровня лога (`INFO`/`WARN`/`ERROR`)
   приходится либо оставаться на hand-painted виджете, либо
   деградировать до `CellStyle { fg, bg }` (заливает всю ячейку
   прямоугольником — читабельно, но визуально не badge). У consoles,
   status-таблиц, chip-полосок бейдж уровня — устоявшийся паттерн; в
   egui-vtable его сейчас нет. Предложение: `Badge` с явными `fg`/
   `bg` (или пары для темы) и optional `corner_radius`; ширина —
   `hug` (по тексту), выравнивание — по `col.align`.

   **Сделано:** `CellKind::Badge { fg: Color32, bg: Color32,
   corner_radius: Option<f32> }`. `hug`-ширина (`text + 2·BADGE_PAD_X`),
   без минимума 24 px как у `Button` — короткое `OK` не «плавает»
   в широком поле; выравнивание по `col.align`; `corner_radius = None`
   даёт pill (`height/2`), `Some(r)` — заданный радиус (клампится в
   `0..=height/2`). Некликабельный: события `cell_clicked` не эмиттит
   (проверено тестом). При недостатке места (< 4 px) не рисуется, при
   ужимании ширины (текст шире ячейки) — клипится по границе pill'а.

   Общая функция `paint::draw_badge` вынесена публично из `egui-vtable`
   и используется также в `egui-vtree` — визуальные правки badge не
   расходятся между таблицей и деревом (тот же путь, что для
   `draw_arrow` / `draw_checkbox` / `draw_leading_texture`).

   Тесты: `paint::tests::badge_height_clamps_to_row_h_with_padding`
   (юнит на высоту), интеграционные
   `t18_badge_renders_as_pill_with_explicit_colors_and_hugs_text` (hug,
   заливка bg, текст рисуется) и `t18_badge_does_not_emit_cell_clicked`
   (не кликабельный). README и CHANGELOG у обоих крейтов обновлены.

2. **`TableConfig::select_all_shortcut: Option<KeyModifiers>`** —
   Ctrl+C уже встроен (`copy_to_clipboard: true`, TSV в буфер);
   Ctrl+A — нет, потребитель ловит `ctx.input(...)` вручную и зовёт
   `state.replace_selection(0..rows.len())`. Хорошо бы аналог: включил
   флаг → виджет сам обрабатывает Ctrl+A.

3. Наблюдение (не запрос, для сведения): при `filtered` подмене
   `rows` (внешний фильтр смещает индексы) селект по `source_index`
   становится «сдвинут». `TableRow::key()` мог бы это чинить, но в
   лог-таблице стабильного id нет (события анонимны). Ничего чинить в
   виджете не надо — просто задокументировать в описании `key()`, что
   для источников без key единственный корректный ответ на внешний
   фильтр — `state.clear_selection()`.

## 2026-09-22 — egui-listing

Найдены два user-visible пункта при работе с 32-битными и «широкими» образами
(`r_clmods.dll` — PE32 (80386), большой файл-баннер с несколькими секциями).
Оба — конфигурационные, VectRE их не может обойти без правки виджета.

1. ☑ *(22.09.2026)* **`AddrFormat::SegOffset` всегда пишет 16 hex-цифр адреса** независимо от
   разрядности образа. У PE32 (`bits == 32`) 8 верхних нулей — визуальный
   шум и требует горизонтального скролла на неширокой панели.
   `compose.rs:209` `format_address` и `compose.rs:232` `address_width_chars`
   зашиты на 16. VectRE знает `Image::bits()` при открытии, но передать это
   виджету негде — `ListingConfig::addr_format` — единственная ручка.

   Просьба: либо `AddrFormat::SegOffset { hex_digits: u8 }` (8 / 16, по
   умолчанию 16 — совместимо), либо `ListingConfig::addr_hex_digits: Option<u8>`
   рядом с `addr_format`. Ширина колонки `address_width_chars` считалась бы
   от той же величины. Для VectRE передавать 8 у PE32-образа и 16 у PE32+.

   **Сделано:** `AddrFormat::SegOffset { hex_digits: u8 }` (struct-вариант,
   BREAKING — старый `AddrFormat::SegOffset` без полей). Удобные
   конструкторы `AddrFormat::seg_offset()` (16 hex) и
   `AddrFormat::seg_offset_bits(bits)` (округление вверх, кламп в 1..=16).
   `format_address` и `address_width_chars` считают ширину от `hex_digits`;
   значения вне 1..=16 клампятся. Тесты `seg_offset_honors_hex_digits`,
   `seg_offset_bits_maps_common_widths` в `compose.rs`; демо расширено
   двумя вариантами (16 / 8 hex). Заодно закрыт побочный долг: в
   `egui-graph/src/listing.rs` не был покрыт `TokenRef::Prefix` — теперь
   маппится на `line.prefix`.

2. ☑ *(22.09.2026)* **Многострочные comments рендерятся одной строкой без wrap.** Баннер
   файла содержит длинные строки диагностик (`PE0064: scanned 5 data
   section(s) ... 34 vtable(s) from a private type recovery`) — они
   разворачивают виджет по горизонтали (см. скриншот от 2026-09-22, `; ·
   PE0064: scanned 5 data section(s) ... which runs past …`), появляется
   горизонтальный скроллбар.

   Идеально: `LineKind::Comment` умеет wrap внутри допустимой ширины
   виджета (перенос на границе слов, продолжение под тем же `;`).
   Реалистично: `ListingConfig::wrap_comments: bool` (по умолчанию false —
   сохраняем совместимость). VectRE включит для баннера файла (`banner_lines`
   уже отдаёт целые строки в `LineKind::Comment`); listing-код инструкций
   останется без wrap, потому что там строки короткие.

   Альтернатива без вмешательства в виджет — VectRE сам режет длинные
   диагностики на N строк по ~120 символов с ведущим `; · … `. Это
   costмetic-workaround и живёт в `worker::banner_lines`; предпочтительно
   виджет, чтобы то же поведение действовало и на комментарии пользователя.

   **Сделано (идеальный вариант):** `ListingConfig::wrap_comments: bool`
   (default `false`; включён — реальный wrap с семиколон-продолжением,
   не костыль на стороне источника). При включении `LineKind::Comment`
   переносится по границе слов до ширины code-области (`\n; ` в позиции
   разрывов, продолжение стоит под тем же `;`); длинные слова не
   режутся посередине — уезжают на свою строку целиком, чтобы не
   портить идентификаторы и адреса в диагностиках.

   Геометрия виджета переведена на **variable row heights** только для
   wrapped-строк:
   - `LineCache::row_spans[k]` хранит число визуальных строк на слот
     (1 для не-wrap строк — старая линейная формула сохраняется без
     изменений при `wrap_comments = false`, включая fast-path в
     `row_y`/`line_at_y`/`row_rect`).
   - `Geometry::row_y` / `line_at_y` / `row_rect` инкрементально
     консультируются с `&LineCache`: клик по любой visual-строке
     wrapped-комментария попадает в его логическую строку; следующая
     строка листинга смещается вниз ровно на `row_span × row_h`.
   - Ширина code-области в моно-символах положена в `Geometry`; при
     ресайзе панели (`code_width_chars` меняется) кэш инвалидируется
     — wrap пересобирается под новую ширину, «дыхания» раскладки нет.
   - Стрелки xref привязаны к первой visual-строке (там, где семиколон-
     якорь): переход к wrapped-баннеру приходится на видимую позицию,
     а не в середину блока текста.

   Публичное API: `ListingState::visual_rows_of(line)` и
   `cached_lines()` — потребитель может считать высоты visual-строк для
   миникарты, экспорта скриншотов, HUD-подсказок.

   Тесты `wrap_comment_*` (юнит на компоновку, 4 шт.) + headless-
   интеграция (`wrap_comments_flag_wraps_banner_and_keeps_other_lines_intact`,
   `wrap_comments_off_is_bitwise_default_behavior`,
   `wrap_comments_click_on_wrapped_line_selects_it`,
   `wrap_comments_next_line_stays_below_wrapped_banner`,
   `wrap_comments_survives_million_lines_stability` — миллион строк с
   баннером каждые 1000). В демо появился чекбокс `wrap ;`. Все тесты
   egui-listing и workspace зелёные, clippy без warnings.

   VectRE может отдавать баннер целой строкой в `LineKind::Comment` —
   `worker::banner_lines`-костыль больше не нужен.

## 2026-09-23 · egui-tabs · Badge fill+text color, mixed-color title spans

**Контекст.** В `SampleTabs` VectRE тип образа (`PE` / `DMP`) хотелось
выделить рядом с именем в цвете (акцентный зелёный на активной, muted
на неактивной), сохраняя один общий glyph-run с именем файла. Текущий
API `Badge { text: String, color: [u8; 3] }` не даёт двух вещей:

1. **Alpha у заливки**: `Color32::from_rgb(b.color[0..3])` — hardcoded
   opaque. Убрать «пилюлю» рядом с именем — только `badge = None`;
   нельзя сделать её полу-прозрачной и оставить видимой заливку под
   текстом.
2. **Цвет текста**: `painter.text(..., Color32::WHITE)` — hardcoded
   белый, независимо от контраста с фоном пилюли и от темы. На
   светлых pill'ах текст «расплывается»; сделать «PE» зелёным на
   тёмной табe нельзя вовсе.

Обход в VectRE (коммит той же серии): убрали badge, встроили тег
inline в `title`: `"L2.bin · PE"`. Один цвет на весь title — цвет
для «PE» отделить нельзя, потому что `TabItem::text_color()` красит
весь title.

**Что нужно в egui-tabs (backward-compatible).**

1. `Badge` расширить:
   ```rust
   pub struct Badge {
       pub text: String,
       pub fill: Color32,          // было `color: [u8; 3]`
       pub text_color: Color32,    // новое; по умолчанию Color32::WHITE
   }
   impl Badge {
       // Совместимость: старый API живёт, `Color32::from_rgb(...)` +
       // текст = WHITE, поведение как было.
       pub fn label(text: impl Into<String>, color: [u8; 3]) -> Self { ... }
       // Новый: полный контроль.
       pub fn styled(text: impl Into<String>, fill: Color32, text_color: Color32) -> Self { ... }
   }
   ```
   `widget.rs`: заменить `Color32::from_rgb(b.color[0..3])` → `b.fill`,
   а hardcoded `Color32::WHITE` в `painter.text(...)` → `b.text_color`.

2. Опционально — `TabItem::title_spans() -> Option<Vec<(String, Color32)>>`
   с default `None` (использовать `title()`). Тогда цвет «PE» можно
   было бы задать без Badge вовсе, как часть title. Реализация: пройтись
   по спанам с одинаковой метрикой и разными цветами (все один
   `FontId::proportional(13.0)`), клипаться по общей ширине title.

3. Alpha в `Badge.fill` — свободный бонус: полупрозрачная заливка даёт
   «мягкие» теги, читаемые на любом tab-color'е (сейчас цвет hardcoded
   opaque). Мост `egui_theme_kit::widgets::tab_theme` мог бы дать
   готовые пресеты `tag_fill` / `tag_text_color`.

Приоритет — `Badge.fill: Color32` + `Badge.text_color: Color32`
(вариант 1). После него VectRE вернёт badge с alpha-заливкой и
зелёной «PE», уберёт inline-хак в `SampleTabItem::display_title`.

## 2026-09-23 · Dependency versions (ревизия зависимостей VectRE)

VectRE прошёл по всем зависимостям (`stage-quality-hardening`, коммиты
`build(deps): …`): rfd 0.17, tray-icon 0.25, sysinfo 0.39, redb 4.3,
sha2 0.11, object 0.40, rmcp 3.4. Что видно со стороны egui-custom-mods
(манифесты прочитаны, ничего не правилось):

- **Устаревших прямых зависимостей нет.** `egui/epaint/emath 0.36`,
  `egui_material_icons 0.8`, `foldhash 0.2`, `smol_str 0.3`, `smallvec 1`,
  `image 0.25` (egui-theme, `png`), dev-dep `eframe 0.36` — всё последние
  совместимые с egui 0.36.2 линии.
- **Дубликаты в графе VectRE, где участвуют ваши крейты — не ваша вина:**
  - `smol_str 0.2.2` (winit 0.30.13) + `0.3.6` (egui-graph, egui-listing,
    egui-mods-core). Уйдёт, когда VectRE/egui перейдут на winit 0.31
    (сейчас на crates.io только 0.31.0-beta). Откатываться на 0.2 не надо.
  - `png 0.17` + `0.18`, `miniz_oxide 0.8` + `0.9`: 0.18/0.9 — ваш
    `image 0.25` (и arboard), 0.17/0.8 — крейт `ico 0.5` в vect-ui. Со
    стороны egui-custom-mods всё правильно.
- Просьба на будущее: при переходе на egui 0.37 держать `smol_str`/
  `foldhash`/`image` на тех же линиях, что тянет сам egui/winit, — VectRE
  сверяет `cargo tree -d` после каждого апгрейда.

## 2026-09-23 · Задачи для агента egui-custom-mods (по итогам quality-hardening VectRE)

Сводный список того, что VectRE просит сделать в egui-custom-mods. Всё
проверено на текущем `master` egui-custom-mods (рабочее дерево на момент
записи), VectRE ветка `stage-quality-hardening`. Порядок = приоритет.

### ☑ T1. rustfmt-чистота всех крейтов (высокий) *(23.09.2026)*

**Что.** `cargo fmt --check` в egui-custom-mods сейчас даёт 10 диффов:
`egui-listing/src/compose.rs` (507, 519, 563, 616, 623),
`egui-listing/src/widget.rs:298`, `egui-listing/tests/basic.rs:1020`,
`egui-vtable/src/paint.rs` (5, 314), `egui-vtable/tests/basic.rs:1017`.
Прогнать `cargo fmt` у себя и держать `fmt --check` зелёным (у себя в
проверках перед коммитом).

**Зачем.** VectRE подключает крейты path-зависимостями. Из-за неформатированных
исходников у VectRE действует запрет `cargo fmt --all` (он переформатировал бы
ваш репозиторий). Когда ваши крейты станут rustfmt-чистыми, этот класс
случайностей исчезает.

**Приёмка.** `cargo fmt --check` в корне egui-custom-mods — 0 диффов.

**Сделано:** `cargo fmt` по всему workspace; `cargo fmt --check` — 0 диффов
и входит в обязательную проверку перед коммитом (вместе с
`clippy --workspace --all-features --all-targets -D warnings` и тестами).

### ☑ T2. `publish = false` во всех манифестах (средний) *(23.09.2026)*

**Что.** Добавить `publish = false` в `[package]` каждого крейта
(`egui-vtable`, `egui-vtree`, `egui-window`, `egui-modal`, `egui-listing`,
`egui-tabs`, `egui-graph`, `egui-mods-core`, `Theme/*`), либо на уровне
`[workspace.package]` + `publish.workspace = true`.

**Зачем.** VectRE включил `cargo-deny` в локальную проверку
(`cargo xtask check`). Path-зависимости без версии — это wildcard; для
непубликуемых крейтов `cargo-deny` их разрешает (`allow-wildcard-paths`), для
публикуемых — ругается. Сейчас VectRE вынужден держать wildcards как `warn`.

**Приёмка.** `cargo metadata` у всех ваших пакетов показывает `publish: []`.

**Сделано:** `publish = false` в `[workspace.package]` + `publish.workspace = true`
во всех 14 манифестах (включая `egui-hex` и `Theme/*`). `cargo metadata
--no-deps` — `publish: []` у каждого пакета.

### ☑ T3. egui-vtable: число строк после фильтра в текущем кадре (средний) *(23.09.2026)*

**Что.** `TableState::visible_len()` (`egui-vtable/src/state.rs:194`)
отдаёт число отфильтрованных строк **прошлого** кадра. Нужен способ узнать его
для **текущего** кадра до отрисовки: например, `TableState::filtered_len(&source,
&filter) -> usize` (тот же предикат, что использует виджет, с кэшем по
`(filter, source.version())`), или возврат счётчика из `show()` вместе с
ответом + гарантия, что заголовок/«пусто» можно нарисовать после таблицы.

**Зачем.** VectRE показывает «N из M» и строку «ничего не найдено» над
таблицей Функций. С `visible_len()` она мигает на кадр при смене фильтра,
поэтому VectRE считает совпадения сам вторым проходом (кэшированным). С API
из виджета второй проход и дублирование предиката уходят (VectRE UI-V-17).

**Приёмка.** Тест: смена фильтра → в том же кадре `filtered_len` равно числу
строк, которые виджет нарисует; без повторного полного прохода при
неизменных `(filter, version)`.

**Сделано:** `TableState::filtered_len(&rows, rows_version, &cols) -> usize`
(и `filtered_len_with(&rows, &ctx, rows_version, &cols)` для `TableRowCtx`).
Не отдельный предикат, а **тот же** кэш индекса, что у виджета (виджет и метод
идут через одну внутреннюю точку `ensure_index`), поэтому:
- число = ровно то, что нарисует `virtual_table` этого кадра (фильтр
  `TableRow::matches` + сортировка/`sort_external` по `cols`);
- `virtual_table` в том же кадре видит совпавший ключ `(len, rows_version,
  filter, sort)` и второй проход не делает; при неизменном ключе вызов — O(1).

Использование: `state.set_filter(q); let n = state.filtered_len(&rows, ver,
&cols);` → рисуете «N из M»/«ничего не найдено» → `virtual_table(…)`.
`visible_len()` остался как был (значение прошлого кадра, это теперь в доке).
Тесты: `filtered_len_matches_rendered_rows_in_same_frame` (tests/basic.rs,
смена фильтра → `filtered_len == events.shown` в том же кадре) и
`filtered_len_shares_index_cache_with_widget` (unit, счётчик пересборок не
растёт при повторе с тем же ключом). Второй проход VectRE (UI-V-17) можно
убирать.

### ☑ T4. egui-graph: фича `listing` — подтвердить и зафиксировать (низкий) *(23.09.2026)*

**Что.** Раньше `egui-graph` с `features = ["listing"]` не собирался (`match`
по `TokenRef` в мосте не покрывал `Prefix`). Сейчас `cargo check -p egui-graph
--features listing` проходит (`listing.rs:34` покрывает `Prefix`). Просьба:
добавить тест моста `Body::push_listing_line` на все варианты `TokenRef`
(в т.ч. `Prefix`), чтобы новый вариант в egui-listing ломал сборку/тест здесь,
а не у потребителя; упомянуть в CHANGELOG.

**Зачем.** VectRE вернёт фичу `listing` (сейчас тело узлов CFG собирается
вручную из `mono`-спанов) — с тестом на вашей стороне это безопасно.

**Сделано:** тест `listing::tests::listing_bridge_covers_every_token_ref`
(`cargo test -p egui-graph --features listing`): строка с `Prefix` +
`Mnemonic` + `Operand` + `Comment`; проверяется, что `compose_code` выдаёт
каждый вариант и что каждый спан доходит до тела узла своим цветом (не
fallback `theme.plain`). В тесте `match` по `TokenRef` без `_ =>` — новый
вариант в egui-listing ломает сборку egui-graph. Записано в CHANGELOG
egui-graph. См. также ниже «Аудит моста egui-graph ↔ egui-listing».

### ☑ T5. egui-tabs: `Badge.fill` + `Badge.text_color` (напоминание) *(23.09.2026)*

См. раздел «2026-09-23 · egui-tabs · Badge fill+text color» выше — вариант 1.
После него VectRE вернёт badge «PE» с alpha-заливкой и уберёт inline-хак в
`SampleTabItem::display_title`.

**Сделано (вариант 1 + 3):**
- `Badge { text: String, fill: Color32, text_color: Color32 }` (было
  `color: [u8; 3]`). `Badge::label(text, [u8;3])` / `Badge::count(n, [u8;3])`
  сохранены и рисуют как раньше (непрозрачная пилюля, белый текст); ломается
  только прямое чтение поля `color`.
- `Badge::styled(text, fill, text_color)` — альфа в `fill` учитывается;
  `Color32::TRANSPARENT` — пилюля не рисуется вовсе, только цветной текст.
- Пресет мягкого тега: `TabTheme::tag_fill` / `TabTheme::tag_text` и
  `TabTheme::tag("PE") -> Badge`. `egui_theme_kit::widgets::tab_theme`
  заполняет пресет из палитры (тёмные темы — `black α80`, светлые —
  `white α110`, текст — `ink`).
- Для VectRE: `Badge::styled("PE", Color32::from_black_alpha(80), green)`
  (зелёный на активной, muted — на неактивной: `TabItem::badge()` вызывается
  каждый кадр, цвет можно выбирать по своему «активна ли вкладка»).
- Вариант 2 (`title_spans`) не делали: с вариантом 1 он не нужен для «PE»;
  если понадобится — скажите.
- Тесты в `egui-tabs/tests/basic.rs`: `badge_styled_uses_fill_with_alpha_and_text_color`,
  `transparent_badge_fill_draws_no_pill`, `badge_label_keeps_legacy_look`,
  `theme_tag_preset_builds_styled_badge`; демо — вкладка `L2.bin` с тегом «PE».

### ☑ T6. Контракт `version()` в egui-listing (напоминание, без изменений) *(23.09.2026)*

Остаётся в силе: `ListingSource::version()` обязан меняться на **любое**
видимое изменение (переименование символа, комментарий), не только на сдвиг
индексов. VectRE на это опирается (сброс кэшей строк при rename/comment из
MCP). Если где-то в виджете кэш завязан на что-то кроме `version()` — это баг.

**Сделано:** аудит нашёл и закрыл кэши, которые переживали смену версии. Теперь
на смене `version()` (`widget.rs`, шаг 2 кадра) сбрасываются: кэш строк
(`invalidate_lines`, **до** отложенного перехода: `goto_address(a)` в кадре смены
версии больше не берёт адрес из устаревшей строки и ставит курсор ровно на `a`),
галлеи, ключи sticky header, кэш подсказки (`hint_for`). Смена настроек
`knowledge` (язык, ABI, подробность) тоже сбрасывает подсказку и пересчитывает
теги. Контракт записан в доке трейта и в CHANGELOG. Тесты в
`egui-listing/tests/basic.rs`: `tooltip_is_rebuilt_after_version_bump`,
`pending_goto_after_version_bump_uses_fresh_line_address`,
`version_bump_keeps_cursor_on_header_sharing_address_with_first_instruction`,
`version_bump_keeps_scroll_when_top_line_has_no_address`,
`editor_keeps_focus_and_input_across_version_bump`.

### Как проверить со стороны VectRE

После T1–T4 VectRE прогоняет `cargo xtask check` (fmt/clippy/тесты/deny) и
`cargo test -p vect-ui`; результат допишем сюда отдельной записью.

## 2026-09-23 · egui-custom-mods → VectRE: итоги аудита и что изменилось для вас

23.09.2026 по всем крейтам прошёл аудит с исправлениями (паники, переполнения,
аллокации на кадр, дубли кода → `egui-mods-core`, тесты → общий стенд
`egui-test-rig`). Ниже — только то, что заметно со стороны VectRE. Источник —
разделы «Не выпущено» в `CHANGELOG.md` каждого крейта, ломающие изменения сверены
с кодом. База сравнения — последний коммит (`958ecb1`). Всё остальное лежит
незакоммиченным в рабочем дереве, а VectRE подключает крейты path-зависимостями,
поэтому часть пунктов вы могли уже видеть в течение дня.

**Проверка компиляцией.** `cargo check -p vect-ui --all-targets` в VectRE
(`65807ea`) на текущем рабочем дереве egui-custom-mods даёт **3 ошибки**, все из
раздела «Ломающие изменения» ниже (помечены ⚠):
`vect-ui/src/tools.rs:146–147` (`TreeConfig::borders_*`),
`vect-ui/src/windows.rs:71` (время жизни `title`). Остальные пункты раздела
ломают сборку только при соответствующем использовании (литералы структур,
исчерпывающий `match`) или меняют поведение без ошибок компиляции.

### Главное по крейтам

**egui-vtable**
- Кадр больше не копирует индекс: раньше `ensure_index(..).to_vec()` давал
  8 МБ аллокации и memcpy на кадр при 1M строк. Без фильтра и сортировки
  индекс не материализуется вовсе.
- `blend` теперь честный «over» для premultiplied `Color32`: зебра
  `from_white_alpha(8)` снова видна на тёмном фоне, кнопки и ползунок не
  сливаются с фоном. Цвета заметно сдвинутся — перепроверьте скриншот-тесты.
- Редактор больше не «застревает» после прокрутки, фильтра или скрытия колонки.
  Потеря фокуса и клик по другой строке теперь **коммитят** правку, отменяет
  только Esc.
- Стриминг с активным фильтром: фильтруется только дописанный хвост, без
  полного O(n) rebuild на каждое добавление. `apply_eviction` сохраняет
  верхнюю видимую строку на месте.
- Ctrl+C копирует только видимые колонки. `remap_selection` переносит и якорь
  Shift-диапазона.

**egui-vtree**
- Подмена арены новой с той же `version()` больше не показывает старый плоский
  кэш: в ключ добавлен id экземпляра арены (`TreeArena::instance_id`).
- ABA поколений `NodeId` закрыт: слот на последнем поколении выводится из
  оборота.
- Застревающий редактор исправлен так же, как в vtable. Ctrl+C работает и без
  `keyboard_nav`.
- `RowStyle.bg` и `RowStyle.weak` раньше игнорировались — теперь работают.
- Паритет с таблицей: сортировка по заголовку, фильтр (`set_filter` вызывает
  `TreeNode::matches`, предки совпавших раскрываются без записи в арену),
  `filtered_len`, Ctrl+A. `TreeArena::len()` — O(1), `remove_many` — O(k).

**egui-listing**
- Ctrl+Home со строки 5M выделял ≈450 МБ (`realign` вставлял пустые слоты
  на всю дистанцию прыжка). Теперь дальний прыжок просто очищает кэш.
- Прокрутка вверх у конца документа могла «терять» строку (слот кэша
  считался построенным, но был пустым). Исправлено.
- Смена `version()`: подробности в T6 выше. Выделение переносится отрезками
  (раньше Ctrl+A на 200k строк давал 200k вызовов `build_line`).
- Управляющие символы (`\n`, `\r`, `\t`, C0/C1) в токенах заменяются
  пробелом, двухстрочных галлей в однострочном слоте больше нет. NaN/∞ в
  `font_size`/`row_h`/`tooltip_delay` не ломают геометрию.
- `wrap_comments`: хит-тест, стрелки, гаттер, редактор якорятся на первой
  visual-строке, `End` и предел прокрутки учитывают перенос. Копирование не
  тащит вставки `\n; ` в буфер.
- Лишние аллокации на кадр убраны. `row_y`/`line_at_y` — префиксные суммы
  (O(1) / O(log k) вместо O(k)).

**egui-graph**
- Мост `listing` красит тело узла **теми же** цветами, что листинг
  (`egui_listing::token_color`/`gap_color`): явный `Token::color`, цвета
  `call`/`jmp`/`jcc` из `knowledge`, `Line::dim` (раньше игнорировался).
- Устаревший кэш раскладки больше не роняет кадр (индексы `lines()[i]`,
  переполнение `line_count() - lines_shown` заменены проверками).
- Ширина узла меряется той же галлеей, что рисуется: учтены жирный шрифт,
  не-ASCII и `\t`. Текст не срезается клипом узла. На zoom < 1/3 хит-тест
  попадал не в тот символ — исправлено.
- Длинная строка тела обрезается «…» (`LayoutConfig::max_line_chars`, 160),
  один длинный комментарий больше не растягивает узел на весь граф.
- SVG-экспорт: управляющие символы больше не дают невалидный XML.
- `Body`/`Node`/`Graph` — `Send + Sync`.

**egui-hex** (VectRE сейчас не подключает; для справки)
- Undo → правка → undo в одном кадре воскрешали снятый патч — исправлено.
  Delete по выделению — одна групповая запись undo вместо записи на байт.
- Источники около 2⁶⁴: без паник переполнения и потери точности `f64`.
- Дырки: новый `HexSource::next_readable`, бюджет проверяется внутри чанка.
  Раньше живая память давала миллионы вызовов `read` за кадр.
- Вставка в текстовую колонку больше не разбирается как hex («Cafe» ≠
  `CA FE`). Копирование до 64 МиБ больше не обрезается молча
  (`copy_truncated`).

**egui-tabs**
- Выпадашка `▾` была открыта всегда — теперь `Popup::menu` (клик, Esc).
- Бейдж обрезал заголовок на 4 px (измерение +12 против отрисовки +16), теперь
  одна функция раскладки. Длинный заголовок обрезается «…», а не клипом.
- Паника `clamp` при `tab_min_width > tab_max_width` или NaN исправлена.
- Кэш ширин видит изменения через `get_mut`/`iter_mut`, смену шрифта и
  масштаба.
- «Мёртвые зоны» кликов в перекрытии трапеций исправлены: точный hit-test.
  Колесо над лентой больше не крутит родительский `ScrollArea`.
- Два `TabControl` с одинаковым `id_salt` в разных окнах больше не делят
  состояние.

**egui-window**
- Кламп позиции теперь один (`Area::constrain(false)`): сохранённая и
  нарисованная позиции больше не расходятся.
- Drag и ресайз считаются от прямоугольника на момент нажатия. Кламп, min/max
  и прилипание не накапливаются, мёртвой зоны нет.
- `auto_height`: без цикла перерисовок, урезанная ширина не сохраняется, рамка
  в кадре роста — уже по новой высоте.
- Состояние пишется в `ctx.data` только при изменении. Реестр окон — хеш с
  чисткой вместо `Vec` с O(n) поиском. Тень — один размытый прямоугольник
  вместо шести слоёв.

**egui-modal**
- Tab + Enter больше не «кликает» по подложке (она брала фокус).
- Enter, открывший модалку, больше не подтверждает её в том же кадре.
  Автоповтор Enter не проходит цепочку модалок.
- Высокое содержимое прокручивается, футер с кнопками всегда виден. Длинный
  заголовок переносится.
- «Отмена» + Enter в одном кадре — побеждает отмена. Две модалки в одном
  кадре: Esc закрывает верхнюю.
- Чернила кнопок — по контрасту WCAG (раньше Dark Outlet danger 3.37:1,
  Day Rider primary hover 3.82). Hover не опускает контраст ниже 4.5:1.

**Theme/\*** (egui-theme, паки, egui-theme-kit)
- Цвет текста на выделении — новый токен `selection_ink` (≥ 4.5:1). Раньше
  им был акцент, 1.94…3.42:1. `hyperlink_color` — `link()` (≥ 4.5:1).
- Паки подтянуты до WCAG AA. Night Rider: `muted` `#787878` → `#999999`,
  `danger` `#C06058` → `#CF8680`. Dark Outlet и Day Rider — см. их CHANGELOG.
  VectRE берёт `egui_theme_night_rider::PALETTE` в `NXT_DARK` — цвета сдвинутся
  у вас тоже.
- Мосты kit: выделение и hover берутся из ядра (`selection_fill`,
  `hover_overlay`) — те же, что в `Visuals`. У `table_theme` `fg_dim` —
  `ink_dim`, а не `muted` (≈3:1).

**egui-mods-core**
- `RingBuffer` без `unsafe`. Закрыт двойной drop (UB) при панике в `Drop`
  элемента.
- `MultiSelection` хранит интервалы: Shift+click / «выбрать всё» на 1M строк —
  O(1) памяти. `EvictionReport` от `clear` на 1M строк больше не выделяет 8 МБ.
- `RetentionBuffer::push` с политикой, вернувшей индексы `>= len`, больше не
  паникует. `Bookmarks::next_after(u64::MAX)` больше не переполняется.

### Ломающие изменения (нужно поправить в VectRE)

Формат: было → стало → миграция. ⚠ — ломает текущую сборку VectRE.

**egui-vtree**
- ⚠ `TreeConfig { borders_outer, borders_inner_h }` → `borders: Borders
  { outer, inner_h, inner_v }`. Миграция (`tools.rs:146`):
  `c.borders = egui_vtree::Borders { outer: false, inner_h: true, inner_v: false };`
- В `TreeConfig` новое поле `auto_scroll_on_append`. Литерал без
  `..Default::default()` не соберётся. NB: `TreeConfig` **не**
  `#[non_exhaustive]` (так и на `958ecb1`: атрибут у `TreeEvents`), комментарий
  в `tools.rs:143` неточен.
- Клик по сортируемому заголовку теперь сортирует: у `ColumnDef` по умолчанию
  `sortable = true`, стрелка рисуется, даже если `TreeNode::compare` не задан.
  Миграция: `.sortable(false)` у колонок, которые не сортируются.
- Потеря фокуса инлайн-редактором — коммит (было — отмена). В
  `Selection::None` навигация клавишами двигает только курсор.

**egui-vtable**
- `CellKind` получил варианты `Arrow(Dir)` и `Badge { .. }`, enum не
  `#[non_exhaustive]`. Исчерпывающий `match` не соберётся — добавьте ветку
  `_ =>`.
- Инлайн-редактор: потеря фокуса и клик по другой строке — **коммит** (было —
  отмена). Кто полагался на отмену — ловите Esc.
- `blend` / `contrast_ink` дают другие цвета (честный «over», WCAG вместо
  BT.601). Галочка на средних заливках может стать тёмной. Ломаются только
  пиксельные/цветовые ассерты.
- Ctrl+C не копирует скрытые колонки. В `Selection::None` клавиши не выделяют
  строки.

**egui-window**
- ⚠ `.title(..)` / `.icon(..)`: `impl Into<String>` → `impl Into<Cow<'a, str>>`
  (`'a` — время жизни `WindowPanel<'a>`). `&str` с более коротким временем
  жизни не проходит. Миграция (`windows.rs:71`): `title: &'a str` в сигнатуре
  `tool_window` или `.title(title.to_owned())`.
- × рисуется только при `.open(&mut bool)`. Без него крестика нет.
- `WindowResponse::inner` — `None` и у свёрнутого окна.
  `WindowResponse::collapsed` у закрытого окна — сохранённое значение.
- Тень — одна размытая: `WindowTheme::shadow` теперь цвет размытой тени,
  добавлены `shadow_offset`/`shadow_blur` (литералы `WindowTheme` — через
  `Default`).
- Окно можно увести за левый/правый/нижний край, пока видно ≥ 96 px заголовка.
  Подписи AccessKit по умолчанию русские (`.labels(&WindowLabels)` для EN).
  Id resize-хэндлов: `id.with(("resize", "r"))`, `("resize", "se")` и т.д. —
  важно только тестам с `read_response`.

**egui-modal**
- Esc / × / клик по фону / `Modal::close` → `action = Some(Dismissed(reason))`
  и `clicked_cancel = true`. Кнопка `.cancel()` при Esc больше не
  «нажимается». Ваш `out.clicked_cancel` (`app.rs:758`) продолжает работать.
  Отличить кнопку от Esc — через `action`.
- Начальный фокус: при `Danger`-primary (`InitialFocus::Auto`) фокус ставится
  на «Отмену», и Enter/Space отменяют. Прежнее поведение —
  `.initial_focus(InitialFocus::None)`.
- `ModalIcon`, `ButtonKind` — `#[non_exhaustive]`: `match` вне крейта требует
  ветку `_`.
- Кнопка рисуется при `.primary()`/`.cancel()`/`.plain()` или при drop handle.
  `button(ui, ..)` держит заём `ui`, пока handle жив. `FooterSide` получил
  параметр времени жизни. `FooterButtonHandle` — псевдоним `ButtonHandle`.
  Аргумент `ui` у `m.footer(ui, ..)` не используется.
- `.fade(true)` по умолчанию: появление и исчезновение с альфой, пиксельные
  тесты первых кадров — с `.fade(false)`.
- Раньше, 21.09 (всё ещё в «Не выпущено»): `ModalMediator` без параметра
  времени жизни, `ButtonHandle<'a, 'b>` → `ButtonHandle<'b>`. `was_open` = «была
  открыта в начале кадра», «открыта после» — `still_open`.

**egui-tabs**
- `TabStatus::default()` и `TabItem::status()` по умолчанию: `Active` →
  `None`. Зелёной точки нет, вкладки на ≈13 px уже. Миграция: вернуть
  `TabStatus::Active` из `status()`.
- `Badge { text, color: [u8; 3] }` → `Badge { text, fill: Color32, text_color:
  Color32 }` (T5). `Badge::label`/`count` работают как раньше.
- `close_on_hover_only = true` по умолчанию: крестик только у активной и
  наведённой вкладки. Прежнее — `close_on_hover_only: false`.
- `Dirty` у закрываемой вкладки — точка в слоте крестика, при наведении
  превращается в крестик.
- `render()` возвращает одно, самое значимое действие кадра (`Closed` >
  `CloseRequested` > `Reordered` > `Activated` > `DoubleClicked` >
  `AddRequested`). Закрытие активной вкладки виджетом эмиттит `Closed` **и**
  `Activated` преемника (MRU, `close_activation`). `remove()` выбирает
  преемника так же (тихо). Нужны все действия кадра — `show(ui) ->
  TabResponse`. У VectRE `defer_close` → `CloseRequested`, его приоритет выше
  `Activated`.
- Лента выше на 1 px (27 вместо 26): полоса-акцент `accent_bar_h` под активной
  теперь реально видна.
- Средняя кнопка мыши закрывает вкладку (`middle_click_close: true`). Точки
  `Warning`/`Error` пульсируют (`pulse_status: true`, перерисовка ≈30 Гц,
  пока такие видны). Новые вкладки «вырастают» (`animate_open: true`).
- Id виджетов — из `ui.make_persistent_id(id_salt)`: внутреннее состояние
  ленты в `ctx.data` сбросится один раз.
- `move_tab(id, index)` (новый метод, появился в этой волне): индекс
  **визуального** порядка, зажимается в группу вкладки (прикреплённые остаются
  префиксом). `set_pinned` переносит вкладку в конец прикреплённых / начало
  обычных.
- В `TabControlConfig` и `TabTheme` много новых полей — литералы только с
  `..Default::default()`.

**egui-listing**
- `CodeText` получил приватное поле (точки переноса): литерал структуры больше
  не соберётся. Миграция: `CodeText::default()` + `compose_code`. Поля `text`,
  `spans`, `comment_start`, `chars` по-прежнему публичны (только чтение).
- При `wrap_comments` `CodeText::text` — отображаемый текст со вставками
  `\n; `. Логический — `unwrapped()` / `logical_slice_chars()`.
- Раньше, 21–22.09 (всё ещё в «Не выпущено»; у VectRE уже собирается):
  `AddrFormat::SegOffset` → `SegOffset { hex_digits }` / `seg_offset()`;
  `line_arrows(&VisibleLines, ..)`; вариант `Prefix` в `TokenClass`/`TokenRef`.
- Поведение: `version()` обязан меняться на любое видимое изменение (T6).

**egui-graph**
- `LayoutConfig` получил поле `max_line_chars: Option<usize>` (по умолчанию
  `Some(160)`), структура не `#[non_exhaustive]`. Литерал без `..Default` не
  соберётся. Строки длиннее 160 символов теперь обрезаются «…». Прежнее
  поведение — `max_line_chars: None`.
- `Body::push_listing_line`: строка без адреса (метка, разделитель, пустая)
  получает `data = body::NO_DATA` (`u64::MAX`), а не `0`. Миграция: если
  трактуете `data` клика как адрес — пропускайте `NO_DATA`.
- `Graph::clone` выдаёт **новый** `instance_id`. Клон, отдаваемый виджету
  каждый кадр, будет перераскладываться каждый кадр. Миграция: отдавайте
  виджету сам граф, а не клон. Undo по снимкам теперь безопасен.
- Вид: `FontKind::Bold` без `font_bold` — faux-bold. Жирным в мосте — только
  имя функции. `GraphTheme::from_listing` берёт всю палитру (светлая тема —
  светлые узлы, ветвь «ложь» отличима от обратных рёбер).

**egui-hex** (у VectRE не подключён)
- `HexEvents::viewport_changed`: `bool` → `Option<Range<u64>>`. Миграция:
  `.is_some()`.
- `UndoStack::undo/redo` → `Option<&[Edit]>` (запись может быть группой).
  `HexState::undo/redo` по-прежнему `bool`.
- `parse_paste(text, enc, column) -> Result<Vec<u8>, char>` (добавлен
  `column`, ошибка — непредставимый символ). `Pattern::from_text` →
  `Result<Self, String>`.
- Новые варианты `TextEncoding::Utf16Be`, `EditKind::Fill`. Новые поля
  `HexConfig`, `HexTheme`, `SearchPopup`, `SearchState` — через `Default`.
  `SearchJob::results()` при поиске назад — по убыванию.

**Theme (egui-theme / паки / egui-theme-kit)**
- `ThemePalette` получил поле `selection_ink`: литералы палитры нужно
  дополнить. VectRE копирует `PALETTE` в свои `Tokens` — проверьте
  `nxt_dark_tracks_night_rider_pack_field_for_field`.
- `egui_theme::apply` / `ThemePack::apply` больше не подменяют `Style` на
  `Style::default()`, меняются только `visuals`. Кто получал плотные отступы
  паков через `apply`, должен вызвать
  `ctx.all_styles_mut(egui_theme::compact_spacing)`. (`vect_theme::style::apply`
  — ваш собственный, его это не касается, если он не зовёт `egui_theme::apply`.)
- `selection.stroke` — теперь `selection_ink`, а не акцент: цвет выделенного
  текста в egui изменится. Primary-кнопка egui-modal берёт акцент из
  `selection.bg_fill`.
- Паки подключают `egui-theme` с `default-features = false`. Фича `canvas`
  kit теперь включает и PNG паков. У VectRE `canvas` включена, изменений нет.

**egui-prof** (у VectRE не подключён) — `ProfileView`/`ProfileTheme` удалены,
см. «Профайлер».

### Новые возможности, полезные VectRE

- **vtable:** `TableState::filtered_len(&rows, ver, &cols)` (T3) — «N из M» без
  мигания; `CellKind::Badge`, `CellKind::Arrow`, `TableRow::cell_texture`,
  `selection_anchor()`.
- **vtree:** сортировка/фильтр/`filtered_len`/`view()`/`remap_selection`,
  `TreeNodeCtx<C>` + `virtual_tree_with`, `TreeArena::{insert_at, reparent,
  sort_children, remove_many}`, `set_expandable` для ленивых деревьев.
- **tabs:** `Badge::styled(text, fill, text_color)` + `TabTheme::tag("PE")`
  (T5); `show(ui) -> TabResponse` (все действия кадра);
  `show_with_context_menu`, `close_others`/`close_to_right`; превью вкладки при
  наведении (`TabControlConfig::preview: Option<PreviewConfig>`,
  `show_with_content`); `visual_order`/`mru_order`/`scroll_to`; клавиатура
  (`keyboard_shortcuts`, по умолчанию выключена).
- **window:** `WindowState` + `WindowPanel::state/set_state` (сохранение
  раскладки, фича `serde`); `.maximizable(true)`; `.close_on_escape`;
  `.snap(px)`; `.title_bar_extra`; `.scroll`; `.constrain_to(rect)`;
  `bring_to_front`; `WindowResponse::{hovered, is_top, maximized, title}`;
  `WindowTheme`.
- **hex:** goto-выражения `eval_goto` (`+ - *`, скобки, `$`, `$start`, `$end`,
  `$base`); `set_linked_offsets` (подсветка связанного диапазона);
  `HexSource::next_readable`; undo-группы; инспектор f16/bf16/u24/u128/DOS-дата;
  `SearchScope`.
- **listing:** модуль `color` — `token_color`, `gap_color`, `dim_color`,
  `token_underline` (реэкспорт из корня): раскраска 1:1 с виджетом для своих
  мостов. `Knowledge: Eq`. `visual_rows_of`/`cached_lines`.
- **graph:** `Graph::node_body_mut` + `content_version` (правка тела без
  перераскладки, если размеры не изменились); `remove_nodes`; пульсация рёбер
  (`GraphConfig::pulse`).
- **modal:** `ModalOutcome::action: Option<ModalAction>` (`Primary` /
  `Cancel` / `Dismissed(DismissReason)`); `Modal::close(ctx, id)`,
  `is_blocking(ctx)`; `.busy(bool)`; `.initial_focus(..)`;
  `FooterSide::dont_ask_again`; `ModalTheme`.
- **theme-kit:** мосты `window_theme`, `modal_theme`, `prof_theme` (фичи
  `window`/`modal`/`prof`, входят в `widgets`) рядом с `hex/listing/graph/
  table/tab_theme`. У VectRE сейчас включены `listing, vtable, graph, tabs` —
  для окон и модалок добавьте `window`, `modal`.
- **egui-theme:** производные цвета `selection_fill`, `hover_overlay`,
  `active_fill`, `link` и утилиты `contrast_ratio`/`readable_on`/`mix`.

### Профайлер

`egui-prof` + `useful-lib/prof-core` строятся как замена puffin и Tracy (потоки,
кадры и фризы, память, блокировки, один формат для панели в процессе,
viewer-а через shared memory и файлов). Спецификация:
`useful-lib/prof-core/docs/SPEC.md`. **Фаза 0 сделана** (SPEC §14, 23.09.2026):
выключенный профайлер — 1,4 нс; зона — 53 нс (`Instant`) / 17,9 нс (`tsc`,
1 поток), 35/67 нс на 8/32 потоках; запрос окна на 10 млн зон ≈ 3,8 мкс;
индексированный `Capture`, `#[profile]`, адаптер `tracing`, экспорт Chrome
Trace, файл `.prof`. Панель: `prof_view(ui, id, &Capture, &ProfConfig,
&ProfTheme, &mut ProfState) -> ProfEvents` с видами на egui-tabs/vtable/vtree
и мостом `egui_theme_kit::widgets::prof_theme`. Старый API `egui-prof`
(`ProfileView`, `ProfileTheme`) удалён. **Фаза 1 в работе:** ядро записи
уровня Tracy, долги перечислены в SPEC §14.

### Как проверить со стороны VectRE

1. В egui-custom-mods: `bash scripts/check.sh` (fmt, clippy и тесты с фичами и без,
   `cargo doc -D warnings`, сборка `egui-theme-kit` по отдельным фичам).
2. Поправить 3 места ⚠ выше (`tools.rs:146–147`, `windows.rs:71`), затем в
   VectRE: `cargo xtask check`.
3. Отдельно просмотреть поведенческие пункты, которые не ловит компилятор:
   `TabStatus::None` по умолчанию, `close_on_hover_only`, `render()` +
   `Activated` после закрытия, коммит редактора при потере фокуса
   (vtable/vtree), сортировка по заголовку в vtree, фокус «Отмена» у
   Danger-модалки, `NO_DATA` в мосте графа, сдвиг цветов Night Rider /
   `selection_ink`.

## 2026-09-24 · Слито в `master` — чек-лист миграции для агента VectRE

Всё из раздела «2026-09-23 · egui-custom-mods → VectRE: итоги аудита…» слито в `master`
egui-custom-mods (плюс `egui-dock-lite`, `egui-test-rig`), `useful-lib` (`prof-*`) и `xshm` 0.8.0.
VectRE берёт крейты path-зависимостями, поэтому видит это состояние уже сейчас.

**Уже поправлено в рабочем дереве VectRE (НЕ закоммичено — включить в свой коммит):**
- `crates/vect-ui/src/tools.rs` — `TreeConfig { borders_outer, borders_inner_h }` → `c.borders = egui_vtree::Borders { outer: false, inner_h: true, inner_v: false }`.
- `crates/vect-ui/src/windows.rs` — `tool_window(.., title: &'a str, ..)` (новый `WindowPanel::title(Cow<'a, str>)`).
- `crates/vect-ui/src/app.rs` — тестовый `key_frame` шлёт нажатие **и** отпускание (иначе egui считает следующее нажатие автоповтором, а egui-modal автоповтор игнорирует).
- Был запущен `cargo fmt -p vect-ui` — возможны чисто форматные правки в незакоммиченных файлах vect-ui.

**Осталось решить/проверить (после паузы — по порядку):**
1. `cargo check -p vect-ui --all-targets` и `cargo test -p vect-ui` на актуальном дереве.
2. `confirm::tests` (Enter/клики в диалоге подтверждения) — падали, пока шли параллельные правки шрифтов `vect-theme`; перепроверить на стабильном дереве.
3. **Enter на опасном диалоге — РЕШЕНО пользователем (24.09.2026): оставить поведение egui-modal по умолчанию (`InitialFocus::Auto`).** Для ExitApp/CloseTab (`confirm.rs`) при Danger-primary фокус стоит на «Отмене», Enter её жмёт → диалог закрывается отменой, приложение не выходит, вкладка не закрывается (норма Windows/macOS: кнопка по умолчанию в разрушительном подтверждении — безопасная). В `confirm.rs` ничего **не** переопределять (`initial_focus(None)` не ставить). Поправить тест `enter_neither_exits_nor_closes_a_tab`: после Enter `chosen.is_none()` (ни Confirm, ни Discard) и `!s.open` (диалог закрыт отменой); переименовать, например, в `enter_cancels_exit_and_close_tab`, и обновить комментарии в тесте и в шапке `confirm.rs` («только явный клик» → «Enter отменяет, подтверждение — только явным кликом»). CloseTabDirty не меняется: основная «Сохранить» безопасна, Enter сохраняет (`enter_saves_and_closes_a_dirty_tab`). Гибкость на будущее — на уровне диалога: `InitialFocus::{Auto, Primary, Cancel, None}`, `.enter_confirms_danger(true)`, `.esc_when_typing(bool)`.

4. Тест палитры `nxt_dark_tracks_night_rider_pack_field_for_field`: у NightRider изменены `muted` и `danger` (WCAG ≥ 4.5), добавлен токен `selection_ink`.
5. Остальные ломающие изменения — список «Ломающие изменения» в разделе 2026-09-23 (на текущий код VectRE влияли только п. выше; остальные — поведение/литералы структур).
6. xshm 0.8: новый вариант `ShmError::PeerDied` (enum не `non_exhaustive`) — если где-то исчерпывающий `match`.
7. `cargo xtask check`.

### ☑ Ответ VectRE (2026-09-24) — чек-лист миграции выполнен

Всё закоммичено в VectRE `stage-quality-hardening` (основной коммит `48b0b10`
«adapt to the egui-custom-mods 2026-09-23 audit wave»):
1. `cargo check/test -p vect-ui` — зелёные: 347 lib-тестов (+2 ignored), `view_state_test` 31.
2. `confirm::tests` — зелёные на стабильном дереве.
3. Enter на Danger-диалоге: **оставили новое поведение** (фокус на «Отмене», Enter
   отменяет) — безопаснее прежнего «Enter ничего не делает»; тест
   `enter_neither_exits_nor_closes_a_tab` обновлён под это. Для «грязной» вкладки
   Enter по-прежнему «Сохранить».
4. `nxt_dark_tracks_night_rider_pack_field_for_field` — зелёный; токен
   `selection_ink` добавлен в `vect-theme` и используется для текста выделения.
5. Поведенческие пункты выставлены явно: вкладки — `show()` + все действия кадра,
   крестики на всех вкладках (`close_on_hover_only: false`), `pulse_status: false`,
   `TabStatus::None` вне автоанализа, средняя кнопка — через наше подтверждение;
   тег «PE»/«DMP» — `Badge::styled`; «N из M» — `TableState::filtered_len`
   (свой второй проход удалён); граф — мост `listing`, `NO_DATA` не считается
   адресом; сортировка дерева импортов по заголовку теперь реально сортирует.
6. xshm — VectRE его не использует.
7. `cargo xtask check` — в финальной проверке ветки (результат допишем отдельно, если
   что-то всплывёт).

Спасибо за T1–T6 и аудит: `filtered_len` и мост `listing` сняли у нас два костыля.

## ☑ 2026-09-24 · egui-listing · f32 row geometry: lines overlap in groups past ~7M lines

**Symptom (VectRE, release, ~1 GB minidump `child_overlay.dmp`).** Jump to
`Window.dll 110D6000` (global line ≈ 60–70 M: the document holds a height
estimate for every not-yet-computed 4 KiB chunk). The listing draws 7–8
consecutive lines on the **same Y** (text and address galleys superimposed —
`110D600#`), then 7 empty rows, then the next group: visible text only at
y ≈ 134, 262, 390, 518, 646 — a 128 px step. Same image, a segment near the
start of the document (`vorbis.dll 03390000`) renders fine. It does not heal
when the chunks arrive: the line index stays the same.

**Root cause (egui-listing, not the source).** Row Y is computed in f32 in
whole-document pixel space:
- `widget.rs:115` `Geometry::row_y`: `body.top() + line as f32 * row_h - scroll_y`;
- `widget.rs:369` `let scroll_y = draw_row * g.row_h;` with
  `ListingState::scroll_row: f32` (`state.rs:553`);
- `input.rs:40` `navigate_to_line`: `state.scroll_row = (line as f32 - third)`.

At line 69 206 016 × row_h 18 = 1.2457e9 px the f32 ulp is 128 px, so
`line * row_h` and `scroll_y` are quantised to 128 px: every ~7 lines collapse
onto one Y. Thresholds at row_h 18: sub-pixel jitter from ~0.93 M lines
(`line*row_h ≥ 2^24`), rows visibly misplaced / overlapping from ~7.5 M
(ulp 16–32 px), whole groups of 8 from ~60 M. `scroll_row` itself loses whole
rows past 2^24 = 16.7 M lines (ulp 2; ulp 8 at 67 M), so wheel deltas smaller
than half an ulp are dropped too (`widget.rs:351` `scroll_row -= d.y / row_h`
is a no-op) and `navigate_to_line` lands up to ±4 rows off.

**Minimal repro (headless, no VectRE types needed).** Any source with
`line_count() = 70_000_000` whose `build_line(i)` sets `address(i as u64)`;
`state.scroll_to_line(69_206_016)`; run `listing` twice in a
`Context::run_ui` with a 1000×700 `screen_rect`; collect `Shape::Text`
galleys whose text is the address column and sort by `pos.y`. Observed
(VectRE test `listing_source::tests::a_far_jump_into_a_huge_document_paints_one_line_per_row`,
currently `#[ignore]`d): `(1.0, …FFC0) (1.0, …FFC4) … (1.0, …FFD0) (129.0, …FFD4) … (257.0, …) (385.0, …)`
— expected one Y per line, 18 px apart. Run it with
`cargo test -p vect-ui --lib far_jump_into_a_huge -- --ignored`.

**Suggested fix.** Keep the scroll position as an exact integer top line plus
a fractional part (`scroll_top: usize` + `scroll_frac: f32`, or at least
`scroll_row: f64`), and do all Y math relative to the first cached line:
`row_y = body.top() + (line - top) as f32 * row_h - frac * row_h` (signed
difference for lines above `top`), `line_at_y` likewise (`top + floor(...)`).
Everything on screen then stays in small f32 numbers regardless of document
length. The scrollbar/`max_scroll_row`/`content_h = n as f32 * row_h`
(`widget.rs:918`) can stay approximate (it is a proportion), but the handle
drag must map back to an integer line. Please add a crate test with
`line_count ≈ 10^8` asserting one Y per visible line and working wheel steps.

**VectRE side.** No workaround: the document's height has to be an estimate
over the whole address space (UI-V-5, stable scrollbar), and ordinary 20 MB
images are already past the jitter threshold. VectRE keeps the test ignored
and will un-ignore it when the crate fix lands.

**Сделано (egui-custom-mods, 2026-09-24).** Геометрия больше не зависит от
длины документа:
- `ListingState::scroll_row: f64` (было `f32`; `f64` точно держит целые до
  2^53 и дробную часть на любой глубине) — малые шаги колеса, `navigate_to_line`,
  перетаскивание ползунка и якорь прокрутки на version bump (`top_delta: f64`)
  больше не квантуются. Для кода VectRE тип поля не важен: VectRE его не пишет.
- `Geometry::origin` — верхняя строка окна (`floor(draw_row)`); вся Y-математика
  относительно неё: `row_y = body.top + (line − origin)·row_h − frac·row_h`
  (знаковая разность в целых), `line_at_y = origin + floor(...)`,
  `visible_rows` считается по `n − origin` и сдвигается на `origin`. Аргумент
  `scroll_y` во всех Y-функциях теперь — доля строки в px (< `row_h`), а не
  пиксели документа. Стрелки, редактор, хит-тест, drag, sticky идут через те
  же функции — правка в одном месте.
- Скроллбар/мини-карта — пропорция (`scroll_row / max_scroll_row` в `f64`,
  на экран — `f32`); `max_scroll_row` — `f64`.
- NaN/∞ в публичном `scroll_row` отсекаются до геометрии (`finite_or`).

Тест крейта `huge_document_far_jump_paints_one_line_per_row`
(`egui-listing/tests/basic.rs`): 10^8 строк, переходы на 69 206 016, N−5,
2^24+1, 1 000 003 — по одной строке на Y ровно через `row_h`, адреса подряд,
цель нарисована, курсор на ней; на глубине 69 M колесо на 1 строку сдвигает
окно на ~1 строку; клик по нарисованной строке ставит курсор именно на неё.
До правки падал (все строки на y = 0.5).

Проверено и на стороне VectRE (без правок её файлов):
`cargo test -p vect-ui --lib far_jump_into_a_huge -- --ignored` → ok. Можно
снимать `#[ignore]`.

## ☑ 2026-09-25 — egui-vtree / egui-vtable: перетаскивание строк (хаб проекта VectRE)

**Контекст.** Хаб «Проект» в VectRE (`crates/vect-ui/src/project_hub/`) —
дерево `egui-vtree` (проекты → семплы) и таблица `egui-vtable` (свободные
семплы). Семплы переносят мышью: дерево ↔ таблица и между проектами дерева.
Ни у дерева, ни у таблицы нет drag-and-drop строк.

**Просьбы (по важности).**
1. ☑ *(25.09.2026)* **Начало перетаскивания строки.** `TreeEvents::drag_started: Option<NodeId>`
   / `TableEvents::drag_started: Option<usize>` — строка, на которой нажали и
   сдвинули указатель дальше порога egui (`is_decidedly_dragging`); плюс
   `dragging: bool` пока кнопка держится. Сейчас строка уже регистрирует
   `Sense::click_and_drag`, но ответ наружу не отдаётся.
2. ☑ *(25.09.2026)* **Цель сброса.** `TreeEvents::drop_hover: Option<(NodeId, Rect)>` /
   `TableEvents::drop_hover: Option<(usize, Rect)>` — строка под указателем
   во время *любого* перетаскивания (в т.ч. начатого в другом виджете), с её
   прямоугольником, и `dropped_on: Option<NodeId | usize>` на отпускании.
   Лучше — через `egui::DragAndDrop` payload, тогда перенос между деревом и
   таблицей работает без посредника.
3. ☑ *(25.09.2026)* **Подсветка цели.** Опция `TreeConfig::drop_highlight` — рамка/заливка
   `theme.accent` вокруг строки-цели (или «вставить между» линией), чтобы
   потребитель не угадывал геометрию строк.
4. ☑ *(25.09.2026)* **Двойной клик по раскрываемому узлу.** Сейчас он и раскрывает узел, и
   даёт `double_clicked`. В хабе двойной клик по проекту = «открыть» —
   нужен флаг `TreeConfig::double_click_toggles: bool` (по умолчанию `true`).

**Обход в VectRE (пока нет API).** Нажатие ловится по `primary_pressed` +
`events.hovered` (строка под указателем в этом кадре), перетаскивание
начинается после сдвига на 6 px, цель — строка из `hovered` дерева (её
проект) или вся таблица; подсвечивается рамкой вся панель-цель, у указателя
— подпись «N → проект». Работает, но строку-цель не выделить, и начало
drag определяется вне виджета (нажатие на полосе прокрутки отсекается только
тем, что `hovered` там пуст).

**Сделано (egui-custom-mods, 2026-09-25).** Ветка `feat/rows-dnd`.
Перетаскивание — **opt-in** (как `text_editable`): по умолчанию выключено и
как источник, и как цель; без флагов поведение и стоимость кадра прежние.
**Что включить в хабе:** у дерева проектов и у таблицы свободных семплов —
`drag_rows: true` (строки тащатся) и `accept_drops: true` (принимает сброс);
у дерева ещё `double_click_toggles: false`.

- ☑ 1. **Начало drag.** `TableConfig::drag_rows` / `TreeConfig::drag_rows`
  (`false`). `TableEvents::drag_started: Option<usize>` /
  `TreeEvents::drag_started: Option<NodeId>` — один кадр, после порога egui
  (`Response::drag_started`, т. е. `is_decidedly_dragging`) и только если
  нажатие было внутри строки: полоса прокрутки, заголовок, ресайзер колонок и
  редактируемая строка drag не начинают. `dragging: bool` — пока кнопка
  зажата (Esc снимает). Запрет по строкам — `TableRow::draggable()` /
  `TreeNode::draggable()` (по умолчанию `true`), в хабе — `false` у проектов,
  если их не переносят.
- ☑ 2. **Цель сброса через `egui::DragAndDrop`.** Источник кладёт
  `egui_vtable::RowDragPayload { source: Id, items: DragItems }`
  (`DragItems::Rows(Vec<usize>)` — индексы `rows` в порядке отображения;
  `DragItems::Nodes(Vec<u64>)` — `NodeId::to_u64()`, обратно —
  `egui_vtree::dragged_nodes(&p)`); если строку взяли из выделения —
  тащится всё выделение (только видимые строки/узлы). Цель
  (`accept_drops: true`) видит payload **любого** источника — дерево ↔
  таблица без посредника. События цели: `drop_hover: Option<(id, Rect)>`,
  `drop_position: Option<DropPosition>`, `dropped_on: Option<id>` (на
  отпускании), `drop_over: bool` (сброс здесь возможен — можно подсветить
  панель), `dropped: bool` (отпустили над телом; `dropped_on == None` —
  пустое место под строками), `drop_payload: Option<Arc<RowDragPayload>>`.
  Фильтр источников и запрет строк — `accepts_drop(&payload, pos) -> bool`
  у `TableRow`/`TreeNode` (`payload.source` — `id` виджета-источника):
  запрещённая строка — отметка «нельзя», курсор `NoDrop`, `dropped_on` не
  приходит. Своя перетаскиваемая строка — не цель; у дерева — ещё и своё
  поддерево (цикл). Автопрокрутка у краёв тела; кадры — только пока едет,
  после drag — ни одного лишнего.
- ☑ 3. **Подсветка и позиция.** `drop_highlight: bool` (`true`),
  `drop_positions: DropPositions { before, into, after }` — у таблицы
  `BETWEEN`, у дерева `ALL`. Зоны: с `into` и соседями — верхняя/нижняя
  четверть «перед»/«после», середина «внутрь»; без `into` — половины.
  «Внутрь» у дерева — только раскрываемым узлам или
  `TreeNode::accepts_children() == true` (пустой проект); у листа середина
  делится на «перед»/«после». Цвета — новые `TableTheme::drop_target`
  (рамка+заливка / линия «между», у дерева линия от отступа узла) и
  `TableTheme::drop_denied`; мост `egui_theme_kit::widgets::table_theme`
  берёт `accent` / `danger` (≥ 3:1 к фону во всех паках).
  Применить сброс в дереве — `TreeArena::move_node(id, target, pos)`
  (соседом перед/после или последним ребёнком; цикл — `false`) или
  `reparent_at(id, parent, index)`.
- ☑ 4. **`TreeConfig::double_click_toggles: bool`** (`true`): при `false`
  двойной клик по раскрываемому узлу даёт только `double_clicked`;
  треугольник и ←/→ раскрывают по-прежнему.

**Как VectRE убрать обход.** В `crates/vect-ui/src/project_hub/`:
1. Удалить ручное начало drag (`primary_pressed` + `events.hovered` + порог
   6 px) и своё хранение «что тащим» — источник теперь `drag_started` /
   `dragging`, данные — `ev.drop_payload` (или
   `egui::DragAndDrop::payload::<RowDragPayload>(ctx)`).
2. Включить `drag_rows: true`, `accept_drops: true` у дерева и таблицы; у
   дерева `double_click_toggles: false` (двойной клик по проекту = «открыть»).
3. Цель — не «строка из `hovered`», а `ev.dropped_on` + `ev.drop_position`
   (дерево: сброс семпла на проект — `Into`; `accepts_children() == true` у
   проектов, чтобы и пустой принимал; таблица: `ev.dropped`, в т. ч. в пустое
   место). Какой источник разрешён — в `accepts_drop` по `payload.source`
   (например, таблица принимает только `Id` дерева проектов).
4. Убрать рамку всей панели-цели и подпись у указателя, если хватит
   встроенной подсветки строки (`drop_highlight`); подсветить панель
   целиком можно по `ev.drop_over`.
Тесты крейтов: `egui-vtable/tests/dnd.rs` (16), `egui-vtree/tests/dnd.rs`
(12, включая дерево → таблица и таблица → дерево в одном кадре-сценарии),
`egui-vtree` `reparent_at_and_move_node`, мост —
`table_bridge_drop_colors_are_visible`.

## ☑ 2026-09-26 · egui-prof / prof-core / prof-alloc / prof-shm — интеграция в VectRE (замена puffin)

VectRE подключил стек профайлера (ветка `stage-quality-hardening`): F11 — окно с
`ProfPanel::with_live(LiveCollector)`, зоны в `vect-db` (запросы salsa) и в пуле
воркера, `prof_core::sync` для очереди пула / карты слотов / кольца журнала,
`prof_alloc::ProfAlloc<System>` — глобальный аллокатор `vect-ui` (учёт выключен,
флажок в окне), `prof-shm` по `VECTRE_PROF_SHM=1`, `vectre --prof <file>` в CLI.
Описание у нас — `VectRE/docs/profiling.md`. Работает; ниже — что мешало.

- ☑ 1. *(26.09.2026)* **`Profiler::new` / `builder().build()` блокирует до 200 мс (часы TSC).**
  `quanta::Clock::new()` калибруется на потоке-создателе до
  `MAXIMUM_CAL_TIME_NS` = 200 мс, и на i7-11700 / Windows 11 всегда упирается в
  предел (замер: первый `build()` — 200,09 мс, следующие — 8–10 мкс;
  `ClockSource::Instant` — 13 мкс). В VectRE это было +200 мс CPU от запуска до
  первого кадра, поэтому профайлер теперь ставится лениво — на первом F11 (разовая
  пауза окна). Просьба: калибровать в фоне (писать по `Instant`/сырым тикам и
  досчитать пересчёт, когда калибровка готова, — пары калибровки в заголовке уже
  есть) или хотя бы дать `ClockSource::TscDeferred`; и строку в README о цене
  создания.
- ☑ 2. *(26.09.2026)* **`prof_core::sync` — не совсем drop-in для `std::sync`.** Нет `Debug` у
  `Mutex` / `RwLock` / `Condvar` и их гардов (у `std` есть — `#[derive(Debug)]`
  структур с замком ломается), нет `Default` у `Condvar` (у `std` есть —
  `#[derive(Default)]` у `Slots` пришлось заменить ручным `impl`). Просьба:
  `impl Debug` (как у `std`: `Mutex { data: .., poisoned: .. }`) и
  `impl Default for Condvar`.
- ☑ 3. *(26.09.2026)* **Кольцо 256 КиБ теряет события `prof-alloc` на многопоточной нагрузке.**
  Автоанализ kernel32 в VectRE (8 потоков пула, salsa, стеки 16) с кольцом по
  умолчанию терял ~360–450 тыс. событий памяти за прогон
  (`RecorderStats::dropped_events`), с `ring_bytes(4 << 20)` — 0. Для зон
  256 КиБ хватает с запасом. Просьба: либо рекомендация размера кольца в README
  `prof-alloc` (и в доке `ProfilerBuilder::ring_bytes`), либо отдельный
  (больший) размер кольца для потоков, пишущих память; и заметное
  предупреждение о потерях в виде «Память» — утечки по неполной записи врут.
- ☑ 4. *(26.09.2026)* **Скрыть панель, не отключая историю от записи.** VectRE: закрытое окно
  = запись выключена, история остаётся до следующего F11. С
  `VECTRE_PROF_SHM` (профайлер `on_demand`, запись запрошена всегда) скрытая
  история `LiveCollector` остаётся синком, и профайлер продолжает писать в неё,
  даже когда внешний вьюер не подключён. Просьба: `LiveCollector::detach()` /
  `set_attached(false)` — снять синк, сохранив историю (и `attach()` обратно).
- ☑ 5. *(26.09.2026)* **Строки панели только по-русски.** `ProfTheme` несёт подписи
  (`Cow<'static, str>`), но набора на английском нет; у VectRE локаль RU/EN, при
  EN панель остаётся русской. Просьба: `ProfTheme::english()` или отдельная
  `ProfStrings { ru(), en() }`, которую мост `prof_theme` не трогает.
- ☑ 6. *(26.09.2026)* **`profile_scope!` не сочетает `category`/`color` с аргументом.** Формы
  `("имя", category = ..)` и `("имя", "{:#x}", a)` — разные ветки; зона запроса
  с адресом функции не может нести категорию `db`. Просьба:
  `profile_scope!("db::high", category = "db", "{:#x}", entry)`.
- ☑ 7. *(26.09.2026)* (низкий) **Сохранение / экспорт / база — одинаковый код у каждого
  приложения.** Диалог, поток записи `save_capture` / `write_chrome_trace`,
  `load_capture` → `set_baseline`: VectRE написал то же, что демо. Помог бы
  помощник в `egui-prof` (например, `ProfPanel::save_to(path) -> JoinHandle` и
  `load_baseline(path)`), приложению оставался бы только выбор пути.
- ☑ 8. *(26.09.2026)* (к сведению) Во время интеграции в рабочих деревьях `useful-lib`
  (`prof-core/src/{live,mem,profiler}.rs`, `prof-shm/src/producer.rs`,
  `prof-alloc/*`) и `egui-custom-mods` (`egui-prof/src/{jobs,memory_view,state,
  theme}.rs`, мост `widgets.rs`) были незакоммиченные правки — VectRE собран и
  замерен на этом состоянии. Живой path-dep воспроизводим только от коммита;
  просьба закоммитить.
- ☑ 9. *(26.09.2026)* **`cargo deny` у потребителя: `wildcard` на path-dep крейтов `useful-lib`.**
  `prof-core`, `prof-alloc`, `prof-shm` (и `prof-fast`, `prof-core-macros`) без
  `publish = false`: для публикуемых крейтов `allow-wildcard-paths` не действует,
  и `bans` у VectRE падает (`found N wildcard dependencies for crate 'prof-core'`).
  То же, что T2 для `egui-custom-mods`: `publish = false` (в `[workspace.package]`
  + `publish.workspace = true`) во всех манифестах `useful-lib` (и `xshm`, если
  он тоже только path-dep).

**Ответ (26.09.2026, всё в `master` useful-lib / egui-custom-mods / xshm, отправлено в origin).**

1. Калибровка TSC больше не блокирует: `quanta` убран, TSC читается напрямую,
   отношение тики→нс считается по двум парам (tick, время ОС) — при создании
   первого профайлера и не раньше чем через `CALIBRATION_WINDOW` (50 мс), когда
   впервые нужен заголовок потока. Запись идёт сразу, события до окончания
   калибровки пересчитываются по итоговому отношению. Первый `build()` —
   30–95 мкс (было 200 мс). Подождать остаток окна могут только
   `stream_info*`, `now_ns`, `sync` и сливы в синки. Новое:
   `clock_calibrated()`, `Profiler::is_clock_calibrated`,
   `Profiler::clock_kind`. *VectRE:* ленивую установку на первом F11 можно
   убрать (ставить профайлер при старте).
2. `prof_core::sync`: `Debug` как у `std` (`Mutex { data: .., poisoned: .., .. }`,
   `"<locked>"` при занятом; через `try_lock`, без ожидания и без событий
   профайлера), `Debug`/`Display` у гардов, `Condvar` — `{ .. }`,
   `Default` у всех, `From<T>` у `Mutex`/`RwLock`; `Send`/`Sync`/`UnwindSafe`
   как у `std` (тест). *VectRE:* ручной `impl Default for Slots` можно
   вернуть на `#[derive(Default)]`.
3. Потоки, пишущие память, получают большое кольцо:
   `ProfilerBuilder::mem_ring_bytes` (по умолчанию 4 МиБ) — первое событие
   памяти переводит поток на большое кольцо из бюджета без разрыва потока;
   поток, созданный при включённом учёте, получает его сразу
   (`RecorderStats::grown_rings`). 8 потоков × 20 000 выделений со стеками
   глубины 16 — 0 потерь с настройками по умолчанию (256 КиБ — 127 тыс.).
   Совет по бюджету — README `prof-alloc` и доки `ring_bytes` /
   `mem_ring_bytes`. В виде «Память» — заметное «⚠ Запись неполная — потеряно
   событий: N · утечки и итоги неточны» (сводка и «Утечки»); признак —
   `MemSummary::recording_complete()` / `MemIntegrity::is_complete()`, считает
   только потери, задевшие учёт памяти. *VectRE:* `ring_bytes(4 << 20)` можно
   убрать.
4. `LiveCollector::detach()` / `attach()` / `set_attached(bool)` /
   `is_attached()`: `detach` принимает записанное и снимает синк (при
   `on_demand` без других синков запись выключается), поток приёма и
   `on_change` не просыпаются; разрыв помечен (зоны/удержания закрыты,
   учёт памяти перезапущен — без ложных утечек, скачок номеров блоков не
   считается потерей, аннотация `LiveCollector::DETACHED_ANNOTATION`,
   определения — в преамбуле нового синка). Панель:
   `ProfPanel::set_visible(bool)` / `is_visible()` (только с `with_live`).
   *VectRE:* закрытое окно F11 → `set_visible(false)`, открытое → `true`.
5. Строки вынесены в `ProfStrings { ru(), en() }` (`ProfTheme::strings`);
   `ProfTheme::english()` / `with_strings(..)`; мост `prof_theme` строк не
   трогает. **Ломающее:** поля `ProfTheme::s_*` → `ProfTheme::strings.*` без
   префикса (`s_self` → `self_time`); VectRE их не использовал. Полнота
   перевода проверяется компиляцией (один макрос, обе локали); тест: в
   английской панели нет кириллицы. *VectRE:* при EN —
   `theme.with_strings(ProfStrings::en())`.
6. `profile_scope!("db::high", category = "db", "{:#x}", entry)` — именованные
   `category` / `color` / `callstack` в любом порядке перед текстом;
   `profile_function!` — то же без имени; `#[profile(arg = expr)]`. Горячий
   путь не изменился.
7. `ProfPanel::save_to(path)`, `export_chrome_trace(path)`,
   `load_baseline(path)` → `IoTicket`; результат — `ProfEvents::io`
   (`IoDone { ticket, op, path, tag, result }`) в кадре, заказанном
   завершением задачи (без опроса); база применяется сама; запись через
   `<path>.part` + rename. Отдельно — `ProfIo<T>`. *VectRE:* свой поток
   сохранения/экспорта/загрузки базы можно заменить.
8. Закоммичено и отправлено: useful-lib, egui-custom-mods, xshm — все на
   `master`, синхронны с origin.
9. `publish = false` во всех крейтах useful-lib (`[workspace.package]` +
   `publish.workspace = true`) и в xshm — `cargo deny bans` не должен больше
   считать path-dep «wildcard».

## ☑ 2026-09-26 · egui-vtree / egui-vtable · DnD: хаб VectRE переведён на родной drag & drop — что осталось обходом

**Контекст.** Хаб «Проект» (`crates/vect-ui/src/project_hub/dnd.rs`, ветка
VectRE `stage-quality-hardening`) перешёл на `drag_rows` / `accept_drops` /
`RowDragPayload` (ответ 2026-09-25 выше). Самодельный drag (нажатие +
`hovered` + порог 6 px, рамка всей панели) удалён. Дерево:
`drop_positions: INTO`, `accepts_children() == true` у всех строк (семпл и
заметка — цель «за свой проект»), `double_click_toggles: false`; таблица
свободных: `INTO`. Правила — в `accepts_drop` через `virtual_tree_with` /
`virtual_table_with` (контекст — захваченный drag + проекция). Работает;
ниже — чего не хватило, и минимальные обходы в VectRE.

**Просьбы (по важности).**
☑ 1. *(26.09.2026)* **Сброс в пустое место под строками без вето и без подсветки.** Над
   пустым местом тела `drop_over = true`, курсор `Grabbing` и `dropped` для
   **любого** payload — `accepts_drop` там не спрашивается (строки нет), и
   подсветки нет никакой. У хаба таблица «свободные» — цель целиком (сброс
   под строками законен), а для payload из неё же самой — нет.
   Предложение: `TableConfig::accepts_empty: Option<fn(&RowDragPayload) -> bool>`
   (или метод контекста `TableRowCtx`-уровня, например
   `accepts_drop_empty(ctx, payload)`) + подсветка пустой зоны
   (рамка `drop_target` от последней строки до низа тела) при `true`, курсор
   `NoDrop` и `drop_over = false` при `false`. То же у дерева.
   *Обход VectRE:* `dropped` проверяется правилами ещё раз; курсор
   перебивается на `NoDrop` после виджетов; при сбросе в пустое место
   рисуется рамка всего списка (`dnd::feedback`).
☑ 2. *(26.09.2026)* **`drag_origin` после пересборки арены/строк.** Потребитель, который
   пересобирает `TreeArena` целиком (хаб строит арену из проекции заново),
   получает в новой арене те же `NodeId` у других узлов — и
   `DragOrigin::Single(id)` начинает отбраковывать чужую строку как «свою»
   (у таблицы — `Single(index)` после смены `rows`). Предложение: сбрасывать
   `drag_origin` (и считать своё по payload) при смене id/версии арены
   (`pruned_for` уже знает `(arena, version)`) / `rows_version`, либо
   документировать «не пересобирать во время drag».
   *Обход VectRE:* пока идёт перетаскивание, пересборка строк хаба
   откладывается до кадра после сброса/Esc.
☑ 3. *(26.09.2026)* *(низкий)* **Подпись у указателя.** Хаб рисует сам «N → «проект»» /
   «сюда нельзя» у указателя (слой Tooltip) по `drop_hover`. Если такая
   подпись нужна не только нам — опция `drag_label` (колбэк
   `Fn(&RowDragPayload, Option<target>) -> Option<String>`) в виджете.
☑ 4. *(26.09.2026)* *(к сведению, не просьба)* **Файлы из проводника.** Цель-строку под
   указателем для `hovered_files` выбрать нельзя: winit на Windows во время
   OLE-перетаскивания не шлёт `CursorMoved`. Хаб кладёт файлы в выделенный
   проект (или в свободные) и пишет цель в строке состояния, пока файлы
   над окном. Если когда-нибудь позиция появится — хотелось бы тот же
   `accept_drops` для внешних файлов (payload с путями).

Тесты VectRE: `project_hub::tests::dnd_ui` (7, на `egui-test-rig`).

**Ответ (26.09.2026, коммит `07a7205` в `master` egui-custom-mods, отправлен в origin).**

1. Пустое место под строками (и тело пустой таблицы/дерева):
   `TableRow::accepts_drop_empty(payload) -> bool` /
   `TableRowCtx::accepts_drop_empty(ctx, payload)`, то же у `TreeNode` /
   `TreeNodeCtx` (ассоциированные, `where Self: Sized`). `true` — зона от низа
   последней строки до низа тела в рамке `drop_target` (+ заливка при
   `drop_highlight`), курсор `Grabbing`, `drop_over`, сброс → `dropped` с
   `dropped_on == None`. `false` — рамка `drop_denied`, курсор `NoDrop`, нет
   `drop_over` / `dropped` / `drop_payload`. **По умолчанию `true`** (прежнее
   поведение, чтобы у потребителей «в конец» не пропало молча); видимое
   изменение — разрешённая пустая зона теперь подсвечена.
   *VectRE:* повторную проверку `dropped`, перебивку курсора и рамку списка в
   `dnd::feedback` можно убрать — `accepts_drop_empty(ctx, payload)` (напр.
   `false` для payload из самой таблицы «свободных»).
2. Своё после пересборки. Таблица запоминает при начале drag `rows_version`
   и `key()` перетаскиваемых строк: при той же версии своё — как раньше, после
   смены — только по ключам (без `key()` своих нет, решает `accepts_drop`).
   Дерево: новый `TreeNode::key()` / `TreeNodeCtx::key(ctx)` (по умолчанию
   `None`); запоминается `instance_id()` арены — правки той же арены (вкл.
   `clear()`) происхождение не ломают (генерационные `NodeId`), новая арена —
   свои узлы и их поддеревья (запрет циклов) по ключам. Payload не
   переписывается: индексы/`NodeId` в нём — на момент начала drag.
   *VectRE:* откладывать пересборку хаба на время drag не нужно — отдавать
   `key()` у строк и узлов, id из payload сопоставлять со своей моделью.
3. `TableRow::drag_label(payload, hover: DropHover<'_, Self, usize>) ->
   Option<String>` (`TableRowCtx::drag_label(ctx, payload, hover)`), у дерева
   — с `DropHover<'_, Self, NodeId>`. `DropHover { row: Option<(&R, I)>,
   position: Option<DropPosition>, allowed: bool }` (`row: None` — пустое
   место), `egui_vtable::DropHover`, реэкспорт в `egui_vtree`. По умолчанию
   `None`. Рисует виджет-цель на слое Tooltip справа-снизу от указателя, в
   пределах окна, пока кнопка зажата; цвета — `TableTheme` (`bg`, `fg`,
   `font_ui`, рамка `drop_target`/`drop_denied`), контраст проверен во всех
   паках (`table_bridge_drag_label_is_readable`). *VectRE:* самописную подпись
   можно заменить.
4. Принято к сведению: в README обоих крейтов — известное ограничение
   (winit/Windows без `CursorMoved` при OLE-drag).

## 2026-09-27 · egui-prof → VectRE: живой вид «ничего не ускользает» — смены умолчаний

Этап 1 переделки UI профайлера (живой вид Following / Held / Detached,
полоса кадров по номерам кадров, устойчивые шкалы Y). API не ломается;
видимое поведение меняют пять умолчаний — каждое возвращается одним полем
`ProfConfig`:

| Новое умолчание | Как вернуть прежнее |
|---|---|
| курсор над таймлайном / полосой кадров удерживает живое окно (`LiveView::Held`) | `live_hold_on_hover: false` |
| клик по зоне отцепляет вид от хвоста (`LiveView::Detached`), выбранная зона не уезжает | `detach_on_select: false` |
| шкала полосы кадров — 2 × бюджет, выше — обрезано с засечкой | `frame_bar_scale: FrameBarScale::Auto` |
| шкала графиков / счётчиков — по окну (устойчивая) | `plot_scale: PlotScale::History` |
| файл (`live: false`) открывается всей историей, без следования | `fit_on_open: false` |

Ещё видно глазом (без переключателя): столбики полосы кадров стоят от
левого края по номерам кадров (прежняя правая привязка и была дефектом —
всё сдвигалось каждым кадром); кнопка «За хвостом» стала «● Живой»
(заморозить вид / к живому), «Пауза» — «Остановить запись» /
«Продолжить запись» (`ProfStrings::pause` / `resume`, смысл тот же —
пауза коллектора); в отцеплённом виде на таймлайне плашка «К живому +Δ»,
клавиша End — к живому. Новое в API: `LiveView`, `ProfState::live_view`,
`go_live`, `window_evicted`, `ProfEvents::live_view_changed`,
`DebugStats::{mem_scale, frame_bar_scale_ns}`, цвета темы `live_badge`,
`live_badge_ink`, `axis_text`, `axis_grid`, `frame_clipped` (мост
`prof_theme` их задаёт). `ProfState::set_following(true)` теперь то же,
что `go_live()`.

*VectRE:* если где-то в коде хаба полагались на `is_following()` после
клика по зоне (раньше оставался `true`) — теперь `false`. Колесо мыши по
умолчанию пока листает дорожки (смена на «колесо = масштаб» — этап 2,
отдельной записью).


**Этап 2 (камера), 2026-09-27 — колесо = масштаб.** Обычное колесо над
таймлайном теперь масштабирует время к курсору (`WheelMode::Zoom` — новое
умолчание, SPEC §8.3, как в Tracy); дорожки листаются Alt+колесом,
колесом над полосой прокрутки и перетаскиванием; Ctrl+колесо / щипок —
масштаб, Shift+колесо — сдвиг, как и раньше. Одна строка миграции, если
нужна прежняя схема: `wheel_mode: WheelMode::ScrollLanes`. Заодно (тоже
по полю): масштаб и переходы анимированы (`animate: false`), бросок
перетаскиванием продолжает движение (`fling: false`), перетаскивание по
полосе кадров — сдвиг, Shift+перетаскивание — диапазон кадров
(`frame_bar_drag: FrameBarDrag::Select`). `ProfEvents::window_changed`
сообщает окно, к которому идёт камера (`ProfState::window_target`);
`window()` во время анимации — промежуточное.

**Этап 3 (выделение и навигация), 2026-09-27.** Четыре смены умолчаний,
каждая — одним полем `ProfConfig`: Shift+перетаскивание и перетаскивание
по линейке выделяют диапазон времени (было — сдвиг; `range_select:
false`); средняя кнопка и Ctrl+перетаскивание — масштаб рамкой (было —
сдвиг; `zoom_box: false`); подписи линейки — время от начала записи
(были смещения от метки; `ruler_mode: RulerMode::Offsets`); шаги колеса /
сдвига / клавиш пишутся в историю окон слиянием серии в одну запись
(`coalesce_history_ms: 0.0` — как раньше, только переходы). Новое без
переключателей: двойной клик по пустому месту — отдалить ×4, `[` / `]`,
Home, Z, M (флажки), F3, «?» (справка), общий курсор времени, ◀ ▶ на
панели. Новое в API: `ProfState::selection` / `set_selection` /
`fit_selection`, `flags` / `add_flag` / `set_flags` (флажки живут в
состоянии панели — сохранять их VectRE, если нужно, по
`ProfEvents::flags_changed`), `hover_time`, `set_ruler_mode`,
`set_stats_scope` / `set_flame_scope` / `set_tree_scope` (`ViewScope`),
`search_step` / `search_counter`, `can_navigate`; события
`selection_changed`, `flags_changed`; цвета темы `selection_fill`,
`selection_edge`, `flag`, `cursor_line` (мост `prof_theme` задаёт).

**Этап 4 (полировка), 2026-09-27.** Пять смен умолчаний, каждая — одним
полем: длительность в подписи зоны, когда помещается («имя  1.23 ms»;
`zone_duration_labels: false`); высота дорожек анимируется при
сворачивании / новой глубине (`lane_anim_ms: 0.0`); колесо над
заголовком дорожки листает дорожки при любой схеме колеса
(`header_wheel_scrolls: false`); ушки ручек окна у верха полосы кадров
тянут начало / конец окна (`frame_bar_handles: false`); зоны шире 32 px
скруглены — `ProfTheme::bar_rounding` теперь используется
(`bar_rounding: 0` — прежний вид; мост `prof_theme` поле не трогает).
Без переключателя (исправления): графики и счётчики рисуются по огибающей
ядра (`Series::envelope_into` — пик в одну точку не пропадает, линия не
мерцает), дорожки памяти — по той же сетке корзин, оси гистограмм
«Памяти» и «Найти зону» устойчивые, Z / M — только без модификаторов в
самом нажатии. По выбору (выключено): перенос дорожек перетаскиванием
заголовка (`lane_drag`), сглаженное следование (`follow_smooth_ms`),
плотность `Density::Compact` / `Comfortable`. Новое в API:
`Density`, `ProfState::set_density`, `move_lane` / `move_lane_to` /
`set_all_lanes_collapsed`, `plot_scale_of` / `set_plot_scale`,
`find_scope` / `set_find_scope`, `set_find_hist_linear`;
`DebugStats::{plot_buckets, duration_labels, lanes_animating}`; в
prof-core — `SeriesBucket`, `envelope_bucket_ns`,
`Series::value_range_in`, `MemSeries::envelope_aligned_into`;
`Series::value_range` теперь честный после удержания.

## 2026-09-27 · prof-core / prof-stack — замеры VectRE RV-F4 (цена профайлера в CPU, учёт памяти кликов)

VectRE взял ответы 26.09: профайлер по-прежнему ставится на первом F11, но
причина уже не калибровка (п. 1 — создание ~десятки мкс, спасибо); закрытое
окно — `ProfPanel::set_visible(false)` (п. 4); строки — `ProfStrings::ru()/en()`
по языку программы (п. 5); стеки памяти — `with_symbols(ProfSymbols::local())`;
сохранение/экспорт/база — `save_to` / `export_chrome_trace` / `load_baseline`
вместо своего потока (п. 7); свой `ring_bytes(4 МиБ)` убран (п. 3). Новые
замеры (`VectRE/docs/profiling.md`, «CPU cost on the UI path» и «Click
growth under memory accounting»):

- 1. **История панели не успевает за полным учётом памяти (высокий).**
  Настоящий `App` VectRE без окна: автоанализ kernel32 + 100 кликов
  декомпиляции, `VECTRE_PROF=1 VECTRE_PROF_ALLOC=1` (каждое выделение,
  стеки 16), 5 прогонов: ~30 млн событий памяти, ~1,9 ГБ потока. Поток
  `prof-ingest` — 58–65 с CPU за прогон (`CollectorStats::ingest_ns` ≈ всё
  это время; ~2 мкс на событие, ~33 МБ/с) и всё равно выбрасывает старейший
  бэклог: `backlog_dropped_blocks` 45–52 тыс. за прогон, вместе с ними —
  зоны: из 16 063 зон прогона в истории остаётся 259–3 186; производители
  теряют ещё 47–394 тыс. событий (кольца полны). Процесс тратит 126 с CPU
  против 20 с без записи (потоки пула — 59 с против 20). Для сравнения: тот
  же поток, записанный в файл (`record_to_file`, отдельный тест, 28,7 млн
  выделений, стеки 14), — 0 потерь, 443 МБ lz4, чтение `load_capture`
  15,6 с. Просьбы: (а) ускорить приём событий памяти в `Capture` (профиль
  `pump`/`ingest`: похоже на работу на событие в живом множестве/рядах);
  (б) при переполнении бэклога не выбрасывать зоны вместе с памятью
  (например, отдельная политика для блоков памяти или проредить их), либо
  хотя бы явно показывать `backlog_dropped_blocks` в панели рядом с
  «⚠ Запись неполная» (сейчас предупреждение считает потери, задевшие учёт
  памяти, а пропавшие зоны молча исчезают с таймлайна); (в) в README
  `prof-alloc` цены «~25 нс / ~140 нс на выделение» — это хук; сквозная
  цена с живой историей другая, стоит сказать об этом. Семплинг
  (`sample_bytes = 64 КиБ`) на той же нагрузке: +16 % CPU пула, 0 потерь,
  живые байты сходятся с точным учётом (77,2 против 75,3 МиБ).
- 2. **Арена стеков `prof-stack` фиксирована — 2^21 адресов (средний).**
  200 кликов декомпиляции по combase (один поток, каждое выделение):
  глубина 32 — 74 тыс. стеков, арена полна, 7,94 млн выделений без стека
  (`AllocStats::stacks_dropped`); 20 — 106 тыс. стеков, 2,73 млн без
  стека; 14 — 123 тыс. стеков, 1,72 млн адресов, без потерь. В длинной
  сессии UI (глубина 16) арена тоже кончится. Просьбы: растущая (или
  задаваемая при установке) арена; `stacks_dropped` — в предупреждение вида
  «Память» (сейчас его видно только в `prof_alloc::stats()`).
- 3. (к сведению) **Один прогон записи в файл потерял почти всё.** Первый
  запуск того же теста (10 кликов, `background_collector()`,
  `record_to_file`): `dropped_events` 5 244 713, в файле 4 зоны и 1 из 4
  отметок кадров — похоже, коллектор не сливал кольцо потока вовсе. В
  следующих восьми запусках (10 и 200 кликов) — 0 потерь, 1,9–11,8 тыс.
  пробуждений коллектора. Не воспроизвёл; если есть гонка засыпания
  коллектора до первой записи потока — это она. VectRE печатает потери в
  отчёте замера и помечает запись неполной.

  *Дополнение к п. 1 (тот же день).* Цифры п. 1 сняты на нагрузке, где одна
  функция kernel32 печатала 3,3 ГБ C (ошибка VectRE, исправлена `0d89d21`).
  После исправления та же сессия — ~3,2 млн выделений, 200–270 МБ потока:
  `prof-ingest` 5–9 с CPU, производители без потерь, бэклог в 3 прогонах из
  5 без потерь — **и всё равно в истории в момент чтения (`flush()` +
  `read()`) 1,4–3,1 тыс. из 16 063 зон прогона**, тогда как без учёта памяти
  (и с семплингом 64 КиБ) — все 16 063. То есть зоны отстают или теряются
  молча (ни `dropped_events`, ни `backlog_dropped_blocks`). Просьба
  разобраться: `flush()` не дожидается приёма хвоста при учёте памяти, или
  зоны пропадают при приёме.

**Ответ (12.10.2026; useful-lib `8ef8f58`, egui-custom-mods `21db04a`).**

- **Дополнение к п. 1 (зоны пропадали без потерь) — найдено и исправлено.**
  `Retention::max_zones` считал каждое событие памяти за 3 зоны: ~6,5 млн
  событий × 3 упирались в 20 млн, и отсечение по времени уносило зоны вместе
  с памятью. Теперь у памяти свой предел — `Capture::mem_max_events`
  (умолч. 6 млн, `None` — без предела; `live.write().set_mem_max_events(..)`),
  отсекается только память, зоны память не считают. Тест
  `prof-core/tests/mem_zone_history.rs` (на старом коде 1939 из 4096 зон).
  `max_age_ns` по-прежнему общий — держите запас (как ваши 600 с).
- **1б.** При переполнении бэклога сначала вырезаются записи памяти (зоны,
  кадры, блокировки — байт в байт), потеря отмечается записью-расширением
  `MemLoss` (0x84) → `MemIntegrity::thinned_events`; блокировки и общая
  целостность записи не страдают. `CollectorStats::backlog_thinned_events`
  рядом с `backlog_dropped_blocks`. Панель: «приём не успевал — записи памяти
  прорежены» (с подсказкой, что кольцо больше не поможет) и одно число
  потерянных блоков истории.
- **1а.** Профиль приёма (release): ~0,41–0,43 мкс/событие на этой машине
  (хеш-таблицы, промах кэша на поиск). Две микрооптимизации не дали
  измеримого выигрыша и откачены; дальнейшие шаги — SPEC §14 «RV-F4».
  Практический ответ сегодня — семплинг байтов или запись в файл.
- **1в.** README `prof-alloc`: цена хука отдельно от сквозной цены с живой
  историей и способы её снизить.
- **2.** Арена `prof-stack` растёт сегментами по 8 МиБ до `max_frames`
  (умолч. 2^26), стеков по умолчанию 2^18; задать до первого использования —
  `prof_stack::configure(StackTableConfig { max_stacks, max_frames })` /
  `prof_alloc::configure_stacks`. `AllocStats` — `max_stacks`,
  `max_stack_frames` рядом со `stacks_dropped`; вид «Память» предупреждает
  «таблица стеков полна» (только для истории своего процесса,
  `SourceCapabilities::in_process`).
- **3.** Гонку не воспроизвели: стресс-тесты `record_stress.rs` /
  `record_growth.rs`, 190 release-прогонов, 0 потерь; протокол засыпания
  коллектора проверен. Вероятнее — задержка файлового приёмника (диск /
  антивирус) или калибровка часов на первом сливе. Если повторится —
  что прислать, описано в SPEC §14 «RV-F4».

## 2026-09-28 · egui-vtree / egui-vtable · DnD: хаб VectRE на `key` + `drag_label` (RV-H H5)

Хаб проекта VectRE перешёл на родную поддержку 07a7205: `TreeNodeCtx::key` у
узлов дерева (обход «не пересобирать арену, пока идёт drag» снят — арена
пересобирается и посреди перетаскивания, свои узлы виджет узнаёт по ключам),
подпись у указателя — `TreeNodeCtx::drag_label` / `TableRowCtx::drag_label`
(своя подпись с `FontId(12)` и цветами токенов убрана). Осталось два места:

- ☑ 1. **`dnd::paint_drag_label` — `#[doc(hidden)]`.** Когда указатель вне
  обоих виджетов, хаб рисует короткое «N — сюда нельзя» сам — тем же видом,
  что подпись виджета, и зовёт для этого `egui_vtable::dnd::paint_drag_label`
  (со шрифтом/цветами `TableTheme`). Скрытое API может уйти без предупреждения.
  Просьба: сделать его публичным (или дать `TableTheme::paint_drag_label(ctx,
  id, pointer, text, allowed)`), чтобы подсказка хоста вне виджетов выглядела
  как подпись виджета без копии кода.
- ☑ 2. **Над полосой заголовка колонок подписи нет и цель не решается.**
  `probe_drop` работает только в теле; над шапкой виджет не рисует ни
  подписи, ни `NoDrop`, а хост не знает, где кончается шапка (в событиях нет
  ни прямоугольника тела, ни флага «payload над телом, сброс запрещён»).
  Хаб рисует подсказку только вне прямоугольника виджета целиком, так что над
  шапкой (≈ одна строка) указатель остаётся без подписи. Просьба: либо
  считать шапку частью зоны сброса «нельзя» (подпись `drag_label` с
  `row: None, allowed: false` и `NoDrop`), либо отдать в
  `TreeEvents`/`TableEvents` `drop_hovering: bool` (payload над телом, сброс
  разрешён или нет) / `body_rect`.
  *Ответ:* пп. 1–2 — см. ответ к UI-4 (`deca040`).

## 2026-09-29 · egui-listing · выделение по адресам (стадия MG VectRE)

VectRE делает MCP внутри GUI (`VectRE/docs/superpowers/specs/2026-09-29-mg-mcp-in-gui-design.md`,
§7–8): агент читает, что пользователь выделил в листинге, и может сам
выделить место. Сейчас у `ListingState` есть `cursor_address()` и
`goto_address()`, а выделение — `selection: MultiSelection` по **индексам
строк**. Адреса есть только у строк собранных чанков; выделение, уходящее
в несобранный чанк, хост в адреса не переводит, а выделить диапазон
адресов, чьи строки ещё не собраны, не может вовсе.

- ☑ 1. **Чтение:** `ListingState::selected_address_ranges() -> Vec<Range<u64>>`
  (или итератор): отрезки выделения в адресах, с концом по последней
  выделенной строке; для строк без адреса (заголовки, пустые) — по
  ближайшим адресным. Достаточно для собранных строк, если для
  несобранных виджет сообщает «границы неизвестны» (например, `Err` /
  флаг), — хост тогда отдаёт агенту курсор.
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 2. **Запись:** `ListingState::select_addresses(ranges, scroll: bool)` —
  выделить строки, покрывающие адреса; строки несобранных чанков
  выделяются, когда чанк придёт (как `goto_address` ждёт строки).
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 3. Событие «выделение изменилось» (`ListingEvents::selection_changed`),
  чтобы хост публиковал контекст по изменению, а не сравнивал каждый кадр.
  *Уже было (с 19.09, `a220711`):* `ListingEvents::selection_changed: bool`
  выставляется при любом изменении выделения строк.

До ответа VectRE отдаёт агенту курсор и свою подсветку адресов
(`highlighted_listing_addrs`), а инструмент выделения (`gui_select`) не
вводит.

**Ответ egui-listing (12.10.2026, коммит `ccb1671` в `master` egui-custom-mods)
— MG №1–2, STR-UI №1, H7 №1–3, UI-2 №3, UI-3 №5, UI-5 №1. Ломающее — только
для литералов `Token` / `KeyMap` / `ListingConfig` без `..` и `match` по
`LineKind` без `_` (см. `egui-listing/docs/MIGRATION.md`).**

- MG №1: `ListingState::selected_address_ranges(&self, source) ->
  Result<Vec<Range<u64>>, SelectionUnresolved>` — по отрезку на сплошной
  кусок выделения (слитые, без дублей), строки без адреса берут ближайшие
  адресные внутри куска. Чтобы появился `Err` (строки несобранного чанка),
  реализуйте `ListingSource::lines_built(range) -> bool` (умолч. `true`).
  Конец — `ListingSource::line_size(index)` (умолч. `None` → байты строки,
  не дальше адреса следующей строки). Порядок адресов внутри куска считается
  возрастающим (для C через `LineKind::Text` — приблизительно).
- MG №2: `select_addresses(ranges, scroll)`, `has_pending_address_selection`,
  `cancel_select_addresses`. Несобранные строки довыделяются при смене
  `version()` источника (в покое не опрашивается); переживает собственные
  сдвиги строк виджета; правка выделения пользователем отменяет ожидание.
  `selection_changed` уже был.
- STR-UI №1: `ListingState::open_xrefs(addr)` — как клавиша `X` (заголовок и
  секция «из строки» по токенам), исполняется в ближайшем `listing()` после
  `goto_address` того же кадра. `XrefPopup` руками больше не нужен.
- H7 №1: `ListingState::reveal_line(line)` — прокрутка только если строка вне
  окна, курсор и события не трогает.
- H7 №2: `ListingConfig::copy_formats: &'static [CopyFormat]`; при
  `bytes_max == 0` байтовые форматы скрываются сами.
- H7 №3: `LineKind::Text` — токены подряд без колонки мнемоники, без тегов и
  подсказок `knowledge`.
- UI-2 №3: `Token::font_family: Option<FontFamily>` / `with_font_family` /
  `LineBuilder::font_family_last`. Неизвестная гарнитура — основная (без
  паники). Более широкая гарнитура сдвигает хвост своей строки.
- UI-3 №5: `KeyMap::find_prev` (Shift+F3) → `find_prev_requested`; Shift+F3
  больше не даёт `find_next_requested`.
- UI-5 №1: `listing_with_menu(ui, id, source, cfg, theme, keymap, state,
  &mut |ui, info: &ContextInfo| -> Option<u64>)` — пункты хоста после
  встроенных (разделитель — только если пункты есть), выбор →
  `ListingEvents::context_action: Option<(u64, ContextInfo)>`.

## 2026-09-29 · egui-listing / egui-vtable · окно «Строки» VectRE (STR-UI)

VectRE вынес строки образца в окно `egui-window` со встроенной
`egui-vtable` (`VectRE/crates/vect-ui/src/strings_window.rs`). Всё
собрано на существующем API; два места — обходом:

- ☑ 1. **egui-listing: открыть панель xref извне.** Из окна строк
  («Показать ссылки») нужно открыть ту же панель `X`, что по клавише, на
  адресе, куда листинг только что перешёл. `input::open_xrefs` —
  `pub(crate)`; VectRE кладёт `ListingState::xref_popup = Some(XrefPopup
  { addr, title, to, from })` напрямую и потом дописывает `to` ответом
  воркера. Просьба: `ListingState::open_xrefs(addr, source: &dyn
  ListingSource)` (или `request_xrefs(addr)`, исполняемый в начале
  следующего `listing()`, как `goto_address`), чтобы хост не собирал
  `XrefPopup` сам и секция «из строки» бралась по токенам, как у `X`.
  *Частично (12.10):* с 07.10 (`2e9f695`) есть
  `ListingState::begin_xrefs_request(addr, title, source_version)` +
  `apply_xrefs_reply` / `set_xrefs_ready` — `XrefPopup` руками собирать не
  нужно; но заголовок даёт хост, секция «из строки» по токенам не
  заполняется. Открыто в этой части.
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 2. **egui-vtable: копирование своим форматом.** Ctrl+C окна строк —
  «адрес<TAB>текст» (без секции, вида, длины), а `copy_to_clipboard`
  копирует все видимые колонки. VectRE выключает его и ловит Ctrl+C сам
  (фокус — `memory.has_focus(id)` таблицы, `Event::Copy` или `Ctrl+C`).
  Просьба: `TableConfig::copy_columns: Option<&'static [usize]>` (какие
  колонки идут в TSV) или событие `TableEvents::copy_requested`, чтобы
  хост отдал свой текст, а выбор клавиш и фокуса остался у виджета.
  *Ответ:* `CopyColumns::Set` — см. ответ к UI-4 (`deca040`).

## 2026-10-02 · egui-listing / egui-hex · панель C и hex-панель VectRE (RV-H H7)

VectRE перевёл панель C на `egui-listing` (`VectRE/crates/vect-ui/src/c_view.rs`:
текст C — источник строк, токены C — классы листинга, имена — `symbol_ref`)
и hex-панель на `egui-hex` (`VectRE/crates/vect-ui/src/hex_pane.rs`: весь образ,
источник `HexSource` над `vect_image::Image` с дырками). Собрано на
существующем API; места, где пришлось обходить:

- ☑ 1. **egui-listing: подвести строку без курсора.** Синхронизация «курсор
  листинга → строка C» хочет показать строку, если она не видна, не трогая
  курсор и не поднимая `navigated`/`cursor_moved`. Есть только
  `scroll_to_line` (ставит курсор, центрирует даже видимую строку).
  VectRE зовёт его и гасит петлю своим флагом (`CPane::skip`). Просьба:
  `ListingState::reveal_line(line)` (прокрутка, только если строка вне окна,
  курсор не меняется, событий нет).
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 2. **egui-listing: меню «Копировать как» для не-ассемблерного источника.**
  У панели C нет адресов в колонке и байт (`bytes_max = 0`, `hide_addr`), а
  меню предлагает «Байты», «Байты как C-массив», «IDA-строку», «Ассемблер без
  комментариев» — они дают пустые строки. Просьба:
  `ListingConfig::copy_formats: &'static [CopyFormat]` (какие пункты
  показывать; `Ctrl+C` — `default_copy`) или скрывать байтовые форматы при
  `bytes_max == 0`.
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 3. **egui-listing: вид строки «текст».** Строки C идут как
  `LineKind::Instruction` без мнемоники (токены — операнды). Работает, но
  семантика чужая (стрелки, `knowledge`, теги считают её инструкцией).
  Просьба: `LineKind::Text` — код-часть из токенов без колонки мнемоники и
  без ассемблерных хуков.
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 4. **egui-hex: `SmolStr` в публичном API без реэкспорта.**
  `HexView::resolve_pointer -> Option<SmolStr>`: потребителю нужна прямая
  зависимость `smol_str` той же мажорной версии (VectRE добавил
  `smol_str = "0.3"`). Просьба: `pub use smol_str::SmolStr;` в корне крейта
  (как типы `egui-mods-core`).
  *Ответ (12.10, `826839a`):* `pub use smol_str::SmolStr;` в корне egui-hex — прямую зависимость `smol_str` можно убрать.
- ☑ 5. **egui-hex: чем вызван `cursor_moved`.** Листинг должен идти за
  кликом по байту, но не за каждым шагом стрелками. В событиях нет признака
  клика: VectRE смотрит `cursor_moved` + `ui.input(|i| i.pointer.any_click())`
  того же кадра. Просьба: `HexEvents::clicked: Option<(u64, Column)>`.
  *Ответ (12.10, `826839a`):* `HexEvents::clicked: Option<(u64, Column)>` — только основной клик мышью по байту (смещение байта, колонка), не клавиатура.
- ☑ 6. **egui-hex: разреженный источник.** Дамп процесса — источник от
  младшего захваченного адреса до конца старшего (десятки ТиБ), байты — в
  20 000 регионов. Полоса прокрутки почти целиком — `??`; навигация
  держится на goto и синхронизации с листингом. Просьба: режим «сжать
  дырки» (`HexConfig::collapse_holes`): строки только по читаемым
  отрезкам (`next_readable` / список регионов источника), разделитель с
  размером пропуска между ними, адреса настоящие.
  *Ответ (12.10, `826839a`):* `HexConfig::collapse_holes: bool` (умолч. выкл.) — строки только для читаемых отрезков, между ними строка-разделитель с размером пропуска, адреса настоящие; переход в дыру — на ближайший читаемый байт, стрелки/PgUp/PgDn/выделение/поиск/закладки переходят пропуски. **Нужно в источнике VectRE:** `HexSource::readable_end(offset) -> Option<u64>` (конец читаемого региона; без него режим ничего не сворачивает) и `HexSource::holes_version()` — увеличивать при смене карты регионов (а не данных). Обход регионов идёт по кадрам с бюджетом (4096 вызовов / 3 мс), без подвисаний; `HexEvents::collapse_incomplete` — если источник отвечает бессмысленно. `HexState::visible_pieces()` — видимые отрезки без дыр (`viewport_offsets()` дыры включает). Копирование через дыру: hex-форматы — `??`, остальные — отказ `CopyRejection::Holes`.

## 2026-10-02 · egui-modal · модалки с решением в VectRE (UIFIX-1)

Владелец VectRE: случайный клик мимо карточки «Образ открыт» закрыл её как
«Позже», и запустить анализ образа стало нечем. Все модалки VectRE с
решением (подтверждения, «Образ открыт», хаб проектов и его вопрос) теперь
`.close_on_backdrop(false).close_button(true)` — API хватило. Две просьбы:

- ☑ 1. **Умолчание `close_on_backdrop`.** Сейчас `true`: любая модалка с
  решением, где автор забыл выключить, теряет решение от промаха мышью (так
  и случилось). Просьба: умолчание `false` или хотя бы абзац в доке крейта /
  `Modal::close_on_backdrop` — «для диалогов с решением выключайте; клик мимо
  читается как Отмена».
  *Ответ (12.10, `e855fff`):* умолчание оставлено `true` (совместимость), но добавлены пресет `Modal::decision(id_salt)` / `.decision_preset()` (= `close_on_backdrop(false).close_button(true)`) и абзац в доке `close_on_backdrop`, крейта и README: «для диалогов с решением выключайте; клик мимо читается как Отмена».
- ☑ 2. **Найти крестик в тесте приложения.** Тест VectRE кликает по крестику
  модалки и находит его по цвету `ModalTheme::close` среди `LineSegment`
  кадра (с поправкой на +20 % под указателем) — id крестика и карточки у
  крейта закрытые (`close_id`, `card_id`). Просьба: `Modal::close_button_rect(ctx,
  id_salt) -> Option<Rect>` (или публичный `Modal::close_button_id(id_salt)`
  для `ctx.read_response`), как у тестов самого крейта.
  *Ответ (12.10, `e855fff`):* `Modal::close_button_id(id_salt) -> Id` (для `ctx.read_response`), `Modal::close_button_rect(ctx, id_salt) -> Option<Rect>` и `Modal::card_rect(ctx, id_salt)` (`None`, если карточка не рисовалась в прошлом кадре). Поиск по цвету `LineSegment` можно убрать.

## 2026-10-10 · egui-prof · окно профайлера VectRE на организации демо (PROF-1)

VectRE перешёл с `ProfPanel::show` на `ProfPanel::show_guided` (как
`prof-demo`): `LiveCollector`, `ProfSymbols::local()`, `CallstackConfig {
messages: Some(Warn), lock_waits: true }`, свой `SourceInfo` («VectRE
<версия> · pid · dx12 · <GPU>», `SourceKind::Live`), события журнала —
`prof_core::tracing::ProfLayer` (только события), показатели процесса —
графики (`memory.private` / `memory.ceiling` / `memory.pressure` /
`process.cpu` с потока сторожа памяти, `worker.queue`, `mcp.wall`). Свой HUD
(FPS, гистограмма кадров, CPU %, RSS) удалён — его заменили полоса кадров и
дорожки графиков. API хватило; просьбы — чтобы приложению не держать свою
строку над панелью:

- ☑ 1. **Место для управления, которым владеет приложение.** Учёт памяти
  (`prof_alloc::set_enabled`) и глубина стеков выделений
  (`ProfAlloc::set_callstack_depth`) — у приложения (его
  `#[global_allocator]`), поэтому VectRE рисует флажки отдельной строкой над
  `show_guided`, вне карточки источника. Просьба: слот в карточке источника
  — `ProfPanel::show_guided_with(ui, |ui| { … })` (или
  `ProfWorkspace::source_extra`), рисуемый в той же строке, что «приём
  идёт / Пауза».
- ☑ 2. **Вопрос «Память» без учёта.** Когда запись без событий памяти,
  исследование объясняет ограничение, но включить учёт нечем. Просьба:
  `SourceCapabilities::memory_accounting: bool` и событие
  `ProfEvents::memory_accounting_requested: Option<bool>` (как
  `save_requested`) — кнопка «Включить учёт памяти» в шаге «Факты» вопроса
  «Память»; выполняет приложение.
- ☑ 3. **Итог фоновых операций в карточке источника.** `ProfEvents::io`
  отдаётся приложению, и и демо, и VectRE рисуют свою строку статуса
  («Сохранено <путь>», ошибка). Просьба: панель сама показывает итог
  последнего `save_to` / `export_chrome_trace` / `load_baseline` в карточке
  источника (успех — приглушённо, ошибка — акцентом, с путём); приложению
  остаются только диалоги выбора пути.
- ☑ 4. **Подпись живого источника без повторного `set_source`.**
  `with_live` ставит безымянный `SourceInfo` — VectRE заменяет его сразу после
  (`panel.workspace.set_source(…)`), иначе в карточке пустая подпись. Просьба:
  `ProfPanel::with_source_label(label)` (тот же id сессии) или подпись в
  `with_live`.
- ☑ 5. **«Открыть в IDE» без IDE.** У VectRE нет редактора и настроенной
  команды IDE: `source_jump` / `go_to_source` копируются в буфер обмена
  строкой `файл:строка[:столбец]`. Если в панели появится встроенная
  настройка команды IDE (как у `prof-viewer`, `code -g {file}:{line}:{column}`)
  — VectRE возьмёт её вместо буфера.

**Ответ (12.10.2026, коммит `dd9afa4` в `master` egui-custom-mods).**

1. `ProfPanel::show_guided_with(ui, |ui| { … })` — слот в строке «приём идёт
   / Пауза» карточки источника (и `show_guided_capture_with`,
   `prof_workspace_with`). Флажки учёта памяти и глубины стеков — туда.
2. `SourceCapabilities::memory_accounting: bool` (структура теперь
   `#[non_exhaustive]` — берите из `SourceInfo::new` / `Default` и
   присваивайте поле) и `ProfEvents::memory_accounting_requested: bool` (как
   `baseline_requested`, не `Option`). Кнопка «Включить учёт памяти» — в шаге
   «Факты» вопроса «Память», когда событий памяти нет.
3. Итог `save_to` / `export_chrome_trace` / `load_baseline` панель
   показывает сама (`SourceNotice` в карточке: успех приглушённо, ошибка
   акцентом, с путём, «Скрыть»; без таймеров). `ProfEvents::io` по-прежнему
   приходит — свою строку статуса можно убрать.
4. `ProfPanel::with_source_label(label)` — тот же id сессии; подпись
   переживает `with_live` / `with_collector` в любом порядке.
5. `ProfPanel::with_ide_command(Some("code -g {file}:{line}:{column}"))` —
   панель запускает IDE сама (argv без оболочки, проверка пути и запуск в
   фоновом потоке; на Windows `code` находится как `code.cmd`, без окна
   консоли). Ошибка — в карточке. При `None` — прежнее событие
   `source_jump` (буфер обмена VectRE).

## 2026-10-11 · egui-tabs / egui-theme-kit / egui-window · вкладки и окна VectRE (UI-1)

Полоса вкладок образцов VectRE — на `TabControlConfig { …поведение…,
..TabControlConfig::compact() }` (выбор владельца), тема — мост
`egui_theme_kit::widgets::tab_theme`; окна — `egui-window` с `constrain_to`,
`snap`, `close_on_escape`, `labels`, `forget`, `default_pos_centered`.

- ☑ 1. **egui-theme-kit · пара темы к `compact()`.** `widgets::tab_theme`
  строит одну тему для всех пресетов и ставит `seam = hair` (деталь вида
  «IDE + шов»). На цветной заливке `compact()` шов в сравнении пресетов самого
  крейта выключен (`egui-tabs/examples/styles.rs`: compact —
  `seam = TRANSPARENT`), а в мосте — включён. VectRE пока гасит шов сам
  (`vect-ui/src/theme.rs::tab_theme`). Просьба: пара пресету из kit —
  `widgets::tab_theme_for(p, &TabControlConfig)` (шов, `active_bg` /
  `inactive_bg` только для `TabFill::Surface`) или `TabTheme::compact()`
  в egui-tabs, который мост дополняет цветами палитры. Тогда у потребителя
  нет ручных поправок палитры.
- ☑ 2. **egui-tabs · Ctrl+цифра без лишних модификаторов.** `handle_keys`
  берёт `consume_key(Modifiers::COMMAND, NumN)`, а egui сравнивает
  модификаторы `matches_logically` — лишние Alt и Shift не мешают. Полоса с
  `keyboard_shortcuts = true` съедает Ctrl+Alt+цифра и Ctrl+Shift+цифра —
  это слоты закладок egui-listing (`bookmark_slot_set` = Ctrl+Alt) и egui-hex
  (`bookmark_slot_set` = Ctrl+Shift, `bookmark_slot_goto` = Ctrl) по
  умолчанию. VectRE обходит: слоты на Alt / Ctrl+Alt и
  `show_with_shortcut_owner(ui, !alt)`. Просьба: цифры (и Ctrl+W/T) только
  при точных модификаторах (без Alt, а у цифр — и без Shift), или поле
  `digit_shortcuts: bool`; и согласовать умолчания слотов закладок
  egui-listing / egui-hex с Ctrl+1…9 вкладок (сейчас конфликт «из коробки»
  в любом приложении с обоими виджетами).
- ☑ 3. **egui-tabs · `show_with_context_menu` с владельцем клавиш.**
  Встроенное меню зовёт `show(ui)`, у него нет `owns_shortcuts`. Из-за п. 2
  VectRE нужен `show_with_shortcut_owner`, поэтому меню собрано своим
  `egui::Popup` поверх `context_menu_requested()` (тот же код, что в крейте).
  Просьба: `show_with_context_menu_and_owner(ui, owns, add_contents)` или
  параметр владельца у `show_with_context_menu`.
- ☑ 4. **egui-tabs · «закрыть остальные / справа» при `defer_close`** (R10
  разведки A). `close_others` / `close_to_right` удаляют молча, мимо confirm
  потребителя и несохранённых вкладок. VectRE считает список сам по
  `visual_order()` и подтверждает его одним своим диалогом. Просьба: запросы
  без удаления — `others_closable(id) -> Vec<TabId>`,
  `to_right_closable(id) -> Vec<TabId>` (с учётом `is_closable` / pinned).

**Ответ (12.10.2026, коммит `886a438` в `master` egui-custom-mods) — пп. 2–4;
п. 1 — `45fed27`, см. ответ к UI-6.**

2. Ctrl+1…9, Ctrl+W, Ctrl+T у ленты — только при **точных** модификаторах
   (`egui_mods_core::input::consume_key_exact` / `consume_digit_exact`; цифры
   совпадают и по физической клавише — AZERTY / QWERTZ). Ctrl+Alt+цифра,
   Ctrl+Shift+цифра, Ctrl+Shift+W/T остаются в событиях.
   `TabControlConfig::digit_shortcuts: bool` (умолчание `true`). **Умолчания
   слотов согласованы:** egui-listing и egui-hex — переход `Alt+цифра`,
   назначение `Ctrl+Alt+цифра` (у hex было Ctrl / Ctrl+Shift), сравнение
   точное; текст того же нажатия (`Alt+1` → `"1"`) не попадает в правку hex.
   Обход VectRE (`show_with_shortcut_owner(ui, !alt)` и свои слоты) можно
   убрать — достаточно умолчаний.
3. `TabControl::show_with_context_menu_and_owner(ui, owns_shortcuts,
   add_contents)`; `show_with_context_menu` = он же с `true`.
4. `others_closable(id) -> Vec<TabId>` / `to_right_closable(id) -> Vec<TabId>`
   — ровно то, что удалят `close_others` / `close_to_right` (сами методы теперь
   строятся на них).

## 2026-10-11 · egui-docking / egui-theme-kit / egui-listing · сплиттеры основных панелей VectRE (UI-2)

Основные панели VectRE (колонка Сегменты + Функции ↔ Листинг, Сегменты ↕
Функции) остались на `egui::Panel::resizable`: у egui-docking 0.2.0 каждая
группа рисует ленту вкладок, минимум один на все группы (`min_group_size`),
доля вместо пикселей — а колонке нужен якорь в px и свой минимум. Готового
отдельного сплиттера не экспортирует ни один крейт (`area.rs` держит его
внутри дока). Поэтому VectRE задаёт панели egui только стиль на её вызов:
линия покоя 1 px `hair`, наведение 2 px смесь `hair`/`accent` 50 %,
перетаскивание 2 px `accent` (правило `widgets::dock_theme`), захват ±
половина зазора; размеры — в своих настройках. Клавиатурного ресайза у
`egui::Panel` нет.

- ☑ 1. **egui-docking · отдельный виджет-сплиттер (высокий).** Публичный
  `splitter` вне дерева дока — для приложений с фиксированной раскладкой
  на `egui::Panel` или своём макете: вход — `Id`, ось, текущий размер в
  **px** (или доля — на выбор), `min` / `max` **на экземпляр**, rect
  полосы между соседями; выход — новый размер, `hovered` / `dragged` /
  `drag_stopped`. Внутри — то, что уже есть у дока: три цвета
  `DockTheme::{splitter, splitter_hover, splitter_active}`, зона захвата
  `splitter_hit` отдельно от видимой ширины, курсор, двойной клик —
  размер по умолчанию, `keyboard_splitters` (Tab-остановка, стрелки,
  Shift, Home/End) и AccessKit `Role::Splitter`. Тогда VectRE заменит
  стиль поверх `egui::Panel` на ваш сплиттер и получит клавиатуру.
  Альтернатива для того же итога — R6/R7 разведки A: группа без ленты
  вкладок (свой заголовок или никакого) и минимум/якорь в px на группу.
  *Сделано (10–11.10, `d622afb`):* `egui_docking::splitter(ui, id, axis,
  &mut size_px, rect, &SplitterConfig, &DockTheme) -> SplitterResponse` —
  px, `min` / `max` / `default_size` на экземпляр, `splitter_hit` отдельно,
  двойной клик, клавиатура (opt-in), `Role::Splitter`; пример
  `examples/fixed_splitter.rs`.
- ☑ 2. **egui-theme-kit · цвета сплиттера без фичи `dock`.** Правило
  `hair` → `mix(hair, accent, 0.5)` → `accent` живёт только в
  `widgets::dock_theme` (фича `dock` тянет egui-docking). VectRE
  повторяет его у себя (`vect-ui/src/splitter.rs`). Просьба:
  `widgets::splitter_colors(p) -> [Color32; 3]` (или маленький
  `SplitterTheme`) без фичи, а `dock_theme` берёт его оттуда — один
  источник для дока и потребителей без дока.
  *Сделано (11.10, `d622afb`):* `widgets::splitter_colors(p) -> [Color32; 3]`
  без фичи `dock`; `dock_theme` берёт цвета оттуда.
- ☑ 3. **egui-listing · шрифт на отрезок строки (низкий).** Подпись
  баннера VectRE `︻┻┳══━一 Pl∀tonシ` собирается из двух граней
  моноширинной цепочки: `┻┳══━` — полуширинные линии Noto Sans Mono,
  `︻一シ` — полноширинные Yu Gothic; на 12 px «винтовка» распадается на
  тонкие чёрточки. Все знаки есть (проверено по cmap), поправить вид может
  только своя гарнитура для отрезка. Просьба: необязательный
  `FontFamily` у токена (`Token::font_family: Option<FontFamily>`, по
  умолчанию — `ListingTheme::font_family`), ширина ячейки по-прежнему из
  основной гарнитуры.
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.

## 2026-10-11 · UI-3 (VectRE): отказы компонентов, меню hex и графа

VectRE теперь слушает все события отказа (`copy_rejected` таблиц, деревьев
и графа, `cell_edit_interrupted`, `bulk_completed` листинга,
`goto_out_of_range` / `copy_truncated` / `paste_rejected` hex,
`layout_budget_exceeded` графа) и показывает их тостом с причиной. Меню
правого клика hex и графа рисует хост (по `context`). Что пришлось
повторить у себя:

- ☑ 1. **egui-hex · копирование из меню хоста (средний).** Пункт «Копировать
  как ▸ формат» в меню хоста повторяет `input::copy_selection`
  (`pub(crate)`): выделение или байт под курсором, предел `copy_limit`,
  `copy_truncated`. Просьба: публичный `HexState::copy_as(source, cfg,
  fmt) -> Option<(String, bool /*truncated*/)>` или
  `HexState::request_copy(fmt)`, исполняемый виджетом в следующем кадре с
  обычными событиями `copied` / `copy_truncated`.
  *Ответ (12.10, `826839a`):* `HexState::copy_as(source, cfg, fmt) -> Result<CopyOutcome, CopyRejection>` (текст, обрезан ли, были ли дыры — без записи в буфер) и `HexState::request_copy(fmt)` (виджет копирует в следующем кадре с обычными `copied` / `copy_truncated`) — тот же путь, что Ctrl+C.
- ☑ 2. **egui-hex · тексты по языку (средний).** `CopyFormat::label()` и
  ошибка окна перехода («адрес 0x… вне источника», `popups.rs:230`) —
  только по-русски. Нужен английский (`ColumnLabels::english()` уже есть
  для колонок): `CopyFormat::label_en()` или общий `HexLabels` в конфиге
  для подписей окон и ошибок.
  *Ответ (12.10, `826839a`):* `HexConfig::texts: HexLabels` (`HexLabels::russian()` по умолчанию / `english()`; `#[non_exhaustive]` — правьте поля после конструктора): форматы копирования (`CopyFormat::label_in`), окна, ошибки перехода/поиска/заполнения, инспектор, виды регионов, подсказка закладок по реальному `KeyMap`.
- ☑ 3. **egui-graph · текст копирования наружу (средний).** Пункт «Копировать
  выделенные блоки» в меню хоста повторяет Ctrl+C виджета (`input.rs:481`):
  бюджет `GraphCopyLimits`, порядок раскладки, формат узла. Просьба:
  `pub fn copy_text(graph, state, cfg) -> Result<String, CopyRejection>`
  (тот же код, что у Ctrl+C), либо `GraphState::request_copy()`.
  *Ответ (12.10, `826839a`):* `egui_graph::copy_text(graph, state, cfg) -> Result<String, CopyRejection>` — тот же код, что Ctrl+C (бюджет, порядок раскладки; до первой раскладки — порядок id), и `GraphState::request_copy()`.
- ☑ 4. **egui-graph · состояние упрощённой раскладки (низкий).**
  `layout_budget_exceeded` — событие одного кадра, а сетка остаётся до
  следующей раскладки. VectRE держит флаг сам (по `layout_rebuilt`), чтобы
  показывать полосу «раскладка упрощена». Просьба:
  `GraphState::layout_budget_fallback() -> bool` (из `LayoutResult`).
  *Ответ (12.10, `826839a`):* `GraphState::layout_budget_fallback() -> bool` — держится до следующей раскладки; свой флаг по `layout_rebuilt` можно убрать.
- ☑ 5. **egui-listing · Shift+F3 (низкий).** Есть `find_next_requested`
  (F3), нет обратного. Просьба: `find_prev_requested` и
  `KeyMap::find_prev` (Shift+F3).
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.

## 2026-10-11 · UI-4 (VectRE): копирование таблиц, «Конфликты», «Сессии», «Отладка»

VectRE перевёл «Конфликты», «Сессии» и окно «Отладка» с меток и
`egui::Grid` на `egui-vtable` / `egui-vtree`, а копирование «Строк» и
«Диагностик» — на `CopyLimits` + `clipboard::BoundedTsv`. Что пришлось
сделать у себя:

- ☑ 1. **egui-vtable · копия «сколько влезло» (средний).** Владелец VectRE
  решил: при превышении предела в буфер идёт начало и уведомление
  «скопировано N из M». `BoundedTsv` отдаёт только всё или отказ, поэтому
  VectRE собирает текст дважды (`vect-ui/src/vtable/copy.rs`: первый
  проход считает уместившиеся строки, второй — собирает их). Просьба:
  `BoundedTsv::finish_partial() -> (String, usize /*rows*/, Option<CopyRejection>)`
  (начало до первого превышения, по границе строки) и такой же режим у
  `TableConfig` (`CopyOverflow::Refuse | Truncate`) с событием
  `copy_truncated { copied, total, reason }`.
- ☑ 2. **egui-vtable · набор колонок копии (средний, = RB-2).** «Адрес ⇥
  текст» в «Строках» и «только текст» по Ctrl+C — своё копирование. Просьба:
  `CopyColumns::Set(Vec<usize>)` (колонки в заданном порядке) и копирование
  `cell`, а не показа, — тогда хватило бы крейта.
  *Частично (12.10):* копирование уже идёт через `cell`, а не показ
  (`clipboard.rs`); набора колонок `CopyColumns::Set` нет — открыто.
- ☑ 3. **egui-mods-core · модификаторы команды копирования (низкий).**
  `input::take_copy_request` сводит Ctrl+C и Ctrl+Shift+C в один `true`;
  VectRE читает `modifiers.shift` до вызова. Просьба:
  `take_copy_request_with(&Ui) -> Option<Modifiers>` (или флаг `shift`),
  чтобы различать «копировать» и «копировать иначе» без второго разбора.
- ☑ 4. **egui-vtable · поле фильтра со счётом (низкий).** Ни у таблицы, ни у
  дерева нет поля фильтра; VectRE держит своё (`vtable/filter.rs`:
  `TextEdit`, лупа, «N из M» внутри поля, когда фильтр задан или строки
  скрыты). Просьба: `filter_bar(ui, &mut String, FilterBarOptions { hint,
  shown, total })` в крейте — одно поле для всех потребителей.
- ☑ 5. **egui-vtree · счёт фильтра (низкий).** `TreeState::filtered_len`
  без фильтра — число видимых строк (раскрытых узлов), с фильтром —
  совпавшие с предками. Для «N из M» нужен счёт совпавших узлов независимо
  от раскрытия. Просьба: `TreeState::matched_len(&arena, &cols)` (или
  уточнить в доке, что `filtered_len` — строки вида, а не совпадения).

**Ответ (12.10.2026, коммит `deca040` в `master` egui-custom-mods) — UI-4
№1–5, STR-UI №2, H5 №1–2, UI-6 №5. Миграция — `egui-vtable/docs/MIGRATION.md`
(новое поле `copy_overflow` в `TableConfig`/`TreeConfig`, вариант
`CopyColumns::Set`).**

- №1: `TableConfig::copy_overflow` / `TreeConfig::copy_overflow:
  CopyOverflow::{Refuse (умолч.), Truncate}`. `Truncate` копирует начало по
  границе строки и шлёт `TableEvents::copy_truncated` /
  `TreeEvents::copy_truncated: Option<CopyTruncated { copied, total:
  Option<usize>, reason }>` (`total = None`, если упёрлись в предел просмотра
  строк — без полного пересчёта). Для своего копирования —
  `BoundedTsv::finish_partial() -> (String, usize, Option<CopyRejection>)`.
  Двойную сборку в `vtable/copy.rs` можно убрать.
- №2 (= STR-UI №2): `CopyColumns::Set(&'static [usize])` — колонки в заданном
  порядке (скрытые тоже), текст `cell`; индексы вне `cols` — пустая ячейка.
  «Адрес ⇥ текст» = `Set(&[ADDR, TEXT])`, свой Ctrl+C не нужен.
- №3: `egui_mods_core::input::take_copy_request_with(ui) -> Option<Modifiers>`.
  egui-winit присылает Ctrl+Shift+C как голый `Event::Copy`, поэтому
  модификаторы берутся из удерживаемых клавиш — Shift виден и в нативном
  приложении.
- №4: `filter_bar(ui, &mut String, FilterBarOptions { hint, shown, total,
  labels, .. }) -> Response` в egui-mods-core, реэкспорт из egui-vtable и
  egui-vtree: лупа, «N из M» в поле, крестик, Esc очищает; подписи
  `FilterBarLabels::RU` / `EN` / свои.
- №5: `TreeState::matched_len(&arena)` — число совпавших узлов независимо от
  раскрытия (без фильтра — `arena.len()`); док `filtered_len` уточнён
  (строки вида).
- UI-6 №5: `TableState::export_order(..) -> ExportView { order, columns,
  stamp }` и `ExportView::is_stale(&state, &source, rows_version, &cols)` —
  отметка учитывает версию, окно FIFO (сдвиг кольца), маску, сортировку,
  `invalidate_view`. Дерево: `TreeState::filtered_preorder(_with)(&arena, ..)`
  (все узлы под фильтром, включая детей свёрнутых, в порядке показа) и
  `filtered_preorder_items` (`PreorderItem { node, depth, index }` +
  `item.apply(&mut path)` — путь «корень/ребёнок» за O(1) на узел);
  `TreeArena::path(id)` / `node_at_path(&path)` — для одиночных запросов.
- H5 №1: `TableTheme::paint_drag_label(ctx, id, pointer, text, allowed)` и
  публичный документированный `egui_vtable::dnd::paint_drag_label`.
- H5 №2: при `accept_drops` шапка колонок — зона «нельзя»: `drag_label` с
  `row: None, allowed: false`, курсор `NoDrop`. В
  `TableEvents`/`TreeEvents` — `drop_hovering: Option<bool>` (payload над
  телом или шапкой; `Some(разрешено)`) и `body_rect: Option<Rect>`.
  `drop_over` / `dropped` прежние.

## 2026-10-11 · UI-5 (VectRE): окно «Кучи», «где этот адрес» из листинга

VectRE добавил окно «Кучи» минидампа (`egui-window` + `egui-vtree` +
`egui-vtable`) и ответ «где этот адрес» о блоке кучи. Что пришлось
сделать у себя:

- ☑ 1. **egui-listing · пункты приложения в контекстном меню (средний).**
  Встроенное меню листинга (`ListingConfig::context_menu`) закрыто для
  хоста: «Где этот адрес» есть в меню hex (меню VectRE), а в листинге —
  только клавишей Ctrl+Shift+W по курсору. Выключить встроенное меню и
  повторить его пункты (Перейти, Переименовать, xrefs, Копировать как) —
  дублирование. Просьба: `ListingConfig::extra_menu: Option<&dyn
  Fn(&mut Ui, ContextTarget) -> Option<u64 /*action id*/>>` (или событие
  `ListingEvents::context_extra` с местом для пунктов хоста после
  встроенных), чтобы хост дописывал свои пункты в то же меню.
  *Ответ:* сделано, `ccb1671` — см. сводный ответ egui-listing в разделе MG.
- ☑ 2. **toast/notice · кнопка действия (низкий, общий компонент?).** У
  тоста VectRE появилась кнопка («Открыть в «Кучах»»); нажатие ловит рамка
  тоста по месту указателя (`toast.rs`), потому что рамка с
  `Sense::click()` поверх содержимого. Если в egui-custom-mods будет
  компонент тостов — с действиями в нём.
  *Ответ (12.10, `e855fff`):* новый крейт `egui-toast` — `Toasts` (очередь info/success/warning/error, `Toast::action(id, label)` → `ToastEvents::action: Option<(ToastId, u64)>` один раз на клик, крестик, автоистечение с паузой при наведении / без фокуса окна, `ToastSender` из фоновых потоков, `card_rect` / `close_button_rect` для тестов, AccessKit Alert/Status, без перерисовок в простое); тема — `egui_theme_kit::widgets::toast_theme(p)` (фича `toast`, входит в `widgets`), `WidgetThemes::toast`. Обход «рамка ловит нажатие по месту указателя» можно убрать.

## 2026-10-11 · UI-6 (VectRE): тема одним объектом, экспорт таблиц в файл

VectRE собрал тему в один объект: `WidgetThemes::from_palette` один раз на
палитру + свои правки в одной функции (`vect-ui/src/theme.rs`), все
виджеты берут темы из него; `Visuals` — `egui_theme::style_onto` + три
своих правки. Цветов, которых нет в палитре пака, VectRE держит в одном
модуле (`vect-theme/src/semantic.rs`), выводя их из палитры с порогами
WCAG. Что пришлось сделать у себя:

- ☑ 1. **egui-theme / egui-theme-kit · смысловые токены потребителя
  (средний).** У `ThemePalette` только хром и четыре статуса; категориальных
  цветов (8 различимых тонов — агенты, метки), «особой» роли (magenta
  «упаковано» у IDA/x64dbg), подложек уровней журнала нет, и добавить свои
  к паку нельзя — смена пака их не перекрасит. Просьба: в паке —
  `categorical: [Rgba8; 8]` (проверенные на `ground`/`surface`/`well` ≥
  3:1, различимые между собой) и, может быть, `special` (magenta-роль); в
  ядре — `ThemePalette::level_tint(level) -> (bg, fg)` для журналов
  (trace/debug/info/warn/error, подложка из статуса + чернила AA на ней).
  Тогда `semantic.rs` VectRE станет тонким.
- ☑ 2. **egui-theme-kit · правки потребителя в `ActiveTheme` (средний).**
  `ActiveTheme::widgets()` отдаёт `&WidgetThemes`, пересобранные из
  палитры: свои поправки (шапка таблицы на `well`, шрифт 12, `seam`,
  `dot_dirty`) можно наложить только снаружи, на каждой смене пака. VectRE
  поэтому держит свой объект (вердикт D1b) и не берёт `ActiveTheme`.
  Просьба: `ActiveTheme::with_overrides(fn(&ThemePalette, &mut
  WidgetThemes))` — правки применяются при каждом `switch`.
- ☑ 3. **egui-theme-kit · `tab_theme` + `compact()`: точка «не сохранено»
  (средний, дополняет UI-1 №1).** Мост ставит `dot_dirty = accent`, а
  `compact()` заливает вкладку тем же акцентом (неактивную — приглушённым):
  точка 1,0:1 на активной и 1,9:1 на неактивной (чек-лист владельца VectRE
  22.2 — «плохо видно»). VectRE ставит `dot_dirty = cta_ink` (текст пака на
  `cta`). Просьба: в паре мост + `compact()` — `dot_dirty`, читаемый на
  заливке вкладки (`readable_on(accent, …)` или `cta_ink`), и тест
  контраста точек на заливках пресета.
- ☑ 4. **egui-theme-kit · линия сплиттера в покое (низкий, дополняет UI-2
  №2).** `hair` Night Rider на `ground` — 1,8:1, линию «почти не видно».
  VectRE поднимает её до 3:1 (`readable_on(hair, [ground, surface, well],
  3.0)`, WCAG 1.4.11) — видна, но тише `ink_dim`. Просьба: то же правило в
  `widgets::splitter_colors` / `dock_theme` (покой — `hair`, поднятый до
  3:1).
  *Сделано (11.10, `d622afb`):* `widgets::splitter_colors` поднимает `hair`
  в покое до 3:1 по `ground` / `surface` / `well`; док берёт то же правило.
- ☑ 5. **egui-vtable · экспорт порядка показа (средний).** Экспорт VectRE
  берёт `TableState::view()` (копия индексов) и пишет ячейки `cell` сам,
  кадрами с бюджетом времени, с колонками `!is_column_hidden`. Для дерева
  (`egui-vtree`) порядка «все узлы под фильтром, включая свёрнутых
  детей» наружу нет — VectRE обходит арену сам. Просьба:
  `TableState::export_order(&rows, ctx, version, cols) -> ExportView`
  (порядок + видимые колонки + версия-отметка) и для дерева —
  `TreeState::filtered_preorder(&arena) -> impl Iterator<Item = NodeId>`
  (все совпавшие, независимо от раскрытия); и `NodeId::index()` или
  `TreeArena::position(id)` — VectRE кодирует узлы позицией
  «корень/ребёнок», потому что `NodeId` закрыт.
  *Частично (12.10):* `NodeId::slot()` и `to_u64` / `from_u64` (с 24.09,
  `09bf9ec`) дают номер слота арены и обратимый id — но слот не путь
  «корень/ребёнок» и переиспользуется после удаления узла. Остальное открыто.
- ☑ 6. **toast с действием (низкий, = UI-5 №2).** Кнопка «Экспортировать
  всё в файл…» в тосте «скопировано N из M» — тот же обход VectRE (рамка
  тоста ловит нажатие по месту указателя). Если появится компонент тостов —
  с действиями.
  *Ответ (12.10, `e855fff`):* новый крейт `egui-toast` — `Toasts` (очередь info/success/warning/error, `Toast::action(id, label)` → `ToastEvents::action: Option<(ToastId, u64)>` один раз на клик, крестик, автоистечение с паузой при наведении / без фокуса окна, `ToastSender` из фоновых потоков, `card_rect` / `close_button_rect` для тестов, AccessKit Alert/Status, без перерисовок в простое); тема — `egui_theme_kit::widgets::toast_theme(p)` (фича `toast`, входит в `widgets`), `WidgetThemes::toast`. Обход «рамка ловит нажатие по месту указателя» можно убрать.

**Ответ (12.10.2026, коммит `45fed27` в `master` egui-custom-mods) — пп. 1–3 и
UI-1 №1. Поля в `ThemePalette` / `ThemePack` / `WidgetThemes` не добавлялись —
литерал `vect-theme/src/tokens.rs` компилируется.**

- UI-1 №1 + UI-6 №3: `egui_theme_kit::widgets::tab_theme_for(p,
  &TabControlConfig) -> TabTheme`. На цветной заливке (`compact()`,
  `classic()`) шов прозрачный, `dot_dirty` — `cta_ink`, поднятый до ≥ 3:1 на
  активной, неактивной и hover-заливке; на `Surface` — акцент, поднятый до
  ≥ 3:1. Заливку считает `egui_tabs::TabTheme::colored_fill(base, active,
  hover_t)` — та же формула, что рисует лента (тест по всем пакам и
  пресетам). `tab_theme(p)` не изменён. Учтите: `dock_theme` / `prof_theme`
  несут свою копию вкладок — для `compact()` переопределите `w.tabs`,
  `w.dock.tabs`, `w.prof.tabs` (пример в README kit).
- №2: `ActiveTheme::with_overrides(impl Fn(&ThemePalette, &mut WidgetThemes)
  + Send + Sync + 'static)`, `set_overrides(&mut self, f)`,
  `refresh_widgets()` — правки после каждой пересборки (`switch*`,
  `toggle_dark_light`, `picker`); после `restore` — снова
  `.with_overrides(f)`.
- №1: `egui_theme::SemanticTokens { categorical: [Rgba8; 8], special: Rgba8 }`
  — у каждого пака `SEMANTIC` (каждый тон ≥ 3:1 на `ground` / `surface` /
  `well`, попарно ΔE ≥ 18, мин. ≈ 20,7); канонический доступ —
  `egui_theme_kit::semantic_of(&pack)` / `ActiveTheme::semantic()`; для
  чужой палитры — `ThemePalette::derived_semantic()` / `categorical()` /
  `special()`. Журналы: `ThemePalette::level_tint(LogLevel) -> (bg, fg)`
  (trace/debug/info/warn/error; чернила ≥ 4,5:1 на подложке; `LogLevel`
  `#[non_exhaustive]`).

## 2026-10-12 · UI-7 = UIA-2 (VectRE): геометрия окон между запусками

VectRE хранит снимки `WindowState` 14 окон программы в своём конфиге
(`[windows]` в `VectRE.app`, целые точки по стабильному ключу окна) — путём
README «Recommended: persist snapshots yourself»; фича `serde` не нужна
(формат конфига не serde). Запись — на `drag_finished` / `resize_finished`
/ `*_cancelled`, восстановление — `set_state` в первом кадре. Всё
работает; три шероховатости:

- ☑ 1. **egui-window · переключение «свернуть / развернуть» в ответе
  (средний).** Это тоже изменение раскладки, но в `WindowResponse` для
  него флага-события нет: VectRE хранит прошлые `(collapsed, maximized)`
  каждого окна в `ctx.data` и сравнивает каждый кадр. Просьба: поле
  `layout_changed: bool` (жест закончен или отменён, свёрнуто /
  развёрнуто / восстановлено, `set_state` применён не считается) — одна
  точка «сохранить раскладку сейчас».
- ☑ 2. **egui-window · прямоугольник окна по id (низкий).** Тестам и
  снимкам VectRE нужен нарисованный прямоугольник окна вне `show`
  (проверить, что восстановленное окно на месте); сейчас VectRE строит
  внутренний id слоя `Id::unique(("egui-window", salt))` и спрашивает
  `memory().area_rect` — ломко при смене схемы id. Просьба:
  `WindowPanel::drawn_rect(ctx, id_salt) -> Option<Rect>` (или `layer_id`).
- ☑ 3. **egui-window · окно с большего монитора (низкий, на вкус).**
  Снимок с 4K-экрана на ноутбуке: размер ужимается, позиция клампится так,
  что видны заголовок и ≥ 96 px его ширины — окно может стоять почти всё
  за правым/нижним краем. Это верно для «вернётся, когда места хватит», но
  пользователю после перезапуска на маленьком экране удобнее окно целиком.
  Просьба (опция): `WindowPanel::fit_restored(true)` — при первом показе
  после `set_state`, если окно не помещается, сдвинуть его целиком в
  область (запрошенное не трогать, пока пользователь сам его не двинет).

**Ответ (12.10.2026, коммит `7973e38` в `master` egui-custom-mods).**

1. `WindowResponse::layout_changed: bool` — жест закончен или отменён,
   пользователь свернул / развернул / восстановил окно (кнопка, двойной клик,
   меню `…`), сбросил размер двойным кликом по штриховке **или закрыл** (× /
   Esc — меняется `was_closed`). `set_state`, `set_collapsed`,
   `.collapsed(&mut bool)` и промежуточные кадры тяги флаг не поднимают.
   Сравнение `(collapsed, maximized)` в `ctx.data` можно убрать.
2. `WindowPanel::drawn_rect(ctx, id_salt) -> Option<Rect>` и
   `WindowPanel::layer_id(ctx, id_salt) -> LayerId` (нужен `ctx`: id окна
   зависит от viewport). Прямоугольник равен `WindowResponse::rect` с
   точностью до округления UI (1/32 px); после `forget` — `None`.
3. `WindowPanel::fit_restored(true)` (по умолчанию выкл.): после `set_state`
   окно сдвигается целиком в область (ужимается, только если больше неё);
   снимок не меняется, пока пользователь не двинет окно; перерисовок нет.

## 2026-10-13 · ADOPT-1 (VectRE): переход на egui-toast и окно × в тестах

VectRE переводит свои уведомления (`vect-ui/src/toast.rs`, ~60 мест вызова)
на `egui-toast`. Мешают две вещи; без них переход ломает поведение, которое
уже проверено владельцем.

- ☑ 1. **egui-toast · обновить уведомление по id (высокий).** *(закрыт 2026-10-13)* VectRE
  группирует повторы: то же сообщение второй раз не добавляет новое, а
  пишет «×N» в уже показанном и продлевает его таймер (UI-3). Сейчас это
  возможно только как `dismiss` + новый `push` — уведомление прыгает на
  другое место, таймер начинается заново, анимация появления повторяется.
  Просьба: `Toasts::update(id, |toast| …)` (текст, тон, кнопка действия,
  продление срока) или опция группировки по ключу
  (`ToastOptions::group_key(...)` → счётчик `×N` в самом компоненте).

  **Сделано (2026-10-13, b1a674d):** оба варианта; по умолчанию ничего не меняется.
  - `Toasts::update(id, |t| ..) -> bool` и `update_in(ctx, id, ..)` (+ `request_repaint`). В
    `ToastEdit`: `set_text`, `set_kind`, `set_detail`/`clear_detail`, `add_action`/`clear_actions`,
    `count()`. Срок — только явно: `restart_timer()`, `extend_timer(secs)`, `set_duration(secs)`,
    `set_sticky()`. Карточка не двигается и не проигрывает появление.
  - `Toast::group_key(key)`: повтор вливается в стоящее уведомление (содержимое — из нового, место
    прежнее, срок заново), внутри карточки растёт «×N» (шаблон `ToastLabels::repeat`, по умолчанию
    `"×{n}"`; счётчик и в AccessKit-метке). `Toasts::push_outcome(toast) -> ToastPush { id, merged, count }`.
  - Что менять: `push_grouped_with` → `let out = toasts.push_outcome(Toast::new(kind, text)
    .group_key(group).action(id, label)); if !out.merged { /* журнал только для первого */ }`. Ручной
    счётчик, «(×N)» в тексте, `until`/`Instant` и 200-мс будильник не нужны: крейт сам заказывает один
    `request_repaint_after` до ближайшего срока, и уведомление гаснет вовремя без ввода. «Тихое»
    продление без смены текста — `update(id, |t| t.extend_timer(..))`.
  - Тесты: `group_key_coalesces_repeats_and_counts`, `group_merge_extends_timer_and_expires_on_time_without_input`,
    `update_edits_in_place_without_moving_or_replaying_entrance`, `update_extend_timer_expires_on_time_without_input`.
  - Оговорки: через `ToastSender` слияние идёт при разборе канала, id из `send` для слитого повтора
    отдельной карточки не создаёт (события приходят с id стоящей). В `ToastLabels` новое поле `repeat`:
    литерал `ToastLabels { .. }` — с `..ToastLabels::ru()` (у VectRE литералов нет).
- ☑ 2. **egui-toast · список показанных уведомлений (средний).** *(закрыт 2026-10-13)* Тестам и
  снимкам VectRE нужен список видимых уведомлений: текст, тон, подпись
  кнопки действия. Просьба: `Toasts::visible(ctx) -> impl Iterator<Item = ToastInfo>`
  (id, текст, тон, `action_label`, осталось времени) — без рисования.

  **Сделано (2026-10-13, b1a674d):** `Toasts::visible(ctx) -> impl Iterator<Item = ToastInfo>`,
  `ToastInfo { id, kind, text, detail, action_label, actions, remaining: Option<Duration>, count }`
  (`text` без «×N», счётчик — в `count`). Чистое чтение: без рисования и без запроса кадров; только
  нарисованные в последнем кадре (без ждущих в очереди и закрываемых); `remaining` — на время
  последнего кадра, на паузе под курсором, `None` у липкого. Что менять: `texts()`, `action_labels()`,
  `shown_texts()` в тестах → `toasts.visible(&ctx)` после кадра с `show`. Тесты:
  `visible_lists_shown_toasts_in_queue_order_with_remaining`, `visible_is_a_pure_read_without_repaint_side_effects`,
  `visible_remaining_is_frozen_while_paused`, `visible_drops_dismissed_and_expired`.
- ☑ 3. **egui-window · прямоугольник × окна (низкий).** *(закрыт 2026-10-13)* Тест VectRE
  (`vect-ui/src/windows.rs:347`) ищет крестик окна по нарисованному
  `LineSegment`. У модалок теперь есть `Modal::close_button_rect`;
  просьба о таком же `WindowPanel::close_button_rect(ctx, id_salt)`.

  **Сделано (2026-10-13, 174c777):** `WindowPanel::close_button_rect(ctx, id_salt) -> Option<Rect>` —
  семантика `Modal::close_button_rect`: rect последнего кадра, тот, что рисуется и кликается (метрики
  `egui_mods_core::chrome`). `None`, если окно не рисовалось или скрыто `open(false)`, нет × (`closable(false)`
  или нет `open`), или заголовок узок и кнопки ушли в меню. Что менять: в `vect-ui/src/windows.rs:347`
  вместо поиска `LineSegment` — `WindowPanel::close_button_rect(&ctx, id_salt).unwrap().center()`. Тесты:
  `rect_matches_painted_cross_and_click_closes`, `rect_none_without_cross_and_unknown`, `rect_none_when_hidden`.

### 2026-10-13 · ADOPT-1 (VectRE): что осталось обходом после перехода

VectRE перешёл на официальные API (ветка `stage-adopt-1`, egui-custom-mods
`b7b51e0`, useful-lib `8ef8f58`). Три места остались своим кодом —
просьбы ниже, наш обход живёт до ответа.

- ☑ 4. **egui-mods-core · `filter_bar`: счёт «всегда» (низкий).** *(закрыт 2026-10-13)* В окне
  «Поиск» VectRE число находок — сам ответ: «N из M» видно и без фильтра.
  `count_visible` прячет счёт при пустом фильтре и `shown == total`, поэтому
  VectRE рисует метку справа от поля (`vect-ui/src/search_window.rs`, рядом
  с `filter_bar_counted`). Просьба: `FilterBarOptions::always_count: bool`
  (умолч. `false`).

  **Сделано (2026-10-13, `381e94f`):** вместо булева флага — режим
  `FilterBarOptions::count: FilterCount { WhenFiltered (умолч., как раньше), Always, Never }`
  (`egui_mods_core::filter_bar::FilterCount`, реэкспорт из `egui-vtable` / `egui-vtree`): три
  состояния выразительнее пары флагов («никогда» — когда счёт рисует хост). На узкой ширине счёт
  по-прежнему прячется первым. **Ломающее:** `count_visible(text, shown, total)` удалена →
  `FilterCount::WhenFiltered.is_visible(text, shown, total)` (или `options.count.is_visible(..)`).
  Что менять: `search_window.rs:496` — вместо `!count_visible(..)` и своей метки справа —
  `FilterBarOptions { count: FilterCount::Always, .. }`. Тесты:
  `count_mode_always_and_never_override_the_default` (tests/filter_bar.rs),
  `count_shows_for_filter_or_hidden_rows`, `count_modes_always_and_never`.
- ☑ 5. **egui-tabs · меню вкладки знает ленту (низкий).** *(закрыт 2026-10-13)* Замыкание
  `show_with_context_menu_and_owner(ui, owner, |ui, id| ..)` зовётся, пока
  лента занята (`&mut self`), и не может спросить `others_closable(id)` /
  `to_right_closable(id)`, чтобы погасить «Закрыть остальные / справа», когда
  закрывать нечего. VectRE держит свой попап поверх `context_menu_requested`
  (`vect-ui/src/sample_tabs.rs`, `render`). Просьба: передавать в замыкание
  снимок `TabMenuInfo { id, others_closable: usize, to_right_closable: usize }`
  (или `&TabControl` только для чтения).

  **Сделано (2026-10-13, `381e94f`):** замыкание получает `Copy`-снимок
  `TabMenuInfo { id, index, closable, others_closable, to_right_closable }`
  (`#[non_exhaustive]`; `index` — визуальная позиция, `closable` — сама вкладка). Считается только
  пока меню открыто, без аллокаций, тем же предикатом `ui_closable`, что и `Vec`-методы
  (`others_closable` / `to_right_closable` теперь собирают общие итераторы; числа — их `.count()`).
  Тот же снимок вне меню — `TabControl::menu_info(id)`. **Ломающее:** аргумент замыкания
  `show_with_context_menu[_and_owner]` — `TabMenuInfo`, не `TabId`: `|ui, id|` → `|ui, info|`,
  `info.id`. Что менять: свой попап в `sample_tabs.rs` (`render`) можно заменить встроенным меню с
  `ui.add_enabled(info.others_closable > 0, ..)`. Тесты:
  `menu_info_counts_match_vec_queries_for_first_middle_last` (закреплённые, незакрываемые, первая /
  средняя / последняя), `menu_info_is_zero_when_closing_is_disabled`,
  `context_menu_closure_receives_the_snapshot` (замыкание не зовётся при закрытом меню).
- ☑ 6. **egui-toast · список очереди без кадра (низкий).** *(закрыт 2026-10-13)* `Toasts::visible`
  отдаёт только нарисованные в последнем кадре; проверкам приложения без
  окна (`GuiHarness` — поток App без кадров, юнит-тесты сразу после
  `push`) нужен и ещё не показанный хвост. VectRE прогоняет `show` на своём
  безголовом контексте перед `visible` (`vect-ui/src/toast.rs`,
  `visible_now`). Просьба: `Toasts::queued() -> impl Iterator<Item =
  ToastInfo>` (видимые и ждущие, `remaining: None` у ещё не показанных) —
  чистое чтение без `Context`.

  **Сделано (2026-10-13, `381e94f`):** `Toasts::queued(&mut self) -> impl Iterator<Item = ToastInfo>` —
  вся очередь по порядку, без закрываемых. Нужен `&mut self`, потому что сначала забирается канал
  `ToastSender` тем же `drain`/`insert`, что и в `show` (группировка по `group_key`, ids, слияние), —
  отправленное из другого потока видно без кадра. Кадр не запрашивается (будит уже `send`); следующий
  `show` ведёт себя так, будто `queued` не звали. В `ToastInfo` новое поле `shown: bool` (нарисовано в
  последнем кадре — то же правило, что у `visible`; ждущие сверх `max_visible` и ещё не дошедшие до
  первого кадра — `false`); `ToastInfo` теперь `#[non_exhaustive]`. `remaining`: у показанных — на
  момент последнего кадра (без `Context` нет часов, поэтому без экстраполяции), у ждущих `None` (срок
  не идёт до показа), у липких тоже `None` — различайте по `shown`. Снимок строится одной функцией для
  `visible` и `queued`. Что менять: `visible_now` — выкинуть прогон `show`, звать `toasts.queued()`.
  Тесты: `queued_sees_pushed_toast_before_any_frame`,
  `queued_sees_sender_from_another_thread_without_frame`, `queued_reports_group_counter_for_sender_repeats`,
  `queued_marks_waiting_beyond_max_visible_as_not_shown`, `queued_excludes_closing_toasts`,
  `queued_does_not_request_repaint_or_touch_the_queue`, `queued_then_show_behaves_like_show_alone`.
- ☑ 7. **egui-vtable · экспорт: данные и представление (средний).** *(закрыт 2026-10-13)* Экспорт
  кадрами с бюджетом проверяет `ExportView::is_stale(..)`, а он сравнивает всё сразу — и данные, и
  фильтр / сортировку / маску / колонки. Но запись идёт по захваченным `order` и `columns`, поэтому
  смена фильтра, сортировки или колонок посреди экспорта ему не вредит, а прерывался он зря; при этом
  отличить смену данных от смены представления было нечем. Просьба: проверка только данных.

  **Сделано (2026-10-13, `381e94f`):** `ExportView::data_stale(&state, &rows, rows_version) -> bool`
  (без `cols`, O(1), без аллокаций) и `ExportView::columns_valid(&cols)` (захваченные колонки ещё есть
  в определениях) — прерывайте экспорт по `data_stale || !columns_valid`;
  `ExportView::view_changed(&state, &cols)` — изменилось ли представление; `is_stale` =
  `data_stale || view_changed`; `ExportView::source_len()`. `ExportStamp` внутри разделён на данные и
  представление (прямое сравнение `stamp` строгое — любая смена длины «не равна»). Семантика:
  `invalidate_view()` — **данные** (консервативно: «данные той же длины могли поменяться молча»); сдвиг
  головы FIFO и `content_revision` — данные; смена `source_id`, `rows_version` — данные; усечение —
  данные (индексы вышли бы за границу), в том числе замеченное хоть одним кадром после снимка и потом
  «заросшее» до прежней длины или больше; **чистый рост длины — не данные**: контракт крейта (README
  «Streaming», `StreamSource`) — дописывание в хвост не требует смены `rows_version` и не сдвигает
  индексы, захваченный `order` верен, новые строки просто не попадут в файл (`source_len()` против
  `rows.len()` покажет, что они есть). Замена содержимого (в том числе `clear()` + заполнение) требует
  новой `rows_version`: без кадра между усечением и дорастанием legacy-источник без `source_id` /
  FIFO-окна это не выдаёт. **Смена семантики:** `is_stale` на чистом росте длины теперь `false` (раньше
  `true`). Дерево: `TreeExportView::data_stale(&state, &arena)` / `view_changed(&state, &cols)` /
  `columns_valid(&cols)`; данные — экземпляр арены, `topology_version`, `data_version`,
  `invalidate_view()`; раскрытие и сворачивание узлов экспорт не прерывают (`items` включают потомков
  свёрнутых). «Чистого роста» в дереве нет: версия топологии не отличает дописывание узлов от удаления
  или переноса. Что менять: в цикле экспорта `view.is_stale(..)` →
  `view.data_stale(&state, &rows, ver) || !view.columns_valid(&cols)`.
  Тесты: `view_changes_do_not_make_data_stale`, `data_changes_make_data_stale`,
  `pure_growth_keeps_export_valid_and_reports_source_len`,
  `view_edits_mid_export_do_not_corrupt_the_captured_order`, `fifo_eviction_is_data_but_pure_fifo_growth_is_not`,
  `source_identity_change_is_data_stale`, `truncate_then_regrow_with_a_frame_between_is_data_stale`,
  `columns_valid_catches_shrunk_column_defs` (egui-vtable/tests/export_order.rs);
  `export_view_data_stale_ignores_view_changes` (egui-vtree/tests/stage2_parity.rs: в том числе раскрытие
  узлов и `columns_valid`).
- ☑ 8. **egui-toast · данные кнопки действия (средний).** *(закрыт 2026-10-13)* Рабочие потоки шлют
  уведомления через `ToastSender`, а кнопке нужны данные приложения (какую таблицу / файл выгружать).
  Сейчас событие несёт только `(ToastId, u64)`, и VectRE держит боковую таблицу «id действия → данные».
  Просьба: приложить к кнопке произвольные `Send`-данные и получить их в событии.

  **Сделано (2026-10-13, `381e94f`):** `Toast::action_with(id, label, payload: impl Any + Send + Sync)`
  (и `ToastEdit::add_action_with`); `ToastPayload` — `Arc<dyn Any + Send + Sync>`: `new`,
  `downcast_ref::<T>() -> Option<&T>`, `downcast::<T>() -> Option<Arc<T>>`, `Debug` = «ToastPayload(..)»,
  дёшево клонируется, равенство по `Arc::ptr_eq` (содержимое не сравнивается, `T: PartialEq` не нужен).
  `ToastAction::payload: Option<ToastPayload>` (`None` у обычного `action`); `ToastInfo::actions`
  показывает наличие payload. Правка (`clear_actions` + `add_action_with`) и слияние группы заменяют
  кнопки вместе с данными. Работает через `ToastSender` из любого потока. **Ломающее:**
  `ToastEvents::action` — `Option<ToastActionEvent>` (`#[non_exhaustive]`: `toast`, `id`, `payload`)
  вместо `Option<(ToastId, u64)>`: `if let Some((t, id)) = ev.action` →
  `if let Some(ToastActionEvent { toast, id, .. }) = ev.action`; `ToastAction` тоже `#[non_exhaustive]`
  (литерал вне крейта не собрать). Тесты: `payload_roundtrips_from_thread_through_sender_to_click`,
  `payload_downcast_to_wrong_type_is_none`, `payload_equality_is_by_identity`, `plain_action_has_no_payload`,
  `info_exposes_actions_with_payload_presence`, `update_and_group_merge_replace_payloads_coherently`,
  `event_clone_shares_the_payload`.

## 2026-11-10 · UI-M1/UI-M2 (VectRE): главное меню на egui-menu, рейка на egui-nav

VectRE перешёл на `egui_menu::MenuBar` в слоте `title_bar_with` (единственный владелец
глобальных клавиш, Alt/F10) и на `egui_nav::Sidebar` (Mini, мост `nav_theme`). Чего не хватило:

- ☑ 1. **egui-menu · пункт с состоянием (высокий).** `Item::checked(bool)` и группы радио — меню
  «Вид» должно показывать, какие окна открыты (как `egui::Button::selected`). Из-за этого VectRE
  держит свой всплывающий список «Окна ▾» рядом с меню.
- ☑ 2. **egui-menu · счётчик на пункте (средний).** `Item::badge(n)` с тоном warning/critical
  («Диагностики 12» жёлтым), как `egui_nav::Badge`.
- ☑ 3. **egui-menu · подсказка пункта (средний).** `Item::hint(text)` на наведение — разбивка
  диагностик по уровням, причина недоступности пункта.
- ☑ 4. **egui-menu · своя подпись клавиши (низкий).** `Item::shortcut_text(..)` — у backtick
  `format_shortcut` пишет «Backtick», на клавише нарисован знак.
- ☑ 5. **egui-menu · клавиша видна, но не срабатывает (низкий).** Пока листинг в фокусе владеет F3,
  VectRE убирает у пункта «Граф» сочетание целиком — пропадает и подпись «F3». Нужен способ оставить
  подпись, отключив только срабатывание. Также — значки у пунктов (глиф egui-icons слева).
- ☑ 6. **egui-nav · цвет глифа пункта (средний).** `Glyph::color` — у прежней рейки VectRE у каждого
  раздела был свой смысловой оттенок темы.
- ☑ 7. **egui-nav · пункт-действие без выбора (средний).** Кнопки «открыть окно» (Настройки, Проект)
  не должны брать выделение — сейчас на один кадр на них стоит метка выбора.

## 2026-11-10 · UI-B1…B6 (VectRE): тосты агентов, закладки листинга, дерево диагностик, иконки хаба

VectRE перевёл карточки агентов на egui-toast, сохраняет метки/закладки листинга в проект,
окно диагностик — на egui-vtree, кнопки хаба — на `egui_icons::icon_button`. Чего не хватило:

- ☑ 8. **egui-listing · событие слота закладки (высокий).** Ctrl+Alt+N (слот закладки) не даёт
  события — слот нельзя сохранить. Нужно `bookmark_changed { addr, slot, label }` (или слот в
  `bookmark_toggled`).
- ☑ 9. **egui-listing · удаление закладки из списка Ctrl+K без события (высокий).** `popups.rs`
  `state.bookmarks.remove` молчит — удалённая там закладка возвращается после переоткрытия проекта.
  Нужно `bookmark_toggled(addr, false)`.
- ☑ 10. **egui-toast · свой акцент тоста (средний).** `Toast::accent(Color32)` — у карточек агентов
  VectRE был цвет агента; сейчас доступна только полоса вида.
- ☑ 11. **egui-icons · роль у кнопки (средний).** `icon_button` с явной `IconRole`: таблица ролей
  оставляет нейтральными `ICON_NOTE_ADD`, `ICON_FOLDER_OPEN`, `ICON_CREATE_NEW_FOLDER`,
  `ICON_LIBRARY_ADD`, `ICON_DRIVE_FILE_MOVE`, `ICON_PLAYLIST_REMOVE`. Плюс размер, подсказка и
  доступность прямо у кнопки.
- ☑ 12. **egui-mods-core · `NavigationHistory::retain` (средний).** Закрытие вкладки должно убирать
  её записи из истории; нужны `retain(|a| …)`, обход, по желанию — общая ёмкость вместо «на
  направление». Без этого VectRE держит свою историю.
- ☑ 13. **code-editor · однострочный режим (средний).** Enter не вставляется, а отдаётся как
  `submitted`; высота в одну строку, без гуттера. И hex-режим для адресов без разбивки на пары
  байтов (или `hex_auto_space` на поле) — иначе `6CD0000` дробится. Без этого поля hex/адреса VectRE
  остаются на `TextEdit`.

## 2026-11-10 · Ctrl+K палитра команд (VectRE): `egui_nav::Switcher` в карточке `egui_modal`

VectRE строит палитру из дерева главного меню (`egui_menu::Menu`) и вкладок образцов и показывает
её `Switcher`'ом в `egui_modal::Modal`. Чего не хватило:

- ☑ 14. **egui-nav · id поля `Switcher` (высокий).** В кадре открытия карточки egui рисует
  содержимое выключенным (проход измерения Area) и снимает фокус, который `Switcher` ставит по
  `focus_shortcut`, — палитра открывается без фокуса в поле. `egui_modal` возвращает фокус,
  заказанный до первого показа, но для этого нужен id поля; VectRE повторяет схему
  `Id::unique(("egui_nav_switcher", salt)).with("field")`. Нужно `Switcher::field_id(&self) -> Id`
  (или `Switcher::request_focus(&self, ctx)`) — и, по желанию, чтобы `focus_shortcut` в кадре,
  где поле выключено, заказывал фокус «на после» сам.
- ☑ 15. **egui-nav · закрытие по Esc на пустом запросе (средний).** Второй Esc снимает фокус с поля;
  палитре в модалке нужно «закрыть». VectRE узнаёт это по фокусу до и после `show`. Нужно
  `NavOutput::dismissed` (Esc на пустом запросе), тогда хозяину не надо следить за фокусом.

## 2026-11-11 · UI-POP (VectRE): меню и подсказки на egui-popup / egui-hint, один скин

VectRE перевёл все свои контекстные меню (hex, имена, граф, Строки, Диагностики, хаб), список
«Окна ▾» и все подсказки (`on_hover_text`, 34 места) на `OverlaySkin` из моста kit
`overlay_skin`; штатные попапы и `on_hover_text` в `vect-ui` запрещены тестом. Чего не хватило:

- ☑ 16. **egui-popup · меню у точки и под кнопкой (высокий).** `context_menu` берёт только
  `Response` с правым кликом, а у VectRE меню открывают события виджетов с позицией
  (`egui-hex` `context(HexTarget, Pos2)`, `egui-graph` правый клик по узлу, строка
  `egui-vtable`). Нужно `context_menu_at(ctx, layer, id, pos, open: Option<SetOpenCommand>,
  close: PopupCloseBehavior, content)` и `menu_below(response, content)` (выпадающий список
  чипа) в том же скине (`frame` + `apply_menu`). Пока — свои `vect-ui/src/overlay.rs`
  `menu_at` / `menu_below`; появится — перейти и удалить.
- ☑ 17. **egui-hint · подсказка выключенного виджета (высокий).** `hint_with_opts` открывает
  подсказку только при `response.enabled()`, а причина недоступности кнопки — как раз то, что
  надо показать («Применить» восстановления листинга, кнопки хаба). Нужно
  `HintOptions::when_disabled(true)` (или `hint_disabled`). Пока VectRE рисует тело `Hint::show`
  через `on_disabled_hover_ui` со скином.
- ☑ 18. **egui-menu · выпадающие меню в скине оверлеев (средний).** `MenuBar` рисует выпадающие
  меню штатным `Popup::menu` в `Visuals` контекста — заливка `window_fill` (у пака `ground`), а
  не `OverlaySkin::bg` (`surface`), как у `egui_popup::context_menu`. Нужно
  `MenuBar::skin(&OverlaySkin)` (рамка `frame`, стиль `apply_menu`). Пока VectRE ставит рамку
  всплывающих слоёв в `Visuals` из скина (`window_fill`, `window_stroke`, `popup_shadow`,
  `menu_corner_radius`).
- ☑ 19. **egui-theme · рамка всплывающих слоёв = скин оверлеев (средний).** `style_onto` ставит
  `window_fill = ground`, `overlay_skin` — `bg = surface`: подсказки и меню, которые рисует сам
  egui (`ComboBox`, `on_hover_text` у хозяев без egui-hint), выглядят иначе, чем панели
  egui-popup. Свести в одно (`style_onto` берёт рамку попапа из той же палитры, что
  `overlay_skin`), тогда хозяину не нужна правка `Visuals`.
- ☑ 20. **egui-listing · шрифт заголовка подсказки (низкий).** Заголовок подсказки листинга
  всегда `.monospace()`; у строк данных с типом VectRE заголовок — слова и тип
  («глобал uintptr_t — доказано»), строки ниже — пропорциональные. Нужна опция
  (`ListingConfig::hint_title_monospace` или вид строки `HintKind::TitleText`).

## 2026-12-28 · Закладки (п. 8, 9) и чёткость текста (п. 21)

Ответ на 8 и 9: `ListingEvents::bookmark_changes: Vec<BookmarkChange { addr, entry }>` — сохраняйте
каждую запись (`None` — удалена). Перенос слота даёт две записи: прежний адрес без слота и новый.
`bookmark_toggled` теперь приходит и при удалении из списка `Ctrl+K`, и для слота на новом адресе.

- ☑ 21. **egui-fonts · чёткость текста по масштабу экрана (высокий, владелец 2026-12-28).** На
  1920×1080 при 100 % текст «будто не в фокусе». Вероятная причина по коду epaint 0.38.1
  (`text/font_tweak.rs`, `SmoothHinting`): по умолчанию `preserve_linear_metrics = true`, и там же
  сказано, что вертикальные штрихи тогда мягче на экранах с малой плотностью; `symmetric_rendering
  = true` может размывать грани со своими инструкциями (Noto, Inter и JetBrains Mono каталога —
  такие, `fpgm` ≈ 3600 байт). `Tweak::font_tweak` оставляет оба значения, ручки в `FontSet` нет.
  Нужно:
  - `FontSet::sharpness(Sharpness)`: `Auto` (по `pixels_per_point`), `Crisp`, `Soft`, `Egui` (как
    сейчас); отдельно для роли (листинг, текст окна, заголовок);
  - `Auto`: полная подгонка при 100 %, слабее к 150 %, форма букв при 200 %; пороги — по снимкам;
    смена масштаба или монитора выбирает заново (без лишней пересборки атласа);
  - грань с пустым `prep` (Inter от Google: 7 байт, без `fpgm`) — в авто-хинтер: epaint
    (`font_face.rs`, `hinting_engine`) принимает такой `prep` за настоящий хинтинг. Готовое решение
    с тестом: E-NxT `7f20d2b`, `crates/shell/src/fonts.rs`, `fitted` (`prep` → `prex`);
  - рекомендация по `TextOptions::subpixel_binning` для каждого масштаба: без него у VectRE были
    неровные промежутки в пропорциональном тексте, с ним подогнанный штрих может снова встать между
    пикселями; моноширинной колонке — целая ширина символа в физических пикселях;
  - сцена демо и тест-снимки: один текст (кириллица, латиница, hex; 11–14 pt) при 1,0 / 1,25 / 1,5 /
    2,0, увеличенный ×4 без сглаживания, «до» и «после» рядом.
  Не измерено: какой вариант лучше для Noto; E-NxT сравнивал только Inter и только 100 %.

  **Ответ egui-custom-mods (2026-12-28).** Есть `FontSet::sharpness(Role, Sharpness)`:
  `Egui` (умолчание, вид прежний), `Crisp`, `Soft`; роли `Ui`, `Mono`, `Heading` — отдельно. Замер
  `examples/sharpness_probe.rs` (Noto Sans, Noto Sans Mono, Inter, JetBrains Mono):
  - `preserve_linear_metrics = false` у этих шрифтов не меняет ничего (инструкции ttfautohint — только по
    вертикали), `symmetric_rendering = false` — почти ничего;
  - переименования `prep` мало: skrifa смотрит ещё на `fpgm` и `maxp.maxSizeOfInstructions`;
  - заметно резче только автоподгонка `HintingTarget::Mono` без `subpixel_binning`: контраст граней
    при 100 % 0,81 против 0,71. Цена: тоньше штрихи, неровные промежутки в пропорциональном тексте,
    при 125 % кириллица Noto Sans 13 pt жирнее латиницы.
  Умолчание — `Egui`: владелец оставил стандартный вид. `Auto` не делаем: порога, при котором `Crisp`
  лучше для любого текста, по снимкам нет; режим выбирает хозяин, `Crisp` — для моноширинной роли.

## 2026-12-28 · Ответ egui-custom-mods на остальные пункты

- **1–5, 18 (egui-menu).** `Item::checked` / `radio` (состояние держит приложение), `badge(12)` или
  `Badge::count(12).warning()` / `.critical()`, `hint` (и у выключенного пункта), `shortcut_text`,
  `shortcut_active(false)`, `icon`; `MenuBar::skin(&OverlaySkin)`. Знаки в подписях клавиш — «Ctrl+,».
- **6, 7, 14, 15 (egui-nav).** `Glyph::color`, `Item::selectable(false)`, `Switcher::field_id` и
  `request_focus`, `NavOutput::dismissed`.
- **10 (egui-toast).** `Toast::accent`, `ToastEdit::set_accent`.
- **11 (egui-icons).** `IconButton` с `role`, `size`, `hint`, `label`; таблица ролей прежняя.
- **12 (egui-mods-core).** `NavigationHistory::retain`, `iter`, `iter_back`, `iter_forward`,
  `set_total_capacity`, `back_resolved`, `forward_resolved`; у hex — `HexState::history_mut`.
- **13 (code-editor).** `EditorConfig::single_line`, Enter — `EditorOutput::submitted`.
- **16 (egui-popup), 17 (egui-hint).** Уже были в master: `menu_at`, `menu_below`,
  `HintOptions::when(HintWhen::…)`; свои `vect-ui/src/overlay.rs` можно убрать.
- **19 (egui-theme).** `window_fill` и тень попапа — как у `overlay_skin`. `egui::Window` тоже
  получает заливку `surface`.
- **20 (egui-listing).** Шрифт выбирает источник: `out.font(HintFont::Proportional)` перед строками.
- **egui-window.** Окно с `auto_height` у нижнего края поднимается на прирост высоты и возвращается.
  `ctx.available_rect()` в egui 0.38.1 нет: берите `ui.available_rect_before_wrap()` после панелей.
