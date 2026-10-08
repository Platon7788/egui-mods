//! Флейм-граф окна (icicle, корни сверху) по `CallTree` сверху вниз:
//! ширина узла — доля `total_ns`, узлы уже `ProfConfig::lod_px` не
//! рисуются (вместе с поддеревом), так что работа ограничена пикселями.
//! Клик — фокус на узле (он занимает всю ширину), двойной клик — к
//! исходнику, ПКМ — меню. Пересборка — по ключу `(поколение, окно,
//! поток)` с троттлингом. Область — окно или выделенный диапазон
//! ([`crate::ViewScope`]; выделение считается в фоне,
//! [`crate::range_jobs`]).

use std::fmt::Write as _;
use std::sync::Arc;

use egui::epaint::Mesh;
use egui::{
    Id, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
    WidgetType, pos2, vec2,
};
use egui_mods_core::text::ink_center_y;
use prof_core::{CallTree, Capture, LocationId, TimeRange};

use crate::config::ProfConfig;
use crate::events::{ProfEvents, ViewScope};
use crate::fmt::write_duration;
use crate::range_jobs::{Output, Slot, Task};
use crate::state::{ProfState, take_mesh};
use crate::theme::ProfTheme;
use crate::timeline::{label_galley, label_text, source_link, write_count};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Key {
    generation: u64,
    range: TimeRange,
    thread: Option<u32>,
    scope: ViewScope,
}

/// Область флейм-графа и дерева вызовов сохраняется без подмены истории окном.
pub(crate) fn window_or_selection(scope: ViewScope) -> ViewScope {
    scope
}

/// Переключатель области «Окно / Выделение / История» в шапке вида.
pub(crate) fn scope_switch(ui: &mut Ui, theme: &ProfTheme, scope: &mut ViewScope) {
    let mut s = window_or_selection(*scope);
    ui.selectable_value(
        &mut s,
        ViewScope::Window,
        theme.strings.scope_window.as_ref(),
    );
    ui.selectable_value(
        &mut s,
        ViewScope::Selection,
        theme.strings.scope_selection.as_ref(),
    );
    ui.selectable_value(
        &mut s,
        ViewScope::History,
        theme.strings.scope_history.as_ref(),
    );
    if s != window_or_selection(*scope) {
        *scope = s;
    }
}

#[derive(Debug, Default)]
pub(crate) struct FlameView {
    tree: CallTree,
    key: Option<Key>,
    result_key: Option<Key>,
    /// Дерево выделения в фоне (id задачи).
    pending: Option<u64>,
    error: Option<String>,
    pending_context: Option<(u64, Option<TimeRange>)>,
    result_context: Option<(u64, Option<TimeRange>)>,
    last: f64,
    /// Путь колсайтов узла в фокусе (переживает пересборку).
    focus: Vec<LocationId>,
    stack: Vec<(u32, f32, f32, usize)>,
    mesh: Option<Arc<Mesh>>,
    scroll_y: f32,
    menu: Option<u32>,
    pub thread: Option<u32>,
}

impl FlameView {
    pub(crate) fn result_thread(&self) -> Option<Option<u32>> {
        self.result_key.map(|key| key.thread)
    }

    pub(crate) fn status(&self) -> crate::range_jobs::AnalysisStatus<'_> {
        (
            self.pending.is_some(),
            self.error.as_deref(),
            self.result_context,
        )
    }

    pub(crate) fn stale(&self, st: &ProfState, cap: &Capture) -> bool {
        let scope = st.flame_scope;
        let range = st
            .scope_range(scope)
            .or_else(|| (scope == ViewScope::History).then(|| cap.time_range()));
        let expected = range.map(|range| Key {
            generation: st.scope_gen(cap, scope),
            range,
            thread: self.thread,
            scope,
        });
        self.result_key.is_some()
            && (self.result_key != expected || self.pending.is_some() || self.error.is_some())
    }

    pub fn invalidate(&mut self) {
        self.key = None;
        self.result_key = None;
        self.pending = None;
        self.error = None;
        self.pending_context = None;
        self.result_context = None;
        self.last = f64::NEG_INFINITY;
        self.menu = None;
    }

    /// Узел фокуса по пути колсайтов.
    fn focus_node(&self) -> Option<u32> {
        let mut level: &[u32] = self.tree.roots();
        let mut found = None;
        for loc in &self.focus {
            let n = *level
                .iter()
                .find(|&&n| self.tree.node(n).is_some_and(|x| x.location == *loc))?;
            found = Some(n);
            level = self.tree.children(n);
        }
        found
    }
}

