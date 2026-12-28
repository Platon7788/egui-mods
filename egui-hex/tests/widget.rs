//! Headless-тесты виджета: отрисовка, геометрия, прокрутка, выделение,
//! правка, поиск, регионы, детект, overview, закладки, вырожденные случаи.

mod common;

use common::*;
use egui::{Color32, Event, Key, Modifiers, Pos2, Shape, Vec2};
use egui_hex::layout::Hit;
use egui_hex::{
    BytesPerRow, Column, CopyFormat, EditMode, HexConfig, HexState, HexTarget, HexView, Hint,
    OverviewMode, Radix, Region, RegionKind, ScrollAlign, SearchQuery, TextEncoding, Unit,
};
use egui_test_rig::run_frame;

const W: f32 = 900.0;
const H: f32 = 400.0;

fn rig() -> Rig {
    Rig::new(Vec2::new(W, H))
}

// ─── Отрисовка ─────────────────────────────────────────────────────────

#[test]
fn draws_only_visible_rows_inside_rect() {
    let src = gen_bytes(1 << 20, 1);
    let rig = rig();
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    // Ячеек hex-текста ≈ видимые строки × 16, не миллион.
    let hex_cells = f
        .text_positions()
        .iter()
        .filter(|(t, _)| t.len() == 2 && t.chars().all(|c| c.is_ascii_hexdigit()))
        .count();
    let rows = f.ev.shown_rows;
    assert!(rows > 5 && rows < 40, "rows {rows}");
    assert!(hex_cells >= rows * 16, "{hex_cells} < {}", rows * 16);
    assert!(hex_cells <= (rows + 2) * 16 + 16, "{hex_cells}");
    // Ничего за пределами внешнего прямоугольника: клип каждой фигуры —
    // внутри outer, а фигуры без клипа по body — внутри outer сами.
    for cs in &f.shapes {
        assert!(
            g.outer
                .expand(1.0)
                .contains_rect(cs.clip_rect.intersect(g.outer.expand(1.0))),
            "клип {:?} вне {:?}",
            cs.clip_rect,
            g.outer
        );
        let r = cs.shape.visual_bounding_rect();
        if r.is_positive() && !matches!(cs.shape, Shape::Noop) {
            let visible = r.intersect(cs.clip_rect);
            if !visible.is_positive() {
                continue; // полностью отрезано клипом
            }
            assert!(
                g.outer.expand(1.0).contains_rect(visible),
                "фигура {:?} с клипом {:?} видима вне {:?}",
                r,
                cs.clip_rect,
                g.outer
            );
        }
    }
    // Текст не заезжает под скроллбар и overview.
    let sb = g.scroll.unwrap();
    for (_, p) in f.text_positions() {
        assert!(p.x < sb.left(), "текст под скроллбаром: {p:?}");
        assert!(
            p.x < g.overview.unwrap().left(),
            "текст под overview: {p:?}"
        );
    }
    // Заголовок: подписи колонок (текст подписи — дело потребителя, сверяем
    // положение) и смещения 00..0F над ячейками данных.
    let hdr = g.header.unwrap();
    let header_texts: Vec<(String, Pos2)> = f
        .text_positions()
        .into_iter()
        .filter(|(_, p)| hdr.y_range().contains(p.y + g.row_h * 0.5))
        .collect();
    assert!(
        header_texts
            .iter()
            .any(|(t, p)| p.x >= g.addr_x - 1.0 && p.x < g.data_x && !t.is_empty()),
        "нет подписи над адресной колонкой: {header_texts:?}"
    );
    assert!(
        header_texts
            .iter()
            .any(|(t, p)| p.x >= g.text_x.unwrap() - 1.0 && !t.is_empty()),
        "нет подписи над текстовой колонкой: {header_texts:?}"
    );
    let strs = f.texts();
    assert!(strs.iter().filter(|s| *s == "0F").count() >= 1);
}

#[test]
fn stable_frame_has_no_layouts_and_no_reads() {
    let src = gen_bytes(1 << 16, 2);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    let l0 = st.glyph_layouts();
    let r0 = st.window_reads();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.glyph_layouts(), l0, "стабильный кадр раскладывает текст");
    assert_eq!(st.window_reads(), r0, "стабильный кадр перечитывает окно");
    // Смена шрифта — сброс и новые раскладки.
    st.set_font_size(Some(16.0));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.glyph_layouts() > l0);
}

#[test]
fn huge_source_precise_scroll_and_goto_end() {
    let src = Virtual::new(1u64 << 40, 0x7FF6_0000_0000);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.goto_offset((1u64 << 40) - 1);
    let f = rig.frame(&src, &mut st, vec![]);
    assert_eq!(f.ev.navigated, Some(0x7FF6_0000_0000 + (1u64 << 40) - 1));
    let vp = st.viewport_offsets().unwrap();
    assert!(vp.contains(&((1u64 << 40) - 1)), "{vp:?}");
    assert_eq!(vp.end, 1u64 << 40);
    // Последняя строка видна; ширина адреса — по максимальному адресу (12 цифр).
    let d = st.geometry().unwrap().addr_digits;
    assert_eq!(d, 12);
    let strs = f.texts();
    let last_addr = format!("{:0d$X}", 0x7FF6_0000_0000u64 + (1u64 << 40) - 16);
    assert!(strs.contains(&last_addr), "{strs:?}");
    // Колесо вверх на 3 строки — точно на 3.
    let before = st.scroll_row();
    rig.frame(
        &src,
        &mut st,
        vec![
            Event::PointerMoved(Pos2::new(300.0, 200.0)),
            ev::wheel(Vec2::new(0.0, 54.0), Modifiers::NONE),
        ],
    );
    rig.idle(&src, &mut st, 30);
    assert!(st.scroll_row() < before);
    let moved = before - st.scroll_row();
    assert!(
        (2.5..=3.5).contains(&moved),
        "54 px = 3 строки, сдвиг {moved}"
    );
    // Курсор в самом конце, а вниз — не паникует.
    rig.focus(&src, &mut st);
    st.set_cursor_offset((1u64 << 40) - 1);
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), (1u64 << 40) - 1);
}

#[test]
fn holes_render_as_question_marks() {
    let mut src = Virtual::new(1 << 14, 0);
    src.holes.push(1); // страница 0x1000..0x2000
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.goto_offset(0x1000);
    let f = rig.frame(&src, &mut st, vec![]);
    let strs = f.texts();
    assert!(strs.iter().filter(|s| *s == "??").count() >= 16, "{strs:?}");
    // Копирование через дырку не паникует.
    rig.focus(&src, &mut st);
    st.select_offsets(0xFF0..0x1010);
    let f = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert!(f.copied_text().is_some());
}

#[test]
fn empty_single_byte_and_tiny_rect_do_not_panic() {
    let rig = rig();
    let mut st = HexState::new();
    let empty: Vec<u8> = vec![];
    let f = rig.frame(&empty, &mut st, vec![]);
    assert_eq!(f.ev.shown_rows, 0);
    rig.focus(&empty, &mut st);
    rig.frame(&empty, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    rig.frame(&empty, &mut st, key(Key::A, Modifiers::COMMAND));
    let one = vec![0x41u8];
    let f = rig.frame(&one, &mut st, vec![]);
    assert_eq!(f.ev.shown_rows, 1);
    assert!(f.texts().iter().any(|s| s == "41"));
    let tiny = Rig::new(Vec2::new(30.0, 10.0));
    tiny.frame(&one, &mut st, vec![]);
    let small = Rig::new(Vec2::new(120.0, 60.0));
    let src = gen_bytes(4096, 3);
    small.frame(&src, &mut st, vec![]);
}

#[test]
fn radix_unit_widths_and_readonly() {
    let src = gen_bytes(4096, 4);
    let mut rig = rig();
    rig.cfg.radix = Radix::Dec;
    rig.cfg.unit = Unit::U32;
    rig.cfg.bytes_per_row = BytesPerRow::Fixed(16);
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    assert_eq!(g.cells, 4);
    assert_eq!(g.cell_chars, 10);
    // Значения десятичные, 10 знаков.
    let v = u32::from_le_bytes([src[0], src[1], src[2], src[3]]);
    let want = format!("{v:010}");
    assert!(f.texts().contains(&want), "{want}");
    // Курсор по юниту; правка запрещена.
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0);
    rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 4);
    rig.frame(&src, &mut st, key(Key::F2, Modifiers::NONE));
    assert!(!st.is_editing());
    let p0 = st.patches().len();
    rig.frame(&src, &mut st, text("A"));
    assert_eq!(st.patches().len(), p0);
}

// ─── Выделение и курсор ────────────────────────────────────────────────

#[test]
fn click_shift_click_drag_and_select_all() {
    let src = gen_bytes(4096, 5);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let p = data_cell_center(&st, 0x23);
    let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.cursor_moved, Some(0x23));
    assert_eq!(st.cursor_offset(), 0x23);
    assert_eq!(st.column(), Column::Data);
    // Shift+клик — диапазон от якоря.
    let p2 = data_cell_center(&st, 0x31);
    let f = rig.frame(&src, &mut st, ev::click(p2, Modifiers::SHIFT));
    assert!(f.ev.selection_changed);
    assert_eq!(st.selection_offsets(), Some(0x23..0x32));
    // Клик по тексту — колонка Text, выделение снято.
    let t = text_cell_center(&st, 0x05);
    rig.frame(&src, &mut st, ev::click(t, Modifiers::NONE));
    assert_eq!(st.column(), Column::Text);
    assert_eq!(st.cursor_offset(), 5);
    assert_eq!(st.selection_offsets(), None);
    // Drag справа налево.
    let a = data_cell_center(&st, 0x40);
    let b = data_cell_center(&st, 0x1a);
    drag(&rig, &src, &mut st, a, b, Modifiers::NONE);
    assert_eq!(st.selection_offsets(), Some(0x1a..0x41));
    assert_eq!(st.cursor_offset(), 0x1a);
    // Ctrl+A.
    rig.focus(&src, &mut st);
    rig.frame(&src, &mut st, key(Key::A, Modifiers::COMMAND));
    assert_eq!(st.selection_offsets(), Some(0..4096));
    // Esc снимает выделение.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert_eq!(st.selection_offsets(), None);
    // Контур выделения рисуется (замкнутая линия) для многострочного.
    st.select_offsets(0x0a..0x35);
    let f = rig.frame(&src, &mut st, vec![]);
    let paths = f
        .flat()
        .into_iter()
        .filter(|s| matches!(s, Shape::Path(p) if p.closed))
        .count();
    assert!(paths >= 2, "контуры данных и текста: {paths}");
}

