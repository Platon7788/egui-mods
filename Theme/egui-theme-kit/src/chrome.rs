//! Безрамочный chrome приложения: заголовок с перетаскиванием, двойным
//! кликом на разворот и кнопками свернуть/развернуть/закрыть.
//!
//! **Это пресет, а не обязательный слой.** Тема — данные (цвета и метрики),
//! chrome — поведение и платформа: `with_decorations(false)`,
//! `ViewportCommand::StartDrag`, зоны ресайза. Кому нужны только цвета,
//! фичу `chrome` не включает и ничего лишнего не тянет.
//!
//! ```no_run
//! # use egui_theme_kit::chrome;
//! let opts = eframe::NativeOptions {
//!     viewport: chrome::viewport(egui::ViewportBuilder::default()).with_inner_size([1280.0, 800.0]),
//!     ..Default::default()
//! };
//! ```
//! А в кадре:
//! ```no_run
//! # use egui_theme_kit::chrome::{self, TitleBar};
//! # fn frame(ui: &mut egui::Ui, pack: &egui_theme_kit::ThemePack) {
//! let r = chrome::title_bar(ui, &pack.palette, &TitleBar::new("VectRE"));
//! if r.close_clicked { /* спросить о несохранённом */ }
//! # }
//! ```

use std::borrow::Cow;

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, ViewportCommand, vec2,
};
use egui_mods_core::sanitize::non_negative_or;
use egui_theme::ThemePalette;

/// Высота полосы заголовка по умолчанию (px).
pub const TITLE_BAR_HEIGHT: f32 = 32.0;
/// Размер кнопки в заголовке.
const BUTTON_SIZE: Vec2 = Vec2::new(44.0, 28.0);

/// Доступные имена действий кнопок. По умолчанию — статические строки без
/// аллокаций; приложение может заменить их для своего языка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleBarLabels {
    pub minimize: Cow<'static, str>,
    pub maximize: Cow<'static, str>,
    pub restore: Cow<'static, str>,
    pub close: Cow<'static, str>,
}

impl Default for TitleBarLabels {
    fn default() -> Self {
        Self {
            minimize: "Minimize".into(),
            maximize: "Maximize".into(),
            restore: "Restore".into(),
            close: "Close".into(),
        }
    }
}

fn sane_height(height: f32) -> f32 {
    non_negative_or(height, TITLE_BAR_HEIGHT).clamp(16.0, 4096.0)
}

/// Настроить `ViewportBuilder` под безрамочное окно.
///
/// Только окно: тема применяется отдельно (`pack.apply(ctx)`), чтобы можно
/// было сменить её в рантайме, не пересоздавая viewport.
#[must_use]
pub fn viewport(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    builder.with_decorations(false).with_resizable(true)
}

/// Что показывать в заголовке.
#[derive(Clone, Debug)]
pub struct TitleBar {
    pub title: String,
    /// Высота полосы: 16..=4096, NaN/±∞ → стандартные 32 точки.
    pub height: f32,
    pub minimize: bool,
    pub maximize: bool,
    pub close: bool,
    /// Двойной клик по полосе разворачивает окно.
    pub double_click_maximizes: bool,
    /// Рисовать разделительную линию снизу.
    pub separator: bool,
    /// Имена кнопок для accessibility и подсказок.
    pub labels: TitleBarLabels,
}

impl TitleBar {
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            height: TITLE_BAR_HEIGHT,
            minimize: true,
            maximize: true,
            close: true,
            double_click_maximizes: true,
            separator: true,
            labels: TitleBarLabels::default(),
        }
    }

    /// Только заголовок без кнопок (например, для диалогового окна).
    #[must_use]
    pub fn plain(title: impl Into<String>) -> Self {
        Self {
            minimize: false,
            maximize: false,
            close: false,
            ..Self::new(title)
        }
    }

    #[must_use]
    pub fn height(mut self, h: f32) -> Self {
        self.height = sane_height(h);
        self
    }
}

/// Что сделал пользователь в заголовке за кадр.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TitleBarResponse {
    /// Нажата «закрыть» — решение за приложением (несохранённое и т. п.).
    pub close_clicked: bool,
    pub minimize_clicked: bool,
    /// Разворот переключён (команда уже отправлена).
    pub maximize_toggled: bool,
    /// Полосу тянут — окно уже переезжает.
    pub dragging: bool,
}

