//! Воспроизводимый пилот полного headless UI пути. Замеры не являются тестом
//! аппаратно-независимого SLA и запускаются отдельно от обязательного gate.

use code_editor::{CodeEditor, LineAlign, ViewMode};
use egui::{Event, FontId, Id, ScrollArea, TextEdit};
use egui_test_rig::Rig;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

struct Sample {
    cold: f64,
    idle: Vec<f64>,
    focused: Vec<f64>,
    edit: Vec<f64>,
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn measure(mut render: impl FnMut(&Rig, Vec<Event>) -> Id) -> Sample {
    let rig = Rig::new([700.0, 450.0]).warmed_up();
    let start = Instant::now();
    let id = render(&rig, vec![]);
    let cold = ms(start);
    for _ in 0..3 {
        render(&rig, vec![]);
    }
    let mut sample = Sample {
        cold,
        idle: Vec::new(),
        focused: Vec::new(),
        edit: Vec::new(),
    };
    for _ in 0..12 {
        let start = Instant::now();
        render(&rig, vec![]);
        sample.idle.push(ms(start));
    }
    rig.ctx().memory_mut(|m| m.request_focus(id));
    for _ in 0..12 {
        let start = Instant::now();
        render(&rig, vec![]);
        sample.focused.push(ms(start));
    }
    for _ in 0..5 {
        let start = Instant::now();
        render(&rig, vec![Event::Text("x".into())]);
        sample.edit.push(ms(start));
    }
    sample
}

#[test]
#[ignore = "замер зависит от хоста и запускается отдельно с --ignored --nocapture"]
fn paired_textedit_and_editor() {
    println!(
        "lines,round,implementation,cold_ms,idle_median_ms,focused_median_ms,edit_median_ms,idle_max_ms"
    );
    for lines in [200, 2000, 10_000] {
        let source = (0..lines)
            .map(|i| format!("let value_{i} = {i}; // Привет\n"))
            .collect::<String>();
        // AB/BA порядок снижает влияние прогрева/нагрузки на один вариант.
        for (round, order) in [(0, [false, true]), (1, [true, false])] {
            for custom in order {
                let mut sample = if custom {
                    let mut editor = CodeEditor::new(source.clone());
                    let result = measure(|rig, events| {
                        let mut id = None;
                        rig.frame(events, |ui| {
                            let output = editor.show(ui, "editor");
                            id = Some(output.response.id);
                            black_box(output);
                        });
                        id.unwrap()
                    });
                    assert_eq!(
                        editor.highlight_builds(),
                        6,
                        "перестройка только при пяти реальных правках"
                    );
                    result
                } else {
                    let mut text = source.clone();
                    measure(|rig, events| {
                        let mut id = None;
                        rig.frame(events, |ui| {
                            ScrollArea::both()
                                .auto_shrink([false, false])
                                .max_height(430.0)
                                .show(ui, |ui| {
                                    let output = TextEdit::multiline(&mut text)
                                        .code_editor()
                                        .font(FontId::monospace(14.0))
                                        .id(Id::unique("baseline"))
                                        .desired_width(f32::INFINITY)
                                        .cursor_at_end(false)
                                        .show(ui);
                                    id = Some(output.response.id);
                                    black_box(output);
                                });
                        });
                        id.unwrap()
                    })
                };
                let max = sample.idle.iter().copied().fold(0.0, f64::max);
                println!(
                    "{lines},{round},{},{:.3},{:.3},{:.3},{:.3},{max:.3}",
                    if custom { "editor" } else { "textedit" },
                    sample.cold,
                    median(&mut sample.idle),
                    median(&mut sample.focused),
                    median(&mut sample.edit)
                );
            }
        }
    }
}

fn median_of(mut values: Vec<f64>) -> f64 {
    median(&mut values)
}

/// Документ около 1 MB: задержка нажатия клавиши, программной правки и
/// обращений хоста за кадр. Запуск: `cargo test -p code-editor --release
/// --test performance -- --ignored --nocapture megabyte`.
#[test]
#[ignore = "замер зависит от хоста; запускать в release с --ignored --nocapture"]
fn megabyte_document_latency() {
    let source = (0..24_000)
        .map(|i| format!("let value_{i:05} = {i:05}; // Привет\n"))
        .collect::<String>();
    println!("document: {} bytes, 24000 lines", source.len());
    let mut editor = CodeEditor::new(source);
    let rig = Rig::new([700.0, 450.0]).warmed_up();
    let mut id = Id::NULL;
    let start = Instant::now();
    rig.frame(vec![], |ui| {
        id = editor.show(ui, "editor").response.id;
    });
    println!("cold first frame: {:.1} ms", ms(start));
    editor.goto(12_000, 5);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
    }
    let mut idle = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        idle.push(ms(start));
    }
    println!("idle frame median: {:.2} ms", median_of(idle));
    let builds = editor.highlight_builds();
    let mut keys = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        rig.frame(vec![Event::Text("x".into())], |ui| {
            editor.show(ui, "editor");
        });
        keys.push(ms(start));
    }
    println!(
        "keystroke frame median: {:.2} ms (max {:.2}), highlight builds: {}",
        median_of(keys.clone()),
        keys.iter().copied().fold(0.0, f64::max),
        editor.highlight_builds() - builds
    );
    let mut programmatic = Vec::new();
    for i in 0..30 {
        let start = Instant::now();
        let at = editor.text().len() / 2;
        editor
            .edit(at..at, if i % 2 == 0 { "y" } else { "z" })
            .unwrap();
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        programmatic.push(ms(start));
    }
    println!(
        "programmatic edit+frame median: {:.2} ms",
        median_of(programmatic)
    );
    editor.goto(23_000, 0);
    let start = Instant::now();
    for _ in 0..200 {
        black_box(editor.selected_text());
        black_box(editor.cursor());
    }
    println!(
        "selected_text+cursor (cursor near the end): {:.3} ms/call",
        ms(start) / 200.0
    );
}

