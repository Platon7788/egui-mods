//! Заявки VectRE (MG, STR-UI №1, RV-H H7, UI-2 №3, UI-3 №5, UI-5 №1):
//! Shift+F3, пункты хоста в контекстном меню, гарнитура токена, `reveal_line`,
//! форматы копирования, `LineKind::Text`, выделение по адресам, `open_xrefs`.

#![allow(clippy::single_range_in_vec_init)]

use egui::{Event, FontFamily, Id, Key, Modifiers, Vec2};
use egui_listing::{
    CopyFormat, KeyMap, LineBuilder, LineKind, ListingConfig, ListingEvents, ListingSource,
    ListingState, ListingTheme, Token, TokenClass, compose_code, listing, listing_with_menu,
};
use egui_test_rig::{FrameOutput, Rig, ev};
use std::cell::Cell;
use std::ops::Range;

const BASE: u64 = 0x1000;

fn addr(i: usize) -> u64 {
    BASE + 4 * i as u64
}

/// `n` строк по 4 байта; строки `>= built` — заглушки несобранного чанка.
struct Src {
    n: usize,
    built: Cell<usize>,
    version: Cell<u64>,
    /// Каждая 10-я строка — заголовок без адреса.
    headers: bool,
    /// Строки — `LineKind::Text` с мнемоникой и операндом.
    text: bool,
    family: Option<FontFamily>,
    tag_all: bool,
    find_calls: Cell<usize>,
}

impl Src {
    fn new(n: usize) -> Self {
        Self {
            n,
            built: Cell::new(n),
            version: Cell::new(1),
            headers: false,
            text: false,
            family: None,
            tag_all: false,
            find_calls: Cell::new(0),
        }
    }
}

impl ListingSource for Src {
    fn line_count(&self) -> usize {
        self.n
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        if i >= self.built.get() {
            out.kind(LineKind::Blank);
            return;
        }
        if self.headers && i.is_multiple_of(10) {
            out.kind(LineKind::Comment).comment("header");
            return;
        }
        out.address(addr(i)).bytes(&[0x90; 4]);
        if i == 250 {
            out.mnemonic("call").address_ref("sub_x", 0x1040);
            return;
        }
        if self.text {
            out.kind(LineKind::Text).mnemonic("if");
        } else {
            out.mnemonic("nop");
        }
        match &self.family {
            Some(f) => {
                out.token(Token::new("(banner)", TokenClass::Plain).with_font_family(f.clone()));
            }
            None if self.text => {
                out.plain("(x)");
            }
            None => {}
        }
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        self.find_calls.set(self.find_calls.get() + 1);
        let i = usize::try_from(a.checked_sub(BASE)? / 4).ok()?;
        (i < self.built.get() && !(self.headers && i.is_multiple_of(10))).then_some(i)
    }
    fn lines_built(&self, lines: Range<usize>) -> bool {
        lines.end <= self.built.get()
    }
    fn xrefs_from(&self, a: u64, out: &mut Vec<egui_listing::Xref>) {
        // Исходящая ссылка строки 250 (`call sub_x`).
        if a == addr(250) {
            out.push(egui_listing::Xref {
                addr: 0x1040,
                kind: egui_listing::XrefKind::Call,
                label: "sub_x".into(),
            });
        }
    }
    fn line_tag(&self, _: &egui_listing::LineContext<'_>) -> Option<egui_listing::LineTag> {
        self.tag_all.then(|| egui_listing::LineTag {
            text: "tag".into(),
            kind: egui_listing::TagKind::Info,
        })
    }
}

struct H {
    rig: Rig,
    cfg: ListingConfig,
    state: ListingState,
}

impl H {
    fn new() -> Self {
        let mut state = ListingState::new();
        state.hide_addr = false;
        Self {
            rig: Rig::new([900.0, 400.0]),
            cfg: ListingConfig::default(),
            state,
        }
    }

    fn id() -> Id {
        Id::unique("consumer-requests")
    }

    fn focus(&self) {
        self.rig.ctx().memory_mut(|m| m.request_focus(Self::id()));
    }

