//! Разделитель фиксированной раскладки, не требующий дерева дока или вкладок.

use egui::{
    CursorIcon, Event, EventFilter, Id, Key, Modifiers, PointerButton, Rect, Response, Sense, Ui,
};
use egui_mods_core::sanitize::{clamp_or, non_negative_or};

use crate::config::{KEYBOARD_FINE_STEP, KEYBOARD_STEP};
use crate::{DockTheme, SplitAxis};

/// Пределы и поведение одного разделителя. Размеры — логические px egui,
/// не физические пиксели дисплея. `max` задаётся владельцем раскладки с учётом
/// минимума второй панели. При `max < min` побеждает `max` (не выйти за контейнер).
#[derive(Clone, Debug)]
pub struct SplitterConfig {
    /// Минимальный размер первой панели.
    pub min: f32,
    /// Максимальный размер первой панели.
    pub max: f32,
    /// Размер после двойного клика, ограниченный `min` / `max`.
    pub default_size: f32,
    /// Толщина линии в покое.
    pub width: f32,
    /// Толщина линии при наведении и активном жесте.
    pub active_width: f32,
    /// Толщина зоны захвата; не меньше видимой линии.
    pub splitter_hit: f32,
    /// Разрешить изменение размера. По умолчанию выключено.
    pub resizable: bool,
    /// Tab, стрелки (10 px), Shift+стрелки (1 px), Home/End и AccessKit.
    /// По умолчанию выключено, как в `DockConfig`.
    pub keyboard_splitters: bool,
    /// Подпись узла доступности.
    pub label: String,
}

impl Default for SplitterConfig {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 10000.0,
            default_size: 200.0,
            width: 1.0,
            active_width: 2.0,
            splitter_hit: 6.0,
            resizable: false,
            keyboard_splitters: false,
            label: "Разделитель".into(),
        }
    }
}

/// Итог текущего кадра. Сохраняйте размер при `committed`, а не на каждом
/// движении. После отмены сохраняется последний применённый размер.
pub struct SplitterResponse {
    /// Ответ egui для тултипов и интеграции с фокусом.
    pub response: Response,
    /// Новый размер первой панели, уже записанный в аргумент `size`.
    pub size: f32,
    /// Размер изменился в этом кадре (включая нормализацию).
    pub changed: bool,
    /// Курсор над зоной захвата.
    pub hovered: bool,
    /// Разделитель владеет жестом Primary.
    pub dragged: bool,
    /// Жест завершён отпусканием или отменой; один раз.
    pub drag_stopped: bool,
    /// Изменённый размер готов к сохранению: завершение жеста, клавиша или сброс.
    pub committed: bool,
}

#[derive(Clone, Copy)]
struct Drag {
    origin: f32,
    size: f32,
    dirty: bool,
}

