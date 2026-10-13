# Условия DOCK-1 / HOST-1 для VectRE — 2026-10-11

## DOCK-1: отдельный разделитель

`egui_docking::{splitter, SplitterConfig, SplitterResponse}` доступен без
`DockState`, групп и лент вкладок. Владелец передаёт стабильный `Id`, ось,
`&mut size`, прямоугольник полосы, конфиг экземпляра и `DockTheme`.
Размер и ограничения — **логические px egui**, не физические пиксели дисплея.
Размер первой панели сохраняется при изменении окна; максимум рассчитывается
владельцем как `available - gap - minimum_of_second_panel`.
Если места не хватает (`max < min`), побеждает максимум контейнера.

- `resizable = true` явно включает мышь; `keyboard_splitters = true` — Tab,
  стрелки 10 px, Shift+стрелки 1 px, Home/End и AccessKit в px.
- `width`, `active_width`, `splitter_hit` разделяют видимую линию и захват.
  Цвета — `DockTheme::{splitter, splitter_hover, splitter_active}`.
- Двойной клик возвращает bounded `default_size`; отмена сохраняет последний
  применённый размер, завершает жест один раз и не возобновляет held drag.
- `changed` — размер изменился в кадре. `committed` — сохранить настройки
  после изменённого жеста, клавиши, AccessKit или сброса.
- Последняя координата Primary release применяется в текущем кадре.
  Secondary release не завершает Primary drag.
- Вызывать **до** раскладки соседей; затем строить их по новому `size`,
  оставляя зазор свободным от дочерних виджетов и ограничивая clip каждой панели.
  `egui::Panel::resizable` одновременно включать не следует: размером владеет
  один разделитель. Для фиксированной раскладки удобны `UiBuilder`/scope.
- Ни таймеров, ни repaint в покое, в том числе при фокусе клавиатуры.

Полный пример API — [README](../egui-docking/README.md#standalone-splitter-for-fixed-layouts).
Рабочее демо: `cargo run -p egui-docking --example fixed_splitter`.

`egui_theme_kit::widgets::splitter_colors(&palette) -> [Color32; 3]` доступен
даже с `default-features = false` и без `dock`. Правило:
`rest = readable_on(hair, [ground, surface, well], 3.0)`, `mix(rest, accent, 0.5)`, `accent`. `dock_theme` использует его же.
Для темы разделителя без остальных мостов достаточно присвоить этот массив
трём полям `DockTheme`.

## HOST-1: готовый хост и opt-in шрифты

WARP fallback, восстановление поверхности/устройства, повторная отправка
managed textures и событийный wake/sleep уже находятся в `egui-host` master.
Они не переписывались в этой задаче. Существующие тесты проверяют эскалацию
`SurfaceHealth`, бюджет восстановления, callback приложения и idle/wake.
Системный fallback из рабочих правок теперь входит в отдельную **opt-in**
фичу `system-fonts`. По умолчанию остаётся только `tray`.

```toml
[dependencies.egui-host]
path = "../egui-custom-mods/egui-host"
default-features = false
# Добавлять system-fonts только если приложение использует egui_host::fonts.
features = ["system-fonts"]
```

Без `system-fonts` нет модуля `fonts` и прямой зависимости host на `skrifa`.
Транзитивный `skrifa` другой версии у egui/epaint не относится к этому модулю.
Хост не загружает шрифты автоматически. Потребитель вызывает
`SystemFontFallbacks::load()` до окна/на worker и `.install(ctx)` после своих
основных/icon fonts; результат содержит точные пропуски контрольной строки.
Загрузка ограничена 24 МиБ/файл, 64 МиБ retained и 128 МиБ прочитанных данных.
Без пакета шрифтов нет panic/download. Покрытие Han/Kana/Hangul probe
не означает всего Unicode, shaping или готовности native IME.

## Проверка

- Программный адаптер (WARP) хранит полный кадр и растеризует только
  консервативную область изменения; в swapchain копируется полный результат.
  При callbacks, текстурах, смене количества фигур/клипов/ключа или
  неопределённых границах рисуется весь кадр; resize/invalidation/recovery
  освобождают кэш. Нужны `COPY_DST` поверхности и две дополнительные текстуры
  по 4 байта на пиксель. Аппаратный путь прямой. Нативный GPU oracle сверил
  частичные кадры с полной отрисовкой побайтно (DPI 1…4 со сменой масштаба).
- Headless тесты отдельного разделителя: оси, release, offset захвата, reset,
  cancellation, focus loss, disabled/invalid/clipped geometry, независимые
  IDs, клавиатура, AccessKit и idle. Общие цвета проверены с полностью
  отключёнными фичами theme-kit; host без default + `system-fonts` —
  ограничения загрузчика, отсутствие ложного CJK coverage, покрытие atlas.

Не воспроизводились: реальная аппаратная потеря GPU, RDP/смена адаптера,
Narrator, native DPI/IME. Изменения раскладки и хоста **в самом VectRE**
выполняются на его стороне.


## Требования современного хоста после сверки с VectRE

Подробный [аудит DPI/герцовки/latency/архитектуры](HOST-DISPLAY-AUDIT-2026-10-11.md).
Новый `chrome::title_bar_with_labels` принимает `ChromeLabels` для RU/EN или
любого языка приложения. Старый `title_bar` сохраняет русские defaults.
Focus pacing хоста следует монитору до 1000 Гц; фиксированный 60 FPS floor
VectRE при миграции переносить поверх него не следует. Background=100 мс
настраивается отдельно; частота публикации анализа не ограничивает drag/scroll.