    fn frame(&mut self, src: &Src, input: Vec<Event>) -> (ListingEvents, FrameOutput) {
        let mut events = ListingEvents::default();
        let out = self.rig.frame(input, |ui| {
            events = listing(
                ui,
                Self::id(),
                src,
                &self.cfg,
                &ListingTheme::default(),
                &KeyMap::default(),
                &mut self.state,
            );
        });
        (events, out)
    }

    fn frames(&mut self, src: &Src, n: usize) -> ListingEvents {
        let mut last = ListingEvents::default();
        for _ in 0..n {
            last = self.frame(src, vec![]).0;
        }
        last
    }
}

// ─── UI-3 №5: Shift+F3 ───────────────────────────────────────────────

#[test]
fn shift_f3_is_find_prev_and_f3_is_find_next() {
    let src = Src::new(50);
    let mut h = H::new();
    h.frames(&src, 2);
    h.focus();
    let (e, _) = h.frame(&src, ev::key(Key::F3, Modifiers::SHIFT));
    assert!(e.find_prev_requested && !e.find_next_requested);
    let (e, _) = h.frame(&src, ev::key(Key::F3, Modifiers::NONE));
    assert!(e.find_next_requested && !e.find_prev_requested);
    let (e, _) = h.frame(&src, vec![]);
    assert!(!e.find_next_requested && !e.find_prev_requested);
}

// ─── UI-5 №1: пункты хоста в контекстном меню ────────────────────────

#[test]
fn host_menu_items_follow_builtin_ones_and_report_action_with_target() {
    let src = Src::new(50);
    let mut h = H::new();
    h.state.hide_bytes = true;
    let (_, first) = h.frame(&src, vec![]);
    let row = first
        .text_hits()
        .into_iter()
        .find(|t| t.text.contains("nop"))
        .expect("видимая строка");
    let calls = Cell::new(0usize);
    let run = |h: &mut H, input: Vec<Event>| {
        let mut events = ListingEvents::default();
        let out = h.rig.frame(input, |ui| {
            events = listing_with_menu(
                ui,
                H::id(),
                &src,
                &h.cfg,
                &ListingTheme::default(),
                &KeyMap::default(),
                &mut h.state,
                &mut |ui, _info| {
                    calls.set(calls.get() + 1);
                    ui.button("Где этот адрес").clicked().then_some(77)
                },
            );
        });
        (events, out)
    };
    // Меню закрыто — замыкание не вызывается.
    run(&mut h, vec![]);
    assert_eq!(calls.get(), 0);
    run(
        &mut h,
        ev::right_click(row.pos + Vec2::new(4.0, 4.0), Modifiers::NONE),
    );
    let mut menu = FrameOutput::default();
    for _ in 0..4 {
        menu = run(&mut h, vec![]).1;
    }
    assert!(calls.get() > 0);
    let hits = menu.text_hits();
    let builtin = hits
        .iter()
        .find(|t| t.text.starts_with("Перейти к адресу"))
        .expect("встроенный пункт");
    let host = hits
        .iter()
        .find(|t| t.text == "Где этот адрес")
        .expect("пункт хоста");
    assert!(
        host.pos.y > builtin.pos.y,
        "пункты хоста идут после встроенных"
    );
    let (clicked, _) = run(
        &mut h,
        ev::click(host.pos + Vec2::new(4.0, 4.0), Modifiers::NONE),
    );
    let (id, info) = clicked
        .context_action
        .or_else(|| run(&mut h, vec![]).0.context_action)
        .expect("действие хоста");
    assert_eq!(id, 77);
    assert_eq!(info.line, Some(0));
    assert_eq!(info.address, Some(addr(0)));
    // Меню закрылось после действия.
    let n = calls.get();
    for _ in 0..3 {
        run(&mut h, vec![]);
    }
    assert_eq!(calls.get(), n, "закрытое меню замыкание не зовёт");
}

// ─── UI-2 №3: гарнитура токена ───────────────────────────────────────

