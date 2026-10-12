//! Цвета и метрики модалки — [`ModalTheme`].

use egui::{Color32, CornerRadius, FontId, Shadow, Stroke, Visuals};
use egui_mods_core::chrome;
use egui_mods_core::color::{
    AA_TEXT, DARK_INK, LIGHT_INK, best_ink, blend_opaque, contrast_ratio, readable_on,
};

use crate::{ButtonKind, ModalIcon};

/// Вид заголовка карточки.
#[non_exhaustive]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ModalHeader {
    /// Карточка: поля 16/14/10, шрифт [`ModalTheme::title_font`], иконка
    /// [`crate::ModalIcon`], линия под заголовком. Вид «как было».
    #[default]
    Card,
    /// Компактная полоса «как у `egui-window`»: высота и поля из
    /// `egui_mods_core::chrome` (26 points), заливка [`ModalTheme::title_bg`],
    /// линия [`ModalTheme::separator`], шрифт 13.5, крестик того же вида, что у
    /// окна. Скругление карточки — [`ModalTheme::window_corner_radius`].
    Window,
}

/// Тема модалки: всё, чем карточка красится.
///
/// По умолчанию ([`ModalTheme::from_visuals`]) выводится из активных
/// `egui::Visuals` — модалка следует теме приложения без настройки. Для
/// своей палитры заполните поля (или возьмите мост
/// `egui_theme_kit::widgets::modal_theme`) и передайте в
/// [`crate::Modal::theme`].
///
/// Чернила кнопок и глифов иконок не задаются: они выбираются по
/// максимальному контрасту WCAG с заливкой (`egui_mods_core::color`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModalTheme {
    /// Затемнение под карточкой (рисует только верхняя модалка).
    pub backdrop: Color32,
    /// Тень карточки.
    pub shadow: Shadow,
    /// Заливка карточки.
    pub card_fill: Color32,
    /// Обводка карточки.
    pub card_stroke: Stroke,
    /// Скругление карточки.
    pub corner_radius: CornerRadius,
    /// Линия под заголовком.
    pub separator: Color32,
    /// Вид заголовка по умолчанию; переопределяется
    /// [`crate::Modal::window_header`].
    pub header: ModalHeader,
    /// Заливка полосы заголовка при [`ModalHeader::Window`] — как
    /// `WindowTheme::title_bg` у `egui-window`.
    pub title_bg: Color32,
    /// Радиус скругления карточки при [`ModalHeader::Window`] (points) — как
    /// `WindowTheme::corner_radius`; рисуется не больше половины высоты
    /// заголовка (13).
    pub window_corner_radius: u8,
    /// Цвет заголовка.
    pub title_color: Color32,
    /// Шрифт заголовка.
    pub title_font: FontId,
    /// Шрифт подписей кнопок.
    pub button_font: FontId,
    /// Скругление кнопок.
    pub button_corner_radius: CornerRadius,
    /// Заливка обычной кнопки ([`ButtonKind::Default`]).
    pub default_fill: Color32,
    /// Желательный текст обычной кнопки; если на `default_fill` он ниже
    /// 4.5:1, берутся контрастные чернила.
    pub default_ink: Color32,
    /// Заливка основного действия ([`ButtonKind::Primary`]) — акцент.
    pub primary: Color32,
    /// Заливка опасного действия ([`ButtonKind::Danger`]) и иконки
    /// [`ModalIcon::Error`].
    pub danger: Color32,
    /// Иконка [`ModalIcon::Warning`].
    pub warn: Color32,
    /// Иконка [`ModalIcon::Info`].
    pub info: Color32,
    /// Иконка [`ModalIcon::Success`].
    pub success: Color32,
    /// Иконка [`ModalIcon::Question`].
    pub question: Color32,
    /// Крестик закрытия.
    pub close: Color32,
    /// Кольцо клавиатурного фокуса: всегда 1 px внутри формы виджета
    /// (рисуется ширина 1, берётся цвет).
    pub focus_ring: Stroke,
    /// Длительность появления/исчезновения, секунды (`0` — без анимации).
    /// Отрицательное значение → `0`; NaN/±∞ → стандартные `0.12` секунды.
    pub fade_time: f32,
}

/// Цвет крестика по умолчанию — единый по workspace (`egui-window`,
/// `egui-tabs`, `egui-hex`).
pub const CLOSE_RED: Color32 = Color32::from_rgb(220, 90, 90);