// ------------------------------------------------- Virtual: замер go/no-go

/// Счётный аллокатор: текущий объём живых выделений и пик. Нужен замеру
/// удерживаемой памяти пути `Virtual` и базовой линии TextEdit.
struct CountingAlloc;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

impl CountingAlloc {
    fn grow(size: usize) {
        let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
        PEAK.fetch_max(live, Ordering::Relaxed);
    }
}

// SAFETY: каждый метод делегирует `System` с теми же аргументами и
// возвращает его результат без изменений, поэтому все контракты
// `GlobalAlloc` (выравнивание, размер, владение указателем) выполняет
// `System`. Счётчики — атомарные целые без собственных выделений; учёт
// ведётся только после успешного выделения, а освобождение вычитает тот же
// `layout.size()`, что был прибавлен при выделении. Без `unsafe` счёт живых
// байтов всего процесса (раскладки egui, кеши шрифтов) получить нельзя.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: контракт вызывающего передаётся `System` как есть.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            Self::grow(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: контракт вызывающего передаётся `System` как есть.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            Self::grow(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` выделен этим же аллокатором (то есть `System`) с `layout`.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: `ptr` выделен `System` с `layout`; `new_size` проверил вызывающий.
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            Self::grow(new_size);
        }
        new
    }
}

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

fn live() -> usize {
    LIVE.load(Ordering::Relaxed)
}