fn families(out: &FrameOutput, needle: &str) -> Vec<(String, FontFamily)> {
    out.galleys()
        .into_iter()
        .filter(|(_, g)| g.text().contains(needle))
        .flat_map(|(_, g)| {
            g.job
                .sections
                .iter()
                .map(|s| {
                    (
                        g.job.text[s.byte_range.start.0..s.byte_range.end.0].to_owned(),
                        s.format.font_id.family.clone(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn token_font_family_applies_to_its_section_only_and_updates_on_change() {
    let mut src = Src::new(20);
    src.family = Some(FontFamily::Proportional);
    let mut h = H::new();
    let (_, out) = h.frame(&src, vec![]);
    let secs = families(&out, "(banner)");
    let banner = secs.iter().find(|(t, _)| t == "(banner)").expect("секция");
    assert_eq!(banner.1, FontFamily::Proportional);
    let nop = secs.iter().find(|(t, _)| t == "nop").expect("секция nop");
    assert_eq!(
        nop.1,
        FontFamily::Monospace,
        "прочие токены — основная гарнитура"
    );
    // Смена гарнитуры при том же тексте: кэш галлей не залипает.
    src.family = Some(FontFamily::Monospace);
    src.version.set(2);
    let (_, out) = h.frame(&src, vec![]);
    let secs = families(&out, "(banner)");
    assert!(
        secs.iter()
            .filter(|(t, _)| t == "(banner)")
            .all(|(_, f)| *f == FontFamily::Monospace)
    );
}

#[test]
fn builder_font_family_last_sets_family_on_last_token() {
    let mut line = egui_listing::Line::default();
    LineBuilder::new(&mut line)
        .plain("a")
        .plain("b")
        .font_family_last(FontFamily::Proportional);
    assert_eq!(line.operands[0].font_family, None);
    assert_eq!(line.operands[1].font_family, Some(FontFamily::Proportional));
}

// ─── H7 №1: reveal_line ──────────────────────────────────────────────

#[test]
fn reveal_line_scrolls_only_when_outside_and_keeps_cursor_and_events() {
    let src = Src::new(500);
    let mut h = H::new();
    h.state.scroll_to_line(0);
    h.frames(&src, 3);
    assert_eq!(h.state.cursor_line(), Some(0));
    let top = h.state.scroll_row;
    // Видимая строка — ничего не двигает, события молчат.
    h.state.reveal_line(3);
    let e = h.frames(&src, 3);
    assert_eq!(h.state.scroll_row, top, "видимая строка не прокручивает");
    assert!(e.navigated.is_none() && e.cursor_moved.is_none());
    // Далёкая строка — показывается; курсор и события не затронуты.
    h.state.reveal_line(300);
    let mut seen = ListingEvents::default();
    for _ in 0..4 {
        let (e, _) = h.frame(&src, vec![]);
        seen.navigated = seen.navigated.or(e.navigated);
        seen.cursor_moved = seen.cursor_moved.or(e.cursor_moved);
        seen.selection_changed |= e.selection_changed;
    }
    assert!(h.state.cached_lines().contains(&300), "строка 300 в окне");
    assert!(h.state.scroll_row > top);
    assert_eq!(h.state.cursor_line(), Some(0), "курсор не меняется");
    assert!(seen.navigated.is_none() && seen.cursor_moved.is_none());
    assert!(!seen.selection_changed);
    // Строка чуть выше окна — минимальный сдвиг: она у верхнего края.
    let before = h.state.scroll_row;
    h.state.reveal_line(before as usize - 2);
    h.frames(&src, 3);
    assert!(h.state.scroll_row < before);
    assert!(h.state.scroll_row >= before - 6.0, "сдвиг минимальный");
    // За концом источника — игнор.
    let s = h.state.scroll_row;
    h.state.reveal_line(10_000);
    h.frames(&src, 3);
    assert_eq!(h.state.scroll_row, s);
}

// ─── H7 №2: форматы копирования ──────────────────────────────────────

fn copy_menu_texts(h: &mut H, src: &Src) -> Vec<String> {
    h.state.copy_as_menu = true;
    let mut out = FrameOutput::default();
    for _ in 0..3 {
        out = h.frame(src, vec![]).1;
    }
    out.texts()
}

#[test]
fn copy_formats_limit_menu_and_bytes_formats_hide_without_bytes_column() {
    let src = Src::new(20);
    // По умолчанию — все.
    let mut h = H::new();
    let all = copy_menu_texts(&mut h, &src);
    for f in CopyFormat::ALL {
        assert!(all.iter().any(|t| t == f.label()), "{f:?}: {all:?}");
    }
    // Явный набор.
    let mut h = H::new();
    h.cfg.copy_formats = &[CopyFormat::Code, CopyFormat::Line];
    let some = copy_menu_texts(&mut h, &src);
    assert!(some.iter().any(|t| t == CopyFormat::Code.label()));
    assert!(some.iter().any(|t| t == CopyFormat::Line.label()));
    assert!(!some.iter().any(|t| t == CopyFormat::Address.label()));
    // bytes_max == 0 — форматы с байтами скрыты, остальные на месте.
    let mut h = H::new();
    h.cfg.bytes_max = 0;
    let nob = copy_menu_texts(&mut h, &src);
    for f in CopyFormat::ALL {
        assert_eq!(
            nob.iter().any(|t| t == f.label()),
            !f.needs_bytes(),
            "{f:?}"
        );
    }
    let cfg = ListingConfig {
        bytes_max: 0,
        copy_formats: &[CopyFormat::Bytes, CopyFormat::Code, CopyFormat::Code],
        ..ListingConfig::default()
    };
    assert_eq!(
        cfg.menu_copy_formats().collect::<Vec<_>>(),
        [CopyFormat::Code]
    );
}

// ─── H7 №3: LineKind::Text ───────────────────────────────────────────

#[test]
fn text_kind_has_no_mnemonic_column() {
    let cfg = ListingConfig::default();
    let compose = |kind| {
        let mut line = egui_listing::Line::default();
        LineBuilder::new(&mut line)
            .kind(kind)
            .mnemonic("if")
            .plain("(x)");
        let mut code = egui_listing::CodeText::default();
        compose_code(&line, &cfg, &mut code);
        code.text
    };
    assert_eq!(compose(LineKind::Text), "if(x)");
    assert_ne!(
        compose(LineKind::Instruction),
        "if(x)",
        "у инструкции паддинг"
    );
}

#[test]
fn text_kind_skips_inlay_tags_but_instructions_keep_them() {
    let mut text = Src::new(20);
    text.text = true;
    text.tag_all = true;
    let mut h = H::new();
    h.frames(&text, 3);
    assert!(
        (0..10).all(|l| h.state.visible_tag(l).is_none()),
        "теги ассемблерного слоя пропускают Text"
    );
    let mut asm = Src::new(20);
    asm.tag_all = true;
    let mut h = H::new();
    h.frames(&asm, 3);
    assert!(
        h.state.visible_tag(1).is_some(),
        "контроль: у инструкции тег есть"
    );
}

// ─── MG: выделение по адресам ────────────────────────────────────────

#[test]
fn selected_address_ranges_cover_first_to_last_byte_and_use_nearest_addressed() {
    let mut src = Src::new(300);
    src.headers = true;
    let mut h = H::new();
    h.frames(&src, 2);
    h.state.selection.replace_range(2..6);
    assert_eq!(
        h.state.selected_address_ranges(&src).unwrap(),
        vec![addr(2)..addr(5) + 4]
    );
    // Заголовок (строка 10, без адреса) в начале и конце — ближайшие адресные.
    h.state.selection.replace_range(10..21);
    assert_eq!(
        h.state.selected_address_ranges(&src).unwrap(),
        vec![addr(11)..addr(19) + 4],
        "11..=19 адресные; 10 и 20 — заголовки"
    );
    // Несколько отрезков.
    h.state.selection.replace_ranges([3..4, 41..43]);
    assert_eq!(
        h.state.selected_address_ranges(&src).unwrap(),
        vec![addr(3)..addr(3) + 4, addr(41)..addr(42) + 4]
    );
    // Пустое выделение.
    h.state.selection.clear();
    assert_eq!(h.state.selected_address_ranges(&src).unwrap(), vec![]);
}

#[test]
fn selected_address_ranges_reports_unbuilt_chunks_with_resolved_rest() {
    let src = Src::new(300);
    src.built.set(100);
    let mut h = H::new();
    h.frames(&src, 2);
    h.state.selection.replace_ranges([5..7, 90..120]);
    let err = h.state.selected_address_ranges(&src).unwrap_err();
    assert_eq!(err.lines, vec![90..120]);
    assert_eq!(err.resolved, vec![addr(5)..addr(6) + 4]);
    assert!(err.to_string().contains("несобранные"));
    src.built.set(300);
    assert!(h.state.selected_address_ranges(&src).is_ok());
}

#[test]
fn select_addresses_selects_covering_rows_and_emits_selection_changed() {
    let src = Src::new(300);
    let mut h = H::new();
    h.frames(&src, 2);
    h.state.select_addresses([addr(2)..addr(5) + 4], false);
    let (e, _) = h.frame(&src, vec![]);
    assert!(e.selection_changed);
    assert_eq!(h.state.selection.ranges().collect::<Vec<_>>(), vec![2..6]);
    assert!(!h.state.has_pending_address_selection());
    // Курсор не тронут, событий навигации нет.
    assert!(e.navigated.is_none() && e.cursor_moved.is_none());
    // Round-trip.
    assert_eq!(
        h.state.selected_address_ranges(&src).unwrap(),
        vec![addr(2)..addr(5) + 4]
    );
    // Пустой список — очистка.
    h.state.select_addresses([], false);
    h.frames(&src, 1);
    assert!(h.state.selection.is_empty());
}

#[test]
fn select_addresses_with_scroll_reveals_first_row_without_moving_cursor() {
    let src = Src::new(500);
    let mut h = H::new();
    h.state.scroll_to_line(0);
    h.frames(&src, 3);
    h.state.select_addresses([addr(300)..addr(302)], true);
    h.frames(&src, 4);
    assert!(h.state.cached_lines().contains(&300));
    assert_eq!(
        h.state.selection.ranges().collect::<Vec<_>>(),
        vec![300..302]
    );
    assert_eq!(h.state.cursor_line(), Some(0));
}

#[test]
fn select_addresses_waits_for_unbuilt_chunk_and_retries_only_on_new_version() {
    let src = Src::new(300);
    src.built.set(100);
    let mut h = H::new();
    h.frames(&src, 2);
    h.state.selection.replace_range(1..2);
    // Один отрезок в построенной части, один — в несобранной.
    h.state
        .select_addresses([addr(4)..addr(6), addr(150)..addr(153)], false);
    let (e, _) = h.frame(&src, vec![]);
    assert!(e.selection_changed);
    assert_eq!(h.state.selection.ranges().collect::<Vec<_>>(), vec![4..6]);
    assert!(h.state.has_pending_address_selection(), "хвост ждёт чанк");
    // Покой: без новой версии источник не опрашивается повторно.
    let calls = src.find_calls.get();
    h.frames(&src, 5);
    assert_eq!(src.find_calls.get(), calls, "ожидание событийное");
    // Чанк пришёл.
    src.built.set(300);
    src.version.set(2);
    let (e, _) = h.frame(&src, vec![]);
    assert!(e.selection_changed);
    assert_eq!(
        h.state.selection.ranges().collect::<Vec<_>>(),
        vec![4..6, 150..153]
    );
    assert!(!h.state.has_pending_address_selection());
}

#[test]
fn user_selection_change_cancels_pending_address_selection() {
    let src = Src::new(300);
    src.built.set(100);
    let mut h = H::new();
    h.frames(&src, 2);
    h.state.select_addresses([addr(150)..addr(152)], false);
    h.frames(&src, 1);
    assert!(h.state.has_pending_address_selection());
    h.state.selection.single(7);
    src.built.set(300);
    src.version.set(2);
    h.frames(&src, 2);
    assert!(!h.state.has_pending_address_selection());
    assert_eq!(h.state.selection.ranges().collect::<Vec<_>>(), vec![7..8]);
}

// ─── STR-UI №1: open_xrefs ───────────────────────────────────────────

#[test]
fn open_xrefs_fills_title_and_from_section_by_tokens_even_off_window() {
    let src = Src::new(300);
    let mut h = H::new();
    h.frames(&src, 2);
    assert!(!h.state.cached_lines().contains(&250), "строка вне окна");
    h.state.open_xrefs(addr(250));
    let (e, _) = h.frame(&src, vec![]);
    assert_eq!(e.xrefs_shown, Some(addr(250)));
    let popup = h.state.xrefs_popup().expect("панель открыта");
    assert_eq!(popup.addr, addr(250));
    assert_eq!(
        popup.title, "call    sub_x",
        "заголовок — по строке, как у X"
    );
    assert_eq!(popup.from.len(), 1);
    assert_eq!(popup.from[0].addr, 0x1040);
    // Повторный вызов не закрывает панель (в отличие от клавиши X).
    h.state.open_xrefs(addr(250));
    h.frame(&src, vec![]);
    assert!(h.state.xrefs_popup().is_some());
}

#[test]
fn open_xrefs_after_goto_uses_the_navigated_row() {
    let src = Src::new(300);
    let mut h = H::new();
    h.frames(&src, 2);
    h.state.goto_address(addr(250));
    h.state.open_xrefs(addr(250));
    let (e, _) = h.frame(&src, vec![]);
    assert_eq!(e.navigated, Some(addr(250)));
    assert_eq!(h.state.xrefs_popup().map(|p| p.from.len()), Some(1));
}

// ─── Ревью: select_addresses переживает перенос выделения ────────────

/// Источник со вставкой строк сверху: строка `i` — адресный индекс
/// `first + i`; индексы `>= unbuilt_from` — заглушки несобранного чанка.
struct Shift {
    first: Cell<usize>,
    n: Cell<usize>,
    unbuilt_from: Cell<usize>,
    version: Cell<u64>,
}

impl Shift {
    fn new() -> Self {
        Self {
            first: Cell::new(100),
            n: Cell::new(300),
            unbuilt_from: Cell::new(250),
            version: Cell::new(1),
        }
    }
    /// Пришли `k` строк выше всех прежних.
    fn insert_above(&self, k: usize) {
        self.first.set(self.first.get() - k);
        self.n.set(self.n.get() + k);
        self.version.set(self.version.get() + 1);
    }
    fn build_all(&self) {
        self.unbuilt_from.set(usize::MAX);
        self.version.set(self.version.get() + 1);
    }
}

impl ListingSource for Shift {
    fn line_count(&self) -> usize {
        self.n.get()
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        let k = self.first.get() + i;
        if k >= self.unbuilt_from.get() {
            out.kind(LineKind::Blank);
            return;
        }
        out.address(addr(k)).bytes(&[0x90; 4]).mnemonic("nop");
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        let k = usize::try_from(a.checked_sub(BASE)? / 4).ok()?;
        let i = k.checked_sub(self.first.get())?;
        (i < self.n.get() && k < self.unbuilt_from.get()).then_some(i)
    }
    fn lines_built(&self, lines: Range<usize>) -> bool {
        self.first.get() + lines.end <= self.unbuilt_from.get()
    }
}

fn shift_frames(h: &mut H, src: &Shift, n: usize) {
    for _ in 0..n {
        let mut events = ListingEvents::default();
        h.rig.frame(vec![], |ui| {
            events = listing(
                ui,
                H::id(),
                src,
                &h.cfg,
                &ListingTheme::default(),
                &KeyMap::default(),
                &mut h.state,
            );
        });
        drop(events);
    }
}

fn sel(h: &H) -> Vec<Range<usize>> {
    h.state.selection.ranges().collect()
}

#[test]
fn pending_address_selection_survives_rows_inserted_above_not_yet_applied() {
    let src = Shift::new();
    let mut h = H::new();
    shift_frames(&mut h, &src, 3);
    h.state.selection.replace_range(5..8);
    shift_frames(&mut h, &src, 2);
    // Цель в несобранном чанке (адресные индексы 300..303 -> строки 200..203).
    h.state.select_addresses([addr(300)..addr(303)], false);
    shift_frames(&mut h, &src, 2);
    assert!(h.state.has_pending_address_selection());
    assert_eq!(sel(&h), vec![5..8], "пока чанка нет — выделение прежнее");
    // Сверху приехали 20 строк: выделение переехало, запрос жив.
    src.insert_above(20);
    shift_frames(&mut h, &src, 2);
    assert_eq!(sel(&h), vec![25..28], "перенос по адресам");
    assert!(
        h.state.has_pending_address_selection(),
        "собственный перенос не отменяет запрос"
    );
    // Чанк пришёл: запрос применяется по новым индексам (300 - 80).
    src.build_all();
    shift_frames(&mut h, &src, 2);
    assert_eq!(sel(&h), vec![220..223]);
    assert!(!h.state.has_pending_address_selection());
}

#[test]
fn pending_address_selection_survives_rows_inserted_above_partially_applied() {
    let src = Shift::new();
    let mut h = H::new();
    shift_frames(&mut h, &src, 3);
    h.state
        .select_addresses([addr(110)..addr(112), addr(300)..addr(303)], false);
    shift_frames(&mut h, &src, 2);
    assert_eq!(sel(&h), vec![10..12], "построенная часть применена");
    assert!(h.state.has_pending_address_selection(), "хвост ждёт чанк");
    src.insert_above(20);
    shift_frames(&mut h, &src, 2);
    assert_eq!(sel(&h), vec![30..32]);
    assert!(h.state.has_pending_address_selection());
    src.build_all();
    shift_frames(&mut h, &src, 2);
    assert_eq!(sel(&h), vec![30..32, 220..223]);
    assert!(!h.state.has_pending_address_selection());
}

#[test]
fn user_edit_after_shift_still_cancels_pending_address_selection() {
    let src = Shift::new();
    let mut h = H::new();
    shift_frames(&mut h, &src, 3);
    h.state.selection.replace_range(5..8);
    shift_frames(&mut h, &src, 2);
    h.state.select_addresses([addr(300)..addr(303)], false);
    src.insert_above(20);
    shift_frames(&mut h, &src, 2);
    assert!(h.state.has_pending_address_selection());
    h.state.selection.single(40);
    // Та же версия источника: ожидание гаснет сразу.
    shift_frames(&mut h, &src, 1);
    assert!(!h.state.has_pending_address_selection());
    src.build_all();
    shift_frames(&mut h, &src, 2);
    assert_eq!(sel(&h), vec![40..41]);
}

// ─── Ревью: незарегистрированная гарнитура, разделитель меню ─────────

#[test]
fn unregistered_font_family_falls_back_to_main_without_panic() {
    let mut src = Src::new(20);
    src.family = Some(FontFamily::Name("no-such-family".into()));
    let mut h = H::new();
    let (_, out) = h.frame(&src, vec![]);
    let secs = families(&out, "(banner)");
    let banner = secs.iter().find(|(t, _)| t == "(banner)").expect("секция");
    assert_eq!(banner.1, FontFamily::Monospace, "основная гарнитура темы");
}

/// Число отрезков-линий кадра (разделители меню — `hline`).
fn line_segments(out: &FrameOutput) -> usize {
    out.flat()
        .iter()
        .filter(|s| matches!(s, egui::Shape::LineSegment { .. }))
        .count()
}

#[test]
fn host_menu_separator_is_drawn_only_when_host_draws_something() {
    let src = Src::new(50);
    let open_menu = |extra: u8| -> usize {
        let mut h = H::new();
        h.state.hide_bytes = true;
        let (_, first) = h.frame(&src, vec![]);
        let row = first
            .text_hits()
            .into_iter()
            .find(|t| t.text.contains("nop"))
            .expect("видимая строка");
        let run = |h: &mut H, input: Vec<Event>| {
            h.rig.frame(input, |ui| {
                let (cfg, state) = (&h.cfg, &mut h.state);
                let (theme, keys) = (ListingTheme::default(), KeyMap::default());
                match extra {
                    0 => {
                        listing(ui, H::id(), &src, cfg, &theme, &keys, state);
                    }
                    1 => {
                        listing_with_menu(
                            ui,
                            H::id(),
                            &src,
                            cfg,
                            &theme,
                            &keys,
                            state,
                            &mut |_ui, _info| None,
                        );
                    }
                    _ => {
                        listing_with_menu(
                            ui,
                            H::id(),
                            &src,
                            cfg,
                            &theme,
                            &keys,
                            state,
                            &mut |ui, _info| ui.button("Свой пункт").clicked().then_some(1),
                        );
                    }
                }
            })
        };
        run(
            &mut h,
            ev::right_click(row.pos + Vec2::new(4.0, 4.0), Modifiers::NONE),
        );
        let mut out = FrameOutput::default();
        for _ in 0..4 {
            out = run(&mut h, vec![]);
        }
        line_segments(&out)
    };
    let plain = open_menu(0);
    let empty = open_menu(1);
    let drawn = open_menu(2);
    assert_eq!(empty, plain, "пустая секция хоста не даёт разделителя");
    assert_eq!(drawn, plain + 1, "непустая секция отделена разделителем");
}