#[test]
fn keyboard_navigation_with_shift_extends() {
    let src = gen_bytes(4096, 6);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x10);
    rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0x11);
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    assert_eq!(st.cursor_offset(), 0x21);
    assert_eq!(st.selection_offsets(), Some(0x11..0x22));
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::SHIFT));
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::SHIFT));
    assert_eq!(st.cursor_offset(), 0x01);
    assert_eq!(
        st.selection_offsets(),
        Some(0x01..0x12),
        "назад через якорь"
    );
    rig.frame(&src, &mut st, key(Key::End, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0x0F);
    assert_eq!(st.selection_offsets(), None);
    rig.frame(&src, &mut st, key(Key::Home, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0x00);
    rig.frame(&src, &mut st, key(Key::End, Modifiers::COMMAND));
    assert_eq!(st.cursor_offset(), 4095);
    assert!(
        st.viewport_offsets().unwrap().contains(&4095),
        "курсор виден"
    );
    rig.frame(&src, &mut st, key(Key::PageUp, Modifiers::NONE));
    assert!(st.cursor_offset() < 4095 - 16 * 5);
    rig.frame(&src, &mut st, key(Key::Home, Modifiers::COMMAND));
    assert_eq!(st.cursor_offset(), 0);
    // Tab переключает колонку.
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    assert_eq!(st.column(), Column::Text);
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    assert_eq!(st.column(), Column::Data);
}

#[test]
fn double_click_selects_group_region_or_row() {
    let src = gen_bytes(4096, 7);
    let mut rig = rig();
    rig.cfg.edit = EditMode::ReadOnly;
    rig.regions
        .add(Region::new(0x100..0x140, Color32::RED, "hdr").kind(RegionKind::Struct));
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    // Группа (4 байта).
    let p = data_cell_center(&st, 0x26);
    let f = double_click(&rig, &src, &mut st, p, Modifiers::NONE);
    assert_eq!(f.ev.double_clicked, Some((0x26, Column::Data)));
    assert_eq!(st.selection_offsets(), Some(0x24..0x28));
    // Регион.
    let p = data_cell_center(&st, 0x105);
    double_click(&rig, &src, &mut st, p, Modifiers::NONE);
    assert_eq!(st.selection_offsets(), Some(0x100..0x140));
    // Тройной клик — строка.
    rig.idle(&src, &mut st, 60);
    let p = data_cell_center(&st, 0x35);
    rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    assert_eq!(st.selection_offsets(), Some(0x30..0x40));
}

#[test]
fn context_menu_targets() {
    let src = gen_bytes(4096, 8);
    let mut rig = rig();
    let id = rig
        .regions
        .add(Region::new(0x10..0x20, Color32::GREEN, "r"));
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let p = data_cell_center(&st, 0x12);
    let f = rig.frame(&src, &mut st, ev::right_click(p, Modifiers::NONE));
    match f.ev.context {
        Some((HexTarget::Byte { addr, region }, _)) => {
            assert_eq!(addr, 0x12);
            assert_eq!(region, Some(id));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(st.cursor_offset(), 0x12, "ПКМ ставит курсор");
    let g = st.geometry().unwrap().clone();
    let f = rig.frame(
        &src,
        &mut st,
        ev::right_click(
            Pos2::new(g.addr_x + 3.0, g.body.top() + 5.0),
            Modifiers::NONE,
        ),
    );
    assert!(matches!(f.ev.context, Some((HexTarget::Address(0), _))));
    let f = rig.frame(
        &src,
        &mut st,
        ev::right_click(g.header.unwrap().center(), Modifiers::NONE),
    );
    assert!(matches!(f.ev.context, Some((HexTarget::Header, _))));
}

// ─── Правка ────────────────────────────────────────────────────────────

/// Правка — opt-in: при `HexConfig::default()` виджет read-only.
#[test]
fn editing_is_opt_in_by_default() {
    assert_eq!(HexConfig::default().edit, EditMode::ReadOnly);
    let src = gen_bytes(4096, 9);
    let mut rig = rig();
    rig.cfg.edit = HexConfig::default().edit;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x10);
    rig.frame(&src, &mut st, key(Key::F2, Modifiers::NONE));
    rig.frame(&src, &mut st, text("A"));
    rig.frame(&src, &mut st, text("B"));
    let p = data_cell_center(&st, 0x20);
    double_click(&rig, &src, &mut st, p, Modifiers::NONE);
    let f = rig.frame(&src, &mut st, vec![Event::Paste("4142".into())]);
    assert!(!f.ev.paste_rejected, "вставка молча игнорируется");
    let f = rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    assert!(st.patches().is_empty());
    assert!(!st.is_editing());
    assert!(!f.ev.patches_changed);
}

#[test]
fn explicit_edit_nibbles_commit_and_undo() {
    let src = gen_bytes(4096, 9);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x10);
    // Без входа в правку набор ничего не меняет.
    rig.frame(&src, &mut st, text("a"));
    assert!(st.patches().is_empty());
    // F2 → правка, два нибла → байт, курсор дальше.
    rig.frame(&src, &mut st, key(Key::F2, Modifiers::NONE));
    assert!(st.is_editing());
    rig.frame(&src, &mut st, text("a"));
    assert!(st.patches().is_empty(), "один нибл ещё не байт");
    let f = rig.frame(&src, &mut st, text("b"));
    assert!(f.ev.patches_changed);
    assert_eq!(st.patches().get(0x10), Some(0xAB));
    assert_eq!(st.cursor_offset(), 0x11);
    // Уход с одним ниблом — верхний нибл коммитится.
    rig.frame(&src, &mut st, text("c"));
    rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::NONE));
    assert_eq!(st.patches().get(0x11), Some(0xC0 | (src[0x11] & 0x0F)));
    assert_eq!(st.cursor_offset(), 0x12);
    // Esc отбрасывает нибл и выходит.
    rig.frame(&src, &mut st, text("d"));
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert!(!st.is_editing());
    assert!(!st.patches().is_patched(0x12));
    // Патченный байт рисуется цветом патча.
    let f = rig.frame(&src, &mut st, vec![]);
    let patched = f
        .flat()
        .into_iter()
        .any(|s| matches!(s, Shape::Text(t) if t.galley.text() == "AB" && t.override_text_color == Some(rig.theme.patched)));
    assert!(patched);
    // Undo — оба патча (коалесценция: разные байты подряд, в пределах 1 с).
    let n = st.undo_stack().undo_count();
    assert!(n >= 1);
    rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    if n == 1 {
        assert!(st.patches().is_empty(), "одна запись — оба байта");
    } else {
        rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
        assert!(st.patches().is_empty());
    }
    // Redo.
    rig.frame(&src, &mut st, key(Key::Y, Modifiers::COMMAND));
    assert!(!st.patches().is_empty());
    // Backspace откатывает байт.
    st.set_cursor_offset(0x10);
    rig.frame(&src, &mut st, key(Key::Backspace, Modifiers::NONE));
    assert!(!st.patches().is_patched(0x10));
}

#[test]
fn direct_mode_readonly_and_text_column_edit() {
    let src = gen_bytes(4096, 10);
    let mut rig = rig();
    rig.cfg.edit = EditMode::Direct;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0);
    rig.frame(&src, &mut st, text("f"));
    rig.frame(&src, &mut st, text("f"));
    assert_eq!(st.patches().get(0), Some(0xFF));
    // Текстовая колонка: символ → байт.
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    assert_eq!(st.column(), Column::Text);
    rig.frame(&src, &mut st, text("Z"));
    assert_eq!(st.patches().get(1), Some(b'Z'));
    assert_eq!(st.cursor_offset(), 2);
    // Не-Latin-1 символ игнорируется.
    rig.frame(&src, &mut st, text("Ж"));
    assert_eq!(st.cursor_offset(), 2);
    // ReadOnly — ничего.
    rig.cfg.edit = EditMode::ReadOnly;
    st.clear_patches();
    rig.frame(&src, &mut st, key(Key::F2, Modifiers::NONE));
    rig.frame(&src, &mut st, text("A"));
    assert!(st.patches().is_empty());
    rig.frame(&src, &mut st, key(Key::Backspace, Modifiers::NONE));
    assert!(st.patches().is_empty());
}

#[test]
fn paste_hex_and_text_overwrites() {
    let src = gen_bytes(4096, 11);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x20);
    let f = rig.frame(&src, &mut st, vec![Event::Paste("DE AD BE EF".into())]);
    assert!(f.ev.patches_changed);
    let runs = st.patches().runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].offset, 0x20);
    assert_eq!(runs[0].bytes, vec![0xDE, 0xAD, 0xBE, 0xEF]);
    assert_eq!(st.selection_offsets(), Some(0x20..0x24));
    // Вставка в выделение — не длиннее выделения.
    st.select_offsets(0x40..0x42);
    rig.frame(&src, &mut st, vec![Event::Paste("Hello".into())]);
    assert_eq!(st.patches().get(0x40), Some(b'H'));
    assert_eq!(st.patches().get(0x41), Some(b'e'));
    assert!(!st.patches().is_patched(0x42));
    // Одна запись undo на вставку.
    let n = st.undo_stack().undo_count();
    rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    assert_eq!(st.undo_stack().undo_count(), n - 1);
    assert!(!st.patches().is_patched(0x40));
}

#[test]
fn copy_formats_and_copy_as() {
    let src: Vec<u8> = (0..64u8).collect();
    let mut rig = rig();
    rig.cfg.copy_format = CopyFormat::HexSpaced;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.select_offsets(1..4);
    let f = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert_eq!(f.copied_text().as_deref(), Some("01 02 03"));
    assert!(f.ev.copied);
    // Без выделения — байт под курсором.
    st.set_cursor_offset(5);
    let f = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert_eq!(f.copied_text().as_deref(), Some("05"));
    // Ctrl+Shift+C открывает меню.
    rig.frame(
        &src,
        &mut st,
        key(Key::C, Modifiers::COMMAND | Modifiers::SHIFT),
    );
    assert!(st.overlay_open());
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.idle(&src, &mut st, 2);
    assert!(!st.overlay_open());
}

// ─── Регионы и детект ──────────────────────────────────────────────────

#[test]
fn regions_paint_bands_and_navigate() {
    let mut src = vec![0u8; 4096];
    src[0x40..0x50].fill(0x41);
    let mut rig = rig();
    rig.regions
        .add(Region::new(0x100..0x140, Color32::RED, "sec").layer(0));
    rig.regions
        .add(Region::new(0x110..0x118, Color32::GREEN, "fn").layer(1));
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let band_red = rig.theme.region_band(Color32::RED);
    let band_green = rig.theme.region_band(Color32::GREEN);
    let rects = f.rects();
    assert!(rects.iter().any(|r| r.fill == band_red));
    assert!(rects.iter().any(|r| r.fill == band_green));
    // Торцы: у полосы верхнего региона есть скруглённые углы.
    assert!(
        rects
            .iter()
            .any(|r| r.fill == band_green && r.corner_radius.nw > 0)
    );
    // Alt+↓ — к границе региона.
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0);
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x100);
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x110);
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x100);
    // Обычная стрелка вниз всё ещё работает.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_offset(), 0x110);
}

