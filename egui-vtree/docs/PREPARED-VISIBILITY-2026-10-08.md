# Проверка prepared visibility, 2026-10-08

Решение применяет [reframing-hard-problems](C:/Users/Platon/.claude/skills/reframing-hard-problems/SKILL.md)
и selecting.md. Общая заранее зафиксированная reference находится в
[RESOURCE-REFRAME](../../egui-prof/docs/RESOURCE-REFRAME-2026-10-08.md).

## Reference до замеров

Инвариант: exact строки/глубины/эффективные expanded/expandable совпадают с
независимым итеративным oracle; stale/cancel не изменяет принятый cache.
Default synchronous DFS и worker используют один канонический FlatCache;
независимый тестовый oracle строит отдельное множество предков совпадений.

Входы: flat/nested/chain 100k; plain/no hits/all/every third/deepest leaf;
stable ties, mask Arc замена, slot reuse и filtered collapse K=0/1/100k.
Проверки stale: arena identity/topology/data/expansion/filter/mask/sort,
external sort, collapse, invalidate_view, source и context revision.

Цель 2 ms относится к request/import после подготовки топологии в текущем
измеряемом окружении. Cold clone O(N), целый Rig кадр, worker latency и RSS
учитываются отдельно; универсального SLA эта цель не задаёт. Подмена арены
может очистить O(selection/draft), pruning после topology change тоже отдельный
consumer cost. Флаги K100k не доказывают цену выделения K100k.

## Кандидаты и provisional выбор

| Кандидат | Gate / причина |
|---|---|
| Синхронный cached DFS | Exact oracle сохранён; линейная работа changed-frame остаётся в UI |
| Только worker mask | Не убирает flatten/sort из UI |
| Worker mask + sealed prepared flat | Реализуется; exact stamps, private snapshot, whole-cache retirement |
| Bounded UI stepper | Резерв, если worker snapshot RAM/import gate провалится |

Асимметрия задачи: snapshot топологии можно сделать один раз, query-controls
меняются часто. COW страницы генерационных флагов позволяют разделить эти
состояния. Идеальный transfer — O(1) владение полной FlatCache, включая scratch,
без повторного DFS и большого Drop в интерактивном кадре. Shared canonical DFS
уменьшает риск расхождения filtered/plain семантики.

Strong runner-up stepper не требует второй topology copy. Его преимущество
станет решающим при неприемлемом snapshot RAM, но сортировка больших братьев
требует дополнительных continuation-фаз. Этот механизм сейчас не реализован.

## Реальные границы

- PreparedTree создаётся O(N) clone узлов/children/данных; затем clone только Arc.
- Flags request — Arc; toggle общей версии копирует одну 256-slot страницу и
  корень O(pages). Clear последнего owner может освободить все страницы.
- Filter Arc создаётся на actual set_filter, freshness не аллоцирует его заново.
- Cancellation между узлами/фазами и до/после stable sibling sort; один sort
  не прерывается внутри. Comparator и immutable context — контракт потребителя.
- Import возвращает весь старый cache/key owner. Очередь bounded retirement
  принадлежит интеграции, generic crate не создаёт свои потоки.
- Bare slot mask остаётся caller-owned: после topology/slot reuse её обновляет
  владелец; stamps защищают запрос/результат, не угадывают смысл старой маски.
- Source/context ревизии точные, не XOR/hash/address. Interior mutable данные
  должны оставаться неизменяемыми во время worker, новая семантика bump ревизию.

Reference зафиксирован до замеров. Проверка 08.10.2026: debug/unoptimized,
один Windows host, 100k flat/nested/chain; plain/no/all/everythird/deep leaf,
независимый oracle и четыре interleaved пары sync/worker на каждый сценарий.
Полный лог: `E:/egui-prof-c-qa/vtree-100k-pilot.log` (12.57 s, GREEN).
Snapshot 11.5/12.0/44.0 ms; request ≤9.9 µs, adopt ≤23.2 µs.
K0/1/100k: shared toggle ≤53.2 µs, filter clear ≤9.7 µs,
last-owner flags clear ≤86.5 µs. Это проходят локальный request/import gate,
а не whole-frame/RSS/CPU speedup: worker DFS остаётся десятками ms и paired
замеры не показывают обязательного ускорения алгоритма. Полный profiler Rig,
worker cancellation latency и память требуют отдельной проверки интеграции.

Pending rows рисуются в принятой интерпретации: generic stale controls блокируют
collapse/select/edit/key/copy/DnD, header sort проверяется в том же кадре.
Wheel/scrollbar безопасны. Внешние pending source/context/query владелец обязан
запретить через `set_prepared_interactions_ready(false)`; generic сам их не видит.
Slot reuse проверен генерациями Flags; bare mask остаётся caller-owned.
Strict Clippy all-targets/all-features и focused pending Rig GREEN.

Also: live/file/external модели и default/prepared consumers обслужены через
caller source/context; plain/filtered/clear/pending/stale/cancel/empty/slotreuse
различаются; worker threading/RSS budgets остаются контрактом интеграции |
Frame change: перенос exact visibility из UI с единственной topology copy —
provisional, изменится при провале oracle/import/control-cost/RAM gate.
