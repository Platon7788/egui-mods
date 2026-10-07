## ADDED Requirements

### Requirement: Identity and lossless editing

- Drafts commit only to their validated source identity and original contents.
- Reorder resolves unique keys; replacement, ambiguity and permission changes return an interruption containing the draft.
- Editor admission is bounded: one active or one pending draft, with explicit refusal rather than overwrite.

### Requirement: Shared practical cells

- Both widgets render the same Meter and UTF-8 text-span APIs through shared paint/layout.
- Finite fractions/ranges clamp safely; unknown and invalid values have distinct visuals.
- Glyph fill, colors and text are configurable; copy/edit use canonical text.
- New cells generate no continuous idle repaint and invoke data callbacks only for visible cells.

### Requirement: Bounded reliable interaction

- Geometry remains finite for hostile public numbers; controls paint and interact inside their cell/body.
- Configurable outer corner radius is shared by table/tree; zero preserves square framing, and cut corners do not accept interaction or expose rectangular fills.
- Selection follows display order; cache invalidation covers semantic data, context and eviction changes.
- Primary release position authoritatively completes gestures; secondary release cannot commit a primary drag.
- Clipboard export has row, byte, callback and scan limits and refuses atomically.
- Ctrl-click toggles, Shift replaces a displayed interval, Ctrl+Shift adds that interval, and Ctrl+A replaces selection with the current view including offscreen rows. Collapsed/filter-hidden nodes are not implicitly selected or copied.
- Tree copy supports explicit Indented/Flat formats; both widgets support Visible/FirstVisible column policies.
- Tree sorting preserves the arena if a consumer comparator panics.

### Requirement: Verification

- Each task gets regression tests and review before closure; performance claims require paired measurements.
- Full workspace gate passes before final scoped commit/push, with foreign work preserved and target under 35 GiB.

### Requirement: Потоковый путь в этой сессии (S01–S09)

- Slice и borrowed TableSource используют один engine; ring renderer не
  материализует retained rows в кадре, certified identity — instance+sequence.
- Append/eviction автоматически применяются один раз ко всем UI intents;
  rejected admission сохраняет вход, удалённый edit возвращает draft.
- FIFO filter проверяет новый retained хвост, compaction амортизирована;
  sort/context/mask используют корректный fallback. Positional mask после
  eviction fail-closed до явного rebuild; собственный index-based drag отменён.
- Bounded ingress будит UI без input и не крутит idle. Limits по count не
  объявляются ограничениями размера T или времени callback/Drop.
- Tree retention opt-in, целые root subtrees, quota/protection preflight,
  instance-qualified report и reference-model consistency.
- S08 проверяет oracle до timing и full-path AB/BA/control с source/lock hashes;
  memory traffic, outstanding requested heap, RSS и native latency разделены.
- Все пункты входят в обязательный финал этой сессии, native GPU/DPI/IME и
  screen-reader QA остаётся явно отдельной проверкой, не считается headless.