fn mib(bytes: usize) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// Реалистичный псевдокод C декомпилятора: функции из коротких строк
/// (среднее ~30 байт), комментарии, строки, `goto`, директивы.
fn pseudo_c(target: usize) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(target + 4096);
    s.push_str("#include <stdint.h>\n#define LOBYTE(x) (*((uint8_t *)&(x)))\n\n");
    let mut f = 0x1400_0100_u64;
    while s.len() < target {
        let _ = write!(
            s,
            "// Function: sub_{f:X}\n__int64 __fastcall sub_{f:X}(__int64 a1, unsigned int a2)\n{{\n\
             \x20 __int64 v3; // rax\n  int v4; // [rsp+20h] [rbp-18h]\n  char *v5;\n\n"
        );
        for k in 0..12u32 {
            let _ = write!(
                s,
                "  v4 = *(_DWORD *)(a1 + 0x{:X}) + a2;\n  if ( v4 > {} )\n  {{\n\
                 \x20   v5 = \"err: %d\\n\";\n    sub_{:X}(a1, v5, v4); /* call */\n\
                 \x20   goto LABEL_{k};\n  }}\nLABEL_{k}:\n  v3 = (unsigned __int8)byte_{:X}[v4];\n",
                0x10 + k * 8,
                k * 3 + 1,
                f + u64::from(k) * 0x40,
                f ^ 0x5A5A
            );
        }
        s.push_str("  return v3;\n}\n\n");
        f += 0x1F0;
    }
    s
}

/// Медиана или NaN для пустого набора (нечего листать).
fn median_or_nan(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        f64::NAN
    } else {
        median(values)
    }
}

/// Патологический документ: одна строка без `\n` длиной `len`.
fn single_line(len: usize) -> String {
    let unit = "v1 = v2 + 0x10; ";
    unit.repeat(len / unit.len() + 1)[..len].to_owned()
}

/// Итоги одного прогона одного пути на одном документе.
struct Run {
    cold: f64,
    scroll_median: f64,
    scroll_max: f64,
    /// Кадр команды прокрутки (до показа новой страницы), медиана.
    scroll_request_median: f64,
    idle_median: f64,
    idle_max: f64,
    jump: f64,
    jump_frame: f64,
    retained: usize,
    peak: usize,
    extras: Extras,
}

/// Выделение, копирование и поиск (этап 4). Замеряются отдельными
/// раундами: выделение всего документа у TextEdit удерживает больше
/// гигабайта, и освобождение такой кучи искажало бы холодный кадр
/// следующего прогона (на этом хосте — до 100–125 мс у `Virtual` 4 МиБ).
struct Extras {
    /// Кадр Ctrl+A + `Event::Copy` всего документа.
    select_copy: f64,
    /// Простой в фокусе с выделенным документом, медиана / максимум.
    selected_idle_median: f64,
    selected_idle_max: f64,
    /// Удерживаемая память сверх текста после выделения и копирования.
    retained_selected: usize,
    /// Поиск без совпадений по всему документу: Unicode без учёта регистра
    /// (самое медленное сравнение) — кадров, максимум кадра, сумма.
    search_frames: usize,
    search_frame_max: f64,
    search_total: f64,
}

impl Extras {
    const NONE: Self = Self {
        select_copy: f64::NAN,
        selected_idle_median: f64::NAN,
        selected_idle_max: f64::NAN,
        retained_selected: 0,
        search_frames: 0,
        search_frame_max: f64::NAN,
        search_total: f64::NAN,
    };
}

