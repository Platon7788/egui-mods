# egui-hex: аудит и модернизация 2026-10-08

## Статус проверки

Документ фиксирует наблюдавшиеся результаты, а не обещание завершённости.
Cargo запускает основной агент централизованно. Финальный
`cargo test -p egui-hex --all-features` завершён: **197 PASS, 1 ignored doctest,
0 failures** (`.git/hex-modernization/final-green.log`). Pointer focus,
read-race, F3 и legacy workflow прошли. Полный `bash scripts/check.sh` также
**PASS**: all/default/no-default — 1989/1896/1890 passed и 28/27/27 ignored;
fmt, три Clippy `-D warnings`, rustdoc, ThemeKit matrix и Window persistence
прошли. Лог: `.git/dock-lite-audit/final-full-check.log`;
[общий отчёт](../../docs/WIDGET-QUALITY-2026-10-08.md).

| Этап | Подтверждённый RED | Подтверждённый GREEN | Последний кандидат |
|---|---|---|---|
| H01: origin draft, отзыв прав, ReadOnly undo/redo | 5 runtime failures | 5/5, финальный package GREEN | read-race также проверен |
| H02: native Copy, focus, overlays, release | 1 pass / 6 runtime failures | 7/7, финальный package GREEN | последующие F3/focus проверки пройдены |
| H03: bounded search, overflow, модель | 1 pass / 3 runtime failures | 6/6 после дополнительных boundary/ledger tests | без изменения search production после этого GREEN |
| H01 followup: публикация версии внутри read | 1 runtime failure | GREEN в последующем crate run | optimistic guard и статус чтения |
| H02 followup: F3 чужого редактора | 1 runtime failure | финальный package GREEN | exact Area ownership проверен |
| H03 followup: backward около u64::MAX | baseline 1/1 pass | baseline 1/1 | гипотеза опровергнута, production не менялся |
| H04: malformed Region и unwind групп | 3 runtime failures | 3/3 | saturating len и safe RAII cleanup |
| Подтверждение raced AB/navigation | дополнительные 2 Rig oracle | GREEN в последующем crate run | committed overlay/undo и оба нибла сохранены |
| Pointer-submit chrome focus | 1 runtime failure | финальный package GREEN | explicit Run Response focus проверен |

Артефакты промежуточных локальных запусков основного агента:
`.git/hex-modernization/`. Это рабочие логи, не поставляемый доказательный
архив. Package all-features и обязательный workspace gate проверены. Это
не отменяет описанных ниже native/источниковых и ресурсных границ доказательств.

Основные воспроизводимые команды:

```text
cargo test -p egui-hex --test h01_edit_provenance -- --nocapture
cargo test -p egui-hex --test h02_input_ownership -- --nocapture
cargo test -p egui-hex --test h03_search_bounds -- --nocapture
cargo test -p egui-hex --all-features
bash scripts/check.sh
```

## Draft, источник и права

Неподтверждённый ввод больше не является одним ниблом без происхождения.
`HexEditDraft` содержит offset, source len/base/version, high_nibble,
previous_byte, read_status и необязательный low_nibble. Последний сохраняет
второй введённый нибл, если подтверждение полного байта прервало raced чтение.

`HexState::edit_draft()` позволяет приложению сохранить draft до собственных
операций сброса/смены модели. `HexEvents::interrupted_edits` отдаёт записи
прерываний один раз в кадре, без внутренней неограниченной очереди. Приложение
обязано забрать и сохранить нужные записи; автоматического восстановления
или переноса на другой источник нет. Причины: SourceChanged,
PermissionRevoked, TargetChanged.

`DraftReadStatus::Stable` с previous_byte=None означает обычную дырку.
`Raced` означает неизвестное предыдущее значение из-за смены metadata при
чтении. Эти состояния не смешиваются. Optimistic проверки сравнивают
len/base/version до и после чтения и перед мутацией patches/undo. При
обнаруженном race старый draft возвращается владельцу; partial splice не
выполняется, retry или блокировка источника не вводятся. Отдельный pure
transaction oracle проверяет сохранность уже committed overlay и стека undo
при публикации внутри чтения originals; oracle прошёл последующий crate run.

ReadOnly и неправимый data radix/unit прекращают UI edit-сессию без скрытого
коммита draft. UI undo/redo в ReadOnly не меняют patches. Программные write,
undo, redo остаются операциями приложения, а не автоматически ограничиваются
конфигом отдельного отображения.

Версия должна отражать изменения данных. Разные объекты с одинаковыми
len/base/version автоматически не различаются: приложение разделяет их
HexState или выполняет свой переход модели. Optimistic проверки не дают
атомарный snapshot всей внешней памяти и не исключают публикацию после
последней проверки. Для согласованного чтения живой памяти адаптер должен
обеспечить snapshot/appropriate versioning. Не утверждается, что consumer
VectRE с immutable ReadOnly ImageBytes имел эти проблемы редактирования.

## Владение вводом

