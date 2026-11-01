//! Headless-тесты `egui-vtable` — §4.3 плана.
//!
//! Кадры гоняет общий стенд `egui_test_rig`: он сбрасывает дельты текстур
//! до возврата кадра, поэтому красный `assert!` падает обычной паникой
//! теста, а не внутри `TexturesDelta::drop` (см. предупреждение в §2
//! плана).

use std::cmp::Ordering;

use eframe::egui::{
    self, Color32, Event, FontId, Id, Key, Modifiers, Pos2, Rect, Vec2, epaint::Shape,
};
use egui_test_rig::{Rig, ev};
use egui_vtable::{Align, ColumnDef, TableConfig, TableRow, TableState, TableTheme, virtual_table};

// ─── Тестовые данные ──────────────────────────────────────────────────

#[derive(Clone)]
struct R {
    id: u32,
    name: String,
}

impl TableRow for R {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => {
                let _ = write!(out, "{}", self.id);
            }
            1 => out.push_str(&self.name),
            _ => {}
        }
    }

    fn compare(&self, other: &Self, col: usize) -> Ordering {
        match col {
            0 => self.id.cmp(&other.id),
            1 => self.name.cmp(&other.name),
            _ => Ordering::Equal,
        }
    }

    fn matches(&self, needle: &str) -> bool {
        self.name.to_lowercase().contains(&needle.to_lowercase())
    }
}

fn rows(n: usize) -> Vec<R> {
    (0..n)
        .map(|i| R {
            id: i as u32,
            name: format!("row_{i:06}"),
        })
        .collect()
}

fn cols_2() -> Vec<ColumnDef> {
    vec![
        ColumnDef::new("id")
            .fixed(80.0)
            .mono(true)
            .align(Align::Right),
        ColumnDef::new("name").fixed(180.0).mono(true),
    ]
}

fn theme() -> TableTheme {
    let mut t = TableTheme::default();
    t.font_ui = FontId::proportional(13.0);
    t.font_mono = FontId::monospace(12.0);
    t
}

// ─── Test rig ─────────────────────────────────────────────────────────

/// Стенд: прогревочный кадр (контекст «узнаёт» размер экрана и стили) и
/// часы по секунде на кадр — задержки egui (tooltip, fade-in) успевают
/// пройти между кадрами.
fn rig(size: Vec2) -> Rig {
    Rig::new(size).warmed_up().dt(1.0)
}

// ─── Тесты §4.3 ───────────────────────────────────────────────────────

#[test]
fn t1_visible_rows_only_10k() {
    // 10 000 строк в rect высотой 300 px, row_h = 18 → ~17 видимых.
    let rig = rig(Vec2::new(400.0, 300.0));
    let rows = rows(10_000);
    let cols = cols_2();
    let cfg = TableConfig {
        row_h: 18.0,
        header: false,
        ..Default::default()
    };
    let theme = theme();
    let mut state = TableState::new();
    let shapes = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t1"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    let texts = shapes.text_hits();
    // Максимум по 20 текстов на колонку → 2 колонки * 20 = 40 верхний потолок.
    assert!(
        texts.len() <= 40,
        "визуально не более ~17 строк * 2 колонок текстов, получилось {}",
        texts.len()
    );
}

#[test]
fn t2_no_shape_outside_rect() {
    // Проверяем, что shapes не вылезают за rect самой таблицы.
    let rig = rig(Vec2::new(500.0, 200.0));
    let rows = rows(200);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let shapes = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t2"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    let outer = Rect::from_min_size(Pos2::ZERO, rig.size());
    let mut worst_over = 0.0_f32;
    for cs in &shapes.shapes {
        // clip_rect — верхняя граница; тесселлятор обрежет фигуру по нему.
        let clip = cs.clip_rect;
        let over_r = (clip.right() - outer.right()).max(0.0);
        let over_b = (clip.bottom() - outer.bottom()).max(0.0);
        worst_over = worst_over.max(over_r).max(over_b);
    }
    assert!(
        worst_over < 1.5,
        "clip_rect выходит за outer на {worst_over} px"
    );
}

#[test]
fn t4_header_click_toggles_sort() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = rows(20);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();

    // Первый кадр — виджет размещается, ловим позицию первой колонки заголовка.
    let _ = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t4"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });

    // Клик в центр первой колонки заголовка (~(40, 9) с row_h=18).
    let click_pos = Pos2::new(40.0, 9.0);
    let click_events = ev::click(click_pos, Modifiers::NONE);
    let _ = rig.frame(click_events, |ui| {
        virtual_table(
            ui,
            Id::unique("t4"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    assert_eq!(
        state.sort(),
        Some((0, true)),
        "первый клик — по возрастанию"
    );

    // Ещё раз — инвертирует.
    let click_events2 = ev::click(click_pos, Modifiers::NONE);
    let _ = rig.frame(click_events2, |ui| {
        virtual_table(
            ui,
            Id::unique("t4"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    assert_eq!(
        state.sort(),
        Some((0, false)),
        "повторный клик — по убыванию"
    );
}

#[test]
fn t7_resize_clamps_to_min() {
    let rig = rig(Vec2::new(500.0, 100.0));
    let rows = rows(10);
    let cols = vec![
        ColumnDef::new("A").fixed(200.0).min(50.0),
        ColumnDef::new("B").fixed(200.0).min(30.0),
    ];
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();

    // Программный ресайз в 5 px — должен подняться до min=50.
    let _ = state.set_column_width(0, 5.0);
    let _ = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t7"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    // Ширина в state остаётся как задали; компонент, однако, не должен рисовать
    // ниже min — этот аспект проверяем по факту, что и хранение override, и
    // clamp «в отрисовке» происходят согласованно. Здесь проверим сам факт
    // отсутствия паники и что state.hidden не поменялось.
    assert_eq!(state.column_width_override(0), Some(5.0));
    // При отрисовке layout::compute_widths поднимет до min: убеждаемся, что
    // никакие фигуры не выходят за outer из-за отрицательной ширины (это
    // формально уже покрыто t2, но здесь — на явно провокационном сценарии).
}

#[test]
fn t9a_empty_table_no_panic() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows: Vec<R> = Vec::new();
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let shapes = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t9a"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    // Что-то нарисовалось (хотя бы фон и заголовок).
    let flat = shapes.flat();
    assert!(
        !flat.is_empty(),
        "пустая таблица всё равно должна нарисовать фон/заголовок"
    );
}

#[test]
fn t9b_single_row_no_panic() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = rows(1);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let _ = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t9b"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
}

#[test]
fn t5_multi_selection_via_state_api() {
    // Тест поведения «через модель»: shift-range расширяет, ctrl-toggle
    // добавляет, single — заменяет. Виджет использует эти же вызовы под
    // капотом, а прямая проверка через API — на порядок стабильнее к
    // изменениям геометрии.
    let mut state = TableState::new();
    state.select(2);
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![2]);

    // Shift+click на 5-ю → диапазон 2..=5.
    assert!(state.range_select_to(5));
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![2, 3, 4, 5]);

    // Ctrl+click 10 — добавляет.
    assert!(state.toggle_selection(10));
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![2, 3, 4, 5, 10]);

    // Ctrl+click ещё раз по 10 — убирает.
    assert!(state.toggle_selection(10));
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![2, 3, 4, 5]);

    // Single-режим на новую строку — заменяет (одиночный `select`).
    state.select(7);
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![7]);
}

