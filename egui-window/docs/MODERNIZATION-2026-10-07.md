# egui-window: модернизация по аудиту — 2026-10-07

## Область работы

Реализация замечаний [исходного аудита](AUDIT-2026-10-07.md), optional рамка
рабочей области по изображению пользователя и исправления реального
потребителя `egui-dock-lite`. Перенос публичных контрактов —
[MIGRATION](MIGRATION.md). Незавершенные изменения VectRE и чужие настройки
workspace в эту работу не входят.

Порядок принятия решений по `reframing-hard-problems`: сначала оракул
корректности и сохранности данных, затем минимальные варианты исправления,
регрессии и независимое ревью. Ускорение принимается по парным измерениям;
безопасная логика production имеет приоритет над непроверенными сокращениями.

## Исправления и доказательства

| Аудит | Реализация | Проверка |
|---|---|---|
| W01 | Title/icon FontId.size: default для NaN/∞/неположительных; диапазон 1..128 pt, семейство сохранено | Hostile title/icon inputs, включая f32::MAX, реальная отрисовка |
| W02 | Единый primary-жест; конечная координата из release event до последующего hover | Восемь resize handles, move/release в одном кадре, точные requested/drawn/body rect |
| W03 | Отдельные finish/cancel флаги; docking сообщает сохранение один раз | Resize/release и focus cancellation, следующий idle без повторного события |
| W04 | DockLayout сохраняет requested_state, hit-test использует drawn rect | Shrink/save/JSON roundtrip/new Context/restore без потери размеров |
| W05 | Явные независимые Ui ID тела и title extras | Настоящие TextEdit focus/cursor/typing/undo и ScrollArea offset через extras/collapse |
| W06 | Собственное закрытие сразу отмечает was_closed | Reopen без промежуточного закрытого show |
| W07 | Только primary может перемещать и менять размер | Middle/secondary не меняют геометрию и не завершают чужой жест |
| W08 | В узком заголовке компактное локализованное меню вместо выходящих наружу кнопок | Hit rect внутри заголовка, keyboard focus/Enter, maximize action |
| W09 | Скрытие/закрытие отменяет transient и снимает регистрацию; forget для окончательного удаления | Сохранность snapshot, немедленное освобождение соседства, close/defer/partial transfer |
| W10 | Gesture preflight до Area/layout/paint; текущая геометрия едина | Точный body rect уже в последнем release кадре; maximize из overflow до content |
| W11 | Window state, registry/focus/gesture/front изолированы по viewport; ROOT key сохранен | Общий Context с разными viewport, snapshot/forget isolation |
| W12 | Измеряемый выбор обхода z-order без stale cache | Парный release benchmark и canonical parent/sublayer oracle |
| W13 | Отдельные show/gesture/header модули; удалены ненужные прямые emath/epaint зависимости | Feature matrix, Clippy, dependency graph; повторное независимое ревью |

Внутренняя рамка включается `.body_frame(true)`, по умолчанию выключена.
Fill/stroke/radius/inset/padding задаются WindowTheme; bridge theme-kit
использует palette well/hair. Отступ body_margin остается дополнительным.
Content clip ограничен внутренней рабочей областью: oversized painting не
закрашивает обводку и отступы. Числовые параметры ограничены доступным местом.
Docking сохраняет прежний frameless режим с Margin::ZERO.

Организация кода следует владельцам данных и фазам кадра: gesture отвечает
за primary lifecycle, header — за бюджет controls, state — за snapshot/storage,
snap — за соседство и порядок. Show сохраняет явную последовательность
input → согласованная геометрия → content → итоговый snapshot. Дальнейшее
разбиение только ради сокращения файла не выбрано: передача промежуточной
геометрии между многими helpers расширила бы поверхность ошибок. Повод
пересмотреть это решение — реальное дублирование фаз или новый независимый
consumer; новые state machine/cache без такого основания не добавлены.

## Регрессии и ревью

