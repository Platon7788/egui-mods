//! Символы стеков в панели (фаза 5b, этап C): настоящая запись этого
//! процесса (стеки зоны, сообщения и ожидания блокировки — фича
//! `callstack` prof-core), символизация PDB тестового exe
//! (`prof-symbols`) — в виде «Стек / Исходник»: имя функции теста, файл
//! и строка; исходник этого файла открывается с подсвеченной строкой;
//! переотображение путей; `SourceJump`; горячие стеки колсайта в фоне;
//! заглушка «файл не найден». Имена приходят событием «символы готовы»:
//! после него кадр заказан, дальше панель затихает (`repaint_delay ==
//! MAX`), без таймеров.
//!
//! Свой процесс: установленный профайлер — один на процесс; запись —
//! один раз на все тесты файла.

// Стеки prof-stack пишет только на x86-64 и AArch64.
#![cfg(all(
    windows,
    target_env = "msvc",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

mod common;

use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::{frame, still_frame};
use egui::{Modifiers, Pos2};
use egui_prof::prof_symbols::SymbolConfig;
use egui_prof::{
    HotStacksQuery, ProfConfig, ProfState, ProfSymbols, ProfTheme, ProfView, StackSubject,
};
use egui_test_rig::{FrameOutput, Rig, TextHit, ev};
use prof_core::sync::Mutex;
use prof_core::{
    CallstackConfig, CallstackId, Capture, Collector, Level, LocationId, Profiler, ZoneRef,
    profile_message, profile_scope,
};

const FIRST_LINE: u32 = line!() + 2;
#[inline(never)]
fn stacked_zone_here(n: u32) {
    let _z = profile_scope!("sym.zone", callstack);
    profile_message!(warn: "sym warn {}", n);
    black_box(n);
}
const LAST_LINE: u32 = line!();

/// Строка рекурсивного вызова: в стеке зоны `sym.rec` она — на нескольких
/// кадрах.
const REC_CALL_LINE: u32 = line!() + 7;
#[inline(never)]
fn recurse_here(n: u32) {
    if n == 0 {
        let _z = profile_scope!("sym.rec", callstack);
        black_box(n);
    } else {
        recurse_here(black_box(n - 1));
    }
    black_box(());
}

#[inline(never)]
fn wait_here(m: &Mutex<u32>) {
    let mut g = m.lock().unwrap();
    *g += 1;
    drop(g);
    black_box(());
}

/// Запись: три зоны `sym.zone` со стеком (и три `Warn`-сообщения со
/// стеком), одно ожидание блокировки со стеком.
fn capture() -> &'static Capture {
    static C: OnceLock<Capture> = OnceLock::new();
    C.get_or_init(|| {
        let p = Profiler::builder()
            .enabled(true)
            .callstacks(CallstackConfig {
                messages: Some(Level::Warn),
                lock_waits: true,
                ..CallstackConfig::DEFAULT
            })
            .build();
        let p = prof_core::install(p).expect("установка");
        let mut col = Collector::new(p.clone());
        col.update();
        for n in 0..3 {
            stacked_zone_here(n);
        }
        // Два события с рекурсией: строка вызова — на трёх кадрах стека.
        for _ in 0..2 {
            recurse_here(3);
        }
        record_lock_wait();
        col.update();
        col.update();
        col.capture().clone()
    })
}

fn record_lock_wait() {
    let m = Arc::new(Mutex::named("sym_lock", 0u32));
    let held = Arc::new(AtomicBool::new(false));
    let waiting = Arc::new(AtomicBool::new(false));
    let holder = {
        let (m, held, waiting) = (Arc::clone(&m), Arc::clone(&held), Arc::clone(&waiting));
        std::thread::spawn(move || {
            let _g = m.lock().unwrap();
            held.store(true, Ordering::Release);
            while !waiting.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            std::thread::sleep(Duration::from_millis(30));
        })
    };
    while !held.load(Ordering::Acquire) {
        std::thread::yield_now();
    }
    waiting.store(true, Ordering::Release);
    wait_here(&m);
    holder.join().unwrap();
}

fn location(c: &Capture, name: &str) -> LocationId {
    let i = c
        .locations()
        .iter()
        .position(|l| l.name == name)
        .unwrap_or_else(|| panic!("колсайт {name}"));
    LocationId::from_raw(u32::try_from(i + 1).unwrap())
}

