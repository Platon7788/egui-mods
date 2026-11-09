//! Режим замера демо (Task 18, `docs/RADIAL-PERF.md`): `RADIAL_DEMO_PERF=<сценарий>`.
//!
//! Сценарии:
//! - `idle` — ничего не подаётся и кадров не просится: демо обязано стоять
//!   (кадров 0, CPU ≈ 0); число кадров дописывается в отчёт на каждом кадре;
//! - `hud` — вкладка HUD над радаром, хост перерисовывает каждый кадр
//!   (как игра), указатель стоит над пустым радаром;
//! - `hover` — вкладка орбиты, указатель обходит кольцо узлов каждый кадр;
//! - `anim` — вкладка орбиты, клик по хабу каждые 1,5 с (раскрытие и
//!   сворачивание с анимацией), кадры идут непрерывно;
//! - `filter` — вкладка орбиты, строка фильтра меняется каждые 6 кадров;
//! - `soak` — всё сразу для долгого прогона утечек: обход кольца указателем,
//!   клик по хабу и по узлу под указателем (выбор, чипы, «Ещё») по очереди
//!   каждые 2 с, фильтр каждые 6 кадров;
//! - `hexhover` — вкладка сотового поля, лупа ведётся указателем по полю
//!   (фигура Лиссажу), кадры идут непрерывно;
//! - `hexpan` — вкладка сотового поля с тягой: кнопка зажата 2 с, указатель
//!   кружит (сдвиг меняется каждый кадр), 2 с покоя;
//! - `hexsoak` — сотовое поле для долгого прогона: лупа, тяга, фильтр каждые
//!   6 кадров, клики по клеткам и свободным слотам по очереди.
//!
//! - `fanhover` — вкладка веера, указатель водит по дуге ячеек и ряду детей,
//!   кадры идут непрерывно;
//! - `fansoak` — вкладка веера для долгого прогона: обход дуги, клики по
//!   ячейкам с детьми и по ряду/плашкам, сворачивание и раскрытие хаба,
//!   фильтр каждые 6 кадров;
//! - `fanhud` — HUD веера над радаром: обход дуги, тяга хаба (кнопка зажата,
//!   хаб возвращается на место), клики по ячейкам и детям, сворачивание хаба.
//!
//! - `wheelhover` — вкладка колеса, колесо открыто в центре мира (режим
//!   «щелчком»), указатель кружит по секторам и полосе плиток;
//! - `wheelsoak` — вкладка колеса для долгого прогона: обход, клики по
//!   секторам и плиткам по очереди (выбор закрывает popup — демо открывает
//!   снова), фильтр каждые 6 кадров;
//! - `wheelhud` — HUD-колесо над радаром: обход и клики, как у `wheelsoak`.
//!
//! Простой сот: `idle` с `RADIAL_DEMO_TAB=hexorbit` или `hexfield`.
//!
//! `RADIAL_DEMO_PERF_NOPANEL=1` — те же кадры без панелей (база для
//! вычитания цены мода), `RADIAL_DEMO_PERF_SECS` — длительность (по
//! умолчанию 20 с, первые 3 с — разогрев, не в статистике),
//! `RADIAL_DEMO_PERF_OUT` — файл отчёта (дописывается). По окончании окно
//! закрывается само (кроме `idle`: его закрывает скрипт замера).
//!
//! Время кадра — работа `App::ui` (CPU потока UI до тесселяции), время
//! панелей — сумма вызовов `Orbit::show*` в нём, интервал — между началами
//! кадров (vsync). Подвисание — кадр не короче двух медиан.

use std::io::Write as _;
use std::time::{Duration, Instant};

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, ViewportCommand};

/// Сценарий замера.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scenario {
    Idle,
    Hud,
    Hover,
    Anim,
    Filter,
    Soak,
    HexHover,
    HexPan,
    HexSoak,
    FanHover,
    FanSoak,
    FanHud,
    WheelHover,
    WheelSoak,
    WheelHud,
}

/// Строки фильтра сценария `filter`.
const QUERIES: [&str; 6] = ["", "п", "па", "пам", "про", "з"];
/// Разогрев, с.
const WARMUP: f64 = 3.0;

