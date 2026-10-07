//! Воспроизведение аудита 2026-10-06. Отдельный бинарь, не исправляет крейт.
//! Диагностика исходного и исправленного состояния; измеряет headless CPU,
//! не GPU/нативный host. Сохраненный baseline binary не перезаписывается.

use egui::{Id, Key, Modifiers};
use egui_listing::*;
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use std::cell::Cell;
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

struct Source {
    n: usize,
    version: u64,
    text: String,
    comment: bool,
    sticky: bool,
    progress: bool,
    readonly: bool,
    shift: usize,
    symbol: u64,
    builds: Cell<usize>,
}

struct NonMonotonic;

impl ListingSource for NonMonotonic {
    fn line_count(&self) -> usize {
        3
    }
    fn version(&self) -> u64 {
        1
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        [0x1000, 0x9000, 0x1002].iter().position(|&x| x == a)
    }
    fn build_line(&self, i: usize, b: &mut LineBuilder<'_>) {
        b.address([0x1000, 0x9000, 0x1002][i]).mnemonic("nop");
    }
    fn line_arrows(&self, visible: &VisibleLines, _: &mut Vec<JumpArrow>) {
        println!(
            "address_window_covers_middle={}",
            visible
                .addresses
                .as_ref()
                .is_some_and(|r| r.contains(&0x9000))
        );
    }
}

impl Source {
    fn new(n: usize) -> Self {
        Self {
            n,
            version: 1,
            text: "target".into(),
            comment: false,
            sticky: false,
            progress: false,
            readonly: false,
            shift: 0,
            symbol: 7,
            builds: Cell::new(0),
        }
    }
}

impl ListingSource for Source {
    fn line_count(&self) -> usize {
        self.n
    }
    fn version(&self) -> u64 {
        self.version
    }
    fn find_by_address(&self, a: u64) -> Option<usize> {
        let i = a.checked_sub(0x1000)? as usize;
        let i = i + self.shift;
        (i < self.n).then_some(i)
    }
    fn build_line(&self, i: usize, b: &mut LineBuilder<'_>) {
        self.builds.set(self.builds.get() + 1);
        b.address(0x1000 + i.saturating_sub(self.shift) as u64);
        if self.comment {
            b.kind(LineKind::Comment).comment(&self.text);
        } else if self.readonly {
            b.mnemonic("call").token(
                Token::new(&self.text, TokenClass::Symbol)
                    .with_symbol(SymbolId(7))
                    .with_editable(EditableRole::None),
            );
        } else {
            b.mnemonic("call")
                .symbol_ref(&self.text, SymbolId(self.symbol), Some(0x1000));
        }
    }
    fn function_header_line(&self, _: usize) -> Option<usize> {
        self.sticky.then_some(0)
    }
    fn analysis_progress(&self) -> Option<(u64, u64)> {
        self.progress.then_some((1, 10))
    }
    fn resolve_symbol(&self, name: &str) -> Option<u64> {
        (name == "Foo::operator+(int)").then_some(0x1000)
    }
    fn hint(&self, _: &LineContext<'_>, h: &mut Hint) -> bool {
        h.push(HintKind::Text, "hint");
        true
    }
}

fn frame(
    rig: &Rig,
    src: &Source,
    cfg: &ListingConfig,
    st: &mut ListingState,
    input: Vec<egui::Event>,
) -> (ListingEvents, FrameOutput) {
    let mut events = ListingEvents::default();
    let out = rig.frame(input, |ui| {
        events = listing(
            ui,
            Id::new("audit"),
            src,
            cfg,
            &ListingTheme::dark(),
            &KeyMap::default(),
            st,
        );
    });
    (events, out)
}

fn warm(rig: &Rig, src: &Source, cfg: &ListingConfig, st: &mut ListingState) {
    for _ in 0..5 {
        frame(rig, src, cfg, st, vec![]);
    }
}