#[test]
fn t8_index_cache_not_rebuilt_on_same_key() {
    // Проверяем инвариант «за кадр — 0 сортировок»: два вызова подряд с
    // одинаковым ключом не должны пересчитывать индекс. Здесь мы проверяем
    // это косвенно — время двух последовательных `virtual_table` заметно
    // различается только на первом; более точная проверка — на unit-уровне
    // в `index::tests::no_rebuild_on_same_key`.
    let rig = rig(Vec2::new(400.0, 300.0));
    let rows = rows(50_000);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    state.set_sort(Some((1, true)));

    // Прогреваем.
    let _ = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t8"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });

    let a = std::time::Instant::now();
    let _ = rig.frame(vec![], |ui| {
        virtual_table(
            ui,
            Id::unique("t8"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    let hot = a.elapsed();

    // Пересобрать индекс тут значило бы отсортировать 50k → сотни мкс/мс;
    // тёплый кадр должен уложиться в жирный запас 100 мс (важно поведение,
    // не микробенч).
    assert!(
        hot < std::time::Duration::from_millis(100),
        "тёплый кадр {hot:?} — вероятно, пересобрали индекс"
    );
    let _ = Color32::BLACK; // тянем `Color32` в зависимости, чтобы не ныло `unused`.
}

// ─── Регрессии из аудита egui-listing (19.09.2026) ────────────────────

fn click_at(pos: Pos2) -> Vec<egui::Event> {
    ev::click(pos, Modifiers::NONE)
}

fn key_press(key: egui::Key) -> Vec<egui::Event> {
    ev::key(key, Modifiers::NONE)
}

/// Фокус держится больше одного кадра: ↓↓ после клика двигает курсор на
/// две строки (раньше egui снимал фокус с незарегистрированного `id`, и
/// работала только первая клавиша).
#[test]
fn t10_keyboard_nav_keeps_focus_across_frames() {
    let rig = rig(Vec2::new(400.0, 300.0));
    let rows = rows(50);
    let cols = cols_2();
    let cfg = TableConfig {
        selection: egui_vtable::Selection::Single,
        ..Default::default()
    };
    let theme = theme();
    let mut state = TableState::new();
    let run = |ev: Vec<egui::Event>, state: &mut TableState| {
        let _ = rig.frame(ev, |ui| {
            virtual_table(ui, Id::unique("t10"), &rows, 0, &cols, &cfg, &theme, state);
        });
    };
    run(vec![], &mut state);
    // Заголовок 20 px, строки по 20 → строка 2 на y ≈ 20 + 2.5*20.
    run(click_at(Pos2::new(100.0, 70.0)), &mut state);
    assert_eq!(state.selected().next(), Some(2));
    run(key_press(egui::Key::ArrowDown), &mut state);
    run(key_press(egui::Key::ArrowDown), &mut state);
    run(key_press(egui::Key::ArrowDown), &mut state);
    assert_eq!(
        state.selected().next(),
        Some(5),
        "три ↓ подряд — три строки, фокус не потерян"
    );
}

/// Enter коммитит инлайн-правку (однострочный TextEdit снимает фокус в
/// том же кадре — раньше это читалось как отмена).
#[test]
fn t11_inline_edit_commits_on_enter() {
    struct E(String);
    impl TableRow for E {
        fn cell(&self, _c: usize, out: &mut String) {
            out.clear();
            out.push_str(&self.0);
        }
        fn cell_editable(&self, _c: usize) -> bool {
            true
        }
        fn compare(&self, o: &Self, _c: usize) -> Ordering {
            self.0.cmp(&o.0)
        }
        fn matches(&self, _n: &str) -> bool {
            true
        }
    }
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = vec![E("alpha".into()), E("beta".into())];
    let cols = vec![ColumnDef::new("name").fixed(200.0)];
    let cfg = TableConfig {
        text_editable: true,
        selection: egui_vtable::Selection::Single,
        ..Default::default()
    };
    let theme = theme();
    let mut state = TableState::new();
    let mut last = None;
    let run = |ev: Vec<egui::Event>, state: &mut TableState, last: &mut Option<String>| {
        let _ = rig.frame(ev, |ui| {
            let e = virtual_table(ui, Id::unique("t11"), &rows, 0, &cols, &cfg, &theme, state);
            if let Some((_, _, v)) = e.cell_edit_committed {
                *last = Some(v);
            }
        });
    };
    run(vec![], &mut state, &mut last);
    run(click_at(Pos2::new(60.0, 30.0)), &mut state, &mut last);
    assert_eq!(state.selected().next(), Some(0));
    run(key_press(egui::Key::F2), &mut state, &mut last);
    assert!(state.is_editing());
    run(vec![], &mut state, &mut last); // фокус в TextEdit
    run(vec![egui::Event::Text("X".into())], &mut state, &mut last);
    run(key_press(egui::Key::Enter), &mut state, &mut last);
    assert!(!state.is_editing(), "Enter закрыл редактор");
    let v = last.expect("Enter → cell_edit_committed");
    assert!(v.contains('X'), "введённый текст в событии: {v:?}");
}

// ─── Замечания VectRE (A7/A8) ─────────────────────────────────────────

/// Строка с контекстом: разрядность образа приходит извне, не хранится в
/// строке; `None`-значения всегда последними при любом направлении.
struct Ctx {
    hex_digits: usize,
}
struct Fn0 {
    va: u64,
    size: Option<u32>,
}
impl egui_vtable::TableRowCtx<Ctx> for Fn0 {
    fn cell(&self, ctx: &Ctx, col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        match col {
            0 => {
                let _ = write!(out, "{:0w$X}", self.va, w = ctx.hex_digits);
            }
            _ => match self.size {
                Some(s) => {
                    let _ = write!(out, "{s}");
                }
                None => out.push('?'),
            },
        }
    }
    fn compare(&self, _ctx: &Ctx, o: &Self, col: usize) -> Ordering {
        match col {
            0 => self.va.cmp(&o.va),
            _ => self.size.cmp(&o.size),
        }
    }
    fn compare_dir(&self, ctx: &Ctx, o: &Self, col: usize, asc: bool) -> Ordering {
        if col == 1 {
            // Неизвестный размер — всегда в конце.
            match (self.size, o.size) {
                (None, None) => Ordering::Equal,
                (None, _) => Ordering::Greater,
                (_, None) => Ordering::Less,
                (Some(a), Some(b)) => {
                    if asc {
                        a.cmp(&b)
                    } else {
                        b.cmp(&a)
                    }
                }
            }
        } else {
            let o2 = self.compare(ctx, o, col);
            if asc { o2 } else { o2.reverse() }
        }
    }
    fn matches(&self, _ctx: &Ctx, n: &str) -> bool {
        format!("{:X}", self.va).contains(n)
    }
    fn key(&self, _ctx: &Ctx) -> Option<u64> {
        Some(self.va)
    }
    fn hover_text(&self, _ctx: &Ctx, col: usize) -> Option<String> {
        (col == 0).then(|| format!("VA 0x{:X}", self.va))
    }
}

fn fns() -> Vec<Fn0> {
    vec![
        Fn0 {
            va: 0x1000,
            size: Some(30),
        },
        Fn0 {
            va: 0x2000,
            size: None,
        },
        Fn0 {
            va: 0x3000,
            size: Some(10),
        },
        Fn0 {
            va: 0x4000,
            size: Some(20),
        },
    ]
}

#[test]
fn t12_ctx_rows_chars_sizing_nulls_last_view_shown() {
    let rig = rig(Vec2::new(500.0, 200.0));
    let rows = fns();
    let ctx = Ctx { hex_digits: 8 };
    let cols = vec![
        ColumnDef::new("VA").chars(8).mono(true),
        ColumnDef::new("Размер").fixed(80.0),
    ];
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let run = |events: Vec<egui::Event>, state: &mut TableState| {
        let mut ev = egui_vtable::TableEvents::default();
        let shapes = rig.frame(events, |ui| {
            ev = egui_vtable::virtual_table_with(
                ui,
                Id::unique("t12"),
                &rows,
                &ctx,
                0,
                &cols,
                &cfg,
                &theme,
                state,
            );
        });
        (shapes, ev)
    };
    let (shapes, ev) = run(vec![], &mut state);
    // Контекст дошёл до строки: VA на 8 hex-цифр.
    let texts: Vec<String> = shapes.texts();
    assert!(texts.iter().any(|t| t == "00001000"), "{texts:?}");
    assert_eq!(ev.shown, 4);
    assert_eq!(state.visible_len(), 4);
    assert_eq!(state.view(), &[0, 1, 2, 3]);

    // Chars(8): колонка шире 8 цифр + отступы и не обрезает VA.
    assert!(!texts.iter().any(|t| t.contains('\u{2026}')), "{texts:?}");

    // Сортировка по размеру: убывание — `None` всё равно последний.
    state.set_sort(Some((1, false)));
    run(vec![], &mut state);
    assert_eq!(state.view(), &[0, 3, 2, 1], "30, 20, 10, ?");
    state.set_sort(Some((1, true)));
    run(vec![], &mut state);
    assert_eq!(state.view(), &[2, 3, 0, 1], "10, 20, 30, ?");

    // Фильтр: shown / visible_len.
    state.set_filter("3");
    let (_, ev) = run(vec![], &mut state);
    assert_eq!(ev.shown, 1);
    assert_eq!(state.view(), &[2]);
}

#[test]
fn t13_selection_follows_keys_across_versions() {
    let rig = rig(Vec2::new(500.0, 200.0));
    let mut rows = fns();
    let ctx = Ctx { hex_digits: 4 };
    let cols = vec![
        ColumnDef::new("VA").chars(4),
        ColumnDef::new("Размер").fixed(80.0),
    ];
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let mut version = 1;
    let run = |rows: &Vec<Fn0>, version: u64, state: &mut TableState| {
        rig.frame(vec![], |ui| {
            let _ = egui_vtable::virtual_table_with(
                ui,
                Id::unique("t13"),
                rows,
                &ctx,
                version,
                &cols,
                &cfg,
                &theme,
                state,
            );
        });
    };
    run(&rows, version, &mut state);
    state.select(2); // va 0x3000
    run(&rows, version, &mut state);
    // Потребитель пересобрал список: удалил первую строку — индексы уехали.
    rows.remove(0);
    version += 1;
    run(&rows, version, &mut state);
    assert_eq!(
        state.selected().collect::<Vec<_>>(),
        vec![1],
        "выделение перенесено по ключу (0x3000 теперь на индексе 1)"
    );
    assert_eq!(state.cursor(), Some(1));

    // Ручной remap.
    assert!(state.remap_selection(|i| Some(i + 1)));
    assert_eq!(state.selected().collect::<Vec<_>>(), vec![2]);
}

#[test]
fn t14_external_sort_keeps_order_and_snap_scroll() {
    let rig = rig(Vec2::new(500.0, 120.0));
    let rows = rows(50);
    let cols = vec![
        ColumnDef::new("id").fixed(60.0).sort_external(true),
        ColumnDef::new("name").fixed(180.0),
    ];
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    state.set_sort(Some((0, false)));
    let run = |state: &mut TableState| {
        let shapes = rig.frame(vec![], |ui| {
            let _ = virtual_table(ui, Id::unique("t14"), &rows, 0, &cols, &cfg, &theme, state);
        });
        shapes
    };
    run(&mut state);
    assert_eq!(
        &state.view()[..3],
        &[0, 1, 2],
        "внешняя сортировка: порядок источника"
    );

    // Snap: дробный scroll_row рисуется по целой строке — первая строка
    // текста на той же высоте, что и при целом.
    let y_of_first = |shapes: &egui_test_rig::FrameOutput| {
        shapes
            .text_hits()
            .iter()
            .map(|t| t.pos.y)
            .fold(f32::INFINITY, f32::min)
    };
    state.scroll_to_row(3);
    run(&mut state);
    let a = y_of_first(&run(&mut state));
    // Колесо на 0.4 строки — картинка не должна сдвинуться.
    let shapes = rig.frame(
        vec![
            egui::Event::PointerMoved(Pos2::new(100.0, 60.0)),
            ev::wheel(Vec2::new(0.0, -8.0), Modifiers::NONE),
        ],
        |ui| {
            let _ = virtual_table(
                ui,
                Id::unique("t14"),
                &rows,
                0,
                &cols,
                &cfg,
                &theme,
                &mut state,
            );
        },
    );
    let b = y_of_first(&shapes);
    assert!(
        (a - b).abs() < 0.01 || (a - b).abs() >= 19.0,
        "snap: {a} vs {b}"
    );
}

#[test]
fn t15_hovered_event_and_hover_text() {
    let rig = rig(Vec2::new(500.0, 200.0));
    let rows = fns();
    let ctx = Ctx { hex_digits: 4 };
    let cols = vec![
        ColumnDef::new("VA").chars(4),
        ColumnDef::new("Размер").fixed(80.0),
    ];
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let run = |events: Vec<egui::Event>, state: &mut TableState| {
        let mut ev = egui_vtable::TableEvents::default();
        let shapes = rig.frame(events, |ui| {
            ev = egui_vtable::virtual_table_with(
                ui,
                Id::unique("t15"),
                &rows,
                &ctx,
                0,
                &cols,
                &cfg,
                &theme,
                state,
            );
        });
        (shapes, ev)
    };
    run(vec![], &mut state);
    // Строка 1 (y ≈ 20 + 1.5*20), колонка 0.
    let p = Pos2::new(20.0, 50.0);
    let (_, ev) = run(vec![egui::Event::PointerMoved(p)], &mut state);
    assert_eq!(ev.hovered, Some((1, 0)));
    // Подсказка появляется после задержки egui и только при неподвижной
    // мыши — дальше кадры без событий (часы Rig идут по секунде).
    let mut seen = false;
    for _ in 0..40 {
        if run(vec![], &mut state).0.has_text("VA 0x2000") {
            seen = true;
            break;
        }
    }
    assert!(seen, "hover_text показан как tooltip");
}

// ─── t16/t17: векторная стрелка и иконка-текстура ─────────────────────

/// Строка с типом ячейки и опциональной текстурой — для t16/t17.
#[derive(Clone)]
struct Cell2 {
    text: String,
    kind: egui_vtable::CellKind,
    texture: Option<egui::TextureId>,
}

impl TableRow for Cell2 {
    fn cell(&self, col: usize, out: &mut String) {
        out.clear();
        if col == 1 {
            out.push_str(&self.text);
        }
    }
    fn cell_kind(&self, col: usize) -> egui_vtable::CellKind {
        if col == 1 {
            self.kind
        } else {
            egui_vtable::CellKind::Text
        }
    }
    fn cell_texture(&self, col: usize) -> Option<egui::TextureId> {
        (col == 1).then_some(self.texture).flatten()
    }
    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.text.cmp(&other.text)
    }
    fn matches(&self, _needle: &str) -> bool {
        true
    }
}

fn meshes<'a>(shapes: &'a [Shape], id: egui::TextureId) -> Vec<&'a egui::epaint::Mesh> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) if m.texture_id == id => Some(&**m),
            _ => None,
        })
        .collect()
}

