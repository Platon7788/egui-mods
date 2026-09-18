//! Tab control — реализация.
//!
//! Порядок за кадр: (1) обновить кэш ширин при изменении числа вкладок;
//! (2) выделить прямоугольник strip; (3) собрать hit-строки для видимых
//! вкладок (pinned → regular → add/overflow); (4) отрисовать всё; (5)
//! обработать hover/click/drag; (6) обработать overflow-popup; (7) при
//! необходимости открыть модалку подтверждения.

use crate::theme::TabTheme;
use crate::types::{CloseGlyph, TabAction, TabControlConfig, TabId, TabItem, TabStatus};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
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
    /// Найти вкладку по id.
    #[must_use]
    pub fn get(&self, id: TabId) -> Option<&T> {
        self.entries.iter().find(|e| e.id == id).map(|e| &e.item)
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

    /// Инвалидировать кэш ширин — если поменяли конфиг ширин/шрифтов.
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
        for e in &self.entries {
            if e.item.is_pinned() {
                self.widths_cache.push(cfg.pinned_tab_width);
                continue;
            }
            let title = e.item.title();
            let title_w = ui
                .painter()
                .layout_no_wrap(title.to_owned(), font.clone(), Color32::WHITE)
                .rect
                .width();
            let mut w = cfg.tab_padding_h * 2.0 + title_w;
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

    /// Отрисовать полосу вкладок в текущей позиции курсора и вернуть
    /// не более одного действия за кадр.
    pub fn render(&mut self, ui: &mut Ui) -> Option<TabAction> {
        self.ensure_widths(ui);

        let cfg = self.config.clone();
        let theme = self.theme.clone();

        // Резервирование полосы.
        let avail_w = ui.available_size_before_wrap().x;
        let (strip_rect, base_resp) = ui.allocate_at_least(
            Vec2::new(avail_w, cfg.tab_height + 2.0),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(strip_rect);
        painter.rect_filled(strip_rect, CornerRadius::ZERO, theme.strip_bg);

        // Собрать hit-строки: сначала pinned, затем regular со скроллом.
        self.hits.clear();
        let mut x = strip_rect.left();
        let top = strip_rect.top();
        let bottom = strip_rect.bottom() - 1.0;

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

        // Сумма ширин обычных вкладок.
        let mut total_regular = 0.0;
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.item.is_pinned() {
                total_regular += self.widths_cache[idx];
            }
        }
        let has_overflow = total_regular > regular_avail && cfg.overflow_dropdown;

        // Clamp scroll.
        let max_scroll = (total_regular - regular_avail).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max_scroll);

        // Обычные вкладки — раскладываем со сдвигом на scroll.
        let mut rx = pinned_right - self.scroll;
        let mut first_visible: Option<usize> = None;
        let mut overflow_from: Option<usize> = None;
        for (idx, e) in self.entries.iter().enumerate() {
            if e.item.is_pinned() {
                continue;
            }
            let w = self.widths_cache[idx];
            let r0 = rx;
            let r1 = rx + w;
            rx += w;
            if r1 <= pinned_right {
                continue; // ушла влево
            }
            if r0 >= regular_avail_r {
                if overflow_from.is_none() {
                    overflow_from = Some(idx);
                }
                continue;
            }
            if first_visible.is_none() {
                first_visible = Some(idx);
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

        // Отрисовка hit-строк.
        let hover_pos = ui
            .rect_contains_pointer(strip_rect)
            .then(|| ui.input(|i| i.pointer.hover_pos()))
            .flatten();
        let mut hovered_hit: Option<usize> = None;
        for (i, h) in self.hits.iter().enumerate() {
            if let Some(p) = hover_pos
                && h.rect.contains(p)
            {
                hovered_hit = Some(i);
            }
        }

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
            // Место под крестик — на 12+2 px до правого края.
            let entry = &self.entries[h.idx];
            let can_close = cfg.closable && entry.item.is_closable() && !entry.item.is_pinned();
            if can_close {
                let s = cfg.close_btn_size;
                let cx = h.rect.right() - cfg.tab_padding_h - s * 0.5;
                let cy = h.rect.center().y;
                // Клик-таргет заметно шире визуального крестика — иначе на
                // маленьком (7 px) кресте попадать неудобно.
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
        // Сохраним close_rect в hits для отрисовки.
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

        // Отрисовка каждой вкладки.
        let mut result: Option<TabAction> = None;
        let mut want_close: Option<TabId> = None;
        let mut want_activate: Option<TabId> = None;
        let mut want_reorder: Option<(usize, usize)> = None;

        for (i, h) in self.hits.iter().enumerate() {
            let entry = &self.entries[h.idx];
            let is_active = self.active == Some(h.id);
            let is_hovered = hovered_hit == Some(i);
            let resp = &per_hit_responses[i];

            draw_tab(
                &painter,
                h.rect,
                entry,
                &cfg,
                &theme,
                is_active,
                is_hovered,
                close_responses[i].as_ref().map(|r| (r.rect, r.hovered())),
            );

            // Клик.
            if resp.clicked() {
                want_activate = Some(h.id);
            }
            if resp.double_clicked() {
                result = Some(TabAction::DoubleClicked(h.id));
            }
            if resp.secondary_clicked() {
                self.context_tab = Some(h.id);
                self.open_context_menu = true;
            } else {
                self.open_context_menu = false;
            }

            // Tooltip.
            if let Some(tt) = entry.item.tooltip() {
                let tt_owned = tt.to_owned();
                resp.clone().on_hover_text(tt_owned);
            }

            // Drag-reorder.
            if cfg.drag_reorder && !h.is_pinned {
                if resp.drag_started() {
                    self.drag_from = Some(h.idx);
                    if let Some(p) = resp.interact_pointer_pos() {
                        self.drag_start_x = p.x;
                    }
                    self.dragging = false;
                    self.drag_dx = 0.0;
                }
                if resp.dragged() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        self.drag_dx = p.x - self.drag_start_x;
                        if !self.dragging && self.drag_dx.abs() > cfg.drag_threshold {
                            self.dragging = true;
                        }
                    }
                }
                if resp.drag_stopped() {
                    if self.dragging {
                        // Определяем цель по позиции курсора.
                        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                            let mut target = h.idx;
                            for h2 in &self.hits {
                                if h2.is_pinned {
                                    continue;
                                }
                                if h2.rect.contains(p) {
                                    target = h2.idx;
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

            // Крестик.
            if let Some(close_resp) = &close_responses[i] {
                if close_resp.clicked() {
                    want_close = Some(h.id);
                }
            }
        }

        // Разделитель под strip.
        let sep_y = strip_rect.bottom() - 1.0;
        painter.hline(
            strip_rect.x_range(),
            sep_y,
            Stroke::new(1.0, theme.separator),
        );
        // «Мостик» под активной вкладкой — визуально сливаем с содержимым.
        if let Some(active_id) = self.active {
            if let Some(h) = self.hits.iter().find(|h| h.id == active_id) {
                painter.hline(
                    h.rect.left()..=h.rect.right(),
                    sep_y,
                    Stroke::new(2.0, theme.tab_bg_active),
                );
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
            // Popup со списком скрытых.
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
            if cfg.confirm_close {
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
                    // Симметричный футер: «Отмена» жмётся к левому краю,
                    // «Закрыть» — к правому. Расстояние до своих краёв равное.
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

        // «Призрак» перетаскиваемой вкладки — тонкое подчёркивание.
        if self.dragging {
            if let Some(from) = self.drag_from
                && let Some(h) = self.hits.iter().find(|h| h.idx == from)
            {
                painter.rect_stroke(
                    h.rect,
                    CornerRadius::same(cfg.corner_radius as u8),
                    Stroke::new(2.0, theme.accent),
                    StrokeKind::Inside,
                );
            }
        }

        // Оставляем максимум одно действие. Приоритет: reordered > closed > activated > double.
        result
    }
}

// ─── Отрисовка вкладки ─────────────────────────────────────────────

fn draw_tab<T: TabItem>(
    painter: &egui::Painter,
    rect: Rect,
    entry: &Entry<T>,
    cfg: &TabControlConfig,
    theme: &TabTheme,
    is_active: bool,
    is_hovered: bool,
    close: Option<(Rect, bool)>,
) {
    // Фон.
    let bg = if is_active {
        theme.tab_bg_active
    } else if is_hovered {
        theme.tab_bg_hover
    } else {
        theme.tab_bg
    };
    let radius = cfg.corner_radius as u8;
    // «Наплыв» вниз на разделитель, если активная — визуально сливаем с телом.
    let rect_drawn = if is_active {
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.max.y + 2.0))
    } else {
        rect
    };
    painter.rect_filled(
        rect_drawn,
        CornerRadius {
            nw: radius,
            ne: radius,
            sw: 0,
            se: 0,
        },
        bg,
    );

    // Полоска-акцент сверху для активной.
    if is_active {
        let accent = entry
            .item
            .tab_color()
            .map(|[r, g, b]| Color32::from_rgb(r, g, b))
            .unwrap_or(theme.accent);
        let accent_rect = Rect::from_min_max(
            rect.left_top(),
            Pos2::new(rect.right(), rect.top() + cfg.accent_bar_h),
        );
        painter.rect_filled(accent_rect, CornerRadius::ZERO, accent);
    }

    // Внутреннее расположение: [dot] [icon] title [badge] [close]
    let mut x = rect.left() + cfg.tab_padding_h;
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
    // Ограничим по правому краю: до бейджа/крестика.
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
    // Обрезка через клиппинг painter'а по rect.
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

    // Крестик. Всегда красный, hover — масштаб +20 %, без квадратного фона.
    if let Some((crect, hover)) = close {
        if matches!(entry.item.status(), TabStatus::Dirty) {
            // Dirty-индикатор — точка вместо крестика.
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

/// Нарисовать крестик как две диагональные линии (без фонового прямоугольника).
///
/// `size` — визуальный размер крестика в пикселях (не click-target). Толщина
/// линии подрастает вместе с размером, чтобы крестик не «истоньчал» при
/// hover-масштабе.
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
            StrokeKind::Inside,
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
