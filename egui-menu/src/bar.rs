//! Полоса меню: раскладка с переполнением, клавиатура, Alt, сочетания.
//!
//! Выпадающие меню и подменю — штатные `egui::Popup` / `SubMenuButton`
//! (стрелки внутри меню, Enter, Esc, AccessKit уже умеет egui). Здесь то, чего
//! в egui нет: верхний уровень с переполнением, переход Left/Right между
//! меню, активация касанием Alt / F10 и возврат фокуса после Esc.

use std::sync::Arc;

use egui::epaint::text::FontId;
use egui::{
    Color32, Context, Event, FocusDirection, Id, Key, Modifiers, Popup, Rect, Response, Role,
    Sense, Stroke, Ui, WidgetInfo, containers::menu::SubMenuButton, pos2, vec2,
};
use egui_mods_core::overlay::OverlaySkin;

use crate::alt::AltTracker;
use crate::fit::{Overflow, fit};
use crate::item::{self, Leading};
use crate::model::{Entry, Menu};
use crate::shortcut::consume_shortcuts;
use crate::style::MenuStyle;

/// Результат кадра полосы.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuOutput<A> {
    /// Выбранное действие: пункт выбран мышью или клавиатурой либо сработало
    /// сочетание клавиш (сочетание важнее клика в том же кадре).
    pub action: Option<A>,
    /// Ширина, занятая полосой. Остаток строки отдают под перетаскивание окна.
    pub used_width: f32,
    /// Есть ли спрятанные в «…» / гамбургер меню.
    pub overflow: Overflow,
    /// Меню сейчас управляется клавиатурой (Alt / F10 / открытое меню).
    pub active: bool,
}

/// Верхний уровень полосы: кнопки меню и, если не всё влезло, «…» или
/// гамбургер. Состояние хранится в памяти egui под `id`.
#[derive(Clone, Debug)]
pub struct MenuBar {
    id: Id,
    style: MenuStyle,
    alt_activation: bool,
    shortcuts: bool,
    overflow_label: String,
    skin: Option<OverlaySkin>,
}

#[derive(Clone, Copy, Debug)]
struct Top {
    button: Id,
    popup: Id,
}

/// Что запоминаем между кадрами.
#[derive(Clone, Default)]
struct BarMem {
    /// Включённые кнопки полосы прошлого кадра (включая «…») по порядку.
    tops: Vec<Top>,
    /// Пункты и подменю корневых выпадающих меню: переход Left/Right.
    root_leaf: Vec<Id>,
    root_sub: Vec<Id>,
    /// Фокус до активации по Alt: туда он вернётся.
    prev_focus: Option<Id>,
    active: bool,
    /// Кнопка меню, которое было открыто в прошлом кадре.
    open_last: Option<Id>,
    /// Фокус в конце прошлого кадра. В кадре с Esc egui уже сбросил фокус
    /// к началу прохода, поэтому «был ли фокус на кнопке» берётся отсюда.
    last_focus: Option<Id>,
    alt: AltTracker,
    /// После открытия меню с клавиатуры войти в пункт: `false` — первый,
    /// `true` — последний (как в меню Windows). Ждёт, пока меню нарисуется.
    enter: Option<bool>,
}

#[derive(Default)]
struct Scratch {
    root_leaf: Vec<Id>,
    root_sub: Vec<Id>,
    /// Первая и последняя включённые строки корневого меню — пункт или
    /// подменю: туда входит клавиатура.
    first: Option<Id>,
    last: Option<Id>,
}

impl Scratch {
    /// Включённая строка корневого меню, в порядке показа.
    fn root(&mut self, id: Id, submenu: bool) {
        if submenu {
            self.root_sub.push(id);
        } else {
            self.root_leaf.push(id);
        }
        self.first.get_or_insert(id);
        self.last = Some(id);
    }
}

enum Kind {
    Menu(usize),
    Overflow,
}

struct Slot {
    kind: Kind,
    rect: Rect,
    enabled: bool,
}

