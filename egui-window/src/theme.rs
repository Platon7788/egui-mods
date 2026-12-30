//! Цвета и подписи окна: [`WindowTheme`], [`WindowLabels`] и разрешённая
//! палитра кадра.

use std::borrow::Cow;

use egui::{Color32, Visuals};
use egui_mods_core::color::blend_opaque;

/// Цвета окна. `None` у полей-`Option` — «взять из `egui::Visuals`» (так
/// окно само следует светлой/тёмной теме приложения).
///
/// Передаётся в [`crate::WindowPanel::theme`]; без вызова —
/// [`WindowTheme::DEFAULT`].
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct WindowTheme {
    /// Радиус скругления окна (рамка, тело, заголовок, тень), points.
    /// По умолчанию [`crate::CORNER_RADIUS`]; рисуется не больше половины
    /// высоты заголовка (13 points). Не путать с
    /// [`body_frame_corner_radius`](Self::body_frame_corner_radius).
    pub corner_radius: u8,
    /// Фон тела. `None` — `window_fill`, осветлённый `white_alpha(14)`.
    pub body_bg: Option<Color32>,
    /// Фон opt-in внутренней рамки; None — фон тела.
    pub body_frame_fill: Option<Color32>,
    /// Обводка внутренней рамки; None — 1 point цвета border. Width 0..8.
    pub body_frame_stroke: Option<egui::Stroke>,
    /// Скругление внутренней рамки (логические points).
    pub body_frame_corner_radius: u8,
    /// Зазор рамки от тела, 0..64 points и не больше доступного места.
    pub body_frame_inset: f32,
    /// Добавочный padding к body_margin, 0..64 points, под доступное место.
    pub body_frame_padding: f32,
    /// Фон title bar-а. `None` — фон тела, осветлённый `white_alpha(24)`.
    pub title_bg: Option<Color32>,
    /// Линия между title bar-ом и телом. `None` — фон тела,
    /// затемнённый `black_alpha(80)`.
    pub title_separator: Option<Color32>,
    /// Обводка окна. `None` — `widgets.noninteractive.bg_stroke.color`.
    pub border: Option<Color32>,
    /// Текст заголовка и иконки. `None` — `Visuals::text_color()`.
    pub text: Option<Color32>,
    /// Цвет тени (плотная середина размытого прямоугольника).
    /// Прозрачный — тени нет, как при `.shadow(false)`.
    pub shadow: Color32,
    /// Сдвиг тени, px (`[x, y]`).
    pub shadow_offset: [i8; 2],
    /// Ширина размытия тени, px.
    pub shadow_blur: u8,
    /// Крестик закрытия (единый во всём workspace, см. `egui-tabs`).
    pub close: Color32,
    /// Стрелка сворачивания. `None` — цвет текста.
    pub collapse: Option<Color32>,
    /// Стрелка сворачивания при hover — «активный» зелёный.
    pub collapse_hover: Color32,
    /// Кнопка «во весь экран». `None` — цвет текста.
    pub maximize: Option<Color32>,
    /// Кнопка «во весь экран» при hover.
    pub maximize_hover: Color32,
    /// Рамка клавиатурного фокуса кнопок. `None` —
    /// `visuals.selection.stroke.color`.
    pub focus: Option<Color32>,
    /// Штриховка resize-угла. `None` — цвет текста с альфой 120.
    pub resize_grip: Option<Color32>,
    /// Штриховка resize-угла при hover. `None` — цвет текста.
    pub resize_grip_hover: Option<Color32>,
}

impl WindowTheme {
    /// Вид по умолчанию: поверхности — из `Visuals`, акценты — фиксированные.
    pub const DEFAULT: Self = Self {
        corner_radius: crate::CORNER_RADIUS,
        body_bg: None,
        body_frame_fill: None,
        body_frame_stroke: None,
        body_frame_corner_radius: 4,
        body_frame_inset: 6.0,
        body_frame_padding: 6.0,
        title_bg: None,
        title_separator: None,
        border: None,
        text: None,
        shadow: Color32::from_black_alpha(80),
        shadow_offset: [0, 4],
        shadow_blur: 12,
        close: Color32::from_rgb(220, 90, 90),
        collapse: None,
        collapse_hover: Color32::from_rgb(80, 200, 120),
        maximize: None,
        maximize_hover: Color32::from_rgb(88, 156, 240),
        focus: None,
        resize_grip: None,
        resize_grip_hover: None,
    };
}

