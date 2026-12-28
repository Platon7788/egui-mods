//! Вид `Rail`: рейка значков разделов (группы `Nav`) с закреплённым низом и
//! панель дерева активного раздела рядом с ней.
//!
//! Устройство кадра:
//! 0. сочетания клавиш пунктов (`common::shortcut`) — первыми, в любом
//!    режиме, включая `Hidden`; сочетание пункта другого раздела делает этот
//!    раздел активным;
//! 1. клавиатура — по строкам и фокусу начала кадра, до рисования: рейка
//!    (`strip::Strip::keys`) или дерево панели (`panel::keys`, общая
//!    клавиатура дерева `common::keyboard`); `Right` на рейке уводит фокус в
//!    панель, `Left` у корня дерева и Esc в панели — обратно на рейку;
//! 2. ширина: рейка `mini_width` плюс панель (в `Expanded`) через
//!    `animate_value_with_time`, как у `Sidebar`; анимация сама
//!    останавливается;
//! 3. раскладка: рейка у внешнего края (`draw`), панель со стороны контента
//!    (`panel`) — заголовок с названием раздела и дерево в прокрутке; строки
//!    панели раскладываются по целевой ширине и обрезаются текущей;
//! 4. клик, кнопка сворачивания и кромка применяются после рисования;
//!    изменённое состояние просит ровно один кадр перерисовки.

mod draw;
mod panel;
mod strip;

use std::fmt::Debug;
use std::hash::Hash;

use egui::{Align, Id, Key, Layout, Rect, Role, Sense, Stroke, TextStyle, Ui, pos2, vec2};
use egui_mods_core::sanitize::{clamp_or, finite_or};

use crate::common::header::{self, Toggle};
use crate::common::lookup::Lookup;
use crate::common::row::{self, Look};
use crate::common::session::Session;
use crate::common::width::{self, WidthMem};
use crate::common::{NavOutput, PINNED_GAP, resize, shortcut, take_keys, view_key};
use crate::model::{Nav, NavId, NodeRef};
use crate::reorder;
use crate::state::{NavMode, NavState};
use crate::style::{NavStyle, Side};

use strip::Strip;

/// Память вида между кадрами (временные данные egui, не `NavState`).
#[derive(Clone, Debug, Default)]
struct Mem {
    /// Строка под курсором и время начала наведения (подсказка).
    tip: Option<(NavId, f64)>,
    /// Анимация ширины, последний видимый режим, сообщённая ширина.
    width: WidthMem,
    /// Ширина панели в начале перетаскивания кромки.
    drag_start: Option<f32>,
    /// Фокус в конце прошлого кадра был на строке панели: в кадре Esc egui
    /// снимает фокус до начала прохода, поэтому «был в панели» берётся
    /// отсюда.
    focus_in_panel: bool,
    /// Строка (рейки или панели) с фокусом в конце прошлого кадра: если она
    /// пропала не по клавише (скрыта, сменился раздел или режим), фокус
    /// переходит на ближайшую видимую строку, а не теряется.
    focus_row: Option<NavId>,
}

