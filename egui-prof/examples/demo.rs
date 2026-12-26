//! Живая нагрузка: пул рабочих потоков (рекурсия, аргументы, категории и
//! цвета), UI-кадр, графики, счётчики, сообщения всех уровней, два набора
//! кадров. Панель — `ProfPanel` с `LiveCollector`: приём — в потоке
//! `prof-ingest`, кадр UI только читает историю. Сверху — тема, язык
//! панели (RU/EN, `ProfStrings`) и «Скрыть» (`ProfPanel::set_visible`:
//! история отсоединяется от профайлера — не пишется и не будит UI; разрыв
//! виден на таймлайне полосой «история отсоединена»). «Сохранить…»,
//! «Chrome Trace…» и «Загрузить базу…» — помощники панели в фоне
//! (`save_to`, `export_chrome_trace`, `load_baseline`), файлы — во
//! временном каталоге.
//!
//! Учёт памяти — `prof_alloc::ProfAlloc` как `#[global_allocator]` (стеки
//! глубиной 12), включается флагом `--alloc` (без него — одна загрузка
//! флага на выделение): рабочие потоки дают churn (строки и векторы на
//! каждое задание), утечку («кэш без выселения», до 64 МиБ) и пул
//! `textures` (текстура живёт три задания). Вид «Память» и дорожки памяти
//! таймлайна показывают всё это; собственные выделения панели в учёт не
//! попадают.
//!
//! Стеки вызовов (фаза 5b): зоны `checksum` (`profile_scope!(…,
//! callstack)`) и `compress_block` (`#[profile(callstack)]`), сообщения
//! `Warn` и выше (`CallstackConfig::messages`), ожидания блокировки
//! `shared_cache` (`prof_core::sync::Mutex`, `CallstackConfig::lock_waits`).
//! Символы — `ProfSymbols::local()` (PDB рядом с exe, `_NT_SYMBOL_PATH`):
//! имена функций в подсказках, виде «Стек / Исходник» (меню зоны «Стек
//! зоны» / «Стеки вызова…»), «Памяти», сообщениях и блокировках.
//!
//! С `--shm` верхняя строка говорит, что с передачей во внешний вьюер: ждёт
//! его, идёт, вьюер отказал и почему, последняя ошибка.
//!
//! ```text
//! cargo run -p egui-prof --example prof-demo --release
//! cargo run -p egui-prof --example prof-demo --release -- --alloc        # с учётом памяти
//! cargo run -p egui-prof --example prof-demo --release -- --alloc --shm  # и во внешний prof-viewer
//! cargo run -p egui-prof --example prof-demo --profile release-pdb       # release с символами
//! ```

use std::alloc::System;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_prof::{ProfPanel, ProfStrings, ProfSymbols, ProfTheme};
use prof_alloc::{Config, ProfAlloc};
use prof_core::sync::Mutex;
use prof_core::{
    CallstackConfig, Level, LiveCollector, Profiler, install, profile_counter, profile_frame,
    profile_function, profile_message, profile_plot, profile_scope, set_thread_name,
};

/// Учёт памяти демо: включается `--alloc` (см. модуль).
#[global_allocator]
static ALLOC: ProfAlloc<System> = ProfAlloc::new(
    System,
    Config {
        callstack_depth: 12,
        sample_bytes: 0,
    },
);

/// Предел «утечки» демо, байт.
const LEAK_LIMIT: u64 = 64 << 20;

/// Общий кэш рабочих потоков: короткие захваты с конкуренцией — ожидания
/// со стеком места ожидания.
static SHARED_CACHE: Mutex<u64> = Mutex::named("shared_cache", 0);

struct Demo {
    /// `--shm`: запись уходит и во внешний `prof-viewer` (лобби
    /// `PROF_SHM_LOBBY` / `prof.lobby`).
    #[cfg(windows)]
    shm: Option<Result<prof_shm::ShmProducer, prof_shm::ShmError>>,
    /// Панель «под ключ»: живая история (`LiveCollector`, приём в потоке
    /// `prof-ingest`), событийная перерисовка, фоновые сохранение,
    /// экспорт и база сравнения.
    panel: ProfPanel,
    dark: bool,
    english: bool,
    /// `(dark, english)` темы панели.
    theme_key: (bool, bool),
    status: String,
    queue: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

/// Файлы демо: сохранение, экспорт и база — без диалога, во временном
/// каталоге (приложение выбрало бы путь диалогом).
fn demo_path(ext: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("egui-prof-demo.{ext}"))
}

