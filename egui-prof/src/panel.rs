//! [`ProfPanel`] — одна строка для типичного случая: состояние, конфиг,
//! тема и (необязательно) свой коллектор: [`LiveCollector`] (приём в своём
//! потоке — для плотной записи) или [`Collector`] (приём в кадре UI).
//!
//! Перерисовка с коллектором — только по событиям, без таймера: у
//! [`LiveCollector`] — «опубликован новый снимок», у [`Collector`] — «есть
//! новые данные» ([`Collector::set_on_data`]: первая запись после того,
//! как `update` слил всё и уснул). В простое кадров нет вовсе — ни при
//! включённой записи, ни при выключенной; хвост после выключения записи
//! (концы открытых зон) и включение записи из кода приходят тем же
//! событием. Записи самого потока UI событий не дают: приложение,
//! профилирующее собственный кадр, иначе крутило бы кадр → зоны → событие
//! → кадр вечно.

use egui::{Context, Id, Ui, ViewportId};
use prof_core::{Capture, Collector, LiveCollector};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::widget::prof_view;

/// Панель «под ключ». С коллектором [`ProfPanel::show`] выполняет запросы
/// паузы и очистки ([`Collector`] ещё и сливает профайлер раз в кадр,
/// [`LiveCollector`] принимает сам в своём потоке); сохранение и экспорт
/// остаются приложению ([`ProfEvents::save_requested`],
/// [`ProfEvents::export_requested`]).
///
/// Несколько панелей над одним профайлером: держите один [`Collector`] в
/// приложении и зовите [`ProfPanel::show_capture`] с его захватом —
/// каждый `Collector` — синк профайлера со своей копией истории, два
/// коллектора получили бы одни и те же данные и держали их дважды.
#[derive(Debug)]
pub struct ProfPanel {
    /// Состояние вида.
    pub state: ProfState,
    /// Настройки.
    pub config: ProfConfig,
    /// Тема.
    pub theme: ProfTheme,
    id: Id,
    source: Source,
}

/// Откуда панель берёт историю. `Option<Arc<Repaint>>` — событийная
/// перерисовка (`None` — ещё не подписана: подписка — в первом кадре,
/// где известны контекст, вьюпорт и поток UI).
#[derive(Debug)]
enum Source {
    None,
    Sync(Box<Collector>, Option<Arc<Repaint>>),
    Live(LiveCollector, Option<Arc<Repaint>>),
}

/// Заказ кадра по событию коллектора (из чужого потока): не чаще
/// `repaint_fps`, во вьюпорт панели, не на паузе. Панель обновляет поля
/// каждый кадр — смена частоты, вьюпорта и паузы действует сразу.
struct Repaint {
    ctx: Context,
    every_ns: AtomicU64,
    paused: AtomicBool,
    viewport: Mutex<ViewportId>,
}

impl std::fmt::Debug for Repaint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repaint")
            .field("every_ns", &self.every_ns)
            .field("paused", &self.paused)
            .finish_non_exhaustive()
    }
}

impl Repaint {
    /// Подписка первого кадра.
    fn new(ui: &Ui) -> Arc<Self> {
        Arc::new(Self {
            ctx: ui.ctx().clone(),
            every_ns: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            viewport: Mutex::new(ui.ctx().viewport_id()),
        })
    }

    /// Свежие настройки кадра.
    fn update(&self, ui: &Ui, config: &ProfConfig, paused: bool) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let every_ns = (config.sanitized().repaint_interval_secs() * 1e9) as u64;
        self.every_ns.store(every_ns, Ordering::Relaxed);
        self.paused.store(paused, Ordering::Relaxed);
        *self.viewport.lock().unwrap_or_else(PoisonError::into_inner) = ui.ctx().viewport_id();
    }

    /// Событие коллектора: заказать кадр вьюпорту панели (не корневому —
    /// панель может жить в дочернем окне).
    fn request(&self) {
        if self.paused.load(Ordering::Relaxed) {
            return;
        }
        let every = Duration::from_nanos(self.every_ns.load(Ordering::Relaxed));
        let viewport = *self.viewport.lock().unwrap_or_else(PoisonError::into_inner);
        self.ctx.request_repaint_after_for(every, viewport);
    }

    /// Обработчик для коллектора.
    fn hook(self: &Arc<Self>) -> Arc<dyn Fn() + Send + Sync> {
        let me = Arc::clone(self);
        Arc::new(move || me.request())
    }
}

impl ProfPanel {
    /// Панель без коллектора (захват передаётся в
    /// [`ProfPanel::show_capture`]).
    #[must_use]
    pub fn new(id: Id) -> Self {
        Self {
            state: ProfState::new(),
            config: ProfConfig::default(),
            theme: ProfTheme::default(),
            id,
            source: Source::None,
        }
    }

    /// С собственным коллектором (приём в кадре UI). Перерисовка — по
    /// событию «есть новые данные» ([`Collector::set_on_data`]), без
    /// опроса: панель подписывается в первом кадре (обработчик коллектора
    /// заменяется) и выключает [`ProfConfig::poll_repaint`].
    #[must_use]
    pub fn with_collector(mut self, collector: Collector) -> Self {
        self.source = Source::Sync(Box::new(collector), None);
        self
    }

    /// С собственным [`LiveCollector`]: приём в потоке `prof-ingest`,
    /// кадр UI только читает историю — для плотной записи (миллионы зон в
    /// секунду). Перерисовка — по событию «история изменилась»
    /// (обработчик `on_change` заменяется), без опроса.
    #[must_use]
    pub fn with_live(mut self, live: LiveCollector) -> Self {
        self.source = Source::Live(live, None);
        self
    }

