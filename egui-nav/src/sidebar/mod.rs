//! Вид `Sidebar`: одна вертикальная панель — заголовок, прокручиваемые группы
//! и пункты, закреплённый низ (этап 1, режим `Expanded`).
//!
//! Устройство кадра:
//! 1. клавиатура (`keyboard`) — по строкам и фокусу начала кадра, до
//!    рисования, чтобы раскрытие и выбор с клавиатуры были видны в том же
//!    кадре;
//! 2. раскладка: заголовок сверху, закреплённая группа снизу (вне
//!    прокрутки), между ними `ScrollArea`;
//! 3. строки (`row`) — свой рисунок и `ui.interact` на строку;
//! 4. клик применяется после рисования; изменённое состояние просит ровно
//!    один кадр перерисовки.

mod keyboard;
mod row;

use std::collections::HashMap;
use std::fmt::Debug;
use std::hash::Hash;

use egui::{
    Align, FontId, Id, Layout, Rect, Role, ScrollArea, Sense, TextStyle, Ui, UiBuilder, pos2, vec2,
};
use egui_mods_core::sanitize::{clamp_or, finite_or};

use crate::axis::row_geom;
use crate::model::{Glyph, Nav, NavId, NavNode, NodeRef};
use crate::rows::{Row, RowKind, visible_rows};
use crate::state::{NavMode, NavState};
use crate::style::{NavStyle, Side};

use row::{Look, paint_glyph};

/// Высота полосы над закреплённой группой (линия-разделитель посередине).
const PINNED_GAP: f32 = 5.0;

/// Заголовок панели: логотип (необязательно) и название.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    /// Название; оно же доступное имя дерева (AccessKit).
    pub title: String,
    /// Логотип: глиф на общей оси значков.
    pub logo: Option<Glyph>,
}

impl Header {
    /// Заголовок с названием, без логотипа.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            logo: None,
        }
    }

    /// Логотип.
    #[must_use]
    pub fn logo(mut self, logo: Glyph) -> Self {
        self.logo = Some(logo);
        self
    }
}

/// Результат кадра панели. Приложение сохраняет `NavState`, когда
/// `selected_changed` (или раскрытие) поменяли его.
#[derive(Clone, Debug, PartialEq)]
pub struct NavOutput<A> {
    /// Действие пункта, выбранного в этом кадре кликом или Enter/Space.
    pub action: Option<A>,
    /// `NavState::selected` в этом кадре стал другим.
    pub selected_changed: bool,
    /// Режим панели сменился в этом кадре (в режиме `Expanded` без
    /// сворачивания — всегда `false`).
    pub mode_changed: bool,
    /// Ширина панели: сохранённая в `NavState` или `NavStyle::width`,
    /// зажатая в `min_width..=max_width`. Под неё приложение задаёт ширину
    /// своей `Panel`; если `Ui` уже, панель рисуется по ширине `Ui`.
    pub width: f32,
    /// Занятый панелью прямоугольник.
    pub used_rect: Rect,
}

/// Боковая панель навигации. Рисуется в переданном `Ui` (не владеет
/// `Panel`): приложение кладёт её в `Panel::left`/`right` или свою область.
///
/// Фокус клавиатуры живёт в памяти egui, не в `NavState`: панель — одна
/// точка остановки Tab (у выбранной строки, иначе у первой включённой),
/// дальше Up/Down/Home/End/Left/Right/Enter/Space.
#[derive(Clone, Debug)]
pub struct Sidebar {
    id: Id,
    key: String,
    style: Option<NavStyle>,
    header: Option<Header>,
    collapsible: bool,
    shortcuts: bool,
    side: Side,
}

impl Sidebar {
    /// Панель; `id_salt` отличает панели друг от друга.
    ///
    /// Ключ вида в `NavState` (режим, ширина) — `id_salt` в форме `Debug`,
    /// у строки без кавычек: `Sidebar::new("main")` → `state.width("main")`.
    #[must_use]
    pub fn new(id_salt: impl Hash + Debug) -> Self {
        let debug = format!("{id_salt:?}");
        let key = debug
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .map_or_else(|| debug.clone(), str::to_owned);
        Self {
            id: Id::unique(("egui_nav_sidebar", id_salt)),
            key,
            style: None,
            header: None,
            collapsible: false,
            shortcuts: true,
            side: Side::Left,
        }
    }