#[test]
fn detect_strings_pointers_and_hint() {
    let mut src = vec![0u8; 4096];
    src[0x20..0x2B].copy_from_slice(b"Hello world");
    // Указатель на 0x100 по смещению 0x40 (u64 LE).
    src[0x40..0x48].copy_from_slice(&0x100u64.to_le_bytes());
    let mut rig = rig();
    rig.cfg.detect.pointer_size = 8;
    rig.cfg.detect.pointer_align = 8;
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let strs_colored = f
        .flat()
        .into_iter()
        .filter(|s| matches!(s, Shape::Text(t) if t.override_text_color == Some(rig.theme.detect_string)))
        .count();
    assert!(strs_colored >= 11, "{strs_colored}");
    let ptr_colored = f
        .flat()
        .into_iter()
        .filter(|s| matches!(s, Shape::Text(t) if t.override_text_color == Some(rig.theme.detect_pointer)))
        .count();
    assert!(ptr_colored >= 8, "{ptr_colored}");
    // Enter на указателе — follow.
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x40);
    let f = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    assert_eq!(f.ev.follow, Some(0x100));
    assert_eq!(f.ev.activated, Some(0x40));
    // Подсказка при наведении: строка, регион, хук.
    struct V;
    impl HexView for V {
        fn hint(&self, _a: u64, _b: Option<u8>, out: &mut Hint) -> bool {
            out.text("custom-hint");
            true
        }
    }
    rig.regions
        .add(Region::new(0x20..0x30, Color32::RED, "greeting").kind(RegionKind::String));
    // Без задержки наведения: тест о строках подсказки.
    rig.cfg.tooltip_delay = 0.0;
    let p = data_cell_center(&st, 0x22);
    rig.frame_with(&src, &V, &mut st, vec![Event::PointerMoved(p)]);
    let f = rig.frame_with(&src, &V, &mut st, vec![Event::PointerMoved(p)]);
    let strs = f.texts().join("\n");
    assert!(strs.contains("custom-hint"), "{strs}");
    assert!(strs.contains("greeting"), "{strs}");
    assert!(strs.contains("строка ASCII"), "{strs}");
    assert_eq!(f.ev.hovered, Some(0x22));
}

// ─── Поиск ─────────────────────────────────────────────────────────────

#[test]
fn search_job_runs_over_frames_and_f3_navigates() {
    let mut src = vec![0u8; 1 << 20];
    for &p in &[0x100usize, 0x8000, 0x80000, 0xFFFF0] {
        src[p..p + 4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    }
    let mut rig = rig();
    rig.cfg.search.chunk = 4096;
    rig.cfg.search.budget_ms = 0.01;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.find(
        SearchQuery::Hex("DE AD ?? EF".into()),
        src.len() as u64,
        &rig.cfg,
    );
    let mut frames = 0;
    let mut finished = false;
    while frames < 5000 {
        let f = rig.frame(&src, &mut st, vec![]);
        frames += 1;
        if f.ev.search_finished {
            finished = true;
            break;
        }
    }
    assert!(finished);
    assert!(frames > 1, "бюджет дробит по кадрам");
    assert_eq!(st.search().results, vec![0x100, 0x8000, 0x80000, 0xFFFF0]);
    assert_eq!(st.search().total, 4);
    // F3 от курсора 0 → первое, ещё F3 → второе, Shift+F3 → назад.
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0);
    rig.frame(&src, &mut st, key(Key::F3, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x100);
    assert_eq!(st.selection_offsets(), Some(0x100..0x104));
    rig.frame(&src, &mut st, key(Key::F3, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x8000);
    assert!(st.viewport_offsets().unwrap().contains(&0x8000));
    rig.frame(&src, &mut st, key(Key::F3, Modifiers::SHIFT));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x100);
    // Совпадение выделено; после Esc видна подсветка текущего совпадения.
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.rects().iter().any(|r| r.fill == rig.theme.selection));
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.rects().iter().any(|r| r.fill == rig.theme.search_current));
    // Текст без регистра и целое.
    src[0x200..0x205].copy_from_slice(b"HeLLo");
    st.find(
        SearchQuery::Text {
            text: "hello".into(),
            encoding: TextEncoding::Ascii,
            ignore_case: true,
        },
        src.len() as u64,
        &rig.cfg,
    );
    for _ in 0..5000 {
        if rig.frame(&src, &mut st, vec![]).ev.search_finished {
            break;
        }
    }
    assert!(st.search().results.contains(&0x200));
    st.find(
        SearchQuery::Integer {
            value: 0xEFBE_ADDE,
            width: 4,
            endian: egui_hex::Endian::Little,
        },
        src.len() as u64,
        &rig.cfg,
    );
    for _ in 0..5000 {
        if rig.frame(&src, &mut st, vec![]).ev.search_finished {
            break;
        }
    }
    assert_eq!(st.search().results.len(), 4);
}

// ─── Overview, закладки, история ───────────────────────────────────────

#[test]
fn overview_colors_click_and_viewport() {
    let src = vec![0u8; 1 << 16];
    let mut rig = rig();
    rig.cfg.overview = OverviewMode::Regions;
    rig.regions
        .add(Region::new(0x8000..0xC000, Color32::RED, "r"));
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    let ov = g.overview.unwrap();
    // Есть mesh overview с цветом региона (не фон).
    let has_mesh = f.flat().iter().any(|s| matches!(s, Shape::Mesh(_)));
    assert!(has_mesh);
    // Клик в середину полосы — прокрутка примерно к 50%.
    let p = Pos2::new(ov.center().x, ov.top() + ov.height() * 0.5);
    rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    let vp = st.viewport_offsets().unwrap();
    assert!(vp.start > 0x6000 && vp.start < 0xA000, "{vp:?}");
    // Индикатор viewport есть (rect с цветом overview_viewport).
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(
        f.rects()
            .iter()
            .any(|r| r.fill == rig.theme.overview_viewport)
    );
    // Энтропия дозаполняется по кадрам.
    rig.cfg.overview = OverviewMode::Both;
    rig.cfg.search.budget_ms = 0.01;
    rig.frame(&src, &mut st, vec![]);
    let d0 = st.overview_progress();
    rig.idle(&src, &mut st, 3);
    assert!(st.overview_progress() >= d0);
    rig.idle(&src, &mut st, 500);
    assert_eq!(st.overview_progress(), 1.0);
}

#[test]
fn bookmarks_and_history() {
    let src = gen_bytes(1 << 16, 12);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x123);
    let f = rig.frame(&src, &mut st, key(Key::B, Modifiers::COMMAND));
    assert!(f.ev.bookmarks_changed);
    assert!(st.bookmarks().contains(0x123));
    rig.frame(
        &src,
        &mut st,
        key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
    );
    assert_eq!(st.bookmarks().slot(1), Some(0x123));
    // Переход и возврат по истории.
    st.goto_offset(0x8000);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x8000);
    rig.frame(&src, &mut st, key(Key::Num1, Modifiers::ALT));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x123);
    let f = rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x8000);
    assert_eq!(f.ev.navigated, Some(0x8000));
    rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x123);
    // Гаттер: треугольник закладки — convex polygon.
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(
        f.flat()
            .iter()
            .any(|s| matches!(s, Shape::Path(p) if p.fill == rig.theme.bookmark))
    );
    // Список закладок.
    rig.frame(&src, &mut st, key(Key::K, Modifiers::COMMAND));
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.texts().iter().any(|s| s.contains("0x123")));
}

#[test]
fn goto_overlay_parses_and_reports_out_of_range() {
    let src = gen_bytes(4096, 13);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    rig.frame(&src, &mut st, key(Key::G, Modifiers::COMMAND));
    assert!(st.overlay_open());
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, text("0x200"));
    let f = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x200, "{:?}", f.ev);
    assert!(!st.overlay_open());
    // Вне источника — событие.
    st.request_goto();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, text("0x10000"));
    let mut out = None;
    for _ in 0..3 {
        let f = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
        if f.ev.goto_out_of_range.is_some() {
            out = f.ev.goto_out_of_range;
            break;
        }
    }
    assert_eq!(out, Some(0x10000));
    st.close_overlays();
}

#[test]
fn auto_bpr_keeps_top_offset_and_source_version_reloads() {
    let mut src = egui_hex::BytesSource::new(gen_bytes(1 << 16, 14), 0);
    let mut rig = rig();
    rig.cfg.bytes_per_row = BytesPerRow::Auto;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let bpr0 = st.geometry().unwrap().bpr;
    assert_eq!(bpr0 % 4, 0);
    st.scroll_to_offset(0x4000, ScrollAlign::Top);
    rig.frame(&src, &mut st, vec![]);
    let top0 = st.viewport_offsets().unwrap().start;
    // Уже окно → меньше bpr, верхний адрес близок.
    let narrow = Rig::new(Vec2::new(500.0, H));
    let mut cfg = rig.cfg.clone();
    cfg.bytes_per_row = BytesPerRow::Auto;
    let narrow = Rig { cfg, ..narrow };
    narrow.frame(&src, &mut st, vec![]);
    let bpr1 = st.geometry().unwrap().bpr;
    assert!(bpr1 < bpr0);
    let top1 = st.viewport_offsets().unwrap().start;
    assert!(
        (top1 as i64 - top0 as i64).unsigned_abs() < bpr0 as u64,
        "{top0:#x} vs {top1:#x}"
    );
    // Смена версии источника — окно перечитано.
    let r0 = st.window_reads();
    src.replace(gen_bytes(1 << 16, 99));
    narrow.frame(&src, &mut st, vec![]);
    assert!(st.window_reads() > r0);
}

#[test]
fn scrollbar_drag_and_track_click() {
    let src = vec![0u8; 1 << 20];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    let sb = g.scroll.unwrap();
    // Клик по треку внизу — страница вниз.
    rig.frame(
        &src,
        &mut st,
        ev::click(Pos2::new(sb.center().x, sb.bottom() - 5.0), Modifiers::NONE),
    );
    rig.frame(&src, &mut st, vec![]);
    assert!(st.scroll_row() > 5.0);
    let before = st.scroll_row();
    // Drag ползунка вниз.
    let thumb_y = sb.top() + 6.0;
    drag(
        &rig,
        &src,
        &mut st,
        Pos2::new(sb.center().x, thumb_y),
        Pos2::new(sb.center().x, thumb_y + 100.0),
        Modifiers::NONE,
    );
    assert!(st.scroll_row() > before);
}

#[test]
fn hit_test_matches_rendered_cells() {
    let src = gen_bytes(4096, 15);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    for off in [0u64, 5, 15, 16, 0x37] {
        let p = data_cell_center(&st, off);
        assert!(
            matches!(hit_at(&st, 4096, p), Hit::Cell { offset, column: Column::Data, exact: true, .. } if offset == off)
        );
        let t = text_cell_center(&st, off);
        assert!(
            matches!(hit_at(&st, 4096, t), Hit::Cell { offset, column: Column::Text, exact: true, .. } if offset == off)
        );
    }
}