impl Demo {
    fn new() -> Self {
        // До установки профайлера: без `--alloc` ни одно выделение не
        // пишется.
        let alloc = std::env::args().any(|a| a == "--alloc");
        prof_alloc::set_enabled(alloc);
        // Стеки: колсайты со стеком — в макросах; сообщения от Warn и
        // ожидания блокировок — настройкой.
        let profiler = Profiler::builder()
            .enabled(true)
            .callstacks(CallstackConfig {
                messages: Some(Level::Warn),
                lock_waits: true,
                ..CallstackConfig::DEFAULT
            })
            .build();
        let profiler = install(profiler).expect("один install на процесс");
        let queue = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        for w in 0..4 {
            let (queue, stop) = (Arc::clone(&queue), Arc::clone(&stop));
            thread::Builder::new()
                .name(format!("worker-{w}"))
                .spawn(move || worker(w, &queue, &stop, alloc))
                .expect("поток");
        }
        // Перерисовка — по событию «история изменилась», не таймером;
        // изменения только дорожек потока UI (демо профилирует свой кадр)
        // кадр не заказывают — это делает панель.
        let live = LiveCollector::new(profiler.clone()).expect("поток приёма");
        #[cfg(windows)]
        let shm = std::env::args()
            .any(|a| a == "--shm")
            .then(|| prof_shm::ShmProducer::start(&profiler, prof_shm::ShmConfig::default()));
        let mut panel = ProfPanel::new(egui::Id::unique("demo-profiler")).with_live(live);
        // Символы стеков: локально (PDB рядом с exe), событийно.
        match ProfSymbols::local() {
            Ok(s) => panel.state.set_symbols(Some(Arc::new(s))),
            Err(e) => eprintln!("символы: {e}"),
        }
        Self {
            #[cfg(windows)]
            shm,
            panel,
            dark: true,
            english: false,
            theme_key: (true, false),
            status: String::new(),
            queue,
            stop,
        }
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl eframe::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        profile_frame!();
        {
            let _ui = profile_scope!("ui", category = "ui");
            ui_work();
        }
        profile_plot!("queue", self.queue.load(Ordering::Relaxed) as f64);

        let mut hidden = !self.panel.is_visible();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.dark, true, "Тёмная / Dark");
            ui.selectable_value(&mut self.dark, false, "Светлая / Light");
            ui.separator();
            ui.selectable_value(&mut self.english, false, "RU");
            ui.selectable_value(&mut self.english, true, "EN");
            ui.separator();
            // Скрытая панель: история отсоединена — не пишется и не будит
            // ни приём, ни UI; показ подключает снова.
            ui.checkbox(&mut hidden, "Скрыть / Hide");
            ui.label(&self.status);
            #[cfg(windows)]
            if let Some(shm) = &self.shm {
                ui.separator();
                ui.label(shm_line(shm, self.english));
            }
        });
        // Тема и язык — только при смене (не пересобирать каждый кадр).
        if self.theme_key != (self.dark, self.english) {
            self.theme_key = (self.dark, self.english);
            let theme = if self.dark {
                ProfTheme::dark()
            } else {
                ProfTheme::light()
            };
            let strings = if self.english {
                ProfStrings::en()
            } else {
                ProfStrings::ru()
            };
            self.panel.theme = theme.with_strings(strings);
        }
        if hidden == self.panel.is_visible() {
            let _ = self.panel.set_visible(!hidden);
        }
        if hidden {
            // Демо просто не рисует скрытую панель.
            return;
        }
        let ev = self.panel.show(ui);
        // Приложению — только выбор пути; запись и загрузка — в фоне.
        if ev.save_requested {
            report(&mut self.status, self.panel.save_to(demo_path("prof")));
        }
        if ev.export_requested {
            report(
                &mut self.status,
                self.panel.export_chrome_trace(demo_path("json")),
            );
        }
        if ev.baseline_requested {
            // Демо: база — последний сохранённый захват («Сохранить…»).
            report(
                &mut self.status,
                self.panel.load_baseline(demo_path("prof")),
            );
        }
        for done in &ev.io {
            self.status = match done.error() {
                Some(e) => format!("{}: {e}", done.path.display()),
                None => format!("{:?}: {}", done.op, done.path.display()),
            };
        }
        if let Some(link) = ev.go_to_source {
            self.status = format!("source: {}:{}", link.file, link.line);
        }
        if let Some(jump) = ev.source_jump {
            // Приложение открыло бы IDE (`code -g файл:строка`); демо —
            // показывает место.
            self.status = format!("IDE: {}:{}", jump.file, jump.line);
        }
    }
}