/// Обрабатывает ввод и рисует линию в центре `rect`. `Horizontal` меняет ширину
/// (вертикальная полоса), `Vertical` — высоту (горизонтальная полоса).
///
/// Вызывайте до отрисовки соседних панелей: итоговая координата Primary release
/// применяется в текущем кадре. `rect` описывает полосу при входном `size`;
/// линия сдвигается на применённую разницу, а владелец строит панели по новому
/// `size`. Идентификаторы экземпляров должны быть уникальны и стабильны.
/// Нет таймеров, анимаций и запросов repaint в покое.
#[must_use]
pub fn splitter(
    ui: &mut Ui,
    id: Id,
    axis: SplitAxis,
    size: &mut f32,
    rect: Rect,
    config: &SplitterConfig,
    theme: &DockTheme,
) -> SplitterResponse {
    let max = non_negative_or(config.max, 10000.0);
    let min = non_negative_or(config.min, 0.0).min(max);
    let before = *size;
    let initial = clamp_or(before, min, max, min);
    *size = initial;
    let horizontal = axis == SplitAxis::Horizontal;
    let width = clamp_or(config.width, 0.0, 64.0, 1.0);
    let active_width = clamp_or(config.active_width, 0.0, 64.0, 2.0);
    let hit_width = clamp_or(config.splitter_hit, 0.0, 256.0, 6.0)
        .max(width)
        .max(active_width);
    let coord = |p: egui::Pos2| if horizontal { p.x } else { p.y };
    let valid = rect.is_finite() && rect.is_positive();
    let hit = if valid {
        if horizontal {
            Rect::from_center_size(rect.center(), egui::vec2(hit_width, rect.height()))
        } else {
            Rect::from_center_size(rect.center(), egui::vec2(rect.width(), hit_width))
        }
        .intersect(ui.clip_rect())
    } else {
        Rect::NOTHING
    };
    let ready = config.resizable
        && ui.is_enabled()
        && hit.is_positive()
        && ui.input(|i| i.raw.focused && !i.key_pressed(Key::Escape))
        && ui.ctx().memory(|m| m.is_above_modal_layer(ui.layer_id()));
    let keyboard = ready && config.keyboard_splitters;
    let sense = if keyboard {
        Sense::click_and_drag()
    } else if ready {
        Sense::CLICK | Sense::DRAG
    } else {
        Sense::hover()
    };
    let mut response = ui.interact(hit, id, sense);
    let state_id = id.with("standalone-splitter-drag");
    let mut drag = ui.ctx().data_mut(|d| d.get_temp::<Drag>(state_id));
    let release = ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                ..
            } => Some(*pos),
            _ => None,
        })
    });
    let press = ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                ..
            } => Some(*pos),
            _ => None,
        })
    });
    let pointer_owned =
        response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    // egui завершает drag при отпускании любой кнопки. Восстанавливаем только
    // доказанного владельца Primary, не отдавая его Secondary release.
    if ready && drag.is_some() && release.is_none()
        && ui.ctx().dragged_id().is_none() && ui.ctx().drag_stopped_id() == Some(id)
        && ui.input(|i| i.pointer.primary_down() && i.events.iter().any(|e|
            matches!(e, Event::PointerButton { button, pressed: false, .. } if *button != PointerButton::Primary))) {
        ui.ctx().set_dragged_id(id);
    }
    if ready
        && drag.is_none()
        && ((response.dragged_by(PointerButton::Primary) && ui.ctx().dragged_id() == Some(id))
            || (press.is_some() && pointer_owned))
    {
        drag = Some(Drag {
            // Запоминаем press до порога drag: первый move может прийти в
            // том же кадре, что и release, когда `dragged()` уже false.
            origin: press
                .or_else(|| ui.input(|i| i.pointer.press_origin()))
                .map(coord)
                .unwrap_or_else(|| coord(rect.center())),
            size: initial,
            dirty: false,
        });
    }
    let mut drag_stopped = false;
    let mut committed = false;
    if let Some(mut gesture) = drag {
        let owned = ui.ctx().dragged_id() == Some(id)
            || (ui.ctx().dragged_id().is_none()
                && ui.ctx().drag_stopped_id().is_none_or(|owner| owner == id)
                && (pointer_owned || release.is_some()));
        if ready
            && owned
            && let Some(p) = release.or_else(|| ui.input(|i| i.pointer.interact_pos()))
        {
            *size = clamp_or(gesture.size + coord(p) - gesture.origin, min, max, initial);
            gesture.dirty |= *size != initial;
        }
        if !ready || !owned || release.is_some() || !ui.input(|i| i.pointer.primary_down()) {
            drag_stopped = true;
            committed = gesture.dirty;
            drag = None;
            if ui.ctx().dragged_id() == Some(id) {
                ui.ctx().stop_dragging();
            }
        } else {
            drag = Some(gesture);
        }
    }
    if ready && response.double_clicked_by(PointerButton::Primary) {
        *size = clamp_or(config.default_size, min, max, min);
        committed |= *size != initial;
    }
    if keyboard {
        let old = *size;
        *size = keyboard_size(ui, id, horizontal, response.has_focus(), old, min, max);
        committed |= *size != old;
        if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        tab: false,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: false,
                    },
                )
            });
            if response.gained_focus() {
                ui.ctx().request_repaint();
            }
        }
    }
    ui.ctx().data_mut(|d| {
        if let Some(drag) = drag {
            d.insert_temp(state_id, drag);
        } else {
            d.remove::<Drag>(state_id);
        }
    });
    if ready {
        ui.ctx().accesskit_node_builder(id, |n| {
            n.set_role(egui::accesskit::Role::Splitter);
            n.set_label(config.label.as_str());
            if keyboard {
                n.set_min_numeric_value(f64::from(min));
                n.set_max_numeric_value(f64::from(max));
                n.set_numeric_value(f64::from(*size));
                for action in [
                    egui::accesskit::Action::Increment,
                    egui::accesskit::Action::Decrement,
                    egui::accesskit::Action::SetValue,
                ] {
                    n.add_action(action);
                }
            }
        });
    }
    let dragged = drag.is_some() && ui.ctx().dragged_id() == Some(id);
    let hovered = ready && response.hovered();
    if hovered || dragged {
        ui.ctx().set_cursor_icon(if horizontal {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        });
    }
    if valid {
        let active = dragged || (keyboard && response.has_focus());
        let color = if active {
            theme.splitter_active
        } else if hovered {
            theme.splitter_hover
        } else {
            theme.splitter
        };
        let thickness = if active || hovered {
            active_width
        } else {
            width
        };
        let offset = *size - initial;
        let center = rect.center()
            + if horizontal {
                egui::vec2(offset, 0.0)
            } else {
                egui::vec2(0.0, offset)
            };
        let line = Rect::from_center_size(
            center,
            if horizontal {
                egui::vec2(thickness, rect.height())
            } else {
                egui::vec2(rect.width(), thickness)
            },
        );
        ui.painter().rect_filled(line, 0.0, color);
    }
    let changed = *size != before;
    if changed {
        response.mark_changed();
    }
    SplitterResponse {
        response,
        size: *size,
        changed,
        hovered,
        dragged,
        drag_stopped,
        committed,
    }
}

