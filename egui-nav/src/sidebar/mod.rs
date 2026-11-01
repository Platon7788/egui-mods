//! Вид `Sidebar`: одна вертикальная панель — заголовок, прокручиваемые группы
//! и пункты, закреплённый низ; режимы `Expanded`, `Mini` (рейка значков) и
//! `Hidden`.
//!
//! Устройство кадра:
//! 0. сочетания клавиш пунктов (`shortcut`) — первыми, в любом режиме,
//!    включая `Hidden`;
//! 1. клавиатура (`keyboard`) — по строкам и фокусу начала кадра, до
//!    рисования, чтобы раскрытие и выбор с клавиатуры были видны в том же
//!    кадре;
//! 2. ширина: цель по режиму (`Expanded` — сохранённая или `NavStyle::width`,
//!    `Mini` — `mini_width`) через `animate_value_with_time`; анимация сама
//!    останавливается, пока значение стоит — кадров не просит;
//! 3. раскладка: заголовок сверху, закреплённая группа снизу (вне
//!    прокрутки), между ними `ScrollArea`. В `Expanded` строки
//!    раскладываются по целевой ширине и обрезаются текущей — подписи не
//!    переобрезаются «…» на каждом кадре анимации;
//! 4. строки (`row`) — свой рисунок и `ui.interact` на строку; в `Mini` —
//!    списки детей и подсказки (`mini`);
//! 5. клик, кнопка сворачивания и кромка (`resize`) применяются после
//!    рисования; изменённое состояние просит ровно один кадр перерисовки.

mod header;
mod keyboard;
mod mini;
mod resize;
mod row;
mod session;
mod shortcut;

use std::fmt::Debug;
use std::hash::Hash;

use egui::{
    Align, FontId, Id, Key, Layout, Popup, Rect, Role, ScrollArea, Sense, Stroke, TextStyle, Ui,
    UiBuilder, pos2, vec2,
};
use egui_mods_core::sanitize::{clamp_or, finite_or};

use crate::model::{Glyph, Nav, NavId, NavNode, NodeRef};
use crate::rows::Row;
use crate::state::{NavMode, NavState};
use crate::style::{NavStyle, Side};

use mini::PopupOut;
use row::Look;
use session::Session;

/// Высота полосы над закреплённой группой (линия-разделитель посередине).
const PINNED_GAP: f32 = 5.0;
/// Высота разделителя групп в рейке (вместо заголовка группы).
const MINI_SEP: f32 = 9.0;
/// Отступ разделителя групп в рейке от краёв.
const MINI_SEP_INSET: f32 = 8.0;

