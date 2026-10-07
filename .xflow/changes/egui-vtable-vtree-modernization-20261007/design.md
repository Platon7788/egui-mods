# Модернизация vtable/vtree

Эталон: исторический AUDIT-2026-10-07.md, baseline HEAD 57b927f,
17 RED probes/5 controls и полный GREEN workspace gate.
Correctness/reliability gates обязательны до performance ranking;
выигрыш в noise — tie. Shared layers используются обоими widgets;
единый generic engine не вводится без необходимости.

## Invariants

- Draft никогда не коммитится чужому/измененному объекту; interruption
  возвращает original/draft/reason. Один active либо pending, новые edits
  не перезаписывают их; явная отмена документирована.
- Arena-local NodeId квалифицируется instance для UI state; explicit remap
  сохраняется. Frozen drag сохраняет исходный instance/keys через rebuild.
- Индекс отражает semantic/context changes и eviction; view Shift выбирает
  display interval, retained hidden selection имеет явный visible anchor fallback.
- Primary release завершается один раз по Event.pos; secondary release
  отменяет без dropped (egui clears payload), focus/capability loss cancels.
- Scoped UI clip ограничивает paint и input, геометрия конечна; fonts и
  widths санитизируются, настоящая depth не теряется в u16.
- Meter unknown и invalid отличаются от known-zero, normalized valid
  values bounded; fill/glyph/labels/colored spans ограничены cell clip и
  количеством видимой работы. Нет анимаций/repaint в idle.
- Canonical cell() текст сохраняется для copy/edit/a11y; span ranges
  валидируются по UTF-8, malformed styling не удаляет исходный текст.
- Clipboard budgets ограничивают output и callbacks/scan; отказ явный,
  partial clipboard не публикуется. Consumer callback cost остается контрактом.
- Все theme colors configurable; palette mapping только ThemeKit.

## Ownership

- listing_reviewer: vtable widget/state/index/private editor + table tests.
- config_validation_review: vtree arena/state/widget/lib + tree tests.
- marks_boundary: vtable api/paint/layout/dnd/lib/shared cell helpers/tests.
- root: координация Cargo, resource copy после возврата source ownership,
  ThemeKit, demos/docs, benchmark/review/gates/clean/commit/push.

Аудит завершен, оба changes остаются unarchived. Чужие .codex config,
.xflow config/memory/upstream contract и VECTRE-FEEDBACK не staging blindly.

## Уточнение пользователя: ring/table/tree reference

Проверено по исходникам Dear-imgui: table owns ring и lookup renderer;
tree owns generational arena с opt-in root-subtree overflow eviction.
Первоначальный пробел закрывается в этой же сессии: общий borrowed TableSource,
StreamSource/FIFO delta, инкрементальный filter view, bounded wake transport
и opt-in root-subtree retention. Подробный обязательный S01–S09 план:
`egui-vtable/docs/STREAMING-PLAN-2026-10-07.md`. Safe VecDeque сохранён;
полная O(n) материализация используется только как measured oracle.
Final gate/consumer/paired measurements обязательны до commit/push.
