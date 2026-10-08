# Theme: аудит и модернизация, 2026-10-08

Отчёт охватывает `egui-theme`, четыре пака Night Rider / Dark Outlet /
Slate Rider / Day Rider и `egui-theme-kit`: registry, ActiveTheme, canvas,
chrome и все девять widget bridges. Это source-review и существующие
оракулы, а не заключение о native DPI/IME или измеренная оценка производительности.
Cargo запускает координатор; во время расширенного аудита Cargo не запускался.
Подготовлены tests-only `tests/t02_canvas.rs` (три независимых paint/upload
оракула) и `tests/t03_palette_close.rs` (четыре Close bridges). Координатор
подтвердил **canvas 0 pass / 3 fail**, **palette 0 pass / 1 fail**:
infinite mesh/UV, PPP2 ratio=2, oversized PNG upload panic и три fixed-red
bridge outputs. Логи: `.git/dock-lite-audit/theme-canvas-red.log` и
`.git/dock-lite-audit/theme-palette-red.log`. Команда координатору:
`cargo test -p egui-theme-kit --all-features --test t02_canvas --test t03_palette_close -- --nocapture`.

## Подтверждённые runtime RED и текущий кандидат T01

В `tests/t01_chrome.rs` фактический UI-фокус Close и `Rig::set_focused(false)`
показали активацию Enter/Space без native focus. Конечная высота `f32::MAX`
выходила за ограничение 4096. Пользовательская `palette.danger` не меняла
два штриха Close. Компилируемый прогон этих оракулов дал **6 pass / 3 fail**.
Узкая полоса не подтвердила выход видимых чернил заголовка: её oracle PASS.
Замечание о якобы фиксированных прямоугольниках кнопок отозвано: `button_rect`
уже ограничивает ширину четвертью полосы и высоту высотой полосы.

Кандидат ограничивает высоту `16..=4096` при построении и отрисовке,
берёт Close и его hover-tint из `danger`. Новый общий
`egui_mods_core::input::filter_button_activation` сохраняет только свежий
plain Enter/Space при native focus либо независимый AccessKit Click.
Pointer click, logical focus и чужие input events не меняются. Проверки
Host и Theme отдельно подтвердили modified-key RED до подключения helper;
fixture автоповтора сначала действительно держит клавишу, затем проверяет
upstream `repeat`, вместо доверия синтетическому флагу.

Modal использует тот же helper только после собственной строгой проверки
native focus: его запрет pointer/AccessKit действий без фокуса не ослаблен.
Shared-кандидат прошёл package GREEN Host/Core/Modal: **468 pass / 10 ignored**
(`.git/host-modernization/final-host-core-modal-green.log`). ThemeKit
`--all-features` прошёл **49 pass / 0 fail / 0 ignored**
(`.git/dock-lite-audit/theme-candidate-green.log`). Финальный workspace gate и полный feature matrix — PASS (результаты ниже).

## Расширенный source-review: находки вне chrome

Сценарии T02–T05 подтверждены runtime RED выше. Кандидат уже ограничивает
Canvas geometry, добавляет `uv_at_scale`/PPP-aware paint и strict PNG dimensions
до pixel decoding, меняет Close mapping трёх bridges. Package GREEN ThemeKit
подтверждён указанным выше логом; итоговый workspace gate — PASS.
Описания дефектов и ссылки на строки T02–T05 ниже относятся к проверенному
baseline до исправлений. T06/T07 остаются source-review; T07 documentation исправлена.

### T02 — невалидный Canvas Rect передаётся в mesh (S2)

`egui-theme/src/canvas.rs:63–76`: `paint_tinted` проверяет только
`rect.is_positive()`, а `uv` делит размеры прямоугольника без проверки
finite. Положительный прямоугольник с `max.x = +∞` проходит эту проверку;
UV и вершины `Painter::image` становятся бесконечными. В pinned epaint
`Shape::image` непосредственно вызывает `Mesh::add_rect_with_uv`.

Инвариант: public geometry не должна отравлять mesh нечисловыми вершинами
или UV. Минимальный repair — отвергать nonfinite/неположительные
прямоугольники до paint, а public `uv` определить как безопасную функцию
с конечным пустым fallback. Нужно также проверить конечные endpoints с
переполнением вычисленной ширины, не ограничиваться `rect.is_finite()`.

