//! Область изменения кадра для программного рендерера.

use crate::memo::{FrameKey, has_callback, shape_eq};
use egui::Rect;
use egui::emath::TSTransform;
use egui::epaint::{ClippedShape, Shape, TessellationOptions};

/// Снимок именно сохранённой текстуры, без backoff памяти пропуска кадров.
#[derive(Default)]
pub(crate) struct DamageMemo {
    shapes: Vec<ClippedShape>,
    key: Option<FrameKey>,
}

impl DamageMemo {
    pub fn invalidate(&mut self) {
        self.key = None;
    }
    pub fn record(&mut self, shapes: &[ClippedShape], key: FrameKey) {
        self.shapes.clear();
        self.shapes.extend_from_slice(shapes);
        self.key = Some(key);
    }
    /// Физические x/y/width/height. Любое сомнение означает весь кадр.
    pub fn region(&self, shapes: &[ClippedShape], key: FrameKey, textures: bool) -> [u32; 4] {
        let full = [0, 0, key.size[0], key.size[1]];
        if self.key != Some(key)
            || textures
            || self.shapes.len() != shapes.len()
            || key.tessellation != TessellationOptions::default()
            || !key.pixels_per_point.is_finite()
            || key.pixels_per_point <= 0.0
            || self
                .shapes
                .iter()
                .chain(shapes)
                .any(|s| has_callback(&s.shape))
        {
            return full;
        }
        let mut bounds = Rect::NOTHING;
        for (old, new) in self.shapes.iter().zip(shapes) {
            let transform = new.transform_after_tessellation;
            if old.clip_rect != new.clip_rect || old.transform_after_tessellation != transform {
                return full;
            }
            let Some(changed) = changed_bounds(&old.shape, &new.shape) else {
                return full;
            };
            // Границы — в координатах фигуры; clip_rect уже в целевых.
            let changed = if transform == TSTransform::IDENTITY || !changed.is_positive() {
                changed
            } else {
                transform * changed
            };
            if changed.is_positive() {
                // Два физических пикселя: feathering, округление и край scissor.
                bounds = bounds.union(
                    changed
                        .expand(2.0 / key.pixels_per_point)
                        .intersect(new.clip_rect),
                );
            }
        }
        if !bounds.is_positive() {
            return full;
        }
        let p = key.pixels_per_point;
        let x = (bounds.min.x * p).floor().clamp(0.0, key.size[0] as f32) as u32;
        let y = (bounds.min.y * p).floor().clamp(0.0, key.size[1] as f32) as u32;
        let right = (bounds.max.x * p).ceil().clamp(0.0, key.size[0] as f32) as u32;
        let bottom = (bounds.max.y * p).ceil().clamp(0.0, key.size[1] as f32) as u32;
        if right <= x || bottom <= y {
            return full;
        }
        [x, y, right - x, bottom - y]
    }
}

