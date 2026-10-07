//! Ограниченное однострочное представление аннотаций в свободном хвосте.

use crate::state::AuxGalleys;
use crate::theme::ListingTheme;
use crate::types::TagKind;
use crate::widget::{COL_PAD, GUTTER_W, Geometry, RowFlags};
use egui::{Color32, CornerRadius, Pos2, Rect};
use egui_mods_core::text::{elided_job, ink_center_y};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct PaintedAnnotations {
    pub pill: Option<Rect>,
    pub tag: Option<Rect>,
}

/// Ограничиваем работу layout, но исходный текст сохраняем для hover.
pub(crate) fn preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = chars
        .by_ref()
        .take(256)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    painter: &egui::Painter,
    g: &Geometry,
    theme: &ListingTheme,
    row: Rect,
    code_end: f32,
    flags: &RowFlags,
    tag_galley: Option<&Arc<egui::Galley>>,
    aux: &mut AuxGalleys,
) -> PaintedAnnotations {
    let mut result = PaintedAnnotations::default();
    let cy = row.top() + g.row_h * 0.5;
    let left = code_end.max(g.code_x) + 16.0;
    let mut right = row.right() - COL_PAD;
    let clip = row
        .intersect(painter.clip_rect())
        .intersect(Rect::from_min_max(
            Pos2::new(g.code_x, row.top()),
            row.right_bottom(),
        ));
    let p = painter.with_clip_rect(clip);
    if let Some(mark) = &flags.user_mark
        && flags.show_pill
        && !mark.label.is_empty()
        && right - left >= 24.0
    {
        let width = right - left - 12.0;
        let key = width.to_bits();
        let galley = if let Some((_, _, galley)) = aux
            .pills
            .iter()
            .find(|(label, available, _)| label == &mark.label && *available == key)
        {
            galley.clone()
        } else {
            let job = elided_job(
                preview(&mark.label),
                egui::TextFormat {
                    font_id: g.font.clone(),
                    color: Color32::PLACEHOLDER,
                    ..Default::default()
                },
                width,
            );
            let galley = p.layout_job(job);
            if aux.pills.len() >= 64 {
                aux.pills.clear();
            }
            aux.pills.push((mark.label.clone(), key, galley.clone()));
            galley
        };
        let w = (galley.rect.width() + 12.0).min(right - left);
        let h = (g.row_h - 4.0).max(10.0);
        let rect = Rect::from_min_max(
            Pos2::new(right - w, cy - h * 0.5),
            Pos2::new(right, cy + h * 0.5),
        );
        if rect.intersect(clip).is_positive() {
            p.rect_filled(
                rect,
                CornerRadius::same((h * 0.5).clamp(0.0, 255.0) as u8),
                mark.color,
            );
            let mut surface = theme.bg;
            if flags.striped && !flags.sticky {
                surface = surface.blend(theme.block_alt);
            }
            surface = surface.blend(Color32::from_rgba_unmultiplied(
                mark.color.r(),
                mark.color.g(),
                mark.color.b(),
                44,
            ));
            if flags.hovered && !flags.selected {
                surface = surface.blend(theme.hover);
            }
            if flags.cursor {
                surface = surface.blend(theme.cursor_line);
            }
            if flags.selected {
                surface = surface.blend(theme.selection);
            }
            // Для непрозрачного bg учитываем alpha маркера и фоны строки.
            // Прозрачный bg зависит также от внешнего host, которого здесь нет.
            let surface = surface.blend(mark.color);
            let preferred = egui_mods_core::color::contrast_ink(surface);
            let text_color = egui_mods_core::color::readable_on(
                surface,
                preferred,
                egui_mods_core::color::AA_TEXT,
                Color32::BLACK,
                Color32::WHITE,
            );
            p.galley(
                Pos2::new(rect.left() + 6.0, cy - ink_center_y(&galley)),
                galley,
                text_color,
            );
            result.pill = Some(rect.intersect(clip));
            right = rect.left() - 8.0;
        }
    }
    if let (Some(tag), Some(galley)) = (&flags.tag, tag_galley)
        && !tag.text.is_empty()
    {
        let x = right - galley.rect.width();
        if x >= left {
            let color = match tag.kind {
                TagKind::Info => theme.tag,
                TagKind::Boundary => theme.tag_boundary,
                TagKind::Warning => theme.tag_warning,
            };
            let pos = Pos2::new(x, cy - ink_center_y(galley));
            let bounds = galley.rect.translate(pos.to_vec2()).intersect(clip);
            if bounds.is_positive() {
                p.galley(pos, galley.clone(), color);
                result.tag = Some(bounds);
            }
        }
    }
    if result.tag.is_none()
        && let Some(tag) = &flags.tag
        && !tag.text.is_empty()
    {
        // Узкий viewport не теряет доступ к аннотации. Если source уже
        // занял ячейку своей меткой, не рисуем поверх неё второй glyph.
        let center = Pos2::new(g.gutter_x + GUTTER_W - 5.0, cy);
        let gutter_clip = row.intersect(painter.clip_rect());
        if flags.mark.is_none() {
            let color = match tag.kind {
                TagKind::Info => theme.tag,
                TagKind::Boundary => theme.tag_boundary,
                TagKind::Warning => theme.tag_warning,
            };
            painter
                .with_clip_rect(gutter_clip)
                .circle_filled(center, 2.5, color);
        }
        let hover = Rect::from_min_max(
            Pos2::new(center.x - 5.0, row.top()),
            Pos2::new(center.x + 5.0, row.bottom()),
        )
        .intersect(gutter_clip);
        if hover.is_positive() {
            result.tag = Some(hover);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn preview_is_bounded_single_line_and_keeps_original_untouched() {
        let original = "я\n\t界".repeat(1000);
        let rendered = super::preview(&original);
        assert_eq!(rendered.chars().count(), 257);
        assert!(rendered.ends_with('…'));
        assert!(!rendered.chars().any(char::is_control));
        assert!(original.contains('\n'));
        assert_eq!(super::preview("short"), "short");
        assert_eq!(super::preview(&"я".repeat(256)).chars().count(), 256);
    }
}