/// Что с передачей во внешний вьюер. Счётчик отказов и последняя ошибка
/// остаются и после переподключения, поэтому состояние — впереди. Событий у
/// продюсера нет: строка обновляется только вместе с кадром демо.
#[cfg(windows)]
fn shm_line(shm: &Result<prof_shm::ShmProducer, prof_shm::ShmError>, english: bool) -> String {
    use prof_shm::ByeReason;
    let tr = |ru: &'static str, en: &'static str| if english { en } else { ru };
    // `Display` у ошибки только русский.
    let text = |e: &prof_shm::ShmError| {
        if english {
            format!("{e:?}")
        } else {
            e.to_string()
        }
    };
    let shm = match shm {
        Ok(shm) => shm,
        Err(e) => return format!("{}: {}", tr("передачи нет", "no streaming"), text(e)),
    };
    let stats = shm.stats();
    let state = if stats.halted {
        tr("передача остановлена", "streaming halted")
    } else if stats.connected {
        tr("вьюер подключён", "viewer connected")
    } else {
        tr("вьюер не подключён", "no viewer connected")
    };
    let mut line = state.to_owned();
    if stats.rejections > 0 {
        let reason = match stats.last_rejection {
            None => tr("не пустил", "did not admit"),
            Some(ByeReason::Revision) => {
                tr("другая ревизия протокола", "another protocol revision")
            }
            Some(ByeReason::Closed) => tr("вкладку закрыли", "the tab was closed"),
            Some(ByeReason::Error) => tr("ошибка вьюера", "viewer error"),
            Some(ByeReason::Protocol) => tr("нарушен протокол", "protocol violation"),
            Some(_) => tr("причина неизвестна", "unknown reason"),
        };
        line.push_str(&format!(
            " · {} {}: {reason}",
            tr("отказов вьюера", "viewer rejections"),
            stats.rejections
        ));
    }
    if let Some(e) = shm.last_error() {
        line.push_str(&format!(
            " · {}: {}",
            tr("последняя ошибка", "last error"),
            text(&e)
        ));
    }
    line
}

/// Запуск фоновой операции: ошибка — в строку статуса сразу.
fn report(status: &mut String, started: std::io::Result<egui_prof::IoTicket>) {
    if let Err(e) = started {
        *status = e.to_string();
    }
}

fn ui_work() {
    let _layout = profile_scope!("layout");
    burn_us(150);
    let _paint = profile_scope!("paint", color = 0x40A0FF);
    burn_us(300);
}

