//! Вид `Rail`: рейка значков разделов (группы `Nav`) с закреплённым низом;
//! панель дерева активного раздела — Задача 10.
//!
//! Устройство кадра:
//! 0. сочетания клавиш пунктов (`common::shortcut`) — первыми; сочетание
//!    пункта другого раздела делает этот раздел активным;
//! 1. клавиатура (`strip::Strip::keys`) — по строкам и фокусу начала кадра,
//!    до рисования;
//! 2. раскладка: разделы сверху (прокрутка без полосы — рейка узкая),
//!    кнопки закреплённого низа прижаты к низу;
//! 3. строки — общий рисунок `common::row` в режиме рейки (значок на оси,
//!    без значка — первая буква, бейдж — точкой), подсказки — общий слой
//!    `common::tip`;
//! 4. клик применяется после рисования; изменённое состояние просит ровно
//!    один кадр перерисовки.

mod strip;

use std::fmt::Debug;
use std::hash::Hash;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Align, Id, Layout, Rect, Role, ScrollArea, Sense, Stroke, TextStyle, Ui, UiBuilder, pos2, vec2,
};
use egui_mods_core::sanitize::finite_or;

use crate::common::row::{self, Look};
use crate::common::{PINNED_GAP, report_width, shortcut, take_keys, tip, view_key};
use crate::model::{Nav, NavId, NodeRef};
use crate::rows::Row;
use crate::sidebar::NavOutput;
use crate::state::NavState;
use crate::style::{NavStyle, Side};

use strip::Strip;

/// Память рейки между кадрами (временные данные egui, не `NavState`).
#[derive(Clone, Debug, Default)]
struct Mem {
    /// Строка под курсором и время начала наведения (подсказка).
    tip: Option<(NavId, f64)>,
    /// `NavOutput::width` прошлого кадра: при смене — один кадр.
    last_width: Option<f32>,
}

/// Рейка разделов: значки групп `Nav` на общей оси, закреплённая нижняя
/// группа внизу. Рисуется в переданном `Ui` (не владеет `Panel`).
///
/// Раздел — группа (`Group::icon`, `Group::badge`, `Group::action`): клик
/// делает раздел активным (`NavState::section` по ключу вида) и выбирает его
/// первый видимый включённый пункт с действием (без пунктов — действие
/// самой группы), возвращая действие в `NavOutput::action`. Пункты
/// закреплённой группы — кнопки действий: клик выбирает пункт и возвращает
/// его действие, активный раздел не меняется. Метка выбора стоит у раздела
/// выбранного пункта (или у кнопки низа), без выбора — у активного раздела.
///
/// Рейка — одна точка остановки Tab (у строки с меткой, иначе у активного
/// раздела), дальше Up/Down/Home/End по разделам и кнопкам низа,
/// Enter/Space — как клик. AccessKit: разделы — `Role::Tab` внутри
/// `Role::TabList` (`selected` у активного), кнопки низа — `Role::Button`.
///
/// Режимы `NavMode` рейка пока не читает: она всегда видна шириной
/// `NavStyle::mini_width` (режимы и сворачивание панели — Задача 10).
#[derive(Clone, Debug)]
pub struct Rail {
    id: Id,
    key: String,
    style: Option<NavStyle>,
    side: Side,
    shortcuts: bool,
    tooltips: bool,
    // Поля панели дерева раздела — Задача 10; пока только хранятся.
    panel: bool,
    panel_collapsible: bool,
    resizable: bool,
    snap: Option<f32>,
    toggle_labels: [String; 2],
}

impl Rail {
    /// Рейка; `id_salt` отличает виды друг от друга.
    ///
    /// Ключ вида в `NavState` (активный раздел, режим, ширина) — `id_salt` в
    /// форме `Debug`, у строки без кавычек: `Rail::new("main")` →
    /// `state.section("main")`.
    #[must_use]
    pub fn new(id_salt: impl Hash + Debug) -> Self {
        let key = view_key(&id_salt);
        Self {
            id: Id::unique(("egui_nav_rail", id_salt)),
            key,
            style: None,
            side: Side::Left,
            shortcuts: true,
            tooltips: false,
            panel: true,
            panel_collapsible: false,
            resizable: false,
            snap: None,
            toggle_labels: ["Свернуть панель".to_owned(), "Развернуть панель".to_owned()],
        }
    }