Cheapest oracle: общий Rig, загрузка маленького валидного PNG, набор
NaN/±∞/крайних конечных Rect; проверить фактические Mesh vertices/UV и
отсутствие новых image-shapes для отвергнутой геометрии. Положительный
обычный Rect остаётся контрольным paint. Проверка private formula сама по
себе не заменяет эту paint-проверку.

### T03 — Canvas «1:1 pixels» фактически означает points (S2, контракт DPI)

`egui-theme/src/canvas.rs:73–76` считает UV как `rect.width / texture_width`.
`Rect` в egui измеряется points. При PPP=2 один texel занимает два физических
пикселя, хотя docs canvas и README kit обещают «1:1 pixels».
Алгебраическое несоответствие подтверждено; native renderer не проверялся.

Инвариант: выбрать и явно соблюдать физический или логический масштаб.
Предпочтительный repair обещанного физического масштаба — paint вычисляет
UV из `rect.size * painter.pixels_per_point()` с finite/overflow защитой.
Существующий public `uv(rect)` не получает PPP: сохранить его point-семантику
для совместимости и добавить явный pixel-scale путь либо честно изменить
документацию. Не подменять обещание «pixels» словами «points» молча.

Cheapest oracle: одинаковый logical Rect и PNG при PPP 1/1.5/2 через Rig;
из фактических mesh positions/UV вычислить physical pixels per texel и
ожидать единицу. Это headless geometry evidence, не native DPI QA.

### T04 — валидный oversized PNG паникует при upload (S2)

`egui-theme/src/canvas.rs:33–37` возвращает `Result`, но после decode
без проверки размеров вызывает `ctx.load_texture`. В установленном egui
0.36.2 `context.rs:2399–2408` стоит debug_assert по `InputState.max_texture_side`,
после чего выполняется texture allocation. Поэтому валидный PNG больше
backend limit не превращается в описательную ошибку Canvas.

Инвариант: неподдерживаемая загрузка должна отказать до upload, не
публиковать заведомо неподдерживаемую текстуру и не паниковать в debug.
Локальный repair — сравнить decoded dimensions с текущим
`max_texture_side`, вернуть Err до `load_texture`. Это не заменяет политику
decoder memory: декодер и RGBA/ColorImage выделяют память до upload-check;
отдельный публичный лимит загрузки требует отдельного контракта.

Cheapest oracle: PNG 2×2 и Rig с `max_texture_side=1` (при необходимости
расширить общий Rig), ожидаемые Err и неизменное число texture allocations;
при limit=2 успешная загрузка. Все assertions выполнять после очистки
TexturesDelta, не ловить panic внутри её Drop.

### T05 — Close в трёх bridges не следует danger (S3, mapping)

`src/widgets.rs:180`, `:254`, `:292`: tab/window/modal bridge сохраняет
preset Close, вместо `palette.danger`; window unit около строки 754 даже
закрепляет RGB(220,90,90). Nested dock/prof наследует этот mapping.
Theme structs имеют настраиваемое `close`, поэтому это не невозможность
consumer override и не потеря данных. Но palette управляет chrome неполно:
замена одного danger уже меняет listing и TitleBar, а не остальные крестики.

Инвариант для предлагаемого единого mapping — chrome Close следует danger,
семантические token/category colors остаются preset. Repair: три явных
assignments `t.close = p.danger.to_color32()`, обновление прежнего теста и
документации про фиксированный workspace RGB. Это намеренное визуальное
изменение пресетов; должно быть отмечено в CHANGELOG, не названо no-op.

Cheapest oracle: custom danger, отличный от всех preset цветов; прямые
bridges и nested dock/prof должны выдавать тот же Close. Для фактического
paint достаточно одного shape-color oracle на каждую разновидность кнопки.

### T06 — preview rounding bridge возвращает infinity (S3, public numbers)

`src/widgets.rs:228`: `p.corner.max(4.0)` пропускает +∞ и огромные конечные
значения в `TabTheme.preview_rounding`. Текущий Tabs renderer отдельно
нормализует их (`preview_impl.rs:247`), поэтому это **не подтверждённая
ошибка paint**. Но public bridge output не нормализован и отличается от
`egui_theme::visuals`, где radius зажимается в `0..8` с u8 cast.