#[test]
fn no_text_column_and_overview_off() {
    let src = gen_bytes(4096, 16);
    let mut rig = rig();
    rig.cfg.text_column = false;
    rig.cfg.overview = OverviewMode::Off;
    rig.cfg.gutter = false;
    rig.cfg.header = false;
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    assert!(g.text_x.is_none());
    assert!(g.overview.is_none());
    assert!(g.header.is_none());
    assert!(!f.texts().iter().any(|s| s == "Текст"));
    rig.focus(&src, &mut st);
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    assert_eq!(
        st.column(),
        Column::Data,
        "без текстовой колонки Tab не переключает"
    );
}

#[test]
fn hover_does_not_move_cursor_or_clear_selection() {
    let src = gen_bytes(1 << 16, 21);
    let mut rig = rig();
    rig.cfg.auto_focus = true;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.goto_offset(0x1000);
    rig.idle(&src, &mut st, 3);
    st.select_offsets(0x1020..0x1035);
    let p = data_cell_center(&st, 0x1100);
    for _ in 0..5 {
        rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    }
    assert_eq!(st.cursor_offset(), 0x1020);
    assert_eq!(st.selection_offsets(), Some(0x1020..0x1035));
}

#[test]
fn glyph_cache_survives_font_atlas_recreation() {
    let src = gen_bytes(1 << 16, 22);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    let l0 = st.glyph_layouts();
    // Заполняем атлас: тысячи уникальных глифов за несколько кадров —
    // epaint пересоздаёт атлас (fill > 80 %), UV старых галлей чужие.
    let mut probe_changed = false;
    let text: String = (0x20u32..0x7F)
        .chain(0x400..0x460)
        .filter_map(char::from_u32)
        .collect();
    for round in 0..40u32 {
        // Уникальные (символ, размер) → новые крупные глифы каждый кадр.
        let size = 24.0 + round as f32 * 3.0;
        let f = rig.frame_extra(&src, &egui_hex::NoView, &mut st, vec![], |ui| {
            ui.label(egui::RichText::new(&text).size(size));
        });
        // Виджет всё ещё рисует пары hex.
        assert!(f.texts().iter().any(|s| s.len() == 2));
        if st.glyph_layouts() > l0 {
            probe_changed = true;
            break;
        }
    }
    assert!(
        probe_changed,
        "пересоздание атласа должно сбрасывать кэш галлей"
    );
    // После стабилизации — снова ноль раскладок.
    rig.idle(&src, &mut st, 2);
    let l1 = st.glyph_layouts();
    rig.idle(&src, &mut st, 2);
    assert_eq!(st.glyph_layouts(), l1);
}

#[test]
fn inspector_shows_values_and_selection_summary() {
    let mut src = vec![0u8; 64];
    src[0..8].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
    src[8..16].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.set_cursor_offset(0);
    st.select_offsets(0..4);
    let cfg = rig.cfg.clone();
    let theme = rig.theme.clone();
    let out = run_frame(rig.ctx(), tall_input(), |ui| {
        let ev = egui_hex::hex_inspector(
            ui,
            egui::Id::unique("i"),
            &src,
            &cfg,
            &theme,
            &mut st,
            &egui_hex::NoView,
        );
        assert!(ev.follow.is_none());
    });
    let all = out.texts().join("\n");
    assert!(all.contains("0x88"), "{all}");
    assert!(all.contains("0x7788"), "{all}");
    assert!(all.contains("0x55667788"), "{all}");
    assert!(all.contains("0x1122334455667788"), "{all}");
    assert!(all.contains("CRC-32"), "{all}");
    // Новые интерпретации: f16/bf16, 24 бита, 128 бит, DOS.
    for label in [
        "f16",
        "bf16",
        "u24 / i24",
        "0x667788",
        "u128 / i128",
        "DOS дата/время",
    ] {
        assert!(all.contains(label), "{label}: {all}");
    }
    assert!(all.contains("4 байт"), "{all}");
    let crc = egui_hex::inspector::crc32(&src[0..4]);
    assert!(all.contains(&format!("0x{crc:08X}")), "{all}");
    // BE-режим меняет значения.
    st.set_inspector_endian(Some(egui_hex::Endian::Big));
    let out = run_frame(rig.ctx(), tall_input(), |ui| {
        egui_hex::hex_inspector(
            ui,
            egui::Id::unique("i"),
            &src,
            &cfg,
            &theme,
            &mut st,
            &egui_hex::NoView,
        );
    });
    let all2 = out.texts().join("\n");
    assert!(all2.contains("0x8877"), "{all2}");
}

#[test]
fn search_overlay_flow_via_keyboard() {
    let mut src = vec![0u8; 4096];
    src[0x300..0x304].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    src[0x700..0x704].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    rig.frame(&src, &mut st, key(Key::F, Modifiers::COMMAND));
    assert!(st.overlay_open());
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, text("DEADBEEF"));
    rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    for _ in 0..200 {
        rig.frame(&src, &mut st, vec![]);
        if !st.search().running() && st.search().current.is_some() {
            break;
        }
    }
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.search().results, vec![0x300, 0x700]);
    assert_eq!(st.cursor_offset(), 0x300, "автопереход к первому");
    assert_eq!(st.selection_offsets(), Some(0x300..0x304));
    // F3 внутри overlay — следующее.
    rig.frame(&src, &mut st, key(Key::F3, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x700);
    // Esc закрывает overlay, результаты остаются.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(!st.overlay_open());
    assert_eq!(st.search().results.len(), 2);
    st.set_cursor_offset(0);
    rig.frame(&src, &mut st, key(Key::F3, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x300);
}

#[test]
fn utf8_text_column_and_ink_regions_and_entropy_gutter() {
    let mut src = vec![0u8; 512];
    let s = "Жа€".as_bytes(); // 2 + 2 + 3
    src[0x10..0x10 + s.len()].copy_from_slice(s);
    for (i, b) in src[0x100..0x200].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(37);
    }
    let mut rig = rig();
    rig.cfg.text_encoding = TextEncoding::Utf8;
    rig.cfg.regions = egui_hex::RegionStyle::Ink;
    rig.cfg.detect.entropy = true;
    let ink = Color32::from_rgb(1, 2, 3);
    rig.regions.add(Region::new(0x40..0x48, ink, "ink"));
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let strs = f.texts();
    assert!(strs.iter().any(|t| t == "Ж"), "{strs:?}");
    assert!(strs.iter().any(|t| t == "€"));
    assert!(strs.iter().any(|t| t == "·"), "продолжения");
    let ink_count = f
        .flat()
        .into_iter()
        .filter(|s| matches!(s, Shape::Text(t) if t.override_text_color == Some(ink)))
        .count();
    assert!(ink_count >= 8, "{ink_count}");
    assert!(
        !f.rects()
            .iter()
            .any(|r| r.fill == rig.theme.region_band(ink))
    );
    // Гаттер энтропии: строка нулей — entropy_low, строка с разными байтами — иначе.
    let low = rig.theme.entropy_color(0.0);
    assert!(
        f.rects()
            .iter()
            .any(|r| r.fill == low && r.rect.width() <= 3.5)
    );
    let g = st.geometry().unwrap().clone();
    st.scroll_to_offset(0x100, ScrollAlign::Top);
    let f = rig.frame(&src, &mut st, vec![]);
    let colored = f
        .rects()
        .iter()
        .filter(|r| r.rect.width() <= 3.5 && r.rect.left() < g.addr_x && r.fill != low)
        .count();
    assert!(colored >= 1, "энтропия высокой строки окрашена");
}

#[test]
fn selection_occurrences_and_viewport_event() {
    let mut src = vec![0u8; 4096];
    for p in [0x10usize, 0x30, 0x50] {
        src[p..p + 3].copy_from_slice(&[0xCA, 0xFE, 0x42]);
    }
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.select_offsets(0x10..0x13);
    let f = rig.frame(&src, &mut st, vec![]);
    let a = rig.theme.accent;
    let occ = Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 46);
    assert!(
        f.rects().iter().filter(|r| r.fill == occ).count() >= 2,
        "вхождения подсвечены"
    );
    st.scroll_to_offset(0x800, ScrollAlign::Top);
    let f = rig.frame(&src, &mut st, vec![]);
    let vp = f.ev.viewport_changed.clone().expect("окно сдвинулось");
    assert_eq!(vp.start, 0x800, "событие несёт видимые адреса");
    assert_eq!(Some(vp), st.viewport_offsets());
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.ev.viewport_changed.is_none());
}

#[test]
fn api_write_undo_redo_and_take_patches() {
    let src = vec![0u8; 64];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    assert!(st.write_bytes(&src, 4, &[1, 2, 3], 0.0));
    assert!(!st.write_bytes(&src, 4, &[1, 2, 3], 0.1), "без изменений");
    assert!(st.write_byte(&src, 63, 9, 0.2));
    assert!(!st.write_byte(&src, 64, 9, 0.3), "за концом");
    assert_eq!(st.patches().len(), 4);
    assert!(st.undo(&src));
    assert_eq!(st.patches().len(), 3);
    assert_eq!(st.cursor_offset(), 63);
    assert!(st.redo(&src));
    assert_eq!(st.patches().len(), 4);
    let mut buf = [0u8; 8];
    st.read_patched(&src, 2, &mut buf);
    assert_eq!(buf, [0, 0, 1, 2, 3, 0, 0, 0]);
    let p = st.take_patches();
    assert_eq!(p.runs().len(), 2);
    assert!(st.patches().is_empty());
    assert!(!st.undo(&src), "undo сброшен вместе с патчами");
}

#[test]
fn goto_symbol_and_history_viewport_offset() {
    struct V;
    impl HexView for V {
        fn resolve_symbol(&self, name: &str) -> Option<u64> {
            (name == "main").then_some(0x1000 + 0x800)
        }
    }
    let src = egui_hex::BytesSource::new(vec![0u8; 1 << 16], 0x1000);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame_with(&src, &V, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.request_goto();
    rig.frame_with(&src, &V, &mut st, vec![]);
    rig.frame_with(&src, &V, &mut st, text("main+0x10"));
    rig.frame_with(&src, &V, &mut st, key(Key::Enter, Modifiers::NONE));
    rig.frame_with(&src, &V, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x810);
    assert!(!st.overlay_open());
    rig.frame_with(&src, &V, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0);
    assert_eq!(st.scroll_row(), 0.0);
}

#[test]
fn edits_and_copy_work_across_holes() {
    let mut src = Virtual::new(1 << 14, 0);
    src.holes.push(1); // страница 0x1000..0x2000
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    // Копирование через дырку: байты ПОСЛЕ дырки не теряются.
    let mut buf = vec![0u8; 0x20];
    let got = st.read_patched(&src, 0xFF0, &mut buf);
    assert_eq!(got, 0x10, "прочитано только до дырки");
    assert_eq!(&buf[..4], &[0xF0, 0xF1, 0xF2, 0xF3]);
    assert!(buf[0x10..].iter().all(|&b| b == 0), "дырка — нули");
    let mut buf = vec![0u8; 0x20];
    let got = st.read_patched(&src, 0x1FF0, &mut buf);
    assert_eq!(got, 0x10, "начало в дырке, хвост читается");
    assert_eq!(&buf[0x10..0x14], &[0x00, 0x01, 0x02, 0x03]);
    // Правка байта внутри дырки: патч сохраняется и виден.
    assert!(st.write_byte(&src, 0x1234, 0xAB, 1.0));
    assert_eq!(st.patches().get(0x1234), Some(0xAB));
    st.goto_offset(0x1230);
    let f = rig.frame(&src, &mut st, vec![]);
    let patched = f.flat().into_iter().any(
        |s| matches!(s, Shape::Text(t) if t.galley.text() == "AB" && t.override_text_color == Some(rig.theme.patched)),
    );
    assert!(patched, "патч в дырке рисуется");
    // Откат возвращает `??`.
    assert!(st.undo(&src));
    assert!(!st.patches().is_patched(0x1234));
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.texts().iter().filter(|s| *s == "??").count() >= 16);
}