pub(crate) fn show(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let head_h = 24.0;
    let head = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    let mut reset = false;
    let busy = st.range_jobs.busy(Slot::Flame) && st.flame.pending.is_some();
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                scope_switch(ui, theme, &mut st.flame_scope);
                ui.separator();
                if let Some(error) = &st.flame.error {
                    ui.label(
                        egui::RichText::new(format!(
                            "{}: {error} · {}",
                            theme.strings.job_failed,
                            if st.flame.result_context.is_some() {
                                theme.strings.result_stale.as_ref()
                            } else {
                                ""
                            }
                        ))
                        .color(theme.msg_error),
                    );
                    if ui.button(theme.strings.recompute.as_ref()).clicked() {
                        st.flame.key = None;
                    }
                }
                if busy {
                    ui.label(
                        RichText::new(theme.strings.computing.as_ref()).color(theme.text_weak),
                    );
                    ui.separator();
                }
                crate::stats::thread_combo(
                    ui,
                    id.with("flame-thread"),
                    cap,
                    theme,
                    &mut st.flame.thread,
                );
                if !st.flame.focus.is_empty() {
                    ui.separator();
                    reset = ui.button(theme.strings.reset_focus.as_ref()).clicked();
                    let mut s = String::new();
                    for (i, l) in st.flame.focus.iter().enumerate() {
                        if i > 0 {
                            s.push_str(" › ");
                        }
                        s.push_str(
                            cap.location(*l)
                                .map_or("?", |l| label_text(&l.name, &l.function)),
                        );
                    }
                    ui.label(RichText::new(s).color(theme.text_weak));
                }
            });
        },
    );
    if reset {
        st.flame.focus.clear();
    }
    let canvas = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    let painter = ui.painter_at(canvas);
    painter.rect_filled(canvas, 0.0, theme.lane_bg);
    if canvas.width() < 4.0 || canvas.height() < 4.0 {
        return;
    }

    // Пересборка дерева.
    if st.flame.thread.is_some_and(|t| cap.lane(t).is_none()) {
        st.flame.thread = None;
    }
    let scope = window_or_selection(st.flame_scope);
    let range = st
        .scope_range(scope)
        .or_else(|| (scope == ViewScope::History).then(|| cap.time_range()));
    let key = range.map(|range| Key {
        generation: st.scope_gen(cap, scope),
        range,
        thread: st.flame.thread,
        scope,
    });
    let throttle = f64::from(cfg.stats_throttle_ms) / 1000.0;
    let fv = &mut st.flame;
    if fv.key != key {
        let elapsed = st.now_time - fv.last;
        let urgent = match (fv.key, key) {
            (Some(a), Some(b)) => {
                a.thread != b.thread
                    || a.scope != b.scope
                    || (scope == ViewScope::Selection && a.range != b.range)
            }
            _ => true,
        };
        // Допуск — кадр (см. `ProfState::wake_slack`).
        if urgent || (fv.pending.is_none() && elapsed >= throttle - st.wake_slack) {
            fv.pending = None;
            fv.pending_context = Some((
                cap.generation(),
                if scope == ViewScope::History {
                    None
                } else {
                    range
                },
            ));
            match key {
                Some(k) => {
                    let task = Task::Tree {
                        range: k.range,
                        thread: k.thread,
                    };
                    fv.pending = Some(st.range_jobs.submit(ui.ctx(), cap, Slot::Flame, task));
                }
                None => {
                    st.range_jobs.cancel(Slot::Flame);
                    fv.result_context = None;
                    fv.result_key = None;
                    fv.pending_context = None;
                    fv.tree = CallTree::default();
                    st.debug.flame_rebuilds += 1;
                }
            }
            fv.error = None;
            fv.key = key;
            fv.last = st.now_time;
            fv.menu = None;
        } else if fv.pending.is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    (throttle - elapsed).max(0.0),
                ));
        }
    }
    if let Some(id) = fv.pending
        && let Some(output) = st.range_jobs.take(Slot::Flame, id)
    {
        fv.pending = None;
        match output {
            Output::Tree(tree) => {
                fv.result_context = fv.pending_context.take();
                fv.result_key = fv.key;
                fv.tree = tree;
                fv.error = None;
                fv.menu = None;
                st.debug.flame_rebuilds += 1;
            }
            Output::Failed(error) => fv.error = Some(error),
            _ => unreachable!("слот дерева"),
        }
    }
    if scope == ViewScope::Selection && range.is_none() {
        painter.text(
            canvas.center(),
            egui::Align2::CENTER_CENTER,
            theme.strings.no_selection.as_ref(),
            theme.font_ui.clone(),
            theme.text_weak,
        );
        return;
    }

    let resp = ui.interact(canvas, id.with("flame"), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Other, true, theme.strings.a11y_flame.as_ref())
    });
    if resp.contains_pointer() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy != 0.0 {
            st.flame.scroll_y -= dy;
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }
    let row_h = cfg.row_h;
    let pointer = resp.hover_pos();
    let search = !st.search_lower.is_empty();

    // Раскладка и отрисовка — стеком, без рекурсии.
    // Путь фокуса, которого нет в окне, не сбрасывается: рисуем корни, а
    // фокус вернётся, когда путь снова появится.
    let focus = st.flame.focus_node();
    let mesh_idx = painter.add(Shape::Noop);
    let mut mesh_arc = st.flame.mesh.take().unwrap_or_default();
    let mut hovered: Option<(u32, Rect)> = None;
    let mut max_depth = 0usize;
    let top = canvas.top() - st.flame.scroll_y;
    let font_label = cfg.density.label_font(&theme.font_label);
    st.labels
        .validate(&painter, &font_label, cfg.max_label_cache);
    {
        let mesh = take_mesh(&mut mesh_arc);
        let fv = &mut st.flame;
        fv.stack.clear();
        match focus {
            Some(f) => fv.stack.push((f, canvas.left(), canvas.width(), 0)),
            None => {
                let total = fv.tree.total_ns().max(1) as f32;
                let mut x = canvas.left();
                for &r in fv.tree.roots() {
                    let w =
                        fv.tree.node(r).map_or(0.0, |n| n.total_ns as f32 / total) * canvas.width();
                    fv.stack.push((r, x, w, 0));
                    x += w;
                }
            }
        }
        while let Some((n, x, w, depth)) = fv.stack.pop() {
            if w < cfg.lod_px {
                continue;
            }
            let Some(node) = fv.tree.node(n).copied() else {
                continue;
            };
            max_depth = max_depth.max(depth + 1);
            let y0 = top + depth as f32 * row_h;
            let r = Rect::from_min_max(
                pos2(x, y0),
                pos2(x + w - if w >= 4.0 { 1.0 } else { 0.0 }, y0 + row_h - 1.0),
            );
            if y0 <= canvas.bottom() && y0 + row_h >= canvas.top() {
                let info = st.locs.get(cap, theme, node.location);
                let dimmed = search
                    && !node
                        .location
                        .index()
                        .and_then(|i| st.mask.get(i).copied())
                        .unwrap_or(false);
                let (fill, ink) = match info {
                    Some(i) if dimmed => (i.dim, i.dim_ink),
                    Some(i) => (i.color, i.ink),
                    None => (theme.bar_unknown, theme.text_on_light),
                };
                mesh.add_colored_rect(r, fill);
                if st.selected_location == Some(node.location) {
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(1.0, theme.location_outline),
                        StrokeKind::Inside,
                    );
                }
                if pointer.is_some_and(|p| r.contains(p)) {
                    hovered = Some((n, r));
                }
                let avail = r.width() - 6.0;
                if r.width() >= cfg.min_label_px && avail > 6.0 {
                    let name = cap
                        .location(node.location)
                        .map_or("?", |l| label_text(&l.name, &l.function));
                    if let Some(g) = label_galley(
                        &painter,
                        &mut st.labels,
                        &mut st.debug.label_layouts,
                        node.location,
                        name,
                        avail,
                        &font_label,
                    ) {
                        let y = r.center().y - ink_center_y(&g);
                        painter.galley(pos2(r.left() + 3.0, y), g, ink);
                    }
                }
            }
            // Дети — слева направо (в стек — справа налево).
            let children = fv.tree.children(n);
            let parent_total = node.total_ns.max(1) as f32;
            let mut cx = x;
            let start = fv.stack.len();
            for &c in children {
                let Some(cn) = fv.tree.node(c) else { continue };
                let cw = (cn.total_ns as f32 / parent_total * w).min(x + w - cx);
                if cw <= 0.0 {
                    break;
                }
                fv.stack.push((c, cx, cw, depth + 1));
                cx += cw;
            }
            fv.stack[start..].reverse();
        }
    }
    // Меш — на место заглушки, под подписями и контурами.
    painter.set(mesh_idx, Shape::mesh(Arc::clone(&mesh_arc)));
    st.flame.mesh = Some(mesh_arc);
    let content_h = max_depth as f32 * row_h;
    st.flame.scroll_y = st
        .flame
        .scroll_y
        .clamp(0.0, (content_h - canvas.height()).max(0.0));

    if let Some((_, r)) = hovered {
        painter.rect_stroke(
            r,
            0.0,
            Stroke::new(1.0, theme.hover_outline),
            StrokeKind::Outside,
        );
    }
    let hovered = hovered.map(|h| h.0);
    if resp.clicked() {
        match hovered {
            Some(n) => {
                st.flame.focus = st.flame.tree.path(n);
                if let Some(node) = st.flame.tree.node(n) {
                    st.pick_location(Some(node.location), ev);
                }
            }
            None => st.flame.focus.clear(),
        }
    }
    if resp.double_clicked()
        && let Some(node) = hovered.and_then(|n| st.flame.tree.node(n))
    {
        ev.go_to_source = source_link(cap, node.location);
    }
    if resp.secondary_clicked() {
        st.flame.menu = hovered;
    }
    if let Some(n) = hovered
        && let Some(node) = st.flame.tree.node(n).copied()
    {
        let total = st.flame.tree.total_ns().max(1);
        let _ = resp.clone().on_hover_ui_at_pointer(|ui| {
            ui.label(
                RichText::new(cap.location(node.location).map_or("?", |l| l.name.as_ref()))
                    .strong(),
            );
            let mut s = String::new();
            let _ = write!(s, "{} ", theme.strings.total);
            write_duration(&mut s, node.total_ns);
            let _ = write!(s, " · {} ", theme.strings.self_time);
            write_duration(&mut s, node.self_ns);
            let _ = write!(s, " · {:.1}%", node.total_ns as f64 / total as f64 * 100.0);
            ui.label(s.as_str());
            s.clear();
            write_count(&mut s, usize::try_from(node.count).unwrap_or(usize::MAX));
            let _ = write!(s, " {}", theme.strings.count);
            ui.label(RichText::new(s).color(theme.text_weak));
            if let Some(l) = cap.location(node.location) {
                ui.label(RichText::new(format!("{}:{}", l.file, l.line)).color(theme.text_weak));
            }
        });
    }
    let _ = resp.context_menu(|ui| {
        let Some(node) = st.flame.menu.and_then(|n| st.flame.tree.node(n)).copied() else {
            if ui.button(theme.strings.reset_focus.as_ref()).clicked() {
                st.flame.focus.clear();
                ui.close();
            }
            return;
        };
        if ui.button(theme.strings.go_to_source.as_ref()).clicked() {
            ev.go_to_source = source_link(cap, node.location);
            ui.close();
        }
        if ui.button(theme.strings.select_location.as_ref()).clicked() {
            st.pick_location(Some(node.location), ev);
            ui.close();
        }
        if ui.button(theme.strings.reset_focus.as_ref()).clicked() {
            st.flame.focus.clear();
            ui.close();
        }
    });
}
