//! Подписи: английский набор не оставляет русского текста ни на экране, ни в
//! именах для экранного диктора, русский остаётся умолчанием.

use egui::{Event, Id, Key, Modifiers, Vec2};
use egui_listing::{
    BulkFailure, BulkKind, BulkLimits, BulkOutcome, BulkStage, BulkStatus, CopyFormat, KeyMap,
    LineBuilder, LineContext, LineMark, LineTag, ListingConfig, ListingLabels, ListingSource,
    ListingState, ListingTheme, MARK_PALETTE, Mark, SymbolId, TagKind, Xref, XrefKind, XrefPopup,
    listing,
};
use egui_test_rig::{FrameOutput, Rig, ev};

struct Source;

impl ListingSource for Source {
    fn line_count(&self) -> usize {
        40
    }
    fn version(&self) -> u64 {
        1
    }
    fn find_by_address(&self, address: u64) -> Option<usize> {
        let i = usize::try_from(address.checked_sub(0x1000)?).ok()?;
        (i < 40).then_some(i)
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(0x1000 + index as u64)
            .mnemonic("call")
            .symbol_ref("target", SymbolId(7), Some(0x1005));
    }
    fn line_tag(&self, _: &LineContext<'_>) -> Option<LineTag> {
        Some(LineTag {
            text: "TAG".into(),
            kind: TagKind::Warning,
        })
    }
    fn line_mark(&self, _: usize) -> Option<LineMark> {
        Some(LineMark {
            color: egui::Color32::RED,
            glyph: None,
        })
    }
}

struct Stand {
    rig: Rig,
    cfg: ListingConfig,
    state: ListingState,
    /// Всё, что показано или названо диктору за время проверки.
    seen: Vec<String>,
}

impl Stand {
    fn new(labels: ListingLabels) -> Self {
        let mut s = Self {
            rig: Rig::new([900.0, 600.0]).dt(0.1).with_accesskit(),
            cfg: ListingConfig {
                editable: true,
                labels,
                ..ListingConfig::default()
            },
            state: ListingState::new(),
            seen: Vec::new(),
        };
        s.settle();
        s
    }

    fn frame(&mut self, input: Vec<Event>) -> FrameOutput {
        let (cfg, state) = (&self.cfg, &mut self.state);
        let out = self.rig.frame(input, |ui| {
            let id = Id::unique("labels");
            let theme = ListingTheme::dark();
            listing(ui, id, &Source, cfg, &theme, &KeyMap::default(), state);
        });
        self.seen.extend(out.texts());
        let nodes = out.accesskit_update().map(|u| u.nodes.as_slice());
        for (_, n) in nodes.unwrap_or_default() {
            let named = [n.label(), n.value(), n.description(), n.tooltip()];
            self.seen
                .extend(named.into_iter().flatten().map(str::to_owned));
        }
        out
    }

    fn settle(&mut self) -> FrameOutput {
        self.frame(vec![]);
        self.frame(vec![]);
        self.frame(vec![])
    }
}

fn xref(addr: u64) -> Xref {
    Xref {
        addr,
        kind: XrefKind::Call,
        label: "caller".into(),
    }
}

/// Контекстное меню токена с открытыми подменю.
fn menu_tour(labels: ListingLabels, select_all: bool) -> Vec<String> {
    let mut s = Stand::new(labels);
    if select_all {
        s.state.selection.replace_range(0..40);
        s.state.bookmarks.toggle(0x1000, "bm");
    }
    let find = |out: &FrameOutput, text: &str| {
        out.text_hits()
            .into_iter()
            .find(|h| h.text.contains(text))
            .unwrap_or_else(|| panic!("нет «{text}», выделено всё: {select_all}"))
    };
    let hit = find(&s.settle(), "target");
    let token = hit.pos + Vec2::new(hit.galley.rect.width() - 6.0, 6.0);
    s.frame(ev::right_click(token, Modifiers::NONE));
    for submenu in [
        s.cfg.labels.copy_as.to_string(),
        s.cfg.labels.menu_columns.to_string(),
    ] {
        let hit = find(&s.settle(), &submenu);
        s.frame(vec![Event::PointerMoved(hit.pos + Vec2::splat(4.0))]);
        for _ in 0..6 {
            s.frame(vec![]);
        }
    }
    s.seen
}

