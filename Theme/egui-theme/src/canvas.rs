//! Tileable backdrop canvases (`ThemePack::canvas_png`).
//!
//! A pack ships a seamless PNG; hosts upload it once with
//! [`egui::TextureOptions::LINEAR_REPEAT`] and paint it at **1:1 pixels**, so
//! the cell size stays fixed while the window resizes. Doing that by hand
//! means decoding PNG, choosing texture options and computing UVs in every
//! app — [`Canvas`] does it once.
//!
//! Enabled by the `canvas` feature (pulls `image` with PNG only).

use egui::{Color32, ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions, pos2};

/// Decoded backdrop ready for painting.
#[derive(Clone)]
pub struct Canvas {
    texture: TextureHandle,
    size: [usize; 2],
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvas")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Canvas {
    /// Декодировать PNG и загрузить повторяющуюся текстуру.
    ///
    /// `name` — диагностическая метка, не ключ кэша: каждый вызов создаёт
    /// отдельную текстуру. Размеры ограничены текущим backend max_texture_side
    /// до декодирования пикселей; невалидный/слишком большой PNG возвращает Err.
    pub fn load(ctx: &Context, name: impl Into<String>, png: &[u8]) -> Result<Self, String> {
        let max_side = ctx.input(|input| input.max_texture_side);
        let image = decode_png_limited(png, Some(max_side))?;
        let size = image.resolution();
        let texture = ctx.load_texture(name, image, TextureOptions::LINEAR_REPEAT);
        Ok(Self { texture, size })
    }

    /// Load the pack's backdrop; `None` when the pack ships no canvas.
    pub fn from_pack(ctx: &Context, pack: &crate::ThemePack) -> Option<Result<Self, String>> {
        pack.canvas_png.map(|png| Self::load(ctx, pack.id, png))
    }

    /// Texture size in pixels.
    #[must_use]
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    pub fn texture(&self) -> &TextureHandle {
        &self.texture
    }

    /// Нарисовать тайл в масштабе 1:1 физических пикселей, учитывая PPP Painter.
    pub fn paint(&self, painter: &Painter, rect: Rect) {
        self.paint_tinted(painter, rect, Color32::WHITE);
    }

    /// Same as [`Canvas::paint`], with a multiply tint (e.g. to fade the
    /// backdrop behind a dialog).
    pub fn paint_tinted(&self, painter: &Painter, rect: Rect, tint: Color32) {
        let uv = self.uv_at_scale(rect, painter.pixels_per_point());
        if !uv.is_positive() {
            return;
        }
        painter.image(self.texture.id(), rect, uv, tint);
    }

    /// UV для тайла 1:1 физических пикселей при заданном положительном PPP.
    ///
    /// Nonfinite rect/extent/scale, неположительные размеры и переполнение
    /// scaled extent дают конечный пустой UV. Paint не публикует такую mesh.
    #[must_use]
    pub fn uv_at_scale(&self, rect: Rect, pixels_per_point: f32) -> Rect {
        let extent = rect.size();
        if !rect.is_finite()
            || !extent.is_finite()
            || !rect.is_positive()
            || !pixels_per_point.is_finite()
            || pixels_per_point <= 0.0
        {
            return Rect::ZERO;
        }
        let pixels = extent * pixels_per_point;
        if !pixels.is_finite() {
            return Rect::ZERO;
        }
        let tw = self.size[0].max(1) as f32;
        let th = self.size[1].max(1) as f32;
        Rect::from_min_max(pos2(0.0, 0.0), pos2(pixels.x / tw, pixels.y / th))
    }
}

/// Decode a PNG into an egui image (RGBA8) with the standard decoder limits.
#[cfg(test)]
pub(crate) fn decode_png(bytes: &[u8]) -> Result<ColorImage, String> {
    decode_png_limited(bytes, None)
}

fn decode_png_limited(bytes: &[u8], max_side: Option<usize>) -> Result<ColorImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("canvas: не распознан формат: {e}"))?;
    if let Some(max_side) = max_side {
        // PNG проверяет strict dimensions после IHDR, до выделения pixel
        // buffer. Стандартный decoder max_alloc сохраняется; это не лимит
        // суммы RGBA + ColorImage + GPU памяти и не обещание whole-process cap.
        let max_side = u32::try_from(max_side).unwrap_or(u32::MAX);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(max_side);
        limits.max_image_height = Some(max_side);
        reader.limits(limits);
    }
    let image = reader
        .decode()
        .map_err(|e| format!("canvas: не декодируется: {e}"))?;
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Валидный PNG 2×2 RGBA (сгенерирован zlib+CRC), для тестов декодера.
    const PNG_2X2: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72,
        0xB6, 0x0D, 0x24, 0x00, 0x00, 0x00, 0x13, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x0C, 0x81, 0x34, 0x88, 0x60, 0x00, 0x00, 0x3F, 0xD2, 0x05, 0xFB,
        0x7F, 0xE6, 0x6A, 0x2B, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60,
        0x82,
    ];

    #[test]
    fn decodes_png_and_reports_size() {
        let img = decode_png(PNG_2X2).expect("валидный PNG");
        assert_eq!(img.resolution(), [2, 2]);
        assert!(decode_png(b"not a png").is_err());
    }

    #[test]
    fn uv_scales_one_to_one() {
        let ctx = Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            let c = Canvas::load(ui.ctx(), "t", PNG_2X2).expect("загрузилась");
            assert_eq!(c.size(), [2, 2]);
            let uv = c.uv_at_scale(
                Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(64.0, 32.0)),
                1.0,
            );
            assert!((uv.max.x - 32.0).abs() < 1e-3, "{uv:?}");
            assert!((uv.max.y - 16.0).abs() < 1e-3);
            // Нулевой прямоугольник не паникует.
            c.paint(ui.painter(), Rect::NOTHING);
        });
        out.drop_without_applying_deltas();
    }

    /// Холсты всех паков по одним правилам: декодируются, непрозрачны и в
    /// среднем совпадают с `ground` — издали холст читается как плоская
    /// панель, и контраст текста на нём тот же, что на `ground`.
    #[test]
    fn every_pack_ships_a_canvas_that_averages_to_ground() {
        let packs = [
            &egui_theme_night_rider::PACK,
            &egui_theme_dark_outlet::PACK,
            &egui_theme_slate_rider::PACK,
            &egui_theme_day_rider::PACK,
        ];
        for pack in packs {
            let png = pack
                .canvas_png
                .unwrap_or_else(|| panic!("{}: нет холста", pack.id));
            let img = decode_png(png).unwrap_or_else(|e| panic!("{}: {e}", pack.id));
            let [w, h] = img.resolution();
            assert!(w >= 4 && h >= 4, "{}: {w}×{h}", pack.id);
            let mut sum = [0u64; 3];
            for px in img.pixels() {
                assert_eq!(px.a(), 255, "{}: холст непрозрачный", pack.id);
                sum[0] += u64::from(px.r());
                sum[1] += u64::from(px.g());
                sum[2] += u64::from(px.b());
            }
            let n = img.pixels().len() as u64;
            let g = pack.palette.ground;
            for (i, want) in [g.0, g.1, g.2].into_iter().enumerate() {
                let mean = (sum[i] / n) as i32;
                assert!(
                    (mean - i32::from(want)).abs() <= 4,
                    "{}: канал {i}: среднее {mean} против ground {want}",
                    pack.id
                );
            }
        }
    }
}
