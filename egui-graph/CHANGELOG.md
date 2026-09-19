# Changelog

## 0.1.0 — 2026-09-19

Первая версия.

- Модель: `Graph<N>` (slab + генерационные id, версия), `Node<N>` с телом из спанов (`Body`),
  `Edge` с портами и семантикой (`Flow/True/False/Custom`).
- Раскладка `Layered`: компоненты, DFS-циклы, longest-path слои, dummy, barycenter + transpose,
  Brandes–Köpf, ортогональный роутинг по дорожкам, обратные рёбра во внешнем канале, петли,
  скругления, `Curved`/`Straight`, `Direction::LeftRight`; `Manual` с обходом препятствий.
- Виджет: камера (плавный zoom к курсору, `fit`, `focus_node` с анимацией), выделение
  (клик/Ctrl/Shift/рамка), перетаскивание узлов, пресеты ввода `Disassembler`/`Editor`, клавиатура,
  hover-подсветка инцидентных рёбер и ключей, приглушение, LOD, кэш галлей по bucket zoom,
  анимация перестроения, миникарта, tooltip (`GraphView::hint`), overlay статистики.
- Экспорт DOT и SVG; фича `listing` — адаптер `egui-listing`.
- Аудит (19.09.2026, 6 A / 17 B / 15 C) закрыт: culling слитых слоёв компонент, прерывание
  анимаций камеры, инерция pan, LRU галлей без thrash, id экземпляра графа, каналы обратных рёбер,
  устаревшие `NodeId`, галлеи только заголовков на LOD 1, отпечаток темы в кэше, стрелки одним mesh,
  кэш подписей, индекс рёбер по полосам, `auto_focus_steal`, `Drag::Minimap`, `fit_max_zoom`.
- 25 unit + 16 layout + 37 widget headless-тестов; демо `graph-demo`.
