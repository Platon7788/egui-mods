//! [`ProfPanel`] — одна строка для типичного случая: состояние, конфиг,
//! тема и (необязательно) свой коллектор: [`LiveCollector`] (приём в своём
//! потоке — для плотной записи) или [`Collector`] (приём в кадре UI).

use egui::{Id, Ui};
use prof_core::{Capture, Collector, LiveCollector};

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

/// Откуда панель берёт историю.
#[derive(Debug)]
enum Source {
    None,
    Sync(Box<Collector>),
    /// Живой коллектор; `bool` — событие перерисовки уже подписано.
    Live(LiveCollector, bool),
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

    /// С собственным коллектором (приём в кадре UI).
    #[must_use]
    pub fn with_collector(mut self, collector: Collector) -> Self {
        self.source = Source::Sync(Box::new(collector));
        self
    }

    /// С собственным [`LiveCollector`]: приём в потоке `prof-ingest`,
    /// кадр UI только читает историю — для плотной записи (миллионы зон в
    /// секунду).
    #[must_use]
    pub fn with_live(mut self, live: LiveCollector) -> Self {
        self.source = Source::Live(live, false);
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
            Source::Sync(c) => Some(&**c),
            _ => None,
        }
    }

    /// Коллектор панели для изменения (удержание, ручная очистка).
    pub fn collector_mut(&mut self) -> Option<&mut Collector> {
        match &mut self.source {
            Source::Sync(c) => Some(&mut **c),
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
    /// данные выбрасываются — память не растёт, история замирает.
    pub fn show(&mut self, ui: &mut Ui) -> ProfEvents {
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
            Source::Sync(collector) => {
                collector.set_paused(paused);
                let _ = collector.update();
                self.config.live = true;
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
            Source::Live(live, subscribed) => {
                live.set_paused(paused);
                self.config.live = true;
                // Перерисовка — по событию «история изменилась» (не чаще
                // `repaint_fps`), без таймера: в простое кадров нет.
                self.config.poll_repaint = false;
                if !*subscribed {
                    let ctx = ui.ctx().clone();
                    let every = std::time::Duration::from_secs_f64(
                        self.config.sanitized().repaint_interval_secs(),
                    );
                    live.set_on_change(Some(std::sync::Arc::new(move || {
                        ctx.request_repaint_after(every);
                    })));
                    *subscribed = true;
                }
                // Блокировка чтения — только на время кадра панели: пока
                // она взята, приём ждёт.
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

/// Запрос управления записью колсайта — в таблицу процесса (панель со
/// своим коллектором показывает этот же процесс).
fn apply_callsite_state(ev: &ProfEvents) {
    if let Some((location, state)) = ev.callsite_state {
        prof_core::set_callsite_state(location, state);
    }
}