/// Проходит по всем панелям, меню и сообщениям листинга.
fn tour(labels: ListingLabels) -> Vec<String> {
    let mut s = Stand::new(labels);

    // Имена строк со всеми состояниями.
    s.state.bookmarks.toggle(0x1000, "bm");
    let color = MARK_PALETTE[0].1;
    s.state.marks.set(
        0x1001,
        Mark {
            color,
            label: "mk".into(),
        },
    );
    s.state.goto_address(0x1000);
    s.settle();

    // Переход: подсказка и все ошибки разбора.
    for input in ["", "main+zz", "nope", "0-1"] {
        s.state.open_goto();
        s.settle();
        s.state.goto.as_mut().expect("панель").buffer = input.to_owned();
        s.frame(ev::key(Key::Enter, Modifiers::NONE));
        s.settle();
        assert!(s.state.goto.as_ref().is_some_and(|g| g.error.is_some()));
        s.state.close_overlays();
    }

    // Ссылки: загрузка, ошибка, пусто, список, устарели.
    let token = s.state.begin_xrefs_request(0x1000, "t".into(), 1).unwrap();
    s.settle();
    s.state
        .apply_xrefs_reply(&token, 1, Err("source error".into()))
        .unwrap();
    s.settle();
    for (to, from) in [
        (vec![], vec![]),
        (vec![xref(0x1002)], vec![xref(0x1003), xref(0x1004)]),
    ] {
        let popup = XrefPopup {
            addr: 0x1000,
            title: "t".into(),
            to,
            from,
        };
        s.state.set_xrefs_ready(popup, 1);
        s.settle();
    }
    s.state.invalidate_xrefs(2);
    s.settle();
    s.state.close_overlays();

    // Закладки и маркеры: списки и пустые списки.
    for _ in 0..2 {
        s.state.bookmark_popup = true;
        s.state.mark_list_popup = true;
        s.settle();
        s.state.close_overlays();
        s.state.bookmarks.toggle(0x1000, "bm");
        s.state.marks.remove(0x1001);
    }

    // Маркер на одну и на несколько строк; цвета палитры — у диктора.
    for addresses in [vec![0x1000], vec![0x1000, 0x1001, 0x1002]] {
        s.state.open_mark_popup_for(addresses, "", 0);
        s.settle();
        s.state.close_overlays();
    }

    s.state.copy_as_menu = true;
    s.settle();
    s.state.close_overlays();

    // Меню на токене со ссылкой: одна строка, выделено всё.
    for select_all in [false, true] {
        s.seen.extend(menu_tour(s.cfg.labels.clone(), select_all));
    }

    // Массовые действия: ход работы и каждый исход.
    s.cfg.bulk_limits = BulkLimits {
        rows_per_frame: 1,
        ..BulkLimits::default()
    };
    s.rig
        .ctx()
        .memory_mut(|m| m.request_focus(Id::unique("labels")));
    s.settle();
    s.state.selection.replace_range(0..40);
    s.frame(ev::key(Key::C, Modifiers::COMMAND));
    s.settle();
    assert!(s.state.bulk_status.is_some_and(|b| b.outcome.is_none()));
    s.state.cancel_bulk();
    s.settle();
    for failure in [
        BulkFailure::Cancelled,
        BulkFailure::Replaced,
        BulkFailure::SourceChanged,
        BulkFailure::ConfigChanged,
        BulkFailure::RowLimit,
        BulkFailure::OutputLimit,
        BulkFailure::AddressLimit,
        BulkFailure::RangeLimit,
        BulkFailure::SelectionUnavailable,
    ] {
        for outcome in [BulkOutcome::Failed(failure), BulkOutcome::Partial(failure)] {
            s.state.bulk_status = Some(BulkStatus {
                kind: BulkKind::Copy(CopyFormat::Line),
                stage: BulkStage::Copy,
                processed: 1,
                total: 20,
                applied: 3,
                outcome: Some(outcome),
            });
            s.settle();
        }
    }
    s.state.bulk_status = None;
    s.state.bookmarks.toggle(0x1000, "bm");
    s.state.bookmark_popup = true;
    s.settle();
    s.seen
}

fn cyrillic(text: &str) -> bool {
    text.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c))
}

/// Подписи набора, которых обход не увидел.
fn missing(labels: &ListingLabels, seen: &[String]) -> Vec<String> {
    let debug = format!("{labels:?}");
    debug
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|label| {
            // Кусок до подстановки: значение в каждом кадре своё.
            let part = label
                .split(['{', '}'])
                .step_by(2)
                .max_by_key(|p| p.len())
                .unwrap_or_default()
                .trim();
            !seen.iter().any(|t| t.contains(part))
        })
        .map(str::to_owned)
        .collect()
}

/// Обход показывает подписи набора; не попадают в него только эти состояния.
fn assert_seen(labels: &ListingLabels, seen: &[String]) {
    let rare = [
        &labels.bulk_gather,
        &labels.bulk_remove,
        &labels.mark_original_color,
        &labels.menu_show_xrefs,
    ];
    let missing = missing(labels, seen);
    assert!(
        missing.iter().all(|m| rare.iter().any(|r| *r == m)),
        "{missing:?}"
    );
}

#[test]
fn english_labels_leave_no_russian_text() {
    let labels = ListingLabels::english();
    let seen = tour(labels.clone());
    let mut left: Vec<_> = seen.iter().filter(|t| cyrillic(t)).collect();
    left.dedup();
    assert!(left.is_empty(), "{left:?}");
    assert_seen(&labels, &seen);
}

#[test]
fn russian_labels_are_the_default() {
    let labels = ListingConfig::default().labels;
    assert_eq!(labels, ListingLabels::russian());
    assert_seen(&labels, &tour(labels.clone()));
}