fn run_path(text: &str, view: ViewMode, extras: bool) -> Run {
    let rig = Rig::new([900.0, 700.0]).warmed_up();
    // Прыжок и прокрутка — без анимации: замеряется работа кадра, а не
    // длительность анимации egui.
    rig.ctx()
        .all_styles_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
    let mut editor = CodeEditor::new("");
    editor.config.language = code_editor::Language::C;
    editor.config.read_only = true;
    editor.config.view = view;
    editor.config.height = 640.0;
    let show = |rig: &Rig, editor: &mut CodeEditor| {
        let start = Instant::now();
        rig.frame(vec![], |ui| {
            black_box(editor.show(ui, "editor"));
        });
        ms(start)
    };
    // Документ создаётся вне замера; set_text перемещает его без копии,
    // так что «сверх текста» — всё, что выросло после этой точки.
    let document = text.to_owned();
    let base = live();
    PEAK.store(base, Ordering::Relaxed);
    let start = Instant::now();
    editor.set_text(document);
    rig.frame(vec![], |ui| {
        black_box(editor.show(ui, "editor"));
    });
    let cold = ms(start);
    for _ in 0..5 {
        show(&rig, &mut editor);
    }
    let retained = live().saturating_sub(base);
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(base);

    let mut idle = Vec::new();
    for _ in 0..20 {
        idle.push(show(&rig, &mut editor));
    }
    let page = editor.visible_line_range().len().saturating_sub(1).max(1);
    // Команда прокрутки доходит до экрана через кадр (смещение egui
    // применяется в начале следующего): кадр, показавший новую страницу, —
    // кадр прокрутки, предыдущие — кадры команды.
    let until = |editor: &mut CodeEditor, arrived: &dyn Fn(&CodeEditor) -> bool| {
        let mut frames = Vec::new();
        while frames.len() < 10 {
            frames.push(show(&rig, editor));
            if arrived(editor) {
                return frames;
            }
        }
        panic!("прокрутка не дошла за 10 кадров");
    };
    let mut scroll = Vec::new();
    let mut request = Vec::new();
    // Однострочному документу листать нечего: шаги прокрутки пропускаются.
    let steps = if editor.line_count() > 1 { 30 } else { 0 };
    for step in 1..=steps {
        let target = (step * page).min(editor.line_count() - 1);
        editor.scroll_to_line(target, LineAlign::Top);
        let mut frames = until(&mut editor, &|e| e.visible_line_range().start == target);
        scroll.push(frames.pop().unwrap());
        request.extend(frames);
    }
    editor.scroll_to_line(usize::MAX, LineAlign::Top);
    let frames = until(&mut editor, &|e| {
        e.visible_line_range().end == e.line_count()
    });
    let jump_frame = frames.iter().copied().fold(0.0, f64::max);
    let jump: f64 = frames.iter().sum();
    let scroll_max = scroll.iter().copied().fold(f64::NAN, f64::max);
    let idle_max = idle.iter().copied().fold(0.0, f64::max);
    Run {
        cold,
        scroll_median: median_or_nan(&mut scroll),
        scroll_max,
        scroll_request_median: median_or_nan(&mut request),
        idle_median: median(&mut idle),
        idle_max,
        jump,
        jump_frame,
        retained,
        peak,
        extras: if extras {
            measure_extras(&rig, &mut editor, text, base)
        } else {
            Extras::NONE
        },
    }
}

/// Выделение всего документа с копированием, простой с выделением и поиск
/// без совпадений на уже показанном документе.
fn measure_extras(rig: &Rig, editor: &mut CodeEditor, text: &str, base: usize) -> Extras {
    let show = |rig: &Rig, editor: &mut CodeEditor| {
        let start = Instant::now();
        rig.frame(vec![], |ui| {
            black_box(editor.show(ui, "editor"));
        });
        ms(start)
    };
    // Выделение всего документа и копирование: фокус, Ctrl+A и Copy одним
    // кадром (у обоих путей — те же события).
    let mut id = None;
    rig.frame(vec![], |ui| {
        id = Some(editor.show(ui, "editor").response.id);
    });
    rig.ctx().memory_mut(|m| m.request_focus(id.unwrap()));
    show(rig, editor);
    let command = egui::Modifiers {
        ctrl: true,
        command: true,
        ..egui::Modifiers::NONE
    };
    let events = vec![
        Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: command,
        },
        Event::Copy,
    ];
    let start = Instant::now();
    let out = rig.frame(events, |ui| {
        black_box(editor.show(ui, "editor"));
    });
    let select_copy = ms(start);
    assert_eq!(out.copied_text().map(|t| t.len()), Some(text.len()));
    drop(out);
    let mut selected_idle = Vec::new();
    for _ in 0..20 {
        selected_idle.push(show(rig, editor));
    }
    assert_eq!(editor.selected_text().len(), text.len());
    let retained_selected = live().saturating_sub(base);
    let selected_idle_max = selected_idle.iter().copied().fold(0.0, f64::max);

    // Поиск без совпадений: проход по всему документу.
    editor.search.open = true;
    editor.search.query = "жжё".into();
    let mut search = Vec::new();
    loop {
        search.push(show(rig, editor));
        if !editor.search.in_progress() {
            break;
        }
        assert!(search.len() < 1000, "поиск кончается");
    }
    assert!(editor.search.matches().is_empty());
    let search_frame_max = search.iter().copied().fold(0.0, f64::max);
    Extras {
        select_copy,
        selected_idle_median: median(&mut selected_idle),
        selected_idle_max,
        retained_selected,
        search_frames: search.len(),
        search_frame_max,
        search_total: search.iter().sum(),
    }
}