#[test]
fn long_address_labels_do_not_collide_in_glyph_cache() {
    // Потребительский `format_address` длиннее ключа кэша (64 байта):
    // строки с одинаковым префиксом не должны показывать одну галлею.
    struct V;
    impl HexView for V {
        fn format_address(&self, addr: u64, out: &mut String) -> bool {
            use std::fmt::Write as _;
            let _ = write!(out, "{}+0x{addr:X}", "m".repeat(70));
            true
        }
    }
    let src = vec![0u8; 256];
    let rig = rig();
    let mut st = HexState::new();
    let f = rig.frame_with(&src, &V, &mut st, vec![]);
    let addrs: Vec<String> = f
        .text_positions()
        .into_iter()
        .filter(|(t, _)| t.starts_with("mmmm"))
        .map(|(t, _)| t)
        .collect();
    assert!(addrs.len() >= 8, "{}", addrs.len());
    let uniq: std::collections::BTreeSet<&String> = addrs.iter().collect();
    assert_eq!(
        uniq.len(),
        addrs.len(),
        "галлеи адресов склеились: {addrs:?}"
    );
}

#[test]
fn config_drives_labels_undo_depth_and_overlay_colors() {
    let src = gen_bytes(4096, 30);
    let mut rig = rig();
    rig.cfg.labels = egui_hex::ColumnLabels::english();
    rig.cfg.undo_depth = 2;
    let mut st = HexState::new();
    let f = rig.frame(&src, &mut st, vec![]);
    let strs = f.texts();
    assert!(strs.iter().any(|s| s == "Address"), "{strs:?}");
    assert!(strs.iter().any(|s| s == "Text"));
    // Глубина undo — из конфига, лишние записи отбрасываются.
    assert_eq!(st.undo_stack().cap(), 2);
    for i in 0..5u64 {
        assert!(st.write_byte(&src, i * 16, 0xAA, i as f64 * 10.0));
    }
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.undo_stack().undo_count(), 2);
    // Overlay рисуется цветами темы, а не egui::Visuals.
    rig.focus(&src, &mut st);
    st.request_goto();
    // Панель появляется со следующего кадра и проявляется анимацией egui —
    // ждём, пока opacity дойдёт до 1.
    rig.idle(&src, &mut st, 30);
    let f = rig.frame(&src, &mut st, vec![]);
    let fills: Vec<String> = f.rects().iter().map(|r| format!("{:?}", r.fill)).collect();
    assert!(
        f.rects().iter().any(|r| r.fill == rig.theme.overlay.bg),
        "нет панели в цвете темы; нужен {:?}; есть {fills:?}",
        rig.theme.overlay.bg
    );
    // Цвет текста egui запекает в секции галлеи.
    let fg_used = f.flat().into_iter().any(|s| match s {
        Shape::Text(t) => t
            .galley
            .job
            .sections
            .iter()
            .any(|sec| sec.format.color == rig.theme.overlay.fg),
        _ => false,
    });
    assert!(fg_used, "текст overlay не в цвете темы");
}

/// Панель поиска — карточка общего скина: фон `overlay.bg`, текст `overlay.fg`,
/// положение — у правого верхнего угла body.
#[test]
fn search_panel_uses_overlay_skin() {
    let src = gen_bytes(4096, 5);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.request_search(None);
    rig.idle(&src, &mut st, 30);
    let f = rig.frame(&src, &mut st, vec![]);
    let skin = &rig.theme.overlay;
    assert!(
        f.rects().iter().any(|r| r.fill == skin.bg),
        "нет панели поиска в overlay.bg"
    );
    let fg_used = f.flat().into_iter().any(|s| match s {
        Shape::Text(t) => t
            .galley
            .job
            .sections
            .iter()
            .any(|sec| sec.format.color == skin.fg),
        _ => false,
    });
    assert!(fg_used, "текст панели поиска не в overlay.fg");
    // Панель стоит у правого верхнего угла body.
    let g = st.geometry().unwrap().clone();
    let panel = f.rects().into_iter().find(|r| r.fill == skin.bg).unwrap();
    assert!(panel.rect.right() <= g.body.right() + 1.0);
    assert!(panel.rect.top() >= g.body.top());
}

#[test]
fn extreme_bytes_per_row_render_and_hit_test() {
    let src = gen_bytes(1 << 16, 31);
    for n in [1u16, 256] {
        let mut rig = Rig::new(Vec2::new(2400.0, 400.0));
        rig.cfg.bytes_per_row = BytesPerRow::Fixed(n);
        rig.cfg.text_column = n <= 64;
        let mut st = HexState::new();
        let f = rig.frame(&src, &mut st, vec![]);
        let g = st.geometry().unwrap().clone();
        assert_eq!(g.bpr, usize::from(n), "bpr {n}");
        assert!(f.ev.shown_rows > 0);
        // Клик по первой и последней ячейке строки попадает в нужный байт.
        for cell in [0usize, g.cells - 1] {
            let off = (cell * g.unit_bytes) as u64;
            let p = data_cell_center(&st, off);
            if !g.body.contains(p) {
                continue; // ячейка за пределами окна при bpr=256
            }
            st.set_cursor_offset(u64::from(n) * 3 + 1);
            rig.frame(&src, &mut st, vec![]);
            let f = rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE));
            assert_eq!(f.ev.cursor_moved, Some(off), "bpr {n}, ячейка {cell}");
            assert_eq!(st.cursor_offset(), off);
        }
        rig.focus(&src, &mut st);
        rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
        assert_eq!(st.cursor_offset() % u64::from(n), 0, "шаг строки = bpr");
    }
}

#[test]
fn text_column_is_right_anchored_and_hit_test_follows() {
    let src = gen_bytes(4096, 40);
    let mut rig = Rig::new(Vec2::new(1400.0, 400.0));
    rig.cfg.bytes_per_row = BytesPerRow::Fixed(16);
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    let right_edge = g.text_x.unwrap() + g.text_w;
    let limit = g.overview.map_or(g.outer.right(), |o| o.left());
    // Текст прижат к правому краю: до overview/скроллбара — не больше
    // пары символов.
    assert!(
        limit - right_edge <= g.char_w * 2.5,
        "мёртвая зона справа: {} px",
        limit - right_edge
    );
    assert!(
        g.text_x.unwrap() > g.data_right() + g.char_w,
        "зазор ушёл влево"
    );
    // Hit-test и отрисовка согласованы после сдвига.
    for off in [0u64, 7, 15, 16, 31] {
        let p = text_cell_center(&st, off);
        assert!(
            matches!(hit_at(&st, 4096, p), Hit::Cell { offset, column: Column::Text, exact: true, .. } if offset == off),
            "текстовая ячейка {off}"
        );
    }
    // Клик в зазоре между данными и текстом остаётся на данных.
    let y = data_cell_center(&st, 0).y;
    let gap_x = (g.data_right() + g.text_x.unwrap()) * 0.5;
    assert!(matches!(
        hit_at(&st, 4096, Pos2::new(gap_x, y)),
        Hit::Cell {
            column: Column::Data,
            ..
        }
    ));
    // Natural — текст сразу за данными, мёртвая зона справа.
    rig.cfg.text_align = egui_hex::TextAlign::Natural;
    rig.frame(&src, &mut st, vec![]);
    let g2 = st.geometry().unwrap().clone();
    assert!((g2.text_x.unwrap() - (g2.data_right() + 2.0 * g2.char_w)).abs() < 0.01);
    assert!(g2.text_x.unwrap() < g.text_x.unwrap());
    // На узком окне прижатие не наезжает на данные.
    let mut narrow = Rig::new(Vec2::new(620.0, 300.0));
    narrow.cfg.bytes_per_row = BytesPerRow::Fixed(16);
    narrow.frame(&src, &mut st, vec![]);
    let g3 = st.geometry().unwrap().clone();
    assert!(
        g3.text_x.unwrap() >= g3.data_right() + g3.char_w,
        "колонки наложились"
    );
}

#[test]
fn inspector_never_outgrows_its_container() {
    // Длинные значения (u64/GUID/FILETIME) не должны раздувать контейнер:
    // иначе боковая панель растёт и выдавливает сам hex-виджет.
    let src: Vec<u8> = vec![0xFF; 64];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.select_offsets(0..32);
    let cfg = rig.cfg.clone();
    let theme = rig.theme.clone();
    for width in [160.0f32, 260.0, 420.0] {
        let mut used = 0.0f32;
        let _ = run_frame(rig.ctx(), egui::RawInput::default(), |ui| {
            ui.set_max_width(width);
            let before = ui.min_rect();
            egui_hex::hex_inspector(
                ui,
                egui::Id::unique("i"),
                &src,
                &cfg,
                &theme,
                &mut st,
                &egui_hex::NoView,
            );
            used = ui.min_rect().union(before).width();
        });
        assert!(
            used <= width + 1.0,
            "инспектор занял {used} px при доступных {width}"
        );
    }
}

#[test]
fn rows_are_drawn_whole_when_snapping() {
    let src = gen_bytes(1 << 16, 41);
    let mut rig = rig();
    rig.cfg.smooth_scroll = false;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    // Переход с выравниванием по центру даёт дробную прокрутку…
    st.goto_offset(0x1234);
    rig.frame(&src, &mut st, vec![]);
    assert!(st.scroll_row().fract() != 0.0 || st.scroll_row() == st.scroll_row().round());
    // …но строки рисуются от целой: верх первой строки совпадает с верхом body.
    let f = rig.frame(&src, &mut st, vec![]);
    let g = st.geometry().unwrap().clone();
    let addr_xs: Vec<f32> = f
        .text_positions()
        .into_iter()
        .filter(|(t, _)| t.len() == g.addr_digits && t.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|(_, p)| p.y)
        .collect();
    assert!(!addr_xs.is_empty());
    let top = addr_xs.iter().cloned().fold(f32::MAX, f32::min);
    for y in &addr_xs {
        let k = (y - top) / g.row_h;
        assert!(
            (k - k.round()).abs() < 0.05,
            "строки не на целой сетке: {y}"
        );
    }
    // Без snap — та же геометрия остаётся согласованной с hit-test.
    rig.cfg.snap_scroll = false;
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.ev.shown_rows > 0);
}

