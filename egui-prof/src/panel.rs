//! [`ProfPanel`] — одна строка для типичного случая: состояние, конфиг,
//! тема и (необязательно) свой [`Collector`].

use egui::{Id, Ui};
use prof_core::{Capture, Collector};

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::widget::prof_view;

/// Панель «под ключ». С коллектором [`ProfPanel::show`] сам сливает
/// профайлер раз в кадр и выполняет запросы паузы и очистки; сохранение и
/// экспорт остаются приложению ([`ProfEvents::save_requested`],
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
    collector: Option<Collector>,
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
            collector: None,
        }
    }

    /// С собственным коллектором.
    #[must_use]
    pub fn with_collector(mut self, collector: Collector) -> Self {
        self.collector = Some(collector);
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

    /// Коллектор панели.
    #[must_use]
    pub fn collector(&self) -> Option<&Collector> {
        self.collector.as_ref()
    }

    /// Коллектор панели для изменения (удержание, ручная очистка).
    pub fn collector_mut(&mut self) -> Option<&mut Collector> {
        self.collector.as_mut()
    }

    /// Слить профайлер (если есть коллектор) и нарисовать панель.
    ///
    /// Пауза панели = `Collector::set_paused(true)`: профайлер продолжает
    /// сливаться, данные выбрасываются — память не растёт, история
    /// замирает.
    pub fn show(&mut self, ui: &mut Ui) -> ProfEvents {
        let Some(collector) = self.collector.as_mut() else {
            let empty = Capture::new();
            return prof_view(
                ui,
                self.id,
                &empty,
                &self.config,
                &self.theme,
                &mut self.state,
            );
        };
        collector.set_paused(self.state.is_paused());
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
        ev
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
