//! Превью содержимого вкладки при наведении и отрисовка тела
//! ([`TabControl::show_with_content`]).
//!
//! Как устроено (egui 0.36):
//! - содержимое рисуется тем же колбэком, что и тело, в отдельном
//!   [`Area`] слоя [`Order::Tooltip`] в **исходных** координатах области
//!   содержимого, а слой уменьшается `Context::set_transform_layer`
//!   (фигуры, клипы и hit-test трансформируются при сборке кадра);
//! - `Area::interactable(false)` убирает слой из hit-test, `ui.disable()`
//!   — из фокуса и колеса; `set_opacity(1)` снимает «серость» disabled;
//! - рамка с тенью — второй, немасштабированный слой; слой содержимого —
//!   его sublayer (всегда над рамкой);
//! - Throttled / Snapshot: фигуры слоя кэшируются и между тиками
//!   переигрываются через `graphics_mut` (они в локальных координатах —
//!   трансформация применяется при сборке кадра).

use egui::{
    Area, Context, Id, LayerId, Order, Rect, Response, Sense, Ui, UiBuilder, UiKind, UiStackInfo,
    Vec2, emath::TSTransform, epaint::ClippedShape, layers::ShapeIdx,
};

use egui_mods_core::sanitize::clamp_or;

use super::TabControl;
use crate::preview::{ContentCtx, PREVIEW_TAG, PreviewConfig, PreviewMode, place_frame};
use crate::response::TabResponse;
use crate::types::{TabId, TabItem};

/// Состояние превью между кадрами.
pub(super) struct PreviewState {
    /// Наведённая вкладка и момент начала наведения.
    hover: Option<(TabId, f64)>,
    /// После нажатия на вкладке превью подавлено, пока курсор её не
    /// покинет.
    suppressed: Option<TabId>,
    /// Решение кадра: вкладка и её прямоугольник на ленте.
    target: Option<(TabId, Rect)>,
    /// Лента кадра (для размещения рамки).
    strip: Rect,
    /// Показанная в прошлом кадре вкладка (переход между вкладками — без
    /// задержки).
    shown: Option<TabId>,
    /// Трансформация слоя выставлена (её нужно снять при скрытии).
    transform_set: bool,
    /// Кэш фигур слоя (Throttled / Snapshot).
    cache: Vec<ClippedShape>,
    cache_valid: bool,
    cache_tab: Option<TabId>,
    cache_rect: Rect,
    cache_atlas: [usize; 2],
    cache_ppp: f32,
    last_render: f64,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            hover: None,
            suppressed: None,
            target: None,
            strip: Rect::NOTHING,
            shown: None,
            transform_set: false,
            cache: Vec::new(),
            cache_valid: false,
            cache_tab: None,
            cache_rect: Rect::NOTHING,
            cache_atlas: [0; 2],
            cache_ppp: 0.0,
            last_render: 0.0,
        }
    }
}

impl PreviewState {
    /// Вкладка удалена: забыть всё, что к ней относится.
    pub(super) fn forget(&mut self, id: TabId) {
        if self.hover.is_some_and(|(h, _)| h == id) {
            self.hover = None;
        }
        if self.suppressed == Some(id) {
            self.suppressed = None;
        }
        if self.target.is_some_and(|(t, _)| t == id) {
            self.target = None;
        }
        if self.cache_tab == Some(id) {
            self.invalidate();
        }
    }

    pub(super) fn reset(&mut self) {
        self.hover = None;
        self.suppressed = None;
        self.target = None;
        self.invalidate();
    }

    fn invalidate(&mut self) {
        self.cache.clear();
        self.cache_valid = false;
        self.cache_tab = None;
    }
}

impl<T: TabItem> TabControl<T> {
    /// Id области содержимого вкладки: тело ([`Self::show_with_content`])
    /// и превью рисуют содержимое под одним и тем же id, поэтому превью
    /// показывает **настоящее** состояние (скролл, раскрытые секции).
    /// Действителен после первого [`Self::show`] (зависит от id родителя).
    ///
    /// Следствие: вкладку нельзя нарисовать дважды за кадр; глобальные
    /// `Id::new(..)` внутри содержимого этим не изолируются.
    #[must_use]
    pub fn content_id(&self, id: TabId) -> Id {
        self.base_id.with(("content", id))
    }

