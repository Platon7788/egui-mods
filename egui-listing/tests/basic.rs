//! Headless-тесты: виджет рендерится без паник на пустом и большом
//! источнике, кэширует только видимое, переносит курсор при смене версии.

use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_listing::{
    ArrowKind, JumpArrow, KeyMap, LineBuilder, LineKind, ListingConfig, ListingSource,
    ListingState, ListingTheme, SymbolId, listing,
};
use std::ops::Range;

/// Синтетический источник: `n` строк, адрес = base + 4*i, каждая 10-я —
/// заголовок функции, каждая 5-я — jcc на +3.
struct Fake {
    n: usize,
    base: u64,
    version: u64,
}

impl ListingSource for Fake {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        let addr = self.base + (i as u64) * 4;
        out.address(addr)
            .segment(".text")
            .bytes(&[0x90, 0x90, 0x90, 0x90]);
        if i.is_multiple_of(10) {
            out.kind(LineKind::FunctionHeader)
                .label(&format!("sub_{addr:X}"), SymbolId(i as u64))
                .keyword(" proc near")
                .block_start();
        } else if i.is_multiple_of(5) {
            out.mnemonic("jz")
                .address_ref(&format!("loc_{:X}", addr + 12), addr + 12);
        } else {
            out.mnemonic("mov")
                .register("rax")
                .punct(", ")
                .register("rbx")
                .comment("x");
        }
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        let off = addr.checked_sub(self.base)?;
        let i = (off / 4) as usize;
        (i < self.n).then_some(i)
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn line_arrows(&self, visible: Range<usize>, out: &mut Vec<JumpArrow>) {
        for i in visible {
            if i.is_multiple_of(5) && !i.is_multiple_of(10) && i + 3 < self.n {
                out.push(JumpArrow {
                    from_line: i,
                    to_line: i + 3,
                    kind: ArrowKind::Conditional,
                });
            }
        }
    }
    fn function_header_line(&self, line: usize) -> Option<usize> {
        Some(line - line % 10)
    }
}

/// Стенд: контекст + кадры с событиями. Возвращает команды платформы
/// (в т.ч. `CopyText`).
struct Rig {
    ctx: egui::Context,
    size: Vec2,
    cfg: ListingConfig,
    theme: ListingTheme,
    keymap: KeyMap,
}

impl Rig {
    fn new(size: Vec2) -> Self {
        Self {
            ctx: egui::Context::default(),
            size,
            cfg: ListingConfig::default(),
            theme: ListingTheme::default(),
            keymap: KeyMap::default(),
        }
    }

    fn frame(
        &self,
        src: &Fake,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (egui_listing::ListingEvents, Vec<egui::OutputCommand>) {
        let (ev, cmds, _) = self.frame_full(src, state, events);
        (ev, cmds)
    }

    /// Как `frame`, но ещё и все тексты кадра (для проверки, что popup
    /// реально нарисован).
    fn frame_full(
        &self,
        src: &Fake,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (
        egui_listing::ListingEvents,
        Vec<egui::OutputCommand>,
        Vec<String>,
    ) {
        // Реальный бэкенд шлёт `ModifiersChanged` синхронно с событиями
        // клавиш — повторяем это, чтобы `InputState::modifiers` совпадал.
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let mut all = vec![Event::ModifiersChanged(modifiers)];
        all.extend(events);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events: all,
            ..Default::default()
        };
        let mut ev = egui_listing::ListingEvents::default();
        let mut out = self.ctx.run_ui(input, |ui| {
            ev = listing(
                ui,
                Id::new("t"),
                src,
                &self.cfg,
                &self.theme,
                &self.keymap,
                state,
            );
        });
        let cmds = std::mem::take(&mut out.platform_output.commands);
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
        (ev, cmds, texts)
    }
}

fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
        _ => {}
    }
}

fn run_frames(src: &Fake, state: &mut ListingState, frames: usize, size: Vec2) {
    let rig = Rig::new(size);
    for _ in 0..frames {
        rig.frame(src, state, vec![]);
    }
}

fn click(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn key(k: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        },
        Event::Key {
            key: k,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        },
    ]
}

#[test]
fn empty_source_does_not_panic() {
    let src = Fake {
        n: 0,
        base: 0x1000,
        version: 1,
    };
    let mut st = ListingState::new();
    run_frames(&src, &mut st, 3, Vec2::new(800.0, 600.0));
    assert!(st.visible_range().is_empty());
}

#[test]
fn million_lines_caches_only_visible() {
    let src = Fake {
        n: 1_000_000,
        base: 0x1_4000_0000,
        version: 1,
    };
    let mut st = ListingState::new();
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    let r = st.visible_range();
    assert!(!r.is_empty());
    assert!(r.len() < 200, "видимых строк {}, ожидалось < 200", r.len());
}

