//! Кому адресован Esc, когда на экране несколько плавающих поверхностей: окна
//! (`egui-window`), панели (`egui-popup`), диалоги (`egui-modal`), меню egui.
//!
//! Правило одно: Esc достаётся **верхней** поверхности, которая его принимает,
//! и порядок отрисовки в коде на это не влияет. Диалоги egui знает сам
//! (`Memory::top_modal_layer`), окна всегда ниже панелей, списки на памяти egui
//! видны через `Popup::is_any_open`. Не хватает только панелей: их список egui
//! закрыт, поэтому они отмечаются здесь ([`register_panel`]).
//!
//! Список — свой у каждого вьюпорта: номера проходов у окон разные.

use egui::{Context, Id, LayerId, Popup};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Panel {
    layer: LayerId,
    takes_escape: bool,
}

/// Панели прошлого прохода (`prev`) и текущего.
#[derive(Clone, Default)]
struct Panels {
    pass: u64,
    prev: Vec<Panel>,
    cur: Vec<Panel>,
    /// До первой панели прохода уже был открыт список, не принадлежащий ни
    /// памяти egui, ни панелям (`egui::Popup::open(true)`).
    foreign: bool,
}

impl Panels {
    fn all(&self) -> impl Iterator<Item = &Panel> {
        self.prev.iter().chain(&self.cur)
    }
}

fn key(ctx: &Context) -> Id {
    Id::unique(("egui-mods-core::stack", ctx.viewport_id()))
}

/// Выполняет `f` над списком, приведённым к текущему проходу. Замыкание не
/// должно обращаться к `ctx`.
fn with<R>(ctx: &Context, f: impl FnOnce(&mut Panels) -> R) -> R {
    // Всё из `ctx` — до замыкания: внутри него контекст заперт.
    let (pass, id) = (ctx.cumulative_pass_nr(), key(ctx));
    ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_default::<Panels>(id);
        if st.pass != pass {
            let cur = std::mem::take(&mut st.cur);
            st.prev = if st.pass + 1 == pass { cur } else { Vec::new() };
            st.pass = pass;
            st.foreign = false;
        }
        f(st)
    })
}

/// Отметить панель открытой в этом проходе — **до** её `egui::Popup::show`.
/// `takes_escape == false`: панель на Esc не закрывается и ниже его пропускает.
pub fn register_panel(ctx: &Context, layer: LayerId, takes_escape: bool) {
    let popup_open = ctx.any_popup_open();
    with(ctx, |st| {
        if st.cur.is_empty() {
            st.foreign = popup_open;
        }
        st.cur.retain(|p| p.layer != layer);
        st.cur.push(Panel {
            layer,
            takes_escape,
        });
    });
}

/// Есть ли над `layer` панель, принимающая Esc. Панели, которой ещё нет в
/// порядке слоёв (открылась только что), место — наверху.
#[must_use]
pub fn panel_above(ctx: &Context, layer: LayerId) -> bool {
    let panels: Vec<LayerId> = with(ctx, |st| {
        st.all()
            .filter(|p| p.takes_escape && p.layer != layer)
            .map(|p| p.layer)
            .collect()
    });
    !panels.is_empty()
        && ctx.memory(|m| {
            let at = |l: LayerId| m.layer_ids().position(|x| x == l);
            let Some(mine) = at(layer) else {
                return false;
            };
            panels
                .iter()
                .any(|&l| at(l).is_none_or(|place| place > mine))
        })
}

/// Открыта ли хоть одна панель, принимающая Esc, — для поверхностей, которые
/// всегда ниже панелей (окна).
#[must_use]
pub fn any_panel(ctx: &Context) -> bool {
    with(ctx, |st| st.all().any(|p| p.takes_escape))
}

/// Открыт ли список egui (`ComboBox`, меню, `Popup::open(true)`), а не панель.
/// Первый Esc — его.
///
/// Список `Popup::open(true)`, нарисованный в этом проходе **после** панели,
/// неотличим от неё и не учитывается: такому списку место в памяти egui
/// (`Popup::open_memory`).
#[must_use]
pub fn egui_popup_open(ctx: &Context) -> bool {
    if Popup::is_any_open(ctx) {
        return true;
    }
    let popup_open = ctx.any_popup_open();
    with(ctx, |st| {
        if st.cur.is_empty() {
            popup_open
        } else {
            st.foreign
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Order, RawInput, ViewportId, ViewportInfo};

    fn layer(name: &str) -> LayerId {
        LayerId::new(Order::Foreground, Id::unique(name))
    }

    fn pass<R>(ctx: &Context, viewport: ViewportId, mut f: impl FnMut(&Context) -> R) -> R {
        let mut input = RawInput {
            viewport_id: viewport,
            ..Default::default()
        };
        input.viewports.insert(viewport, ViewportInfo::default());
        let mut out = None;
        ctx.run_ui(input, |ui| out = Some(f(ui.ctx())))
            .drop_without_applying_deltas();
        out.unwrap()
    }

    /// Панель видна и до своей отрисовки (по прошлому проходу), и после;
    /// перестали рисовать — забыта. Панель без Esc не считается.
    #[test]
    fn a_panel_is_known_before_and_after_it_is_drawn() {
        let ctx = Context::default();
        let root = ViewportId::ROOT;
        pass(&ctx, root, |c| {
            assert!(!any_panel(c));
            register_panel(c, layer("mute"), false);
            assert!(!any_panel(c));
            register_panel(c, layer("a"), true);
            assert!(any_panel(c));
        });
        assert!(pass(&ctx, root, any_panel), "по прошлому проходу");
        assert!(!pass(&ctx, root, any_panel), "панели больше нет");
    }

    /// Второе окно не стирает панели первого и не видит их.
    #[test]
    fn viewports_keep_separate_lists() {
        let ctx = Context::default();
        let other = ViewportId::from_hash_of("other");
        for _ in 0..3 {
            pass(&ctx, ViewportId::ROOT, |c| {
                register_panel(c, layer("a"), true);
            });
            assert!(!pass(&ctx, other, any_panel));
        }
        assert!(pass(&ctx, ViewportId::ROOT, any_panel));
    }
}
