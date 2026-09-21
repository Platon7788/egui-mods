//! Tab control — реализация с трапециевидными вкладками (скос слева).
//!
//! Порядок за кадр: (1) обновить кэш ширин при изменении числа вкладок;
//! (2) выделить прямоугольник strip; (3) собрать hit-строки для видимых
//! вкладок (pinned → regular со скроллом и overlap); (4) точечно
//! определить hover/click по трапециям (обход в обратном z-порядке,
//! активная приоритетно); (5) отрисовать в правильном z-order
//! (неактивные слева-направо, активная поверх); (6) обработать
//! hover/click/drag, применив фильтр по top-hit; (7) обработать
//! overflow-popup; (8) при необходимости открыть модалку подтверждения.

use crate::geom::{point_in_trapezoid, trapezoid_perimeter};
use crate::theme::TabTheme;
use crate::types::{
    CloseGlyph, GradientStyle, TabAction, TabControlConfig, TabId, TabItem, TabStatus,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense, Shape, Stroke, Ui,
    Vec2,
    epaint::{Mesh, Vertex, WHITE_UV},
};

/// Полный tab control с внутренним состоянием.
pub struct TabControl<T: TabItem> {
    id_salt: String,
    entries: Vec<Entry<T>>,
    active: Option<TabId>,
    next_id: TabId,
    /// Конфигурация — можно менять между кадрами.
    pub config: TabControlConfig,
    /// Тема — можно менять между кадрами.
    pub theme: TabTheme,

    generation: u64,
    widths_generation: u64,
    widths_cache: Vec<f32>,

    scroll: f32,

    // Drag state
    drag_from: Option<usize>,
    drag_start_x: f32,
    dragging: bool,
    drag_dx: f32,

    // Close confirmation
    pending_close: Option<TabId>,
    confirm_open: bool,
    confirm_title_snapshot: String,

    // Reusable scratch
    hits: Vec<HitRow>,

    /// Публично: последняя вкладка, кликнутая правой кнопкой.
    pub context_tab: Option<TabId>,
    /// Публично: `true` на кадре, где случился правый клик — сигнал открыть
    /// своё контекстное меню.
    pub open_context_menu: bool,
}

struct Entry<T> {
    id: TabId,
    item: T,
}

#[derive(Clone, Debug)]
struct HitRow {
    id: TabId,
    idx: usize,
    /// Bounding-rect трапеции (не полигон). Используется для `ui.interact`
    /// и для отрисовки; точный hit-test — через `point_in_trapezoid`.
    rect: Rect,
    close_rect: Option<Rect>,
    is_pinned: bool,
}

impl<T: TabItem> TabControl<T> {
    #[must_use]
    pub fn new(id_salt: impl Into<String>) -> Self {
        Self::with_config(id_salt, TabControlConfig::default())
    }

    #[must_use]
    pub fn with_config(id_salt: impl Into<String>, config: TabControlConfig) -> Self {
        Self {
            id_salt: id_salt.into(),
            entries: Vec::with_capacity(8),
            active: None,
            next_id: 1,
            config,
            theme: TabTheme::default(),
            generation: 0,
            widths_generation: u64::MAX,
            widths_cache: Vec::new(),
            scroll: 0.0,
            drag_from: None,
            drag_start_x: 0.0,
            dragging: false,
            drag_dx: 0.0,
            pending_close: None,
            confirm_open: false,
            confirm_title_snapshot: String::new(),
            hits: Vec::with_capacity(16),
            context_tab: None,
            open_context_menu: false,
        }
    }

