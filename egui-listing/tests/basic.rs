//! Headless-тесты: виджет рендерится без паник на пустом и большом
//! источнике, кэширует только видимое, переносит курсор при смене версии.

use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_listing::{
    ArrowKind, JumpArrow, KeyMap, LineBuilder, LineKind, ListingConfig, ListingSource,
    ListingState, ListingTheme, SymbolId, listing,
};

/// Синтетический источник: `n` строк, адрес = base + 4*i, каждая 10-я —
/// заголовок функции, каждая 5-я — jcc на +3.
struct Fake {
    n: usize,
    base: u64,
    version: u64,
    /// Сколько раз виджет спросил `build_line`.
    builds: std::cell::Cell<usize>,
    /// Строки помечаются `dim()` (проверка приглушения).
    dim: bool,
    /// Последнее окно, отданное в `line_arrows`.
    last_window: std::cell::RefCell<Option<egui_listing::VisibleLines>>,
    /// Строка 2 получает комментарий на 200 символов (для h-scroll).
    long_comment: bool,
}

impl Fake {
    fn new(n: usize, base: u64) -> Self {
        Self {
            n,
            base,
            version: 1,
            long_comment: false,
            builds: std::cell::Cell::new(0),
            dim: false,
            last_window: std::cell::RefCell::new(None),
        }
    }
}

impl ListingSource for Fake {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        let addr = self.base + (i as u64) * 4;
        if self.dim {
            out.dim();
        }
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
        } else if self.long_comment && i == 2 {
            out.mnemonic("mov")
                .register("rax")
                .punct(", ")
                .register("rbx")
                .comment(&"long ".repeat(40));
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
    fn line_arrows(&self, visible: &egui_listing::VisibleLines, out: &mut Vec<JumpArrow>) {
        *self.last_window.borrow_mut() = Some(visible.clone());
        for i in visible.lines.clone() {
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
    /// Чекбокс над листингом — имитация тулбара приложения.
    toolbar: bool,
    toolbar_flag: std::cell::Cell<bool>,
    /// Часы кадров (для задержки подсказок).
    time: std::cell::Cell<f64>,
}

/// Высота имитации тулбара (checkbox + отступы).
const TOOLBAR_H: f32 = 30.0;

impl Rig {
    fn new(size: Vec2) -> Self {
        Self {
            ctx: egui::Context::default(),
            size,
            cfg: ListingConfig::default(),
            theme: ListingTheme::default(),
            keymap: KeyMap::default(),
            toolbar: false,
            toolbar_flag: std::cell::Cell::new(false),
            time: std::cell::Cell::new(0.0),
        }
    }

    fn frame<S: ListingSource>(
        &self,
        src: &S,
        state: &mut ListingState,
        events: Vec<Event>,
    ) -> (egui_listing::ListingEvents, Vec<egui::OutputCommand>) {
        let (ev, cmds, _) = self.frame_full(src, state, events);
        (ev, cmds)
    }

    /// Как `frame`, но ещё и все тексты кадра (для проверки, что popup
    /// реально нарисован).
    fn frame_full<S: ListingSource>(
        &self,
        src: &S,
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
        self.time.set(self.time.get() + 1.0 / 60.0);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events: all,
            time: Some(self.time.get()),
            ..Default::default()
        };
        let mut ev = egui_listing::ListingEvents::default();
        let mut out = self.ctx.run_ui(input, |ui| {
            if self.toolbar {
                let mut f = self.toolbar_flag.get();
                ui.allocate_ui(Vec2::new(self.size.x, TOOLBAR_H), |ui| {
                    ui.checkbox(&mut f, "toolbar");
                });
                self.toolbar_flag.set(f);
            }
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

fn run_frames<S: ListingSource>(src: &S, state: &mut ListingState, frames: usize, size: Vec2) {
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
    let src = Fake::new(0, 0x1000);
    let mut st = ListingState::new();
    run_frames(&src, &mut st, 3, Vec2::new(800.0, 600.0));
    assert!(st.visible_range().is_empty());
}

#[test]
fn million_lines_caches_only_visible() {
    let src = Fake::new(1_000_000, 0x1_4000_0000);
    let mut st = ListingState::new();
    run_frames(&src, &mut st, 2, Vec2::new(900.0, 600.0));
    let r = st.visible_range();
    assert!(!r.is_empty());
    assert!(r.len() < 200, "видимых строк {}, ожидалось < 200", r.len());
}

#[test]
fn scroll_to_line_and_goto_address() {
    let src = Fake::new(10_000, 0x1000);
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
    let mut src = Fake::new(10_000, 0x1000);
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
    let src = Fake::new(1000, 0x1000);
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
    let src = Fake::new(1000, 0x1000);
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
    let src = Fake::new(1000, 0x1000);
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
    let src = Fake::new(1000, 0x1000);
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
    let src = Fake::new(1000, 0x1000);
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
    let src = Fake::new(1000, 0x1000);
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

fn text_event(t: &str) -> Vec<Event> {
    vec![Event::Text(t.to_owned())]
}

fn wheel(delta: Vec2, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            modifiers,
        },
    ]
}

#[test]
fn comment_and_rename_commit_on_enter() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    // `;` → редактор с текстом «x»; заменяем на «hello» и Enter.
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    assert!(st.editing.is_some());
    rig.frame(&src, &mut st, vec![]); // фокус в TextEdit
    rig.frame(&src, &mut st, text_event("hello"));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    let c = ev.comment_edited.expect("Enter коммитит комментарий");
    assert_eq!(c.line, 4);
    assert_eq!(c.address, Some(0x1000 + 16));
    assert_eq!(c.text, "hello");
    assert!(st.editing.is_none());
    // Esc — отмена без события.
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Escape, Modifiers::NONE));
    assert!(ev.comment_edited.is_none());
    assert!(st.editing.is_none());

    // N на строке 10 (заголовок sub_1028) → rename.
    st.scroll_to_line(10);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(10));
    rig.frame(&src, &mut st, key(Key::N, Modifiers::NONE));
    assert!(st.editing.is_some());
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, text_event("main"));
    let (ev, _) = rig.frame(&src, &mut st, key(Key::Enter, Modifiers::NONE));
    let r = ev.symbol_renamed.expect("Enter коммитит rename");
    assert_eq!(r.symbol, SymbolId(10));
    assert_eq!(r.old, "sub_1028");
    assert_eq!(r.new, "main");
}