Первый регулярный runtime RED: 1 pass / 11 failures. До исправления consumer
все четыре первоначальных docking-теста были RED. Для новой внутренней рамки
отдельный RED обнаружил слишком широкий clip: content x=123..377 при
clip x=100..400. Исправление ограничивает clip до внутреннего rect.
Дополнительный RED для auto-height показал clip y=147..575 при фактической
рамке y=132..182: конечная высота определяется после содержимого. Clip
уточняется после измерения, без повторного вызова content closure и без
изменения рамки или popup-слоев.
Для frameless auto-height отдельный RED показал body bottom=166 при clip
bottom=596. Общий helper сужает clip содержимого после определения высоты:
framed — до измеренной внутренней области и конечного тела, frameless — до
конечного тела с сохранением прежней политики padding. Проверены scroll и
обычное содержимое. Неверное первоначальное ожидание ширины clip для
ScrollArea исправлено с учетом её собственного внутреннего отступа.

Отдельный consumer RED воспроизвел разворачивание collapsed окна после
непринятого defer-close запроса. Docking теперь сбрасывает только was_closed
для такого запроса: до решения владельца окно остается открытым, а весь
snapshot сохраняется. Проверка сравнивает состояние целиком в следующем кадре.

Финальный повторный аудит подтвердил еще один runtime RED: primary press по
нижнему окну A и последующий Escape в одном кадре закрывали ранее верхнее B.
Оба порядка callbacks воспроизводят проблему. Порядок Areas фиксируется
в end-pass, поэтому текущее попадание указателя и маршрутизация Escape
требуют отдельного оракула; is_top не может предсказывать последующие callbacks.
Отдельный pass-local маршрут запоминает последнее primary-нажатие до первого
Escape с подходящими modifiers. Он фиксируется до hidden/close side effects
и не переносит событие на другое окно. Десять регулярных tests проверяют
callback order, порядок событий, most-recent press, secondary, Ctrl+Escape,
hidden/own-close, body consumption, editor, modal, ordinary Area и popup.
Forced-popup RED выявил отличие Memory-флага от реально показанного popup;
защита теперь использует и Context. Реальное overflow-меню закрывается первым
Escape, окно — следующим. Независимое ревью этих изменений прошло.

Независимый reviewer проверил core, docking cleanup, числовые ограничения,
feature/persistence policy и измерительный harness. Отмена сохраняет уже
примененную геометрию; отдельный cancellation флаг устраняет случай, когда
размер в кадре потери фокуса уже не меняется, но consumer должен сохранить его.

Промежуточные ошибки не считаются доказательством RED: исправлены compile
fixtures (лишний тип и обращение к закрытому GroupId.0), а также две настройки
новых тестов icon/scroll. Старые standalone audit-probes оставлены как
исторический материал; текущий acceptance находится в регулярных suites.

## Измерения ресурсов

Production source заморожен и прошел полный gate. Парные результаты,
raw repetitions, hashes и воспроизведение —
[измерения](measurements/2026-10-07/README.md). Ниже — завершенные сценарии;
остальные попытки не дают основания для дополнительных утверждений.

| Сравнение / нагрузка | Old median | Current median | Вывод |
|---|---:|---:|---|
| Baseline → final: top query, 100 окон | 1080.78 ns/query | 72.67 ns/query | Около 14.9× для этой функции; paired range 0.0604..0.0784 против control 0.884..1.011 |
| Baseline → final: полный кадр, 100 видимых окон | 767.21 µs | 699.57 µs | Наблюдаемое снижение; интервалы control/paired пересекаются, общего ускорения не гарантируем |
| Baseline → final: 100 окон, focus + shadow | 768.32 µs | 712.30 µs | Интервалы пересекаются; локальный выигрыш не переносится на весь виджет автоматически |
| Baseline → final: 100 окон, active snapped drag | 796.78 µs | 710.93 µs | Интервалы пересекаются; без гарантии общего ускорения |
| Baseline → final: 100 окон + 500 Middle выше | 1.687 ms | 1.723 ms | Небольшая разница внутри контрольного разброса |
| Baseline → final: 100 окон + 500 Foreground выше | 1.667 ms | 1.703 ms | Небольшая разница внутри контрольного разброса |
| Baseline → final: полный кадр, 100 скрытых окон | 6.99 µs | 15.49 µs | Реальный остаточный расход полной очистки; ratio 2.231 против control 0.955..1.084 |
| Correct guarded → final: 100 скрытых окон, один бинарник | 20.35 µs | 15.91 µs | Наблюдаемое снижение примерно на 22%; paired median ratio 0.798, control median 0.947 |