/// Нарисовать полосу заголовка в текущей позиции `ui`.
///
/// Перетаскивание и разворот выполняются сразу (`ViewportCommand`), закрытие
/// — только сообщается: приложение решает само.
pub fn title_bar(ui: &mut Ui, p: &ThemePalette, spec: &TitleBar) -> TitleBarResponse {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, sane_height(spec.height)),
        Sense::click_and_drag(),
    );
    let mut out = TitleBarResponse::default();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.surface.to_color32());
    if spec.separator {
        painter.hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, p.hair.to_color32()),
        );
    }

    // Кнопки справа налево: закрыть, развернуть, свернуть.
    let mut x = rect.right();
    let mut buttons_left = rect.right();
    let maximized = ui.ctx().input(|i| i.viewport().maximized).unwrap_or(false);
    if spec.close {
        let r = button_rect(rect, &mut x);
        if icon_button(
            ui,
            r,
            Id::new("chrome_close"),
            p,
            Icon::Close,
            p.danger.to_color32(),
            &spec.labels.close,
        )
        .clicked()
        {
            out.close_clicked = true;
        }
        buttons_left = r.left();
    }
    if spec.maximize {
        let r = button_rect(rect, &mut x);
        let icon = if maximized {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let label = if maximized {
            &spec.labels.restore
        } else {
            &spec.labels.maximize
        };
        if icon_button(
            ui,
            r,
            Id::new("chrome_max"),
            p,
            icon,
            p.ink.to_color32(),
            label,
        )
        .clicked()
        {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            out.maximize_toggled = true;
        }
        buttons_left = r.left();
    }
    if spec.minimize {
        let r = button_rect(rect, &mut x);
        if icon_button(
            ui,
            r,
            Id::new("chrome_min"),
            p,
            Icon::Minimize,
            p.ink.to_color32(),
            &spec.labels.minimize,
        )
        .clicked()
        {
            ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
            out.minimize_clicked = true;
        }
        buttons_left = r.left();
    }

    // Заголовок — слева, обрезан по кнопкам.
    if !spec.title.is_empty() {
        let text_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 12.0, rect.top()),
            Pos2::new((buttons_left - 8.0).max(rect.left() + 12.0), rect.bottom()),
        );
        ui.painter_at(text_rect).text(
            Pos2::new(text_rect.left(), text_rect.center().y),
            Align2::LEFT_CENTER,
            &spec.title,
            FontId::proportional(13.0),
            p.ink.to_color32(),
        );
    }

    // Перетаскивание — только по пустому месту полосы.
    let on_buttons = ui
        .input(|i| i.pointer.interact_pos())
        .is_some_and(|q| q.x >= buttons_left);
    if !on_buttons {
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        out.dragging = resp.dragged();
        if spec.double_click_maximizes && resp.double_clicked() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            out.maximize_toggled = true;
        }
    }
    out
}