#[test]
fn hotkeys_survive_panel_click_and_toolbar_focus() {
    let src = Fake::new(1000, 0x1000);
    let mut rig = Rig::new(Vec2::new(900.0, 600.0));
    rig.toolbar = true;
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y = |line: f32| TOOLBAR_H + (line + 0.5) * row_h;
    rig.frame(&src, &mut st, click(Pos2::new(400.0, y(5.0))));
    assert_eq!(st.cursor_line(), Some(5));

    // Клик по чекбоксу тулбара — фокус уходит ему.
    rig.frame(&src, &mut st, click(Pos2::new(20.0, 12.0)));
    rig.frame(&src, &mut st, vec![]);
    assert!(rig.toolbar_flag.get(), "чекбокс кликнут");
    // Движение мыши над листингом возвращает фокус → ↓ работает.
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(400.0, y(8.0)))],
    );
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(402.0, y(8.0)))],
    );
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(6), "фокус вернулся после тулбара");

    // Панель xrefs на строке 5 (`jz`): секция «из строки» — одна ссылка.
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(5));
    rig.frame(&src, &mut st, key(Key::X, Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    let p = st.xref_popup.as_ref().unwrap();
    assert_eq!(p.from.len(), 1);
    let area = rig
        .ctx
        .memory(|m| m.area_rect(Id::new("t").with("xrefs")))
        .expect("панель нарисована");
    // Ищем кнопку-строку кликами сверху вниз внутри панели.
    let mut navigated = false;
    let mut yy = area.top() + 30.0;
    while yy < area.bottom() - 4.0 && !navigated {
        let (ev, _) = rig.frame(&src, &mut st, click(Pos2::new(area.center().x, yy)));
        let (ev2, _) = rig.frame(&src, &mut st, vec![]);
        navigated = ev.navigated.is_some() || ev2.navigated.is_some();
        yy += 6.0;
    }
    assert!(navigated, "клик по строке панели → переход");
    assert!(st.xref_popup.is_some(), "панель осталась открытой");
    assert_eq!(st.cursor_line(), Some(8));
    // Фокус у листинга: ↓ двигает курсор.
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(
        st.cursor_line(),
        Some(9),
        "хоткеи живы после клика в панели"
    );
}

#[test]
fn selection_and_editor_survive_version_bump() {
    let mut src = Fake::new(10_000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, click(Pos2::new(400.0, 4.5 * row_h)));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    rig.frame(&src, &mut st, key(Key::ArrowDown, Modifiers::SHIFT));
    assert_eq!(st.selection.len(), 3);
    rig.frame(&src, &mut st, key(Key::Semicolon, Modifiers::NONE));
    assert!(st.editing.is_some());
    rig.frame(&src, &mut st, vec![]);
    // «Стриминг»: 1000 строк добавилось в начало.
    src.base -= 1000 * 4;
    src.n += 1000;
    src.version = 2;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.cursor_line(), Some(1006));
    assert_eq!(st.selection.len(), 3, "выделение перенесено по адресам");
    assert!(st.is_selected(1004) && st.is_selected(1006));
    assert_eq!(
        st.editing.as_ref().map(|e| e.line),
        Some(1006),
        "редактор переехал вместе со строкой"
    );
    // Ещё bump без сдвига — ничего не ломается, редактор жив.
    src.version = 3;
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.selection.len(), 3);
    assert!(st.editing.is_some());
}

