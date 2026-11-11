//! Тема: цвета узлов, рёбер, подсветки, миникарты; шрифты.

use egui::{Color32, FontFamily, FontId};
use egui_mods_core::overlay::OverlaySkin;

use crate::graph::{EdgeKind, NodeKind};

/// Акцент, общий для крейтов workspace.
const ACCENT: Color32 = Color32::from_rgb(88, 156, 240);
/// Зелёный «истина / вход».
const GREEN: Color32 = Color32::from_rgb(80, 200, 120);
/// Красный «ложь / выход».
const RED: Color32 = Color32::from_rgb(220, 90, 90);
/// Оранжевый «обратное ребро / цикл».
const ORANGE: Color32 = Color32::from_rgb(240, 170, 60);

/// Цвета и шрифты виджета.
#[derive(Clone, Debug)]
pub struct GraphTheme {
    pub bg: Color32,
    pub grid: Color32,
    pub node_bg: Color32,
    pub node_border: Color32,
    pub node_border_hover: Color32,
    pub header_bg: Color32,
    pub title: Color32,
    pub subtitle: Color32,
    /// Цвет текста по умолчанию (спаны задают свой).
    pub text: Color32,
    pub text_dim: Color32,
    pub line_hover: Color32,
    /// Фон под спанами с активным ключом.
    pub highlight: Color32,
    pub selection: Color32,
    pub selection_glow: Color32,
    pub marquee: Color32,
    pub marquee_fill: Color32,
    pub entry: Color32,
    pub exit: Color32,
    pub block: Color32,
    pub custom: [Color32; 8],
    pub edge_flow: Color32,
    pub edge_true: Color32,
    pub edge_false: Color32,
    /// Цвет обратных рёбер; `None` — цвет по виду ребра.
    pub edge_back: Option<Color32>,
    pub edge_custom: [Color32; 8],
    /// Alpha приглушённых рёбер при `dim_unrelated`.
    pub edge_dim_alpha: u8,
    /// Alpha приглушённых узлов.
    pub node_dim_alpha: u8,
    pub edge_label: Color32,
    pub minimap_bg: Color32,
    pub minimap_border: Color32,
    pub minimap_view: Color32,
    pub overlay_bg: Color32,
    pub overlay_fg: Color32,
    pub focus_ring: Color32,
    /// Скин подсказки узла (`egui-hint`): фон, текст, предупреждение,
    /// рамка. Заполняет мост `egui_theme_kit::widgets::graph_theme` из
    /// `overlay_skin`.
    pub overlay: OverlaySkin,
    /// Семейство для `FontKind::Mono/Bold`.
    pub font_mono: FontFamily,
    /// Семейство для `FontKind::Ui`.
    pub font_ui: FontFamily,
    /// Жирное моноширинное семейство для заголовков/`FontKind::Bold`;
    /// `None` — заголовок рисуется faux-bold (двойная отрисовка).
    pub font_bold: Option<FontFamily>,
    /// Радиус углов узла.
    pub node_radius: f32,
}