    /// Число вкладок.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Активная вкладка.
    #[must_use]
    pub fn active(&self) -> Option<TabId> {
        self.active
    }
    /// Итератор по всем вкладкам.
    pub fn iter(&self) -> impl Iterator<Item = (TabId, &T)> {
        self.entries.iter().map(|e| (e.id, &e.item))
    }
    /// Итератор с мутабельным доступом к данным.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (TabId, &mut T)> {
        self.entries.iter_mut().map(|e| (e.id, &mut e.item))
    }
    /// Порядок вкладок в текущей раскладке — только id, без ссылок на
    /// данные.
    pub fn order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.entries.iter().map(|e| e.id)
    }
    /// Найти вкладку по id.
    #[must_use]
    pub fn get(&self, id: TabId) -> Option<&T> {
        self.entries.iter().find(|e| e.id == id).map(|e| &e.item)
    }
    /// Найти первую вкладку, для которой предикат вернул `true`.
    #[must_use]
    pub fn find_id(&self, mut pred: impl FnMut(&T) -> bool) -> Option<TabId> {
        self.entries.iter().find(|e| pred(&e.item)).map(|e| e.id)
    }
    /// Мутабельный доступ.
    pub fn get_mut(&mut self, id: TabId) -> Option<&mut T> {
        self.entries
            .iter_mut()
            .find(|e| e.id == id)
            .map(|e| &mut e.item)
    }
    /// Добавить вкладку. Новая становится активной, если это первая.
    pub fn add(&mut self, item: T) -> TabId {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.entries.push(Entry { id, item });
        if self.active.is_none() {
            self.active = Some(id);
        }
        self.bump_gen();
        id
    }
    /// Удалить и вернуть. Если удаляем активную — выбираем соседа.
    pub fn remove(&mut self, id: TabId) -> Option<T> {
        let pos = self.entries.iter().position(|e| e.id == id)?;
        let entry = self.entries.remove(pos);
        if self.active == Some(id) {
            self.active = self
                .entries
                .get(pos)
                .or_else(|| self.entries.get(pos.wrapping_sub(1)))
                .map(|e| e.id);
        }
        self.bump_gen();
        Some(entry.item)
    }
    /// Задать активную вкладку.
    pub fn set_active(&mut self, id: TabId) {
        if self.entries.iter().any(|e| e.id == id) {
            self.active = Some(id);
        }
    }

    /// Инвалидировать кэш ширин.
    pub fn force_invalidate(&mut self) {
        self.bump_gen();
    }

    fn bump_gen(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    fn ensure_widths(&mut self, ui: &Ui) {
        if self.widths_generation == self.generation
            && self.widths_cache.len() == self.entries.len()
        {
            return;
        }
        self.widths_cache.clear();
        let cfg = &self.config;
        let font = FontId::proportional(13.0);
        // Скос забирается из левого отступа — контент не должен наезжать
        // на диагональ. К минимально нужной ширине добавляем skew_px.
        let skew = cfg.skew_px.max(0.0);
        for e in &self.entries {
            if e.item.is_pinned() {
                // Pinned компактный и всё равно рисуется трапецией —
                // добавим skew, чтобы левый край не глотал иконку.
                self.widths_cache.push(cfg.pinned_tab_width + skew);
                continue;
            }
            let title = e.item.title();
            let title_w = ui
                .painter()
                .layout_no_wrap(title.to_owned(), font.clone(), Color32::WHITE)
                .rect
                .width();
            let mut w = cfg.tab_padding_h * 2.0 + title_w + skew;
            if cfg.show_status_dot && !matches!(e.item.status(), TabStatus::None) {
                w += cfg.dot_size + 6.0;
            }
            if e.item.icon().is_some() {
                w += 16.0;
            }
            if let Some(b) = e.item.badge() {
                let bw = ui
                    .painter()
                    .layout_no_wrap(b.text, FontId::proportional(11.0), Color32::WHITE)
                    .rect
                    .width();
                w += bw + 12.0;
            }
            if cfg.closable && e.item.is_closable() {
                w += cfg.close_btn_size + cfg.close_btn_gap;
            }
            w = w.clamp(cfg.tab_min_width, cfg.tab_max_width);
            self.widths_cache.push(w);
        }
        self.widths_generation = self.generation;
    }

    // ─── Рендер ────────────────────────────────────────────────────────

    /// Отрисовать полосу вкладок и вернуть не более одного действия за кадр.
    pub fn render(&mut self, ui: &mut Ui) -> Option<TabAction> {
        self.ensure_widths(ui);

        let cfg = self.config.clone();
        let theme = self.theme.clone();
        let skew = cfg.skew_px.max(0.0);
        let overlap = cfg.overlap_px.max(0.0);

        // Резервирование полосы.
        let avail_w = ui.available_size_before_wrap().x;
        let (strip_rect, base_resp) = ui.allocate_at_least(
            Vec2::new(avail_w, cfg.tab_height + 2.0),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(strip_rect);
        painter.rect_filled(strip_rect, CornerRadius::ZERO, theme.strip_bg);

        // Тонкая тень внизу под strip — subtle, если alpha > 0.
        if theme.tab_shadow.a() > 0 {
            painter.hline(
                strip_rect.x_range(),
                strip_rect.bottom(),
                Stroke::new(1.0, theme.tab_shadow),
            );
        }

        // Собрать hit-строки: сначала pinned, затем regular со скроллом и overlap.
        self.hits.clear();
        let top = strip_rect.top();
        let bottom = strip_rect.bottom() - 1.0;

        // Pinned — плотно, без overlap (специальные, всегда впритык).
        let mut x = strip_rect.left();
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.item.is_pinned() {
                continue;
            }
            let w = self.widths_cache[idx];
            let rect = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + w, bottom));
            self.hits.push(HitRow {
                id: e.id,
                idx,
                rect,
                close_rect: None,
                is_pinned: true,
            });
            x += w;
        }
        let pinned_right = x;

        // Резервируем правый край под add-кнопку и overflow-кнопку.
        let btn_size = cfg.tab_height - 4.0;
        let reserved_right = (if cfg.show_add_button {
            btn_size + 4.0
        } else {
            0.0
        }) + (if cfg.overflow_dropdown {
            btn_size + 4.0
        } else {
            0.0
        });

        let regular_avail_r = strip_rect.right() - reserved_right;
        let regular_avail = (regular_avail_r - pinned_right).max(0.0);

        // Сумма ширин обычных вкладок с учётом overlap: sum(w) − (n−1)*overlap.
        let mut regular_n: usize = 0;
        let mut sum_widths = 0.0f32;
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.item.is_pinned() {
                regular_n += 1;
                sum_widths += self.widths_cache[idx];
            }
        }
        let total_regular = (sum_widths - overlap * regular_n.saturating_sub(1) as f32).max(0.0);
        let has_overflow = total_regular > regular_avail && cfg.overflow_dropdown;

        // Clamp scroll.
        let max_scroll = (total_regular - regular_avail).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max_scroll);

        // Обычные вкладки — раскладываем со сдвигом (w − overlap) для каждой,
        // кроме первой видимой.
        let mut rx = pinned_right - self.scroll;
        let mut first_regular = true;
        let mut overflow_from: Option<usize> = None;
        for (idx, e) in self.entries.iter().enumerate() {
            if e.item.is_pinned() {
                continue;
            }
            let w = self.widths_cache[idx];
            let r0 = rx;
            let r1 = rx + w;
            // Следующая начинается на overlap раньше конца текущей.
            rx += if first_regular {
                w
            } else {
                (w - overlap).max(0.0)
            };
            // Небольшой хак: первая уже занята выше через rx += w; но нам
            // нужен flag только для решения «отсчитывать ли overlap для
            // *этой* позиции». Уточню логику ниже — сейчас первая ставится
            // на pinned_right, а сдвиг для следующей = w − overlap.
            // (см. пересчёт rx выше — там ветвление даёт нужный сдвиг).
            first_regular = false;

            if r1 <= pinned_right {
                continue; // ушла влево
            }
            if r0 >= regular_avail_r {
                if overflow_from.is_none() {
                    overflow_from = Some(idx);
                }
                continue;
            }
            let rect = Rect::from_min_max(Pos2::new(r0, top), Pos2::new(r1, bottom));
            self.hits.push(HitRow {
                id: e.id,
                idx,
                rect,
                close_rect: None,
                is_pinned: false,
            });
        }

        // Точечный hover: обход в обратном z-порядке, активная приоритетно.
        let hover_pos = ui
            .rect_contains_pointer(strip_rect)
            .then(|| ui.input(|i| i.pointer.hover_pos()))
            .flatten();
        let hovered_hit = hover_pos.and_then(|p| self.top_hit_at(p, skew));

        // Отдельные Response'ы для каждой вкладки — нужны drag/click/dbl.
        let mut per_hit_responses: Vec<Response> = Vec::with_capacity(self.hits.len());
        let mut close_responses: Vec<Option<Response>> = Vec::with_capacity(self.hits.len());
        for h in &self.hits {
            let resp = ui.interact(
                h.rect,
                Id::new((&self.id_salt, "tab", h.id)),
                Sense::click_and_drag(),
            );
            per_hit_responses.push(resp);
            let entry = &self.entries[h.idx];
            let can_close = cfg.closable && entry.item.is_closable() && !entry.item.is_pinned();
            if can_close {
                let s = cfg.close_btn_size;
                let cx = h.rect.right() - cfg.tab_padding_h - s * 0.5;
                let cy = h.rect.center().y;
                let hit = s + 8.0;
                let close_rect = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(hit));
                let close_resp = ui.interact(
                    close_rect,
                    Id::new((&self.id_salt, "close", h.id)),
                    Sense::click(),
                );
                close_responses.push(Some(close_resp));
            } else {
                close_responses.push(None);
            }
        }
        for (i, resp_opt) in close_responses.iter().enumerate() {
            if let Some(resp) = resp_opt {
                self.hits[i].close_rect = Some(resp.rect);
            }
        }

        // Прокрутка колесом на strip.
        if ui.rect_contains_pointer(strip_rect) {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            let dx = ui.input(|i| i.smooth_scroll_delta.x);
            let delta = if dx.abs() > dy.abs() { dx } else { dy };
            if delta.abs() > 0.0 {
                self.scroll = (self.scroll - delta).clamp(0.0, max_scroll);
            }
        }
        let _ = base_resp;

        // Отрисовка в z-порядке: сначала все НЕАКТИВНЫЕ слева-направо
        // (следующая накрывает диагональ предыдущей), затем АКТИВНАЯ поверх.
        let active_hit_i: Option<usize> = self
            .active
            .and_then(|id| self.hits.iter().position(|h| h.id == id));

        for (i, h) in self.hits.iter().enumerate() {
            if Some(i) == active_hit_i {
                continue;
            }
            let entry = &self.entries[h.idx];
            let is_hovered = hovered_hit == Some(i);
            draw_tab(
                &painter,
                h.rect,
                entry,
                &cfg,
                &theme,
                false,
                is_hovered,
                close_responses[i].as_ref().map(|r| (r.rect, r.hovered())),
                skew,
            );
        }
        if let Some(i) = active_hit_i {
            let h = &self.hits[i];
            let entry = &self.entries[h.idx];
            let is_hovered = hovered_hit == Some(i);
            draw_tab(
                &painter,
                h.rect,
                entry,
                &cfg,
                &theme,
                true,
                is_hovered,
                close_responses[i].as_ref().map(|r| (r.rect, r.hovered())),
                skew,
            );
        }

        // ─── Обработка событий ────────────────────────────────────────
        let mut result: Option<TabAction> = None;
        let mut want_close: Option<TabId> = None;
        let mut want_activate: Option<TabId> = None;
        let mut want_reorder: Option<(usize, usize)> = None;

        for (i, h) in self.hits.iter().enumerate() {
            let entry = &self.entries[h.idx];
            let resp = &per_hit_responses[i];
            // Фильтр top-hit: клики/dbl-click/RMB активируем только для
            // hit'а, точно накрывающего pointer. Иначе клик в перекрытии
            // рискует активировать не ту вкладку.
            let is_top = hovered_hit == Some(i);

            if is_top && resp.clicked() {
                want_activate = Some(h.id);
            }
            if is_top && resp.double_clicked() {
                result = Some(TabAction::DoubleClicked(h.id));
            }
            if is_top && resp.secondary_clicked() {
                self.context_tab = Some(h.id);
                self.open_context_menu = true;
            }

            if let Some(tt) = entry.item.tooltip() {
                let tt_owned = tt.to_owned();
                resp.clone().on_hover_text(tt_owned);
            }

            // Drag-reorder. Инициируем только когда drag_started у top-hit.
            if cfg.drag_reorder && !h.is_pinned {
                if is_top && resp.drag_started() {
                    self.drag_from = Some(h.idx);
                    if let Some(p) = resp.interact_pointer_pos() {
                        self.drag_start_x = p.x;
                    }
                    self.dragging = false;
                    self.drag_dx = 0.0;
                }
                // Продолжение drag'а — по инициатору, а не по top-hit
                // (курсор мог уйти в overlap соседа).
                if self.drag_from == Some(h.idx) && resp.dragged() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        self.drag_dx = p.x - self.drag_start_x;
                        if !self.dragging && self.drag_dx.abs() > cfg.drag_threshold {
                            self.dragging = true;
                        }
                    }
                }
                if self.drag_from == Some(h.idx) && resp.drag_stopped() {
                    if self.dragging {
                        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                            let mut target = h.idx;
                            // Цель определяем по трапециям, а не по rect'ам.
                            if let Some(top_i) = self.top_hit_at(p, skew) {
                                let th = &self.hits[top_i];
                                if !th.is_pinned {
                                    target = th.idx;
                                }
                            }
                            if target != h.idx {
                                want_reorder = Some((h.idx, target));
                            }
                        }
                    }
                    self.drag_from = None;
                    self.dragging = false;
                    self.drag_dx = 0.0;
                }
            }

            // Крестик. Клик по крестику имеет собственную зону — фильтр
            // top-hit не нужен, но точку проверим по трапеции: клик по
            // крестику соседа, попавший в overlap-зону, не считается.
            if let Some(close_resp) = &close_responses[i] {
                if close_resp.clicked() {
                    if let Some(p) = close_resp.interact_pointer_pos() {
                        if point_in_trapezoid(p, h.rect, skew) {
                            want_close = Some(h.id);
                        }
                    }
                }
            }
        }
        // Если ни один top-hit не поймал ПКМ — сбросим open_context_menu.
        if !hovered_hit.is_some_and(|i| per_hit_responses[i].secondary_clicked()) {
            self.open_context_menu = false;
        }

        // Разделитель под strip.
        let sep_y = strip_rect.bottom() - 1.0;
        painter.hline(
            strip_rect.x_range(),
            sep_y,
            Stroke::new(1.0, theme.separator),
        );
        // Акцентная полоса под активной вкладкой (между низом трапеции
        // и разделителем).
        if cfg.show_active_underline {
            if let Some(active_id) = self.active {
                if let Some(h) = self.hits.iter().find(|h| h.id == active_id) {
                    let entry = &self.entries[h.idx];
                    let color = base_tab_color(entry, &theme);
                    let bar_y0 = h.rect.bottom();
                    let bar_y1 = (bar_y0 + cfg.accent_bar_h).min(sep_y);
                    let bar_rect = Rect::from_min_max(
                        Pos2::new(h.rect.left() + skew, bar_y0),
                        Pos2::new(h.rect.right() - cfg.top_corner_radius * 0.4, bar_y1),
                    );
                    painter.rect_filled(bar_rect, CornerRadius::ZERO, color);
                }
            }
        }

        // Add-кнопка и overflow.
        let mut right_x = strip_rect.right();
        if cfg.show_add_button {
            let sz = btn_size;
            let btn_rect = Rect::from_min_max(
                Pos2::new(right_x - sz - 4.0, top + 2.0),
                Pos2::new(right_x - 4.0, top + 2.0 + sz),
            );
            let btn_resp = ui.interact(btn_rect, Id::new((&self.id_salt, "add")), Sense::click());
            draw_icon_button(&painter, btn_rect, "+", &theme, btn_resp.hovered());
            if btn_resp.clicked() {
                result = Some(TabAction::AddRequested);
            }
            right_x -= sz + 4.0;
        }
        if has_overflow || overflow_from.is_some() {
            let sz = btn_size;
            let btn_rect = Rect::from_min_max(
                Pos2::new(right_x - sz - 4.0, top + 2.0),
                Pos2::new(right_x - 4.0, top + 2.0 + sz),
            );
            let btn_resp = ui.interact(btn_rect, Id::new((&self.id_salt, "over")), Sense::click());
            draw_icon_button(&painter, btn_rect, "▾", &theme, btn_resp.hovered());
            egui::Popup::from_response(&btn_resp)
                .align(egui::RectAlign::BOTTOM_END)
                .show(|ui| {
                    ui.set_min_width(180.0);
                    for e in &self.entries {
                        if e.item.is_pinned() {
                            continue;
                        }
                        let label = e.item.title().to_owned();
                        let is_active = self.active == Some(e.id);
                        let text = if is_active {
                            format!("● {label}")
                        } else {
                            format!("  {label}")
                        };
                        if ui.button(text).clicked() {
                            want_activate = Some(e.id);
                            ui.close();
                        }
                    }
                });
        }

        // Применяем действия.
        if let Some((from, to)) = want_reorder {
            let moved_id = self.entries[from].id;
            let e = self.entries.remove(from);
            let insert_at = to.min(self.entries.len());
            self.entries.insert(insert_at, e);
            self.bump_gen();
            result = Some(TabAction::Reordered(moved_id));
        }
        if let Some(id) = want_activate {
            if self.active != Some(id) {
                self.active = Some(id);
                result = Some(TabAction::Activated(id));
            }
        }
        if let Some(id) = want_close {
            if cfg.defer_close {
                result = Some(TabAction::CloseRequested(id));
            } else if cfg.confirm_close {
                self.pending_close = Some(id);
                self.confirm_open = true;
                self.confirm_title_snapshot = self
                    .get(id)
                    .map(|t| t.title().to_owned())
                    .unwrap_or_default();
            } else if self.remove(id).is_some() {
                result = Some(TabAction::Closed(id));
            }
        }

        // Модалка подтверждения.
        if self.confirm_open {
            let ctx_ref = ui.ctx().clone();
            let title = self.confirm_title_snapshot.clone();
            let out = egui_modal::Modal::new((&self.id_salt, "confirm_close"))
                .title("Закрыть вкладку?")
                .icon(egui_modal::ModalIcon::Question)
                .open(&mut self.confirm_open)
                .show(&ctx_ref, |ui, m| {
                    ui.label(format!("Вкладка «{title}» будет закрыта. Продолжить?"));
                    m.footer(
                        ui,
                        |ui, s| {
                            let _ = s
                                .button(ui, "Отмена", egui_modal::ButtonKind::Default)
                                .cancel();
                        },
                        |ui, s| {
                            let _ = s
                                .button(ui, "Закрыть", egui_modal::ButtonKind::Danger)
                                .primary();
                        },
                    );
                });
            if out.clicked_primary {
                if let Some(id) = self.pending_close.take() {
                    if self.remove(id).is_some() {
                        result = Some(TabAction::Closed(id));
                    }
                }
            } else if out.clicked_cancel {
                self.pending_close = None;
            }
        }

        // «Призрак» перетаскиваемой вкладки — обводка по трапеции.
        if self.dragging {
            if let Some(from) = self.drag_from
                && let Some(h) = self.hits.iter().find(|h| h.idx == from)
            {
                painter.add(Shape::closed_line(
                    trapezoid_perimeter(
                        h.rect,
                        skew,
                        cfg.left_corner_radius,
                        cfg.top_corner_radius,
                        cfg.bot_corner_radius,
                    ),
                    Stroke::new(2.0, theme.accent),
                ));
            }
        }

        result
    }

    /// Определить верхнюю по z-order вкладку под точкой.
    ///
    /// Приоритет: активная (если попали) → далее последняя нарисованная,
    /// то есть обход `hits` в обратном порядке.
    fn top_hit_at(&self, p: Pos2, skew: f32) -> Option<usize> {
        // Активная поверх всех.
        if let Some(active_id) = self.active {
            if let Some((i, h)) = self
                .hits
                .iter()
                .enumerate()
                .find(|(_, h)| h.id == active_id)
            {
                if point_in_trapezoid(p, h.rect, skew) {
                    return Some(i);
                }
            }
        }
        // Затем последние нарисованные — сзади вперёд.
        for (i, h) in self.hits.iter().enumerate().rev() {
            if point_in_trapezoid(p, h.rect, skew) {
                return Some(i);
            }
        }
        None
    }
}