В hidden-сценах одинаковые 15 allocation calls и 8246 gross requested bytes
на кадр. В selected visible idle scenes calls также одинаковы; current
запрашивает дополнительно 16 bytes на показанное окно за кадр. Это небольшой
рост allocation traffic без установленной атрибуции, не доказательство роста
retained heap и не основание обещать экономию памяти.

Для одного окна с 500 Foreground выше isolated query показал 327.75 →
349.05 ns: возможная постоянная стоимость fallback, без обещания выигрыша
для этой нагрузки. Для 1/10 видимых окон control noise также не позволяет
объявить ускорение. Сохранены 24 завершенных chunks: canonical 4, guarded
intermediate 8, final 11 и отдельный correct Guard → Final comparator.
Исторические промежуточные исходники восстанавливаются небольшими
Final → Guard → Canonical patch с проверкой SHA, не дублируемой библиотекой.

У baseline отсутствует обязательная новая очистка и изоляция: более короткий
старый hidden-путь не проходит oracle корректности. Финальный путь сокращает
повторные блокировки, сохраняя actual cleanup на каждом вызове; отдельный
Popup API требует своей блокировки. Поэтому итог — усиленная надежность и
локальная доказанная оптимизация, без заявления об уменьшении всех ресурсов.
В warmed-up idle стенд подтверждает отсутствие immediate repaint; static demo
перешло на события. Стоимость hidden-сцены измерена при принудительных кадрах,
а не как постоянная нагрузка спящего native event loop.

Стенд и воспроизведение — [benches/README](../benches/README.md). Baseline:
`92b6f494521c9402e1acf9516e81425771eabc1b`, исходники сверяются с git.
Host: Windows, Intel Core i7-11700 (8 cores / 16 logical processors).
Один release binary, exact egui 0.36.2, AB/BA, shared Rig.
CPU включает headless run и drop вывода, исключает GPU/tessellation/native
event loop. Allocation traffic — calls и gross requested bytes, не RSS и
не объем сохраненной heap. Focused/unfocused input действительно передается
egui, warm-up проверяет idle repaint. Old/old — контроль измерительного шума.

Отклонен shortcut через Areas::top_layer_id: этот API исключает sublayers,
в отличие от canonical window-поиска. Отсутствие cache устраняет скрытую
зависимость от порядка внешних Area и запросов подъема.

Выбран guarded-last кандидат: читается точный последний physical layer;
сравнение возвращается сразу только для зарегистрированного живого Middle-окна.
Иначе выполняется прежний canonical поиск. Regular tests проверяют дочернее
окно над parent, чужие Middle/Foreground выше окон, закрытого child и пустой
Context. В installed egui 0.36.2 iterator использует slice; O(1) nth — свойство
этой реализации, а не гарантия trait ExactSizeIterator. Worst-case полный
обход остается; преимуществ для сцен с чужим верхним слоем не обещаем.

Измерения также обнаружили ресурсный RED: промежуточный вариант со всеми
исправлениями тратил 26.28 µs на кадр со 100 скрытыми окнами против 10.47 µs
у baseline (median paired ratio 2.435; old/old range 0.904..1.103).
Аллокации оставались прежними. Повторная очистка hidden state проверяется
отдельно: ускорение видимого окна не компенсирует необоснованный steady расход.
Промежуточные замеры сохраняются отдельно от окончательных результатов.

Для hidden-пути эталон — полная корректная очистка промежуточной реализации,
не baseline с найденными lifecycle-дефектами. До выбора заданы сценарии:
первое скрытие активного жеста/popup, повторное скрытие, external set_state
с was_closed=true при еще живой регистрации, reopen, viewport и Escape.
Кандидат «не чистить, если was_closed» отклонен: флаг публичного snapshot
не доказывает отсутствие transient state. Отдельный hidden-кэш потребовал бы
новой политики invalidation. Предпочтителен общий доступ к уже владеющей
данными Memory: общие действия под одной блокировкой, без нового состояния.
Memory::close_popup и is_popup_open в egui непубличны: закрытие собственного
popup остается отдельно через публичный Popup::close_id. State/gesture/registry
обрабатываются совместно; private API и закрытие чужих popup не используются.
Решение принимается только после регрессий и повторного измерения; любой
оставшийся live сосед, popup или невыполненная отмена его опровергает.