pub struct Perf {
    pub scenario: Scenario,
    /// Кадры без панелей (база).
    pub no_panel: bool,
    secs: f64,
    out: Option<String>,
    start: Instant,
    frames: u64,
    frame_t0: Option<Instant>,
    panel_acc: Duration,
    last_start: Option<Instant>,
    frame_us: Hist,
    panel_us: Hist,
    interval_ms: Hist,
    /// Центр хаба и радиус кольца орбиты прошлого кадра.
    pub hub: Option<(Pos2, f32)>,
    /// Середина дуги веера, градусы экрана (225 — правый нижний угол, 45 —
    /// левый верхний); `hub.1` — радиус внутренней дуги.
    pub fan_deg: f32,
    done: bool,
}

impl Perf {
    /// Режим из окружения (нет переменной — замера нет).
    pub fn from_env() -> Option<Self> {
        let env = |n: &str| std::env::var(n).ok();
        let scenario = match env("RADIAL_DEMO_PERF")?.as_str() {
            "idle" => Scenario::Idle,
            "hud" => Scenario::Hud,
            "hover" => Scenario::Hover,
            "anim" => Scenario::Anim,
            "filter" => Scenario::Filter,
            "soak" => Scenario::Soak,
            "hexhover" => Scenario::HexHover,
            "hexpan" => Scenario::HexPan,
            "hexsoak" => Scenario::HexSoak,
            "fanhover" => Scenario::FanHover,
            "fansoak" => Scenario::FanSoak,
            "fanhud" => Scenario::FanHud,
            "wheelhover" => Scenario::WheelHover,
            "wheelsoak" => Scenario::WheelSoak,
            "wheelhud" => Scenario::WheelHud,
            _ => return None,
        };
        Some(Self {
            scenario,
            no_panel: env("RADIAL_DEMO_PERF_NOPANEL").is_some_and(|v| v == "1"),
            secs: env("RADIAL_DEMO_PERF_SECS")
                .and_then(|v| v.parse().ok())
                .unwrap_or(20.0),
            out: env("RADIAL_DEMO_PERF_OUT"),
            start: Instant::now(),
            frames: 0,
            frame_t0: None,
            panel_acc: Duration::ZERO,
            last_start: None,
            frame_us: Hist::new(),
            panel_us: Hist::new(),
            interval_ms: Hist::new(),
            hub: None,
            fan_deg: 225.0,
            done: false,
        })
    }

    /// Вкладка сценария: `true` — HUD над радаром.
    pub fn wants_hud_tab(&self) -> bool {
        self.scenario == Scenario::Hud
    }

    /// Вкладка сотового поля (сценарии `hex*`).
    pub fn wants_field_tab(&self) -> bool {
        matches!(
            self.scenario,
            Scenario::HexHover | Scenario::HexPan | Scenario::HexSoak
        )
    }

    /// Поле нужно с тягой и свободными слотами (`hexpan`, `hexsoak`).
    pub fn wants_field_pan(&self) -> bool {
        matches!(self.scenario, Scenario::HexPan | Scenario::HexSoak)
    }

    /// Вкладка веера в потоке (`fanhover`, `fansoak`).
    pub fn wants_fan_tab(&self) -> bool {
        matches!(self.scenario, Scenario::FanHover | Scenario::FanSoak)
    }

    /// HUD веера над радаром (`fanhud`).
    pub fn wants_fan_hud(&self) -> bool {
        self.scenario == Scenario::FanHud
    }

    /// Вкладка колеса (`wheelhover`, `wheelsoak`).
    pub fn wants_wheel_tab(&self) -> bool {
        matches!(self.scenario, Scenario::WheelHover | Scenario::WheelSoak)
    }

    /// HUD-колесо над радаром (`wheelhud`).
    pub fn wants_wheel_hud(&self) -> bool {
        self.scenario == Scenario::WheelHud
    }

    /// Любой сценарий веера (модель с пятью детьми у ячеек).
    pub fn wants_fan(&self) -> bool {
        self.wants_fan_tab() || self.wants_fan_hud()
    }