    /// Метрики и цвета; без вызова — `NavStyle::from_visuals` текущего `Ui`.
    #[must_use]
    pub fn style(mut self, style: NavStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Заголовок (логотип и название) над группами.
    #[must_use]
    pub fn header(mut self, header: Header) -> Self {
        self.header = Some(header);
        self
    }

    /// Сворачивание в рейку кнопкой заголовка (по умолчанию выключено).
    /// Значение хранится; действует со сворачиванием (Task 5).
    #[must_use]
    pub fn collapsible(mut self, on: bool) -> Self {
        self.collapsible = on;
        self
    }

    /// Обрабатывать сочетания клавиш пунктов (по умолчанию включено; второй
    /// вид на том же `Nav` выключает). Значение хранится; сочетания
    /// подключаются в Task 6.
    #[must_use]
    pub fn shortcuts(mut self, on: bool) -> Self {
        self.shortcuts = on;
        self
    }

    /// Сторона окна: метка выбора стоит у внешнего края.
    #[must_use]
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Идентификатор egui строки с id `id`.
    fn row_id(&self, id: &NavId) -> Id {
        self.id.with(("row", id.as_str()))
    }

    /// Рисует панель в `ui` и применяет клик/клавиатуру к `state`.
    pub fn show<A: Clone>(&self, ui: &mut Ui, nav: &Nav<A>, state: &mut NavState) -> NavOutput<A> {
        let style = self
            .style
            .unwrap_or_else(|| NavStyle::from_visuals(ui.visuals()))
            .normalized();
        let ctx = ui.ctx().clone();
        let before = state.selected().cloned();
        let mut s = Session::new(nav, state);

        // 1. Клавиатура — только когда фокус на одной из строк панели.
        let focused = ctx.memory(|m| m.focused());
        let current = focused
            .and_then(|f| s.rows.iter().find(|r| self.row_id(&r.id) == f))
            .map(|r| r.id.clone());
        let mut scroll_to = None;
        if let Some(current) = current {
            let keys = keyboard::take_keys(&ctx);
            if let Some(target) = keyboard::apply(&keys, current, &mut s) {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&target)));
                scroll_to = Some(target);
            }
        }

        // Единая точка остановки Tab: строка с фокусом, иначе выбранная
        // включённая, иначе первая включённая.
        let focused = ctx.memory(|m| m.focused());
        let tab_stop = s
            .rows
            .iter()
            .find(|r| Some(self.row_id(&r.id)) == focused)
            .or_else(|| {
                s.rows
                    .iter()
                    .find(|r| r.enabled && Some(&r.id) == s.state.selected())
            })
            .or_else(|| s.rows.iter().find(|r| r.enabled))
            .map(|r| r.id.clone());

        // 2. Раскладка. Ширина из состояния зажимается при чтении: там может
        // оказаться что угодно после десериализации.
        let width = clamp_or(
            s.state.width(&self.key).unwrap_or(style.width),
            style.min_width,
            style.max_width,
            style.width,
        );
        let drawn_w = width.min(finite_or(ui.available_width(), width).max(0.0));
        let (main, pinned): (Vec<&Row>, Vec<&Row>) = s
            .rows
            .iter()
            .partition(|r| !s.lookup.get(&r.id).is_some_and(|n| n.pinned));
        let row_h = style.row_height;
        let header_h = if self.header.is_some() {
            style.header_height
        } else {
            0.0
        };
        let pinned_h = if pinned.is_empty() {
            0.0
        } else {
            PINNED_GAP + row_h * pinned.len() as f32
        };
        let content_h = header_h + row_h * main.len() as f32 + pinned_h;
        let avail_h = ui.available_height();
        let h = if avail_h.is_finite() {
            avail_h.max(0.0)
        } else {
            content_h
        };
        let (rect, _) = ui.allocate_exact_size(vec2(drawn_w, h), Sense::hover());

        // Закреплённый низ важнее заголовка, заголовок — прокрутки.
        let pinned_h = pinned_h.min(h);
        let header_h = header_h.min(h - pinned_h);
        let header_rect = Rect::from_min_size(rect.min, vec2(drawn_w, header_h));
        let pinned_rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - pinned_h), rect.max);
        let scroll_rect = Rect::from_min_max(
            pos2(rect.left(), header_rect.bottom()),
            pos2(rect.right(), pinned_rect.top()),
        );

        let body = TextStyle::Body.resolve(ui.style());
        let look = Look {
            style: &style,
            base: self.id,
            font: body.clone(),
            title_font: FontId::new((body.size - 2.0).max(1.0), body.family.clone()),
            badge_font: FontId::new((body.size - 3.0).max(1.0), body.family.clone()),
            has_icons: has_icons(nav, self.header.as_ref()),
            side: self.side,
            selected: s.state.selected().cloned(),
            tab_stop,
            scroll_to,
        };

        // Дерево AccessKit: все строки — потомки узла `Role::Tree`.
        let mut tree = UiBuilder::new()
            .id_salt(self.id.with("tree"))
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min))
            .accessibility_role(Role::Tree);
        if let Some(h) = &self.header {
            tree = tree.accessibility_label(h.title.clone());
        }
        let mut tree_ui = ui.new_child(tree);
        tree_ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        tree_ui.painter().rect_filled(rect, 0.0, style.bg);

        if let Some(header) = &self.header
            && header_h > 0.0
        {
            self.paint_header(&tree_ui, header_rect, header, &look);
        }

        // 3. Строки.
        let mut clicked: Option<NavId> = None;
        let mut draw = |ui: &mut Ui, rows: &[&Row]| {
            for r in rows {
                let (_, rr) = ui.allocate_space(vec2(ui.available_width(), row_h));
                if let Some(node) = s.lookup.get(&r.id)
                    && row::paint(ui, rr, r, node, &look).clicked()
                {
                    clicked = Some(r.id.clone());
                }
            }
        };
        // Область прокрутки строится и при нулевой высоте: строки остаются
        // в дереве AccessKit и держат фокус клавиатуры, даже когда весь экран
        // занял закреплённый низ.
        {
            let mut scroll_ui = tree_ui.new_child(
                UiBuilder::new()
                    .id_salt(self.id.with("scroll-area"))
                    .max_rect(scroll_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            scroll_ui.set_clip_rect(scroll_rect.intersect(tree_ui.clip_rect()));
            ScrollArea::vertical()
                .id_salt(self.id.with("scroll"))
                .auto_shrink([false, false])
                .max_height(scroll_rect.height())
                .show(&mut scroll_ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    draw(ui, &main);
                });
        }
        if pinned_h > 0.0 {
            let mut pinned_ui = tree_ui.new_child(
                UiBuilder::new()
                    .id_salt(self.id.with("pinned"))
                    .max_rect(pinned_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            pinned_ui.set_clip_rect(pinned_rect.intersect(tree_ui.clip_rect()));
            pinned_ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let y = pinned_rect.top() + PINNED_GAP / 2.0;
            pinned_ui
                .painter()
                .hline(pinned_rect.x_range(), y, egui::Stroke::new(1.0, style.line));
            pinned_ui.add_space(PINNED_GAP);
            draw(&mut pinned_ui, &pinned);
        }

        // 4. Клик: состояние меняется после рисования — один кадр, чтобы
        // показать результат.
        if let Some(id) = clicked {
            let before_click = s.state.clone();
            s.click(&id);
            if *s.state != before_click {
                ctx.request_repaint();
            }
        }

        let selected_changed = s.state.selected() != before.as_ref();
        NavOutput {
            action: s.action,
            selected_changed,
            mode_changed: false,
            width,
            used_rect: rect,
        }
    }

    /// Заголовок: логотип на оси значков и название.
    fn paint_header(&self, ui: &Ui, rect: Rect, header: &Header, look: &Look<'_>) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let g = row_geom(rect, 0, look.style, look.has_icons);
        if let Some(logo) = &header.logo {
            paint_glyph(
                &painter,
                logo,
                g.icon_center_x,
                rect.center().y,
                look.style.fg,
                look.style,
            );
        }
        row::paint_label(
            &painter,
            &header.title,
            look.font.clone(),
            g.label_x,
            rect.right() - row::RIGHT_PAD,
            rect.center().y,
            look.style.fg,
        );
    }
}

/// Есть ли значок хоть у одного видимого пункта или у логотипа: тогда
/// подписи всех строк начинаются после места под значок (ровный столбец),
/// иначе — от левого отступа.
fn has_icons<A>(nav: &Nav<A>, header: Option<&Header>) -> bool {
    fn any<A>(items: &[crate::model::Item<A>]) -> bool {
        items
            .iter()
            .any(|i| i.visible && (i.icon.is_some() || any(&i.children)))
    }
    header.is_some_and(|h| h.logo.is_some())
        || nav
            .groups
            .iter()
            .chain(nav.pinned_bottom.as_ref())
            .any(|g| any(&g.items))
}

/// Узлы обхода по id.
struct Lookup<'n, A> {
    nodes: Vec<NavNode<'n, A>>,
    index: HashMap<NavId, usize>,
}