impl MenuBar {
    /// Полоса с цветами по умолчанию. `id_salt` отличает полосы друг от друга.
    #[must_use]
    pub fn new(id_salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: Id::unique(("egui_menu_bar", id_salt)),
            style: MenuStyle::default(),
            alt_activation: false,
            shortcuts: true,
            overflow_label: "Ещё".to_owned(),
            skin: None,
        }
    }

    /// Выпадающие меню и подсказки пунктов в скине оверлеев: рамка
    /// [`OverlaySkin::frame`], стиль [`OverlaySkin::apply_menu`] — как у
    /// меню `egui-popup`; подменю наследуют стиль. Без вызова — меню в стиле
    /// `Ui`, подсказки в скине контекста ([`OverlaySkin::current`]).
    #[must_use]
    pub fn skin(mut self, skin: &OverlaySkin) -> Self {
        self.skin = Some(*skin);
        self
    }

    /// Внешний вид.
    #[must_use]
    pub fn style(mut self, style: MenuStyle) -> Self {
        self.style = style;
        self
    }

    /// Касание Alt и F10 переводят фокус на полосу; повторное касание или Esc
    /// возвращают его. По умолчанию **выключено**: это глобальный захват
    /// клавиатуры (Alt служит модификатором жестов, F10 — «шаг с обходом» в
    /// отладчиках, две полосы на одном `Context` реагировали бы на одно
    /// касание вместе). Включает приложение, у которого полоса — главное меню
    /// окна.
    #[must_use]
    pub fn alt_activation(mut self, on: bool) -> Self {
        self.alt_activation = on;
        self
    }

    /// Обрабатывать сочетания клавиш пунктов. По умолчанию включено; если
    /// сочетания нужны без полосы — [`consume_shortcuts`].
    #[must_use]
    pub fn shortcuts(mut self, on: bool) -> Self {
        self.shortcuts = on;
        self
    }

    /// Доступное имя кнопки «…» / гамбургера (AccessKit).
    #[must_use]
    pub fn overflow_label(mut self, label: impl Into<String>) -> Self {
        self.overflow_label = label.into();
        self
    }

    /// Рисует полосу слева направо в `ui`, не шире `ui.available_width()`.
    pub fn show<A: Clone>(&self, ui: &mut Ui, menus: &[Menu<A>]) -> MenuOutput<A> {
        let ctx = ui.ctx().clone();
        let style = self.style.normalized();
        let mut mem: BarMem = ctx.data_mut(|d| d.get_temp(self.id)).unwrap_or_default();

        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut action = if self.shortcuts {
            consume_shortcuts(&ctx, menus)
        } else {
            None
        };
        self.keyboard(&ctx, &mut mem);

        // Раскладка.
        let font = FontId::proportional(style.font_size);
        let galleys: Vec<_> = menus
            .iter()
            .map(|m| {
                ui.painter()
                    .layout_no_wrap(m.label.clone(), font.clone(), Color32::PLACEHOLDER)
            })
            .collect();
        let widths: Vec<f32> = galleys
            .iter()
            .map(|g| g.size().x + 2.0 * style.padding_x)
            .collect();
        // Не выше места, которое дал `ui` (слот заголовка ниже стиля по умолчанию).
        let avail_h = ui.available_height();
        let h = if avail_h.is_finite() {
            style.height.min(avail_h.max(0.0))
        } else {
            style.height
        };
        let fitted = fit(&widths, style.gap, ui.available_width(), h);
        let shown = fitted.visible;
        let has_overflow = fitted.overflow != Overflow::None;

        let mut slots: Vec<Slot> = Vec::with_capacity(shown + 1);
        let mut used = 0.0;
        for (i, w) in widths.iter().take(shown).enumerate() {
            slots.push(Slot {
                kind: Kind::Menu(i),
                rect: Rect::from_min_size(pos2(used, 0.0), vec2(*w, h)),
                enabled: menus[i].enabled,
            });
            used += w + style.gap;
        }
        if has_overflow {
            slots.push(Slot {
                kind: Kind::Overflow,
                rect: Rect::from_min_size(pos2(used, 0.0), vec2(h, h)),
                enabled: true,
            });
            used += h;
        } else {
            used = (used - style.gap).max(0.0);
        }
        // Включено ли «…»: если все спрятанные меню выключены — серая кнопка.
        if has_overflow && let Some(last) = slots.last_mut() {
            last.enabled = menus[shown..].iter().any(|m| m.enabled);
        }
        let (area, _) = ui.allocate_exact_size(vec2(used, h), Sense::hover());
        for s in &mut slots {
            s.rect = s.rect.translate(area.min.to_vec2());
        }

        // Идентификаторы по подписи (и номеру повтора), не по позиции: при
        // вставке меню в начало открытое меню остаётся тем же.
        let keys: Vec<Id> = menus
            .iter()
            .enumerate()
            .map(|(i, m)| match m.id {
                Some(id) => self.id.with(("menu-id", id)),
                None => {
                    let nth = menus[..i].iter().filter(|o| o.label == m.label).count();
                    self.id.with(("menu", m.label.as_str(), nth))
                }
            })
            .collect();

        // Отклики.
        let resps: Vec<Response> = slots
            .iter()
            .map(|s| {
                let key = match s.kind {
                    Kind::Menu(i) => keys[i],
                    Kind::Overflow => self.id.with("overflow"),
                };
                ui.interact(
                    s.rect,
                    key,
                    if s.enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                )
            })
            .collect();
        let popup_ids: Vec<Id> = resps.iter().map(|r| Popup::menu(r).get_id()).collect();

        // Переключение наведением, пока одно из меню полосы открыто. Курсор
        // должен двигаться: неподвижный под другим меню не должен перебивать
        // меню, открытое с клавиатуры.
        let any_open = popup_ids.iter().any(|p| Popup::is_id_open(&ctx, *p));
        if any_open && ui.input(|i| i.pointer.is_moving()) {
            for ((r, p), slot) in resps.iter().zip(&popup_ids).zip(&slots) {
                if slot.enabled && r.hovered() && !r.clicked() && !Popup::is_id_open(&ctx, *p) {
                    Popup::open_id(&ctx, *p);
                }
            }
        }

        // Рисование и выпадающие меню.
        let mut scratch = Scratch::default();
        let mut tops = Vec::with_capacity(slots.len());
        for ((slot, resp), popup) in slots.iter().zip(&resps).zip(&popup_ids) {
            let label: &str = match slot.kind {
                Kind::Menu(i) => &menus[i].label,
                Kind::Overflow => &self.overflow_label,
            };
            resp.widget_info(|| WidgetInfo::labeled(Role::MenuItem, slot.enabled, label));
            let open = Popup::is_id_open(&ctx, *popup);
            let hot = slot.enabled && (resp.hovered() || resp.has_focus() || open);
            let t = ctx.animate_bool_with_time(resp.id, hot, style.fade);
            let col = if slot.enabled {
                style.fg.lerp_to_gamma(style.fg_hover, t)
            } else {
                style.fg_disabled
            };
            let painter = ui.painter();
            match slot.kind {
                Kind::Menu(i) => {
                    let g = &galleys[i];
                    let pos = slot.rect.center() - g.size() * 0.5;
                    painter.galley(pos, Arc::clone(g), col);
                }
                Kind::Overflow if fitted.overflow == Overflow::Hamburger => {
                    let c = slot.rect.center();
                    for dy in [-4.0, 0.0, 4.0] {
                        painter.line_segment(
                            [pos2(c.x - 6.0, c.y + dy), pos2(c.x + 6.0, c.y + dy)],
                            Stroke::new(1.5, col),
                        );
                    }
                }
                Kind::Overflow => {
                    let c = slot.rect.center();
                    for dx in [-5.0, 0.0, 5.0] {
                        painter.circle_filled(pos2(c.x + dx, c.y), 1.6, col);
                    }
                }
            }
            if resp.has_focus() {
                let y = slot.rect.bottom() - 3.0;
                painter.line_segment(
                    [
                        pos2(slot.rect.left() + style.padding_x.min(8.0), y),
                        pos2(slot.rect.right() - style.padding_x.min(8.0), y),
                    ],
                    Stroke::new(1.0, col),
                );
            }
            if !slot.enabled {
                continue;
            }
            tops.push(Top {
                button: resp.id,
                popup: *popup,
            });
            let hidden: Vec<usize> = match slot.kind {
                Kind::Overflow => (shown..menus.len()).collect(),
                Kind::Menu(_) => Vec::new(),
            };
            let mut dropdown = Popup::menu(resp);
            if let Some(skin) = self.skin {
                dropdown = dropdown
                    .frame(skin.frame())
                    .style(move |s: &mut egui::Style| skin.apply_menu(s));
            }
            dropdown.show(|ui| match slot.kind {
                Kind::Menu(i) => {
                    self.entries_ui(ui, &menus[i].entries, &mut action, &mut scratch, 0);
                }
                Kind::Overflow => {
                    for i in hidden {
                        let m = &menus[i];
                        // Состав «…» меняется с шириной: id — от меню.
                        let r = ui
                            .push_id(slots_id(menus, i), |ui| {
                                ui.add_enabled_ui(m.enabled, |ui| {
                                    SubMenuButton::new(m.label.as_str())
                                        .ui(ui, |ui| {
                                            self.entries_ui(
                                                ui,
                                                &m.entries,
                                                &mut action,
                                                &mut scratch,
                                                1,
                                            );
                                        })
                                        .0
                                })
                                .inner
                            })
                            .inner;
                        if m.enabled {
                            scratch.root(r.id, true);
                        }
                    }
                }
            });
        }

        mem.tops = tops;
        mem.root_leaf = scratch.root_leaf;
        mem.root_sub = scratch.root_sub;
        if let Some(last) = mem.enter {
            if let Some(id) = if last { scratch.last } else { scratch.first } {
                ctx.memory_mut(|m| m.request_focus(id));
                mem.enter = None;
            } else if !mem.tops.iter().any(|t| Popup::is_id_open(&ctx, t.popup)) {
                mem.enter = None; // меню закрылось, не дождавшись пунктов
            }
        }
        self.after(&ctx, &mut mem, esc);
        mem.last_focus = ctx.memory(|m| m.focused());
        let active = mem.active;
        ctx.data_mut(|d| d.insert_temp(self.id, mem));

        MenuOutput {
            action,
            used_width: used,
            overflow: fitted.overflow,
            active,
        }
    }

    /// Alt / F10 и переходы Left/Right. Работает по идентификаторам прошлого
    /// кадра — раскладка текущего ещё не построена.
    fn keyboard(&self, ctx: &Context, mem: &mut BarMem) {
        let focused = ctx.memory(|m| m.focused());
        let on_top = focused.and_then(|f| mem.tops.iter().position(|t| t.button == f));
        let on_leaf = focused.is_some_and(|f| mem.root_leaf.contains(&f));
        let on_sub = focused.is_some_and(|f| mem.root_sub.contains(&f));
        let open_idx = mem
            .tops
            .iter()
            .position(|t| Popup::is_id_open(ctx, t.popup));

        if self.alt_activation {
            let t = ctx.input(|i| alt_input(&i.events, i.modifiers));
            let tap = mem.alt.update(t.alt_down, t.other) || t.tap_in_frame;
            if tap || t.f10 {
                if mem.active || open_idx.is_some() {
                    leave(ctx, mem);
                } else if let Some(first) = mem.tops.first() {
                    mem.active = true;
                    mem.prev_focus = focused;
                    ctx.memory_mut(|m| m.request_focus(first.button));
                }
                if t.f10 {
                    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F10));
                }
                return;
            }
        }

        // Down/Up на кнопке закрытого меню открывают его (штатная навигация
        // egui сама войдёт в первый/последний пункт в этом же кадре).
        if let Some(i) = on_top
            && open_idx.is_none()
            && ctx.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp))
        {
            Popup::open_id(ctx, mem.tops[i].popup);
            mem.enter = Some(ctx.input(|i| i.key_pressed(Key::ArrowUp)));
            mem.active = true;
            return;
        }

        let n = mem.tops.len();
        if n == 0 || !(on_top.is_some() || on_leaf || on_sub) {
            return;
        }
        // Right на подменю открывает его (это делает egui), Left уходит влево.
        let step = if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            -1
        } else if (on_top.is_some() || on_leaf)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight))
        {
            1
        } else {
            return;
        };
        let Some(cur) = on_top.or(open_idx) else {
            return;
        };
        let next = (cur as isize + step).rem_euclid(n as isize) as usize;
        let target = mem.tops[next];
        ctx.memory_mut(|m| {
            // Иначе штатная навигация egui в этом же кадре перебьёт переход.
            m.move_focus(FocusDirection::None);
            m.request_focus(target.button);
        });
        if open_idx.is_some() {
            Popup::open_id(ctx, target.popup);
            mem.enter = Some(false);
        }
        mem.active = true;
    }

    /// Закрытие меню: Esc возвращает фокус на кнопку, остальное — выход из
    /// режима клавиатуры с возвратом фокуса.
    fn after(&self, ctx: &Context, mem: &mut BarMem, esc: bool) {
        let open = mem
            .tops
            .iter()
            .find(|t| Popup::is_id_open(ctx, t.popup))
            .map(|t| t.button);
        if let Some(button) = open {
            mem.active = true;
            mem.open_last = Some(button);
            return;
        }
        if let Some(button) = mem.open_last.take() {
            if esc && mem.tops.iter().any(|t| t.button == button) {
                ctx.memory_mut(|m| m.request_focus(button));
            } else {
                restore_if_vanished(ctx, mem);
                mem.active = false;
                mem.prev_focus = None;
            }
            return;
        }
        if esc
            && mem
                .last_focus
                .is_some_and(|f| mem.tops.iter().any(|t| t.button == f))
        {
            leave(ctx, mem);
            return;
        }
        // Фокус ушёл из полосы (клик в поле, Tab): режим клавиатуры кончился,
        // иначе следующее касание Alt «выключало» бы его, а не активировало.
        if mem.active && !esc {
            let focused = ctx.memory(|m| m.focused());
            if focused.is_none_or(|f| !mem.owns(f)) {
                mem.active = false;
                mem.prev_focus = None;
            }
        }
    }

    /// Пункты выпадающего меню. `depth == 0` — корневое меню: его строки
    /// нужны для перехода Left/Right и входа с клавиатуры.
    fn entries_ui<A: Clone>(
        &self,
        ui: &mut Ui,
        entries: &[Entry<A>],
        action: &mut Option<A>,
        scratch: &mut Scratch,
        depth: usize,
    ) {
        scroll_if_tall(ui, |ui, tall| {
            self.entries_body(ui, entries, action, scratch, depth, tall);
        });
    }

    fn entries_body<A: Clone>(
        &self,
        ui: &mut Ui,
        entries: &[Entry<A>],
        action: &mut Option<A>,
        scratch: &mut Scratch,
        depth: usize,
        tall: bool,
    ) {
        let leading = Leading::of(entries);
        for (index, entry) in entries.iter().enumerate() {
            match entry {
                Entry::Separator => {
                    ui.separator();
                }
                Entry::Item(item) => {
                    let r = item::show(ui, item, leading, self.skin.as_ref());
                    if depth == 0 && item.enabled {
                        scratch.root(r.id, false);
                    }
                    if tall {
                        keep_in_view(ui, &r);
                    }
                    // Сочетание этого кадра уже выбрало действие — оно важнее.
                    if r.clicked() {
                        action.get_or_insert_with(|| item.action.clone());
                    }
                }
                Entry::Submenu(menu) => {
                    // Id подменю — от его имени, а не от места в списке: пункт,
                    // вставленный выше, не должен закрыть открытое подменю.
                    let nth = entries[..index]
                        .iter()
                        .filter(|e| matches!(e, Entry::Submenu(m) if m.label == menu.label))
                        .count();
                    let key = menu
                        .id
                        .unwrap_or_else(|| Id::unique(("submenu", &menu.label, nth)));
                    // Явный `scope_id`: `push_id` подмешал бы в id виджетов номер
                    // места в списке.
                    let scope = egui::UiBuilder::new().scope_id(ui.scope_id().with(key));
                    let r = ui
                        .scope_builder(scope, |ui| {
                            ui.add_enabled_ui(menu.enabled, |ui| {
                                SubMenuButton::new(leading.atoms(ui, None, None, &menu.label))
                                    .ui(ui, |ui| {
                                        self.entries_ui(
                                            ui,
                                            &menu.entries,
                                            action,
                                            scratch,
                                            depth + 1,
                                        );
                                    })
                                    .0
                            })
                            .inner
                        })
                        .inner;
                    if depth == 0 && menu.enabled {
                        scratch.root(r.id, true);
                    }
                    if tall {
                        keep_in_view(ui, &r);
                    }
                }
            }
        }
    }
}

