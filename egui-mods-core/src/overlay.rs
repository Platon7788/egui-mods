//! Единый «скин» оверлеев (подсказки и панели) как чистые данные.
//!
//! Виджетные крейты про темы не знают: потребитель собирает [`OverlaySkin`]
//! (литералом, через [`OverlaySkin::dark`]/[`OverlaySkin::light`],
//! [`OverlaySkin::from_style`] или мост `egui-theme-kit`) и красит им
//! **локальный** стиль дочернего `Ui` ([`OverlaySkin::apply`]), а не глобальный
//! `Context`. Рамка панели — [`OverlaySkin::frame`], размеры —
//! [`OverlayMetrics`].
//!
//! Правило состояний кнопок: наведение — фон [`OverlaySkin::hover_bg`] и
//! акцентный текст, без акцентной заливки и без выхода за прямоугольник
//! (`expansion = 0`); нажатие и фокус клавиатуры (у egui это одно состояние
//! `active`) — фон чуть темнее, акцентный текст и рамка 1 px акцента внутри
//! прямоугольника, без акцентной заливки.
//!
//! ```
//! use egui_mods_core::overlay::OverlaySkin;
//!
//! let skin = OverlaySkin::dark();
//! let mut style = egui::Style::default();
//! skin.apply(&mut style);
//! assert_eq!(style.visuals.window_fill, skin.bg);
//! ```

use egui::epaint::Shadow;
use egui::{Color32, CornerRadius, Frame, Margin, Stroke, Style};

use crate::color::{blend_opaque, mix_toward, with_alpha};
use crate::sanitize::{non_negative_or, positive_or};

/// Цвета, тень и скругление оверлея.
///
/// `Copy`: все поля — значения (цвета, тень, числа), скин передают и
/// захватывают в замыкания стиля без клонов. `Eq`: чисел с плавающей точкой
/// нет (тень epaint — целые), темы с полем скина остаются `Eq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlaySkin {
    /// Фон панели.
    pub bg: Color32,
    /// Основной текст.
    pub fg: Color32,
    /// Вторичный текст.
    pub fg_dim: Color32,
    /// Линия рамки и разделителей (1 px).
    pub border: Color32,
    /// Акцент: текст под курсором и при нажатии, ссылки, каретка.
    pub accent: Color32,
    /// Заливка выделения текста (может быть полупрозрачной).
    pub selection_bg: Color32,
    /// Текст и рамка выделения.
    pub selection_fg: Color32,
    /// Фон полей ввода внутри панели.
    pub field_bg: Color32,
    /// Фон строк и кнопок под курсором: чуть светлее/темнее `bg`, непрозрачный.
    pub hover_bg: Color32,
    /// Предупреждение (текст).
    pub warn: Color32,
    /// Ошибка (текст).
    pub danger: Color32,
    /// Крестик «закрыть».
    pub close: Color32,
    /// Тень панели.
    pub shadow: Shadow,
    /// Радиус скругления рамки (точки).
    pub corner: u8,
    /// Тёмный скин.
    pub is_dark: bool,
}

/// Размеры оверлеев. Числа из публичных полей читаются через
/// [`OverlayMetrics::sanitized`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayMetrics {
    /// Внутренний отступ панели.
    pub padding: f32,
    /// Зазор между панелями стека.
    pub gap: f32,
    /// Наружная ширина карточки (панели ввода) вместе с рамкой.
    pub card_width: f32,
    /// Наружная максимальная ширина подсказки вместе с рамкой.
    pub hint_max_width: f32,
    /// Отступ от края региона.
    pub margin: f32,
}

impl Default for OverlayMetrics {
    fn default() -> Self {
        Self {
            padding: 8.0,
            gap: 6.0,
            card_width: 380.0,
            hint_max_width: 460.0,
            margin: 8.0,
        }
    }
}