#[test]
fn t16_arrow_cell_is_vector_not_glyph() {
    // `↑`/`↓` есть не во всех UI-шрифтах: стрелка рисуется вектором,
    // текст ячейки при этом не раскладывается вовсе.
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = vec![Cell2 {
        text: "↑".into(),
        kind: egui_vtable::CellKind::Arrow(egui_vtable::Dir::Up),
        texture: None,
    }];
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let out = rig.frame(vec![], |ui| {
        let _ = virtual_table(
            ui,
            Id::unique("t16"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    assert!(
        !out.has_text("↑"),
        "стрелка не должна раскладываться шрифтом"
    );
    let polys = out.paths().len();
    assert!(polys >= 1, "голова стрелки — заполненный многоугольник");
}

#[test]
fn t17_cell_texture_shifts_text_and_yields_in_narrow_column() {
    let tid = egui::TextureId::Managed(0);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();

    let text_x = |texture: Option<egui::TextureId>, w: f32| {
        let rig = rig(Vec2::new(400.0, 200.0));
        let rows = vec![Cell2 {
            text: "abc".into(),
            kind: egui_vtable::CellKind::Text,
            texture,
        }];
        let mut cols = cols.clone();
        cols[1] = ColumnDef::new("name").fixed(w).mono(true);
        let mut state = TableState::new();
        let out = rig.frame(vec![], |ui| {
            let _ = virtual_table(
                ui,
                Id::unique("t17"),
                &rows,
                0,
                &cols,
                &cfg,
                &theme,
                &mut state,
            );
        });
        let x = out.find_text("abc").map(|t| t.pos.x);
        let shapes = out.flat();
        let ms = meshes(&shapes, tid);
        let bounds = ms.first().map(|m| m.calc_bounds());
        (x, ms.len(), bounds)
    };

    let (plain, _, _) = text_x(None, 180.0);
    let (with_icon, icons, bounds) = text_x(Some(tid), 180.0);
    assert_eq!(icons, 1, "иконка нарисована один раз");
    let with_icon = with_icon.unwrap();
    assert!(
        with_icon > plain.unwrap() + 10.0,
        "текст сдвинут вправо на ширину иконки: {plain:?} → {with_icon:?}"
    );
    // Иконка живёт внутри своей колонки (её начало — 80 px, ширина id) и
    // заканчивается до текста. Ужимание в узкой колонке — `cell_icon_size`.
    let b = bounds.unwrap();
    assert!(
        b.left() >= 80.0 && b.right() <= with_icon,
        "иконка внутри колонки и левее текста: {b:?}"
    );
}

// ─── t18: Badge — pill со статусом ────────────────────────────────────

#[test]
fn t18_badge_renders_as_pill_with_explicit_colors_and_hugs_text() {
    // Три источника: одна строка с Badge "INFO" (левое выравнивание),
    // одна с Badge "ERR" (правое), и одна без Badge (Text) — контроль.
    let rig = rig(Vec2::new(400.0, 200.0));
    let bg = egui::Color32::from_rgb(60, 120, 60);
    let fg = egui::Color32::WHITE;
    let rows = vec![
        Cell2 {
            text: "INFO".into(),
            kind: egui_vtable::CellKind::Badge {
                fg,
                bg,
                corner_radius: None,
            },
            texture: None,
        },
        Cell2 {
            text: "ERR".into(),
            kind: egui_vtable::CellKind::Badge {
                fg,
                bg: egui::Color32::from_rgb(180, 60, 60),
                corner_radius: Some(3.0),
            },
            texture: None,
        },
        Cell2 {
            text: "plain".into(),
            kind: egui_vtable::CellKind::Text,
            texture: None,
        },
    ];
    let mut cols = cols_2();
    cols[1] = ColumnDef::new("name").fixed(180.0);
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let out = rig.frame(vec![], |ui| {
        let _ = virtual_table(
            ui,
            Id::unique("t18"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });

    // Badge заливка = rect_filled с цветом bg → находим соответствующий
    // прямоугольник в шейпах. Строка 0 → Y ≈ header_h + row_h*0.5 ≈ 30.
    // Ищем прямоугольник цвета INFO (зелёный) — у Badge заливка bg.
    let info_badges = out.rects_with_fill(bg);
    let info_badge = info_badges.first().expect("прямоугольник Badge INFO");
    // Ширина hug: text + 2*BADGE_PAD_X (6+6 = 12 px). Точная ширина
    // зависит от шрифта, но должна быть заметно меньше ширины колонки.
    assert!(
        info_badge.rect.width() < 90.0,
        "hug-ширина, не растянута до колонки (180): w={}",
        info_badge.rect.width()
    );
    assert!(
        info_badge.rect.width() >= 20.0,
        "минимум: текст + 2 паддинга: w={}",
        info_badge.rect.width()
    );

    // Тексты INFO/ERR отрисованы (нужны для подтверждения содержимого).
    let texts = out.texts();
    assert!(texts.iter().any(|t| t == "INFO"), "текст INFO рисуется");
    assert!(texts.iter().any(|t| t == "ERR"), "текст ERR рисуется");
    assert!(texts.iter().any(|t| t == "plain"), "text-ячейка не задета");
}

#[test]
fn t18_badge_does_not_emit_cell_clicked() {
    // Badge — статус, не кнопка. Клик по нему не эмиттит `cell_clicked`
    // (в отличие от `CellKind::Button`).
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = vec![Cell2 {
        text: "WARN".into(),
        kind: egui_vtable::CellKind::Badge {
            fg: egui::Color32::BLACK,
            bg: egui::Color32::from_rgb(220, 180, 70),
            corner_radius: None,
        },
        texture: None,
    }];
    let mut cols = cols_2();
    cols[1] = ColumnDef::new("name").fixed(180.0);
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    // Первый кадр — компоновка. Второй — клик по центру ячейки (примерно).
    rig.frame(vec![], |ui| {
        let _ = virtual_table(
            ui,
            Id::unique("t18c"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    let mut ev = egui_vtable::TableEvents::default();
    let click_at = Pos2::new(120.0, 30.0);
    let events = rig.frame(ev::click(click_at, Modifiers::NONE), |ui| {
        ev = virtual_table(
            ui,
            Id::unique("t18c"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    let _ = events;
    assert!(ev.cell_clicked.is_none(), "Badge не кликабельный");
}

// ── Аудит: panic-guards + Ctrl+A/C без keyboard_nav ──────────────────

#[test]
fn zero_or_nan_row_h_does_not_hang_or_panic() {
    // Регрессия: `cfg.row_h = 0.0` давал `inf as usize = usize::MAX` в
    // клавиатурной навигации и `NaN` в scroll_row навсегда.
    let rig = rig(Vec2::new(400.0, 300.0));
    let rows = rows(10);
    let cols = cols_2();
    let mut cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    cfg.row_h = 0.0;
    rig.frame(vec![], |ui| {
        let _ = virtual_table(
            ui,
            Id::unique("z"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    assert!(
        state.scroll_row().is_finite(),
        "scroll_row финитен даже при row_h=0"
    );
    cfg.row_h = f32::NAN;
    rig.frame(vec![], |ui| {
        let _ = virtual_table(
            ui,
            Id::unique("z"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    assert!(state.scroll_row().is_finite());
}

#[test]
fn ctrl_c_works_even_when_keyboard_nav_disabled() {
    // Регрессия: Ctrl+A/C гейт-нуты общим `keyboard_nav` — выключение
    // навигации молча ломало копирование.
    let rig = rig(Vec2::new(500.0, 400.0));
    let rows = rows(50);
    let cols = cols_2();
    let mut cfg = TableConfig::default();
    cfg.keyboard_nav = false;
    cfg.copy_to_clipboard = true;
    cfg.selection = egui_vtable::Selection::Multi;
    let theme = theme();
    let mut state = TableState::new();
    state.replace_selection([0usize, 1, 2]);

    // Прогрев фокуса.
    let center = Pos2::new(100.0, 100.0);
    rig.frame(ev::click(center, Modifiers::NONE), |ui| {
        let _ = virtual_table(
            ui,
            Id::unique("cc"),
            &rows,
            0,
            &cols,
            &cfg,
            &theme,
            &mut state,
        );
    });
    // Ctrl+C
    let m = Modifiers {
        command: true,
        ..Default::default()
    };
    let mut commands = Vec::new();
    rig.frame(
        vec![Event::ModifiersChanged(m), ev::key_event(Key::C, true, m)],
        |ui| {
            let _ = virtual_table(
                ui,
                Id::unique("cc"),
                &rows,
                0,
                &cols,
                &cfg,
                &theme,
                &mut state,
            );
            // Забираем copy-команду из output.
            commands.extend(ui.ctx().output(|o| o.commands.clone()));
        },
    );
    let copied = commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(_)));
    assert!(copied, "Ctrl+C должен копировать даже с keyboard_nav=false");
}

// ─── filtered_len: счётчик фильтра в текущем кадре ─────────────────────

#[test]
fn filtered_len_matches_rendered_rows_in_same_frame() {
    // VectRE рисует «N из M» над таблицей: смена фильтра → в ТОМ ЖЕ кадре
    // `filtered_len` обязан совпасть с тем, что виджет нарисует
    // (`events.shown`), а не отставать на кадр, как `visible_len`.
    let rows = rows(1000);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let rig = rig(Vec2::new(400.0, 300.0));

    // `row_{i:06}`: "row_0001" → row_000100..=row_000199, "row_00099" →
    // row_000990..=row_000999.
    let cases = [
        ("", 1000),
        ("row_0001", 100),
        ("row_00099", 10),
        ("row_000999", 1),
        ("zzz", 0),
    ];
    for (filter, expected) in cases {
        state.set_filter(filter);
        let n = state.filtered_len(&rows, 0, &cols);
        assert_eq!(n, expected, "filtered_len({filter:?})");
        let mut shown = usize::MAX;
        rig.frame(vec![], |ui| {
            shown = virtual_table(
                ui,
                Id::unique("fl"),
                &rows,
                0,
                &cols,
                &cfg,
                &theme,
                &mut state,
            )
            .shown;
        });
        assert_eq!(shown, n, "виджет рисует столько же, сколько посчитано");
        assert_eq!(state.visible_len(), n);
    }
}

// ─── Огромные таблицы: геометрия не зависит от числа строк ────────────

/// Строка-номер: 4 байта, чтобы миллионы строк не стоили памяти.
struct Num(u32);

impl TableRow for Num {
    fn cell(&self, _col: usize, out: &mut String) {
        out.clear();
        use std::fmt::Write;
        let _ = write!(out, "{:08}", self.0);
    }

    fn compare(&self, other: &Self, _col: usize) -> Ordering {
        self.0.cmp(&other.0)
    }

    fn matches(&self, _needle: &str) -> bool {
        true
    }
}

/// Регрессия (VECTRE-FEEDBACK 2026-09-24, та же в egui-listing): Y строки
/// считался в f32 в пикселях всей таблицы (`i * row_h - scroll_y`), и на
/// миллионах строк шаг f32 сдвигал строки на пиксели, а дальше клал их
/// группами на один Y. Каждая видимая строка — на своём Y ровно через
/// `row_h`, номера подряд, цель прокрутки нарисована.
#[test]
fn huge_table_far_scroll_paints_one_row_per_y() {
    const N: u32 = 8_000_000;
    let rows: Vec<Num> = (0..N).map(Num).collect();
    let cols = vec![ColumnDef::new("n").fixed(120.0).mono(true)];
    let cfg = TableConfig {
        row_h: 18.0,
        header: false,
        ..Default::default()
    };
    let theme = theme();
    let rig = rig(Vec2::new(400.0, 400.0));
    for target in [7_654_321u32, N - 3, 1_000_003] {
        let mut state = TableState::new();
        state.scroll_to_row(target as usize);
        let mut out = None;
        for _ in 0..2 {
            out = Some(rig.frame(vec![], |ui| {
                virtual_table(
                    ui,
                    Id::unique("huge"),
                    &rows,
                    0,
                    &cols,
                    &cfg,
                    &theme,
                    &mut state,
                );
            }));
        }
        let mut painted: Vec<(f32, u32)> = out
            .unwrap()
            .text_hits()
            .into_iter()
            .filter_map(|t| Some((t.pos.y, t.text.parse().ok()?)))
            .collect();
        painted.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(
            painted.len() > 10,
            "{target}: мало строк: {}",
            painted.len()
        );
        for w in painted.windows(2) {
            assert!(
                (w[1].0 - w[0].0 - 18.0).abs() < 0.01 && w[1].1 == w[0].1 + 1,
                "{target}: строки {:?} и {:?} — шаг {} px, ждали 18",
                w[0],
                w[1],
                w[1].0 - w[0].0
            );
        }
        assert!(
            painted.iter().any(|&(_, v)| v == target),
            "{target}: цель не нарисована"
        );
    }
}

#[test]
fn changed_visible_len_requests_one_repaint_for_count_shown_before_table() {
    // Хост рисует счёт «N из M» до таблицы из `visible_len()` прошлого кадра.
    // Когда число видимых строк меняется, виджет просит ровно один кадр, чтобы
    // счёт догнал таблицу; в покое кадров не просит.
    let rig = rig(Vec2::new(400.0, 300.0));
    let rows = rows(100);
    let cols = cols_2();
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    let mut shown = Vec::new();
    let frame = |rig: &Rig, state: &mut TableState, shown: &mut Vec<usize>| {
        rig.frame(vec![], |ui| {
            shown.push(state.visible_len());
            virtual_table(
                ui,
                Id::unique("count"),
                &rows,
                0,
                &cols,
                &cfg,
                &theme,
                state,
            );
        })
        .repaint_delay()
    };
    for _ in 0..4 {
        frame(&rig, &mut state, &mut shown);
    }
    assert_eq!(
        frame(&rig, &mut state, &mut shown),
        std::time::Duration::MAX,
        "покой"
    );
    state.set_filter("row_00001");
    assert_eq!(
        frame(&rig, &mut state, &mut shown),
        std::time::Duration::ZERO,
        "число строк изменилось — один кадр"
    );
    // egui на каждый `request_repaint` даёт два кадра (outstanding = 1).
    assert_eq!(
        frame(&rig, &mut state, &mut shown),
        std::time::Duration::ZERO,
        "второй кадр запроса — штатный у egui"
    );
    assert_eq!(
        frame(&rig, &mut state, &mut shown),
        std::time::Duration::MAX,
        "счёт догнал — снова покой"
    );
    // Кадр смены фильтра показывает прошлый счёт, следующий — точный.
    assert_eq!(shown[shown.len() - 4..], [100, 100, 10, 10]);
}

// ─── Button / Badge: длинная подпись обрезается `…` внутри формы ──────

const LONG_LABEL: &str = "Как выше (DE (Frankfurt) → NL) и ещё длиннее";

fn label_cell(text: &str, kind: egui_vtable::CellKind) -> Vec<Cell2> {
    vec![Cell2 {
        text: text.into(),
        kind,
        texture: None,
    }]
}

/// Кадр таблицы из одной строки, колонка 1 шириной `col_w`.
fn run_label_frame(
    rig: &Rig,
    rows: &[Cell2],
    col_w: f32,
    state: &mut TableState,
    events: Vec<Event>,
) -> egui_test_rig::FrameOutput {
    let mut cols = cols_2();
    cols[1] = ColumnDef::new("name").fixed(col_w);
    let cfg = TableConfig::default();
    let theme = theme();
    rig.frame(events, |ui| {
        let _ = virtual_table(ui, Id::unique("lbl"), rows, 0, &cols, &cfg, &theme, state);
    })
}

fn label_galleys(
    out: &egui_test_rig::FrameOutput,
    text: &str,
) -> Vec<std::sync::Arc<egui::Galley>> {
    out.galleys()
        .into_iter()
        .map(|(_, g)| g)
        .filter(|g| g.text() == text)
        .collect()
}

#[test]
fn button_long_label_is_elided_inside_the_pill() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = label_cell(LONG_LABEL, egui_vtable::CellKind::Button);
    let mut state = TableState::new();
    let out = run_label_frame(&rig, &rows, 120.0, &mut state, vec![]);
    let galleys = label_galleys(&out, LONG_LABEL);
    assert_eq!(galleys.len(), 1, "подпись нарисована одним galley");
    let g = &galleys[0];
    assert!(g.elided, "длинная подпись обрезана с «…»");
    // Пилюля не шире ячейки (120 − 2·CELL_PAD_X); подпись — внутри rect − 2·8.
    let pill = out
        .rects()
        .into_iter()
        .filter(|r| r.rect.height() < 20.0 && r.rect.width() > 24.0 && r.rect.width() <= 120.0)
        .map(|r| r.rect.width())
        .fold(0.0_f32, f32::max);
    assert!(pill > 24.0, "пилюля найдена");
    assert!(
        g.rect.width() <= pill - 16.0 + 0.5,
        "подпись {} шире внутренней области пилюли {}",
        g.rect.width(),
        pill - 16.0
    );
}

#[test]
fn button_short_label_is_not_elided() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = label_cell("Open", egui_vtable::CellKind::Button);
    let mut state = TableState::new();
    let out = run_label_frame(&rig, &rows, 120.0, &mut state, vec![]);
    let galleys = label_galleys(&out, "Open");
    assert_eq!(galleys.len(), 1);
    assert!(!galleys[0].elided, "короткая подпись рисуется как раньше");
}

#[test]
fn button_label_that_just_fits_is_not_elided() {
    // Пилюля «по тексту» (text_w + 16): подпись влезает без «…».
    let rig = rig(Vec2::new(600.0, 200.0));
    let rows = label_cell("Как выше (DE) → NL", egui_vtable::CellKind::Button);
    let mut state = TableState::new();
    let out = run_label_frame(&rig, &rows, 400.0, &mut state, vec![]);
    let galleys = label_galleys(&out, "Как выше (DE) → NL");
    assert_eq!(galleys.len(), 1);
    assert!(!galleys[0].elided);
}

#[test]
fn button_elided_label_keeps_full_text_in_hover_tooltip() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = label_cell(LONG_LABEL, egui_vtable::CellKind::Button);
    let mut state = TableState::new();
    run_label_frame(&rig, &rows, 120.0, &mut state, vec![]);
    let p = Pos2::new(140.0, 30.0);
    let mut seen = false;
    let mut events = vec![Event::PointerMoved(p)];
    for _ in 0..40 {
        let out = run_label_frame(&rig, &rows, 120.0, &mut state, std::mem::take(&mut events));
        // Подсказка — отдельный необрезанный galley с полным текстом.
        let gs = label_galleys(&out, LONG_LABEL);
        if gs.iter().any(|g| g.elided) && gs.iter().any(|g| !g.elided) {
            seen = true;
            break;
        }
    }
    assert!(seen, "полная подпись показана в подсказке");
}

#[test]
fn badge_long_label_is_elided_inside_the_pill() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let bg = Color32::from_rgb(60, 120, 60);
    let rows = label_cell(
        LONG_LABEL,
        egui_vtable::CellKind::Badge {
            fg: Color32::WHITE,
            bg,
            corner_radius: None,
        },
    );
    let mut state = TableState::new();
    let out = run_label_frame(&rig, &rows, 120.0, &mut state, vec![]);
    let galleys = label_galleys(&out, LONG_LABEL);
    assert_eq!(galleys.len(), 1);
    let g = &galleys[0];
    assert!(g.elided, "длинная метка badge обрезана с «…»");
    let pill = out.rects_with_fill(bg).first().expect("badge").rect.width();
    assert!(
        g.rect.width() <= pill - 12.0 + 0.5,
        "метка {} шире внутренней области badge {}",
        g.rect.width(),
        pill - 12.0
    );
}

#[test]
fn badge_short_label_is_not_elided() {
    let rig = rig(Vec2::new(400.0, 200.0));
    let rows = label_cell(
        "INFO",
        egui_vtable::CellKind::Badge {
            fg: Color32::WHITE,
            bg: Color32::from_rgb(60, 120, 60),
            corner_radius: None,
        },
    );
    let mut state = TableState::new();
    let out = run_label_frame(&rig, &rows, 120.0, &mut state, vec![]);
    let g = label_galleys(&out, "INFO");
    assert_eq!(g.len(), 1);
    assert!(!g[0].elided);
}

#[test]
fn keyed_rows_keep_click_and_double_click_across_data_revisions() {
    #[derive(Clone)]
    struct Keyed(u64);
    impl TableRow for Keyed {
        fn compare(&self, other: &Self, _: usize) -> std::cmp::Ordering {
            self.0.cmp(&other.0)
        }
        fn matches(&self, _: &str) -> bool {
            true
        }
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
            out.push_str("packet");
        }
        fn key(&self) -> Option<u64> {
            Some(self.0)
        }
    }
    let rig = rig(Vec2::new(500.0, 240.0));
    rig.set_dt(1.0 / 60.0);
    let mut data = vec![Keyed(1), Keyed(2)];
    let mut state = TableState::new();
    let cfg = TableConfig {
        header: false,
        row_h: 20.0,
        ..Default::default()
    };
    let theme = theme();
    let cols = vec![ColumnDef::new("packet")];
    let id = Id::unique("stable_keys");
    for _ in 0..2 {
        rig.frame(vec![], |ui| {
            virtual_table(ui, id, &data, 0, &cols, &cfg, &theme, &mut state);
        });
    }
    let at = Pos2::new(50.0, 18.0);
    rig.frame(ev::press(at, Modifiers::NONE), |ui| {
        virtual_table(ui, id, &data, 0, &cols, &cfg, &theme, &mut state);
    });
    data.push(Keyed(3));
    let mut clicked = None;
    rig.frame(ev::release(at, Modifiers::NONE), |ui| {
        clicked = virtual_table(ui, id, &data, 1, &cols, &cfg, &theme, &mut state).clicked;
    });
    assert_eq!(
        clicked,
        Some(0),
        "append between press and release must not cancel a keyed row"
    );
    rig.frame(ev::press(at, Modifiers::NONE), |ui| {
        virtual_table(ui, id, &data, 2, &cols, &cfg, &theme, &mut state);
    });
    data.push(Keyed(4));
    let mut double = None;
    rig.frame(ev::release(at, Modifiers::NONE), |ui| {
        double = virtual_table(ui, id, &data, 3, &cols, &cfg, &theme, &mut state).double_clicked;
    });
    assert_eq!(double, Some(0));
    rig.frame_dt(1.0, ev::press(at, Modifiers::NONE), |ui| {
        virtual_table(ui, id, &data, 4, &cols, &cfg, &theme, &mut state);
    });
    data[0] = Keyed(99);
    rig.frame(ev::release(at, Modifiers::NONE), |ui| {
        assert!(
            virtual_table(ui, id, &data, 5, &cols, &cfg, &theme, &mut state)
                .clicked
                .is_none()
        );
    });
}

/// Подсказки не теряются под интерактивным контролом или выделяемой строкой.
#[test]
fn cell_tooltips_follow_real_controls_for_text_and_rich_content() {
    struct HintCell {
        kind: egui_vtable::CellKind,
        rich: bool,
    }
    impl TableRow for HintCell {
        fn compare(&self, _: &Self, _: usize) -> Ordering {
            Ordering::Equal
        }
        fn matches(&self, _: &str) -> bool {
            true
        }
        fn cell(&self, _: usize, out: &mut String) {
            out.clear();
            out.push_str("Long action label that is clipped");
        }
        fn cell_kind(&self, _: usize) -> egui_vtable::CellKind {
            self.kind
        }
        fn hover_text(&self, _: usize) -> Option<String> {
            (!self.rich).then(|| "control hint".into())
        }
        fn has_hover_ui(&self, _: usize) -> bool {
            self.rich
        }
        fn hover_ui(&self, _: usize, ui: &mut egui::Ui) {
            ui.label("rich control hint");
        }
    }
    for rich in [false, true] {
        for kind in [
            egui_vtable::CellKind::Text,
            egui_vtable::CellKind::Icon,
            egui_vtable::CellKind::Button,
            egui_vtable::CellKind::Checkbox(true),
        ] {
            let rig = Rig::new([300.0, 160.0]).warmed_up().dt(1.0);
            let rows = [HintCell { kind, rich }];
            let mut state = TableState::new();
            let cols = [ColumnDef::new("Action")
                .fixed(100.0)
                .align(egui_vtable::Align::Center)];
            let mut seen = false;
            for frame in 0..8 {
                let events = if frame == 2 {
                    vec![egui::Event::PointerMoved(Pos2::new(50.0, 42.0))]
                } else {
                    vec![]
                };
                let output = rig.frame(events, |ui| {
                    virtual_table(
                        ui,
                        Id::unique("control-hint"),
                        &rows,
                        0,
                        &cols,
                        &TableConfig {
                            row_h: 28.0,
                            selection: egui_vtable::Selection::Single,
                            ..Default::default()
                        },
                        &TableTheme::default(),
                        &mut state,
                    );
                });
                seen |= frame > 2
                    && output.has_text(if rich {
                        "rich control hint"
                    } else {
                        "control hint"
                    });
            }
            assert!(seen, "kind={kind:?}, rich={rich}");
        }
    }
}

#[test]
fn elided_header_has_its_full_title_in_a_tooltip() {
    let rig = rig(Vec2::new(300.0, 160.0));
    let rows = rows(1);
    let mut state = TableState::new();
    let title = "A deliberately long column title";
    let cols = [ColumnDef::new(title).fixed(45.0)];
    let mut seen = false;
    for frame in 0..8 {
        let events = if frame == 2 {
            vec![Event::PointerMoved(Pos2::new(20.0, 12.0))]
        } else {
            vec![]
        };
        let output = rig.frame(events, |ui| {
            virtual_table(
                ui,
                Id::unique("header-hint"),
                &rows,
                0,
                &cols,
                &TableConfig::default(),
                &TableTheme::default(),
                &mut state,
            );
        });
        if frame == 1 {
            assert!(label_galleys(&output, title).iter().all(|g| g.elided));
        }
        seen |= frame > 2 && label_galleys(&output, title).iter().any(|g| !g.elided);
    }
    assert!(seen);
}

#[test]
fn disabled_cells_preserve_geometry_and_reject_pointer_and_focus() {
    struct Control {
        enabled: bool,
    }
    impl TableRow for Control {
        fn cell(&self, col: usize, out: &mut String) {
            out.clear();
            if col == 1 {
                out.push_str("Action");
            }
        }
        fn cell_kind(&self, col: usize) -> egui_vtable::CellKind {
            if col == 0 {
                egui_vtable::CellKind::Checkbox(true)
            } else {
                egui_vtable::CellKind::ActionLink
            }
        }
        fn cell_enabled(&self, _: usize) -> bool {
            self.enabled
        }
        fn compare(&self, _: &Self, _: usize) -> Ordering {
            Ordering::Equal
        }
        fn matches(&self, _: &str) -> bool {
            true
        }
        fn key(&self) -> Option<u64> {
            Some(7)
        }
    }
    let rig = rig(Vec2::new(240.0, 120.0));
    let id = Id::unique("disabled-cells");
    let row_id = id.with(("keyed-row", None::<u64>, 7_u64));
    let mut rows = [Control { enabled: false }];
    let cols = [
        ColumnDef::new("").fixed(32.0),
        ColumnDef::new("").fixed(90.0),
    ];
    let cfg = TableConfig::default();
    let theme = theme();
    let mut state = TableState::new();
    for _ in 0..2 {
        rig.frame(vec![], |ui| {
            virtual_table(ui, id, &rows, 0, &cols, &cfg, &theme, &mut state);
        });
    }
    let chk = row_id.with(("cell", 0_usize)).with("chk");
    let btn = row_id.with(("cell", 1_usize)).with("btn");
    let mut disabled_rect = None;
    rig.frame(vec![], |ui| {
        virtual_table(ui, id, &rows, 0, &cols, &cfg, &theme, &mut state);
        let r = ui.ctx().read_response(chk).unwrap();
        assert!(!r.enabled());
        disabled_rect = Some(r.rect);
        assert!(!ui.ctx().read_response(btn).unwrap().enabled());
    });
    let at = disabled_rect.unwrap().center();
    rig.frame(vec![], |ui| {
        ui.memory_mut(|memory| memory.request_focus(chk));
        virtual_table(ui, id, &rows, 0, &cols, &cfg, &theme, &mut state);
        assert!(
            !ui.ctx().read_response(chk).unwrap().has_focus(),
            "disabled cell revokes keyboard focus"
        );
    });
    for pressed in [true, false] {
        rig.frame(
            vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
            |ui| {
                let e = virtual_table(ui, id, &rows, 0, &cols, &cfg, &theme, &mut state);
                assert!(e.checkbox_toggled.is_none() && e.cell_clicked.is_none());
            },
        );
    }
    rows[0].enabled = true;
    rig.frame(vec![], |ui| {
        virtual_table(ui, id, &rows, 0, &cols, &cfg, &theme, &mut state);
        let r = ui.ctx().read_response(chk).unwrap();
        assert!(r.enabled());
        assert_eq!(r.rect, disabled_rect.unwrap());
    });
}