    /// Слой содержимого превью (масштабируемый). Действителен после
    /// первого [`Self::show`].
    #[must_use]
    pub fn preview_layer_id(&self) -> LayerId {
        LayerId::new(Order::Tooltip, self.base_id.with("preview"))
    }

    /// Сбросить кэш превью (Throttled / Snapshot): следующий кадр
    /// перерисует содержимое.
    pub fn invalidate_preview(&mut self) {
        self.pv.invalidate();
    }

    /// Лента + тело активной вкладки + превью одним колбэком.
    ///
    /// `content(ui, tab, item, ctx)` зовётся для активной вкладки
    /// (`ctx.preview == false`, вся оставшаяся область `ui`) и, при
    /// [`crate::TabControlConfig::preview`], для вкладки под курсором
    /// (`ctx.preview == true`). Без вкладок в теле рисуется
    /// [`crate::TabControlConfig::empty_text`].
    pub fn show_with_content(
        &mut self,
        ui: &mut Ui,
        mut content: impl FnMut(&mut Ui, TabId, &mut T, ContentCtx),
    ) -> TabResponse {
        let mut resp = self.show(ui);
        let rect = ui.available_rect_before_wrap();
        if rect.is_finite() && rect.is_positive() {
            if self.entries.is_empty() {
                let r = ui.allocate_rect(rect, Sense::hover());
                let color = ui.visuals().weak_text_color();
                let font = egui::TextStyle::Body.resolve(ui.style());
                ui.painter().text(
                    r.rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &self.config.empty_text,
                    font,
                    color,
                );
            } else if let Some(a) = self.active
                && let Some(idx) = self.entries.iter().position(|e| e.id == a)
            {
                let cc = ContentCtx {
                    tab: a,
                    preview: false,
                    scale: 1.0,
                    content_size: rect.size(),
                };
                let id = self.content_id(a);
                let item = &mut self.entries[idx].item;
                ui.scope_builder(UiBuilder::new().id(id).max_rect(rect), |ui| {
                    content(ui, a, item, cc);
                });
            }
        }
        resp.preview = self.preview_ui(ui, rect, &mut content);
        resp
    }