#[test]
fn cursor_not_hidden_under_sticky_header() {
    let src = Fake::new(1000, 0x1000);
    let rig = Rig::new(Vec2::new(900.0, 600.0));
    let mut st = ListingState::new();
    // Внутри функции 20..29 (заголовок 20), заголовок выше окна → sticky.
    st.scroll_to_line(25);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    st.scroll_row = 23.0;
    // Фокус — через наведение (auto_focus), как у пользователя.
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(400.0, 200.0))],
    );
    rig.frame(
        &src,
        &mut st,
        vec![Event::PointerMoved(Pos2::new(401.0, 200.0))],
    );
    assert!(st.visible_range().start >= 21, "заголовок 20 вне окна");
    // Курсор 25 → ↑↑ = 23 — строка под sticky; прокрутка должна уйти
    // так, чтобы 23 была видна ниже sticky.
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    rig.frame(&src, &mut st, key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(st.cursor_line(), Some(23));
    rig.frame(&src, &mut st, vec![]);
    assert!(
        st.scroll_row <= 22.0,
        "scroll_row={} — курсор спрятался под sticky",
        st.scroll_row
    );
}

#[test]
fn horizontal_scroll_and_copy_without_selection() {
    let mut src = Fake::new(1000, 0x1000);
    src.long_comment = true;
    let rig = Rig::new(Vec2::new(600.0, 400.0));
    let mut st = ListingState::new();
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, vec![]);
    assert_eq!(st.scroll_x, 0.0);
    // Shift+wheel → egui превращает в горизонтальную прокрутку.
    let hover = Pos2::new(300.0, 100.0);
    rig.frame(&src, &mut st, vec![Event::PointerMoved(hover)]);
    for _ in 0..5 {
        rig.frame(
            &src,
            &mut st,
            wheel(Vec2::new(0.0, -60.0), Modifiers::SHIFT),
        );
    }
    rig.frame(&src, &mut st, vec![]);
    assert!(st.scroll_x > 0.0, "scroll_x={}", st.scroll_x);
    // Обычное колесо — вертикаль.
    let before = st.scroll_row;
    rig.frame(&src, &mut st, wheel(Vec2::new(0.0, -60.0), Modifiers::NONE));
    rig.frame(&src, &mut st, vec![]);
    assert!(st.scroll_row > before);

    // Ctrl+C без выделения — строка курсора.
    st.scroll_row = 0.0;
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    rig.frame(&src, &mut st, vec![]);
    rig.frame(&src, &mut st, click(Pos2::new(300.0, 1.5 * row_h)));
    st.selection.clear();
    let (ev, cmds) = rig.frame(&src, &mut st, key(Key::C, Modifiers::COMMAND));
    assert!(ev.copied.is_some());
    let text = cmds
        .iter()
        .find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .expect("CopyText");
    assert_eq!(text.lines().count(), 1);
    // Точная строка зависит от остаточной инерции smooth-scroll egui —
    // сверяем с адресом курсора.
    let cur = st.cursor_line().expect("курсор после клика");
    assert!(
        text.starts_with(&format!("0x{:X}", 0x1000 + cur as u64 * 4)),
        "{text:?}"
    );
}

