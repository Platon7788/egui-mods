//! Общая статичная шкала и цветные диапазоны текста: один galley, локальный clip.
use crate::paint::{CellHit, draw_cell_with_tooltip, draw_leading_texture};
use crate::{
    AccessLabels, Align, CellKind, CellTextSpan, MeterColors, MeterState, MeterValue, TableTheme,
};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, TextureId, Ui};
use egui_mods_core::text::{elided_job, ink_center_y};

fn rich_job(text: &str, spans: &[CellTextSpan], font: &FontId, width: f32) -> LayoutJob {
    let default = TextFormat {
        font_id: crate::layout::normalized_font(font),
        color: Color32::PLACEHOLDER,
        ..Default::default()
    };
    let mut job = elided_job(String::new(), default.clone(), width.max(0.0));
    let mut end = 0;
    for span in spans {
        let r = &span.range;
        if r.start < end
            || r.start > r.end
            || r.end > text.len()
            || !text.is_char_boundary(r.start)
            || !text.is_char_boundary(r.end)
        {
            continue;
        }
        job.append(&text[end..r.start], 0.0, default.clone());
        let mut format = default.clone();
        format.color = span.color.unwrap_or(Color32::PLACEHOLDER);
        job.append(&text[r.clone()], 0.0, format);
        end = r.end;
    }
    job.append(&text[end..], 0.0, default);
    job
}

/// Renderer ячейки: обычные ячейки делегируются `paint::draw_cell_with_tooltip`,
/// диапазоны применяются только к Text; copy/edit сохраняют каноническую строку.
/// `allow_auto_tooltip = false` заменяет автоматическую подсказку custom UI.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_cell_spans_with_tooltip(
    ui: &Ui,
    painter: &Painter,
    id: Id,
    kind: CellKind,
    text: &str,
    texture: Option<TextureId>,
    x0: f32,
    x1: f32,
    cell_rect: Rect,
    row_h: f32,
    align: Align,
    font: &FontId,
    fg: Color32,
    theme: &TableTheme,
    hovered: bool,
    spans: &[CellTextSpan],
    allow_auto_tooltip: bool,
    access: &AccessLabels,
) -> CellHit {
    if kind != CellKind::Text || spans.is_empty() {
        return draw_cell_with_tooltip(
            ui,
            painter,
            id,
            kind,
            text,
            texture,
            x0,
            x1,
            cell_rect,
            row_h,
            align,
            font,
            fg,
            theme,
            hovered,
            allow_auto_tooltip,
            access,
        );
    }
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(cell_rect));
    let advance = texture.map_or(0.0, |tid| {
        draw_leading_texture(&painter, tid, x0, x1, cell_rect.center().y, row_h)
    });
    let x0 = x0 + advance;
    let g = painter.layout_job(rich_job(text, spans, font, (x1 - x0).max(0.0)));
    let x = match align {
        Align::Left => x0,
        Align::Right => x1 - g.rect.width(),
        Align::Center => (x0 + x1 - g.rect.width()) * 0.5,
    };
    let elided = g.elided;
    painter.galley(Pos2::new(x, cell_rect.center().y - ink_center_y(&g)), g, fg);
    if allow_auto_tooltip && hovered && elided {
        ui.interact(
            cell_rect.intersect(ui.clip_rect()),
            id.with("trunc"),
            Sense::hover(),
        )
        .on_hover_text(text.to_owned());
    }
    CellHit::default()
}
/// Статичная шкала. Неизвестное значение — пунктир, неверное — крест.
/// Глиф заполняет track не более 256 повторений; обе части подписи имеют один galley.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn draw_meter(
    painter: &Painter,
    rect: Rect,
    label: &str,
    value: MeterValue,
    glyph: Option<char>,
    colors: Option<MeterColors>,
    font: &FontId,
    fg: Color32,
    theme: &TableTheme,
) {
    let clip = painter.clip_rect().intersect(rect);
    let painter = painter.with_clip_rect(clip);
    let track = rect.shrink(2.0);
    if !track.is_positive() {
        return;
    }
    let overridden = colors.is_some();
    let mut colors = colors.unwrap_or(MeterColors {
        fill: theme.meter_fill,
        track: theme.meter_track,
        filled_text: theme.meter_filled_text,
        unfilled_text: theme.meter_unfilled_text,
    });
    if !overridden && fg != theme.fg {
        colors.unfilled_text = fg;
        colors.filled_text = fg;
    }
    painter.rect_filled(track, CornerRadius::same(2), colors.track);
    let state = value.normalized();
    let fraction = if let MeterState::Fraction(f) = state {
        f as f32
    } else {
        0.0
    };
    let cut = track.left() + track.width() * fraction;
    let filled = Rect::from_min_max(track.min, Pos2::new(cut, track.bottom()));
    if let Some(ch) = glyph.filter(|c| !c.is_control() && !c.is_whitespace()) {
        let font = crate::layout::normalized_font(font);
        let single = painter.layout_no_wrap(ch.to_string(), font.clone(), Color32::PLACEHOLDER);
        let width = single.rect.width().max(1.0);
        let count = (track.width() / width).ceil().clamp(1.0, 256.0) as usize;
        let text: String = std::iter::repeat_n(ch, count).collect();
        let g = painter.layout_no_wrap(text, font, Color32::PLACEHOLDER);
        let pos = Pos2::new(track.left(), track.center().y - ink_center_y(&g));
        painter
            .with_clip_rect(clip.intersect(track))
            .galley(pos, g.clone(), theme.meter_unknown);
        painter
            .with_clip_rect(clip.intersect(filled))
            .galley(pos, g, colors.fill);
    } else {
        painter.rect_filled(filled, CornerRadius::same(2), colors.fill);
    }
    match state {
        MeterState::Unknown => {
            let mut x = track.left();
            let step = 6.0;
            for _ in 0..256 {
                if x >= track.right() {
                    break;
                }
                painter.line_segment(
                    [
                        Pos2::new(x, track.center().y),
                        Pos2::new((x + 3.0).min(track.right()), track.center().y),
                    ],
                    Stroke::new(1.0, theme.meter_unknown),
                );
                x += step;
            }
        }
        MeterState::Invalid => {
            let c = track.center();
            let d = track.height().min(8.0) * 0.5;
            painter.line_segment(
                [c - egui::vec2(d, d), c + egui::vec2(d, d)],
                Stroke::new(1.0, theme.meter_invalid),
            );
            painter.line_segment(
                [c + egui::vec2(-d, d), c + egui::vec2(d, -d)],
                Stroke::new(1.0, theme.meter_invalid),
            );
        }
        MeterState::Fraction(_) => {}
    }
    let g = painter.layout_job(elided_job(
        label.to_owned(),
        TextFormat {
            font_id: crate::layout::normalized_font(font),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        },
        track.width(),
    ));
    let pos = Pos2::new(
        track.center().x - g.rect.width() * 0.5,
        track.center().y - ink_center_y(&g),
    );
    painter
        .with_clip_rect(clip.intersect(Rect::from_min_max(Pos2::new(cut, track.top()), track.max)))
        .galley(pos, g.clone(), colors.unfilled_text);
    painter
        .with_clip_rect(clip.intersect(filled))
        .galley(pos, g, colors.filled_text);
}