impl Default for WindowTheme {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Подписи кнопок заголовка для AccessKit (скринридеры). По умолчанию —
/// по-русски, как в `egui-tabs`.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct WindowLabels {
    /// Кнопка ×.
    pub close: Cow<'static, str>,
    /// Trigger меню действий, когда заголовок слишком узок для всех кнопок.
    pub overflow: Cow<'static, str>,
    /// Кнопка ▾ у развёрнутого окна.
    pub collapse: Cow<'static, str>,
    /// Кнопка ▸ у свёрнутого окна.
    pub expand: Cow<'static, str>,
    /// Кнопка «во весь экран».
    pub maximize: Cow<'static, str>,
    /// Кнопка «вернуть размер» у развёрнутого на весь экран окна.
    pub restore: Cow<'static, str>,
}

impl WindowLabels {
    /// Русские подписи (без аллокаций).
    pub const DEFAULT: Self = Self {
        close: Cow::Borrowed("Закрыть"),
        overflow: Cow::Borrowed("Действия окна"),
        collapse: Cow::Borrowed("Свернуть"),
        expand: Cow::Borrowed("Развернуть"),
        maximize: Cow::Borrowed("Во весь экран"),
        restore: Cow::Borrowed("Восстановить размер"),
    };
    /// Английские подписи (без аллокаций).
    pub const ENGLISH: Self = Self {
        close: Cow::Borrowed("Close"),
        overflow: Cow::Borrowed("Window actions"),
        collapse: Cow::Borrowed("Collapse"),
        expand: Cow::Borrowed("Expand"),
        maximize: Cow::Borrowed("Maximize"),
        restore: Cow::Borrowed("Restore size"),
    };
}

impl Default for WindowLabels {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// [`WindowTheme`] с разрешёнными `None` — то, чем реально рисуется кадр.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub corner_radius: u8,
    pub body_bg: Color32,
    pub title_bg: Color32,
    pub title_separator: Color32,
    pub border: Color32,
    pub text: Color32,
    pub shadow: egui::Shadow,
    pub close: Color32,
    pub collapse: Color32,
    pub collapse_hover: Color32,
    pub maximize: Color32,
    pub maximize_hover: Color32,
    pub focus: Color32,
    pub resize_grip: Color32,
    pub resize_grip_hover: Color32,
}

impl Palette {
    pub fn resolve(t: &WindowTheme, v: &Visuals) -> Self {
        let text = t.text.unwrap_or_else(|| v.text_color());
        let body_bg = t
            .body_bg
            .unwrap_or_else(|| blend_opaque(v.window_fill, Color32::from_white_alpha(14)));
        Self {
            corner_radius: t.corner_radius.min(crate::MAX_CORNER_RADIUS),
            body_bg,
            title_bg: t
                .title_bg
                .unwrap_or_else(|| blend_opaque(body_bg, Color32::from_white_alpha(24))),
            title_separator: t
                .title_separator
                .unwrap_or_else(|| blend_opaque(body_bg, Color32::from_black_alpha(80))),
            border: t.border.unwrap_or(v.widgets.noninteractive.bg_stroke.color),
            text,
            shadow: egui::Shadow {
                offset: t.shadow_offset,
                blur: t.shadow_blur,
                spread: 0,
                color: t.shadow,
            },
            close: t.close,
            collapse: t.collapse.unwrap_or(text),
            collapse_hover: t.collapse_hover,
            maximize: t.maximize.unwrap_or(text),
            maximize_hover: t.maximize_hover,
            focus: t.focus.unwrap_or(v.selection.stroke.color),
            resize_grip: t.resize_grip.unwrap_or_else(|| {
                Color32::from_rgba_unmultiplied(text.r(), text.g(), text.b(), 120)
            }),
            resize_grip_hover: t.resize_grip_hover.unwrap_or(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_labels_have_no_russian() {
        let russian = |s: String| s.chars().any(|c| ('а'..='я').contains(&c));
        assert!(!russian(format!("{:?}", WindowLabels::ENGLISH)));
        assert!(
            russian(format!("{:?}", WindowLabels::DEFAULT)),
            "умолчание — русское"
        );
    }

    #[test]
    fn blend_transparent_over_returns_base() {
        assert_eq!(
            blend_opaque(Color32::RED, Color32::from_black_alpha(0)),
            Color32::RED
        );
    }

    #[test]
    fn blend_full_alpha_over_returns_over_color() {
        assert_eq!(blend_opaque(Color32::RED, Color32::BLUE), Color32::BLUE);
    }

    #[test]
    fn default_theme_keeps_workspace_accents() {
        let t = WindowTheme::default();
        assert_eq!(t.close, Color32::from_rgb(220, 90, 90));
        assert_eq!(t.collapse_hover, Color32::from_rgb(80, 200, 120));
        let p = Palette::resolve(&t, &Visuals::dark());
        assert_eq!(p.shadow.color, t.shadow, "цвет тени — из темы");
        assert!(p.shadow.blur > 0, "тень размыта");
    }
}