    /// Строка фильтра этого кадра (сценарии `filter`, `soak`, `hexsoak`,
    /// `fansoak`, `wheelsoak`).
    pub fn query(&self) -> Option<&'static str> {
        matches!(
            self.scenario,
            Scenario::Filter
                | Scenario::Soak
                | Scenario::HexSoak
                | Scenario::FanSoak
                | Scenario::WheelSoak
        )
        .then(|| QUERIES[(self.frames as usize / 6) % 6])
    }

    /// Подать синтетический ввод кадра.
    pub fn input(&mut self, raw: &mut RawInput) {
        let Some((hub, ring)) = self.hub else {
            return;
        };
        let m = Modifiers::NONE;
        match self.scenario {
            Scenario::Hover => {
                let a = (self.frames as f32 * 5.0).to_radians();
                let p = hub + ring * egui::vec2(a.cos(), a.sin());
                raw.events.push(Event::PointerMoved(p));
            }
            Scenario::Anim => {
                let k = self.frames % 90;
                if k == 0 || k == 1 {
                    raw.events.push(Event::PointerMoved(hub));
                    raw.events.push(Event::PointerButton {
                        pos: hub,
                        button: PointerButton::Primary,
                        pressed: k == 0,
                        modifiers: m,
                    });
                }
            }
            Scenario::Soak => {
                let a = (self.frames as f32 * 5.0).to_radians();
                let on_ring = hub + ring * egui::vec2(a.cos(), a.sin());
                let k = self.frames % 240;
                let p = if k < 2 { hub } else { on_ring };
                raw.events.push(Event::PointerMoved(p));
                if matches!(k, 0 | 1 | 120 | 121) {
                    raw.events.push(Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed: k.is_multiple_of(2),
                        modifiers: m,
                    });
                }
            }
            Scenario::HexHover => {
                // Лупа: кривая Лиссажу по полю (`ring` — радиус поля).
                let a = (self.frames as f32 * 3.0).to_radians();
                let p = hub + ring * egui::vec2(a.cos(), (2.0 * a).sin() * 0.8);
                raw.events.push(Event::PointerMoved(p));
            }
            Scenario::HexPan => {
                // 240 кадров кнопка зажата, указатель кружит; 240 — покой.
                let k = self.frames % 480;
                let origin = hub + egui::vec2(ring * 0.1, 0.0);
                if k < 240 {
                    let a = (k as f32 * 6.0).to_radians();
                    let p = origin + ring * 0.5 * egui::vec2(a.cos(), a.sin());
                    if k == 0 {
                        raw.events.push(Event::PointerMoved(origin));
                        raw.events.push(Event::PointerButton {
                            pos: origin,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: m,
                        });
                    }
                    raw.events.push(Event::PointerMoved(p));
                } else if k == 240 {
                    raw.events.push(Event::PointerButton {
                        pos: hub,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: m,
                    });
                }
            }
            Scenario::HexSoak => {
                // Круг 480 кадров: лупа (0–120), тяга (120–240), лупа
                // (240–360), клики по клеткам и дальним слотам (360–480).
                let k = self.frames % 480;
                let a = (self.frames as f32 * 3.0).to_radians();
                let origin = hub + egui::vec2(ring * 0.1, 0.0);
                if k < 120 || (240..360).contains(&k) {
                    let p = hub + ring * egui::vec2(a.cos(), (2.0 * a).sin() * 0.8);
                    raw.events.push(Event::PointerMoved(p));
                } else if k < 240 {
                    let b = ((k - 120) as f32 * 6.0).to_radians();
                    let p = origin + ring * 0.5 * egui::vec2(b.cos(), b.sin());
                    if k == 120 {
                        raw.events.push(Event::PointerMoved(origin));
                        raw.events.push(Event::PointerButton {
                            pos: origin,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: m,
                        });
                    }
                    raw.events.push(Event::PointerMoved(p));
                    if k == 239 {
                        raw.events.push(Event::PointerButton {
                            pos: p,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: m,
                        });
                    }
                } else if k % 8 < 2 {
                    // Каждые 8 кадров — клик (нажатие, отпускание) по
                    // кругу вокруг поля: клетки, слоты, пустое место.
                    let c = (k - 360) / 8;
                    let b = (c as f32 * 47.0).to_radians();
                    let r = ring * (0.2 + 0.1 * (c % 9) as f32);
                    let p = hub + r * egui::vec2(b.cos(), b.sin());
                    raw.events.push(Event::PointerMoved(p));
                    raw.events.push(Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed: k.is_multiple_of(8),
                        modifiers: m,
                    });
                }
            }
            Scenario::FanHover => self.fan_sweep(raw, hub, ring, 1.0, 1.4),
            Scenario::FanSoak => {
                // Круг 480 кадров: обход дуги и ряда (0–120); клики каждые 20
                // кадров по ячейкам (чётные) и по ряду/плашкам за ними
                // (нечётные) (120–360); обход шире (360–470); сворачивание
                // хаба (470–471) и раскрытие (476–477).
                let k = self.frames % 480;
                match k {
                    0..120 => self.fan_sweep(raw, hub, ring, 1.0, 1.4),
                    120..360 => self.fan_click(raw, hub, ring, k - 120),
                    360..470 => self.fan_sweep(raw, hub, ring, 0.9, 2.0),
                    470 | 471 | 476 | 477 => {
                        raw.events.push(Event::PointerMoved(hub));
                        raw.events.push(Event::PointerButton {
                            pos: hub,
                            button: PointerButton::Primary,
                            pressed: matches!(k, 470 | 476),
                            modifiers: m,
                        });
                    }
                    _ => {}
                }
            }
            Scenario::FanHud => {
                // Круг 480 кадров: обход (0–120); тяга хаба по петле от места
                // и обратно (120–240, кнопка зажата); клики по ячейкам и
                // детям (240–360); обход шире (360–470); сворачивание
                // (470–471) и раскрытие (476–477) хаба.
                let k = self.frames % 480;
                match k {
                    0..120 | 360..470 => {
                        self.fan_sweep(raw, hub, ring, 1.0, if k < 120 { 1.4 } else { 2.0 });
                    }
                    120..240 => {
                        let a = ((k - 120) as f32 * 3.0).to_radians();
                        let p = hub + 100.0 * egui::vec2(1.0 - a.cos(), a.sin());
                        if k == 120 {
                            raw.events.push(Event::PointerMoved(hub));
                            raw.events.push(Event::PointerButton {
                                pos: hub,
                                button: PointerButton::Primary,
                                pressed: true,
                                modifiers: m,
                            });
                        }
                        raw.events.push(Event::PointerMoved(p));
                        if k == 239 {
                            raw.events.push(Event::PointerMoved(hub));
                            raw.events.push(Event::PointerButton {
                                pos: hub,
                                button: PointerButton::Primary,
                                pressed: false,
                                modifiers: m,
                            });
                        }
                    }
                    240..360 => self.fan_click(raw, hub, ring, k - 240),
                    470 | 471 | 476 | 477 => {
                        raw.events.push(Event::PointerMoved(hub));
                        raw.events.push(Event::PointerButton {
                            pos: hub,
                            button: PointerButton::Primary,
                            pressed: matches!(k, 470 | 476),
                            modifiers: m,
                        });
                    }
                    _ => {}
                }
            }
            Scenario::WheelHover => self.wheel_sweep(raw, hub, ring),
            Scenario::WheelSoak | Scenario::WheelHud => {
                // Круг 480 кадров: обход (0–240), клики каждые 20 кадров по
                // сектору (чётные) и по полосе плиток над ним (нечётные).
                let k = self.frames % 480;
                if k < 240 {
                    self.wheel_sweep(raw, hub, ring);
                } else {
                    let j = k - 240;
                    let c = j / 20;
                    let ph = j % 20;
                    let a = (-90.0 + 45.0 * ((c / 2) % 8) as f32).to_radians();
                    let r = ring * if c.is_multiple_of(2) { 1.0 } else { 1.75 };
                    let p = hub + r * egui::vec2(a.cos(), a.sin());
                    if ph < 2 {
                        raw.events.push(Event::PointerMoved(p));
                        raw.events.push(Event::PointerButton {
                            pos: p,
                            button: PointerButton::Primary,
                            pressed: ph == 0,
                            modifiers: m,
                        });
                    }
                }
            }
            Scenario::Idle | Scenario::Hud | Scenario::Filter => {}
        }
    }

    /// Указатель водит по дуге веера: угол `fan_deg ± 40°`, радиус
    /// `ring · [lo, hi]` (внутренняя дуга ячеек — `ring`, внешняя ≈ 1,4·ring,
    /// ряд и плашки дальше).
    fn fan_sweep(&self, raw: &mut RawInput, hub: Pos2, ring: f32, lo: f32, hi: f32) {
        let f = self.frames as f32;
        let a = (self.fan_deg + 40.0 * (f * 0.07).sin()).to_radians();
        let r = ring * (lo + (hi - lo) * 0.5 * (1.0 + (f * 0.045).sin()));
        raw.events
            .push(Event::PointerMoved(hub + r * egui::vec2(a.cos(), a.sin())));
    }

    /// Указатель кружит по колесу: полный оборот за 90 кадров, радиус
    /// `ring · [0,7; 1,9]` (сектора — около `ring`, плитки — дальше).
    fn wheel_sweep(&self, raw: &mut RawInput, hub: Pos2, ring: f32) {
        let f = self.frames as f32;
        let a = (f * 4.0).to_radians();
        let r = ring * (0.7 + 0.6 * (1.0 + (f * 0.031).sin()));
        raw.events
            .push(Event::PointerMoved(hub + r * egui::vec2(a.cos(), a.sin())));
    }

    /// Клик по веерам цикла: `j` — кадр от начала клика. Каждые 20 кадров
    /// нажатие (кадр 0) и отпускание (кадр 1); чётный клик — по ячейке
    /// (радиус 1,2·ring, угол ходит по дуге), нечётный — дальше, где
    /// раскрытый узел показывает ряд или плашки (1,9·ring под тем же углом).
    fn fan_click(&self, raw: &mut RawInput, hub: Pos2, ring: f32, j: u64) {
        let c = j / 20;
        let ph = j % 20;
        let slot = (c / 2) % 6;
        let a = (self.fan_deg - 36.0 + 14.4 * slot as f32).to_radians();
        let r = ring * if c.is_multiple_of(2) { 1.2 } else { 1.9 };
        let p = hub + r * egui::vec2(a.cos(), a.sin());
        if ph < 2 {
            raw.events.push(Event::PointerMoved(p));
            raw.events.push(Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: ph == 0,
                modifiers: Modifiers::NONE,
            });
        } else if ph == 2 {
            raw.events.push(Event::PointerMoved(p));
        }
    }

    /// Начало кадра `App::ui`.
    pub fn begin(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_start {
            self.interval_ms.push((now - prev).as_secs_f64() * 1e3);
        }
        self.last_start = Some(now);
        self.frame_t0 = Some(now);
        self.panel_acc = Duration::ZERO;
    }

    /// Засечь вызов панели.
    pub fn panel<R>(&mut self, f: impl FnOnce() -> R) -> R {
        let t0 = Instant::now();
        let r = f();
        self.panel_acc += t0.elapsed();
        r
    }

    /// Конец кадра: статистика, непрерывные кадры, по окончании — отчёт.
    pub fn end(&mut self, ctx: &Context) {
        self.frames += 1;
        let elapsed = self.start.elapsed().as_secs_f64();
        if let Some(t0) = self.frame_t0.take()
            && elapsed > WARMUP
        {
            self.frame_us.push(t0.elapsed().as_secs_f64() * 1e6);
            self.panel_us.push(self.panel_acc.as_secs_f64() * 1e6);
        } else if elapsed <= WARMUP {
            self.interval_ms.clear();
        }
        if self.scenario == Scenario::Idle {
            // Кто просил кадр (пусто — ввод от ОС: движение мыши, фокус).
            let causes: Vec<String> = ctx
                .repaint_causes()
                .iter()
                .map(|c| {
                    format!(
                        "{}:{}",
                        c.file.rsplit(['/', '\\']).next().unwrap_or(c.file),
                        c.line
                    )
                })
                .collect();
            let events = ctx.input(|i| i.raw.events.len());
            self.write(&format!(
                "idle: кадров {} t={elapsed:.2} событий {events} причины [{}]\n",
                self.frames,
                causes.join(", ")
            ));
            return;
        }
        if self.done {
            return;
        }
        if elapsed >= self.secs {
            self.done = true;
            let report = self.report();
            self.write(&report);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            ctx.request_repaint();
        }
    }

    fn write(&self, s: &str) {
        let Some(path) = &self.out else {
            print!("{s}");
            return;
        };
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = f.write_all(s.as_bytes());
        }
    }

    fn report(&self) -> String {
        let pct = |h: &Hist, p: f64| h.pct(p);
        let spikes = |h: &Hist| h.spikes();
        let (f, p, i) = (&self.frame_us, &self.panel_us, &self.interval_ms);
        format!(
            "{:?}{}: кадров {} | кадр мкс p50 {:.0} p95 {:.0} p99 {:.0} (≥2×: {}) | панели мкс p50 {:.0} p95 {:.0} p99 {:.0} | интервал мс p50 {:.2} p99 {:.2} (≥2×: {})\n",
            self.scenario,
            if self.no_panel {
                " без панелей"
            } else {
                ""
            },
            f.len(),
            pct(f, 0.5),
            pct(f, 0.95),
            pct(f, 0.99),
            spikes(f),
            pct(p, 0.5),
            pct(p, 0.95),
            pct(p, 0.99),
            pct(i, 0.5),
            pct(i, 0.99),
            spikes(i),
        )
    }
}

