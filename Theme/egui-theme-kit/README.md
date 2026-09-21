# egui-theme-kit

Умбрелла над темами `egui-custom-mods`: реестр паков для рантайма, мосты
«палитра → тема виджета» и опциональный безрамочный chrome. Всё включается
фичами — платите только за то, что используете.

## Зачем отдельный крейт

```
egui-theme            ядро: Rgba8, ThemePalette, ThemePack, visuals/apply, Canvas
   ↑          ↑          ↑
NightRider  DarkOutlet  DayRider          паки: PALETTE, PACK, CANVAS_PNG, apply()
   ↑          ↑          ↑
            egui-theme-kit                реестр + мосты + chrome
   ↑
приложение (VectRE, демо)
```

- Ядро не может зависеть от паков — получился бы цикл.
- Виджетные крейты (`egui-hex`, `egui-listing`, `egui-graph`, `egui-vtable`,
  `egui-tabs`) намеренно ничего не знают про темы: их `*Theme` заполняет
  потребитель. Kit — единственное место, где эти три мира встречаются.
- Мосты — свободные функции, а не `impl From`: и палитра, и `HexTheme` для kit
  чужие типы (orphan rule).

## Реестр паков

```rust
// В настройках хранится строковый id, а не enum из трёх вариантов.
let pack = egui_theme_kit::by_id(&settings.theme_id)
    .unwrap_or_else(egui_theme_kit::default_pack);
pack.apply(ctx);

// Переключатель тем — из списка, без match по крейтам:
for p in egui_theme_kit::packs() {
    if ui.selectable_label(p.id == pack.id, p.name).clicked() {
        pack = p;
        pack.apply(ctx);
    }
}

// Следовать системной теме:
let pack = egui_theme_kit::for_theme(ctx.theme()).unwrap_or_else(egui_theme_kit::default_pack);
```

## Мосты в виджеты

```rust
use egui_theme_kit::widgets;

let p = &pack.palette;
let hex_theme     = widgets::hex_theme(p);      // фича "hex"
let listing_theme = widgets::listing_theme(p);  // фича "listing"
let graph_theme   = widgets::graph_theme(p);    // фича "graph"
let table_theme   = widgets::table_theme(p);    // фича "vtable" (vtable и vtree)
let tab_theme     = widgets::tab_theme(p);      // фича "tabs"
```

Принцип: **палитра управляет хромом** (фон, текст, линии, выделение, акцент),
**пресет крейта — семантикой** (цвета токенов листинга, категорий байтов, видов
рёбер графа). Мост берёт `*Theme::dark()`/`light()` по `palette.is_dark` и
переопределяет только структурные цвета — смысловые остаются согласованными.

## Фоновый канвас

```rust
let canvas = egui_theme_kit::Canvas::from_pack(ctx, pack).transpose()?;
if let Some(c) = &canvas {
    c.paint(ui.painter(), ui.max_rect()); // 1:1 пиксели, LINEAR_REPEAT
}
```

## Chrome (borderless) — пресет, а не слой

Тема — данные, безрамочное окно — поведение и платформа. Кому нужны только
цвета, фичу `chrome` не включает и не тянет реализацию окна.

```rust
// main:
let opts = eframe::NativeOptions {
    viewport: egui_theme_kit::chrome::viewport(egui::ViewportBuilder::default())
        .with_inner_size([1280.0, 800.0]),
    ..Default::default()
};

// в кадре:
let r = chrome::title_bar(ui, &pack.palette, &chrome::TitleBar::new("VectRE"));
if r.close_clicked {
    // закрытие — решение приложения (несохранённое, подтверждение)
}
```

Перетаскивание (`ViewportCommand::StartDrag`), двойной клик — разворот,
кнопки свернуть/развернуть/закрыть. Закрытие только сообщается, всё остальное
выполняется сразу.

## Фичи

| Фича | Что включает |
|---|---|
| `packs` *(по умолч.)* | `night-rider` + `dark-outlet` + `day-rider` |
| `night-rider` / `dark-outlet` / `day-rider` | отдельный пак |
| `canvas` *(по умолч.)* | `Canvas` (декод PNG + тайлинг) |
| `hex` / `listing` / `graph` / `vtable` / `tabs` | мост в тему виджета |
| `widgets` | все мосты сразу |
| `chrome` | безрамочный заголовок |

```toml
# только палитры:
egui-theme-kit = { path = "../egui-custom-mods/Theme/egui-theme-kit", default-features = false, features = ["packs"] }
# всё:
egui-theme-kit = { path = "../egui-custom-mods/Theme/egui-theme-kit", features = ["widgets", "chrome"] }
```

## Демо

```
cargo run -p egui-theme-kit --example theme-kit-demo --features packs,canvas,chrome,widgets --release
```

Безрамочное окно, переключение паков в рантайме, вкладки и `egui-hex` в цветах
выбранной темы. Снимок изнутри приложения:
`THEME_DEMO_SHOT=<png> THEME_DEMO_PACK=night-rider|dark-outlet|day-rider`.

## Тесты

```
cargo test -p egui-theme-kit --features widgets,chrome
```

Реестр (уникальные kebab-case id, тёмный/светлый, `for_theme`), мосты (хром из
палитры, семантика из пресета, различимость состояний), chrome (borderless
viewport, клики по кнопкам, `StartDrag` только по пустому месту, закрытие не
исполняется само).
