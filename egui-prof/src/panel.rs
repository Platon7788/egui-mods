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
//!
//! Скрытая панель ([`ProfPanel::set_visible`]) с [`LiveCollector`]
//! отсоединяет историю от профайлера: история остаётся, но не пишется и
//! не будит ни поток приёма, ни UI.
//!
//! Сохранение, экспорт и база сравнения — в фоне
//! ([`ProfPanel::save_to`], [`ProfPanel::export_chrome_trace`],
//! [`ProfPanel::load_baseline`]; итоги — [`ProfEvents::io`]): приложению
//! остаётся выбрать путь.

use egui::{Context, Id, Ui, ViewportId};
use prof_core::{Capture, Collector, LiveCollector};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::io::{IoOp, IoTicket, ProfIo};
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::widget::prof_view;

/// Панель «под ключ». С коллектором [`ProfPanel::show`] выполняет запросы
/// паузы и очистки ([`Collector`] ещё и сливает профайлер раз в кадр,
/// [`LiveCollector`] принимает сам в своём потоке). Сохранение, экспорт и
/// загрузку базы по запросам ([`ProfEvents::save_requested`],
/// [`ProfEvents::export_requested`], [`ProfEvents::baseline_requested`])
/// делают помощники [`ProfPanel::save_to`],
/// [`ProfPanel::export_chrome_trace`], [`ProfPanel::load_baseline`] —
/// приложению остаётся выбрать путь:
///
/// ```no_run
/// # fn pick() -> Option<std::path::PathBuf> { None }
/// # fn demo(ui: &mut egui::Ui, panel: &mut egui_prof::ProfPanel) {
/// let ev = panel.show(ui);
/// if ev.save_requested && let Some(path) = pick() {
///     let _ = panel.save_to(path); // фоновый поток; итог — в `ev.io` позже
/// }
/// if ev.baseline_requested && let Some(path) = pick() {
///     let _ = panel.load_baseline(path); // загрузится — станет базой сама
/// }
/// for done in &ev.io {
///     if let Some(e) = done.error() {
///         eprintln!("{}: {e}", done.path.display());
///     }
/// }
/// # }
/// ```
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
    io: ProfIo,
    /// Вьюпорт, которому заказывается кадр по готовности `io` (`None` —
    /// панель ещё не рисовалась).
    io_viewport: Option<ViewportId>,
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
            io: ProfIo::new(),
            io_viewport: None,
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

    /// Скрыть (`false`) или показать панель. С [`LiveCollector`] скрытая
    /// панель отсоединяет историю от профайлера
    /// ([`LiveCollector::detach`]): история остаётся (её можно показать,
    /// сохранить), но профайлер в неё не пишет — в режиме «по требованию»
    /// без других синков запись выключается, — а поток приёма и UI не
    /// просыпаются. Показ подключает снова ([`LiveCollector::attach`]);
    /// разрыв помечается в истории осознанно — не потеря и не утечки.
    /// [`ProfPanel::show`] состояние не меняет: скрытая панель, если её
    /// всё же нарисовать, показывает замершую историю с пометкой
    /// «скрыта: не пишется».
    ///
    /// Возвращает, поддерживает ли источник скрытие: без коллектора и с
    /// [`Collector`] (он принимает только в [`ProfPanel::show`] — без
    /// кадров не растёт) — `false`, ничего не делается.
    #[allow(clippy::must_use_candidate)]
    pub fn set_visible(&mut self, visible: bool) -> bool {
        match &self.source {
            Source::Live(live, _) => {
                live.set_attached(visible);
                true
            }
            _ => false,
        }
    }

    /// Панель показана: история подключена к профайлеру (без
    /// [`LiveCollector`] — всегда `true`).
    #[must_use]
    pub fn is_visible(&self) -> bool {
        match &self.source {
            Source::Live(live, _) => live.is_attached(),
            _ => true,
        }
    }

    /// Сохранить историю панели в `.prof` в фоне (снимок — на момент
    /// вызова). Итог — в [`ProfEvents::io`] кадра после завершения (кадр
    /// заказывается событием готовности, без опроса).
    ///
    /// # Errors
    ///
    /// У панели нет своей истории (панель без коллектора: свой захват
    /// сохраняйте через [`ProfIo`]) или поток не создан.
    pub fn save_to(&mut self, path: impl Into<PathBuf>) -> std::io::Result<IoTicket> {
        let capture = self.capture_arc()?;
        self.io.save(capture, path, ())
    }

    /// Экспортировать историю панели в Chrome Trace JSON в фоне (см.
    /// [`ProfPanel::save_to`]).
    ///
    /// # Errors
    ///
    /// Как у [`ProfPanel::save_to`].
    pub fn export_chrome_trace(&mut self, path: impl Into<PathBuf>) -> std::io::Result<IoTicket> {
        let capture = self.capture_arc()?;
        self.io.export_chrome_trace(capture, path, ())
    }

    /// Загрузить `.prof` в фоне и сделать базой сравнения
    /// ([`crate::ProfState::set_baseline`], подпись — путь). Итог (и
    /// ошибка) — в [`ProfEvents::io`].
    ///
    /// # Errors
    ///
    /// Поток не создан.
    pub fn load_baseline(&mut self, path: impl Into<PathBuf>) -> std::io::Result<IoTicket> {
        self.io.load(path, ())
    }

    /// Фоновых операций в работе (сохранение, экспорт, загрузка базы).
    #[must_use]
    pub fn io_busy(&self) -> usize {
        self.io.busy()
    }

    /// Снимок истории панели для фоновой записи.
    fn capture_arc(&self) -> std::io::Result<Arc<Capture>> {
        match &self.source {
            Source::Live(live, _) => Ok(live.read()),
            // Клон дешёв: куски хранилищ общие.
            Source::Sync(c, _) => Ok(Arc::new(c.capture().clone())),
            Source::None => Err(std::io::ErrorKind::NotFound.into()),
        }
    }

    /// Итоги фоновых операций — в события кадра; загруженная база —
    /// сразу в состояние. Кадр по готовности — вьюпорту панели.
    fn finish_io(&mut self, ui: &Ui, ev: &mut ProfEvents) {
        let viewport = ui.ctx().viewport_id();
        if self.io_viewport != Some(viewport) {
            self.io_viewport = Some(viewport);
            self.io.set_repaint(ui.ctx(), viewport);
        }
        for done in self.io.take_done() {
            if done.op == IoOp::Load
                && let Some(capture) = done.capture()
            {
                self.state
                    .set_baseline(Some((Arc::clone(capture), done.path.display().to_string())));
            }
            ev.io.push(done);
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
        let mut ev = match &mut self.source {
            Source::None => {
                self.state.detached = false;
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
                self.state.detached = false;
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
                self.state.detached = !live.is_attached();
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
        };
        self.finish_io(ui, &mut ev);
        ev
    }

    /// Нарисовать панель над чужим захватом (общий коллектор приложения,
    /// загруженный файл). Запросы паузы/очистки — вызывающему; база,
    /// загруженная [`ProfPanel::load_baseline`], применяется.
    pub fn show_capture(&mut self, ui: &mut Ui, capture: &Capture) -> ProfEvents {
        let _quiet = prof_core::mem::quiet();
        self.state.detached = false;
        let mut ev = prof_view(
            ui,
            self.id,
            capture,
            &self.config,
            &self.theme,
            &mut self.state,
        );
        self.finish_io(ui, &mut ev);
        ev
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