#[cfg(feature = "knowledge")]
#[test]
fn knowledge_tags_and_tooltip() {
    use egui_listing::knowledge::{Knowledge, Locale};
    /// push rbp / mov rbp, rsp / … — пролог распознаётся детектором.
    struct Prolog;
    impl ListingSource for Prolog {
        fn line_count(&self) -> usize {
            3
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            out.address(0x1000 + i as u64);
            match i {
                0 => {
                    out.mnemonic("push").register("rbp");
                }
                1 => {
                    out.mnemonic("mov")
                        .register("rbp")
                        .punct(", ")
                        .register("rsp");
                }
                _ => {
                    out.mnemonic("ret");
                }
            }
        }
        fn find_by_address(&self, a: u64) -> Option<usize> {
            a.checked_sub(0x1000).map(|d| d as usize).filter(|&i| i < 3)
        }
        fn version(&self) -> u64 {
            1
        }
    }
    let mut rig = Rig::new(Vec2::new(900.0, 400.0));
    rig.cfg.knowledge = Some(Knowledge {
        locale: Locale::En,
        ..Knowledge::default()
    });
    rig.cfg.tooltip_delay = 0.1;
    let mut st = ListingState::new();
    let src = Prolog;
    let frame = |st: &mut ListingState, ev: Vec<Event>| {
        let input = {
            let modifiers = Modifiers::default();
            let mut all = vec![Event::ModifiersChanged(modifiers)];
            all.extend(ev);
            rig.time.set(rig.time.get() + 1.0 / 60.0);
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, rig.size)),
                events: all,
                time: Some(rig.time.get()),
                ..Default::default()
            }
        };
        let mut ev_out = egui_listing::ListingEvents::default();
        let out = rig.ctx.run_ui(input, |ui| {
            ev_out = listing(
                ui,
                Id::new("k"),
                &src,
                &rig.cfg,
                &rig.theme,
                &rig.keymap,
                st,
            );
        });
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        out.drop_without_applying_deltas();
        (ev_out, texts)
    };
    frame(&mut st, vec![]);
    frame(&mut st, vec![]);
    // Тег пролога на строке 0 или 1.
    let tagged = (0..2).filter_map(|l| st.visible_tag(l)).count();
    assert!(tagged >= 1, "детектор пролога дал тег");

    // Наведение на `rbp` в строке 1 → через задержку тултип с «mov».
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    // Колонка кода начинается после адреса/байтов; ищем x перебором.
    let mut hovered = None;
    for x in (150..700).step_by(8) {
        let p = Pos2::new(x as f32, 1.5 * row_h);
        let (ev, _) = frame(&mut st, vec![Event::PointerMoved(p)]);
        if ev.hovered_token.is_some() {
            hovered = Some(p);
            break;
        }
    }
    let p = hovered.expect("токен под мышью найден");
    let mut shown = false;
    for _ in 0..30 {
        let (_, texts) = frame(&mut st, vec![Event::PointerMoved(p)]);
        if texts.iter().any(|t| t.starts_with("mov")) && texts.iter().any(|t| t.len() > 40) {
            shown = true;
            break;
        }
    }
    assert!(shown, "тултип с описанием мнемоники показан после задержки");
}

