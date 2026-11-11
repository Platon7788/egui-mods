//! Задержка наведения для подсказок, которые ведёт вызывающий ([`crate::HintAt`]).

use egui::{Context, Tooltip};
use egui_mods_core::sanitize::non_negative_or;

/// Задержка наведения по ключу: «наведено» определяет вызывающий (ячейка,
/// токен, узел), а не виджет. Ключ — что именно наведено; подсказка готова,
/// когда тот же ключ продержался `delay` секунд.
///
/// - задержка по умолчанию — `style.interaction.tooltip_delay` egui;
/// - смена ключа сразу после показанной подсказки (меньше
///   `style.interaction.tooltip_grace_time` с последней подсказки egui)
///   показывает новую без задержки — как переход между виджетами egui;
/// - пока ждём, просит **одну** отложенную перерисовку
///   (`request_repaint_after`) на остаток задержки; готовая подсказка и
///   «ничего не наведено» перерисовок не просят.
///
/// Владелец — вызывающий (поле его состояния).
///
/// ```
/// use egui_hint::HoverDelay;
///
/// # egui::__run_test_ui(|ui| {
/// let mut delay = HoverDelay::<u64>::new();
/// let hovered_cell: Option<u64> = Some(0x10);
/// if delay.update(ui.ctx(), hovered_cell) {
///     // показать подсказку ячейки (`HintAt`)
/// }
/// # });
/// ```
#[derive(Clone, Debug)]
pub struct HoverDelay<K: PartialEq> {
    /// Наведённый ключ и время, с которого он отсчитывается.
    track: Option<(K, f64)>,
    /// Своя задержка, секунды; `None` — из стиля egui.
    delay: Option<f32>,
}

impl<K: PartialEq> Default for HoverDelay<K> {
    fn default() -> Self {
        Self {
            track: None,
            delay: None,
        }
    }
}

impl<K: PartialEq> HoverDelay<K> {
    /// Задержка из стиля egui (`style.interaction.tooltip_delay`).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Своя задержка в секундах (из конфигурации виджета). Нефинитная или
    /// отрицательная — задержка стиля egui.
    #[must_use]
    pub fn with_delay(mut self, secs: f32) -> Self {
        self.set_delay(secs);
        self
    }

    /// Сменить задержку на месте (см. [`HoverDelay::with_delay`]).
    pub fn set_delay(&mut self, secs: f32) {
        self.delay = (secs.is_finite() && secs >= 0.0).then_some(secs);
    }

    /// Обновить по наведённому ключу этого кадра; `true` — подсказку пора
    /// показывать. `None` — ничего не наведено: отсчёт сброшен.
    pub fn update(&mut self, ctx: &Context, key: Option<K>) -> bool {
        let Some(key) = key else {
            self.track = None;
            return false;
        };
        let now = ctx.input(|i| i.time);
        let style = ctx.global_style();
        let delay = f64::from(non_negative_or(
            self.delay.unwrap_or(style.interaction.tooltip_delay),
            0.0,
        ));
        let grace = f64::from(non_negative_or(style.interaction.tooltip_grace_time, 0.0));
        let since = match &self.track {
            Some((k, since)) if *k == key => *since,
            _ => {
                // Только что показывали подсказку — следующая без задержки.
                let recent = f64::from(Tooltip::seconds_since_last_tooltip(ctx)) < grace;
                let since = if recent { now - delay } else { now };
                self.track = Some((key, since));
                since
            }
        };
        let left = delay - non_negative_or(now - since, 0.0);
        if left > 0.0 {
            ctx.request_repaint_after_secs(left as f32);
            return false;
        }
        true
    }

    /// Сбросить отсчёт (нажатие, перетаскивание, открытая панель).
    pub fn reset(&mut self) {
        self.track = None;
    }

    /// Наведённый ключ, если отсчёт идёт или подсказка готова.
    pub fn key(&self) -> Option<&K> {
        self.track.as_ref().map(|(k, _)| k)
    }
}
