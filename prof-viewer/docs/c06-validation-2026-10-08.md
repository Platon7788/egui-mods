# C06: проверка файлового сервиса и жизненного цикла, 2026-10-08

Работа выполнена в изолированном E:/egui-prof-c-worktrees/egui-custom-mods.
Этот отчёт относится к C06 и промежуточной native-проверке. Общий финальный
workspace gate и окончательные снимки после правок UI учитываются отдельно.

## Доказательство исправления гонки

Управляемый двумя каналами тест concurrent_atomic_writers_never_share_the_temporary_file
на прежнем helper с общим `.part` воспроизвёл повреждение: первая завершившаяся
запись дала `capture-B`, хотя её тело записало `capture-A`. После перехода на
уникальный create_new tempfile core тот же тест проходит. Неудачная запись и
отмена до commit сохраняют прежний читаемый файл; temp другого запроса не удаляется.

## Выполненные изменения

- ProfIo: два worker по умолчанию, восемь принятых операций вместе с готовыми
  незабранными итогами; ограниченная очередь и явный WouldBlock при заполнении
  либо занятом назначении. Есть отмена по ticket и ограниченное чтение/разбор.
- Viewer: только последний принятый запрос базы применим; ошибка этого запроса
  сохраняет прежнюю базу. Устаревшая готовая модель и заменённая база освобождаются
  в одном элементе очереди worker, вне UI. Журнал удерживает 32 сообщения.
- Настройки: один worker, одна последняя pending-ревизия; fsync/rename вне кадра.
  Чтение/запись ограничены 1 МиБ; нечитаемый старый файл получает уникальный backup.
- Вкладки, disconnect/inbox и receive join освобождаются одной ограниченной
  очередью. Saturation сохраняет владельца и предлагает повторить действие.
- Normal exit: run_and_return явно включён; после возврата eframe main ждёт
  принятые настройки/save/export и финальное освобождение. Загрузки отменяются
  кооперативно. Поздние ошибки отправляются в stderr без паники при ошибке stderr.
  Принудительное завершение процесса этой гарантии не предоставляет.

## Проверки

Использован общий target E:/egui-prof-c-target, DEV_DEBUG=1, TEST_DEBUG=1,
INCREMENTAL=0, BUILD_JOBS=4.

| Команда | Результат |
|---|---|
| cargo test -p egui-prof io::tests --lib | 8 passed |
| cargo test -p prof-viewer --bin prof-viewer | 32 passed после bounded-header проверки |
| cargo test -p egui-prof --test strings | 5 passed после нового tooltip |
| cargo clippy -p egui-prof -p prof-viewer --all-targets --all-features -- -D warnings | passed после bounded/lazy tooltip изменений |
| cargo build -p prof-viewer | passed |
| rustfmt + git diff --check для собственных файлов | passed |

Новые управляемые тесты проверяют admission с ready, отмену queued работы,
сохранность старого capture, oversize/panic terminal results, освобождение готовых
payload вне вызывающего потока, coalescing настроек и сохранность backup,
latest-failed baseline, освобождение заменённой базы, журнал mixed-result delivery.
Отдельно проверены shutdown принятой записи, последней pending-ревизии настроек
и финального release-пакета. Независимое ревью root/UI не нашло материального
нового deadlock/data-loss в этих shutdown путях.

## Промежуточная native-проверка

Все 12 изолированных запусков вышли с code 0, stderr пуст. Settings/cache/lobby
отделены от пользовательских; курсор и другие приложения не менялись. PNG
1440×900 просмотрены через view_image, перекрытий или обрезанных обязательных
контролов в этих fixture не обнаружено.

- EN/RU: timeline, statistics, memory, source без выбранного объекта.
- EN: файл с сохранённой потерей (warning виден), пустой файл.
- EN/RU: source с выбранным стеком из golden v1_2_callstacks.prof — таблицы
  стека, raw-адреса и честное объяснение отсутствующих символов/исходника.

Синтетический fixture: 120 кадров, 6600 зон, события памяти; gap fixture: 6598 зон.
Артефакты в E:/egui-prof-c-qa. Это снимки до финального расширения карточки
источника/исправления начального question mapping, а не окончательный UI baseline.

Native-проверка выявила и передала root два замечания: expert tool Memory при
старте не согласовывал вопрос Execution time; пустой FILE предлагал включить
инструментирование. Source без PDB не доказывает работу полноценной символизации,
IDE-переходов, IME/DPI и живого SHM-сценария. Эти границы не подменены PNG.

## Контракт удалённых команд

CONTROL CallsiteState — намеренная сохраняющаяся настройка инструментируемого
процесса. Автоматического rollback при BYE протокол не обещает. EN/RU tooltip
контекстных recording-кнопок и README теперь явно различают эту настройку,
паузу приёма и локальные ограниченные guards собственного учёта viewer.

Последняя собственная проверка добавляет high-Unicode header regression: 300 000 байт
входного текста не увеличивают высоту шапки сверх 160px при 620×480;
реальный контекстный CopyText возвращает весь исходный текст. Обычные кадры
не форматируют module tooltip; preview ограничен 2 КиБ, именами и BuildId
префиксами, а все module details форматируются только по явному копированию.

## Финальный native QA после обязательного gate — 08.10.2026

`bash scripts/check.sh` завершён GREEN: ALL 2078 passed / 33 ignored,
DEFAULT 1985 / 32, NONE 1979 / 32; fmt, три strict Clippy, rustdoc, theme matrix
и window persistence прошли. Лог: `E:/egui-prof-c-full-check-final.log`.
Viewer пересобран после gate из frozen E runtime, включая final panel visibility
guard. `E:/egui-prof-c-qa/native-final-build.log`: build exit 0, 48.45 s,
shared target/dev/test debug1/incremental0/jobs4. Target до/после: 0.84/1.77 GiB,
clean по порогу 25 GiB не требовался.

Все пять final запусков — exit 0, stdout/stderr пуст; нормальное закрытие
сcreenshot завершило shutdown drain. Скрипт `E:/egui-prof-c-qa/native-final.ps1`,
результаты `native-final-run.log`. У каждого свой --lobby GUID, isolated settings
EN/RU/cache/fixtures; process environment восстановлен finally. Original D,
пользовательские настройки, курсор и сторонние приложения не менялись.
Все пять PNG 1440×900 просмотрены через view_image:

- EN timeline: file source, 6600 zones, integrity и CPU scope/range явно видны.
- RU statistics: scope/thread/result generation и табличные агрегаты читаемы.
- EN memory: вопрос Memory, этап Evidence, whole history, allocator-vs-RSS hint.
- RU selected Source: load, raw golden stack, честный missing-PDB/source контекст.
- EN empty: File/0 zones, no recorded events, без предложения менять recording.

Обязательные контролы в этих fixtures не перекрываются и не обрезаны. RU верхняя
панель переносит status/Operations на вторую строку, без наложения на tabs.
Source auto-hot CLI сценарий сохраняет этап Scope при expert Source и выбранном
load; root уведомлён как о workflow P2 (open_view сохраняет этап до first binding),
а не как о geometry/crash ошибке. Наличие stack и недоступность символов показаны
честно; эти PNG не доказывают реальную PDB symbolization, IME/DPI, live SHM,
interactive focus/no-mouse wake или packet workloads. Такие проверки по-прежнему
отдельные manual/integration границы.

Четыре основных PNG скопированы в `egui-prof/docs/assets/final-*.png`;
empty PNG остаётся в QA каталоге. Runtime во время native QA не изменялся.