#[test]
fn lines_are_built_once_and_reused_between_frames() {
    // Раньше `build_line` звался на каждую видимую строку каждый кадр.
    // Теперь — только на строки, въехавшие в окно, и на смену версии.
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let mut src = Fake::new(10_000, 0x1000);
    let mut state = ListingState::new();

    rig.frame(&src, &mut state, vec![]);
    let after_first = src.builds.get();
    assert!(after_first > 5, "первый кадр строит окно: {after_first}");

    for _ in 0..5 {
        rig.frame(&src, &mut state, vec![]);
    }
    assert_eq!(
        src.builds.get(),
        after_first,
        "статичные кадры источник не трогают"
    );

    // Прокрутка колесом на пару строк — строятся только въехавшие.
    let window = state.visible_range().len();
    rig.frame(
        &src,
        &mut state,
        vec![Event::PointerMoved(Pos2::new(300.0, 200.0))],
    );
    let before = src.builds.get();
    rig.frame(
        &src,
        &mut state,
        wheel(Vec2::new(0.0, -30.0), Modifiers::NONE),
    );
    rig.frame(&src, &mut state, vec![]);
    let scrolled = src.builds.get() - before;
    assert!(
        scrolled > 0 && scrolled * 3 < window,
        "прокрутка строит единицы строк, а не окно ({window}): {scrolled}"
    );

    // Смена версии — окно перестраивается целиком.
    let before = src.builds.get();
    src.version += 1;
    rig.frame(&src, &mut state, vec![]);
    assert!(
        src.builds.get() - before > 5,
        "после version() кэш сбрасывается"
    );
}

#[test]
fn line_arrows_window_carries_addresses() {
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let src = Fake::new(1000, 0x1000);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);
    let w = src.last_window.borrow().clone().expect("окно передано");
    let r = w.addresses.clone().expect("адреса видимых строк");
    assert_eq!(*r.start(), 0x1000, "первая видимая строка");
    assert!(*r.end() > *r.start(), "окно не вырождено: {r:?}");
    assert!(w.contains_address(*r.end()));
    assert!(!w.contains_address(r.end() + 4));
}

// ─── wrap_comments ────────────────────────────────────────────────────

/// Источник с одной баннерной строкой на 500 символов сверху и
/// N инструкций дальше. Возвращает `LineKind::Comment` для строки 0.
struct BannerFake {
    n: usize,
    banner: String,
    build_calls: std::cell::Cell<usize>,
}

impl BannerFake {
    fn new(n: usize, banner: &str) -> Self {
        Self {
            n,
            banner: banner.to_owned(),
            build_calls: std::cell::Cell::new(0),
        }
    }
}

impl ListingSource for BannerFake {
    fn line_count(&self) -> usize {
        self.n
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        self.build_calls.set(self.build_calls.get() + 1);
        if i == 0 {
            out.kind(LineKind::Comment).comment(&self.banner);
            return;
        }
        let addr = 0x4000 + (i as u64) * 4;
        out.address(addr)
            .segment(".text")
            .bytes(&[0x90])
            .mnemonic("nop");
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        addr.checked_sub(0x4000)
            .map(|o| (o / 4) as usize)
            .filter(|&i| i < self.n)
    }
    fn version(&self) -> u64 {
        1
    }
}

#[test]
fn wrap_comments_flag_wraps_banner_and_keeps_other_lines_intact() {
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.wrap_comments = true;
    let banner = "PE0064 scanned data section vtable recovery ".repeat(6);
    let src = BannerFake::new(200, &banner);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);

    // Строка 0 (баннер) — visual span > 1 после wrap.
    let span0 = state.visual_rows_of(0);
    assert!(span0 >= 2, "баннер должен занимать >1 визуальной строки: {span0}");
    // Остальные строки — 1.
    for line in state.cached_lines().skip(1) {
        assert_eq!(state.visual_rows_of(line), 1, "инструкция {line} не должна wrap-иться");
    }
}

#[test]
fn wrap_comments_off_is_bitwise_default_behavior() {
    let rig = Rig::new(Vec2::new(500.0, 400.0));
    // rig.cfg.wrap_comments по умолчанию false.
    let banner = "very long banner line ".repeat(20);
    let src = BannerFake::new(50, &banner);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);

    // Без флага все строки — span 1.
    for line in state.cached_lines() {
        assert_eq!(state.visual_rows_of(line), 1);
    }
}