/// Замер go/no-go этапа 3 (design §10): холодный кадр `set_text`+`show`,
/// кадр прокрутки на страницу (30 шагов), простой, прыжок в конец и
/// удерживаемая память для `Virtual` и базовой линии TextEdit read-only на
/// одних документах, пути чередуются (AB/BA). Этап 4 добавил кадр
/// выделения всего документа с копированием, простой в фокусе с
/// выделением, память после них и поиск без совпадений по всему документу. Запуск:
/// `CARGO_INCREMENTAL=0 cargo test -p code-editor --release --test
/// performance virtual_readonly_megabytes -- --ignored --nocapture`.
#[test]
#[ignore = "замер зависит от хоста; запускать в release с --ignored --nocapture"]
fn virtual_readonly_megabytes() {
    let documents = [
        ("pseudo-c 1 MiB", pseudo_c(1 << 20)),
        ("pseudo-c 4 MiB", pseudo_c(4 << 20)),
        ("one line 1 MiB", single_line(1 << 20)),
    ];
    println!(
        "document,bytes,lines,round,path,cold_ms,scroll_median_ms,scroll_max_ms,\
         scroll_request_median_ms,idle_median_ms,idle_max_ms,jump_ms,jump_frame_ms,\
         retained_mib,peak_mib,select_copy_ms,selected_idle_median_ms,selected_idle_max_ms,\
         retained_selected_mib,search_frames,search_frame_max_ms,search_total_ms"
    );
    for (name, text) in &documents {
        let lines = text.matches('\n').count() + 1;
        // Раунды 0–1 — прежний замер этапа 3, раунды 2–3 — с выделением и
        // поиском (их столбцы в раундах 0–1 — NaN).
        for (round, order, extras) in [
            (0, [ViewMode::Virtual, ViewMode::TextEdit], false),
            (1, [ViewMode::TextEdit, ViewMode::Virtual], false),
            (2, [ViewMode::Virtual, ViewMode::TextEdit], true),
            (3, [ViewMode::TextEdit, ViewMode::Virtual], true),
        ] {
            for view in order {
                let r = run_path(text, view, extras);
                let x = &r.extras;
                println!(
                    "{name},{},{lines},{round},{view:?},{:.2},{:.3},{:.3},{:.3},{:.3},{:.3},{:.2},{:.2},{:.1},{:.1},\
                     {:.2},{:.3},{:.3},{:.1},{},{:.2},{:.2}",
                    text.len(),
                    r.cold,
                    r.scroll_median,
                    r.scroll_max,
                    r.scroll_request_median,
                    r.idle_median,
                    r.idle_max,
                    r.jump,
                    r.jump_frame,
                    mib(r.retained),
                    mib(r.peak),
                    x.select_copy,
                    x.selected_idle_median,
                    x.selected_idle_max,
                    mib(x.retained_selected),
                    x.search_frames,
                    x.search_frame_max,
                    x.search_total,
                );
            }
        }
    }
}
