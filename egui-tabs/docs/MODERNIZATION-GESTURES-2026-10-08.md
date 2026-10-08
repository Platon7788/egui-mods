# Owned gesture: доказательства и границы

Исходный oracle — реальные кадры общего Rig, установленный Primary drag и неизменённый порядок до release. Обычный release — положительный контроль. Поздний hover не задаёт конечную позицию; release другой кнопки не завершает owned Primary. Native blur, disabled/modal-blocked UI и явная потеря владельца отменяют жест без Reordered и без повторного старта при удерживаемой кнопке.

Первоначальные пять tests дали реальные runtime RED, затем GREEN. Дополнительный stop_dragging непосредственно перед release дал RED; release с пустым current owner теперь требует stopped_id исходной ленты. Полный предыдущий прогон Tabs/Graph/Dock подтвердил восемь Tabs gesture tests. Это не финальный workspace gate.

Stationary held drag проверяется точным Duration::MAX после затухания анимаций. Autoscroll на достигнутой границе отдельно дал RED (0 ns вместо MAX); запросы ограничены фактическим изменением scroll. Validation перенесена перед автопрокруткой, чтобы отмена не меняла viewport даже один кадр.

Два long-held arrow runtime RED подтвердили передачу pointer owner внешней ленте. Локальное изменение child Sense::click на click_and_drag сохраняет обычный click и удержание, не добавляя контроллер/caches. Оба targeted long-hold GREEN прошли. Ранний arrow fixture после 90 кадров терял actual child ownership: это не доказательство отсутствия polling. Короткий fixture проверяет неподвижную стрелку до long-press arbitration; отдельные long-hold tests сохраняют полный контроль 90/240 кадров.

Итоговый Tabs/Dock all-features GREEN получен: 14 Tabs gesture tests прошли, включая исправленный overflow-release oracle и длительное удержание обеих стрелок (`.git/dock-lite-audit/final-tabs-dock-green.log`). Общий workspace gate завершён PASS (`.git/dock-lite-audit/final-full-check.log`): all/default/no-default — 1989/1896/1890 passed, 28/27/27 ignored; fmt, три Clippy `-D warnings`, rustdoc, ThemeKit matrix и Window persistence прошли. Текущая приемка: [общий отчёт качества](../../docs/WIDGET-QUALITY-2026-10-08.md). Dock handoff сохраняет public cancel_drag без остановки переданного внешнему владельцу ctx drag.

Release-frame autoscroll подтверждён исправленным runtime RED: поздний hover сдвигал viewport на 9.6 px (41.4 вместо 51.0). Первый differential test прошёл, но его «right edge» был clip первой вкладки вместо всей scroll region; этот первоначальный GREEN не опровергал гипотезу. Исправленный oracle использует край всей области и сравнивает order и settled title position. Candidate выполняет autoscroll только при удерживаемой Primary без её release в текущем кадре; secondary continuation сохранён. Исправленный differential oracle прошёл в итоговом all-features GREEN. Измерений ускорения/native QA этот набор не заявляет.

Also: tab lifetime/pinned/closing, ownership, callback ordering, Dock handoff и repaint учтены | Frame change: local owned-primary + actual-change repaint; широкий input rewrite и transient state cache не нужны.