/// Высокий экран: инспектор вырос (f16/bf16/u24/u128/DOS), а egui не
/// рисует строки за пределами видимой области.
fn tall_input() -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(800.0, 4000.0),
        )),
        ..Default::default()
    }
}

// ─── Регрессии аудита ──────────────────────────────────────────────────

#[test]
fn max_len_source_goto_end_and_middle_keeps_cursor_visible_and_wheel_is_exact() {
    // Источник 2⁶⁴ − 1 байт: 2⁶⁰ строк — `f64` здесь теряет 256 строк.
    let src = Virtual::new(u64::MAX, 0);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    for target in [u64::MAX - 1, u64::MAX / 2, (1u64 << 58) * 16 + 5, 0] {
        st.goto_offset(target);
        rig.frame(&src, &mut st, vec![]);
        rig.frame(&src, &mut st, vec![]);
        assert_eq!(st.cursor_offset(), target);
        let vp = st.viewport_offsets().unwrap();
        assert!(vp.contains(&target), "{target:#x} вне {vp:x?}");
    }
    // Колесо на 2⁵⁸-й строке: ровно 3 строки.
    st.goto_offset((1u64 << 58) * 16);
    rig.idle(&src, &mut st, 2);
    let (r0, f0) = st.scroll_position();
    rig.frame(
        &src,
        &mut st,
        vec![
            Event::PointerMoved(Pos2::new(300.0, 200.0)),
            ev::wheel(Vec2::new(0.0, 54.0), Modifiers::NONE),
        ],
    );
    rig.idle(&src, &mut st, 30);
    let (r1, f1) = st.scroll_position();
    let moved = (r0 - r1) as f64 + f64::from(f0 - f1);
    assert!((moved - 3.0).abs() < 0.05, "сдвиг {moved} строк");
    // Навигация у самого конца не паникует (debug-сборка ловит переполнения).
    rig.focus(&src, &mut st);
    st.set_cursor_offset(u64::MAX - 1);
    for k in [Key::ArrowDown, Key::PageDown, Key::End, Key::ArrowRight] {
        rig.frame(&src, &mut st, key(k, Modifiers::NONE));
        rig.frame(&src, &mut st, key(k, Modifiers::SHIFT));
    }
    rig.frame(&src, &mut st, key(Key::End, Modifiers::COMMAND));
    assert_eq!(st.cursor_offset(), u64::MAX - 1);
    rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    rig.idle(&src, &mut st, 2);
    assert!(st.viewport_offsets().unwrap().contains(&(u64::MAX - 1)));
}

#[test]
fn keyboard_undo_and_retype_in_one_frame_restores_source_byte() {
    let src = vec![0x11u8; 4096];
    let mut rig = rig();
    rig.cfg.edit = EditMode::Direct;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(5);
    rig.frame(&src, &mut st, text("aa"));
    assert_eq!(st.patches().get(5), Some(0xAA));
    // Кадр отрисован: вид окна содержит 0xAA.
    rig.frame(&src, &mut st, vec![]);
    // Ctrl+Z и новый ввод в одном кадре.
    let mut ev = key(Key::Z, Modifiers::COMMAND);
    ev.extend(text("bb"));
    rig.frame(&src, &mut st, ev);
    assert_eq!(st.patches().get(5), Some(0xBB));
    rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    assert_eq!(st.patches().get(5), None, "0xAA не воскрес");
    assert!(st.patches().is_empty());
}

#[test]
fn paste_into_text_column_writes_characters_not_hex() {
    let src = vec![0u8; 256];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x10);
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    assert_eq!(st.column(), Column::Text);
    rig.frame(&src, &mut st, vec![Event::Paste("Cafe".into())]);
    let mut buf = [0u8; 4];
    st.read_patched(&src, 0x10, &mut buf);
    assert_eq!(&buf, b"Cafe");
    // В колонке данных тот же текст — hex.
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    st.set_cursor_offset(0x40);
    rig.frame(&src, &mut st, vec![Event::Paste("Cafe".into())]);
    assert_eq!(st.patches().get(0x40), Some(0xCA));
    assert_eq!(st.patches().get(0x41), Some(0xFE));
}

#[test]
fn oversized_or_unencodable_paste_is_rejected_whole() {
    let src = vec![0u8; 256];
    let mut rig = rig();
    rig.cfg.paste_limit = 4;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0);
    let f = rig.frame(&src, &mut st, vec![Event::Paste("01 02 03 04 05".into())]);
    assert!(f.ev.paste_rejected);
    assert!(st.patches().is_empty());
    rig.frame(&src, &mut st, key(Key::Tab, Modifiers::NONE));
    let f = rig.frame(&src, &mut st, vec![Event::Paste("Жук".into())]);
    assert!(f.ev.paste_rejected, "не молчаливые `?`");
    assert!(st.patches().is_empty());
}

#[test]
fn copy_over_limit_is_truncated_and_reported() {
    let src: Vec<u8> = (0..64u8).collect();
    let mut rig = rig();
    rig.cfg.copy_limit = 4;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.select_offsets(0..16);
    let f = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert_eq!(f.copied_text().as_deref(), Some("00 01 02 03"));
    assert!(f.ev.copy_truncated);
    st.select_offsets(0..4);
    let f = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert!(!f.ev.copy_truncated);
}

#[test]
fn delete_over_selection_reverts_scattered_patches_in_one_undo() {
    let src = vec![0u8; 1 << 16];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    for i in 0..600u64 {
        assert!(st.write_byte(&src, i * 100, 0xEE, i as f64 * 10.0));
    }
    rig.focus(&src, &mut st);
    st.select_offsets(0..(1 << 16));
    rig.frame(&src, &mut st, key(Key::Delete, Modifiers::NONE));
    assert!(st.patches().is_empty());
    rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    assert_eq!(st.patches().len(), 600, "одна запись вернула всё");
}

#[test]
fn linked_range_is_painted_and_cleared() {
    let src = vec![0u8; 4096];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.set_linked_offsets(Some(0x10..0x20));
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.rects().iter().any(|r| r.fill == rig.theme.linked));
    st.set_linked_offsets(None);
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(!f.rects().iter().any(|r| r.fill == rig.theme.linked));
}

#[test]
fn accesskit_describes_the_widget_on_focus() {
    let src = vec![0x41u8; 256];
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let p = data_cell_center(&st, 3);
    let mut labels = Vec::new();
    for f in [
        rig.frame(&src, &mut st, ev::click(p, Modifiers::NONE)),
        rig.frame(&src, &mut st, vec![]),
    ] {
        for e in &f.platform_output.events {
            labels.extend(e.widget_info().label.clone());
        }
    }
    assert!(
        labels
            .iter()
            .any(|l| l.contains("Hex-просмотр") && l.contains("0x3")),
        "{labels:?}"
    );
}

#[test]
fn ctrl_double_click_selects_region_starting_below_base() {
    let src = egui_hex::BytesSource::new(vec![0u8; 256], 0x1000);
    let mut rig = rig();
    rig.regions
        .add(Region::new(0x800..0x1010, Color32::RED, "r"));
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    let p = data_cell_center(&st, 5);
    double_click(&rig, &src, &mut st, p, Modifiers::COMMAND);
    assert_eq!(st.selection_offsets(), Some(0..0x10));
}

#[test]
fn history_step_to_out_of_range_point_keeps_history_position() {
    let mut src = egui_hex::BytesSource::new(vec![0u8; 1 << 16], 0);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x8000);
    st.goto_offset(0x10);
    rig.frame(&src, &mut st, vec![]);
    assert!(st.history().can_back());
    src.replace(vec![0u8; 0x100]);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x10);
    assert!(st.history().can_back(), "позиция истории не сдвинулась");
    assert!(!st.history().can_forward());
}

#[test]
fn alt_digit_slot_does_not_type_into_editor() {
    // egui-winit на Windows: Alt+1 → Key{Num1, ALT} и следом Text("1").
    let src = vec![0u8; 4096];
    let mut rig = rig();
    rig.cfg.edit = EditMode::Direct;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x10);
    // Порядок egui-winit: нажатие, текст того же нажатия, отпускание.
    let alt1 = |m| {
        vec![
            egui_test_rig::ev::key_event(Key::Num1, true, m),
            Event::Text("1".into()),
            egui_test_rig::ev::key_event(Key::Num1, false, m),
        ]
    };
    // Пустой слот и назначенный — ни один не пишет байт.
    rig.frame(&src, &mut st, alt1(Modifiers::ALT));
    rig.frame(&src, &mut st, alt1(Modifiers::COMMAND | Modifiers::ALT));
    rig.frame(&src, &mut st, alt1(Modifiers::ALT));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.patches().is_empty(), "слот не вводит цифру в данные");
    assert_eq!(st.bookmarks().slot(1), Some(0x10));
}

#[test]
fn bookmark_slot_defaults_are_alt_goto_and_ctrl_alt_set() {
    let km = egui_hex::KeyMap::default();
    assert_eq!(km.bookmark_slot_goto, Modifiers::ALT);
    assert_eq!(km.bookmark_slot_set, Modifiers::COMMAND | Modifiers::ALT);
    let src = gen_bytes(1 << 16, 12);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x123);
    // Ctrl+цифра и Ctrl+Shift+цифра (вкладки / старые умолчания) — не слот.
    for m in [Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT] {
        rig.frame(&src, &mut st, key(Key::Num1, m));
        assert_eq!(st.bookmarks().slot(1), None, "{m:?}");
    }
    rig.frame(
        &src,
        &mut st,
        key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
    );
    assert_eq!(st.bookmarks().slot(1), Some(0x123));
    // Ctrl+Alt+1 — назначение, а не переход Alt+1: курсор на месте.
    st.goto_offset(0x8000);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(
        &src,
        &mut st,
        key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
    );
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x8000, "Ctrl+Alt+1 не переходит");
    assert_eq!(st.bookmarks().slot(1), Some(0x8000), "переназначен");
    st.set_cursor_offset(0x123);
    rig.frame(
        &src,
        &mut st,
        key(Key::Num1, Modifiers::COMMAND | Modifiers::ALT),
    );
    st.goto_offset(0x8000);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::Num1, Modifiers::COMMAND));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x8000, "Ctrl+1 не переходит");
    rig.frame(&src, &mut st, key(Key::Num1, Modifiers::ALT));
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x123, "Alt+1 переходит");
    // Alt+Shift+1 не срабатывает как Alt+1.
    st.goto_offset(0x8000);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(
        &src,
        &mut st,
        key(Key::Num1, Modifiers::ALT | Modifiers::SHIFT),
    );
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x8000);
}