/// Первая зона колсайта.
fn zone_of(c: &Capture, name: &str) -> ZoneRef {
    let id = location(c, name);
    for lane in c.lanes() {
        for depth in 0..lane.depth_count() {
            if let Some(z) = lane
                .zones_in(depth, c.time_range())
                .iter()
                .find(|z| z.location == id)
            {
                return ZoneRef {
                    thread_id: lane.thread_id(),
                    depth: u16::try_from(depth).unwrap(),
                    start_ns: z.start_ns,
                };
            }
        }
    }
    panic!("зона {name}");
}

fn cfg() -> ProfConfig {
    ProfConfig {
        live: false,
        ..ProfConfig::default()
    }
}

/// Символы с контекстом, считающим заказанные кадры.
fn rig_with_counter() -> (Rig, Arc<AtomicUsize>) {
    let ctx = egui::Context::default();
    let n = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&n);
    ctx.set_request_repaint_callback(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
    });
    (Rig::with_context(ctx, [1600.0, 1000.0]), n)
}

fn symbols() -> Arc<ProfSymbols> {
    Arc::new(ProfSymbols::new(SymbolConfig::new()).expect("поток символов"))
}

/// Кадры, пока символы, фоновые задачи и исходник не досчитаны, а панель
/// не затихла (см. `common::settle`).
fn settle(rig: &Rig, cap: &Capture, st: &mut ProfState) -> FrameOutput {
    let deadline = Instant::now() + Duration::from_secs(60);
    let cfg = cfg();
    let mut out = frame(rig, vec![], cap, &cfg, st).0;
    loop {
        if let Some(s) = st.symbols() {
            s.wait_idle();
        }
        let busy = st.analysis_busy() || !st.analysis_quiescent();
        let pending = st.symbols().is_some_and(|s| s.pending() > 0);
        if !busy && !pending && out.repaint_delay() != Duration::ZERO {
            // Ещё кадр: пробуждение, пришедшее между кадрами, поглощено.
            let again = still_frame(rig, cap, &cfg, st);
            if again.repaint_delay() != Duration::ZERO {
                return again;
            }
        }
        assert!(Instant::now() < deadline, "панель не затихает");
        if busy {
            std::thread::sleep(Duration::from_millis(2));
        }
        out = still_frame(rig, cap, &cfg, st);
    }
}

fn find(out: &FrameOutput, pred: impl Fn(&str) -> bool) -> Option<TextHit> {
    out.text_hits().into_iter().find(|h| pred(&h.text))
}

fn center(h: &TextHit) -> Pos2 {
    h.pos + h.galley.rect.center().to_vec2()
}

fn this_file() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("symbols.rs")
}

fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[test]
fn names_replace_placeholders_on_the_ready_event_without_timers() {
    let cap = capture();
    let (rig, repaints) = rig_with_counter();
    let mut st = ProfState::new();
    let sym = symbols();
    st.set_symbols(Some(Arc::clone(&sym)));
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.zone")));
    assert_eq!(st.view(), ProfView::Source);

    // Первый кадр: символов ещё нет (кадр их не ждёт) — `модуль+смещение`,
    // адреса — в очереди сервиса.
    let (out, _) = frame(&rig, vec![], cap, &cfg(), &mut st);
    assert!(
        find(&out, |t| t.contains(".exe+0x")).is_some(),
        "плейсхолдер модуль+смещение: {:?}",
        out.texts()
    );
    assert!(find(&out, |t| t.ends_with("::stacked_zone_here")).is_none());
    // По событию — имя функции теста; затем простой: ни будильника, ни
    // немедленного кадра.
    let out = settle(&rig, cap, &mut st);
    assert!(sym.generation() > 0, "пачка символизирована");
    assert!(
        find(&out, |t| t.ends_with("::stacked_zone_here")).is_some(),
        "имя функции: {:?}",
        out.texts()
    );
    assert_eq!(out.repaint_delay(), Duration::MAX, "простой после символов");
    let again = frame(&rig, vec![], cap, &cfg(), &mut st).0;
    assert_eq!(again.repaint_delay(), Duration::MAX);

    // Событие будит затихшую панель: иначе кадров нет (опроса нет).
    repaints.store(0, Ordering::SeqCst);
    sym.clear_cache();
    assert!(
        repaints.load(Ordering::SeqCst) > 0,
        "событие символов заказало кадр простаивающей панели"
    );
    // Кэш забыт: кадр снова с плейсхолдерами и заново ставит адреса в
    // очередь; готовая пачка — снова заказ кадра.
    let c0 = repaints.load(Ordering::SeqCst);
    let (out, _) = frame(&rig, vec![], cap, &cfg(), &mut st);
    assert!(find(&out, |t| t.contains(".exe+0x")).is_some());
    sym.wait_idle();
    assert!(
        repaints.load(Ordering::SeqCst) > c0 || out.repaint_delay() == Duration::ZERO,
        "готовая пачка заказала кадр"
    );
    let out = settle(&rig, cap, &mut st);
    assert!(find(&out, |t| t.ends_with("::stacked_zone_here")).is_some());
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

#[test]
fn source_view_opens_this_file_and_highlights_the_line() {
    let cap = capture();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_symbols(Some(symbols()));
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.zone")));
    let out = settle(&rig, cap, &mut st);
    // Кадр 0 — функция с макросом: имя, файл и строка внутри неё.
    let (file, line) = st.source_target().expect("место исходника");
    assert!(file.ends_with("symbols.rs"), "{file}");
    assert!(
        (FIRST_LINE..=LAST_LINE).contains(&line),
        "строка {line} вне {FIRST_LINE}..{LAST_LINE}"
    );
    let loc = format!("symbols.rs:{line}");
    assert!(
        find(&out, |t| t == loc).is_some(),
        "{loc}: {:?}",
        out.texts()
    );
    // Исходник — этот файл с диска.
    let path = st.source_path().expect("исходник прочитан");
    assert!(same_file(path, &this_file()), "{}", path.display());
    // Строка подсвечена (фон темы) и видна; номер и текст строки — в
    // таблице исходника.
    let text = std::fs::read_to_string(this_file()).unwrap();
    let src_line = text.lines().nth(line as usize - 1).unwrap().trim();
    let hit = find(&out, |t| t.trim() == src_line)
        .unwrap_or_else(|| panic!("строка «{src_line}»: {:?}", out.texts()));
    let row_y = center(&hit).y;
    assert!(
        out.rects_with_fill(theme.source_line_bg)
            .iter()
            .any(|r| r.rect.y_range().contains(row_y)),
        "фон подсветки под строкой"
    );
    assert!(
        find(&out, |t| t == line.to_string()).is_some(),
        "номер строки {line}"
    );
    // Счётчик строки — 1 (строка в показанном стеке).
    assert!(
        out.texts()
            .iter()
            .any(|t| t.contains(theme.strings.src_counts_stack.as_ref()))
    );
}

#[test]
fn source_path_map_redirects_to_another_tree() {
    let cap = capture();
    let rig = Rig::new([1600.0, 1000.0]);
    // Каталог цели сборки, а не системный temp (см. panel_events.rs).
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("egui-prof-srcmap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(this_file(), dir.join("symbols.rs")).unwrap();
    let mut st = ProfState::new();
    st.set_symbols(Some(symbols()));
    // Префикс, как записан в PDB (другой регистр и разделители — всё равно
    // совпадает на Windows).
    let from = this_file()
        .parent()
        .unwrap()
        .display()
        .to_string()
        .replace('\\', "/")
        .to_uppercase();
    st.set_source_path_map(vec![(from, dir.display().to_string())]);
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.zone")));
    let _ = settle(&rig, cap, &mut st);
    let path = st.source_path().expect("исходник прочитан");
    assert!(
        same_file(path, &dir.join("symbols.rs")),
        "переотображённый путь: {}",
        path.display()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn double_click_on_a_frame_emits_source_jump() {
    let cap = capture();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_symbols(Some(symbols()));
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.zone")));
    let out = settle(&rig, cap, &mut st);
    let row = find(&out, |t| t.ends_with("::stacked_zone_here")).expect("кадр");
    let _ = frame(&rig, common::hover(center(&row)), cap, &cfg(), &mut st);
    let (_, ev) = frame(
        &rig,
        ev::double_click(center(&row), Modifiers::NONE),
        cap,
        &cfg(),
        &mut st,
    );
    let jump = ev.source_jump.expect("событие SourceJump");
    let (_, line) = st.source_target().unwrap();
    assert_eq!(jump.line, line);
    assert!(
        same_file(std::path::Path::new(&jump.file), &this_file()),
        "{}",
        jump.file
    );

    // Кнопка «Открыть в IDE» — то же место.
    let theme = ProfTheme::dark();
    let out = settle(&rig, cap, &mut st);
    let btn = find(&out, |t| t == theme.strings.open_in_ide.as_ref()).expect("кнопка");
    let _ = frame(&rig, common::hover(center(&btn)), cap, &cfg(), &mut st);
    let (_, ev) = frame(
        &rig,
        ev::click(center(&btn), Modifiers::NONE),
        cap,
        &cfg(),
        &mut st,
    );
    assert_eq!(ev.source_jump.map(|j| j.line), Some(line));
}

#[test]
fn hot_stacks_of_a_callsite_are_computed_in_background_and_navigable() {
    let cap = capture();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_symbols(Some(symbols()));
    let zone = zone_of(cap, "sym.zone");
    st.show_stack(StackSubject::Zone(zone));
    st.show_hot_stacks(HotStacksQuery::Zone(location(cap, "sym.zone")));
    // Расчёт — в фоне.
    let _ = frame(&rig, vec![], cap, &cfg(), &mut st);
    assert!(st.analysis_busy(), "горячие стеки считаются в фоне");
    let out = settle(&rig, cap, &mut st);
    let hot = st.hot_stacks().expect("горячие стеки").clone();
    assert_eq!((hot.total, hot.without_stack, hot.rows.len()), (3, 0, 1));
    assert_eq!(hot.rows[0].count, 3);
    // Таблица: верхний кадр — имя функции, число событий, доля.
    let row = find(&out, |t| t.contains("::stacked_zone_here (symbols.rs:"))
        .unwrap_or_else(|| panic!("строка горячего стека: {:?}", out.texts()));
    assert!(
        find(&out, |t| t == "100.0%").is_some(),
        "доля: {:?}",
        out.texts()
    );
    // Счётчик строки кадра — 3 события (горячие стеки выбора).
    assert!(
        out.texts()
            .iter()
            .any(|t| t.contains(theme.strings.src_counts_hot.as_ref())),
        "счётчики по горячим стекам"
    );
    assert!(
        find(&out, |t| t == "3").is_some(),
        "счётчик 3: {:?}",
        out.texts()
    );
    // Переход: клик по группе — её стек в списке кадров.
    let _ = frame(&rig, common::hover(center(&row)), cap, &cfg(), &mut st);
    let _ = frame(
        &rig,
        ev::click(center(&row), Modifiers::NONE),
        cap,
        &cfg(),
        &mut st,
    );
    let stack = hot.rows[0].stack.raw();
    assert_eq!(st.selected_hot_stack(), Some(stack));
    let _ = settle(&rig, cap, &mut st);
    assert_eq!(st.shown_stack(), Some(stack));
    assert_eq!(cap.zone_callstack(zone).map(CallstackId::raw), Some(stack));
}

#[test]
fn message_and_lock_wait_stacks_are_named() {
    let cap = capture();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_symbols(Some(symbols()));
    // Сообщение со стеком: первый кадр — та же функция.
    let reference = cap
        .lanes()
        .find_map(|l| {
            l.messages()
                .iter()
                .position(|m| m.callstack != CallstackId::NONE)
                .and_then(|i| l.message_ref(i))
        })
        .expect("сообщение со стеком");
    st.show_stack(StackSubject::MessageInstance(reference));
    let out = settle(&rig, cap, &mut st);
    assert!(
        find(&out, |t| t.ends_with("::stacked_zone_here")).is_some(),
        "сообщение: {:?}",
        out.texts()
    );
    // Ожидание блокировки: в стеке — функция, которая ждала.
    let track = cap
        .locks()
        .iter()
        .find(|t| {
            cap.location(t.key().lock)
                .is_some_and(|l| l.name == "sym_lock")
        })
        .expect("блокировка");
    let w = track.waits()[0];
    assert_ne!(w.callstack, CallstackId::NONE, "ожидание со стеком");
    st.show_stack(StackSubject::LockWait {
        key: track.key(),
        thread_id: w.thread_id,
        start_ns: w.start_ns,
    });
    let out = settle(&rig, cap, &mut st);
    assert!(
        find(&out, |t| t.ends_with("::wait_here")).is_some(),
        "ожидание: {:?}",
        out.texts()
    );
}

#[test]
fn missing_source_file_shows_a_placeholder_with_the_path() {
    let cap = capture();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.show_source("Z:/nowhere/missing_source.rs", 7);
    let out = settle(&rig, cap, &mut st);
    assert!(st.source_path().is_none());
    let texts = out.texts().join("\n");
    assert!(
        texts.contains(theme.strings.src_not_found.as_ref()),
        "{texts}"
    );
    assert!(texts.contains("Z:/nowhere/missing_source.rs"), "{texts}");
}

#[test]
fn without_symbols_frames_stay_module_offsets() {
    let cap = capture();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.zone")));
    let out = settle(&rig, cap, &mut st);
    assert!(find(&out, |t| t.contains(".exe+0x")).is_some());
    assert!(find(&out, |t| t.ends_with("::stacked_zone_here")).is_none());
    assert!(find(&out, |t| t == theme.strings.sym_off.as_ref()).is_some());
    assert_eq!(out.repaint_delay(), Duration::MAX);
}

/// Служебные кадры профайлера (здесь — встроенная в функцию теста
/// `prof_core::__private::scope_stack` захвата стека зоны) по умолчанию
/// спрятаны в списке кадров и в копировании стека; «Показать служебные»
/// показывает их мгновенно — без пересимволизации (поколение символов то же,
/// очереди нет).
#[test]
fn internal_frames_are_hidden_by_default_and_shown_instantly() {
    let cap = capture();
    let theme = ProfTheme::dark();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    let sym = symbols();
    st.set_symbols(Some(Arc::clone(&sym)));
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.zone")));
    assert!(!st.show_internal_frames(), "по умолчанию спрятаны");
    let out = settle(&rig, cap, &mut st);
    let internal = |t: &str| t.starts_with("prof_core::") || t.starts_with("prof_alloc::");
    assert!(
        find(&out, internal).is_none(),
        "служебные кадры спрятаны: {:?}",
        out.texts()
    );
    assert!(find(&out, |t| t.ends_with("::stacked_zone_here")).is_some());
    // Копирование — по текущему режиму.
    let copy = find(&out, |t| t == theme.strings.copy_stack.as_ref()).expect("кнопка копирования");
    let (out, _) = frame(
        &rig,
        ev::click(center(&copy), Modifiers::NONE),
        cap,
        &cfg(),
        &mut st,
    );
    let text = out.copied_text().expect("стек скопирован");
    // Функция строки: без отступа и пометки встроенной.
    let functions = |text: &str| -> Vec<String> {
        text.lines()
            .map(|l| {
                let l = l.trim_start();
                l.split_once("] ").map_or(l, |(_, f)| f).to_owned()
            })
            .collect()
    };
    assert!(!functions(&text).iter().any(|f| internal(f)), "{text}");
    assert!(
        text.lines()
            .next()
            .unwrap_or("")
            .contains("stacked_zone_here"),
        "{text}"
    );

    // Переключатель: мгновенно, по тем же символам.
    let generation = sym.generation();
    let toggle = find(&out, |t| t == theme.strings.show_internal.as_ref()).expect("переключатель");
    let _ = frame(
        &rig,
        ev::click(center(&toggle), Modifiers::NONE),
        cap,
        &cfg(),
        &mut st,
    );
    assert!(st.show_internal_frames());
    let out = still_frame(&rig, cap, &cfg(), &mut st);
    assert!(
        find(&out, internal).is_some(),
        "служебные кадры показаны: {:?}",
        out.texts()
    );
    assert_eq!(sym.generation(), generation, "без пересимволизации");
    assert_eq!(sym.pending(), 0);
    let copy = find(&out, |t| t == theme.strings.copy_stack.as_ref()).expect("кнопка копирования");
    let (out, _) = frame(
        &rig,
        ev::click(center(&copy), Modifiers::NONE),
        cap,
        &cfg(),
        &mut st,
    );
    let text = out.copied_text().expect("стек скопирован");
    assert!(functions(&text).iter().any(|f| internal(f)), "{text}");
}

/// Счётчик строки исходника в горячих стеках — события, в чьём стеке она
/// есть, **один раз на стек**: рекурсия (строка на трёх кадрах) не
/// утраивает «Раз».
#[test]
fn recursion_counts_a_line_once_per_event() {
    let cap = capture();
    let rig = Rig::new([1600.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_symbols(Some(symbols()));
    st.show_stack(StackSubject::Zone(zone_of(cap, "sym.rec")));
    st.show_hot_stacks(HotStacksQuery::Zone(location(cap, "sym.rec")));
    let _ = settle(&rig, cap, &mut st);
    let hot = st.hot_stacks().expect("горячие стеки");
    assert_eq!(hot.total, 2, "два события");
    let (file, _) = st.source_target().expect("место исходника");
    assert!(file.ends_with("symbols.rs"), "{file}");
    assert_eq!(
        st.source_line_hits(REC_CALL_LINE),
        Some(2),
        "строка рекурсивного вызова — по разу на событие"
    );
}
