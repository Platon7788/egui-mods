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
- 20 unit + 12 layout + 21 widget headless-тестов; демо `graph-demo`.
