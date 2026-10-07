# Design

Измерительный выбор: физически последний слой используется только если он
зарегистрирован как живое Middle-окно; иначе сохраняется canonical поиск.
Areas::top_layer_id исключает sublayers и отклонен. Reverse nth loop не
принимается без измерений fallback; кэш порядка не вводится. Общие прогоны
пересекались с чужими сборками: короткие независимые scene chunks сохраняют
warm-up, AB/BA и десять повторов, old/old контроль и raw результаты.
Прерванные chunks не подтверждают ускорение. Наблюдение процессов не
обещает полной изоляции CPU от фоновой нагрузки ОС.

Oracle фиксирован до выбора: правильный primary pointer final rect, отсутствие panic на numeric inputs, requested snapshot не теряется при viewport shrink/save/reload, устойчивый UI id независимо от optional children, finish отличен от active/cancel, closed отличен от unseen-last-frame, viewport имеет собственные pass/focus/Areas, finite clipped body area, нулевой steady idle repaint. Положительные/краевые/hostile scenarios из аудита переносятся в регулярные regression tests. Производительность измеряется release baseline92b6f49/current на одном host и общем exactegui с чередованием; никакой обмен корректности на ускорение.

Window source/tests/examples/Cargo: listing_reviewer; root: docking/theme bridges/docs/gates; config_validation_review: независимое read-only ревью; marks_boundary: baseline/current измерительный harness. Чужие .codex/.xflow configs и docs/VECTRE-FEEDBACK.md сохраняются. Никаких git add -A. Target суммарно <=35GiB, чистка только в окне без Cargo.

API: WindowResponse.requested_state, drag_finished, resize_finished, drag_cancelled, resize_cancelled; existing resized/dragged остаются active-only. Отмена сохраняет последнюю примененную геометрию, отличается от release и позволяет consumer сохранить snapshot один раз, даже когда в кадре отмены размер уже не изменился. Frame opt-in body_frame(bool), configurable WindowTheme fields, default appearance preserved for docking. ROOT persistent key остается legacy для сохранения данных; nonROOT qualified key без неявного подхвата чужого root state; перенос explicit snapshot. Callback timing/ID migration документируются. Для same-frame input использовать единую геометрию, не заменять rect без изменения рисунка.

Кандидаты отклонены: сохранение draw rect какlayout теряетrequestedданные; resized=true наrelease ломаетконтракт; catch_unwindнаFontpanic скрываетinvalidinputs; sharedglobalviewportregistry смешиваетclock; cachetopwithoutinvalidation даетstaleorder; per-consumer bodyframe дублируетclip/margins. Предпочтение safe логике; unsafebenchmark-only возможен с узкимscopeиRussianSAFETY еслинуженalloccounter.