impl OverlayMetrics {
    /// Копия с исправленными значениями: отступы — конечные и не меньше
    /// нуля (отрицательное → `0`), ширины — конечные и строго положительные;
    /// `NaN`/`±∞` (и нулевая ширина) → значение по умолчанию.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let d = Self::default();
        Self {
            padding: non_negative_or(self.padding, d.padding),
            gap: non_negative_or(self.gap, d.gap),
            card_width: positive_or(self.card_width, d.card_width),
            hint_max_width: positive_or(self.hint_max_width, d.hint_max_width),
            margin: non_negative_or(self.margin, d.margin),
        }
    }

    /// Ширина содержимого внутри рамки [`OverlaySkin::frame_with`] при
    /// наружной ширине `outer`: минус отступ `padding` и обводка 1 px с
    /// каждой стороны. Не меньше нуля; нефинитное `outer` → `0`.
    ///
    /// ```
    /// use egui_mods_core::overlay::OverlayMetrics;
    ///
    /// let m = OverlayMetrics::default(); // padding 8
    /// assert_eq!(m.content_width(100.0), 100.0 - 2.0 * (8.0 + 1.0));
    /// assert_eq!(m.outer_width(m.content_width(100.0)), 100.0);
    /// ```
    #[must_use]
    pub fn content_width(&self, outer: f32) -> f32 {
        non_negative_or(outer - self.frame_extra(), 0.0)
    }

    /// Наружная ширина панели с содержимым ширины `content` — обратное к
    /// [`OverlayMetrics::content_width`]. Нефинитное или отрицательное
    /// `content` → только рамка.
    #[must_use]
    pub fn outer_width(&self, content: f32) -> f32 {
        non_negative_or(content, 0.0) + self.frame_extra()
    }

    /// Рамка по горизонтали: отступ (целые точки, как у `Margin`) и обводка
    /// 1 px с двух сторон.
    fn frame_extra(&self) -> f32 {
        let pad = self.sanitized().padding.round().clamp(0.0, 127.0);
        2.0 * (pad + 1.0)
    }
}

