//! Превью содержимого вкладки при наведении: публичные типы и чистая
//! геометрия (масштаб, размещение). Сама отрисовка — в
//! `widget/preview_impl.rs`.
//!
//! Идея: содержимое неактивной вкладки рисуется «как есть» (тем же
//! колбэком, что и тело) в отдельном слое [`egui::Order::Tooltip`], а слой
//! уменьшается через `Context::set_transform_layer`. Это не текстура:
//! векторные фигуры масштабируются при сборке кадра, поэтому превью
//! «живое» и не требует render-to-texture (непереносимо между бэкендами).

use egui::{Pos2, Rect, Vec2};
use egui_mods_core::sanitize::clamp_or;

use crate::types::TabId;

/// Тег `UiStack` слоя превью: вложенный `TabControl` по нему понимает, что
/// рисуется внутри превью, и отключает у себя hover / превью / drag.
pub const PREVIEW_TAG: &str = "egui_tabs.preview";

/// Контекст вызова колбэка содержимого.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ContentCtx {
    /// Вкладка, чьё содержимое рисуется.
    pub tab: TabId,
    /// `true` — рисуется превью: Ui выключен (`disable`), ввод не
    /// доходит, но «сырые» `ui.input()`-хоткеи в содержимом `disable` не
    /// блокирует — проверяйте этот флаг. Хорошее место для дешёвой /
    /// read-only отрисовки.
    pub preview: bool,
    /// Масштаб отрисовки (`1.0` для тела).
    pub scale: f32,
    /// Размер области содержимого в логических точках (до масштаба).
    pub content_size: Vec2,
}

/// Как часто перерисовывать содержимое превью.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PreviewMode {
    /// Каждый кадр (анимации видны вживую; кадр перерисовывается всегда).
    Live,
    /// Не чаще [`PreviewConfig::fps`] раз в секунду; между тиками
    /// переигрываются закэшированные фигуры.
    #[default]
    Throttled,
    /// Один раз при показе; дальше — только кэш.
    Snapshot,
}

/// Настройки превью ([`crate::TabControlConfig::preview`]).
///
/// Числа проверяются каждый кадр: NaN / ∞ / отрицательные заменяются
/// значениями по умолчанию или зажимаются в разумные пределы.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PreviewConfig {
    /// Задержка наведения до показа, с.
    pub delay_secs: f32,
    /// Максимальный размер уменьшенного содержимого (без рамки), px.
    pub max_size: Vec2,
    /// Верхний предел масштаба.
    pub max_scale: f32,
    /// Нижний предел масштаба (ниже ~0.3 текст становится нечитаемым).
    pub min_scale: f32,
    /// Режим перерисовки.
    pub mode: PreviewMode,
    /// Частота перерисовки для [`PreviewMode::Throttled`].
    pub fps: f32,
    /// Длительность проявления, с (`0` — сразу).
    pub fade_secs: f32,
    /// Зазор между лентой и рамкой превью, px.
    pub gap: f32,
}

impl Default for PreviewConfig {
    fn default() -> Self {
        Self {
            delay_secs: 0.5,
            max_size: Vec2::new(370.0, 250.0),
            max_scale: 0.5,
            min_scale: 0.2,
            mode: PreviewMode::Throttled,
            fps: 10.0,
            fade_secs: 0.12,
            gap: 6.0,
        }
    }
}

/// Конечное `v` в `lo..=hi`, иначе умолчание (`sanitize::clamp_or`).
fn fin(v: f32, default: f32, lo: f32, hi: f32) -> f32 {
    clamp_or(v, lo, hi, default)
}