Repair: определить явный finite fallback/range bridge, используя sanitize;
сохранить обычный `max(4)` контракт. Oracle сравнивает обычный preset,
нулевой/отрицательный corner, NaN/±∞/MAX и итоговый finite preview field.
Не вводить глобальный radius=8 для Tabs без согласования существующего 255
renderer limit.

### T07 — описание texture name caching неверно (S4, docs)

`egui-theme/src/canvas.rs:31` утверждает, что egui кэширует текстуры по name.
`Context::load_texture` вызывает texture manager allocation каждый раз;
name — метка, не ключ дедупликации. ActiveTheme действительно сохраняет
TextureHandle и не перезагружает тот же pack, но это его собственный cache.
Repair только docs; дешёвый oracle — две одинаково названные загрузки имеют
разные TextureId, оба живы до Drop соответствующего handle.

## Что проверено без новых блокеров

- Палитра: `Rgba8` имеет конечные u8 каналы; lerp/mix зажимают t и дают
  NaN fallback; alpha/over и WCAG требуют явно непрозрачных/composited цветов.
  `readable_on` ограничен 65 шагами, документирует недостижимый threshold
  как возврат полюса; пустой список фонов имеет существующий unit oracle.
  Абсолютная AA гарантия для произвольной пользовательской палитры не заявляется.
- `apply`/`style_onto` меняют Visuals, сохраняют caller fonts/spacing/interaction;
  compact_spacing применяется явно. Palette.corner в Visuals не протекает
  NaN/∞ в geometry благодаря конечному u8 radius, хотя fallback следует
  унифицировать отдельно от bridge semantics.
- Registry: compile-time список, уникальные id четырёх паков, фиксированный
  dark→light порядок, `for_theme` имеет fallback на доступную светлоту.
  `default_pack`/restore без включённых паков паникует **по описанному
  контракту**; это не новый defect. Caller может использовать packs/by_id/for_theme.
- ThemePack equality по id намеренна и документирована. `switch` на тот же
  id — no-op; два custom pack с одинаковым id не обещаны как palette update.
- ActiveTheme: старый Canvas handle отпускается до новой загрузки; ошибка
  decode сохраняется, backdrop переходит к ground; реальная смена пересобирает
  WidgetThemes и запрашивает repaint, idle/same-pack не перезагружает PNG.
  Existing tests проверяют textures/free, styles, no-op и repaint; новая
  performance цифра на их основании не выводится.
- Все паки публикуют static palette/pack и canvas bytes только по фиче;
  default-features=false на pack→core не включает decoder неявно. Kit canvas
  использует weak `?/canvas` dependency edges; не включает отключённые packs.
  prof включает vtable/tabs, dock включает tabs/window; пустой WidgetThemes
  допустим без bridges. Полный feature matrix прошёл у root в итоговом gate.
- Все девять bridges прочитаны: hex/listing/graph/table/tabs/window/modal/
  prof/dock. Таблица и дерево используют общий TableTheme; meter роли
  назначены, nested темы собираются теми же мостами. Preset token/category
  цвета намеренно сохраняются. Existing contrast oracles проверяют текст,
  selection, CTA, modal buttons, drop/drag labels и prof roles.

Нет доказанного data-loss дефекта registry/switch/bridge lifecycle.
Canvas numerical/upload и DPI контракты прошли отдельный RED до production;
Package GREEN ThemeKit подтверждён: 49 pass / 0 fail / 0 ignored; итоговый workspace gate — PASS.
Decoder memory admission — дополнительная политика, не доказанный overflow
самого PNG decoder; native display/IME/Narrator остаются ручной QA.

## Итоговая приёмка

Координатор завершил полный `bash scripts/check.sh` с **exit 0**: all/default/no-default — **1989/1896/1890 passed**, **28/27/27 ignored**. Fmt, три Clippy `-D warnings`, rustdoc, полная ThemeKit feature matrix и Window persistence — PASS. Лог: `.git/dock-lite-audit/final-full-check.log`. Сводный отчёт: [WIDGET-QUALITY-2026-10-08.md](../../../docs/WIDGET-QUALITY-2026-10-08.md). Это headless/workspace проверка; перечисленные выше native QA ограничения сохраняются.