#[test]
fn scroll_to_line_and_goto_address() {
    let src = Fake {
        n: 10_000,
        base: 0x1000,
        version: 1,
    };
    let mut st = ListingState::new();
    st.scroll_to_line(5000);
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    assert_eq!(st.cursor_line(), Some(5000));
    assert!(st.visible_range().contains(&5000));
    assert_eq!(st.cursor_address(), Some(0x1000 + 5000 * 4));

    st.goto_address(0x1000 + 100 * 4);
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    assert_eq!(st.cursor_line(), Some(100));
    assert!(st.history.can_back(), "goto записал историю");
}

#[test]
fn version_bump_keeps_cursor_by_address() {
    let mut src = Fake {
        n: 10_000,
        base: 0x1000,
        version: 1,
    };
    let mut st = ListingState::new();
    st.scroll_to_line(500);
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    let addr = st.cursor_address().unwrap();
    // «Переанализ»: базовый адрес тот же, но строк стало на 1000 больше
    // в начале — сдвигаем базу, чтобы адрес курсора теперь был на другой
    // строке.
    src.base -= 1000 * 4;
    src.n += 1000;
    src.version = 2;
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    assert_eq!(st.cursor_address(), Some(addr));
    assert_eq!(st.cursor_line(), Some(1500));
    assert!(
        st.visible_range().contains(&1500),
        "прокрутка догнала адрес"
    );
}

#[test]
fn click_keyboard_and_copy() {
    let src = Fake {
        n: 1000,
        base: 0x1000,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    // Клик по 4-й строке (индекс 3) — в колонке кода.
    let pos = Pos2::new(400.0, 3.5 * row_h);
    let (ev, _) = rig.frame(&src, &mut st, click(pos));
    assert_eq!(ev.clicked, Some(3));
    assert_eq!(st.cursor_line(), Some(3));
    assert!(st.is_selected(3));

    // ↓ ↓ → курсор 5; Shift+↓ → выделение 5..=6.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    assert!(st.is_selected(5) && st.is_selected(6));
    assert_eq!(st.selection.len(), 2);

    // Ctrl+C — две строки в буфер обмена, формат Line.
    let (ev, cmds) = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert_eq!(ev.copied, Some(egui_listing::CopyFormat::Line));
    let text = cmds
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText");
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("0x1014"), "адрес строки 5: {text}");
    assert!(text.contains("jz"), "строка 5 — jz: {text}");

    // ↑ — курсор обратно на 5; Enter на `jz loc_…` — переход на +3,
    // история записана.
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    assert_eq!(ev.navigated, Some(0x1000 + 5 * 4 + 12));
    assert_eq!(st.cursor_line(), Some(8));
    assert!(st.history.can_back());
    // Esc — назад.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));

    // Ctrl+B — закладка на адресе курсора.
    let (ev, _) = rig.frame(&src, &mut st, key(Key::B, Modifiers::COMMAND));
    assert_eq!(ev.bookmark_toggled, Some((0x1014, true)));
    assert!(st.bookmarks.contains(0x1014));

    // Ctrl+End — конец документа.
    rig.frame(&src, &mut st, key(Key::End, Modifiers::COMMAND));
    assert_eq!(st.cursor_line(), Some(999));
    // Клавиатура обрабатывается после сборки кадра — прокрутка видна со
    // следующего кадра.
    rig.frame(&src, &mut st, vec![]);
    assert!(st.visible_range().contains(&999));
}

#[test]
fn letter_hotkeys_open_popups() {
    let src = Fake {
        n: 1000,
        base: 0x1000,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 5.5 * row_h)));
    assert_eq!(st.cursor_line(), Some(5));

    // X — xrefs popup на адрес курсора.
    let (ev, _, texts) = rig.frame_full(&src, &mut st, key(Key::X, Modifiers::NONE));
    assert_eq!(ev.xrefs_shown, Some(0x1000 + 5 * 4));
    assert!(st.xref_popup.is_some());
    let drawn_now = texts.iter().any(|t| t.starts_with("Xrefs"));
    let (_, _, texts2) = rig.frame_full(&src, &mut st, vec![]);
    let drawn_next = texts2.iter().any(|t| t.starts_with("Xrefs"));
    eprintln!(
        "popup drawn: now={drawn_now} next={drawn_next} open={}",
        st.xref_popup.is_some()
    );
    assert!(drawn_next, "popup нарисован на следующем кадре");
    // Esc — закрыть.
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.xref_popup.is_none());

    // Ctrl+G — goto popup.
    rig.frame(&src, &mut st, key(Key::G, Modifiers::COMMAND));
    assert!(st.goto.is_some(), "Ctrl+G открывает goto");
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.goto.is_none());

    // G без модификатора — тоже goto.
    rig.frame(&src, &mut st, key(Key::G, Modifiers::NONE));
    assert!(st.goto.is_some());
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));

    // Ctrl+K — закладки.
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, key(Key::K, Modifiers::COMMAND));
    assert!(st.bookmark_popup);
}

