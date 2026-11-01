# Подключение egui-nav в Vailcore

Инструкция для команды Vailcore. Здесь описано, **что** нужно сделать; сама
интеграция идёт через процесс OpenSpec-изменений Vailcore (см. последний
раздел). Репозиторий Vailcore этим документом не меняется.

Состояние на этап 1: доступен `Sidebar` (режимы `Expanded` / `Mini` /
`Hidden`, группы, вложенные пункты, бейджи, закреплённый низ, сочетания
клавиш, клавиатура, AccessKit) и мост темы `egui_theme_kit::widgets::nav_theme`.
`Rail` и `Switcher` — следующие этапы. Рабочий пример — демо
`cargo run --release -p egui-nav --example nav-demo` в `egui-custom-mods`.

## 1. Поставка крейта

Vailcore берёт наши модули замороженным снимком (по `tools/prepare_mods.py`
на момент написания; перед работой перечитайте скрипт — он может измениться).

**Что делает `python tools/prepare_mods.py --freeze`** (из корня Vailcore):

- читает соседний репозиторий `../egui-custom-mods` и берёт список файлов
  командой `git ls-files --cached --others --exclude-standard`. Значит, в снимок
  попадают и **незакоммиченные** файлы (но не игнорируемые `.gitignore`);
- отбрасывает пути, где любой компонент начинается с точки или равен `target`,
  `local`, `__pycache__`, а также симлинки; останавливается с ошибкой на файлах
  больше 8 МиБ, на `.exe/.dll/.pdb/.pem/.key` и на файлах с сигнатурой закрытого
  ключа или `github_pat_`;
- **перезаписывает только** архив `vendor/egui-custom-mods.tar.gz` и манифест
  `vendor/mods-source.json` (хеши файлов, `HEAD` источника и `dirty_paths` —
  список незакоммиченных путей источника); сам источник не меняется;
- затем проверяет хеш архива и, **только если каталога
  `vendor/egui-custom-mods` ещё нет**, распаковывает его (через временный
  каталог); если каталог есть, он сверяется с манифестом поэтапно, и любое
  расхождение даёт ошибку вида `Frozen source changed: <файл>`.

Отсюда следствие: после `--freeze` с новым крейтом уже существующий
`vendor/egui-custom-mods` не обновится сам — скрипт упадёт на проверке (новые
файлы манифеста не найдены в каталоге либо изменились). Каталог нужно удалить
(он производный от архива) и запустить скрипт без `--freeze`
(`python tools/prepare_mods.py`): он проверит архив и распакует его заново. Не
уверен: нужен ли удалённому каталогу какой-то особый порядок в git Vailcore
(закоммичен ли он там); это решает владелец Vailcore.

Порядок шагов для владельца Vailcore:

1. Убедиться, что в `egui-custom-mods` закоммитовано всё нужное (иначе в
   снимок и манифест попадут случайные локальные файлы; смотрите `dirty_paths`).
2. `python tools/prepare_mods.py --freeze` — обновить архив и манифест.
3. Удалить `vendor/egui-custom-mods` и выполнить `python tools/prepare_mods.py`
   — распаковать и проверить хеши (ожидается `PASS`).
4. Обновить workspace Vailcore (пункты ниже) — `exclude`, зависимости, фичи.
5. Оформить и провести собственное OpenSpec-изменение Vailcore (раздел 6) и
   пройти его гейты.

Корневой `Cargo.toml` Vailcore надо дополнить вручную:

1. В `exclude` workspace добавить каталог крейта (так же записаны `egui-icons`,
   `egui-tabs` и остальные):

   ```toml
   "vendor/egui-custom-mods/egui-nav",
   ```

2. В `[workspace.dependencies]` добавить зависимость рядом с `egui-tabs`:

   ```toml
   egui-nav = { path = "vendor/egui-custom-mods/egui-nav", features = ["serde"] }
   ```

   `serde` нужен, если `NavState` сохраняется вместе с настройками окна.

3. У `egui-theme-kit` в том же списке дописать фичу `nav` к уже включённым
   (`night-rider`, `canvas`, `vtable`, `icons`, `window`, `tabs`, `dock`):

   ```toml
   egui-theme-kit = { path = "vendor/egui-custom-mods/Theme/egui-theme-kit", default-features = false, features = ["night-rider", "canvas", "vtable", "icons", "window", "tabs", "dock", "nav"] }
   ```