fn worker(w: u64, queue: &AtomicU64, stop: &AtomicBool, alloc: bool) {
    set_thread_name(format!("worker-{w}"));
    let mut job = 0u64;
    let mut textures: VecDeque<Vec<u8>> = VecDeque::new();
    let mut leaked = 0u64;
    while !stop.load(Ordering::Relaxed) {
        profile_frame!("jobs");
        job += 1;
        queue.fetch_add(1, Ordering::Relaxed);
        {
            let _job = profile_scope!("job", "#{} на worker-{}", job, w);
            decode(job);
            let depth = (job % 5) as u32 + 2;
            let _ = fib_zone(depth);
            // Зоны со стеком: откуда вызываются — «Стеки вызова…».
            if job.is_multiple_of(3) {
                std::hint::black_box(checksum(job));
            } else {
                std::hint::black_box(compress_block(job));
            }
            touch_shared_cache(job);
            if job.is_multiple_of(7) {
                let _io = profile_scope!("read", category = "io");
                burn_us(200 + (job % 4) * 150);
                profile_counter!("bytes_read", 4096 * (1 + job % 3));
            }
            if job.is_multiple_of(11) {
                let _io = profile_scope!("write", category = "io");
                burn_us(120);
            }
            if alloc {
                memory_work(w, job, &mut textures, &mut leaked);
            }
            // Много мелких зон — проверка LOD.
            for i in 0..200 {
                let _tiny = profile_scope!("tiny", i);
                std::hint::black_box(i);
            }
        }
        queue.fetch_sub(1, Ordering::Relaxed);
        match job % 50 {
            0 => profile_message!(warn: "worker-{} отстаёт: задание {}", w, job),
            25 => profile_message!(error: "worker-{} повтор задания {}", w, job),
            10 => profile_message!(debug: "кэш прогрет"),
            _ if job.is_multiple_of(17) => profile_message!("задание {} готово", job),
            _ => {}
        }
        thread::sleep(Duration::from_millis(4 + w * 2));
    }
}

/// Нагрузка учёта памяти: churn, утечка, пул (см. модуль).
fn memory_work(w: u64, job: u64, textures: &mut VecDeque<Vec<u8>>, leaked: &mut u64) {
    {
        // Churn: короткоживущие строки и вектор на каждое задание.
        let _z = profile_scope!("parse", category = "mem");
        let words: Vec<String> = (0..48).map(|i| format!("token-{job}-{i}")).collect();
        std::hint::black_box(words.iter().map(String::len).sum::<usize>());
    }
    if job.is_multiple_of(16) && *leaked < LEAK_LIMIT {
        // Утечка: «кэш без выселения» — 4 КиБ раз в 16 заданий.
        let _z = profile_scope!("cache_insert", category = "mem");
        std::hint::black_box(Box::leak(vec![w as u8; 4096].into_boxed_slice()));
        *leaked += 4096;
    }
    if w == 0 {
        // Пул: текстура живёт три задания.
        let _z = profile_scope!("upload_texture", category = "mem");
        let pool = prof_alloc::pool!("textures");
        let _in_pool = pool.scope();
        textures.push_back(vec![0u8; (128 << 10) + (job % 5) as usize * 4096]);
        if textures.len() > 3 {
            textures.pop_front();
        }
    }
}

/// Зона со стеком (макрос): стек — у каждой зоны.
#[inline(never)]
fn checksum(job: u64) -> u64 {
    let _z = profile_scope!("checksum", callstack);
    burn_us(30 + job % 20);
    job.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Зона со стеком (атрибут).
#[prof_core::profile(callstack)]
#[inline(never)]
fn compress_block(job: u64) -> u64 {
    burn_us(40 + job % 30);
    job.rotate_left(7)
}

/// Короткий захват общего кэша: под нагрузкой потоки ждут друг друга —
/// ожидания со стеком на дорожке и в виде «Блокировки».
#[inline(never)]
fn touch_shared_cache(job: u64) {
    let mut g = SHARED_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *g = g.wrapping_add(job);
    burn_us(60 + job % 90);
}

fn decode(job: u64) {
    let _f = profile_function!(job);
    burn_us(80 + (job % 6) * 40);
}

fn fib_zone(n: u32) -> u64 {
    let _z = profile_scope!("fib", n);
    if n < 2 {
        burn_us(5);
        return u64::from(n);
    }
    fib_zone(n - 1) + fib_zone(n - 2)
}

fn burn_us(micros: u64) {
    let start = Instant::now();
    while start.elapsed().as_micros() < u128::from(micros) {
        std::hint::spin_loop();
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-prof",
        opts,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            Ok(Box::new(Demo::new()))
        }),
    )
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, path) in [
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
    ] {
        if let Ok(data) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(data)));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, name.to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, name.to_owned());
        }
    }
    ctx.set_fonts(fonts);
}
