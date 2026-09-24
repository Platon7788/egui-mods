//! Вывод кадра без дельт текстур и запросы к нему.

use std::sync::Arc;
use std::time::Duration;

use egui::epaint::{ClippedShape, PathShape, RectShape};
use egui::{
    Color32, CursorIcon, FullOutput, Galley, OrderedViewportIdMap, OutputCommand, PlatformOutput,
    Pos2, Rect, Shape, ViewportId, ViewportOutput,
};

/// Всё, что egui вернул за кадр, кроме `textures_delta` (сброшены в
/// [`crate::run_frame`]).
///
/// Поля открыты: тест может забрать `platform_output` целиком
/// (`std::mem::take`) или смотреть в `shapes` напрямую.
#[derive(Clone, Default)]
pub struct FrameOutput {
    /// Фигуры кадра с клипом, как их отдаёт egui (`Shape::Vec` не
    /// развёрнуты — см. [`FrameOutput::flat`]).
    pub shapes: Vec<ClippedShape>,
    /// Вывод для платформы: команды (`CopyText`), события, курсор,
    /// AccessKit.
    pub platform_output: PlatformOutput,
    /// Вьюпорты кадра (задержка перерисовки, команды).
    pub viewport_output: OrderedViewportIdMap<ViewportOutput>,
    /// Физических пикселей на точку.
    pub pixels_per_point: f32,
}

/// Текстовая фигура кадра в плоском виде.
#[derive(Clone, Debug)]
pub struct TextHit {
    /// Текст галлеи (`LayoutJob::text`, до обрезки многоточием).
    pub text: String,
    /// Левый верхний угол галлеи на экране.
    pub pos: Pos2,
    /// Клип фигуры.
    pub clip: Rect,
    /// Цвет плейсхолдера (`TextShape::fallback_color`).
    pub color: Color32,
    /// Галлея целиком (размер, `elided`, ряды, `mesh_bounds`).
    pub galley: Arc<Galley>,
}

impl FrameOutput {
    pub(crate) fn from_full(full: FullOutput) -> Self {
        let FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            viewport_output,
        } = full;
        debug_assert!(textures_delta.is_empty(), "run_frame сбрасывает дельты");
        Self {
            shapes,
            platform_output,
            viewport_output,
            pixels_per_point,
        }
    }

    /// Все фигуры с развёрнутыми `Shape::Vec` и клипом каждой, в порядке
    /// отрисовки.
    #[must_use]
    pub fn flat_clipped(&self) -> Vec<(Rect, Shape)> {
        fn walk(clip: Rect, s: &Shape, out: &mut Vec<(Rect, Shape)>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|x| walk(clip, x, out)),
                s => out.push((clip, s.clone())),
            }
        }
        let mut out = Vec::new();
        for cs in &self.shapes {
            walk(cs.clip_rect, &cs.shape, &mut out);
        }
        out
    }

    /// Все фигуры с развёрнутыми `Shape::Vec`, в порядке отрисовки.
    #[must_use]
    pub fn flat(&self) -> Vec<Shape> {
        self.flat_clipped().into_iter().map(|(_, s)| s).collect()
    }

    /// Текстовые фигуры кадра.
    #[must_use]
    pub fn text_hits(&self) -> Vec<TextHit> {
        self.flat_clipped()
            .into_iter()
            .filter_map(|(clip, s)| match s {
                Shape::Text(t) => Some(TextHit {
                    text: t.galley.text().to_owned(),
                    pos: t.pos,
                    clip,
                    color: t.fallback_color,
                    galley: t.galley,
                }),
                _ => None,
            })
            .collect()
    }

    /// Тексты всех галлей кадра.
    #[must_use]
    pub fn texts(&self) -> Vec<String> {
        self.text_hits().into_iter().map(|t| t.text).collect()
    }

    /// Галлеи кадра с позициями.
    #[must_use]
    pub fn galleys(&self) -> Vec<(Pos2, Arc<Galley>)> {
        self.text_hits()
            .into_iter()
            .map(|t| (t.pos, t.galley))
            .collect()
    }

    /// Первая текстовая фигура с текстом ровно `text`.
    #[must_use]
    pub fn find_text(&self, text: &str) -> Option<TextHit> {
        self.text_hits().into_iter().find(|t| t.text == text)
    }

    /// Есть ли текст ровно `text`.
    #[must_use]
    pub fn has_text(&self, text: &str) -> bool {
        self.find_text(text).is_some()
    }

    /// Прямоугольники кадра.
    #[must_use]
    pub fn rects(&self) -> Vec<RectShape> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    /// Прямоугольники с заливкой `fill`.
    #[must_use]
    pub fn rects_with_fill(&self, fill: Color32) -> Vec<RectShape> {
        self.rects()
            .into_iter()
            .filter(|r| r.fill == fill)
            .collect()
    }

    /// Контуры (`Shape::Path`) кадра.
    #[must_use]
    pub fn paths(&self) -> Vec<PathShape> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Path(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// Клипы всех `ClippedShape` кадра (по одному на фигуру верхнего
    /// уровня).
    #[must_use]
    pub fn clip_rects(&self) -> Vec<Rect> {
        self.shapes.iter().map(|cs| cs.clip_rect).collect()
    }

    /// Команды платформы кадра.
    #[must_use]
    pub fn commands(&self) -> &[OutputCommand] {
        &self.platform_output.commands
    }

    /// Текст первой команды `CopyText` кадра.
    #[must_use]
    pub fn copied_text(&self) -> Option<String> {
        self.commands().iter().find_map(|c| match c {
            OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
    }

    /// Курсор, который egui просит показать.
    #[must_use]
    pub fn cursor_icon(&self) -> CursorIcon {
        self.platform_output.cursor_icon
    }

    /// Обновление дерева AccessKit (`None`, пока AccessKit не включён —
    /// [`crate::Rig::with_accesskit`] / `Context::enable_accesskit`).
    #[must_use]
    pub fn accesskit_update(&self) -> Option<&egui::accesskit::TreeUpdate> {
        self.platform_output.accesskit_update.as_ref()
    }

    /// Задержка перерисовки корневого вьюпорта (`Duration::MAX` — egui
    /// перерисовки не просил).
    ///
    /// # Panics
    ///
    /// Если в выводе нет корневого вьюпорта (у `run_ui` он есть всегда).
    #[must_use]
    pub fn repaint_delay(&self) -> Duration {
        self.viewport_output[&ViewportId::ROOT].repaint_delay
    }
}
