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
    /// Decode a PNG and upload it as a repeating texture.
    ///
    /// `name` must be unique per canvas (egui caches textures by name).
    /// Returns a human-readable error when the bytes are not a valid PNG.
    pub fn load(ctx: &Context, name: impl Into<String>, png: &[u8]) -> Result<Self, String> {
        let image = decode_png(png)?;
        let size = image.size;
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

    /// Paint the canvas tiled over `rect` at 1:1 pixels: UVs grow with the
    /// rect, so cells keep their size when the window is resized.
    pub fn paint(&self, painter: &Painter, rect: Rect) {
        self.paint_tinted(painter, rect, Color32::WHITE);
    }

    /// Same as [`Canvas::paint`], with a multiply tint (e.g. to fade the
    /// backdrop behind a dialog).
    pub fn paint_tinted(&self, painter: &Painter, rect: Rect, tint: Color32) {
        if !rect.is_positive() {
            return;
        }
        let uv = self.uv(rect);
        painter.image(self.texture.id(), rect, uv, tint);
    }

    /// UV rect for 1:1 tiling over `rect`.
    #[must_use]
    pub fn uv(&self, rect: Rect) -> Rect {
        let tw = self.size[0].max(1) as f32;
        let th = self.size[1].max(1) as f32;
        Rect::from_min_max(pos2(0.0, 0.0), pos2(rect.width() / tw, rect.height() / th))
    }
}

/// Decode a PNG into an egui image (RGBA8).
pub fn decode_png(bytes: &[u8]) -> Result<ColorImage, String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("canvas: не распознан формат: {e}"))?;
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
        assert_eq!(img.size, [2, 2]);
        assert!(decode_png(b"not a png").is_err());
    }

    #[test]
    fn uv_scales_one_to_one() {
        let ctx = Context::default();
        let out = ctx.run_ui(Default::default(), |ui| {
            let c = Canvas::load(ui.ctx(), "t", PNG_2X2).expect("загрузилась");
            assert_eq!(c.size(), [2, 2]);
            let uv = c.uv(Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(64.0, 32.0)));
            assert!((uv.max.x - 32.0).abs() < 1e-3, "{uv:?}");
            assert!((uv.max.y - 16.0).abs() < 1e-3);
            // Нулевой прямоугольник не паникует.
            c.paint(ui.painter(), Rect::NOTHING);
        });
        out.drop_without_applying_deltas();
    }
}
