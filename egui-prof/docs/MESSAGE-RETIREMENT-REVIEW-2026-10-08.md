# Readonly review: accepted Messages ownership, 08.10.2026

## Подтверждённая граница, ещё без timing verdict

`messages.rs:540–541`: принятие worker MessageIndex присваивает новые rows и
MessageSnapshot поверх прежних. Старый snapshot уничтожается в UI. `messages.rs:109`
делает то же при invalidate; `state.rs:2046/2070` затем reset range jobs.
`range_jobs.rs:177` сбрасывает local ready при submit; `jobs.rs:201–209`
сбрасывает прежние pending/ready, `jobs.rs:260–280` отмена/close также Drop в caller.

Это не удержание зонной истории: `prof-core/capture/messages.rs:6–13/68–73`
содержит только сообщения, текст, имя и индекс потоков. Однако message text
имеет Spine<Arc<str>> (`capture/lane.rs:190–191`). После retention/source eviction
старый accepted/queued snapshot может стать последним владельцем старых страниц.
Тогда именно UI assignment/cancel/invalidate освобождает исторические страницы.
Количество страниц влияет на destructor work. Ни миллисекунды, ни необходимость
нового механизма по этому структурному доказательству не заявляются.

Изолированный last-owner Drop и реальный Rig accept были запланированы для UI-агента
в его последовательном Cargo/CPU слоте; итог выполненного pilot приведён ниже. Нельзя считать обычный Drop с живым
исходным Capture репрезентативным: он часто освобождает только ссылки.

## Наименьший кандидат, если измерение подтвердит frame cost

Повторно использовать существующий range worker и общий bounded retirement slot:
конкретный payload `RetiredMessages` = old rows + old MessageSnapshot + old query.
При принятии сначала mem::replace/take, потом передать owner в worker. Пока
retirement занят, не принимать и не производить новую Messages работу; одно
accepted состояние остаётся доступным, caller readiness отражает pending.
В UI остаётся максимум один deferred garbage bundle, без неограниченной очереди.

Одного replace-helper недостаточно для общего обещания off-UI Drop. Старые
local/mailbox ready результаты тоже нужно брать ownership helper-ом до submit,
как cancel_tree_take_ready, но сюда входят и pending MessageRequest snapshots.
Mailbox helper должен вернуть pending+ready, а не drop(pending) в caller.
Старый running после latest fence отбрасывается самим worker.

Source invalidate/reset требуется отдельный явный путь: сначала собрать accepted,
local/mailbox ready и pending owners в конечный bundle; не закрывать mailbox,
пока он нужен для disposal. Либо source reset сохраняет worker только до disposal,
либо bundle передаётся уже существующему replacement service. Повторная смена
источника не должна добавлять payload без bound/admission: после первого reset
старый accepted пуст, новые producers blocked до освобождения retirement. Обычный
close сейчас уничтожает pending/ready на caller и эту гарантию не выполняет.
Это требования к кандидату, а не реализованные свойства текущего кода.

## Остальное review

Lazy LocationColors хранит ID и RGBA, без Capture/Location/text владельцев.
Append-only сохраняет только посещённые цвета; same-length metadata replacement
и theme-key change их очищают. Отдельный known count не заставляет обходить имена.
Message BG filter/sort использует собственный immutable MessageSnapshot; exact
accepted query/sort и search-mask readiness отделены от запрошенных controls.
Table guard повторно сверяет sort после header, до clipboard emission.
IO load publication теперь share-promotes capture в worker, повторный clone
остаётся O(lanes/callsites) reference work, а не универсальным O(1). Его изменение
проверено собственным self-review. Root независимо проверил precancel/share/worker
Drop/postcancel/publication порядок и неизменность format/limits; дополнительного
correctness finding не нашёл. UI сообщил profiler LIB82 GREEN, включая IO regression;
полный workspace gate ещё не завершён.

## Scoped implementation review after UI measurement

UI-агент сообщил material actual acceptance cost для последнего владельца
20k сообщений по 64000 B (около 173 ms против ~1.8 ms при удержанном owner).
После этого реализован только accepted replacement путь: MessageGarbage
mem::replace забирает прежние rows/snapshot/query, TreeGarbage::Messages передаёт
его existing range worker. Оба producer/adoption гейтятся общим retirement slot;
один rejected bundle остаётся в MsgView.retired и повторно отправляется после wake.
Readonly review не нашёл нового ownership/liveness blocker этого scoped пути.
Controlled regression shared gate beta→gamma + worker ThreadId probe добавлен,
на момент первоначального review ещё не компилировался; итог ниже. Source invalidate, pending/
ready cancellation/reset и отказ публикации при смене source остаются отдельными
честными границами; implementation не является обещанием полного off-UI Drop.

Дополнительное existing status замечание: MsgView::pending учитывает applied
query/sort mismatch независимо от error. Terminal Output::Failed очищает pending
id, но при appliedA/requestedB pending-status может остаться true навсегда.
UI-агент применил error-aware mismatch status (реальные pending/retired/deferred
сохранены) и Task::Panic Rig regression: terminal error, прежние rows, отсутствие
implicit resubmit, explicit Retry. Readonly проверка нового условия согласована;
на момент этого замечания компиляция ожидала Core Cargo release. Автор review
runtime не менял; итог проверки ниже.

## Закрытие scoped review — 08.10.2026

UI profiler LIB: **84 passed, 4 ignored, GREEN**. Controlled shared retirement
gate beta→gamma с worker ThreadId probe прошёл. Task::Panic regression проверяет
terminal pending=false, прежний stale результат, отсутствие implicit resubmit и
явный Retry→успех. Реальный Retry проходит в окне высотой 90 px с выбранными
message details: notice strip отделён от table input, detail height ограничен
оставшейся body height. Root независимо проверил canonical boxed payload и
именованный context управления; новых correctness замечаний не обнаружено.

Pilot 20k сообщений × 64000 B, sole historical owner: actual UI acceptance
**173.38 ms до → 7.65 ms после**; освобождение переданного владельца завершалось
в worker (~93.8 ms). Это измерение конкретного accepted replacement, не обещание
whole-frame SLA/ускорения каждого профайлера и не утверждение нулевого UI work.
Старые pending/ready cancellation, source invalidate/reset остаются отдельными
признанными lifecycle границами; scoped fix не переписал mailbox actor.

Новые generic Tree/Table same-frame guards: actual Rig GREEN (Tree 1 test,
Table 2 tests), legacy Ctrl+A/Copy oracle сохранён. IO worker shared-publication
regression входит в прошедший profiler LIB; native reload/text/integrity/clone
sharing эквивалентность подтверждена. **Полный workspace gate и финальный native
viewer QA на момент этого закрытия ещё не завершены**, их результат сюда не
подставляется заранее.

## Следующее подтверждение — final gate/native, 08.10.2026

Полный mandatory `bash scripts/check.sh` фактически GREEN, exit 0:
ALL 2078/33ignored, DEFAULT1985/32, NONE1979/32; fmt/3strictClippy/rustdoc/
theme matrix/window persistence. Лог `E:/egui-prof-c-full-check-final.log`.
После gate rebuilt prof-viewer и пять isolated final native сценариев прошли
exit0 с пустым stderr, все PNG просмотрены. Подробности, workflow P2 Source CLI
и оставшиеся native manual границы — в
[`C06 validation`](../../prof-viewer/docs/c06-validation-2026-10-08.md).
Это закрывает прежний pending gate/native статус для проверенных fixtures;
не расширяет accepted-retirement guarantee на invalidate/pending/reset.