    /// Нарисовать превью (низкоуровнево, после [`Self::show`] /
    /// [`Self::render`]). `content_rect` — область, где рисуется тело
    /// вкладок; содержимое превью раскладывается в ней же и уменьшается.
    /// Возвращает показанную вкладку.
    pub fn preview_ui(
        &mut self,
        ui: &Ui,
        content_rect: Rect,
        mut content: impl FnMut(&mut Ui, TabId, &mut T, ContentCtx),
    ) -> Option<TabId> {
        let ctx = ui.ctx().clone();
        let Some(cfg) = self.config.preview.map(|p| p.sanitized()) else {
            self.hide_preview(&ctx);
            return None;
        };
        let Some((tab, tab_rect)) = self.pv.target else {
            self.hide_preview(&ctx);
            return None;
        };
        let Some(idx) = self.entries.iter().position(|e| e.id == tab) else {
            self.hide_preview(&ctx);
            return None;
        };
        if !(content_rect.is_finite() && content_rect.is_positive()) {
            self.hide_preview(&ctx);
            return None;
        }

        // Кэш устарел: другая вкладка, размер, масштаб или атлас шрифтов
        // (закэшированные галлеи ссылаются на UV атласа).
        let atlas = ctx.fonts(|f| f.font_image_size());
        let ppp = ctx.pixels_per_point();
        if self.pv.cache_tab != Some(tab)
            || self.pv.cache_rect != content_rect
            || self.pv.cache_atlas != atlas
            || self.pv.cache_ppp != ppp
        {
            self.pv.invalidate();
            self.pv.cache_tab = Some(tab);
            self.pv.cache_rect = content_rect;
            self.pv.cache_atlas = atlas;
            self.pv.cache_ppp = ppp;
        }

        let now = ctx.input(|i| i.time);
        let fade_id = self.base_id.with("preview_fade");
        let fade = if cfg.fade_secs > 0.0 {
            ctx.animate_bool_with_time(fade_id, true, cfg.fade_secs)
        } else {
            1.0
        };
        let s = cfg.scale_for(content_rect.size()) * (0.96 + 0.04 * fade);
        let theme = self.theme.clone();
        let pad = clamp_or(theme.preview_padding, 0.0, 64.0, 4.0);
        let dst_size = content_rect.size() * s;
        let frame = place_frame(
            dst_size + Vec2::splat(2.0 * pad),
            tab_rect,
            self.pv.strip,
            ctx.content_rect(),
            cfg.gap,
        );
        let dst_min = frame.min + Vec2::splat(pad);
        let layer = self.preview_layer_id();
        let transform = TSTransform::new(dst_min.to_vec2() - s * content_rect.min.to_vec2(), s);
        ctx.set_transform_layer(layer, transform);
        self.pv.transform_set = true;

        // Рамка с тенью — немасштабированный слой под содержимым.
        let rounding = clamp_or(theme.preview_rounding, 0.0, 255.0, 6.0);
        let border_w = clamp_or(theme.preview_border_width, 0.0, 16.0, 1.0);
        let (bg, border, mut shadow) =
            (theme.preview_bg, theme.preview_border, theme.preview_shadow);
        shadow.color = shadow.color.gamma_multiply(fade);
        let frame_resp = Area::new(self.base_id.with("preview_frame"))
            .order(Order::Tooltip)
            .interactable(false)
            .fade_in(false)
            .constrain(false)
            .fixed_pos(frame.min)
            .show(&ctx, |ui| {
                let p = ui.painter();
                let cr = egui::CornerRadius::same(rounding.round() as u8);
                p.add(shadow.as_shape(frame, cr));
                p.rect_filled(frame, cr, bg.gamma_multiply(fade));
                if border_w > 0.0 {
                    p.rect_stroke(
                        frame,
                        cr,
                        egui::Stroke::new(border_w, border.gamma_multiply(fade)),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.allocate_space(frame.size());
            })
            .response;
        ctx.set_sublayer(frame_resp.layer_id, layer);
        hide_from_accesskit(&ctx, &frame_resp);

        // Содержимое: рисуем заново или переигрываем кэш.
        let render_now = match cfg.mode {
            PreviewMode::Live => true,
            PreviewMode::Throttled => {
                !self.pv.cache_valid || (now - self.pv.last_render) as f32 >= 1.0 / cfg.fps
            }
            PreviewMode::Snapshot => !self.pv.cache_valid,
        };
        let content_id = self.content_id(tab);
        let item = &mut self.entries[idx].item;
        let cc = ContentCtx {
            tab,
            preview: true,
            scale: s,
            content_size: content_rect.size(),
        };
        let area = Area::new(self.base_id.with("preview"))
            .order(Order::Tooltip)
            .interactable(false)
            .fade_in(false)
            .constrain(false)
            .fixed_pos(content_rect.min)
            .default_size(content_rect.size())
            .info(UiStackInfo::new(UiKind::GenericArea).with_tag(PREVIEW_TAG))
            .show(&ctx, |ui| {
                // Без ввода и фокуса; `set_opacity(1)` снимает «серость»
                // disabled-виджетов.
                ui.disable();
                ui.set_opacity(1.0);
                ui.set_clip_rect(content_rect);
                ui.ctx()
                    .accesskit_node_builder(ui.unique_id(), |n| n.set_hidden());
                let visible = ui.is_visible() && !ui.is_sizing_pass();
                if render_now {
                    ui.scope_builder(
                        UiBuilder::new().id(content_id).max_rect(content_rect),
                        |ui| content(ui, tab, item, cc),
                    );
                }
                ui.set_min_size(content_rect.size());
                visible
            });
        hide_from_accesskit(&ctx, &area.response);
        let visible = area.inner;
        let layer = area.response.layer_id;

        if render_now {
            if visible && cfg.mode != PreviewMode::Live {
                // Кэш — без фейда: прозрачность применяется ниже, при
                // каждом кадре.
                let cache = &mut self.pv.cache;
                cache.clear();
                ctx.graphics(|g| {
                    if let Some(list) = g.get(layer) {
                        cache.extend(list.all_entries().cloned());
                    }
                });
                self.pv.cache_valid = true;
            }
            self.pv.last_render = now;
        } else {
            let cache = &self.pv.cache;
            ctx.graphics_mut(|g| {
                let list = g.entry(layer);
                for cs in cache {
                    list.add(cs.clip_rect, cs.shape.clone());
                }
            });
        }
        // Проявление: множим цвета фигур слоя (кэш остаётся непрозрачным).
        if fade < 1.0 {
            ctx.graphics_mut(|g| {
                if let Some(list) = g.get_mut(layer) {
                    for i in 0..list.next_idx().0 {
                        list.mutate_shape(ShapeIdx(i), |cs| {
                            egui::epaint::shape_transform::adjust_colors(&mut cs.shape, move |c| {
                                *c = c.gamma_multiply(fade);
                            });
                        });
                    }
                }
            });
            ctx.request_repaint();
        }
        match cfg.mode {
            PreviewMode::Live => ctx.request_repaint(),
            PreviewMode::Throttled => ctx.request_repaint_after_secs(1.0 / cfg.fps),
            PreviewMode::Snapshot => {}
        }
        self.pv.shown = Some(tab);
        Some(tab)
    }

    /// Снять превью: трансформация слоя, фейд, кэш.
    fn hide_preview(&mut self, ctx: &Context) {
        if self.pv.transform_set {
            ctx.set_transform_layer(self.preview_layer_id(), TSTransform::IDENTITY);
            self.pv.transform_set = false;
        }
        if self.pv.shown.take().is_some() {
            // Сбросить фейд в ноль мгновенно: следующее появление — с нуля.
            let _ = ctx.animate_bool_with_time(self.base_id.with("preview_fade"), false, 0.0);
            self.pv.invalidate();
        }
    }

    /// Решить, показывать ли превью в этом кадре (вызывается из
    /// [`Self::show`]); сама отрисовка — [`Self::preview_ui`].
    pub(super) fn decide_preview(
        &mut self,
        ui: &Ui,
        strip: &Response,
        hovered_hit: Option<usize>,
        in_preview: bool,
        strip_rect: Rect,
        out: &mut TabResponse,
    ) {
        self.pv.target = None;
        self.pv.strip = strip_rect;
        let Some(cfg) = self.config.preview.map(|p: PreviewConfig| p.sanitized()) else {
            self.pv.hover = None;
            return;
        };
        let ctx = ui.ctx();
        let now = ui.input(|i| i.time);
        let hovered = hovered_hit.map(|i| self.hits[i]);

        // Нажатие на вкладке подавляет превью, пока курсор её не покинет.
        let any_down = ui.input(|i| i.pointer.any_down());
        if any_down && let Some(h) = hovered {
            self.pv.suppressed = Some(h.id);
        }
        if hovered.map(|h| h.id) != self.pv.suppressed {
            self.pv.suppressed = None;
        }
        let key_event = ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { .. }))
        });
        let blocked = in_preview
            || any_down
            || key_event
            || self.drag.is_some()
            || ctx.dragged_id().is_some_and(|d| d != strip.id)
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer()).is_some()
            || self.confirm_open
            || ui.input(|i| i.time_since_last_scroll()) < cfg.delay_secs
            || (self.scroll - self.scroll_target).abs() > 0.5;
        let candidate = hovered.filter(|h| {
            !h.inert
                && self.active != Some(h.id)
                && self.pv.suppressed != Some(h.id)
                && self.entries[h.idx].item.show_preview()
        });
        let Some(h) = candidate.filter(|_| !blocked) else {
            if key_event || candidate.is_none() {
                self.pv.hover = None;
            }
            return;
        };
        // Таймер наведения; при переходе с уже показанного превью —
        // без задержки.
        let since = match self.pv.hover {
            Some((id, t)) if id == h.id => t,
            _ => {
                let t = if self.pv.shown.is_some() {
                    now - f64::from(cfg.delay_secs)
                } else {
                    now
                };
                self.pv.hover = Some((h.id, t));
                t
            }
        };
        let left = cfg.delay_secs - (now - since) as f32;
        if left > 0.0 {
            // egui реактивен: без явного запроса превью при неподвижной
            // мыши не появится.
            ctx.request_repaint_after_secs(left);
            return;
        }
        let rect = h.rect.translate(Vec2::new(h.dx, 0.0));
        self.pv.target = Some((h.id, rect));
        out.preview = Some(h.id);
    }
}

/// Скрыть узел слоя превью от экранных дикторов (дубликат содержимого).
fn hide_from_accesskit(ctx: &Context, resp: &Response) {
    ctx.accesskit_node_builder(resp.id, |n| n.set_hidden());
}