/// Предел длины суффикса состояния шкалы в [`AccessLabels`] (символов).
const MAX_SUFFIX_CHARS: usize = 64;

/// Семантика статичной шкалы: labels ограничены, Unknown и Invalid различаются
/// (подписи по умолчанию — английские, см. [`AccessLabels`]).
#[doc(hidden)]
pub fn meter_widget_info(value: MeterValue, label: &str, enabled: bool) -> egui::WidgetInfo {
    meter_widget_info_with(value, label, enabled, &AccessLabels::EN)
}

/// [`meter_widget_info`] с подписями состояний хоста.
#[doc(hidden)]
pub fn meter_widget_info_with(
    value: MeterValue,
    label: &str,
    enabled: bool,
    access: &AccessLabels,
) -> egui::WidgetInfo {
    let state = value.normalized();
    let suffix = match state {
        MeterState::Unknown => access.meter_unknown,
        MeterState::Invalid => access.meter_invalid,
        MeterState::Fraction(_) => "",
    };
    // Подпись и суффикс ограничены порознь: итог не длиннее 1078 символов.
    let mut label: String = label.chars().take(1014).collect();
    label.extend(suffix.chars().take(MAX_SUFFIX_CHARS));
    let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, enabled, label);
    info.value = match state {
        MeterState::Fraction(v) => Some(v),
        _ => None,
    };
    info
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_unicode_spans_never_drop_text() {
        let text = "Aé🚀e\u{301}Z";
        let spans = [
            CellTextSpan {
                range: 1..2,
                color: Some(Color32::RED),
            },
            CellTextSpan {
                range: 1..3,
                color: Some(Color32::BLUE),
            },
            CellTextSpan {
                range: 0..1,
                color: Some(Color32::GREEN),
            },
            CellTextSpan {
                range: 999..1000,
                color: None,
            },
        ];
        let job = rich_job(text, &spans, &FontId::monospace(13.0), 100.0);
        assert_eq!(job.text, text);
        assert!(
            job.sections
                .iter()
                .all(|s| text.is_char_boundary(s.byte_range.start.into())
                    && text.is_char_boundary(s.byte_range.end.into()))
        );
    }
}