/// Поток замеров фиксированной памяти: логарифмическая гистограмма (шаг 1 %,
/// от `MIN` до `MIN·1,01^BINS` ≈ 10⁻³…10⁶). Раньше три `Vec<f64>` росли на
/// значение за кадр, и долгий прогон (`wheelsoak` 10 мин — 70 тыс. кадров,
/// ≈ 3 МБ с удвоением ёмкости) показывал в приватных байтах рост буферов
/// демо, а не крейта. Перцентили — с точностью шага (1 %).
struct Hist {
    bins: Box<[u64; Hist::BINS]>,
    n: u64,
}

impl Hist {
    const BINS: usize = 2200;
    const MIN: f64 = 1e-3;
    const STEP: f64 = 1.01;

    fn new() -> Self {
        Self {
            bins: Box::new([0; Self::BINS]),
            n: 0,
        }
    }

    fn bin(x: f64) -> usize {
        if x.is_nan() || x <= Self::MIN {
            return 0;
        }
        ((x / Self::MIN).ln() / Self::STEP.ln()) as usize
    }

    /// Середина корзины `i` (геометрическая).
    fn value(i: usize) -> f64 {
        Self::MIN * Self::STEP.powf(i as f64 + 0.5)
    }

    fn push(&mut self, x: f64) {
        self.bins[Self::bin(x).min(Self::BINS - 1)] += 1;
        self.n += 1;
    }