#[test]
fn xref_popup_survives_hover_frames() {
    let src = Fake {
        n: 1000,
        base: 0x1000,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let hover = Pos2::new(400.0, 5.5 * row_h);
    // Только hover (auto_focus), без клика.
    for _ in 0..3 {
        rig.frame(&src, &mut st, vec![Event::PointerMoved(hover)]);
    }
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(0), "auto_focus + ↓ ставит курсор");
    let mut ev = key(Key::X, Modifiers::NONE);
    ev.insert(0, Event::PointerMoved(hover));
    rig.frame(&src, &mut st, ev);
    assert!(st.xref_popup.is_some());
    for i in 0..10 {
        let (_, _, texts) = rig.frame_full(&src, &mut st, vec![Event::PointerMoved(hover)]);
        assert!(st.xref_popup.is_some(), "popup закрылся на кадре {i}");
        if i > 0 {
            assert!(
                texts.iter().any(|t| t.starts_with("Xrefs")),
                "не нарисован на кадре {i}"
            );
        }
    }
}

fn press(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ]
}

fn release(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

#[test]
fn drag_across_rows_selects_line_range() {
    let src = Fake {
        n: 1000,
        base: 0x1000,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y = |line: f32| (line + 0.5) * row_h;
    rig.frame(&src, &mut st, press(Pos2::new(400.0, y(3.0))));
    // Движение через несколько кадров — egui распознаёт drag после порога.
    for l in [3.5, 4.0, 5.0, 7.0] {
        rig.frame(
            &src,
            &mut st,
            vec![Event::PointerMoved(Pos2::new(420.0, y(l)))],
        );
    }
    rig.frame(&src, &mut st, release(Pos2::new(420.0, y(7.0))));
    assert_eq!(st.selection.len(), 5, "строки 3..=7");
    assert!(st.is_selected(3) && st.is_selected(7));
    assert_eq!(st.cursor_line(), Some(7));
    assert!(st.char_sel.is_none(), "диапазон строк — не char-selection");

    // Ctrl+C копирует все 5 строк.
    let (_, cmds) = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    let text = cmds
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText");
    assert_eq!(text.lines().count(), 5);
}

#[test]
fn mark_via_m_and_enter() {
    let src = Fake {
        n: 1000,
        base: 0x1000,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    // Shift+↓ ×2 → 3 строки; M → popup на 3 адреса.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    rig.frame(&src, &mut st, key(Key::M, Modifiers::NONE));
    let p = st.mark_popup.as_ref().expect("mark popup");
    assert_eq!(p.addresses.len(), 3);
    rig.frame(&src, &mut st, vec![]); // TextEdit получает фокус
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    let ch = ev.mark_changed.expect("mark_changed");
    assert_eq!(ch.addresses.len(), 3);
    assert!(ch.mark.is_some());
    assert!(st.mark_popup.is_none());
    assert_eq!(st.marks.len(), 3);
    assert!(st.marks.contains(0x1000 + 4 * 4));
}

#[test]
fn xref_panel_survives_body_click() {
    let src = Fake {
        n: 1000,
        base: 0x1000,
        version: 1,
    };
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 5.5 * row_h)));
    rig.frame(&src, &mut st, key(Key::X, Modifiers::NONE));
    let p = st.xref_popup.as_ref().expect("panel");
    // Строка 5 — `jz loc_…` → секция «из строки» собрана из токенов.
    assert_eq!(p.from.len(), 1);
    assert_eq!(p.from[0].addr, 0x1000 + 5 * 4 + 12);
    // Клик по листингу панель не закрывает; переход через goto — тоже.
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 2.5 * row_h)));
    assert!(st.xref_popup.is_some());
    st.goto_address(0x1000 + 100 * 4);
    rig.frame(&src, &mut st, vec![]);
    assert!(st.xref_popup.is_some());
    assert_eq!(st.cursor_line(), Some(100));
    // Повторный X на другом адресе — переоткрывает; Esc — закрывает.
    rig.frame(&src, &mut st, key(Key::X, Modifiers::NONE));
    assert_eq!(st.xref_popup.as_ref().unwrap().addr, 0x1000 + 100 * 4);
    rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert!(st.xref_popup.is_none());
}