/// Рейка разделов и панель дерева активного раздела. Рисуется в переданном
/// `Ui` (не владеет `Panel`); рейка стоит у внешнего края (`side`), панель —
/// со стороны контента.
///
/// **Рейка.** Раздел — группа (`Group::icon`, `Group::badge`,
/// `Group::action`): клик делает раздел активным (`NavState::section` по
/// ключу вида) и выбирает его первый видимый включённый пункт с действием
/// (без пунктов — действие самой группы), возвращая действие в
/// `NavOutput::action`; если выбранный пункт уже лежит в этом разделе,
/// выбор сохраняется и действия нет. Пункты закреплённой группы — кнопки
/// действий: клик выбирает пункт и возвращает его действие, активный раздел
/// не меняется; кнопка без действия недоступна. Метка выбора стоит у
/// раздела выбранного пункта (или у кнопки низа), без выбора — у активного
/// раздела.
///
/// **Панель** (`panel(true)`, по умолчанию; режим `Expanded`): заголовок с
/// названием активного раздела, ниже — его дерево: дети группы любой
/// глубины, без строки-заголовка группы; раскрытие кликом и стрелками,
/// хранится в `NavState::open` — общее с `Sidebar` и между разделами.
/// Выбор, действие и клавиатура — как у `Sidebar`.
///
/// **Режимы** (`NavState::mode` по ключу вида): `Expanded` — рейка и панель,
/// `Mini` — только рейка, `Hidden` — ничего (с `auto_hide` — зона у края).
/// С `panel(false)` `Expanded` тоже только рейка.
///
/// **Клавиатура**: рейка и панель — две точки остановки Tab (сначала
/// рейка). Tab на рейке приходит на строку с меткой выбора, иначе на
/// активный раздел; в панели — на выбранную строку, иначе на первую.
/// Внутри — Up/Down/Home/End, Enter/Space; в панели ещё Left/Right
/// (свернуть/раскрыть, к родителю). `Right` на рейке — в панель; `Left` на
/// строке верхнего уровня, которую нечего сворачивать, и Esc в панели —
/// на рейку (на строку с меткой). AccessKit: разделы — `Role::Tab` внутри
/// `Role::TabList` (`selected` у активного), кнопки низа — `Role::Button`,
/// строки панели — `Role::TreeItem` внутри `Role::Tree` с названием
/// раздела.
#[derive(Clone, Debug)]
pub struct Rail {
    id: Id,
    key: String,
    style: Option<NavStyle>,
    side: Side,
    shortcuts: bool,
    tooltips: bool,
    panel: bool,
    panel_collapsible: bool,
    resizable: bool,
    snap: Option<f32>,
    auto_hide: bool,
    reorder: bool,
    toggle_labels: [String; 2],
}