impl PreviewConfig {
    /// Копия с проверенными числами.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let d = Self::default();
        let max_scale = fin(self.max_scale, d.max_scale, 0.05, 1.0);
        Self {
            delay_secs: fin(self.delay_secs, d.delay_secs, 0.0, 60.0),
            max_size: Vec2::new(
                fin(self.max_size.x, d.max_size.x, 16.0, 4096.0),
                fin(self.max_size.y, d.max_size.y, 16.0, 4096.0),
            ),
            max_scale,
            min_scale: fin(self.min_scale, d.min_scale, 0.05, 1.0).min(max_scale),
            mode: self.mode,
            fps: fin(self.fps, d.fps, 1.0, 240.0),
            fade_secs: fin(self.fade_secs, d.fade_secs, 0.0, 5.0),
            gap: fin(self.gap, d.gap, 0.0, 256.0),
        }
    }

    /// Масштаб для содержимого размера `content`:
    /// `min(max_size / content, max_scale)`, не меньше `min_scale`.
    #[must_use]
    pub fn scale_for(&self, content: Vec2) -> f32 {
        let cw = content.x.max(1.0);
        let ch = content.y.max(1.0);
        (self.max_size.x / cw)
            .min(self.max_size.y / ch)
            .min(self.max_scale)
            .max(self.min_scale)
    }
}

/// Отступ рамки превью от краёв экрана.
pub(crate) const SCREEN_MARGIN: f32 = 8.0;

/// Прямоугольник рамки превью размера `frame` у вкладки `tab`: под лентой
/// `strip`, по левому краю трапеции, с зазором `gap`; зажат в `screen` с
/// отступом; если снизу не помещается — над лентой.
pub(crate) fn place_frame(frame: Vec2, tab: Rect, strip: Rect, screen: Rect, gap: f32) -> Rect {
    let m = SCREEN_MARGIN;
    let x_max = (screen.right() - m - frame.x).max(screen.left() + m);
    let x = tab.left().clamp(screen.left() + m, x_max);
    let below = strip.bottom() + gap;
    let y = if below + frame.y <= screen.bottom() - m {
        below
    } else {
        let above = strip.top() - gap - frame.y;
        if above >= screen.top() + m {
            above
        } else {
            // Не влезает ни снизу, ни сверху — прижимаем к низу экрана.
            (screen.bottom() - m - frame.y).max(screen.top() + m)
        }
    };
    Rect::from_min_size(Pos2::new(x, y), frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_orders_scales_and_rejects_nan() {
        let c = PreviewConfig {
            delay_secs: f32::NAN,
            max_scale: 0.3,
            min_scale: 0.9,
            fps: -5.0,
            max_size: Vec2::new(f32::INFINITY, -1.0),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(c.delay_secs, 0.5);
        assert!(c.min_scale <= c.max_scale);
        assert!(c.fps >= 1.0);
        assert!(c.max_size.x.is_finite() && c.max_size.y >= 16.0);
    }

    #[test]
    fn scale_respects_box_and_limits() {
        let c = PreviewConfig::default();
        // 1000×500 в коробку 370×250: min(0.37, 0.5, 0.5) = 0.37.
        assert!((c.scale_for(Vec2::new(1000.0, 500.0)) - 0.37).abs() < 1e-4);
        // Маленькое содержимое — не больше max_scale.
        assert_eq!(c.scale_for(Vec2::new(100.0, 100.0)), 0.5);
        // Огромное — не меньше min_scale.
        assert_eq!(c.scale_for(Vec2::new(1e5, 1e5)), 0.2);
    }

    #[test]
    fn frame_flips_above_strip_when_no_room_below() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let strip = Rect::from_min_max(Pos2::new(0.0, 500.0), Pos2::new(800.0, 527.0));
        let tab = Rect::from_min_max(Pos2::new(780.0, 500.0), Pos2::new(850.0, 524.0));
        let r = place_frame(Vec2::new(200.0, 150.0), tab, strip, screen, 6.0);
        assert!(r.bottom() <= strip.top() - 6.0 + 1e-3, "над лентой: {r:?}");
        assert!(
            r.right() <= 800.0 - SCREEN_MARGIN + 1e-3,
            "в пределах экрана"
        );
    }
}