    fn clear(&mut self) {
        self.bins.fill(0);
        self.n = 0;
    }

    fn len(&self) -> u64 {
        self.n
    }

    /// Перцентиль `p` (`0..=1`), как у отсортированного ряда: ранг
    /// `round((n − 1)·p)`.
    fn pct(&self, p: f64) -> f64 {
        if self.n == 0 {
            return 0.0;
        }
        let rank = ((self.n - 1) as f64 * p).round() as u64;
        let mut acc = 0;
        for (i, &c) in self.bins.iter().enumerate() {
            acc += c;
            if acc > rank {
                return Self::value(i);
            }
        }
        Self::value(Self::BINS - 1)
    }

    /// Замеров не меньше двух медиан (с точностью шага).
    fn spikes(&self) -> u64 {
        let m = self.pct(0.5);
        let from = Self::bin(2.0 * m);
        self.bins[from.min(Self::BINS - 1)..].iter().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::Hist;

    /// Перцентили потока — в пределах шага гистограммы от точных.
    #[test]
    fn hist_percentiles_match_sorted_series() {
        let mut h = Hist::new();
        let mut v: Vec<f64> = (0..100_000)
            .map(|i| 40.0 + 900.0 * ((i * 7919) % 1000) as f64 / 1000.0)
            .collect();
        for &x in &v {
            h.push(x);
        }
        v.sort_by(f64::total_cmp);
        for p in [0.5, 0.95, 0.99] {
            let exact = v[((v.len() - 1) as f64 * p).round() as usize];
            let got = h.pct(p);
            assert!((got / exact - 1.0).abs() < 0.011, "p {p}: {got} / {exact}");
        }
        assert_eq!(h.len(), 100_000);
        let exact_spikes = v.iter().filter(|&&x| x >= 2.0 * h.pct(0.5)).count() as u64;
        assert!(
            h.spikes().abs_diff(exact_spikes) <= 1000,
            "{} / {exact_spikes}",
            h.spikes()
        );
        h.clear();
        assert_eq!((h.len(), h.pct(0.5)), (0, 0.0));
    }
}