/// Подсказка при наведении — на `egui-hint` в скине темы: фон `overlay.bg`,
/// предупреждение `overlay.warn`, заголовок `overlay.fg`; строки кэшируются
/// по ключу — повторные кадры без смены ключа хук `HexView::hint` не зовут.
#[test]
fn hover_hint_uses_overlay_skin_and_caches_lines() {
    use std::cell::Cell;
    struct V(Cell<u32>);
    impl HexView for V {
        fn hint(&self, _a: u64, _b: Option<u8>, out: &mut Hint) -> bool {
            self.0.set(self.0.get() + 1);
            out.warning("custom-warning");
            true
        }
    }
    let src = gen_bytes(4096, 7);
    let rig = rig();
    let v = V(Cell::new(0));
    let mut st = HexState::new();
    let id = egui::Id::unique("hint-hex");
    // Постоянный `Id` виджета: подсказка проходит замер и становится видимой
    // (`Rig::frame` берёт `Id::unique` на каждый кадр).
    let frame = |st: &mut HexState, events: Vec<Event>| {
        rig.rig.frame(events, |ui| {
            egui_hex::hex_view(
                ui,
                id,
                &src,
                &rig.regions,
                &rig.cfg,
                &rig.theme,
                &rig.keymap,
                st,
                &v,
            );
        })
    };
    frame(&mut st, vec![]);
    let f = frame(&mut st, vec![]);
    let skin = &rig.theme.overlay;
    assert!(
        !f.rects().iter().any(|r| r.fill == skin.bg),
        "без наведения нет подсказки в overlay.bg"
    );
    // Подсказка egui появляется плавно: ждём полной непрозрачности.
    let p = data_cell_center(&st, 0x22);
    let mut f = frame(&mut st, vec![Event::PointerMoved(p)]);
    // Задержка наведения 0,4 с (24 кадра по 1/60) и плавное появление.
    for _ in 0..60 {
        f = frame(&mut st, vec![Event::PointerMoved(p)]);
    }
    assert!(
        f.rects().iter().any(|r| r.fill == skin.bg),
        "подсказка не в overlay.bg"
    );
    let color_of = |needle: &str| {
        f.flat().into_iter().find_map(|s| match s {
            Shape::Text(t) if t.galley.text().contains(needle) => {
                t.galley.job.sections.first().map(|sec| sec.format.color)
            }
            _ => None,
        })
    };
    assert_eq!(color_of("custom-warning"), Some(skin.warn));
    assert_eq!(color_of("0x"), Some(skin.fg), "заголовок в overlay.fg");
    // Кэш: ещё кадры на той же ячейке хук не зовут.
    let calls = v.0.get();
    assert!(calls >= 1);
    for _ in 0..3 {
        frame(&mut st, vec![Event::PointerMoved(p)]);
    }
    assert_eq!(v.0.get(), calls, "строки пересобраны без смены ключа");
    // Другая ячейка — новый ключ, новая сборка.
    let q = data_cell_center(&st, 0x35);
    frame(&mut st, vec![Event::PointerMoved(q)]);
    frame(&mut st, vec![Event::PointerMoved(q)]);
    assert!(v.0.get() > calls);
}

/// Подсказка ячейки ждёт `HexConfig::tooltip_delay` (как листинг и граф;
/// прежде появлялась сразу); нечисловая задержка — умолчание 0,4 с.
/// Простой ожидания (одна отложенная перерисовка) — тест `HoverDelay` в
/// `egui-hint`.
#[test]
fn hover_hint_waits_for_the_tooltip_delay() {
    let src = gen_bytes(4096, 7);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    let skin = &rig.theme.overlay;
    let p = data_cell_center(&st, 0x22);
    rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
    // 1/60 с на кадр: пять кадров — меньше 0,4 с.
    for _ in 0..5 {
        let f = rig.frame(&src, &mut st, vec![]);
        assert!(
            !f.rects().iter().any(|r| r.fill == skin.bg),
            "подсказка раньше задержки"
        );
    }
    let mut seen = false;
    for _ in 0..40 {
        seen |= rig
            .frame(&src, &mut st, vec![])
            .rects()
            .iter()
            .any(|r| r.fill == skin.bg);
    }
    assert!(seen, "подсказка не появилась после задержки");
    let cfg = HexConfig {
        tooltip_delay: f32::NAN,
        ..HexConfig::default()
    };
    assert_eq!(cfg.tooltip_delay_secs(), 0.4);
}

/// Стенд с фокусом, курсором `at` и введённым верхним ниблом `c`.
fn half_typed(src: &[u8], at: u64) -> (Rig, HexState) {
    let rig = rig();
    let mut st = HexState::new();
    let src = src.to_vec();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(at);
    rig.frame(&src, &mut st, key(Key::F2, Modifiers::NONE));
    rig.frame(&src, &mut st, text("c"));
    assert!(st.patches().is_empty());
    (rig, st)
}

#[test]
fn jumps_commit_the_half_typed_byte() {
    let src = gen_bytes(4096, 31);
    let expected = |at: usize| Some(0xC0 | (src[at] & 0x0F));
    // Слот закладки.
    let (rig, mut st) = half_typed(&src, 0x10);
    st.bookmarks_mut().set_slot(1, 0x200, "s");
    let f = rig.frame(&src, &mut st, key(Key::Num1, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x200);
    assert_eq!(st.patches().get(0x10), expected(0x10));
    assert!(f.ev.patches_changed);
    // F3 по готовым результатам.
    let (rig, mut st) = half_typed(&src, 0x20);
    st.find(
        egui_hex::SearchQuery::Hex(format!("{:02X} {:02X}", src[0x300], src[0x301])),
        src.len() as u64,
        &rig.cfg,
    );
    rig.idle(&src, &mut st, 3);
    assert!(!st.search().results.is_empty());
    rig.frame(&src, &mut st, key(Key::F3, Modifiers::NONE));
    assert_eq!(st.patches().get(0x20), expected(0x20));
    // Переход за пределы источника ничего не трогает.
    let (rig, mut st) = half_typed(&src, 0x30);
    st.goto_offset(1 << 20);
    let f = rig.frame(&src, &mut st, vec![]);
    assert!(f.ev.goto_out_of_range.is_some());
    assert!(st.is_editing() && st.patches().is_empty());
}

#[test]
fn undo_first_drops_only_the_half_typed_byte() {
    let src = gen_bytes(4096, 32);
    let (rig, mut st) = half_typed(&src, 0x10);
    rig.frame(&src, &mut st, text("d"));
    assert_eq!(st.patches().get(0x10), Some(0xCD));
    rig.frame(&src, &mut st, text("e"));
    rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    assert_eq!(st.patches().get(0x10), Some(0xCD), "готовый байт цел");
    assert!(st.is_editing());
    assert_eq!(st.cursor_offset(), 0x11);
    // Нибл отброшен: следующая цифра — снова верхняя.
    rig.frame(&src, &mut st, text("1"));
    rig.frame(&src, &mut st, text("2"));
    assert_eq!(st.patches().get(0x11), Some(0x12));
}

#[test]
fn right_click_outside_the_selection_drops_it() {
    let src = gen_bytes(4096, 33);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    st.select_offsets(0x20..0x24);
    let inside = data_cell_center(&st, 0x21);
    let f = rig.frame(&src, &mut st, ev::right_click(inside, Modifiers::NONE));
    assert_eq!(st.selection_offsets(), Some(0x20..0x24));
    assert!(!f.ev.selection_changed);
    let outside = data_cell_center(&st, 0x42);
    let f = rig.frame(&src, &mut st, ev::right_click(outside, Modifiers::NONE));
    assert_eq!(st.selection_offsets(), None);
    assert!(f.ev.selection_changed);
    assert_eq!(st.cursor_offset(), 0x42);
}

/// Правый клик в другой колонке заканчивает правку, даже на том же байте:
/// иначе следующая буква записалась бы уже как символ.
#[test]
fn right_click_in_the_other_column_ends_the_edit() {
    let src = gen_bytes(4096, 38);
    let typed = 0xC0 | (src[0x21] & 0x0F);
    // Та же колонка и тот же байт — правка продолжается.
    let (rig, mut st) = half_typed(&src, 0x21);
    let p = data_cell_center(&st, 0x21);
    rig.frame(&src, &mut st, ev::right_click(p, Modifiers::NONE));
    assert!(st.is_editing());
    let (rig, mut st) = half_typed(&src, 0x21);
    let p = text_cell_center(&st, 0x21);
    rig.frame(&src, &mut st, ev::right_click(p, Modifiers::NONE));
    assert_eq!((st.column(), st.cursor_offset()), (Column::Text, 0x21));
    assert!(!st.is_editing());
    assert_eq!(st.patches().get(0x21), Some(typed), "ниббл записан");
    // Меню закрыто, ввод снова у виджета: буква ничего не пишет.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.idle(&src, &mut st, 5);
    rig.frame(&src, &mut st, text("Z"));
    assert_eq!(st.patches().get(0x21), Some(typed));
    assert_eq!(st.patches().get(0x22), None);
}

#[test]
fn every_state_change_is_reported() {
    let src = gen_bytes(4096, 34);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    // F2 снимает выделение.
    st.select_offsets(0x20..0x24);
    let f = rig.frame(&src, &mut st, key(Key::F2, Modifiers::NONE));
    assert!(st.selection_offsets().is_none() && f.ev.selection_changed);
    // Undo снимает выделение.
    rig.frame(&src, &mut st, text("a"));
    rig.frame(&src, &mut st, text("b"));
    st.select_offsets(0x40..0x44);
    let f = rig.frame(&src, &mut st, key(Key::Z, Modifiers::COMMAND));
    assert!(st.selection_offsets().is_none() && f.ev.selection_changed);
    // Двойной клик без правки выделяет группу (с правкой он её начинает).
    let mut viewer = Rig::new(Vec2::new(W, H));
    viewer.cfg.edit = EditMode::ReadOnly;
    let mut vst = HexState::new();
    viewer.frame(&src, &mut vst, vec![]);
    let p = data_cell_center(&vst, 0x26);
    viewer.idle(&src, &mut vst, 60);
    let f = viewer.frame(&src, &mut vst, ev::click(p, Modifiers::NONE));
    assert_eq!(f.ev.cursor_moved, Some(0x26));
    let f = viewer.frame(&src, &mut vst, ev::click(p, Modifiers::NONE));
    assert_eq!(vst.selection_offsets(), Some(0x24..0x28));
    assert!(f.ev.selection_changed);
    // Tab из текста к двухбайтовым ячейкам ставит курсор на начало ячейки.
    let mut words = Rig::new(Vec2::new(W, H));
    words.cfg.unit = Unit::U16;
    let mut wst = HexState::new();
    words.frame(&src, &mut wst, vec![]);
    let p = text_cell_center(&wst, 0x25);
    words.frame(&src, &mut wst, ev::click(p, Modifiers::NONE));
    assert_eq!((wst.column(), wst.cursor_offset()), (Column::Text, 0x25));
    // Tab закрепляется за виджетом со второго кадра фокуса (правило egui).
    words.idle(&src, &mut wst, 2);
    let f = words.frame(&src, &mut wst, key(Key::Tab, Modifiers::NONE));
    assert_eq!((wst.column(), wst.cursor_offset()), (Column::Data, 0x24));
    assert_eq!(f.ev.cursor_moved, Some(0x24));
    // Опустевший источник.
    st.select_offsets(0x40..0x44);
    let f = rig.frame(&Vec::new(), &mut st, vec![]);
    assert!(f.ev.selection_changed);
    assert_eq!(f.ev.cursor_moved, Some(0));
    // Покой — ни одного события.
    let f = rig.frame(&Vec::new(), &mut st, vec![]);
    assert!(!f.ev.selection_changed && f.ev.cursor_moved.is_none());
}

#[test]
fn font_zoom_and_reset_report_view_changed() {
    let src = gen_bytes(4096, 35);
    let mut rig = rig();
    rig.cfg.font_zoom = true;
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    let p = data_cell_center(&st, 0x10);
    let f = rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(p), Event::Zoom(1.2)],
    );
    assert!(f.ev.view_changed && st.font_size().is_some());
    assert!(!rig.frame(&src, &mut st, vec![]).ev.view_changed);
    let reset = rig.keymap.font_reset;
    let f = rig.frame(&src, &mut st, key(reset.logical_key, reset.modifiers));
    assert!(f.ev.view_changed && st.font_size().is_none());
    // Программная смена — не событие.
    st.set_font_size(Some(20.0));
    assert!(!rig.frame(&src, &mut st, vec![]).ev.view_changed);
}