#[test]
fn wrap_comments_click_on_wrapped_line_selects_it() {
    let mut rig = Rig::new(Vec2::new(420.0, 300.0));
    rig.cfg.wrap_comments = true;
    let banner = "word ".repeat(80);
    let src = BannerFake::new(30, &banner);
    let mut state = ListingState::new();
    // 2 кадра: стенд как в других тестах — первый кадр раскачивает scroll.
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);
    let span0 = state.visual_rows_of(0);
    assert!(span0 >= 2, "wrap ожидается: {span0}");

    // Клик по СЕРЕДИНЕ второй visual-строки баннера (внутри строки 0).
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y_second_visual = row_h * 1.5; // сразу под первой визуальной строкой
    rig.frame(&src, &mut state, click(Pos2::new(220.0, y_second_visual)));
    assert_eq!(
        state.cursor_line(),
        Some(0),
        "клик по visual-продолжению баннера должен попасть в строку 0"
    );
}

#[test]
fn wrap_comments_next_line_stays_below_wrapped_banner() {
    // Высокий body — чтобы даже перенесённый на 10+ строк баннер уместился.
    let mut rig = Rig::new(Vec2::new(420.0, 600.0));
    rig.cfg.wrap_comments = true;
    let banner = "payload ".repeat(30);
    let src = BannerFake::new(30, &banner);
    let mut state = ListingState::new();
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);
    let span0 = state.visual_rows_of(0);
    assert!(span0 >= 2, "span0={span0}");

    // Y-центр строки 1 должен быть НИЖЕ визуального конца баннера.
    let row_h = rig.cfg.row_height(rig.cfg.font_size);
    let y_row1 = span0 as f32 * row_h + row_h * 0.5;
    assert!(y_row1 < 600.0, "тест плохо параметризован: y_row1={y_row1}");
    rig.frame(&src, &mut state, click(Pos2::new(220.0, y_row1)));
    assert_eq!(state.cursor_line(), Some(1));
}

#[test]
fn wrap_comments_survives_million_lines_stability() {
    // Стресс: миллион строк, каждая 1000-я — баннер. Проверяем что
    // виджет не паникует, а row_spans для видимых баннеров > 1.
    let mut rig = Rig::new(Vec2::new(500.0, 400.0));
    rig.cfg.wrap_comments = true;
    let banner = "banner text section ".repeat(15);
    // Класс-переходник: строит и баннер, и инструкции.
    struct Mixed {
        banner: String,
    }
    impl ListingSource for Mixed {
        fn line_count(&self) -> usize {
            1_000_000
        }
        fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
            if i.is_multiple_of(1000) {
                out.kind(LineKind::Comment).comment(&self.banner);
                return;
            }
            let addr = 0x4000 + (i as u64) * 4;
            out.address(addr)
                .segment(".text")
                .bytes(&[0x90])
                .mnemonic("nop");
        }
        fn find_by_address(&self, addr: u64) -> Option<usize> {
            addr.checked_sub(0x4000)
                .map(|o| (o / 4) as usize)
                .filter(|&i| i < 1_000_000)
        }
        fn version(&self) -> u64 {
            1
        }
    }
    let src = Mixed {
        banner: banner.clone(),
    };
    let mut state = ListingState::new();
    // Начало.
    rig.frame(&src, &mut state, vec![]);
    // Прокрутка на строку с баннером (по модулю 1000 с запасом).
    state.scroll_row = 999.0;
    rig.frame(&src, &mut state, vec![]);
    rig.frame(&src, &mut state, vec![]);
    // Ищем баннер в кэше: строка с индексом кратным 1000.
    let mut banner_span = None;
    for line in state.cached_lines() {
        if line.is_multiple_of(1000) {
            banner_span = Some(state.visual_rows_of(line));
            break;
        }
    }
    let sp = banner_span.expect("хотя бы один баннер должен быть виден");
    assert!(sp >= 2, "баннер занимает >1 визуальной строки: {sp}");

    // Крутанём на середину и на конец — виджет не паникует.
    state.scroll_row = 500_000.0;
    rig.frame(&src, &mut state, vec![]);
    state.scroll_row = 999_990.0;
    rig.frame(&src, &mut state, vec![]);
}
