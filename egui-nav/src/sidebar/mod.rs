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

mod mini;

use std::cell::OnceCell;
use std::fmt::Debug;
use std::hash::Hash;

use egui::{
    Align, Id, Key, Layout, Popup, Rect, Role, ScrollArea, Sense, Stroke, TextStyle, Ui, UiBuilder,
    pos2, vec2,
};
use egui_mods_core::sanitize::{clamp_or, finite_or};

use crate::common::header::{self, Header};
use crate::common::lookup::Lookup;
use crate::common::row::{self, Look};
use crate::common::session::{PopupCmd, Session};
use crate::common::width::WidthMem;
use crate::common::{
    NavOutput, PINNED_GAP, keyboard, label_of, resize, shortcut, take_keys, width,
};
use crate::model::{Nav, NavId};
use crate::reorder;
use crate::rows::Row;
use crate::state::{NavMode, NavState};
use crate::style::{NavStyle, Side};

use mini::PopupOut;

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
    /// Ширина в начале перетаскивания кромки.
    drag_start: Option<f32>,
    /// Строка рейки под курсором и время начала наведения (подсказка).
    tip: Option<(NavId, f64)>,
    /// Анимация ширины, последний видимый режим, сообщённая ширина.
    width: WidthMem,
    /// Строка с фокусом клавиатуры в конце прошлого кадра: если она пропала
    /// не по клавише (приложение скрыло пункт, свернуло ветку, сменило
    /// режим), фокус переходит на ближайшую видимую строку, а не теряется.
    focus_row: Option<NavId>,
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
    reorder: bool,
    toggle_labels: [String; 2],
}