impl<'n, A> Lookup<'n, A> {
    fn new(nav: &'n Nav<A>) -> Self {
        let nodes = nav.walk();
        let index = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        Self { nodes, index }
    }

    fn get(&self, id: &NavId) -> Option<&NavNode<'n, A>> {
        self.index.get(id).map(|&i| &self.nodes[i])
    }
}

/// Состояние одного вызова `show`: строки, состояние приложения, действие.
struct Session<'n, 's, A> {
    nav: &'n Nav<A>,
    lookup: Lookup<'n, A>,
    state: &'s mut NavState,
    rows: Vec<Row>,
    action: Option<A>,
}

impl<'n, 's, A: Clone> Session<'n, 's, A> {
    fn new(nav: &'n Nav<A>, state: &'s mut NavState) -> Self {
        let rows = visible_rows(nav, state, NavMode::Expanded);
        Self {
            nav,
            lookup: Lookup::new(nav),
            state,
            rows,
            action: None,
        }
    }

    /// Выбрать узел и вернуть его действие (выключенный и без действия — нет).
    fn activate(&mut self, id: &NavId) {
        let Some(node) = self.lookup.get(id) else {
            return;
        };
        let (enabled, action) = match node.node {
            NodeRef::Item(i) => (i.enabled, i.action.as_ref()),
            NodeRef::Group(g) => (true, g.action.as_ref()),
        };
        if enabled && let Some(a) = action {
            self.state.select(id);
            self.action = Some(a.clone());
        }
    }

    /// Раскрыть или свернуть строку (группу или пункт с детьми).
    fn set_expanded(&mut self, id: &NavId, open: bool) {
        let Some(row) = self.rows.iter().find(|r| &r.id == id) else {
            return;
        };
        if !row.expandable {
            return;
        }
        match row.kind {
            RowKind::GroupHeader => self.state.set_group_open(id, open),
            RowKind::Item => self.state.set_open(id, open),
        }
        self.rows = visible_rows(self.nav, self.state, NavMode::Expanded);
    }

    /// Клик по строке: пункт с действием выбирается, строка с детьми
    /// раскрывается/сворачивается (контейнер — только это).
    fn click(&mut self, id: &NavId) {
        let Some(row) = self.rows.iter().find(|r| &r.id == id).cloned() else {
            return;
        };
        if !row.enabled {
            return;
        }
        if row.has_action {
            self.activate(id);
        }
        if row.expandable {
            self.set_expanded(id, !row.expanded);
        }
    }
}