/// Следующий прямоугольник кнопки справа налево.
fn button_rect(bar: Rect, x: &mut f32) -> Rect {
    let w = BUTTON_SIZE.x.min(bar.width() / 4.0);
    let h = BUTTON_SIZE.y.min(bar.height());
    let right = *x;
    *x -= w;
    Rect::from_min_max(
        Pos2::new(right - w, bar.center().y - h * 0.5),
        Pos2::new(right, bar.center().y + h * 0.5),
    )
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Icon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    p: &ThemePalette,
    icon: Icon,
    color: Color32,
    label: &str,
) -> Response {
    let mut resp = ui.interact(rect, id, Sense::click());
    egui_mods_core::input::filter_button_activation(ui, &mut resp);
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let painter = ui.painter_at(rect);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        let bg = if icon == Icon::Close {
            let danger = p.danger.to_color32();
            Color32::from_rgba_unmultiplied(danger.r(), danger.g(), danger.b(), 40)
        } else if p.is_dark {
            Color32::from_white_alpha(18)
        } else {
            Color32::from_black_alpha(14)
        };
        painter.rect_filled(rect, CornerRadius::same(2), bg);
    }
    // Клавиатурный фокус: рамка акцента 1 px ровно по кнопке (Inside, тот же
    // радиус) — ничего не выходит за `rect`.
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, p.accent.to_color32()),
            StrokeKind::Inside,
        );
    }
    let c = rect.center();
    let s = 5.0;
    let stroke = Stroke::new(1.2, color);
    match icon {
        Icon::Minimize => {
            painter.hline(c.x - s..=c.x + s, c.y + 4.0, stroke);
        }
        Icon::Maximize => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::splat(s * 2.0)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        Icon::Restore => {
            painter.rect_stroke(
                Rect::from_center_size(c + vec2(-1.5, 1.5), Vec2::splat(s * 1.8)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_center_size(c + vec2(1.5, -1.5), Vec2::splat(s * 1.8)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        Icon::Close => {
            painter.line_segment([c + vec2(-s, -s), c + vec2(s, s)], stroke);
            painter.line_segment([c + vec2(s, -s), c + vec2(-s, s)], stroke);
        }
    }
    resp.on_hover_text(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> ThemePalette {
        ThemePalette {
            ground: egui_theme::Rgba8::rgb(0x20, 0x20, 0x20),
            surface: egui_theme::Rgba8::rgb(0x30, 0x30, 0x30),
            well: egui_theme::Rgba8::rgb(0x1A, 0x1A, 0x1A),
            hair: egui_theme::Rgba8::rgb(0x48, 0x48, 0x48),
            ink: egui_theme::Rgba8::rgb(0xC0, 0xC0, 0xC0),
            ink_dim: egui_theme::Rgba8::rgb(0xA8, 0xA8, 0xA8),
            muted: egui_theme::Rgba8::rgb(0x78, 0x78, 0x78),
            accent: egui_theme::Rgba8::rgb(0x47, 0x6B, 0xA2),
            selection_ink: egui_theme::Rgba8::rgb(0xE0, 0xE8, 0xF4),
            cta: egui_theme::Rgba8::rgb(0x47, 0x6B, 0xA2),
            cta_ink: egui_theme::Rgba8::rgb(0xF0, 0xF0, 0xF0),
            ok: egui_theme::Rgba8::rgb(0x6B, 0xB8, 0x8A),
            warn: egui_theme::Rgba8::rgb(0xC8, 0xA8, 0x50),
            danger: egui_theme::Rgba8::rgb(0xC0, 0x60, 0x58),
            corner: 2.0,
            is_dark: true,
        }
    }

    fn run(
        events: Vec<egui::Event>,
        spec: &TitleBar,
    ) -> (
        TitleBarResponse,
        Vec<egui::ViewportCommand>,
        Vec<egui::Shape>,
    ) {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        // egui считает взаимодействие по прямоугольникам ПРОШЛОГО кадра —
        // прогреваем с той же геометрией, иначе клик не попадёт.
        let warm = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                title_bar(ui, &palette(), spec);
            },
        );
        warm.drop_without_applying_deltas();
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut out_resp = TitleBarResponse::default();
        let out = ctx.run_ui(input, |ui| {
            out_resp = title_bar(ui, &palette(), spec);
        });
        let cmds: Vec<egui::ViewportCommand> = out
            .viewport_output
            .values()
            .flat_map(|v| v.commands.clone())
            .collect();
        let mut shapes = Vec::new();
        fn flat(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|x| flat(x, out)),
                other => out.push(other.clone()),
            }
        }
        for cs in &out.shapes {
            flat(&cs.shape, &mut shapes);
        }
        out.drop_without_applying_deltas();
        (out_resp, cmds, shapes)
    }

    fn click(pos: Pos2) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn viewport_is_borderless_but_resizable() {
        let b = viewport(egui::ViewportBuilder::default());
        assert_eq!(b.decorations, Some(false));
        assert_eq!(b.resizable, Some(true));
    }

    #[test]
    fn close_is_reported_not_executed() {
        let spec = TitleBar::new("Заголовок");
        // Кнопка закрытия — самая правая.
        let (resp, cmds, _) = run(click(Pos2::new(800.0 - 20.0, 14.0)), &spec);
        assert!(resp.close_clicked, "клик по крестику не пойман");
        assert!(
            !cmds.iter().any(|c| matches!(c, ViewportCommand::Close)),
            "закрытие должно оставаться решением приложения"
        );
    }

    #[test]
    fn maximize_and_minimize_send_commands() {
        let spec = TitleBar::new("t");
        let (resp, cmds, _) = run(click(Pos2::new(800.0 - 64.0, 14.0)), &spec);
        assert!(resp.maximize_toggled);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ViewportCommand::Maximized(true)))
        );
        let (resp, cmds, _) = run(click(Pos2::new(800.0 - 108.0, 14.0)), &spec);
        assert!(resp.minimize_clicked);
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ViewportCommand::Minimized(true)))
        );
    }

    /// Несколько кадров подряд: egui замечает начало перетаскивания только
    /// на кадре ПОСЛЕ нажатия.
    fn run_frames(frames: Vec<Vec<egui::Event>>, spec: &TitleBar) -> Vec<egui::ViewportCommand> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut cmds = Vec::new();
        for events in frames {
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    title_bar(ui, &palette(), spec);
                },
            );
            cmds.extend(
                out.viewport_output
                    .values()
                    .flat_map(|v| v.commands.clone()),
            );
            out.drop_without_applying_deltas();
        }
        cmds
    }

    #[test]
    fn drag_on_empty_space_moves_window_but_not_on_buttons() {
        let spec = TitleBar::new("t");
        let drag = |x: f32| {
            vec![
                vec![],
                vec![
                    egui::Event::PointerMoved(Pos2::new(x, 14.0)),
                    egui::Event::PointerButton {
                        pos: Pos2::new(x, 14.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![egui::Event::PointerMoved(Pos2::new(x + 40.0, 30.0))],
                vec![egui::Event::PointerMoved(Pos2::new(x + 80.0, 40.0))],
            ]
        };
        let cmds = run_frames(drag(200.0), &spec);
        assert!(
            cmds.iter().any(|c| matches!(c, ViewportCommand::StartDrag)),
            "перетаскивание по пустому месту должно двигать окно"
        );
        let cmds = run_frames(drag(800.0 - 20.0), &spec);
        assert!(
            !cmds.iter().any(|c| matches!(c, ViewportCommand::StartDrag)),
            "перетаскивание с кнопки не должно двигать окно"
        );
    }

    #[test]
    fn plain_bar_has_no_buttons_and_draws_title() {
        let spec = TitleBar::plain("Диалог");
        let (resp, cmds, shapes) = run(click(Pos2::new(800.0 - 20.0, 14.0)), &spec);
        assert_eq!(resp, TitleBarResponse::default());
        assert!(cmds.is_empty());
        let has_title = shapes
            .iter()
            .any(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == "Диалог"));
        assert!(has_title, "заголовок не нарисован");
    }
}
