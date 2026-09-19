//! Headless-тесты: виджет рендерится без паник на пустом и большом
//! источнике, кэширует только видимое, переносит курсор при смене версии.

use egui::{Id, Pos2, Rect, Vec2};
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
        if i % 10 == 0 {
            out.kind(LineKind::FunctionHeader)
                .label(&format!("sub_{addr:X}"), SymbolId(i as u64))
                .keyword(" proc near")
                .block_start();
        } else if i % 5 == 0 {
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
            if i % 5 == 0 && i % 10 != 0 && i + 3 < self.n {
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

fn run_frames(src: &Fake, state: &mut ListingState, frames: usize, size: Vec2) {
    let ctx = egui::Context::default();
    let cfg = ListingConfig::default();
    let theme = ListingTheme::default();
    let keymap = KeyMap::default();
    for _ in 0..frames {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| {
            let _ = listing(ui, Id::new("t"), src, &cfg, &theme, &keymap, state);
        });
        out.drop_without_applying_deltas();
    }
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