    /// С символизацией стеков: имена функций, `файл:строка` и встроенные
    /// функции вместо `модуль+смещение` ([`crate::ProfState::set_symbols`]).
    /// Символы приходят событием из потока `prof-symbols` — панель
    /// перерисовывается по нему, без опроса.
    #[must_use]
    pub fn with_symbols(mut self, symbols: Arc<crate::ProfSymbols>) -> Self {
        self.state.set_symbols(Some(symbols));
        self
    }

    /// С темой.
    #[must_use]
    pub fn with_theme(mut self, theme: ProfTheme) -> Self {
        self.theme = theme;
        self
    }

    /// Id панели.
    #[must_use]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Коллектор панели (если задан [`ProfPanel::with_collector`]).
    #[must_use]
    pub fn collector(&self) -> Option<&Collector> {
        match &self.source {
            Source::Sync(c, _) => Some(&**c),
            _ => None,
        }
    }

    /// Коллектор панели для изменения (удержание, ручная очистка).
    pub fn collector_mut(&mut self) -> Option<&mut Collector> {
        match &mut self.source {
            Source::Sync(c, _) => Some(&mut **c),
            _ => None,
        }
    }

    /// Живой коллектор панели (если задан [`ProfPanel::with_live`]).
    #[must_use]
    pub fn live(&self) -> Option<&LiveCollector> {
        match &self.source {
            Source::Live(l, _) => Some(l),
            _ => None,
        }
    }

    /// Нарисовать панель (с [`Collector`] — сперва слить профайлер).
    ///
    /// Пауза панели — пауза коллектора: профайлер продолжает сливаться,
    /// данные выбрасываются — память не растёт, история замирает; событий
    /// перерисовки на паузе нет.
    pub fn show(&mut self, ui: &mut Ui) -> ProfEvents {
        // Слив коллектора, подписка и кадр панели — работа профайлера, не
        // программы: их выделения в учёт памяти не пишутся.
        let _quiet = prof_core::mem::quiet();
        let paused = self.state.is_paused();
        match &mut self.source {
            Source::None => {
                let empty = Capture::new();
                prof_view(
                    ui,
                    self.id,
                    &empty,
                    &self.config,
                    &self.theme,
                    &mut self.state,
                )
            }
            Source::Sync(collector, repaint) => {
                collector.set_paused(paused);
                // Подписка — до `update`: он засыпает, только если есть кого
                // будить.
                subscribe(repaint, ui, &self.config, paused, |hook, ui_thread| {
                    collector.set_ignore_thread(Some(ui_thread));
                    collector.set_on_data(Some(hook));
                });
                let _ = collector.update();
                self.config.live = true;
                self.config.poll_repaint = false;
                let ev = prof_view(
                    ui,
                    self.id,
                    collector.capture(),
                    &self.config,
                    &self.theme,
                    &mut self.state,
                );
                if let Some(paused) = ev.pause_requested {
                    collector.set_paused(paused);
                }
                if ev.clear_requested {
                    collector.clear();
                }
                apply_callsite_state(&ev);
                ev
            }
            Source::Live(live, repaint) => {
                live.set_paused(paused);
                self.config.live = true;
                self.config.poll_repaint = false;
                subscribe(repaint, ui, &self.config, paused, |hook, ui_thread| {
                    live.set_ignore_thread(Some(ui_thread));
                    live.set_on_change(Some(hook));
                });
                // Снимок истории (`Arc`): приём его не ждёт и не блокирует.
                let ev = {
                    let capture = live.read();
                    prof_view(
                        ui,
                        self.id,
                        &capture,
                        &self.config,
                        &self.theme,
                        &mut self.state,
                    )
                };
                if let Some(paused) = ev.pause_requested {
                    live.set_paused(paused);
                }
                if ev.clear_requested {
                    live.clear();
                }
                apply_callsite_state(&ev);
                ev
            }
        }
    }

    /// Нарисовать панель над чужим захватом (общий коллектор приложения,
    /// загруженный файл). Запросы паузы/очистки — вызывающему.
    pub fn show_capture(&mut self, ui: &mut Ui, capture: &Capture) -> ProfEvents {
        let _quiet = prof_core::mem::quiet();
        prof_view(
            ui,
            self.id,
            capture,
            &self.config,
            &self.theme,
            &mut self.state,
        )
    }
}

/// Событийная перерисовка: в первом кадре — подписать коллектор
/// (`attach(обработчик, поток UI)`), дальше — обновлять частоту, вьюпорт
/// и паузу.
fn subscribe(
    slot: &mut Option<Arc<Repaint>>,
    ui: &Ui,
    config: &ProfConfig,
    paused: bool,
    attach: impl FnOnce(Arc<dyn Fn() + Send + Sync>, u32),
) {
    let repaint = match slot {
        Some(r) => Arc::clone(r),
        None => {
            let r = Repaint::new(ui);
            // Поток UI — этот (кадр рисуется здесь): его записи событий не
            // дают, иначе самопрофилирование кадра крутило бы кадры вечно.
            attach(r.hook(), prof_core::current_thread_id());
            *slot = Some(Arc::clone(&r));
            r
        }
    };
    repaint.update(ui, config, paused);
}

/// Запрос управления записью колсайта — в таблицу процесса (панель со
/// своим коллектором показывает этот же процесс).
fn apply_callsite_state(ev: &ProfEvents) {
    if let Some((location, state)) = ev.callsite_state {
        prof_core::set_callsite_state(location, state);
    }
}