// ─── Отрисовка вкладки ─────────────────────────────────────────────

/// Базовый цвет вкладки: персональный `tab_color()` или акцент темы.
fn base_tab_color<T: TabItem>(entry: &Entry<T>, theme: &TabTheme) -> Color32 {
    entry
        .item
        .tab_color()
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .unwrap_or(theme.accent)
}

/// Заглушить цвет до «мутного» тона для неактивных вкладок.
fn muted(c: Color32, sat: f32, dark: f32) -> Color32 {
    let sat = sat.clamp(0.0, 1.0);
    let dark = dark.clamp(0.0, 1.0);
    let gray = (f32::from(c.r()) + f32::from(c.g()) + f32::from(c.b())) / 3.0;
    let mix_sat = |ch: u8| -> f32 { gray + (f32::from(ch) - gray) * sat };
    let r = (mix_sat(c.r()) * (1.0 - dark)).round().clamp(0.0, 255.0) as u8;
    let g = (mix_sat(c.g()) * (1.0 - dark)).round().clamp(0.0, 255.0) as u8;
    let b = (mix_sat(c.b()) * (1.0 - dark)).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(r, g, b, c.a())
}

/// Осветлить цвет — интерполяция к белому.
fn lighten(c: Color32, f: f32) -> Color32 {
    let f = f.clamp(0.0, 1.0);
    let mix = |ch: u8| -> u8 {
        (f32::from(ch) + (255.0 - f32::from(ch)) * f)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(mix(c.r()), mix(c.g()), mix(c.b()), c.a())
}

/// Линейная интерполяция двух цветов.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        (f32::from(x) * (1.0 - t) + f32::from(y) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Собрать mesh трапеции с per-vertex цветами (даёт градиент бесплатно
/// за счёт линейной интерполяции внутри треугольников).
///
/// Триангуляция — веером из центра прямоугольника: `n` треугольников,
/// каждый (center, perimeter[i], perimeter[i+1]).
#[allow(clippy::too_many_arguments)]
fn build_tab_mesh(
    rect: Rect,
    skew: f32,
    left_r: f32,
    top_r: f32,
    bot_r: f32,
    base: Color32,
    gradient: GradientStyle,
    lighten_factor: f32,
) -> Mesh {
    let pts = trapezoid_perimeter(rect, skew, left_r, top_r, bot_r);
    let top_c = lighten(base, lighten_factor);
    let color_at = |p: Pos2| -> Color32 {
        match gradient {
            GradientStyle::Flat => base,
            GradientStyle::Vertical => {
                let t = ((p.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
                lerp_color(top_c, base, t)
            }
            GradientStyle::Diagonal => {
                let t_x = ((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
                let t_y = ((p.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
                let t = ((t_x + t_y) * 0.5).clamp(0.0, 1.0);
                lerp_color(top_c, base, t)
            }
        }
    };
    let mut mesh = Mesh::default();
    let center = rect.center();
    let center_color = match gradient {
        GradientStyle::Flat => base,
        _ => lerp_color(top_c, base, 0.5),
    };
    mesh.vertices.push(Vertex {
        pos: center,
        uv: WHITE_UV,
        color: center_color,
    });
    for &p in &pts {
        mesh.vertices.push(Vertex {
            pos: p,
            uv: WHITE_UV,
            color: color_at(p),
        });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.indices.push(0);
        mesh.indices.push(1 + i);
        mesh.indices.push(1 + ((i + 1) % n));
    }
    mesh
}

#[allow(clippy::too_many_arguments)]
fn draw_tab<T: TabItem>(
    painter: &egui::Painter,
    rect: Rect,
    entry: &Entry<T>,
    cfg: &TabControlConfig,
    theme: &TabTheme,
    is_active: bool,
    is_hovered: bool,
    close: Option<(Rect, bool)>,
    skew: f32,
) {
    let top_r = cfg.top_corner_radius.max(0.0);
    let bot_r = cfg.bot_corner_radius.max(0.0);
    let left_r = cfg.left_corner_radius.max(0.0);

    // Базовый цвет + модификация под состояние.
    let base = base_tab_color(entry, theme);
    let mut fill = if is_active {
        base
    } else {
        muted(base, theme.inactive_saturation, theme.inactive_darken)
    };
    if is_hovered && !is_active {
        // Hover для неактивной — на 15% ярче обычной «мутной» версии.
        fill = lighten(fill, 0.15);
    } else if is_hovered && is_active {
        fill = lighten(fill, 0.06);
    }

    // Активная получает «наплыв» вниз на 2 px под strip — визуально
    // сливается с содержимым (bottom-r частично уходит под линию).
    let rect_drawn = if is_active {
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.max.y + 2.0))
    } else {
        rect
    };

    // Drop-shadow: сдвинутая на 2 px вниз копия силуэта той же формы,
    // цвет полупрозрачный из темы.
    if theme.tab_shadow.a() > 0 {
        let shadow_rect = rect_drawn.translate(Vec2::new(0.0, 2.0));
        painter.add(Shape::convex_polygon(
            trapezoid_perimeter(shadow_rect, skew, left_r, top_r, bot_r),
            theme.tab_shadow,
            Stroke::NONE,
        ));
    }

    // Основная заливка — mesh с градиентом.
    let mesh = build_tab_mesh(
        rect_drawn,
        skew,
        left_r,
        top_r,
        bot_r,
        fill,
        cfg.gradient,
        theme.gradient_lighten,
    );
    painter.add(Shape::mesh(mesh));

    // Внутреннее расположение: [dot] [icon] title [badge] [close]
    // Стартуем от left + skew + padding, чтобы контент не наезжал на диагональ.
    let mut x = rect.left() + skew + cfg.tab_padding_h;
    let cy = rect.center().y;

    // Точка-статус.
    if cfg.show_status_dot {
        let s = entry.item.status();
        if !matches!(s, TabStatus::None) {
            let dot_color = if let Some([r, g, b]) = entry.item.dot_color() {
                Color32::from_rgb(r, g, b)
            } else {
                match s {
                    TabStatus::Active => theme.dot_active,
                    TabStatus::Inactive => theme.dot_inactive,
                    TabStatus::Warning => theme.dot_warning,
                    TabStatus::Error => theme.dot_error,
                    TabStatus::Dirty => theme.dot_dirty,
                    TabStatus::None => Color32::TRANSPARENT,
                }
            };
            painter.circle_filled(
                Pos2::new(x + cfg.dot_size * 0.5, cy),
                cfg.dot_size * 0.5,
                dot_color,
            );
            x += cfg.dot_size + 6.0;
        }
    }

    // Иконка.
    if let Some(icon) = entry.item.icon() {
        painter.text(
            Pos2::new(x + 6.0, cy),
            Align2::LEFT_CENTER,
            icon,
            FontId::proportional(13.0),
            if is_active {
                theme.text
            } else {
                theme.text_muted
            },
        );
        x += 16.0;
    }

    // Текст заголовка.
    let text_color = if let Some([r, g, b]) = entry.item.text_color() {
        Color32::from_rgb(r, g, b)
    } else if is_active {
        theme.text
    } else {
        theme.text_muted
    };
    let mut right_end = rect.right() - cfg.tab_padding_h;
    if close.is_some() {
        right_end -= cfg.close_btn_size + cfg.close_btn_gap;
    }
    let badge = entry.item.badge();
    let badge_w = if let Some(b) = &badge {
        painter
            .layout_no_wrap(b.text.clone(), FontId::proportional(11.0), Color32::WHITE)
            .rect
            .width()
            + 10.0
    } else {
        0.0
    };
    right_end -= badge_w + if badge_w > 0.0 { 6.0 } else { 0.0 };
    let title_max = (right_end - x).max(4.0);
    let title = entry.item.title();
    let title_galley =
        painter.layout_no_wrap(title.to_owned(), FontId::proportional(13.0), text_color);
    let title_w = title_galley.rect.width().min(title_max);
    let title_pos = Pos2::new(x, cy - title_galley.rect.height() * 0.5);
    let clipped = painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(x, rect.top()),
        Pos2::new(x + title_max, rect.bottom()),
    ));
    clipped.galley(title_pos, title_galley, text_color);
    let title_end = x + title_w;

    // Бейдж.
    if let Some(b) = badge {
        let bx0 = right_end + 6.0;
        let by0 = cy - 8.0;
        let by1 = cy + 8.0;
        let bg = Color32::from_rgb(b.color[0], b.color[1], b.color[2]);
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(bx0, by0), Pos2::new(bx0 + badge_w, by1)),
            CornerRadius::same(8),
            bg,
        );
        painter.text(
            Pos2::new(bx0 + badge_w * 0.5, cy),
            Align2::CENTER_CENTER,
            &b.text,
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    }

    // Крестик. Всегда красный, hover — масштаб +20 %.
    if let Some((crect, hover)) = close {
        if matches!(entry.item.status(), TabStatus::Dirty) {
            let r = if hover {
                cfg.close_btn_size * 0.42
            } else {
                cfg.close_btn_size * 0.35
            };
            painter.circle_filled(crect.center(), r, theme.dot_dirty);
        } else {
            let size = if hover {
                cfg.close_btn_size * 1.20
            } else {
                cfg.close_btn_size
            };
            draw_close_glyph(painter, crect.center(), size, cfg.close_glyph, theme.close);
        }
    }

    let _ = title_end;
}

/// Крестик как две диагональные линии (без фона).
fn draw_close_glyph(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    glyph: CloseGlyph,
    color: Color32,
) {
    let r = size * 0.5;
    let stroke_w = match glyph {
        CloseGlyph::Cross => (size * 0.22).clamp(1.25, 2.0),
        CloseGlyph::CrossBold | CloseGlyph::SquareX | CloseGlyph::CircleX => {
            (size * 0.28).clamp(1.5, 2.5)
        }
    };
    let stroke = Stroke::new(stroke_w, color);
    if matches!(glyph, CloseGlyph::SquareX) {
        painter.rect_stroke(
            Rect::from_center_size(center, Vec2::splat(r * 2.4)),
            CornerRadius::same(2),
            stroke,
            egui::StrokeKind::Inside,
        );
    } else if matches!(glyph, CloseGlyph::CircleX) {
        painter.circle_stroke(center, r * 1.2, stroke);
    }
    painter.line_segment(
        [
            Pos2::new(center.x - r, center.y - r),
            Pos2::new(center.x + r, center.y + r),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - r, center.y + r),
            Pos2::new(center.x + r, center.y - r),
        ],
        stroke,
    );
}

fn draw_icon_button(
    painter: &egui::Painter,
    rect: Rect,
    glyph: &str,
    theme: &TabTheme,
    hover: bool,
) {
    let bg = if hover {
        theme.tab_bg_hover
    } else {
        theme.tab_bg
    };
    painter.rect_filled(rect, CornerRadius::same(3), bg);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(13.0),
        theme.text_muted,
    );
}