impl Rail {
    /// Рейка; `id_salt` отличает виды друг от друга.
    ///
    /// Ключ вида в `NavState` (активный раздел, режим, ширина панели) —
    /// `id_salt` в форме `Debug`, у строки без кавычек: `Rail::new("main")`
    /// → `state.section("main")`.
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
            auto_hide: false,
            reorder: false,
            toggle_labels: header::default_toggle_labels(),
        }
    }

    /// Перетаскивание порядка мышью (по умолчанию выключено) — как
    /// `Sidebar::reorder`: разделы рейки с `Group::draggable(true)` — среди
    /// разделов, пункты панели с `Item::draggable(true)` — внутри дерева и на
    /// раздел рейки (`Into` — в другой раздел). Результат —
    /// `NavOutput::reorder`; `Nav`, выбор, раскрытие и активный раздел вид не
    /// меняет.
    #[must_use]
    pub fn reorder(mut self, on: bool) -> Self {
        self.reorder = on;
        self
    }

    /// Метрики и цвета; без вызова — `NavStyle::from_visuals` текущего `Ui`.
    /// Ширина рейки — `mini_width`, ось значков — её середина; ширина панели
    /// по умолчанию — `width` в пределах `min_width..=max_width`.
    #[must_use]
    pub fn style(mut self, style: NavStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Сторона окна: рейка и метка выбора — у внешнего края, панель и
    /// подсказки — со стороны контента. С `Side::Right` вид прижимается к
    /// правому краю `Ui`.
    #[must_use]
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Обрабатывать сочетания клавиш пунктов (`Item::shortcut`; по умолчанию
    /// включено) — по всему `Nav`, как у `Sidebar::shortcuts`, в любом
    /// режиме. Сочетание пункта другого раздела выбирает пункт и делает его
    /// раздел активным. Один вид на `Nav` держит сочетания: второму —
    /// `.shortcuts(false)`.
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
    /// включено; `false` — только рейка в любом видимом режиме). С панелью
    /// над разделами рейки есть ячейка высотой `header_height` — вровень с
    /// заголовком панели.
    #[must_use]
    pub fn panel(mut self, on: bool) -> Self {
        self.panel = on;
        self
    }

    /// Кнопка в заголовке панели сворачивает панель, оставляя рейку
    /// (`Expanded → Mini`), кнопка в верхней ячейке рейки разворачивает её
    /// обратно; `NavOutput::mode_changed` (по умолчанию выключено).
    #[must_use]
    pub fn panel_collapsible(mut self, on: bool) -> Self {
        self.panel_collapsible = on;
        self
    }

    /// В `Expanded` ширина панели тянется мышью за внешнюю кромку вида
    /// (4 pt, со стороны контента; по умолчанию выключено). В
    /// `state.set_width` пишется ширина **панели** (без рейки), зажатая в
    /// `min_width..=max_width`. Только мышью, не точка остановки Tab.
    #[must_use]
    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }

    /// Шаг привязки ширины панели при перетаскивании кромки: ширина
    /// округляется до кратной шагу, затем зажимается. `None`, нечисловой,
    /// нулевой или отрицательный шаг — без привязки.
    #[must_use]
    pub fn snap(mut self, step: Option<f32>) -> Self {
        self.snap = step;
        self
    }

    /// В `Hidden` у края рисуется узкая зона (4 pt); наведение на неё
    /// возвращает последний видимый режим и ставит `mode_changed` — как
    /// `Sidebar::auto_hide`. По умолчанию выключено: в `Hidden` не рисуется
    /// ничего. Снова прячет вид приложение (`state.set_mode`).
    #[must_use]
    pub fn auto_hide(mut self, on: bool) -> Self {
        self.auto_hide = on;
        self
    }

    /// Доступные имена (AccessKit) кнопки сворачивания панели: «свернуть» и
    /// «развернуть». По умолчанию — «Свернуть панель» / «Развернуть
    /// панель».
    #[must_use]
    pub fn toggle_labels(mut self, collapse: impl Into<String>, expand: impl Into<String>) -> Self {
        self.toggle_labels = [collapse.into(), expand.into()];
        self
    }

    /// Идентификатор egui строки с id `id` (рейки или панели).
    fn row_id(&self, id: &NavId) -> Id {
        self.id.with(("row", id.as_str()))
    }

    /// Рисует вид в `ui` и применяет клик/клавиатуру к `state`.
    ///
    /// `NavOutput::width` — желаемая ширина: `mini_width` рейки плюс, если
    /// панель видна, ширина панели (`NavState::width` вида или
    /// `NavStyle::width`, зажатая в `min_width..=max_width`), с анимацией
    /// смены режима; в `Hidden` — 0 (с `auto_hide` — ширина зоны). Не
    /// зависит от ширины `Ui`; при её смене вид просит один кадр.
    pub fn show<A: Clone>(&self, ui: &mut Ui, nav: &Nav<A>, state: &mut NavState) -> NavOutput<A> {
        if self.side == Side::Right {
            // Внешний край — правый: раскладка справа налево прижимает вид
            // (и зону `auto_hide`) к нему.
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                self.show_in(ui, nav, state)
            })
            .inner
        } else {
            self.show_in(ui, nav, state)
        }
    }

    fn show_in<A: Clone>(&self, ui: &mut Ui, nav: &Nav<A>, state: &mut NavState) -> NavOutput<A> {
        let style = self
            .style
            .unwrap_or_else(|| NavStyle::from_visuals(ui.visuals()))
            .normalized();
        let ctx = ui.ctx().clone();
        let mem_id = self.id.with("mem");
        let mut mem: Mem = ctx.data_mut(|d| d.get_temp(mem_id)).unwrap_or_default();
        let anim_id = self.id.with("width");
        let before = state.selected().cloned();
        // Обход модели — один на кадр, общий у рейки, панели, сочетаний и
        // перетаскивания.
        let lookup = Lookup::new(nav);
        let mut s = Strip::new(&lookup);

        // 0. Сочетания пунктов — до всего, в том числе до раннего выхода
        // `Hidden`.
        let fired = if self.shortcuts {
            shortcut::consume(&ctx, &lookup, state)
        } else {
            None
        };
        if let Some((_, true)) = fired {
            s.follow_selection(state, &self.key);
        }
        let shortcut_action = fired.map(|(a, _)| a);

        let mode = state.mode(&self.key);
        if mode == NavMode::Hidden {
            mem.tip = None;
            mem.focus_in_panel = false;
            mem.focus_row = None;
            let h = width::hidden_frame(
                ui,
                &style,
                self.auto_hide,
                anim_id,
                &mut mem.width,
                state,
                &self.key,
            );
            ctx.data_mut(|d| d.insert_temp(mem_id, mem));
            return NavOutput {
                action: shortcut_action,
                selected_changed: state.selected() != before.as_ref(),
                mode_changed: h.revealed,
                width: h.wanted,
                used_rect: h.rect,
                reorder: None,
                dismissed: false,
            };
        }
        let show_panel = self.panel && mode == NavMode::Expanded;
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));

        // 1. Клавиатура: фокус либо на рейке, либо в панели.
        let focused = ctx.memory(|m| m.focused());
        let is_row = |id: &NavId| Some(self.row_id(id)) == focused;
        let in_rail = s.rows().find(|r| is_row(&r.id)).map(|r| r.id.clone());
        let mut to_panel = false;
        if let Some(cur) = in_rail.clone() {
            let keys = take_keys(&ctx);
            let (target, enter) = s.keys(state, &self.key, &keys, cur, show_panel);
            if let Some(t) = target {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&t)));
            }
            to_panel = enter;
        }
        let active = s.active(state, &self.key);
        let section = active.as_ref().filter(|_| show_panel);
        let mut p = Session::section(&lookup, state, section);

        // Строка с фокусом пропала не по клавише (скрыт пункт, сочетание или
        // приложение сменили раздел, панель свернулась): egui ещё держит её
        // id и снимет фокус в конце кадра — фокус переходит на ближайшего
        // видимого предка в панели, иначе на точку Tab панели (если фокус
        // был в ней и панель видна), иначе на рейку.
        if let Some(lost) = mem.focus_row.take()
            && focused == Some(self.row_id(&lost))
            && in_rail.is_none()
            && !p.rows.iter().any(|r| r.id == lost)
        {
            let marked = s.marked(p.state, active.as_ref());
            let panel_target = (mem.focus_in_panel && show_panel)
                .then(|| {
                    p.nearest_row(&lost)
                        .cloned()
                        .or_else(|| panel::tab_stop(&p, |_| false))
                })
                .flatten();
            let target =
                panel_target.or_else(|| s.tab_stop(|_| false, marked.as_ref(), active.as_ref()));
            if let Some(t) = target {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&t)));
            }
        }
        let focused = ctx.memory(|m| m.focused());
        let is_row = |id: &NavId| Some(self.row_id(id)) == focused;
        let in_panel = if in_rail.is_none() {
            p.rows.iter().find(|r| is_row(&r.id)).map(|r| r.id.clone())
        } else {
            None
        };
        let mut to_rail = false;
        if let Some(cur) = in_panel.clone() {
            let keys = take_keys(&ctx);
            let (target, left) = panel::keys(&keys, cur, &mut p);
            if let Some(t) = target {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&t)));
            }
            to_rail = left;
        }

        // Точки остановки Tab — по фокусу после клавиш.
        let marked = s.marked(p.state, active.as_ref());
        let focused = ctx.memory(|m| m.focused());
        let is_row = |id: &NavId| Some(self.row_id(id)) == focused;
        let rail_stop = s.tab_stop(is_row, marked.as_ref(), active.as_ref());
        let panel_stop = panel::tab_stop(&p, is_row);
        if to_panel && let Some(t) = &panel_stop {
            ctx.memory_mut(|m| m.request_focus(self.row_id(t)));
        }
        // Обратно на рейку: Left у корня, Esc в панели, панель пропала с
        // фокусом внутри.
        if (to_rail || (mem.focus_in_panel && (esc || !show_panel)))
            && let Some(t) = &rail_stop
        {
            ctx.memory_mut(|m| m.request_focus(self.row_id(t)));
        }

        // 2. Ширина: рейка + панель. Сохранённая ширина панели зажимается
        // при чтении. Смена режима анимируется, смена ширины в том же режиме
        // (кромка, приложение) — сразу.
        let rail_w = style.mini_width;
        let stored = clamp_or(
            p.state.width(&self.key).unwrap_or(style.width),
            style.min_width,
            style.max_width,
            style.width,
        );
        // Цель `Rail` — рейка плюс панель (в `NavState` — ширина панели).
        let target = if show_panel { rail_w + stored } else { rail_w };
        let anim_w = width::animated(&ctx, anim_id, &mut mem.width, mode, target, style.anim_secs);
        let avail_w = finite_or(ui.available_width(), target).max(0.0);
        let drawn_w = anim_w.min(avail_w);
        let panel_w = (target.min(avail_w).max(drawn_w) - rail_w).max(0.0);

        // 3. Раскладка.
        let row_h = style.row_height;
        let top_h = if self.panel { style.header_height } else { 0.0 };
        let pinned_h = if s.pinned.is_empty() {
            0.0
        } else {
            PINNED_GAP + row_h * s.pinned.len() as f32
        };
        let rail_h = top_h + row_h * s.sections.len() as f32 + pinned_h;
        let panel_h = style.header_height + row_h * p.rows.len() as f32;
        let avail_h = ui.available_height();
        let h = if avail_h.is_finite() {
            avail_h.max(0.0)
        } else {
            rail_h.max(if show_panel { panel_h } else { 0.0 })
        };
        let (rect, _) = ui.allocate_exact_size(vec2(drawn_w, h), Sense::hover());
        let clip = rect.intersect(ui.clip_rect());
        let (rail_rect, panel_rect) = match self.side {
            Side::Left => (
                Rect::from_min_size(rect.min, vec2(rail_w, h)),
                Rect::from_min_size(pos2(rect.left() + rail_w, rect.top()), vec2(panel_w, h)),
            ),
            Side::Right => {
                let x = rect.right() - rail_w;
                (
                    Rect::from_min_size(pos2(x, rect.top()), vec2(rail_w, h)),
                    Rect::from_min_size(pos2(x - panel_w, rect.top()), vec2(panel_w, h)),
                )
            }
        };
        let painter = ui.painter().with_clip_rect(clip);
        painter.rect_filled(rect, 0.0, style.panel_fill());

        // Перетаскивание порядка — только при `reorder(true)`; одно на рейку
        // и панель (пункт панели можно бросить на раздел рейки).
        let dnd = self
            .reorder
            .then(|| reorder::Frame::begin(&ctx, self.id, nav, &lookup));
        let body = TextStyle::Body.resolve(ui.style());
        let (title_font, badge_font) = row::fonts(&body);
        let toggle = |id| Toggle {
            id,
            collapse: &self.toggle_labels[0],
            expand: &self.toggle_labels[1],
        };
        let toggle_id = self.id.with("toggle");
        let mut rail_look = Look {
            style: &style,
            base: self.id,
            font: body.clone(),
            title_font: body.clone(),
            badge_font: body.clone(),
            has_icons: true,
            side: self.side,
            // AccessKit `selected` у разделов — активный раздел.
            selected: active.clone(),
            marked,
            tab_stop: rail_stop,
            mini: true,
            role: Role::Tab,
            indent_base: 1,
            dnd: dnd.as_ref(),
        };
        let rail_out = draw::paint(
            ui,
            draw::Rail {
                id: self.id,
                rect: rail_rect,
                clip,
                top_h,
                tooltips: self.tooltips,
                toggle: (self.panel && self.panel_collapsible && !show_panel)
                    .then(|| toggle(toggle_id)),
            },
            &s,
            &mut rail_look,
            &mut mem.tip,
        );

        let mut panel_out = None;
        if show_panel {
            let boundary = match self.side {
                Side::Left => panel_rect.left() + 0.5,
                Side::Right => panel_rect.right() - 0.5,
            };
            painter.vline(boundary, rect.y_range(), Stroke::new(1.0, style.line));
            let title = active
                .as_ref()
                .and_then(|a| p.lookup.get(a))
                .map(|n| match n.node {
                    NodeRef::Group(g) => g.title.clone(),
                    NodeRef::Item(i) => i.label.clone(),
                });
            let look = Look {
                style: &style,
                base: self.id,
                font: body.clone(),
                title_font: title_font.clone(),
                badge_font: badge_font.clone(),
                has_icons: active.as_ref().is_some_and(|a| panel::has_icons(&p, a)),
                side: self.side,
                selected: p.state.selected().cloned(),
                marked: p.state.selected().cloned(),
                tab_stop: panel_stop,
                mini: false,
                role: Role::TreeItem,
                indent_base: 0,
                dnd: dnd.as_ref(),
            };
            panel_out = Some(panel::paint(
                ui,
                self.id,
                panel_rect,
                panel_rect.intersect(clip),
                &p,
                title.as_deref(),
                &look,
                self.panel_collapsible.then(|| toggle(toggle_id)),
            ));
        }

        // Итог перетаскивания — после рейки и панели.
        let reorder = dnd.as_ref().and_then(|d| d.finish(ui, &lookup, &style));

        // 4. Клик, кнопка, кромка: состояние меняется после рисования —
        // один кадр, чтобы показать результат. Изменения клавиатуры и
        // сочетаний видны уже в этом кадре — флаги сбрасываются.
        s.changed = false;
        p.changed = false;
        let mut changed = false;
        let focus_inside = in_rail.is_some() || in_panel.is_some();
        let (panel_clicked, panel_toggle) =
            panel_out.map_or((None, None), |o| (o.clicked, o.toggle));
        if let Some(id) = &rail_out.clicked {
            s.click(p.state, &self.key, id);
        }
        if let Some(id) = &panel_clicked {
            p.click(id);
        }
        // Фокус клавиатуры был в виде — он переходит на кликнутую строку,
        // а не теряется (egui снимает его при клике мимо).
        if focus_inside && let Some(id) = rail_out.clicked.as_ref().or(panel_clicked.as_ref()) {
            ctx.memory_mut(|m| m.request_focus(self.row_id(id)));
        }
        let mode_changed = rail_out
            .toggle
            .as_ref()
            .or(panel_toggle.as_ref())
            .is_some_and(egui::Response::clicked);
        if mode_changed {
            let next = if show_panel {
                NavMode::Mini
            } else {
                NavMode::Expanded
            };
            p.state.set_mode(&self.key, next);
            changed = true;
        }
        if self.resizable
            && show_panel
            && let Some(w) = resize::edge(
                ui,
                rect,
                self.side,
                self.id.with("edge"),
                &style,
                self.snap,
                stored,
                &mut mem.drag_start,
            )
            && p.state.width(&self.key) != Some(w)
        {
            p.state.set_width(&self.key, w);
            changed = true;
        }
        if changed || s.changed || p.changed {
            ctx.request_repaint();
        }
        if !rail_out.hovered {
            mem.tip = None;
        }
        let focused = ctx.memory(|m| m.focused());
        mem.focus_in_panel = p.rows.iter().any(|r| Some(self.row_id(&r.id)) == focused);
        mem.focus_row = s
            .rows()
            .chain(&p.rows)
            .find(|r| Some(self.row_id(&r.id)) == focused)
            .map(|r| r.id.clone());
        mem.width.report(&ctx, anim_w);
        ctx.data_mut(|d| d.insert_temp(mem_id, mem));

        let panel_action = p.action.take();
        NavOutput {
            // Клик/клавиатура этого кадра идут после сочетания и важнее.
            action: s.action.or(panel_action).or(shortcut_action),
            selected_changed: p.state.selected() != before.as_ref(),
            mode_changed,
            width: anim_w,
            used_rect: rect,
            reorder,
            dismissed: false,
        }
    }
}