    /// Метрики и цвета; без вызова — `NavStyle::from_visuals` текущего `Ui`.
    /// Ширина рейки — `mini_width`, ось значков — её середина.
    #[must_use]
    pub fn style(mut self, style: NavStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Сторона окна: метка выбора стоит у внешнего края, подсказки — со
    /// стороны контента.
    #[must_use]
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Обрабатывать сочетания клавиш пунктов (`Item::shortcut`; по умолчанию
    /// включено) — по всему `Nav`, как у `Sidebar::shortcuts`. Сочетание
    /// пункта другого раздела выбирает пункт и делает его раздел активным.
    /// Один вид на `Nav` держит сочетания: второму — `.shortcuts(false)`.
    #[must_use]
    pub fn shortcuts(mut self, on: bool) -> Self {
        self.shortcuts = on;
        self
    }

    /// Подсказки с названием раздела (кнопки низа — пункта) у значков рейки
    /// после `tooltip_delay` наведения (по умолчанию выключено). Свой слой,
    /// как у `Sidebar`: показанная подсказка кадров не просит.
    #[must_use]
    pub fn tooltips(mut self, on: bool) -> Self {
        self.tooltips = on;
        self
    }

    /// Панель дерева активного раздела рядом с рейкой (по умолчанию
    /// включено; `false` — только рейка). Панель дерева раздела — Задача 10:
    /// пока `panel(true)` рисует то же, что `panel(false)`.
    #[must_use]
    pub fn panel(mut self, on: bool) -> Self {
        self.panel = on;
        self
    }

    /// Кнопка в заголовке панели сворачивает панель, оставляя рейку (по
    /// умолчанию выключено). Действует на панель дерева — Задача 10; пока
    /// только хранится.
    #[must_use]
    pub fn panel_collapsible(mut self, on: bool) -> Self {
        self.panel_collapsible = on;
        self
    }

    /// Ширина панели тянется мышью за её кромку (по умолчанию выключено).
    /// Действует на панель дерева — Задача 10; пока только хранится.
    #[must_use]
    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }

    /// Шаг привязки ширины панели при перетаскивании кромки (`None` — без
    /// привязки). Действует на панель дерева — Задача 10; пока только
    /// хранится.
    #[must_use]
    pub fn snap(mut self, step: Option<f32>) -> Self {
        self.snap = step;
        self
    }

    /// Доступные имена (AccessKit) кнопки сворачивания панели: «свернуть» и
    /// «развернуть». По умолчанию — «Свернуть панель» / «Развернуть
    /// панель». Действует на панель дерева — Задача 10; пока только
    /// хранится.
    #[must_use]
    pub fn toggle_labels(mut self, collapse: impl Into<String>, expand: impl Into<String>) -> Self {
        self.toggle_labels = [collapse.into(), expand.into()];
        self
    }

    /// Идентификатор egui строки с id `id`.
    fn row_id(&self, id: &NavId) -> Id {
        self.id.with(("row", id.as_str()))
    }

    /// Рисует рейку в `ui` и применяет клик/клавиатуру к `state`.
    ///
    /// `NavOutput::width` — желаемая ширина (`mini_width`), не зависит от
    /// ширины `Ui`; при её смене рейка просит один кадр. `mode_changed`
    /// пока всегда `false`.
    pub fn show<A: Clone>(&self, ui: &mut Ui, nav: &Nav<A>, state: &mut NavState) -> NavOutput<A> {
        let style = self
            .style
            .unwrap_or_else(|| NavStyle::from_visuals(ui.visuals()))
            .normalized();
        let ctx = ui.ctx().clone();
        let mem_id = self.id.with("mem");
        let mut mem: Mem = ctx.data_mut(|d| d.get_temp(mem_id)).unwrap_or_default();
        let before = state.selected().cloned();
        let mut s = Strip::new(nav);

        // 0. Сочетания пунктов — до всего.
        let shortcut_action = if self.shortcuts {
            shortcut::consume(&ctx, nav, state)
        } else {
            None
        };
        if shortcut_action.is_some() {
            s.follow_selection(state, &self.key);
        }

        // 1. Клавиатура — только когда фокус на одной из строк рейки.
        let focused = ctx.memory(|m| m.focused());
        let current = focused
            .and_then(|f| s.rows().find(|r| self.row_id(&r.id) == f))
            .map(|r| r.id.clone());
        let focus_inside = current.is_some();
        if let Some(current) = current {
            let keys = take_keys(&ctx);
            if let Some(target) = s.keys(state, &self.key, &keys, current) {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&target)));
            }
        }

        let active = s.active(state, &self.key);
        let marked = s.marked(state, active.as_ref());
        // Единая точка остановки Tab: строка с фокусом, иначе помеченная
        // доступная, иначе активный раздел, иначе первая доступная.
        let focused = ctx.memory(|m| m.focused());
        let tab_stop = s
            .rows()
            .find(|r| Some(self.row_id(&r.id)) == focused)
            .or_else(|| {
                s.rows()
                    .find(|r| r.enabled && Some(&r.id) == marked.as_ref())
            })
            .or_else(|| {
                s.rows()
                    .find(|r| r.enabled && Some(&r.id) == active.as_ref())
            })
            .or_else(|| s.rows().find(|r| r.enabled))
            .map(|r| r.id.clone());

        // 2. Раскладка. Ширина — рейка; нарисованная не шире `Ui`.
        let width = style.mini_width;
        let drawn_w = width.min(finite_or(ui.available_width(), width).max(0.0));
        let row_h = style.row_height;
        let pinned_h = if s.pinned.is_empty() {
            0.0
        } else {
            PINNED_GAP + row_h * s.pinned.len() as f32
        };
        let content_h = row_h * s.sections.len() as f32 + pinned_h;
        let avail_h = ui.available_height();
        let h = if avail_h.is_finite() {
            avail_h.max(0.0)
        } else {
            content_h
        };
        let (rect, _) = ui.allocate_exact_size(vec2(drawn_w, h), Sense::hover());
        let clip = rect.intersect(ui.clip_rect());
        // Закреплённый низ важнее разделов.
        let pinned_h = pinned_h.min(h);
        let pinned_rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - pinned_h), rect.max);
        let sections_rect = Rect::from_min_max(rect.min, pos2(rect.right(), pinned_rect.top()));
        ui.painter()
            .with_clip_rect(clip)
            .rect_filled(rect, 0.0, style.bg);

        let body = TextStyle::Body.resolve(ui.style());
        let mut look = Look {
            style: &style,
            base: self.id,
            font: body.clone(),
            title_font: body.clone(),
            badge_font: body,
            has_icons: true,
            side: self.side,
            // AccessKit `selected` у разделов — активный раздел.
            selected: active.clone(),
            marked,
            tab_stop,
            mini: true,
            role: Role::Tab,
        };

        // 3. Строки.
        let mut clicked: Option<NavId> = None;
        let mut hovered = false;
        let lookup = &s.lookup;
        let mut draw = |ui: &mut Ui, rows: &[Row], look: &Look<'_>| {
            for r in rows {
                let (_, rr) = ui.allocate_space(vec2(ui.available_width(), row_h));
                let Some(node) = lookup.get(&r.id) else {
                    continue;
                };
                let resp = row::paint(ui, rr, r, node, look);
                if resp.clicked() {
                    clicked = Some(r.id.clone());
                }
                if self.tooltips {
                    let label = match node.node {
                        NodeRef::Group(g) => g.title.as_str(),
                        NodeRef::Item(i) => i.label.as_str(),
                    };
                    hovered |= tip::show(&resp, &r.id, label, look, &mut mem.tip);
                }
            }
        };
        // Разделы — `TabList`; область строится и при нулевой высоте, чтобы
        // разделы оставались в AccessKit и держали фокус.
        {
            let mut list_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt(self.id.with("sections"))
                    .max_rect(sections_rect)
                    .layout(Layout::top_down(Align::Min))
                    .accessibility_role(Role::TabList),
            );
            list_ui.set_clip_rect(sections_rect.intersect(clip));
            ScrollArea::vertical()
                .id_salt(self.id.with("scroll"))
                .auto_shrink([false, false])
                .max_height(sections_rect.height())
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                .show(&mut list_ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    draw(ui, &s.sections, &look);
                });
        }
        if pinned_h > 0.0 {
            let mut pinned_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt(self.id.with("pinned"))
                    .max_rect(pinned_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            pinned_ui.set_clip_rect(pinned_rect.intersect(clip));
            pinned_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let y = pinned_rect.top() + PINNED_GAP / 2.0;
            pinned_ui
                .painter()
                .hline(pinned_rect.x_range(), y, Stroke::new(1.0, style.line));
            pinned_ui.add_space(PINNED_GAP);
            look.role = Role::Button;
            look.selected = state.selected().cloned();
            draw(&mut pinned_ui, &s.pinned, &look);
        }

        // Task 10: панель дерева раздела (`self.panel`) рисуется здесь, справа
        // от рейки (слева при `Side::Right`); её поля `panel_collapsible`,
        // `resizable`, `snap`, `toggle_labels` пока только хранятся.

        // 4. Клик — после рисования; изменённое состояние — один кадр.
        if let Some(id) = clicked {
            s.click(state, &self.key, &id);
            // Фокус клавиатуры был в рейке — он переходит на кликнутую
            // строку, а не теряется (egui снимает его при клике мимо).
            if focus_inside {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&id)));
            }
            if s.changed {
                ctx.request_repaint();
            }
        }
        if !hovered {
            mem.tip = None;
        }
        report_width(&ctx, &mut mem.last_width, width);
        ctx.data_mut(|d| d.insert_temp(mem_id, mem));

        NavOutput {
            // Клик/клавиатура этого кадра идут после сочетания и важнее.
            action: s.action.or(shortcut_action),
            selected_changed: state.selected() != before.as_ref(),
            mode_changed: false,
            width,
            used_rect: rect,
        }
    }
}