impl Sidebar {
    /// Панель; `id_salt` отличает панели друг от друга.
    ///
    /// Ключ вида в `NavState` (режим, ширина) — `id_salt` в форме `Debug`,
    /// у строки без кавычек: `Sidebar::new("main")` → `state.width("main")`.
    #[must_use]
    pub fn new(id_salt: impl Hash + Debug) -> Self {
        let key = crate::common::view_key(&id_salt);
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
            reorder: false,
            toggle_labels: header::default_toggle_labels(),
        }
    }

    /// Перетаскивание порядка мышью (по умолчанию выключено; без него у
    /// строк нет чувствительности к перетаскиванию, нет состояния и
    /// рисования). Перетаскиваются только пункты с `Item::draggable(true)`
    /// (в своей группе и между группами) и группы с `Group::draggable(true)`
    /// (среди групп); брошенная перестановка приходит один раз в
    /// `NavOutput::reorder`, а `Nav`, выбор и раскрытие вид не меняет —
    /// порядок применяет приложение. Правила целей — в README («Reordering»).
    #[must_use]
    pub fn reorder(mut self, on: bool) -> Self {
        self.reorder = on;
        self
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

    /// Подсказки с названием пункта справа от строки в режиме `Mini` (по
    /// умолчанию выключено). Свой слой, а не штатный `Tooltip` egui:
    /// показанная подсказка кадров не просит.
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
    /// `Event::Copy/Cut/Paste`, при фокусе в `TextEdit` ввод и клавиши
    /// поля не перехватываются, а функциональные (F5) работают.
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
        // Обход модели — один на кадр; в `Hidden` — только если есть ввод для
        // сочетаний.
        let walked = OnceCell::new();
        let lookup = || walked.get_or_init(|| Lookup::new(nav));

        // 0. Сочетания пунктов — до всего, в том числе до раннего выхода
        // `Hidden`: они работают в любом режиме.
        let shortcut_action = if self.shortcuts && shortcut::has_input(&ctx) {
            shortcut::consume(&ctx, lookup(), state).map(|(a, _)| a)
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
            let h = width::hidden_frame(
                ui,
                &style,
                self.auto_hide,
                anim_id,
                &mut mem.width,
                state,
                &self.key,
            );
            mem.focus_row = None;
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
        let mini = mode == NavMode::Mini;
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut s = Session::new(lookup(), state, mode);
        // Сочетание выбрало пункт — открытый список детей закрывается.
        if shortcut_action.is_some() {
            s.popup = Some(PopupCmd::Close);
        }

        // Строка с фокусом пропала не по клавише (скрыта, свёрнута
        // приложением, другой режим): egui ещё держит её id с прошлого кадра
        // и снимет фокус в конце этого — фокус переходит на ближайшую
        // видимую строку (предка), иначе на точку остановки Tab.
        let focused = ctx.memory(|m| m.focused());
        if let Some(lost) = mem.focus_row.take()
            && focused == Some(self.row_id(&lost))
            && !s.rows.iter().any(|r| r.id == lost)
        {
            let marked = s
                .state
                .selected()
                .and_then(|id| if mini { s.lookup.top_of(id) } else { Some(id) });
            let target = s
                .nearest_row(&lost)
                .or_else(|| {
                    s.rows
                        .iter()
                        .find(|r| r.enabled && Some(&r.id) == marked)
                        .map(|r| &r.id)
                })
                .or_else(|| s.rows.iter().find(|r| r.enabled).map(|r| &r.id));
            if let Some(t) = target {
                ctx.memory_mut(|m| m.request_focus(self.row_id(t)));
            }
        }

        // 1. Клавиатура — только когда фокус на одной из строк панели.
        let focused = ctx.memory(|m| m.focused());
        let current = focused
            .and_then(|f| s.rows.iter().find(|r| self.row_id(&r.id) == f))
            .map(|r| r.id.clone());
        let focus_inside = current.is_some();
        // Прокрутка к новой строке — в `row::paint` по `gained_focus`.
        if let Some(current) = current {
            let keys = take_keys(&ctx);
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
        // Цель `Sidebar` — ширина самой панели (в `Mini` — рейки).
        let target = if mini { style.mini_width } else { stored };
        let anim_w = width::animated(&ctx, anim_id, &mut mem.width, mode, target, style.anim_secs);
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
            main.array_windows()
                .filter(|[a, b]| s.lookup.group_of(&a.id) != s.lookup.group_of(&b.id))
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
        // Раскладка по целевой ширине — от внешнего края: при анимации
        // `Side::Right` обрезается внутренний (левый) край, а метка выбора,
        // бейджи и стрелки у правого края видны. В покое `layout_w ==
        // drawn_w`, и обе стороны совпадают с `rect`.
        let lay = match self.side {
            Side::Left => Rect::from_min_size(rect.min, vec2(layout_w, h)),
            Side::Right => {
                Rect::from_min_size(pos2(rect.right() - layout_w, rect.top()), vec2(layout_w, h))
            }
        };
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

        // Перетаскивание порядка — только при `reorder(true)`.
        let dnd = self
            .reorder
            .then(|| reorder::Frame::begin(&ctx, self.id, nav, s.lookup));
        let body = TextStyle::Body.resolve(ui.style());
        let (title_font, badge_font) = row::fonts(&body);
        let look = Look {
            style: &style,
            base: self.id,
            font: body.clone(),
            title_font,
            badge_font,
            has_icons: has_icons(nav, self.header.as_ref()),
            side: self.side,
            selected: s.state.selected().cloned(),
            marked,
            tab_stop,
            mini,
            role: Role::TreeItem,
            indent_base: 1,
            dnd: dnd.as_ref(),
        };
        ui.painter()
            .with_clip_rect(clip)
            .rect_filled(rect, 0.0, style.panel_fill());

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
        let lookup = s.lookup;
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
                    if let Some(d) = &dnd {
                        d.autoscroll(ui);
                    }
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
        // Итог перетаскивания — после всех строк: отметка или перестановка.
        let reorder = dnd.as_ref().and_then(|d| d.finish(ui, s.lookup, &style));

        // 5. Клик, выбор в списке, кнопка, кромка: состояние меняется после
        // рисования — один кадр, чтобы показать результат. Изменения
        // клавиатуры (шаг 1) видны уже в этом кадре — флаг сбрасывается.
        s.changed = false;
        if let Some(id) = pop.picked.take() {
            s.activate(&id);
        }
        if let Some(id) = clicked {
            s.click(&id);
            // Фокус клавиатуры был в панели — он переходит на кликнутую
            // строку, а не теряется (egui снимает его при клике мимо).
            if focus_inside {
                ctx.memory_mut(|m| m.request_focus(self.row_id(&id)));
            }
        }
        let mode_changed = toggle.as_ref().is_some_and(egui::Response::clicked);
        if mode_changed {
            let next = if mini {
                NavMode::Expanded
            } else {
                NavMode::Mini
            };
            s.state.set_mode(&self.key, next);
            s.changed = true;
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
                &mut mem.drag_start,
            )
            && s.state.width(&self.key) != Some(w)
        {
            s.state.set_width(&self.key, w);
            s.changed = true;
        }
        if s.changed {
            ctx.request_repaint();
        }
        mini::finish(&ctx, &mut mem, &pop, esc, |r| self.row_id(r));
        let focused = ctx.memory(|m| m.focused());
        mem.focus_row = s
            .rows
            .iter()
            .find(|r| Some(self.row_id(&r.id)) == focused)
            .map(|r| r.id.clone());
        mem.width.report(&ctx, anim_w);
        ctx.data_mut(|d| d.insert_temp(mem_id, mem));

        let selected_changed = s.state.selected() != before.as_ref();
        NavOutput {
            // Клик/клавиатура этого кадра идут после сочетания и важнее.
            action: s.action.or(shortcut_action),
            selected_changed,
            mode_changed,
            width: anim_w,
            used_rect: rect,
            reorder,
            dismissed: false,
        }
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