Native Event::Copy работает без Key C/modifiers и объединяется с keyboard
binding в одну выдачу. Custom KeyMap сохраняется. Native blur, disabled UI и
modal-blocked основной слой не применяют keyboard/pointer/wheel/zoom input.
Сохранённый widget focus не трактуется как разрешение на ввод без OS focus.

Enter goto/search проверяет фокус TextEdit до его lost_focus: глобальный Enter
после передачи фокуса чужому полю больше не подтверждает запрос. Modified и
repeat Escape не потребляются как plain close. F3/Shift+F3 последнего
кандидата принадлежат search editor, проверяют fresh input и потребляются;
Ctrl/Alt/Command chords и события чужого редактора остаются внешнему владельцу.
Полная legacy проверка выявила слишком узкую query-only проверку F3 после
Enter-submit: TextEdit сдавал фокус и дальнейшая навигация прекращалась.
Кандидат восстанавливает editor focus после собственного Enter и принимает
chrome focus только при точном совпадении response.layer_id с конкретным
search Area. Глобальное отсутствие text-edit focus не является разрешением.
Положительный pointer-submit/chrome-focus oracle добавлен.
Legacy Enter→F3 workflow затем подтверждён GREEN. Pointer-submit oracle
подтвердил отдельный runtime RED: обычная Button не запрашивает focus.
Последний кандидат запрашивает focus именно actual Run Response при click,
сохраняя editor focus для owned Enter и не разрешая чужой слой. Повторный
GREEN pointer-submit и всего Hex подтверждён финальным package run.

Owned drag использует финальную primary release-позицию перед завершением
drag, поэтому последний участок выделения не теряется. Rig oracle сначала
проверяет реально установленный ownership на промежуточной позиции.

Эти headless проверки не заменяют native Windows DPI/IME/clipboard integration
и пользовательские accessibility проверки.

## Поиск: ресурсы и корректность

`MAX_SEARCH_CHUNK_BYTES` — 1 МиБ; requested chunk зажимается в 4 КиБ–1 МиБ.
`MAX_SEARCH_PATTERN_BYTES` — 64 КиБ, включительно. Больший образец и несовпадение
длин публичных Pattern.bytes/mask завершают SearchJob с явным `error()`;
ошибка отображается также через SearchState.error. Образец не усекается,
ошибочная задача источник не читает. Парсеры не собирают неограниченные
промежуточные копии hex-токенов или encoded текста.

Основной чанк чтения ограничен 1 МиБ плюс overlap до 65 535 байт. Это граница
read scratch, а не полного RSS: valid map, временные найденные позиции,
retained results, исходный query, patches и app-owned payload имеют собственную
стоимость. Result cap ограничивает сохраняемые результаты; после cap total
продолжает считать все совпадения. Cap=0 не означает остановку поиска.

Бюджет времени cooperative. Проверки выполняются между ограниченными шагами
и внутри обхода дырок; callback HexSource::read и один scan нельзя прервать.
Deadline использует checked arithmetic; один step ограничивает requested
budget одной секундой, включая Duration::MAX. Нулевой бюджет всё равно
обеспечивает progress. Не обещается hard deadline, native responsiveness,
фиксированный throughput или отсутствие allocator/OS latency.

Независимая windows-модель сравнивает forward/backward, cap, first_only,
cross-chunk совпадения, total и завершение с нулевым бюджетом. Ledger oracle
проверяет максимальный read request и отсутствие чтения invalid terminal job.
Backward u64::MAX oracle подтвердил invariant hi<=end-overlap, поэтому
подозревавшееся сложение hi+overlap уже корректно и лишней правки нет.

## Дополнительный RO-аудит

Просмотрены clipboard, source hole traversal, undo ownership/grouping,
regions и numeric config. В этом проходе не найдено новых подтверждённых
дефектов обхода дырок или нормализации публичных floating config. Source read
обязан соблюдать контракт leading readable bytes; внешний snapshot остаётся
ответственностью приложения. CopyFormat::Text — отображение текста с заменой
невалидных символов; для сохранения всех байт используются hex/base64 форматы.

Два дополнительных замечания подтверждены тремя runtime RED и исправлены
после разрешения основного агента; все три regression oracle прошли GREEN:

- Region имеет публичные start/end; после ручного end<start метод len()
  использует вычитание с panic/wrap, хотя is_empty уже признаёт такой диапазон
  пустым. Внесён saturating_sub, согласованный с empty contract.
- HexState::with_undo_group не закрывает собственную группу при unwind из
  callback. После catch_unwind следующие правки могут неожиданно объединяться,
  а trim группы откладывается. Предложен RED на сохранность committed правок,
  закрытие группы и независимость следующей undo записи, включая вложенный
  unwind. Safe RAII закрывает ровно свой уровень; rollback не выполняется.

Два дополнительных actual Rig unit-oracle проверяют publication внутри
подтверждения AB и navigation-коммита A: unchanged committed overlay/undo,
Raced с unknown previous_byte, сохранность high/low ниблов, exactly-once
event. Оба прошли финальный crate run вместе с legacy suite и pointer-focus
поправкой. Общий workspace gate затем также прошёл; pending проверок этого
изменения в рамках обязательного gate нет.