/// Непрозрачный сдвиг `bg` к светлому полюсу в тёмном скине и к тёмному в
/// светлом на долю `t`.
fn shifted(bg: Color32, is_dark: bool, t: f32) -> Color32 {
    let pole = if is_dark {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    blend_opaque(bg, with_alpha(pole, (t * 255.0).round() as u8))
}

impl OverlaySkin {
    /// Тёмный скин (цвета — прежние умолчания overlay `egui-hex`).
    #[must_use]
    pub fn dark() -> Self {
        let bg = Color32::from_rgb(36, 38, 46);
        Self {
            bg,
            fg: Color32::from_gray(220),
            fg_dim: Color32::from_gray(160),
            border: Color32::from_gray(72),
            accent: Color32::from_rgb(88, 156, 240),
            selection_bg: Color32::from_rgba_unmultiplied(88, 156, 240, 60),
            selection_fg: Color32::from_gray(240),
            field_bg: Color32::from_rgb(26, 28, 34),
            hover_bg: shifted(bg, true, 0.07),
            warn: Color32::from_rgb(240, 170, 60),
            danger: Color32::from_rgb(232, 100, 100),
            close: Color32::from_rgb(220, 90, 90),
            shadow: Shadow {
                offset: [0, 4],
                blur: 12,
                spread: 0,
                color: Color32::from_black_alpha(90),
            },
            corner: 6,
            is_dark: true,
        }
    }

    /// Светлый скин.
    #[must_use]
    pub fn light() -> Self {
        let bg = Color32::from_gray(245);
        Self {
            bg,
            fg: Color32::from_gray(30),
            fg_dim: Color32::from_gray(95),
            border: Color32::from_gray(200),
            accent: Color32::from_rgb(30, 100, 200),
            selection_bg: Color32::from_rgba_unmultiplied(50, 120, 220, 60),
            selection_fg: Color32::from_gray(20),
            field_bg: Color32::WHITE,
            hover_bg: shifted(bg, false, 0.06),
            warn: Color32::from_rgb(160, 90, 0),
            danger: Color32::from_rgb(190, 40, 40),
            close: Color32::from_rgb(190, 40, 40),
            shadow: Shadow {
                offset: [0, 4],
                blur: 12,
                spread: 0,
                color: Color32::from_black_alpha(50),
            },
            corner: 6,
            is_dark: false,
        }
    }

    /// Скин из текущих `Visuals` — для потребителей без темы.
    #[must_use]
    pub fn from_style(style: &Style) -> Self {
        let v = &style.visuals;
        let bg = v.window_fill;
        Self {
            bg,
            fg: v.text_color(),
            fg_dim: v.weak_text_color(),
            border: v.window_stroke.color,
            accent: v.hyperlink_color,
            selection_bg: v.selection.bg_fill,
            selection_fg: v.selection.stroke.color,
            field_bg: v.extreme_bg_color,
            hover_bg: shifted(bg, v.dark_mode, 0.07),
            warn: v.warn_fg_color,
            danger: v.error_fg_color,
            close: v.error_fg_color,
            shadow: v.popup_shadow,
            corner: v.window_corner_radius.nw,
            is_dark: v.dark_mode,
        }
    }

    /// Постоянный `Id` роли: под ним скин лежит в памяти контекста.
    fn ctx_key() -> egui::Id {
        egui::Id::unique("egui-mods-core.overlay-skin")
    }

    /// Кладёт скин в память `Context` (временную: между запусками не
    /// сохраняется). Один скин на `Context` — для всех его вьюпортов.
    ///
    /// Это запасной путь для кода, у которого нет доступа к теме виджета
    /// (хост, внешние оверлеи): виджеты репозитория ctx-скин **неявно не
    /// читают**, их единственный источник — поле `overlay` их темы.
    ///
    /// Не вызывать внутри замыканий `ctx.input(..)`/`ctx.memory(..)`:
    /// доступ к `ctx.data` берёт ту же блокировку контекста повторно.
    pub fn install(ctx: &egui::Context, skin: OverlaySkin) {
        ctx.data_mut(|d| d.insert_temp(Self::ctx_key(), skin));
    }

    /// Убирает скин, положенный [`install`](Self::install). Без установленного
    /// скина ничего не делает.
    pub fn uninstall(ctx: &egui::Context) {
        ctx.data_mut(|d| d.remove::<OverlaySkin>(Self::ctx_key()));
    }

    /// Установленный скин, если есть. Те же ограничения по блокировке, что у
    /// [`install`](Self::install).
    #[must_use]
    pub fn installed(ctx: &egui::Context) -> Option<OverlaySkin> {
        ctx.data(|d| d.get_temp::<OverlaySkin>(Self::ctx_key()))
    }

    /// Установленный скин или [`from_style`](Self::from_style) по текущему
    /// глобальному стилю контекста.
    #[must_use]
    pub fn current(ctx: &egui::Context) -> OverlaySkin {
        Self::installed(ctx).unwrap_or_else(|| Self::from_style(&ctx.global_style()))
    }

    /// Фон нажатой кнопки: `bg`, чуть темнее покоя и наведения.
    fn active_bg(&self) -> Color32 {
        mix_toward(self.bg, Color32::BLACK, 0.12)
    }

    /// Красит **локальный** стиль дочернего `Ui`. Шрифты, `spacing` и
    /// метрики не меняются; повторный вызов ничего не меняет.
    pub fn apply(&self, style: &mut Style) {
        let hover = self.hover_bg;
        let active = self.active_bg();
        let v = &mut style.visuals;
        v.dark_mode = self.is_dark;
        v.override_text_color = None;
        v.weak_text_color = Some(self.fg_dim);
        v.panel_fill = self.bg;
        v.window_fill = self.bg;
        v.window_stroke = Stroke::new(1.0, self.border);
        v.extreme_bg_color = self.field_bg;
        v.text_edit_bg_color = Some(self.field_bg);
        v.faint_bg_color = hover;
        v.code.bg_color = self.field_bg;
        v.hyperlink_color = self.accent;
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.danger;
        v.text_cursor.stroke.color = self.accent;
        v.ime_composition.active_underline_stroke.color = self.accent;
        v.ime_composition.inactive_underline_stroke.color = self.border;
        v.selection.bg_fill = self.selection_bg;
        v.selection.stroke = Stroke::new(1.0, self.selection_fg);
        v.popup_shadow = self.shadow;
        v.window_shadow = self.shadow;
        let radius = CornerRadius::same(self.corner);
        v.window_corner_radius = radius;
        v.menu_corner_radius = radius;

        let w = &mut v.widgets;
        let border = Stroke::new(1.0, self.border);
        for (widget, fg, bg_fill, weak) in [
            (&mut w.noninteractive, self.fg, self.bg, self.bg),
            (&mut w.inactive, self.fg, self.field_bg, self.bg),
            (&mut w.hovered, self.accent, hover, hover),
            (&mut w.active, self.accent, active, active),
            (&mut w.open, self.fg, hover, hover),
        ] {
            widget.fg_stroke = Stroke::new(1.0, fg);
            widget.bg_fill = bg_fill;
            widget.weak_bg_fill = weak;
            widget.bg_stroke = border;
            widget.expansion = 0.0;
        }
        // egui показывает фокус клавиатуры состоянием `active` (как и
        // нажатие): кольцо 1 px акцента, которое `Frame` кнопки рисует
        // внутрь своего прямоугольника.
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
    }

    /// [`apply`](Self::apply) для **меню**: сначала скин, затем штатный
    /// `menu_style` egui. Порядок важен: `apply` ставит рамку `bg_stroke`
    /// всем состояниям, а `menu_style` её снимает у пунктов; в обратном
    /// порядке каждый пункт меню получил бы контур.
    pub fn apply_menu(&self, style: &mut Style) {
        self.apply(style);
        egui::containers::menu::menu_style(style);
    }

    /// Рамка панели с отступами по умолчанию ([`OverlayMetrics::default`]).
    pub fn frame(&self) -> Frame {
        self.frame_with(&OverlayMetrics::default())
    }

    /// Рамка панели с отступами из `metrics`.
    pub fn frame_with(&self, metrics: &OverlayMetrics) -> Frame {
        let pad = metrics.sanitized().padding.round().clamp(0.0, 127.0) as i8;
        Frame::new()
            .fill(self.bg)
            .stroke(Stroke::new(1.0, self.border))
            .shadow(self.shadow)
            .corner_radius(CornerRadius::same(self.corner))
            .inner_margin(Margin::same(pad))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{contrast_ratio, relative_luminance};

    fn all_widgets(style: &Style) -> [&egui::style::WidgetVisuals; 5] {
        let w = &style.visuals.widgets;
        [
            &w.noninteractive,
            &w.inactive,
            &w.hovered,
            &w.active,
            &w.open,
        ]
    }

    #[test]
    fn from_style_dark_and_light() {
        let d = OverlaySkin::from_style(&Style {
            visuals: egui::Visuals::dark(),
            ..Style::default()
        });
        assert!(d.is_dark);
        assert_eq!(d.bg, egui::Visuals::dark().window_fill);
        assert!(contrast_ratio(d.fg, d.bg) >= 4.5);
        let l = OverlaySkin::from_style(&Style {
            visuals: egui::Visuals::light(),
            ..Style::default()
        });
        assert!(!l.is_dark);
        assert!(contrast_ratio(l.fg, l.bg) >= 4.5);
        assert_ne!(d.hover_bg, d.bg);
        assert_ne!(l.hover_bg, l.bg);
    }

    #[test]
    fn apply_keeps_fonts_and_spacing() {
        for skin in [OverlaySkin::dark(), OverlaySkin::light()] {
            let before = Style::default();
            let mut after = before.clone();
            skin.apply(&mut after);
            assert_eq!(before.spacing, after.spacing);
            assert_eq!(before.text_styles, after.text_styles);
            assert_eq!(before.interaction, after.interaction);
        }
    }

    #[test]
    fn apply_menu_leaves_menu_items_without_outline() {
        let mut style = Style::default();
        OverlaySkin::dark().apply_menu(&mut style);
        let w = &style.visuals.widgets;
        assert_eq!(w.inactive.bg_stroke, Stroke::NONE);
        assert_eq!(w.hovered.bg_stroke, Stroke::NONE);
        // Цвет скина при этом применён.
        assert_eq!(w.hovered.fg_stroke.color, OverlaySkin::dark().accent);
    }

    #[test]
    fn apply_state_rules() {
        let skin = OverlaySkin::dark();
        let mut style = Style::default();
        skin.apply(&mut style);
        for w in all_widgets(&style) {
            assert_eq!(w.expansion, 0.0);
        }
        let w = &style.visuals.widgets;
        assert_eq!(w.hovered.weak_bg_fill, skin.hover_bg);
        assert_eq!(w.hovered.fg_stroke.color, skin.accent);
        assert_ne!(w.hovered.bg_fill, skin.accent);
        assert_eq!(w.active.fg_stroke.color, skin.accent);
        assert_ne!(w.active.bg_fill, skin.accent);
        // Фокус клавиатуры (`active`) — рамка 1 px акцента, не заливка.
        assert_eq!(w.active.bg_stroke, Stroke::new(1.0, skin.accent));
        assert_ne!(w.inactive.bg_stroke.color, skin.accent);
        assert!(relative_luminance(w.active.bg_fill) < relative_luminance(skin.bg));
        assert_eq!(w.inactive.fg_stroke.color, skin.fg);
    }

    #[test]
    fn apply_is_idempotent() {
        for skin in [OverlaySkin::dark(), OverlaySkin::light()] {
            let mut once = Style::default();
            skin.apply(&mut once);
            let mut twice = once.clone();
            skin.apply(&mut twice);
            assert_eq!(once, twice);
        }
    }

    #[test]
    fn defaults_have_readable_contrast() {
        for skin in [OverlaySkin::dark(), OverlaySkin::light()] {
            assert!(contrast_ratio(skin.fg, skin.bg) >= 4.5);
            assert!(contrast_ratio(skin.fg_dim, skin.bg) >= 4.5);
            for c in [skin.warn, skin.danger, skin.close, skin.accent] {
                assert!(contrast_ratio(c, skin.bg) >= 3.0);
                assert!(contrast_ratio(c, skin.hover_bg) >= 3.0);
            }
        }
    }

    #[test]
    fn ctx_install_roundtrip_current_and_uninstall() {
        let ctx = egui::Context::default();
        assert_eq!(OverlaySkin::installed(&ctx), None);
        // Без установки `current` — скин из глобального стиля.
        assert_eq!(
            OverlaySkin::current(&ctx),
            OverlaySkin::from_style(&ctx.global_style())
        );
        let mut skin = OverlaySkin::light();
        skin.corner = 3;
        OverlaySkin::install(&ctx, skin);
        assert_eq!(OverlaySkin::installed(&ctx), Some(skin));
        assert_eq!(OverlaySkin::current(&ctx), skin);
        // Повторная установка заменяет.
        OverlaySkin::install(&ctx, OverlaySkin::dark());
        assert_eq!(OverlaySkin::current(&ctx), OverlaySkin::dark());
        OverlaySkin::uninstall(&ctx);
        assert_eq!(OverlaySkin::installed(&ctx), None);
        // Повторное снятие безвредно.
        OverlaySkin::uninstall(&ctx);
    }

    #[test]
    fn ctx_skin_is_per_context() {
        let a = egui::Context::default();
        let b = egui::Context::default();
        OverlaySkin::install(&a, OverlaySkin::light());
        assert_eq!(OverlaySkin::installed(&b), None);
        OverlaySkin::install(&b, OverlaySkin::dark());
        OverlaySkin::uninstall(&a);
        assert_eq!(OverlaySkin::installed(&b), Some(OverlaySkin::dark()));
    }

    #[test]
    fn ctx_skin_does_not_touch_widget_style() {
        // Установка не красит глобальный стиль: виджеты ctx-скин не читают.
        let ctx = egui::Context::default();
        let before = ctx.global_style();
        OverlaySkin::install(&ctx, OverlaySkin::light());
        assert_eq!(*ctx.global_style(), *before);
    }

    #[test]
    fn frame_follows_skin_and_metrics() {
        let skin = OverlaySkin::light();
        let f = skin.frame_with(&OverlayMetrics {
            padding: f32::NAN,
            ..OverlayMetrics::default()
        });
        assert_eq!(f.fill, skin.bg);
        assert_eq!(f.inner_margin, Margin::same(8));
    }

    #[test]
    fn metrics_sanitized() {
        let m = OverlayMetrics {
            padding: -1.0,
            gap: f32::INFINITY,
            card_width: 0.0,
            hint_max_width: f32::NAN,
            margin: 3.0,
        }
        .sanitized();
        let d = OverlayMetrics::default();
        assert_eq!(m.padding, 0.0);
        assert_eq!(m.gap, d.gap);
        assert_eq!(m.card_width, d.card_width);
        assert_eq!(m.hint_max_width, d.hint_max_width);
        assert_eq!(m.margin, 3.0);
    }
}
