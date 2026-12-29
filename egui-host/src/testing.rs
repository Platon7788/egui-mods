//! `Harness` — тестовый привод ядра цикла на виртуальных часах (фича `testing`).
//!
//! Часы стоят, пока тест не вызовет [`Harness::advance`]: никаких реальных
//! ожиданий и таймеров. `Waker::wake_after` тоже отсчитывает срок от
//! виртуальных часов, поэтому поведение полностью детерминировано.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::app::{CloseDecision, HostApp};
use crate::config::PacingConfig;
use crate::driver::{CloseOutcome, Driver, Next};
use crate::info::{FrameCause, GpuInfo, HostStats};
use crate::volume::VolumeChange;
use crate::wake::{Inbox, Sender, WakeState, Waker, channel, install_repaint_observer, waker};

/// Защита от зацикливания: предел проходов цикла за один `advance`.
const MAX_ITERATIONS: u32 = 1_000_000;

/// Размер виртуального окна.
const SCREEN: egui::Vec2 = egui::vec2(800.0, 600.0);

/// Следующие `n` настроек поверхности настоящего окна не удадутся. Только для
/// проверки восстановления: на исправном железе такой сбой не вызвать.
pub fn fail_next_surface_configures(n: u32) {
    crate::render::inject::fail_configure(n);
}

/// Следующий кадр настоящего окна запаникует внутри хоста (не в приложении).
pub fn panic_in_next_paint() {
    crate::render::inject::panic_in_paint();
}

/// Заготовка `Harness`: позволяет отправить сообщения до создания приложения.
pub struct HarnessBuilder<A: HostApp> {
    wake: Arc<WakeState>,
    inbox: Inbox<A::Msg>,
    sender: Sender<A::Msg>,
    posted: Arc<AtomicBool>,
    clock_ns: Arc<AtomicU64>,
    base: Instant,
    /// Набор шрифтов, который `create` ставит до приложения, как `Host::run`.
    #[cfg(feature = "fonts")]
    fonts: Option<egui_fonts::FontSet>,
}

impl<A: HostApp> HarnessBuilder<A> {
    /// Набор шрифтов `egui-fonts` (фича `fonts`): ставится в контекст до
    /// создания приложения, как `HostConfig::fonts` у `Host::run`.
    #[cfg(feature = "fonts")]
    #[must_use]
    pub fn fonts(mut self, set: egui_fonts::FontSet) -> Self {
        self.fonts = Some(set);
        self
    }

    /// Создаёт приложение и возвращает готовый `Harness`; сообщения,
    /// отправленные раньше, доставляются сразу.
    pub fn create(
        self,
        create: impl FnOnce(&egui::Context, Waker, Sender<A::Msg>) -> A,
    ) -> Harness<A> {
        let ctx = egui::Context::default();
        #[cfg(feature = "fonts")]
        if let Some(set) = &self.fonts {
            // Итог — в журнал; `create` харнеса получает не `CreationContext`, а
            // `(ctx, waker, sender)`: отчёт доступен повторным `install` (быстрый путь).
            let _ = crate::config::install_fonts(&ctx, set);
        }
        // Тот же обратный вызов, что ставит `Host::run`: поток, собравший
        // `Harness`, считается потоком цикла.
        install_repaint_observer(&ctx, &self.wake);
        let app = Box::new(create(&ctx, waker(&self.wake), self.sender.clone()));
        let driver = Driver::new(
            ctx,
            Arc::clone(&self.wake),
            self.inbox,
            &PacingConfig::default(),
        );
        let mut h = Harness {
            driver,
            wake: self.wake,
            sender: self.sender,
            posted: self.posted,
            clock_ns: self.clock_ns,
            base: self.base,
            clock: Duration::ZERO,
            events: Vec::new(),
            timer_wakes: 0,
            view: HostStats::default(),
        };
        let now = h.now();
        h.update_window_state(Some(true), Some(false));
        h.driver.set_app(app, now);
        h.sync();
        h
    }
}

/// Привод ядра цикла на виртуальных часах для тестов приложений.
pub struct Harness<A: HostApp> {
    driver: Driver<A>,
    wake: Arc<WakeState>,
    sender: Sender<A::Msg>,
    /// Транспорт `WakeState` взвёл флаг: в «очереди цикла» есть пробуждение.
    posted: Arc<AtomicBool>,
    clock_ns: Arc<AtomicU64>,
    base: Instant,
    clock: Duration,
    /// События ввода для следующего кадра.
    events: Vec<egui::Event>,
    /// Холостые пробуждения по сроку (без кадра и без фоновой работы).
    timer_wakes: u64,
    /// Снимок счётчиков для `stats()`.
    view: HostStats,
}

