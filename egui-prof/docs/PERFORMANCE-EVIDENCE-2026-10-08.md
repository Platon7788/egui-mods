# Проверка фонового поиска и владения Messages, 2026-10-08

Это диагностические измерения одного Windows debug/test запуска. Они не устанавливают SLA, предел RSS или универсальный предел времени UI. Настройки: `DEV_DEBUG=1`, `TEST_DEBUG=1`, `INCREMENTAL=0`, `BUILD_JOBS=4`; timing-запуски сериализованы. Обязательный полный workspace gate выполняется отдельно.

## Что действительно проверено

- `egui-prof` lib: **84 passed, 4 ignored** — `E:/egui-prof-c-message-retirement-final-lib.log`. Последняя узкая правка ограничивает высоту details оставшейся областью: actual Retry regression дополнительно GREEN в окне высотой 90 px — `E:/egui-prof-c-message-terminal-small-green.log`.
- Старое mismatch-only `Messages::pending` воспроизводимо FAILED после terminal worker error — `E:/egui-prof-c-message-terminal-red.log`. Исправление различает pending и terminal error, сохраняет прежний результат/stale и требует явного Retry. Actual Rig click выявил дополнительное перекрытие Retry таблицей; notice теперь занимает отдельную полосу. В тесте ошибка, отсутствие неявного resubmit, сохранение alpha и явный переход к beta проверены вместе.
- Shared retirement gate regression: занятый Tree retirement не допускает нового Messages dispatch/adoption, сохраняет один accepted owner; промежуточный запрос beta заменяется последним gamma, exact MessageRef и selection сохраняются. После освобождения запрос завершается без мыши; Drop probe подтверждает уничтожение старого accepted journal на worker.

## Фильтр сообщений: полный текст, готовый порядок

`E:/egui-prof-c-message-filter-worker-final.log`: 100 000 сообщений по 50 байт, точные результаты 100 000 для omega и 0 для missing. Измерены старый UI predicate path и новый worker path на одинаковом fixture; это decomposition, а не ABBA рейтинг скорости.

| Запрос | Старый UI filter | Worker compute | UI готового индекса |
|---|---:|---:|---:|
| omega | 531.38 ms | 498.57 ms | 3.8 µs |
| missing | 645.57 ms | 635.80 ms | 4.0 µs |

Последняя колонка измеряет `TableState::index` на подготовленных строках, а не весь rendered frame. Сортировка и фильтрация действительно вынесены из UI; очереди ограничены, raw text сохранён. Exact case-insensitive поиск поддерживает отмену, но его общий алгоритм `O(hay × needle)`, поэтому линейная CPU сложность не заявлена. Внутренний standard sort не прерывается посередине вызова.

## Last-owner после retention: принятое владение

`E:/egui-prof-c-message-retirement-pilot.log` до исправления: synthetic decoder fixture 20 000 сообщений × 64 000 байт, retention до одного сообщения. UI import без дополнительного владельца занял **173.38 ms**, с дополнительным — 1.83 ms. Это обнаруженная материальная проблема, а не предположение о RAM.

После исправления: `E:/egui-prof-c-message-retirement-worker-final.log`.

| Старый журнал | Дополнительный владелец | UI accept | Ожидание worker cleanup после accept | Отдельный Drop внешнего владельца |
|---|---|---:|---:|---:|
| 20k × 64 B | Да | 0.930 ms | 0.004 ms | 0.259 ms |
| 100k × 64 B | Да | 0.910 ms | <0.001 ms | 1.312 ms |
| 20k × 64 000 B | Да | 1.283 ms | 0.001 ms | 118.00 ms |
| 20k × 64 000 B | Нет | **7.647 ms** | **93.76 ms** | <0.001 ms |

Последний accepted owner и строки передаются existing range retirement worker. Общий gate сериализует замену и следующий dispatch/adoption; при отказе передачи caller сохраняет максимум один bundle. Замер ждёт quiescent, поэтому освобождение не скрыто в завершении процесса. Здесь 64 000 B — synthetic decoder payload; это не заявление о максимуме live producer или wire пакетов. Не выделялись 100k × 64k / 6 GiB, и не создавались 100 вкладок.

**Покрыт accepted-owner replacement.** Pending/ready cancellation, source reset и invalidation могут всё ещё уничтожать message projection на UI. Ни полный off-UI Drop всех путей, ни универсальные 2 ms этим не доказаны.

## Полный поиск: Shared источник, C и legacy

Финальные exact acceptance logs:

- C/focused: `E:/egui-prof-c-search-shared-focused-final.log` — GREEN, 47.16 s;
- legacy: `E:/egui-prof-c-search-shared-legacy-final.log` — GREEN, 59.56 s.

По 100 000 колсайтов с короткими именами и adversarial Unicode-именами около 3 KiB каждый. Источник опубликован через `Capture::snapshot()` **до timed UI**; reference oracle строит отдельный нормализованный массив вне UI. Кандидат проверяет как точное принятие mask, так и exact prepared-flat context. Более ранние counter-latency=None logs не являются доказательством принятия: focused navigation не запрашивает counter.

В C короткие имена: request ~1.3–4.9 ms; max followup ~1.5–25 ms; steady ~0.65–3.5 ms. Unicode: request ~1.36–43 ms; max followup до **292 ms**; steady до **30 ms**. Холодная нормализация ~385 MB текста заняла ~20.9 s до accepted mask и выполнялась на worker; последующие exact mask/flat в пределах ~0.08–0.45 s в этом запуске.

Legacy короткие имена: request ~4.7–5.4 ms, max followup ~9.9–27.3 ms, steady ~1.5–2.4 ms. Unicode холодное принятие mask/flat ~32.7 s; отдельные followup frames также превышают frame budget. Сравнение двух независимых запусков не является точным speed ranking C против legacy.

Следовательно, выделенный generic prepared request/import критерий и корректность snapshot/visibility проходят, но **полный frame не ограничен 2 ms**. Debug frame wall time включает UI work, конкуренцию с worker и текущие model swaps. Измеренные хвосты не названы максимальной производительностью всего профайлера.

## Сохраняющиеся границы владения

- Raw `LocationSnapshot` удерживает `Arc<Vec<Location>>` во время cold normalization; append при таком владельце может вызвать полный producer COW строк. Worker cancel/progress сохраняет append-only префикс, но SLA на поток новых definitions не установлен.
- Superseded pending raw definitions могут оказаться последним владельцем на UI при mailbox replacement/cancel.
- Cold/late replacement и lifecycle cache invalidation имеют линейные участки; lazy colors удаляет полный upfront FNV проход, но одно видимое очень длинное имя всё ещё имеет цену hashing.
- Прямой public `prof_view(&OwnedCapture)` сохраняет дорогой owned clone; Live и ProfIo load публикуют Shared на worker. Это явная граница интегратора, а не молчаливое обещание дешёвого clone.
- Latest-wins bounded slots ограничивают количество payload, но не их байты или общий RSS.