#[test]
fn edit_cursor_repaints_on_blink_edges_and_not_without_focus() {
    use std::time::Duration;
    let src = gen_bytes(4096, 36);
    let (rig, mut st) = half_typed(&src, 0x10);
    // Кадр без единого события: стенд сам добавляет `ModifiersChanged`, а на
    // событие egui просит перерисовку немедленно.
    let mut time = rig.rig.time();
    let mut quiet = |st: &mut HexState, focused: bool| {
        time += 1.0 / 60.0;
        let input = egui::RawInput {
            screen_rect: Some(rig.rig.screen_rect()),
            time: Some(time),
            focused,
            ..Default::default()
        };
        rig.rig
            .run(input, |ui| {
                egui_hex::hex_view(
                    ui,
                    egui::Id::unique("hex"),
                    &src,
                    &rig.regions,
                    &rig.cfg,
                    &rig.theme,
                    &rig.keymap,
                    st,
                    &egui_hex::NoView,
                );
            })
            .repaint_delay()
    };
    for _ in 0..60 {
        quiet(&mut st, true);
    }
    let delays: Vec<_> = (0..40).map(|_| quiet(&mut st, true)).collect();
    // Кадр — к границе мигания (четверть секунды), а не каждые 40 мс.
    let longest = delays.iter().max().unwrap();
    assert!(
        (Duration::from_millis(200)..Duration::from_millis(260)).contains(longest),
        "{longest:?}"
    );
    for _ in 0..60 {
        quiet(&mut st, false);
    }
    assert!(st.is_editing());
    assert!(
        quiet(&mut st, false) > Duration::from_secs(60),
        "окно без фокуса не просит кадров"
    );
}

#[test]
fn wheel_scrolls_the_view_or_the_parent_but_not_both() {
    let src = gen_bytes(1 << 16, 37);
    let rig = rig();
    let mut st = HexState::new();
    let show = |st: &mut HexState, events: Vec<Event>| {
        let mut outer = 0.0;
        rig.rig.frame(events, |ui| {
            outer = egui::ScrollArea::vertical()
                .animated(false)
                .show(ui, |ui| {
                    ui.allocate_ui(Vec2::new(700.0, 200.0), |ui| {
                        egui_hex::hex_view(
                            ui,
                            egui::Id::unique("wheel"),
                            &src,
                            &rig.regions,
                            &rig.cfg,
                            &rig.theme,
                            &rig.keymap,
                            st,
                            &egui_hex::NoView,
                        );
                    });
                    ui.allocate_space(Vec2::new(10.0, 2000.0));
                })
                .state
                .clamped_offset()
                .y;
        });
        outer
    };
    show(&mut st, vec![]);
    let p = data_cell_center(&st, 0x20);
    show(&mut st, vec![Event::PointerMoved(p)]);
    let mut outer = show(
        &mut st,
        vec![ev::wheel(Vec2::new(0.0, -60.0), Modifiers::NONE)],
    );
    for _ in 0..30 {
        outer = show(&mut st, vec![]);
    }
    assert!(st.drawn_scroll().0 > 0, "hex прокрутился");
    assert_eq!(outer, 0.0, "родитель стоит");
    // У верхнего края прокрутка вверх остаётся родителю; здесь он тоже у края,
    // поэтому проверяем вниз у нижнего края hex.
    st.scroll_to_offset((1 << 16) - 1, egui_hex::ScrollAlign::Top);
    show(&mut st, vec![]);
    let bottom = st.drawn_scroll();
    show(
        &mut st,
        vec![ev::wheel(Vec2::new(0.0, -60.0), Modifiers::NONE)],
    );
    for _ in 0..30 {
        outer = show(&mut st, vec![]);
    }
    assert_eq!(st.drawn_scroll(), bottom);
    assert!(outer > 30.0, "остаток у края — родителю: {outer}");
}

#[test]
fn history_skips_addresses_missing_from_the_source() {
    let mut src = egui_hex::BytesSource::new(vec![0u8; 1 << 16], 0);
    let rig = rig();
    let mut st = HexState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    st.set_cursor_offset(0x20);
    for to in [0x8000, 0x10] {
        st.goto_offset(to);
        rig.frame(&src, &mut st, vec![]);
    }
    src.replace(vec![0u8; 0x100]);
    rig.frame(&src, &mut st, vec![]);
    let f = rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x20, "0x8000 пропущен");
    assert_eq!(f.ev.navigated, Some(0x20));
    // Источник снова велик — пропущенная точка на месте.
    src.replace(vec![0u8; 1 << 16]);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::ArrowRight, Modifiers::ALT));
    assert_eq!(st.cursor_offset(), 0x8000);
    // Ни одной доступной — отказ с адресом, история на месте.
    st.set_cursor_offset(0x10);
    st.history_mut().clear();
    st.goto_offset(0x20);
    rig.frame(&src, &mut st, vec![]);
    st.set_cursor_offset(0x9000);
    st.goto_offset(0x20);
    rig.frame(&src, &mut st, vec![]);
    st.history_mut().retain(|a| a.address == 0x9000);
    src.replace(vec![0u8; 0x100]);
    rig.frame(&src, &mut st, vec![]);
    let f = rig.frame(&src, &mut st, key(Key::ArrowLeft, Modifiers::ALT));
    assert_eq!(f.ev.goto_out_of_range, Some(0x9000));
    assert!(st.history().can_back());
}

#[test]
fn bookmark_popup_builds_only_visible_rows_with_labelled_buttons() {
    let src = gen_bytes(1 << 16, 38);
    let mut rig = rig();
    rig.rig = rig.rig.with_accesskit();
    let mut st = HexState::new();
    for i in 0..2000u64 {
        st.bookmarks_mut().toggle(0x100 + i * 8, "метка");
    }
    rig.frame(&src, &mut st, vec![]);
    rig.focus(&src, &mut st);
    rig.frame(&src, &mut st, key(Key::K, Modifiers::COMMAND));
    rig.idle(&src, &mut st, 3);
    let f = rig.frame(&src, &mut st, vec![]);
    let rows = f.texts().iter().filter(|t| t.contains("метка")).count();
    assert!((3..40).contains(&rows), "строк {rows}");
    let names: Vec<String> = f
        .accesskit_update()
        .expect("accesskit")
        .nodes
        .iter()
        .filter_map(|(_, n)| n.label().map(str::to_owned))
        .collect();
    let remove = rig.cfg.texts.bookmark_remove.as_str();
    assert!(names.iter().any(|n| n == remove), "{names:?}");
    // Клик по строке переходит.
    let hit = f
        .text_hits()
        .into_iter()
        .find(|t| t.text.contains("0x108"))
        .unwrap();
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(hit.pos + Vec2::splat(4.0))],
    );
    rig.frame(
        &src,
        &mut st,
        ev::click(hit.pos + Vec2::splat(4.0), Modifiers::NONE),
    );
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_offset(), 0x108);
}

#[test]
fn drag_autoscroll_speed_does_not_depend_on_the_frame_rate() {
    let src = gen_bytes(1 << 20, 39);
    let distance = |fps: u32| {
        let rig = rig();
        let mut st = HexState::new();
        rig.frame(&src, &mut st, vec![]);
        let from = data_cell_center(&st, 0x22);
        let below = Pos2::new(from.x, st.geometry().unwrap().body.bottom() + 5.0);
        rig.frame(&src, &mut st, ev::press(from, Modifiers::NONE));
        for p in [from + Vec2::new(0.0, 30.0), below] {
            rig.frame(&src, &mut st, vec![Event::PointerMoved(p)]);
        }
        rig.rig.set_dt(1.0 / f64::from(fps));
        rig.rig.set_predicted_dt(1.0 / fps as f32);
        rig.idle(&src, &mut st, 1);
        let start = st.scroll_row();
        rig.idle(&src, &mut st, fps as usize);
        st.scroll_row() - start
    };
    let (slow, fast) = (distance(30), distance(240));
    assert!((slow - 30.0).abs() < 1.5, "30 строк/с, а не {slow}");
    assert!((fast - 30.0).abs() < 1.5, "{fast}");
}

#[test]
fn tab_leaves_the_widget_when_there_is_no_text_column() {
    for text_column in [true, false] {
        let src = gen_bytes(4096, 40);
        let mut rig = rig();
        rig.cfg.text_column = text_column;
        let mut st = HexState::new();
        rig.frame(&src, &mut st, vec![]);
        rig.focus(&src, &mut st);
        let id = egui::Id::unique("hex");
        assert!(rig.ctx().memory(|m| m.has_focus(id)));
        let after = |ui: &mut egui::Ui| {
            let _ = ui.button("рядом");
        };
        rig.frame_extra(&src, &egui_hex::NoView, &mut st, vec![], after);
        rig.frame_extra(
            &src,
            &egui_hex::NoView,
            &mut st,
            key(Key::Tab, Modifiers::NONE),
            after,
        );
        rig.frame_extra(&src, &egui_hex::NoView, &mut st, vec![], after);
        assert_eq!(rig.ctx().memory(|m| m.has_focus(id)), text_column);
    }
}
