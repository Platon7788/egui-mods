# Обратная связь от Vectcore (потребитель крейтов)

Живой список, как `VECTRE-FEEDBACK.md` / `E-NXT-FEEDBACK.md`: Vectcore (`../Vectcore`, лаунчер на egui-host,
`default-features = false`, фичи `tray, accesskit`; `egui-test-rig` в тестах) подключает крейты path-dep'ами.
Пункты с ☐ открыты, ☑ — закрыты.

## ⚠ egui-custom-mods перешли на egui 0.37 (2026-10-17, master `c772228`)

- ☑ *(закрыт 2026-10-17, Vectcore `e52ebc1`: egui 0.37, `default_fonts`, `Role`/`scope_id`; метрики 0.36
  закреплены в `theme.rs` — снимки 0.36 и 0.37 совпадают попиксельно)* **Нужно действие на стороне Vectcore.** egui-host и egui-test-rig берутся из рабочего дерева
  `../egui-custom-mods`, а master теперь на `egui`/`epaint`/`egui-winit`/`egui-wgpu` **0.37.0**. С `egui = "0.36"`
  в `Vectcore/Cargo.toml` граф получает две версии egui — `cargo tree --locked` уже отказывает, следующая
  сборка упадёт на несовпадении типов. Переход:
  1. `egui = "0.37"` в workspace (`winit 0.30`, `wgpu 30`, `accesskit_winit 0.34` — без изменений).
  2. **Шрифты:** `launcher-shell/src/theme.rs` начинает с `FontDefinitions::default()`. В egui 0.37 он пуст без
     фичи `default_fonts`, а egui-host у вас с `default-features = false`. Добавьте `"default_fonts"` в
     `features` egui-host (встроенные Ubuntu/Hack/emoji/иконки, как раньше), иначе без своих запасных шрифтов
     недостающие символы станут «тофу».
  3. Ломающие правки egui 0.37 — `egui-host/MIGRATION.md`, раздел «egui 0.37»: `Id::new` → `Id::unique`,
     `Ui::id`/`UiBuilder::id` → `scope_id`, `WidgetType` → `egui::Role` (`WidgetInfo::typ` → `role`), поле
     `MouseWheel::source`, `ScrollArea` `state.offset` → `clamped_offset()`, `request_screenshot(callback)`,
     `TextEdit::align`, `ClippedShape::new`.
  4. `request_repaint_after` больше не будит на кадр раньше; стиль egui просторнее (`interact_size.y` 20).
  Новое: `ctx.request_screenshot` работает под egui-host; `egui_host::fonts::install(ctx)` (фича
  `system-fonts`) — шрифты ОС по требованию; `Frame::detached` + `Frame::commands()` для тестов заголовка.
