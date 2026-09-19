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
        out.drop_without_applying_deltas();
        (ev, cmds)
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
