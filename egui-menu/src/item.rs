//! Строка пункта: отметка, значок, подпись, счётчик, подпись клавиши и
//! подсказка поверх штатной кнопки меню egui.
//!
//! Отметка и значок рисуются атомами-рисунками, а не текстом: в доступное
//! имя кнопки не попадают символы шрифта значков, а галочка не зависит от
//! шрифта. Состояния кнопки (цвет, фокус) ведёт сам egui.

use egui::accesskit::Toggled;
use egui::{
    Atom, Atoms, Button, Color32, FontSelection, Painter, Rect, Response, RichText, Role, Stroke,
    TextStyle, TextWrapMode, Ui, Vec2, WidgetText, pos2,
};
use egui_hint::{HintExt as _, HintOptions, HintWhen};
use egui_mods_core::overlay::OverlaySkin;
use egui_mods_core::shortcut::format_shortcut;
use egui_mods_core::text::ink_centered;

use crate::model::{Badge, BadgeKind, Entry, Item, Mark};

/// Какие колонки слева от подписей нужны меню: место под них занимают все
/// строки, иначе подписи стояли бы на разных осях. Нет ни отметок, ни
/// значков — нет и колонок.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Leading {
    mark: bool,
    icon: bool,
}

impl Leading {
    pub(crate) fn of<A>(entries: &[Entry<A>]) -> Self {
        entries.iter().fold(Self::default(), |l, e| match e {
            Entry::Item(i) => Self {
                mark: l.mark || i.mark.is_some(),
                icon: l.icon || i.icon.is_some(),
            },
            _ => l,
        })
    }

    /// Колонки и подпись строки.
    pub(crate) fn atoms<'a>(
        self,
        ui: &Ui,
        mark: Option<Mark>,
        icon: Option<&'a RichText>,
        label: &'a str,
    ) -> Atoms<'a> {
        let size = Vec2::splat(ui.text_style_height(&TextStyle::Button));
        let mut atoms = Atoms::default();
        if self.mark {
            atoms.push_right(Atom::paint(size, move |ui, args| {
                if let Some(mark) = mark {
                    paint_mark(ui.painter(), args.rect, mark, args.fallback_text_color);
                }
            }));
        }
        if self.icon {
            atoms.push_right(Atom::paint(size, move |ui, args| {
                if let Some(icon) = icon {
                    paint_icon(ui, args.rect, icon, args.fallback_text_color);
                }
            }));
        }
        atoms.push_right(label);
        atoms
    }
}

/// Галочка или точка по центру `rect`. Невыбранный пункт — пустое место.
fn paint_mark(painter: &Painter, rect: Rect, mark: Mark, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    match mark {
        Mark::Check(true) => {
            let stroke = Stroke::new(1.5, color);
            let points = [
                pos2(c.x - 0.28 * s, c.y),
                pos2(c.x - 0.08 * s, c.y + 0.2 * s),
                pos2(c.x + 0.3 * s, c.y - 0.22 * s),
            ];
            painter.line(points.to_vec(), stroke);
        }
        Mark::Radio(true) => {
            painter.circle_filled(c, 0.18 * s, color);
        }
        Mark::Check(false) | Mark::Radio(false) => {}
    }
}

fn paint_icon(ui: &Ui, rect: Rect, icon: &RichText, color: Color32) {
    let galley = WidgetText::from(icon.clone()).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        FontSelection::Style(TextStyle::Button),
    );
    let pos = ink_centered(rect.center(), &galley, ui.pixels_per_point());
    ui.painter().galley(pos, galley, color);
}

fn badge_text(ui: &Ui, badge: Badge) -> RichText {
    let v = ui.visuals();
    let color = match badge.kind {
        BadgeKind::Neutral => v.weak_text_color(),
        BadgeKind::Warning => v.warn_fg_color,
        BadgeKind::Critical => v.error_fg_color,
    };
    let text = if badge.value > 99 {
        "99+".to_owned()
    } else {
        badge.value.to_string()
    };
    RichText::new(text).color(color)
}

/// Рисует пункт и его подсказку. `skin` — скин полосы для подсказки; `None`
/// — скин контекста.
pub(crate) fn show<A>(
    ui: &mut Ui,
    item: &Item<A>,
    leading: Leading,
    skin: Option<&OverlaySkin>,
) -> Response {
    // Справа — одна распорка: счётчик вплотную к подписи клавиши.
    let mut right = Atoms::default();
    if let Some(badge) = item.badge {
        right.push_right(badge_text(ui, badge));
    }
    let key = match (&item.shortcut_text, &item.shortcut) {
        (Some(text), _) => Some(text.clone()),
        (None, Some(sc)) => Some(format_shortcut(ui.ctx(), sc)),
        (None, None) => None,
    };
    if let Some(key) = key {
        right.push_right(key);
    }
    let mut button = Button::new(leading.atoms(ui, item.mark, item.icon.as_ref(), &item.label));
    if !right.is_empty() {
        button = button.shortcut_text(right);
    }
    let r = ui.add_enabled(item.enabled, button);
    if let Some(mark) = item.mark {
        let (role, on) = match mark {
            Mark::Check(on) => (Role::MenuItemCheckBox, on),
            Mark::Radio(on) => (Role::MenuItemRadio, on),
        };
        r.ctx.accesskit_node_builder(r.id, |n| {
            n.set_role(role);
            n.set_toggled(Toggled::from(on));
        });
    }
    match &item.hint {
        Some(hint) => {
            let skin = skin
                .copied()
                .unwrap_or_else(|| OverlaySkin::current(ui.ctx()));
            let opts = HintOptions::new().when(HintWhen::Always);
            r.hint_ui_opts(&skin, &opts, |ui| {
                ui.label(hint.as_str());
            })
        }
        None => r,
    }
}