/// Id меню `i` полосы внутри «…»: явный или подпись с номером её повтора.
fn slots_id<A>(menus: &[Menu<A>], i: usize) -> Id {
    menus[i].id.unwrap_or_else(|| {
        let nth = menus[..i]
            .iter()
            .filter(|m| m.label == menus[i].label)
            .count();
        Id::unique(("overflowed", &menus[i].label, nth))
    })
}

/// Пункт, получивший фокус с клавиатуры, прокручивается на вид вместе с
/// соседями: стрелка находит только те пункты, что видны. Только внутри своей
/// `ScrollArea`: цель прокрутки в egui общая на кадр, и без неё сдвинулась бы
/// чужая область.
fn keep_in_view(ui: &Ui, r: &egui::Response) {
    if r.gained_focus() {
        let near = egui::vec2(0.0, r.rect.height() * 1.5);
        ui.scroll_to_rect(r.rect.expand2(near), None);
    }
}

/// Меню выше окна прокручивается: иначе нижние пункты не увидеть и не нажать.
/// Обычное меню рисуется как раньше, без `ScrollArea`.
fn scroll_if_tall(ui: &mut Ui, body: impl FnOnce(&mut Ui, bool)) {
    // Поля и рамка меню плюс отступ от краёв окна.
    const MARGIN: f32 = 24.0;
    let limit = (ui.ctx().content_rect().height() - MARGIN).max(48.0);
    let key = ui.scope_id().with("egui-menu.height");
    let tall = ui
        .data(|d| d.get_temp::<f32>(key))
        .is_some_and(|h| h > limit);
    let height = if tall {
        egui::ScrollArea::vertical()
            .max_height(limit)
            .min_scrolled_height(limit)
            .show(ui, |ui| body(ui, true))
            .content_size
            .y
    } else {
        ui.scope(|ui| body(ui, false)).response.rect.height()
    };
    ui.data_mut(|d| d.insert_temp(key, height));
    if !tall && height > limit {
        ui.ctx().request_discard("высокое меню");
    }
}