impl Default for GraphTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl GraphTheme {
    #[must_use]
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(24, 26, 32),
            grid: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            node_bg: Color32::from_rgb(33, 36, 44),
            node_border: Color32::from_rgb(60, 65, 80),
            node_border_hover: Color32::from_rgb(120, 130, 155),
            header_bg: Color32::from_rgb(42, 46, 56),
            title: Color32::from_rgb(225, 230, 240),
            subtitle: Color32::from_rgb(140, 148, 165),
            text: Color32::from_rgb(210, 215, 225),
            text_dim: Color32::from_rgb(120, 126, 140),
            line_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            highlight: Color32::from_rgba_unmultiplied(88, 156, 240, 70),
            selection: ACCENT,
            selection_glow: Color32::from_rgba_unmultiplied(88, 156, 240, 90),
            marquee: ACCENT,
            marquee_fill: Color32::from_rgba_unmultiplied(88, 156, 240, 30),
            entry: GREEN,
            exit: RED,
            block: ACCENT,
            custom: [
                Color32::from_rgb(190, 140, 240),
                Color32::from_rgb(240, 200, 90),
                Color32::from_rgb(90, 200, 220),
                Color32::from_rgb(240, 130, 180),
                Color32::from_rgb(150, 210, 110),
                Color32::from_rgb(230, 150, 90),
                Color32::from_rgb(140, 160, 240),
                Color32::from_rgb(180, 180, 190),
            ],
            edge_flow: ACCENT,
            edge_true: GREEN,
            edge_false: RED,
            edge_back: Some(ORANGE),
            edge_custom: [
                Color32::from_rgb(190, 140, 240),
                Color32::from_rgb(240, 200, 90),
                Color32::from_rgb(90, 200, 220),
                Color32::from_rgb(240, 130, 180),
                Color32::from_rgb(150, 210, 110),
                Color32::from_rgb(230, 150, 90),
                Color32::from_rgb(140, 160, 240),
                Color32::from_rgb(180, 180, 190),
            ],
            edge_dim_alpha: 60,
            node_dim_alpha: 115,
            edge_label: Color32::from_rgb(200, 205, 215),
            minimap_bg: Color32::from_rgba_unmultiplied(16, 18, 24, 210),
            minimap_border: Color32::from_rgba_unmultiplied(120, 130, 155, 120),
            minimap_view: ACCENT,
            overlay_bg: Color32::from_rgba_unmultiplied(16, 18, 24, 200),
            overlay_fg: Color32::from_rgb(176, 200, 232),
            focus_ring: Color32::from_rgba_unmultiplied(88, 156, 240, 120),
            overlay: OverlaySkin::dark(),
            font_mono: FontFamily::Monospace,
            font_ui: FontFamily::Proportional,
            font_bold: None,
            node_radius: 4.0,
        }
    }

    #[must_use]
    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(246, 247, 250),
            grid: Color32::from_rgba_unmultiplied(0, 0, 0, 20),
            node_bg: Color32::from_rgb(255, 255, 255),
            node_border: Color32::from_rgb(200, 205, 215),
            node_border_hover: Color32::from_rgb(140, 150, 170),
            header_bg: Color32::from_rgb(236, 239, 245),
            title: Color32::from_rgb(30, 34, 44),
            subtitle: Color32::from_rgb(120, 128, 145),
            text: Color32::from_rgb(40, 44, 54),
            text_dim: Color32::from_rgb(140, 146, 160),
            line_hover: Color32::from_rgba_unmultiplied(0, 0, 0, 10),
            highlight: Color32::from_rgba_unmultiplied(60, 120, 220, 60),
            selection: Color32::from_rgb(60, 120, 220),
            selection_glow: Color32::from_rgba_unmultiplied(60, 120, 220, 70),
            marquee: Color32::from_rgb(60, 120, 220),
            marquee_fill: Color32::from_rgba_unmultiplied(60, 120, 220, 25),
            entry: Color32::from_rgb(40, 160, 90),
            exit: Color32::from_rgb(200, 60, 60),
            block: Color32::from_rgb(60, 120, 220),
            custom: [
                Color32::from_rgb(140, 90, 200),
                Color32::from_rgb(200, 150, 30),
                Color32::from_rgb(30, 150, 180),
                Color32::from_rgb(200, 80, 140),
                Color32::from_rgb(90, 160, 60),
                Color32::from_rgb(200, 110, 40),
                Color32::from_rgb(90, 110, 200),
                Color32::from_rgb(120, 120, 130),
            ],
            edge_flow: Color32::from_rgb(60, 120, 220),
            edge_true: Color32::from_rgb(40, 160, 90),
            edge_false: Color32::from_rgb(200, 60, 60),
            edge_back: Some(Color32::from_rgb(210, 140, 30)),
            edge_custom: [
                Color32::from_rgb(140, 90, 200),
                Color32::from_rgb(200, 150, 30),
                Color32::from_rgb(30, 150, 180),
                Color32::from_rgb(200, 80, 140),
                Color32::from_rgb(90, 160, 60),
                Color32::from_rgb(200, 110, 40),
                Color32::from_rgb(90, 110, 200),
                Color32::from_rgb(120, 120, 130),
            ],
            edge_dim_alpha: 60,
            node_dim_alpha: 115,
            edge_label: Color32::from_rgb(60, 64, 74),
            minimap_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 220),
            minimap_border: Color32::from_rgba_unmultiplied(120, 130, 150, 140),
            minimap_view: Color32::from_rgb(60, 120, 220),
            overlay_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 220),
            overlay_fg: Color32::from_rgb(50, 70, 110),
            focus_ring: Color32::from_rgba_unmultiplied(60, 120, 220, 120),
            overlay: OverlaySkin::light(),
            font_mono: FontFamily::Monospace,
            font_ui: FontFamily::Proportional,
            font_bold: None,
            node_radius: 4.0,
        }
    }

    /// Цвет ребра по виду.
    #[must_use]
    pub fn edge_color(&self, kind: EdgeKind) -> Color32 {
        match kind {
            EdgeKind::Flow => self.edge_flow,
            EdgeKind::True => self.edge_true,
            EdgeKind::False => self.edge_false,
            EdgeKind::Custom(i) => self.edge_custom[(i as usize) % 8],
        }
    }

    /// Цвет узла (шапки/полосы/миникарты) по виду.
    #[must_use]
    pub fn node_color(&self, kind: NodeKind) -> Color32 {
        match kind {
            NodeKind::Block => self.block,
            NodeKind::Entry => self.entry,
            NodeKind::Exit => self.exit,
            NodeKind::Custom(i) => self.custom[(i as usize) % 8],
        }
    }

    /// Моноширинный шрифт нужного размера.
    #[must_use]
    pub fn mono(&self, size: f32) -> FontId {
        FontId::new(
            egui_mods_core::sanitize::clamp_or(size, 0.001, 512.0, 12.0),
            self.font_mono.clone(),
        )
    }

    /// UI-шрифт нужного размера.
    #[must_use]
    pub fn ui(&self, size: f32) -> FontId {
        FontId::new(
            egui_mods_core::sanitize::clamp_or(size, 0.001, 512.0, 12.0),
            self.font_ui.clone(),
        )
    }
}