impl ModalTheme {
    /// Тема из `egui::Visuals` — поведение модалки «как было»: карточка
    /// цвета окна, акцент — непрозрачная заливка выделения, опасное —
    /// `error_fg_color`, иконки — фиксированные цвета.
    #[must_use]
    pub fn from_visuals(v: &Visuals) -> Self {
        let [r, g, b, _] = v.selection.bg_fill.to_srgba_unmultiplied();
        let hair = v.widgets.noninteractive.bg_stroke.color;
        Self {
            backdrop: Color32::from_black_alpha(140),
            shadow: Shadow {
                offset: [0, 12],
                blur: 32,
                spread: 0,
                color: Color32::from_black_alpha(140),
            },
            card_fill: v.window_fill,
            card_stroke: Stroke::new(1.0, hair),
            corner_radius: CornerRadius::same(10),
            separator: hair,
            header: ModalHeader::Card,
            title_bg: blend_opaque(
                blend_opaque(v.window_fill, Color32::from_white_alpha(14)),
                Color32::from_white_alpha(24),
            ),
            window_corner_radius: chrome::CORNER_RADIUS,
            title_color: v.strong_text_color(),
            title_font: FontId::proportional(15.0),
            button_font: FontId::proportional(12.5),
            button_corner_radius: CornerRadius::same(4),
            default_fill: v.widgets.inactive.weak_bg_fill,
            default_ink: v.widgets.inactive.fg_stroke.color,
            primary: Color32::from_rgb(r, g, b),
            danger: v.error_fg_color,
            warn: Color32::from_rgb(230, 170, 40),
            info: Color32::from_rgb(58, 120, 214),
            success: Color32::from_rgb(60, 175, 100),
            question: Color32::from_rgb(90, 100, 120),
            close: CLOSE_RED,
            focus_ring: Stroke::new(1.0, Color32::from_rgb(r, g, b)),
            fade_time: 0.12,
        }
    }

    /// Цвета кнопки вида `kind` во всех состояниях.
    ///
    /// Чернила — контрастнейшие к заливке покоя (для обычной кнопки —
    /// `default_ink`, если он даёт ≥ 4.5:1). Hover светлее, нажатие темнее,
    /// но только если чернила на них не теряют 4.5:1; иначе сдвиг идёт в
    /// обратную сторону — контраст при наведении не падает.
    #[must_use]
    pub fn button_colors(&self, kind: ButtonKind) -> ButtonColors {
        let (fill, ink) = match kind {
            ButtonKind::Default => (
                self.default_fill,
                readable_on(
                    self.default_fill,
                    self.default_ink,
                    AA_TEXT,
                    DARK_INK,
                    LIGHT_INK,
                ),
            ),
            ButtonKind::Primary => (self.primary, best_ink(self.primary, &[DARK_INK, LIGHT_INK])),
            ButtonKind::Danger => (self.danger, best_ink(self.danger, &[DARK_INK, LIGHT_INK])),
        };
        ButtonColors {
            fill,
            hover: shift_keeping_contrast(fill, ink, Color32::WHITE, 0.10),
            pressed: shift_keeping_contrast(fill, ink, Color32::BLACK, 0.15),
            ink,
            border: fill.lerp_to_gamma(Color32::BLACK, 0.25),
        }
    }

    /// Заливка иконки и цвет её глифа.
    #[must_use]
    pub fn icon_colors(&self, icon: ModalIcon) -> (Color32, Color32) {
        let fill = match icon {
            ModalIcon::Info => self.info,
            ModalIcon::Success => self.success,
            ModalIcon::Warning => self.warn,
            ModalIcon::Error => self.danger,
            ModalIcon::Question => self.question,
        };
        (fill, best_ink(fill, &[DARK_INK, LIGHT_INK]))
    }
}

/// Цвета кнопки по состояниям (см. [`ModalTheme::button_colors`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonColors {
    /// Заливка в покое.
    pub fill: Color32,
    /// Заливка под курсором.
    pub hover: Color32,
    /// Заливка при нажатии.
    pub pressed: Color32,
    /// Текст — один на все состояния.
    pub ink: Color32,
    /// Обводка.
    pub border: Color32,
}

/// Сдвинуть `fill` к `pole` на долю `t`, если чернила `ink` сохраняют на
/// результате контраст (не ниже 4.5:1 или хотя бы исходного); иначе — к
/// противоположному полюсу.
fn shift_keeping_contrast(fill: Color32, ink: Color32, pole: Color32, t: f32) -> Color32 {
    let toward = fill.lerp_to_gamma(pole, t);
    let base = contrast_ratio(ink, fill);
    let got = contrast_ratio(ink, toward);
    if got >= AA_TEXT.min(base) {
        return toward;
    }
    let other = if pole == Color32::WHITE {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    fill.lerp_to_gamma(other, t)
}