fn keyboard_size(
    ui: &Ui,
    id: Id,
    horizontal: bool,
    focused: bool,
    current: f32,
    min: f32,
    max: f32,
) -> f32 {
    use egui::accesskit::{Action, ActionData};
    let mut next = current;
    ui.input(|i| {
        next += (i.num_accesskit_action_requests(id, Action::Increment) as f32
            - i.num_accesskit_action_requests(id, Action::Decrement) as f32)
            * KEYBOARD_STEP;
        for request in i.accesskit_action_requests(id, Action::SetValue) {
            if let Some(ActionData::NumericValue(value)) = request.data
                && value.is_finite()
            {
                next = value.clamp(f64::from(min), f64::from(max)) as f32;
            }
        }
    });
    if focused {
        let (dec, inc) = if horizontal {
            (Key::ArrowLeft, Key::ArrowRight)
        } else {
            (Key::ArrowUp, Key::ArrowDown)
        };
        ui.input_mut(|i| {
            for (mods, px) in [
                (Modifiers::SHIFT, KEYBOARD_FINE_STEP),
                (Modifiers::NONE, KEYBOARD_STEP),
            ] {
                next += (i.count_and_consume_key(mods, inc) as f32
                    - i.count_and_consume_key(mods, dec) as f32)
                    * px;
            }
            if i.consume_key(Modifiers::NONE, Key::Home) {
                next = min;
            }
            if i.consume_key(Modifiers::NONE, Key::End) {
                next = max;
            }
        });
    }
    clamp_or(next, min, max, current)
}