/// Память панели между кадрами (временные данные egui, не `NavState`).
#[derive(Clone, Debug, Default)]
struct Mem {
    /// Строка, чей список детей был открыт в конце прошлого кадра.
    popup_row: Option<NavId>,
    /// Фокус в конце прошлого кадра был на пункте списка.
    focus_in_popup: bool,
    /// Перевести фокус в первый пункт списка этой строки, как только он
    /// нарисован (список открыт с клавиатуры).
    enter: Option<NavId>,
    /// Последний видимый режим: в него возвращает зона `auto_hide`.
    last_visible: Option<NavMode>,
    /// Ширина в начале перетаскивания кромки.
    drag_start: Option<f32>,
    /// Режим и целевая ширина прошлого кадра: анимируется только смена
    /// режима.
    anim: Option<(NavMode, f32)>,
    /// Строка рейки под курсором и время начала наведения (подсказка).
    tip: Option<(NavId, f64)>,
    /// `NavOutput::width` прошлого кадра: при смене — один кадр, чтобы
    /// приложение успело применить новую ширину к своей `Panel`.
    last_width: Option<f32>,
}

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
    /// Действие пункта, выбранного в этом кадре кликом, Enter/Space или
    /// сочетанием клавиш пункта.
    pub action: Option<A>,
    /// `NavState::selected` в этом кадре стал другим.
    pub selected_changed: bool,
    /// Режим панели сменила сама панель в этом кадре (кнопка сворачивания,
    /// зона `auto_hide`). `state.set_mode` приложения сюда не попадает.
    pub mode_changed: bool,
    /// Ширина, которую панель хочет занять в этом кадре (с анимацией
    /// перехода): в `Expanded` — сохранённая в `NavState` или
    /// `NavStyle::width`, зажатая в `min_width..=max_width`; в `Mini` —
    /// `mini_width`; в `Hidden` — 0 (с `auto_hide` — ширина зоны). Не
    /// зависит от ширины переданного `Ui`: её можно каждый кадр отдавать
    /// своей `Panel` (`exact_width`), и панель дорастёт до цели, даже если
    /// `Ui` уже на внутренние отступы рамки. Когда значение меняется,
    /// панель просит ровно один следующий кадр — чтобы новая ширина успела
    /// примениться; устоявшееся значение кадров не просит.
    pub width: f32,
    /// Занятый панелью прямоугольник (не шире `Ui`).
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
    resizable: bool,
    snap: Option<f32>,
    auto_hide: bool,
    tooltips_in_mini: bool,
    toggle_labels: [String; 2],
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
            resizable: false,
            snap: None,
            auto_hide: false,
            tooltips_in_mini: false,
            toggle_labels: [
                header::COLLAPSE_LABEL.to_owned(),
                header::EXPAND_LABEL.to_owned(),
            ],
        }
    }

    /// Доступные имена (AccessKit) кнопки сворачивания: «свернуть» в
    /// развёрнутой панели и «развернуть» в рейке. По умолчанию —
    /// «Свернуть панель» / «Развернуть панель».
    #[must_use]
    pub fn toggle_labels(mut self, collapse: impl Into<String>, expand: impl Into<String>) -> Self {
        self.toggle_labels = [collapse.into(), expand.into()];
        self
    }

    /// В `Expanded` ширина тянется мышью за внутреннюю кромку (4 pt; по
    /// умолчанию выключено). Новая ширина пишется в `state.set_width`
    /// только зажатой в `min_width..=max_width` и конечной.
    #[must_use]
    pub fn resizable(mut self, on: bool) -> Self {
        self.resizable = on;
        self
    }

    /// Шаг привязки ширины при перетаскивании кромки: ширина округляется до
    /// кратной шагу, затем зажимается в `min_width..=max_width`. `None`,
    /// нечисловой, нулевой или отрицательный шаг — без привязки.
    #[must_use]
    pub fn snap(mut self, step: Option<f32>) -> Self {
        self.snap = step;
        self
    }

    /// В `Hidden` у края рисуется узкая зона (4 pt); наведение на неё
    /// возвращает последний видимый режим (`Mini` или `Expanded`) и ставит
    /// `NavOutput::mode_changed`. По умолчанию выключено: в `Hidden` не
    /// рисуется ничего. Снова прячет панель приложение (`state.set_mode`).
    #[must_use]
    pub fn auto_hide(mut self, on: bool) -> Self {
        self.auto_hide = on;
        self
    }

    /// Подсказки с названием пункта справа от строки в режиме `Mini`
    /// (штатный `Tooltip` egui; по умолчанию выключено).
    #[must_use]
    pub fn tooltips_in_mini(mut self, on: bool) -> Self {
        self.tooltips_in_mini = on;
        self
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

    /// Кнопка заголовка переключает `Expanded ↔ Mini` (по умолчанию
    /// выключено). В рейке кнопкой «развернуть» служит весь заголовок.
    /// Без `header` заголовок рисуется только под кнопку.
    #[must_use]
    pub fn collapsible(mut self, on: bool) -> Self {
        self.collapsible = on;
        self
    }

    /// Обрабатывать сочетания клавиш пунктов (`Item::shortcut`; по умолчанию
    /// включено). Сработавшее сочетание выбирает пункт и возвращает его
    /// действие в `NavOutput::action`, как клик. Работает в любом режиме
    /// (`Mini`, `Hidden`) и для пунктов в свёрнутых группах и ветках;
    /// выключенные пункты, невидимые и всё под выключенным или невидимым
    /// предком не срабатывают, контейнер (`Item::container`) не выбирается.
    /// Политика — общая с `egui-menu` (`egui_mods_core::shortcut`): сначала
    /// сочетания с большим числом Alt/Shift, `Ctrl+C/X/V` по
    /// `Event::Copy/Cut/Paste`, при фокусе в `TextEdit` клавиши поля и
    /// сочетания без модификаторов не перехватываются.
    ///
    /// Один вид на `Nav` держит сочетания: если тот же `Nav` показывают два
    /// вида, второму — `.shortcuts(false)`. Иначе сочетание забирает тот,
    /// кто рисуется в кадре первым.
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
        let mem_id = self.id.with("mem");
        let mut mem: Mem = ctx.data_mut(|d| d.get_temp(mem_id)).unwrap_or_default();
        let anim_id = self.id.with("width");
        let mode = state.mode(&self.key);
        let before = state.selected().cloned();

        // 0. Сочетания пунктов — до всего, в том числе до раннего выхода
        // `Hidden`: они работают в любом режиме.
        let shortcut_action = if self.shortcuts {
            shortcut::consume(&ctx, nav, state)
        } else {
            None
        };

        // Список детей бывает только в рейке.
        if mode != NavMode::Mini
            && let Some(row) = mem.popup_row.take()
        {
            Popup::close_id(&ctx, self.row_id(&row).with("popup"));
            mem.enter = None;
        }

        if mode == NavMode::Hidden {
            // Ширина анимации сброшена в 0: возврат растит панель от края.
            ctx.animate_value_with_time(anim_id, 0.0, 0.0);
            mem.anim = Some((NavMode::Hidden, 0.0));
            let (rect, reveal) = resize::hidden(ui, &style, self.auto_hide);
            if reveal {
                state.set_mode(&self.key, mem.last_visible.unwrap_or_default());
                ctx.request_repaint();
            }
            // Желаемая ширина, а не нарисованная: зона, зажатая узким `Ui`,
            // иначе сообщила бы 0, `Panel` ушла бы в 0 — и зоны не стало бы.
            let wanted = if self.auto_hide {
                resize::REVEAL_W
            } else {
                0.0
            };
            report_width(&ctx, &mut mem, wanted);
            ctx.data_mut(|d| d.insert_temp(mem_id, mem));
            return NavOutput {
                action: shortcut_action,
                selected_changed: state.selected() != before.as_ref(),
                mode_changed: reveal,
                width: wanted,
                used_rect: rect,
            };
        }
        mem.last_visible = Some(mode);
        let mini = mode == NavMode::Mini;
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut s = Session::new(nav, state, mode);

        // 1. Клавиатура — только когда фокус на одной из строк панели.
        let focused = ctx.memory(|m| m.focused());
        let current = focused
            .and_then(|f| s.rows.iter().find(|r| self.row_id(&r.id) == f))
            .map(|r| r.id.clone());
        // Прокрутка к новой строке — в `row::paint` по `gained_focus`.
        if let Some(current) = current {
            let keys = keyboard::take_keys(&ctx);
            if let Some(target) = keyboard::apply(&keys, current, &mut s) {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&target)));
            }
        }

        // Строка с меткой выбора: в рейке глубокий выбранный пункт помечает
        // своего предка верхнего уровня.
        let marked = s
            .state
            .selected()
            .and_then(|id| if mini { s.lookup.top_of(id) } else { Some(id) })
            .cloned();
        // Единая точка остановки Tab: строка с фокусом, иначе помеченная
        // включённая, иначе первая включённая.
        let focused = ctx.memory(|m| m.focused());
        let tab_stop = s
            .rows
            .iter()
            .find(|r| Some(self.row_id(&r.id)) == focused)
            .or_else(|| {
                s.rows
                    .iter()
                    .find(|r| r.enabled && Some(&r.id) == marked.as_ref())
            })
            .or_else(|| s.rows.iter().find(|r| r.enabled))
            .map(|r| r.id.clone());

        // 2. Ширина. Сохранённая зажимается при чтении: там может оказаться
        // что угодно после десериализации. Переход между режимами
        // анимируется; смена ширины в том же режиме (кромка, приложение) —
        // сразу.
        let stored = clamp_or(
            s.state.width(&self.key).unwrap_or(style.width),
            style.min_width,
            style.max_width,
            style.width,
        );
        let target = if mini { style.mini_width } else { stored };
        let secs = match mem.anim {
            Some((m, t)) if m == mode && t != target => 0.0,
            _ => style.anim_secs,
        };
        mem.anim = Some((mode, target));
        let anim_w = finite_or(ctx.animate_value_with_time(anim_id, target, secs), target).max(0.0);
        let avail_w = finite_or(ui.available_width(), target).max(0.0);
        let drawn_w = anim_w.min(avail_w);
        let layout_w = if mini {
            drawn_w
        } else {
            target.min(avail_w).max(drawn_w)
        };

        // 3. Раскладка.
        let (main, pinned): (Vec<&Row>, Vec<&Row>) = s
            .rows
            .iter()
            .partition(|r| !s.lookup.get(&r.id).is_some_and(|n| n.pinned));
        let seps = if mini {
            main.windows(2)
                .filter(|w| s.lookup.group_of(&w[0].id) != s.lookup.group_of(&w[1].id))
                .count()
        } else {
            0
        };
        let row_h = style.row_height;
        let header_h = if self.header.is_some() || self.collapsible {
            style.header_height
        } else {
            0.0
        };
        let pinned_h = if pinned.is_empty() {
            0.0
        } else {
            PINNED_GAP + row_h * pinned.len() as f32
        };
        let content_h = header_h + row_h * main.len() as f32 + MINI_SEP * seps as f32 + pinned_h;
        let avail_h = ui.available_height();
        let h = if avail_h.is_finite() {
            avail_h.max(0.0)
        } else {
            content_h
        };
        let (rect, _) = ui.allocate_exact_size(vec2(drawn_w, h), Sense::hover());
        let lay = Rect::from_min_size(rect.min, vec2(layout_w, h));
        let clip = rect.intersect(ui.clip_rect());

        // Закреплённый низ важнее заголовка, заголовок — прокрутки.
        let pinned_h = pinned_h.min(h);
        let header_h = header_h.min(h - pinned_h);
        let header_rect = Rect::from_min_size(lay.min, vec2(layout_w, header_h));
        let pinned_rect = Rect::from_min_max(pos2(lay.left(), lay.bottom() - pinned_h), lay.max);
        let scroll_rect = Rect::from_min_max(
            pos2(lay.left(), header_rect.bottom()),
            pos2(lay.right(), pinned_rect.top()),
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
            marked,
            tab_stop,
            mini,
        };
        ui.painter()
            .with_clip_rect(clip)
            .rect_filled(rect, 0.0, style.bg);

        let toggle = if header_h > 0.0 {
            let mut header_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt(self.id.with("header"))
                    .max_rect(header_rect),
            );
            header_ui.set_clip_rect(header_rect.intersect(clip));
            header::paint(
                &header_ui,
                header_rect,
                self.header.as_ref(),
                &look,
                self.collapsible.then(|| header::Toggle {
                    id: self.id.with("toggle"),
                    collapse: &self.toggle_labels[0],
                    expand: &self.toggle_labels[1],
                }),
            )
        } else {
            None
        };

        // Дерево AccessKit: все строки — потомки узла `Role::Tree`.
        let mut tree = UiBuilder::new()
            .id_salt(self.id.with("tree"))
            .max_rect(lay)
            .layout(Layout::top_down(Align::Min))
            .accessibility_role(Role::Tree);
        if let Some(h) = &self.header {
            tree = tree.accessibility_label(h.title.clone());
        }
        let mut tree_ui = ui.new_child(tree);
        tree_ui.set_clip_rect(clip);

        // 4. Строки (в рейке — со списками детей и подсказками).
        let mut clicked: Option<NavId> = None;
        let mut pop = PopupOut::default();
        let cmd = s.popup.clone();
        let lookup = &s.lookup;
        let mut draw = |ui: &mut Ui, rows: &[&Row]| {
            let mut prev_group = None;
            for r in rows {
                let group = lookup.group_of(&r.id);
                if mini && prev_group.is_some() && group != prev_group {
                    let (_, sr) = ui.allocate_space(vec2(ui.available_width(), MINI_SEP));
                    let x0 = sr.left() + MINI_SEP_INSET;
                    let x1 = (sr.right() - MINI_SEP_INSET).max(x0);
                    ui.painter()
                        .hline(x0..=x1, sr.center().y, Stroke::new(1.0, style.line));
                }
                prev_group = group;
                let (_, rr) = ui.allocate_space(vec2(ui.available_width(), row_h));
                let Some(node) = lookup.get(&r.id) else {
                    continue;
                };
                let resp = row::paint(ui, rr, r, node, &look);
                if resp.clicked() {
                    clicked = Some(r.id.clone());
                }
                if mini {
                    let sub = lookup.subtree(&r.id);
                    if r.enabled && mini::has_children(sub, node.depth) {
                        mini::popup(
                            &resp,
                            &r.id,
                            sub,
                            node.depth,
                            resp.clicked(),
                            cmd.as_ref(),
                            self.side,
                            &mut mem,
                            &mut pop,
                        );
                    }
                    if self.tooltips_in_mini {
                        mini::tooltip(&resp, &r.id, label_of(node), &look, &mut mem, &mut pop);
                    }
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
                .hline(pinned_rect.x_range(), y, Stroke::new(1.0, style.line));
            pinned_ui.add_space(PINNED_GAP);
            draw(&mut pinned_ui, &pinned);
        }

        // 5. Клик, выбор в списке, кнопка, кромка: состояние меняется после
        // рисования — один кадр, чтобы показать результат.
        let before_click = s.state.clone();
        if let Some(id) = pop.picked.take() {
            s.activate(&id);
        }
        if let Some(id) = clicked {
            s.click(&id);
        }
        let mode_changed = toggle.as_ref().is_some_and(egui::Response::clicked);
        if mode_changed {
            let next = if mini {
                NavMode::Expanded
            } else {
                NavMode::Mini
            };
            s.state.set_mode(&self.key, next);
        }
        if self.resizable
            && mode == NavMode::Expanded
            && let Some(w) = resize::edge(
                ui,
                rect,
                self.side,
                self.id.with("edge"),
                &style,
                self.snap,
                stored,
                &mut mem,
            )
            && s.state.width(&self.key) != Some(w)
        {
            s.state.set_width(&self.key, w);
        }
        if *s.state != before_click {
            ctx.request_repaint();
        }
        mini::finish(&ctx, &mut mem, &pop, esc, |r| self.row_id(r));
        report_width(&ctx, &mut mem, anim_w);
        ctx.data_mut(|d| d.insert_temp(mem_id, mem));

        let selected_changed = s.state.selected() != before.as_ref();
        NavOutput {
            // Клик/клавиатура этого кадра идут после сочетания и важнее.
            action: s.action.or(shortcut_action),
            selected_changed,
            mode_changed,
            width: anim_w,
            used_rect: rect,
        }
    }
}

/// Запомнить ширину для `NavOutput::width`; если она сменилась с прошлого
/// кадра — попросить один кадр (приложение применит её к `Panel` только в
/// следующем). Во время анимации кадры и так идут; устоявшаяся ширина
/// кадров не просит. Первый кадр тоже просит следующий: приложению нужен
/// кадр, чтобы применить ширину впервые.
fn report_width(ctx: &egui::Context, mem: &mut Mem, width: f32) {
    if mem.last_width != Some(width) {
        ctx.request_repaint();
        mem.last_width = Some(width);
    }
}

/// Подпись узла.
fn label_of<'a, A>(node: &NavNode<'a, A>) -> &'a str {
    match node.node {
        NodeRef::Group(g) => g.title.as_str(),
        NodeRef::Item(i) => i.label.as_str(),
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