Итог выбора: guarded-last с canonical fallback оставлен для установленного
egui 0.36.2; grouping hidden data access оставлен после direct comparison
двух корректных вариантов. Runner-up полная очистка без объединения прошла
correctness gate, но требует больше повторных блокировок. Вариант без cleanup
или с проверкой только was_closed correctness gate не проходит. Дополнительный
hidden marker не дает подтвержденного преимущества и увеличивает число
инвариантов. Пересмотр нужен при изменении реализации layer iterator либо
преобладании overlay-нагрузки с измеренным ухудшением целого кадра вне шума.

Правило наблюдения за сборками уточнено до следующих замеров: rustc,
запущенный строго после завершения обеих измеряемых arms, не делает уже
завершенные arms contended. Его StartTime/ExitTime записываются; preflight,
наблюдавшийся compiler внутри arms или неизвестное время запуска по-прежнему
отклоняют chunk. Старые отклоненные результаты не пересчитаны задним числом.

## Итоговая проверка

Финальный полный `bash scripts/check.sh` прошел: **PASS, exit 0**.
Проверены fmt, Clippy all/default/no-default с -D warnings, тесты и doctests
во всех трех режимах, rustdoc -D warnings, каждая отдельная фича theme-kit
и window с egui/persistence (также serde + persistence). Исключений пакетов нет.
Локальный полный лог — `.git/window-modernization-final-gate.log`.
Отдельные package suites окна: all — 110 passed, default/no-default — по 107;
в каждом режиме один intentionally ignored пример rustdoc. Docking: 6 unit,
16 integration и 7 новых contracts прошли; новые theme bridge assertions прошли.

Профили проверки: dev/test debug=0, incremental=0, jobs=2. Временный Cargo
override `profile.test.package.egui-prof.debug=2` сохраняет PDB для штатного
теста символов; постоянные Cargo/config ради gate не менялись. Target
контролировался и оставался меньше 35 GiB (перед последними этапами около 17 GiB).

## Границы результата

Повторная инженерная оценка относится к проверенной области и не является
сертификатом или процентом готовности продукта:

| Область | До | После | Основание и предел |
|---|---:|---:|---|
| API и контракты | 7 | 9 | Requested/drawn, active/finish/cancel, viewport и cleanup документированы; есть миграция |
| Жесты и lifecycle | 5 | 9 | Primary, release, cancel, close/reopen и Escape покрыты регрессиями; native capture требует QA |
| Сохранность раскладки | 5 | 9 | Реальный docking save/restore и defer-close; сохранение моделей приложения остается у consumer |
| Некорректный ввод | 6 | 9 | Font/theme/state numeric inputs ограничены и проверены; font family обязан зарегистрировать host |
| Тестовое покрытие | 6 | 9 | Регулярные edge/hostile tests и независимое ревью; headless не покрывает renderer/IME |
| Поддерживаемость | 6 | 8 | Show/gesture/header разделены, ID и события явные; show остается наиболее сложным модулем |

Производительность оценивается отдельно измерениями выше. Сводное среднее
по баллам не заменяет acceptance конкретного приложения.

Пользователь проверил native demo и положительно оценил визуальную организацию.
Это дополнительная ручная проверка внешнего вида; конкретные DPI, IME и
accessibility сценарии этим сообщением не подтверждены.

Headless проверки подтверждают логику, данные и scheduler; они не заменяют
native multi-DPI/IME/screen reader QA и замеры настоящего renderer VectRE.
Старый ROOT WindowState сохраняется, но смена внутренних UI ID не обещает
перенос уже существующего transient editor/scroll state между версиями.
Модели текста и внешние snapshots приложение сохраняет самостоятельно.

forget удаляет window-owned state, не чужие ключи виджетов и не всю Memory.
egui 0.36.2 не предоставляет публичного удаления отдельной записи Areas;
для постоянно новых сущностей нужен ограниченный пул UI ID или Context.
Это явная граница ресурсоемкости, а не обещание общего сборщика памяти.

Also: WindowState/ctx.data, pointer/keyboard — проверены; docking/theme-kit —
проверены; active/release/cancel/hidden/reopened/imported/tiny/invalid-font и
viewport isolation — проверены; native DPI/IME/accessibility/GPU — не подтверждены |
Frame change: сохранять полную очистку, объединяя доступ к ее владельцу данных,
и использовать точный physical-last только с доказанным fallback — выбрано
по oracle, независимому ревью и парным измерениям.