fn changed_bounds(old: &Shape, new: &Shape) -> Option<Rect> {
    if shape_eq(old, new) {
        return Some(Rect::NOTHING);
    }
    // visual_bounding_rect текста не включает отдельный underline TextShape.
    if [old, new]
        .iter()
        .any(|s| matches!(s, Shape::Text(t) if !t.underline.is_empty()))
    {
        return None;
    }
    if let (Shape::Vec(a), Shape::Vec(b)) = (old, new) {
        if a.len() != b.len() {
            return None;
        }
        let mut result = Rect::NOTHING;
        for (a, b) in a.iter().zip(b) {
            result = result.union(changed_bounds(a, b)?);
        }
        return Some(result);
    }
    let mut result = Rect::NOTHING;
    for shape in [old, new] {
        let bounds = shape.visual_bounding_rect();
        if bounds == Rect::NOTHING {
            continue;
        }
        if !bounds.is_finite() {
            return None;
        }
        result = result.union(bounds);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memo::FrameKey;
    use egui::epaint::{ClippedShape, Shape, TessellationOptions};
    use egui::{Color32, Rect, pos2, vec2};

    fn key() -> FrameKey {
        FrameKey {
            pixels_per_point: 1.0,
            size: [800, 600],
            clear: Color32::BLACK,
            tessellation: TessellationOptions::default(),
        }
    }
    fn rect(x: f32) -> ClippedShape {
        ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::rect_filled(
                Rect::from_min_size(pos2(x, 10.0), vec2(20.0, 20.0)),
                0,
                Color32::WHITE,
            ),
        }
    }
    #[test]
    fn movement_clears_old_and_paints_new_bounds() {
        let mut d = DamageMemo::default();
        d.record(&[rect(10.0)], key());
        assert_eq!(d.region(&[rect(50.0)], key(), false), [8, 8, 64, 24]);
    }
    #[test]
    fn invalidation_texture_and_key_changes_are_full() {
        let mut d = DamageMemo::default();
        assert_eq!(d.region(&[rect(10.0)], key(), false), [0, 0, 800, 600]);
        d.record(&[rect(10.0)], key());
        assert_eq!(d.region(&[rect(50.0)], key(), true), [0, 0, 800, 600]);
        let mut changed = key();
        changed.clear = Color32::RED;
        assert_eq!(d.region(&[rect(50.0)], changed, false), [0, 0, 800, 600]);
        d.invalidate();
        assert_eq!(d.region(&[rect(50.0)], key(), false), [0, 0, 800, 600]);
    }
    #[test]
    fn changed_count_and_callbacks_are_full() {
        let mut d = DamageMemo::default();
        d.record(&[rect(10.0)], key());
        assert_eq!(d.region(&[], key(), false), [0, 0, 800, 600]);
        let callback = ClippedShape {
            transform_after_tessellation: TSTransform::IDENTITY,
            clip_rect: Rect::EVERYTHING,
            shape: Shape::Callback(egui::epaint::PaintCallback {
                rect: Rect::EVERYTHING,
                callback: std::sync::Arc::new(()),
            }),
        };
        assert_eq!(d.region(&[callback], key(), false), [0, 0, 800, 600]);
    }
    #[test]
    fn nested_shapes_and_physical_rounding() {
        let mut d = DamageMemo::default();
        let mut k = key();
        k.pixels_per_point = 1.5;
        let mut old = rect(10.0);
        old.shape = Shape::Vec(vec![rect(10.0).shape]);
        let mut new = old.clone();
        new.shape = Shape::Vec(vec![rect(50.0).shape]);
        d.record(&[old], k);
        assert_eq!(d.region(&[new], k, false), [13, 13, 94, 34]);
    }

    #[test]
    fn debug_tessellation_and_nonfinite_bounds_are_full() {
        let mut d = DamageMemo::default();
        let mut k = key();
        k.tessellation.debug_paint_clip_rects = true;
        d.record(&[rect(10.0)], k);
        assert_eq!(d.region(&[rect(50.0)], k, false), [0, 0, 800, 600]);
        d.record(&[rect(10.0)], key());
        let mut invalid = rect(10.0);
        invalid.shape = Shape::circle_filled(pos2(f32::INFINITY, 0.0), 10.0, Color32::WHITE);
        assert_eq!(d.region(&[invalid], key(), false), [0, 0, 800, 600]);
    }

    #[test]
    fn transform_after_tessellation_maps_damage_and_its_change_is_full() {
        let t = TSTransform::new(vec2(100.0, 0.0), 2.0);
        let with = |x| ClippedShape {
            transform_after_tessellation: t,
            ..rect(x)
        };
        let mut d = DamageMemo::default();
        d.record(&[with(10.0)], key());
        // Фигура 10..30 → 50..70 в своих координатах; ×2 и +100 по x.
        assert_eq!(d.region(&[with(50.0)], key(), false), [118, 18, 124, 44]);
        d.record(&[rect(10.0)], key());
        assert_eq!(d.region(&[with(10.0)], key(), false), [0, 0, 800, 600]);
    }

    #[test]
    fn clip_change_is_full_and_damage_stays_inside_surface() {
        let mut d = DamageMemo::default();
        d.record(&[rect(10.0)], key());
        let mut clipped = rect(50.0);
        clipped.clip_rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(55.0, 50.0));
        assert_eq!(d.region(&[clipped], key(), false), [0, 0, 800, 600]);
        d.record(&[rect(-10.0)], key());
        assert_eq!(d.region(&[rect(790.0)], key(), false), [0, 8, 800, 24]);
    }
}