fn main() {
    // Паники ожидаемы: не засоряем измерения стандартным panic hook.
    let panic_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mark_overflow = catch_unwind(|| Marks::new().next_after(u64::MAX)).is_err();
    let width_overflow = catch_unwind(|| compose::bytes_width_chars(usize::MAX)).is_err();
    println!("marks_max_panics={mark_overflow}; bytes_max_panics={width_overflow}");
    std::panic::set_hook(panic_hook);
    let mut addr = String::new();
    format_address(
        "",
        u64::MAX,
        AddrFormat::SegOffset { hex_digits: 8 },
        &mut addr,
    );
    println!(
        "seg_width_expected={} actual={}",
        compose::address_width_chars(0, AddrFormat::SegOffset { hex_digits: 8 }, u64::MAX),
        addr.len()
    );

    let rig = Rig::new([900.0, 300.0]);
    let mut st = ListingState::new();
    rig.frame(vec![], |ui| {
        listing(
            ui,
            Id::new("address-window"),
            &NonMonotonic,
            &ListingConfig::default(),
            &ListingTheme::dark(),
            &KeyMap::default(),
            &mut st,
        );
    });

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let src = Source::new(100);
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    warm(&rig, &src, &cfg, &mut st);
    let mut replacement = Source::new(100);
    replacement.text = "replaced_source".into();
    frame(&rig, &replacement, &cfg, &mut st, vec![]);
    println!(
        "same_version_replacement_without_reset_stale={}",
        st.visible_line(0).unwrap().0.operands[0].text == "target"
    );

    let _ = st.reset_document();
    frame(&rig, &replacement, &cfg, &mut st, vec![]);
    assert_eq!(
        st.visible_line(0).unwrap().0.operands[0].text,
        "replaced_source"
    );
    println!("same_version_replacement_after_reset_fresh=true");

    st.scroll_x = f32::NAN;
    frame(&rig, &src, &cfg, &mut st, vec![]);
    println!("scroll_x_nan_survives={}", st.scroll_x.is_nan());

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let mut src = Source::new(1);
    src.comment = true;
    src.text = "word ".repeat(1000);
    let cfg = ListingConfig {
        wrap_comments: true,
        ..Default::default()
    };
    let mut st = ListingState::new();
    warm(&rig, &src, &cfg, &mut st);
    st.scroll_row = 10000.0;
    let (_, out) = frame(&rig, &src, &cfg, &mut st, vec![]);
    let (p, gl) = out
        .galleys()
        .into_iter()
        .find(|(_, g)| g.text().starts_with("; "))
        .unwrap();
    println!(
        "oversize_comment_visual_rows={} scroll={} text_bottom={:.1} viewport_h=300",
        st.visual_rows_of(0),
        st.scroll_row,
        p.y + gl.rect.height()
    );

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let src = Source::new(100);
    let cfg = ListingConfig {
        selection: Selection::None,
        ..Default::default()
    };
    let mut st = ListingState::new();
    st.goto_address(0x1003);
    frame(&rig, &src, &cfg, &mut st, vec![]);
    println!("selection_none_goto_selected={}", st.selection.len());

    let rig = Rig::new([900.0, 300.0]);
    let src = Source::new(100);
    let cfg = ListingConfig {
        history_cap: 2,
        ..Default::default()
    };
    let mut st = ListingState::new();
    warm(&rig, &src, &cfg, &mut st);
    println!("configured_history_cap=2 actual={}", st.history.capacity());

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let mut src = Source::new(100);
    src.readonly = true;
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    st.scroll_to_line(0);
    warm(&rig, &src, &cfg, &mut st);
    rig.ctx().memory_mut(|m| m.request_focus(Id::new("audit")));
    frame(&rig, &src, &cfg, &mut st, ev::key(Key::N, Modifiers::NONE));
    println!("readonly_token_rename_opened={}", st.editing.is_some());

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let mut src = Source::new(100);
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    st.scroll_to_line(0);
    warm(&rig, &src, &cfg, &mut st);
    rig.ctx().memory_mut(|m| m.request_focus(Id::new("audit")));
    frame(&rig, &src, &cfg, &mut st, ev::key(Key::N, Modifiers::NONE));
    assert!(st.editing.is_some());
    src.version += 1;
    src.symbol = 9;
    src.text = "different_symbol".into();
    frame(&rig, &src, &cfg, &mut st, vec![]);
    println!(
        "editor_after_symbol_replacement old_symbol={:?} current_symbol={:?}",
        st.editing.as_ref().and_then(|edit| edit.symbol),
        st.visible_line(0).unwrap().0.operands[0].symbol
    );

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let src = Source::new(100);
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    st.scroll_to_line(0);
    let mut text = String::new();
    let mut field_rect = egui::Rect::NOTHING;
    let field_id = Id::new("outside-text-field");
    let mut field_frame = |input| {
        rig.frame(input, |ui| {
            field_rect = ui
                .add(egui::TextEdit::singleline(&mut text).id(field_id))
                .rect;
            listing(
                ui,
                Id::new("audit"),
                &src,
                &cfg,
                &ListingTheme::dark(),
                &KeyMap::default(),
                &mut st,
            );
        });
        field_rect
    };
    for _ in 0..5 {
        field_frame(vec![]);
    }
    rig.ctx().memory_mut(|m| m.request_focus(Id::new("audit")));
    field_frame(ev::key(Key::N, Modifiers::NONE));
    let rect = field_frame(vec![]);
    field_frame(ev::click(rect.center(), Modifiers::NONE));
    println!(
        "outside_text_field_focus_retained={}",
        rig.ctx().memory(|m| m.has_focus(field_id))
    );

    let rig = Rig::new([900.0, 300.0]);
    let mut src = Source::new(400_000);
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    st.selection.replace_range(0..300_000);
    warm(&rig, &src, &cfg, &mut st);
    src.version += 1;
    src.shift = 1;
    frame(&rig, &src, &cfg, &mut st, vec![]);
    println!("selection_300k_after_shift={}", st.selection.len());

    let rig = Rig::new([900.0, 300.0]);
    let src = Source::new(100);
    let cfg = ListingConfig {
        tooltip_delay: f32::MAX,
        ..Default::default()
    };
    let mut st = ListingState::new();
    warm(&rig, &src, &cfg, &mut st);
    let (_, out) = frame(&rig, &src, &cfg, &mut st, vec![]);
    let (p, _) = out
        .galleys()
        .into_iter()
        .find(|(_, g)| g.text().starts_with("call"))
        .unwrap();
    let pos = p + egui::vec2(2.0, 6.0);
    let panic = catch_unwind(AssertUnwindSafe(|| {
        frame(
            &rig,
            &src,
            &cfg,
            &mut st,
            vec![egui::Event::PointerMoved(pos)],
        );
    }))
    .is_err();
    println!("finite_large_tooltip_delay_panics={panic}");

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let src = Source::new(100);
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    warm(&rig, &src, &cfg, &mut st);
    st.open_goto();
    st.goto.as_mut().unwrap().buffer = "Foo::operator+(int)".into();
    frame(&rig, &src, &cfg, &mut st, vec![]);
    frame(
        &rig,
        &src,
        &cfg,
        &mut st,
        ev::key(Key::Enter, Modifiers::NONE),
    );
    println!(
        "exact_symbol_goto_error={:?}",
        st.goto.as_ref().and_then(|p| p.error.as_ref())
    );

    let mut line = Line::default();
    {
        let mut b = LineBuilder::new(&mut line);
        knowledge::Knowledge::default().operands(&mut b, "xmm xmm999 st k9 имя", |_| {
            knowledge::Resolved::Symbol {
                id: SymbolId(12),
                addr: None,
            }
        });
    }
    println!(
        "knowledge_tokens={:?}",
        line.operands
            .iter()
            .map(|t| (t.text.as_str(), t.class))
            .collect::<Vec<_>>()
    );

    // Стоимость sticky и прогресса на кадрах без ввода.
    for sticky in [false, true] {
        let rig = Rig::new([900.0, 500.0]);
        let mut src = Source::new(1_000_000);
        src.sticky = sticky;
        let cfg = ListingConfig::default();
        let mut st = ListingState::new();
        st.scroll_row = 100.0;
        warm(&rig, &src, &cfg, &mut st);
        src.builds.set(0);
        for _ in 0..20 {
            frame(&rig, &src, &cfg, &mut st, vec![]);
        }
        println!(
            "idle_20_frames sticky={sticky} build_line={}",
            src.builds.get()
        );
        src.progress = true;
        let (_, out) = frame(&rig, &src, &cfg, &mut st, vec![]);
        println!("unchanged_progress_repaint_delay={:?}", out.repaint_delay());
    }

    // Жадное размещение: непересекающиеся интервалы вынуждают полный поиск.
    for n in [1000, 2000, 4000, 8000] {
        let arrows: Vec<_> = (0..n)
            .map(|i| JumpArrow {
                from_line: 3 * i,
                to_line: 3 * i + 1,
                kind: ArrowKind::Direct,
            })
            .collect();
        let mut scratch = xref::LaneScratch::default();
        let mut out = Vec::new();
        xref::assign_lanes_into(&arrows, 4, &mut scratch, &mut out);
        let mut samples = Vec::new();
        for _ in 0..9 {
            let start = Instant::now();
            xref::assign_lanes_into(std::hint::black_box(&arrows), 4, &mut scratch, &mut out);
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        println!("lane_disjoint n={n} median_us={}", samples[4]);
    }

    // Измерение пути целого headless-кадра (без GPU и ОС-хоста).
    let mut cases = Vec::new();
    for scenario in ["static", "version", "sticky", "knowledge", "marks_1000"] {
        let rig = Rig::new([900.0, 500.0]);
        let mut src = Source::new(1_000_000);
        src.sticky = scenario == "sticky";
        let cfg = ListingConfig {
            knowledge: (scenario == "knowledge").then(knowledge::Knowledge::default),
            ..Default::default()
        };
        let mut st = ListingState::new();
        st.scroll_row = 100.0;
        if scenario == "marks_1000" {
            for i in 0..1000 {
                st.marks.set(
                    0x1000 + i,
                    Mark {
                        color: egui::Color32::RED,
                        label: "mark".into(),
                    },
                );
            }
            st.mark_list_popup = true;
        }
        warm(&rig, &src, &cfg, &mut st);
        cases.push((scenario, rig, src, cfg, st, Vec::new()));
    }
    // Чередование с меняющимся порядком уменьшает влияние дрейфа нагрузки.
    for round in 0..51 {
        for offset in 0..cases.len() {
            let index = (round + offset) % cases.len();
            let (scenario, rig, src, cfg, st, samples) = &mut cases[index];
            if *scenario == "version" {
                src.version += 1;
            }
            let start = Instant::now();
            frame(rig, src, cfg, st, vec![]);
            samples.push(start.elapsed().as_micros());
        }
    }
    for (scenario, _, _, _, _, mut samples) in cases {
        samples.sort_unstable();
        println!(
            "frame {scenario} median_us={} p95_us={}",
            samples[25], samples[48]
        );
    }

    let rig = Rig::new([900.0, 300.0]).sync_modifiers(ModifierSync::FromKeys);
    let src = Source::new(100_000);
    let cfg = ListingConfig::default();
    let mut st = ListingState::new();
    st.scroll_to_line(0);
    warm(&rig, &src, &cfg, &mut st);
    st.selection.replace_range(0..50_000);
    frame(&rig, &src, &cfg, &mut st, vec![]);
    rig.ctx().memory_mut(|m| m.request_focus(Id::new("audit")));
    let start = Instant::now();
    let (_, out) = frame(
        &rig,
        &src,
        &cfg,
        &mut st,
        ev::key(Key::C, Modifiers::COMMAND),
    );
    let dispatch = start.elapsed().as_micros();
    let mut maximum = dispatch;
    let mut frames = 1;
    let mut payload = clipboard(out);
    while payload.is_none() && frames < 10_000 {
        assert!(
            st.bulk_status.is_none_or(|status| status.outcome.is_none()),
            "copy failed before clipboard publication: {:?}",
            st.bulk_status
        );
        let portion = Instant::now();
        let (_, out) = frame(&rig, &src, &cfg, &mut st, vec![]);
        maximum = maximum.max(portion.elapsed().as_micros());
        frames += 1;
        payload = clipboard(out);
    }
    let total = start.elapsed().as_micros();
    let payload = payload.unwrap_or_else(|| {
        panic!(
            "copy drain timed out after {frames} frames: {:?}",
            st.bulk_status
        )
    });
    let bytes = payload.len();
    assert_eq!(
        bytes, 2_399_999,
        "copy must finish with the full baseline payload"
    );
    let mut expected = String::with_capacity(bytes);
    for index in 0..50_000 {
        if index != 0 {
            expected.push('\n');
        }
        let _ = write!(
            expected,
            "0x{:X}{}call    target",
            0x1000 + index,
            " ".repeat(27)
        );
    }
    assert!(
        payload == expected,
        "full-copy mismatch: first byte {:?}, actual len {}, expected len {}",
        payload
            .bytes()
            .zip(expected.bytes())
            .position(|(a, b)| a != b),
        bytes,
        expected.len()
    );
    assert!(
        clipboard(frame(&rig, &src, &cfg, &mut st, vec![]).1).is_none(),
        "clipboard publication must be one-shot"
    );
    println!(
        "copy_50k_dispatch_us={dispatch} max_frame_us={maximum} total_us={total} frames={frames} output_bytes={bytes}"
    );
}

fn clipboard(output: FrameOutput) -> Option<String> {
    let mut copies =
        output
            .platform_output
            .commands
            .into_iter()
            .filter_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text),
                _ => None,
            });
    let payload = copies.next();
    assert!(
        copies.next().is_none(),
        "only one clipboard payload per frame"
    );
    payload
}