impl BarMem {
    /// Принадлежит ли виджет полосе (её кнопка или пункт корневого меню).
    fn owns(&self, id: Id) -> bool {
        self.tops.iter().any(|t| t.button == id)
            || self.root_leaf.contains(&id)
            || self.root_sub.contains(&id)
    }
}

/// Что из входящих событий кадра важно для касания Alt.
struct AltInput {
    /// Alt зажат (по `Modifiers`).
    alt_down: bool,
    /// Между нажатием и отпусканием было что-то ещё: клавиша, текст, мышь,
    /// потеря фокуса окна, колесо, жест; либо Ctrl/Shift/Cmd вместе с Alt.
    other: bool,
    /// Нажатие и отпускание Alt пришли в одном кадре без помех.
    tap_in_frame: bool,
    /// Чистое нажатие F10 (без модификаторов и автоповтора).
    f10: bool,
}

fn alt_input(events: &[Event], m: Modifiers) -> AltInput {
    let is_alt = |k: &Key| matches!(k, Key::AltLeft | Key::AltRight);
    let (mut pressed, mut released, mut other, mut f10) = (false, false, false, false);
    for e in events {
        match e {
            // Сам Alt приходит как `Key::AltLeft/AltRight` и как смена
            // модификаторов; движение курсора ничему не мешает.
            Event::Key {
                key, pressed: true, ..
            } if is_alt(key) => pressed = true,
            Event::Key {
                key,
                pressed: false,
                ..
            } if is_alt(key) => released = true,
            Event::ModifiersChanged(_)
            | Event::PointerMoved(_)
            | Event::MouseMoved(_)
            | Event::Key { pressed: false, .. } => {}
            Event::Key {
                key: Key::F10,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if modifiers.is_none() => f10 = true,
            // Всё остальное (в том числе `WindowFocused(false)` при Alt+Tab,
            // колесо, жесты, текст) — Alt был модификатором.
            _ => other = true,
        }
    }
    let with_others = m.ctrl || m.shift || m.mac_cmd;
    AltInput {
        alt_down: m.alt,
        other: other || with_others,
        tap_in_frame: pressed && released && !other && !with_others,
        f10,
    }
}

/// Выход из режима клавиатуры: закрыть свои меню, вернуть фокус.
fn leave(ctx: &Context, mem: &mut BarMem) {
    for t in &mem.tops {
        Popup::close_id(ctx, t.popup);
    }
    // Фокус трогаем, только если он ещё у полосы (или потерян с её меню):
    // пользователь мог уже кликнуть в поле — там он и должен остаться.
    let focused = ctx.memory(|m| m.focused());
    let ours = focused.is_none_or(|f| mem.owns(f));
    let prev = mem.prev_focus.take();
    if ours {
        match (prev, focused) {
            (Some(prev), _) => ctx.memory_mut(|m| m.request_focus(prev)),
            (None, Some(f)) => ctx.memory_mut(|m| m.surrender_focus(f)),
            (None, None) => {}
        }
    }
    mem.active = false;
}

/// Меню закрылось не Esc: фокус возвращаем, только если он потерян вместе с
/// закрытым меню (клик по пункту). Если пользователь кликнул в другое место,
/// фокус там — не трогаем.
fn restore_if_vanished(ctx: &Context, mem: &BarMem) {
    let focused = ctx.memory(|m| m.focused());
    let vanished = focused.is_none_or(|f| {
        mem.root_leaf.contains(&f)
            || mem.root_sub.contains(&f)
            || mem.tops.iter().any(|t| t.button == f)
    });
    if vanished && let Some(prev) = mem.prev_focus {
        ctx.memory_mut(|m| m.request_focus(prev));
    }
}