impl<A: HostApp> Harness<A> {
    /// Создаёт приложение на виртуальных часах. Часы стоят на нуле.
    pub fn new(create: impl FnOnce(&egui::Context, Waker, Sender<A::Msg>) -> A) -> Self {
        Self::early(|_, _| {}).create(create)
    }

    /// Начинает сборку с отправкой сообщений до создания приложения: `f`
    /// получает `Waker` и `Sender`, дальше вызывается [`HarnessBuilder::create`].
    pub fn early(f: impl FnOnce(Waker, Sender<A::Msg>)) -> HarnessBuilder<A> {
        let base = Instant::now();
        let clock_ns = Arc::new(AtomicU64::new(0));
        let posted = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&posted);
        let c = Arc::clone(&clock_ns);
        let wake = WakeState::with_clock(
            Arc::new(move || flag.store(true, Ordering::Release)),
            Arc::new(move || base + Duration::from_nanos(c.load(Ordering::Acquire))),
        );
        let (sender, inbox) = channel(&wake);
        f(waker(&wake), sender.clone());
        HarnessBuilder {
            wake,
            inbox,
            sender,
            posted,
            clock_ns,
            base,
            #[cfg(feature = "fonts")]
            fonts: None,
        }
    }

    fn now(&self) -> Instant {
        self.base + self.clock
    }

    fn set_clock(&mut self, t: Duration) {
        self.clock = t;
        self.clock_ns.store(
            u64::try_from(t.as_nanos()).unwrap_or(u64::MAX),
            Ordering::Release,
        );
    }

    /// Обновляет снимок счётчиков.
    fn sync(&mut self) {
        let mut s = self.driver.stats().clone();
        s.posted = self.wake.posted_count();
        s.timer_wakes = self.timer_wakes;
        s.presence = self.driver.pacer().presence();
        s.refresh = self.driver.pacer().refresh();
        self.view = s;
    }

    /// Ручка пробуждения цикла.
    pub fn waker(&self) -> Waker {
        waker(&self.wake)
    }

    /// Отправитель сообщений приложению.
    pub fn sender(&self) -> Sender<A::Msg> {
        self.sender.clone()
    }

    /// Двигает виртуальное время на `d` и проводит все наступившие кадры,
    /// пробуждения и фоновую работу. Реального ожидания нет.
    pub fn advance(&mut self, d: Duration) {
        let end = self.clock + d;
        // Проснулись по сроку и ещё не знаем, была ли работа.
        let mut deadline_wake = false;
        for _ in 0..MAX_ITERATIONS {
            let now = self.now();
            let bg_before = self.driver.stats().background_runs;
            if self.posted.swap(false, Ordering::AcqRel) {
                self.driver.on_wake(now);
            }
            let (next, _cmds) = self.driver.about_to_wait(now);
            let ran_background = self.driver.stats().background_runs != bg_before;
            match next {
                Next::Paint => {
                    deadline_wake = false;
                    let input = self.raw_input();
                    // Вывод кадра тесту не нужен.
                    if let Some(mut out) = self.driver.frame(input, now) {
                        out.output.textures_delta.clear();
                        // Кадр стенда считается нарисованным: инвариант
                        // `frames == presents + unchanged + skipped`.
                        let stats = self.driver.stats_mut();
                        stats.presents += 1;
                        stats.drawn = true;
                    }
                }
                Next::PaintHidden => {
                    deadline_wake = false;
                    let input = self.raw_input();
                    // Кадр скрытого окна, как у хоста: UI построен, на экран
                    // ничего не выводится (снимок — захват без поверхности).
                    if let Some(mut out) = self.driver.frame(input, now) {
                        out.output.textures_delta.clear();
                        let stats = self.driver.stats_mut();
                        stats.skipped += 1;
                        stats.drawn = false;
                    }
                }
                Next::Sleep(deadline) => {
                    // Пробуждение, отправленное самим приложением во время
                    // прохода, обрабатываем сразу, а не при следующем advance.
                    if self.posted.load(Ordering::Acquire) {
                        deadline_wake = false;
                        continue;
                    }
                    if deadline_wake && !ran_background {
                        self.timer_wakes += 1;
                    }
                    match deadline.map(|t| t.saturating_duration_since(self.base)) {
                        Some(t) if t <= end => {
                            self.set_clock(t.max(self.clock));
                            deadline_wake = true;
                        }
                        _ => {
                            self.set_clock(end);
                            self.sync();
                            return;
                        }
                    }
                }
            }
        }
        panic!("Harness::advance: цикл не завершился за {MAX_ITERATIONS} проходов");
    }

    fn raw_input(&mut self) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(self.clock.as_secs_f64()),
            predicted_dt: self.driver.pacer().predicted_dt().as_secs_f32(),
            events: std::mem::take(&mut self.events),
            ..self.driver.window_input()
        }
    }

    /// Виртуальные native-сведения меняются независимо от UI, как у winit.
    fn update_window_state(&mut self, focused: Option<bool>, minimized: Option<bool>) {
        if let Some(focused) = focused {
            self.driver.state_mut().focused = focused;
        }
        let mut input = self.driver.window_input();
        let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        info.inner_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN));
        info.native_pixels_per_point = Some(1.0);
        if let Some(minimized) = minimized {
            info.minimized = Some(minimized);
        }
        self.driver.update_window_input(&input);
    }

    /// Ввод пользователя: следующий кадр получит `events`.
    pub fn input(&mut self, events: Vec<egui::Event>) {
        self.events.extend(events);
        let now = self.now();
        self.driver.request_frame(FrameCause::Input, now);
        self.sync();
    }

    /// Подменяет сведения о GPU, которые видят `frame.gpu()` и
    /// `WindowCtl::gpu()` (по умолчанию `GpuInfo::default()`). Действует со
    /// следующего кадра или фонового прохода; значение можно менять в любой
    /// момент, как это делает хост при пересоздании устройства. Собрать значение:
    /// [`GpuInfo::for_test`].
    pub fn set_gpu_info(&mut self, info: GpuInfo) {
        self.driver.state_mut().gpu = info;
    }

    /// Фокус окна получен или потерян.
    pub fn set_focused(&mut self, v: bool) {
        let now = self.now();
        self.update_window_state(Some(v), None);
        self.driver.pacer().set_focused(v, now);
        self.driver.request_frame(FrameCause::Focus, now);
        self.sync();
    }

    /// Сворачивает окно (`true`, как `Resized(0, 0)`) или снимает свёртку.
    pub fn minimize(&mut self, v: bool) {
        let now = self.now();
        self.update_window_state(None, Some(v));
        self.driver.pacer().set_minimized(v, now);
        self.sync();
    }

    /// Сворачивание так, как его видит Windows: потеря фокуса, затем
    /// `Resized(0, 0)`.
    pub fn minimize_like_windows(&mut self) {
        self.set_focused(false);
        self.minimize(true);
    }

    /// Восстановление окна с тем же размером: `Resized(тот же)` и
    /// `Focused(true)` дают ровно один кадр.
    pub fn restore_same_size(&mut self) {
        let now = self.now();
        self.update_window_state(Some(true), Some(false));
        self.driver.pacer().set_minimized(false, now);
        self.driver.pacer().set_focused(true, now);
        self.driver.request_frame(FrameCause::Show, now);
        self.sync();
    }

    /// Изменение тома, как если бы его прислала система: `on_volume` получит
    /// его на ближайшем проходе (`advance`), раньше кадра, фона и сообщений.
    /// Каждое изменение доставляется отдельно, в порядке вызовов.
    pub fn volume_change(&mut self, change: VolumeChange) {
        self.driver.push_volume(change);
        self.sync();
    }

    /// Запрос закрытия окна; возвращает решение приложения.
    pub fn close(&mut self) -> CloseDecision {
        let r = match self.driver.close_requested() {
            CloseOutcome::Close => CloseDecision::Close,
            CloseOutcome::Pending(_) => CloseDecision::Pending,
        };
        self.sync();
        r
    }

    /// Минимальный интервал между кадрами при текущем присутствии.
    pub fn floor(&self) -> Duration {
        self.driver.pacer_ref().floor()
    }

    /// Сколько кадров нарисовано.
    pub fn frames(&self) -> u64 {
        self.view.frames
    }

    /// Счётчики хоста: снимок, обновляемый после каждой операции `Harness`
    /// (`advance`, `input`, …); результат прошлого вызова с тех пор не меняется.
    pub fn stats(&self) -> &HostStats {
        &self.view
    }

    /// Приложение.
    pub fn app(&self) -> &A {
        self.driver.app().expect("приложение создано в create")
    }

    /// Текст паники, отравившей хост, если она была.
    pub fn poisoned(&self) -> Option<&str> {
        self.driver.poisoned()
    }
}