4. В `apps/vailcore-desktop/Cargo.toml` подключить: `egui-nav.workspace = true`.

Зависимости `egui-nav` — только `egui`, `egui-mods-core` и (за фичей) `serde`;
версии `egui` в снимке и в Vailcore должны совпадать (0.37). После правок —
обычный гейт Vailcore (`cargo check`, тесты, clippy).

## 2. Метрики Vailcore

В Vailcore верхняя панель — 24 pt, кнопки — 16 pt (`NAV_BAR_HEIGHT`,
`NAV_BUTTON_HEIGHT` в `apps/vailcore-desktop/src/ui/nav.rs`), значок кнопки
не больше 14–16 pt. У `egui-nav` глиф значка не больше 16 pt
(`Glyph::MAX_SIZE`), так что значки лежат в той же сетке. Рекомендуемые
переопределения стиля поверх моста темы:

```rust
let mut style = egui_theme_kit::widgets::nav_theme(&palette);
style.row_height = 24.0;   // строка как верхняя панель; по умолчанию 28
style.icon_size = 16.0;    // как кнопки верхней панели (потолок — 16)
style.indent = 12.0;       // сдвиг вложенного уровня
style.width = 208.0;       // развёрнутая панель
style.mini_width = 40.0;   // рейка: ось значков на 20 pt от края
style.header_height = 28.0;
```

Все числа `NavStyle` проходят через санитайзер (`NaN`, ∞, отрицательные и
`min > max` не ломают геометрию), поэтому ошибка в настройках не роняет
панель. Цвета мост берёт из активной палитры (`ThemePalette`) — отдельных
цветов навигации в Vailcore заводить не нужно; при смене темы
пересчитывайте `nav_theme` и передавайте новый стиль в `.style(..)`.

Значки берите из `egui-icons` (Vailcore уже его использует):

```rust
fn glyph(icon: egui_icons::Icon) -> egui_nav::Glyph {
    egui_nav::Glyph::new(icon.codepoint)
        .font(egui::FontId::new(egui_nav::Glyph::MAX_SIZE, egui_icons::Icon::family()))
}
```

## 3. Место в окне

Сейчас `Shell` (`apps/vailcore-desktop/src/ui.rs`) рисует верхнюю панель, затем
`CentralPanel` с отступом 8 pt, внутри которого `draw_body` выбирает страницу
по `Page::Home` / `Page::Session`. Панель навигации стоит **между верхней
панелью и центральной областью**: левая `Panel` объявляется до
`CentralPanel::default()`, чтобы центральная область получила остаток.

Типичная раскладка:

- Группы `Nav` — разделы приложения: «Главная» (`Page::Home`), «Сессия»
  (`Page::Session`) и их подпункты; действие `A` — `enum` команды/страницы
  (например, существующий `CommandId` или новый `NavAction`), `Clone + PartialEq`.
- Закреплённый низ (`Nav::pinned_bottom(Group::new(""))`) — настройки, учётные
  записи, консоль.
- Выбор пункта переводит `self.page`; обратная синхронизация (страницу сменили
  из кода или палитры) — `state.select(&nav.find(&action)?)`.
- `NavState` хранить в `Shell` рядом с `page`; при сохранении настроек —
  сериализовать (`serde`). Для локализуемых подписей **обязательно** давать
  пунктам `with_id(NavId::new("..."))` — иначе при смене языка выбор и
  раскрытие потеряются (id по умолчанию — путь подписей).

## 4. Ширина панели: обратная связь через `NavOutput::width`

Панель сама анимирует ширину между режимами и сообщает желаемую в
`NavOutput::width`. Приложение каждый кадр отдаёт её своей `Panel`. Рамка
панели — без отступов и обводки (`Frame::NONE`), иначе строки не займут всю
ширину, а зона `auto_hide` в режиме `Hidden` пропадёт под рамкой:

```rust
// поля Shell: nav_state: NavState, nav_width: f32 (внешняя ширина Panel)
let nav = self.build_nav();                       // дерево — данные, не колбэки
let sidebar = egui_nav::Sidebar::new("vailcore")
    .style(style)
    .header(egui_nav::Header::new("Vailcore").logo(glyph(ICON_HOME)))
    .collapsible(true);
let out = egui::Panel::left("vailcore_nav")
    .resizable(false)
    .exact_size(self.nav_width)                   // внешняя ширина, с рамкой
    .show_separator_line(false)
    .frame(egui::Frame::NONE.fill(style.bg))
    .show(ui, |ui| sidebar.show(ui, &nav, &mut self.nav_state))
    .inner;
self.nav_width = out.width;                       // обратная связь каждый кадр
if let Some(action) = out.action {
    self.run_nav_action(&action);                 // те же методы `Shell`, что у кнопок
}
```

Устоявшаяся ширина кадров не просит; при смене панель просит ровно один
кадр, так что простой остаётся без перерисовок.
`Sidebar` не владеет `Panel`: можно положить его и в `Panel::right`
(`.side(Side::Right)`), и в собственную область.

Опциональные свойства — все выключены по умолчанию: `.collapsible`,
`.resizable` (+ `.snap`), `.auto_hide`, `.tooltips_in_mini`; сочетания клавиш
пунктов (`Item::shortcut`) включены, но срабатывают только у пунктов, где их
задали. **Столкновения с палитрой:** `Ctrl+K` принадлежит палитре Vailcore,
сочетания пунктов выбирайте так, чтобы они не совпадали с командами
`Shell`. Если одно `Nav` показывают два вида, второму — `.shortcuts(false)`.

## 5. Палитра команд: `Nav::flatten()`

Палитра (`apps/vailcore-desktop/src/ui/palette.rs`) строит `Entry { id, group,
title, hint, unavailable }` из состояния. Пункты навигации в неё отдаются
плоским списком:

```rust
for item in nav.flatten() {
    let Some(action) = item.action else { continue };          // контейнеры пропускаем
    entries.push(Entry {
        id: CommandId::Nav(action.clone()),                    // новый вариант CommandId
        group: Msg::NavigationGroup,                           // новая строка i18n
        title: item.path[1..].join(" › "),                     // без заголовка группы
        hint: String::new(),
        unavailable: (!item.enabled).then_some(Msg::Unavailable),
    });
}
```

`flatten()` отдаёт видимые пункты (невидимый скрывает и детей) вместе с
путём подписей (`path[0]` — заголовок группы) и признаком `enabled`;
раскрытие не учитывается — пункт в свёрнутой ветке тоже доступен из палитры.
`run_command` для таких записей вызывает тот же `run_nav_action`, что и клик
в панели; отдельной логики у палитры нет.

## 6. Процесс: OpenSpec-изменение Vailcore

Интеграция — изменение поведения интерфейса Vailcore, поэтому она проходит
через **его** процесс (`openspec/changes/<id>/`), а не правкой «по месту». Этот
репозиторий изменение не создаёт. Что должно быть в нём:

- **proposal**: зачем (единая ось значков и режимы панели вместо ручной
  вёрстки разделов; согласование с метриками 24/16 pt), что меняется (новая
  панель навигации между верхней панелью и центральной областью, переход
  `Page` через `NavState`, пункты навигации в палитре), что не меняется (верхняя
  панель, док страницы `Session`, логика `Shell`).
- **specs** (требования и сценарии): навигация по клику, Enter/Space, стрелкам
  и сочетаниям; режим `Mini` оставляет значки на той же оси и открывает детей
  списком; `Hidden` не рисует ничего; в простое 0 запросов перерисовки;
  состояние (`NavState`) переживает перезапуск; смена языка не теряет выбор
  (явные `with_id`); недоступные пункты видны и не выбираются.
- **design**: подключение снимка (раздел 1), `NavAction` и сопоставление с
  `Page`/`CommandId`, хранение ширины/режима, пересчёт `nav_theme` при смене
  темы, раскладка `Panel` с обратной связью по ширине (раздел 4), места
  конфликтов клавиш.
- **tasks**: обновить снимок (`prepare_mods.py --freeze`), правки `Cargo.toml`
  (раздел 1), построение `Nav` и `NavAction`, подключение в `Shell`, элементы
  палитры, i18n-строки (RU/EN), тесты (клавиатура, выбор, палитра, простой без
  перерисовок), проверка в реальном окне (скриншоты `Expanded`/`Mini`, светлая
  и тёмная тема).
- **проверка**: гейты Vailcore и скриншоты реального окна; правила
  «визуальные правки проверяются скриншотом» действуют и там.
