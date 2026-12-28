//! Фокус в меню, открытом с клавиатуры: вход на первый пункт и возврат по
//! Esc. Для меню на `egui::Popup` с `PopupKind::Menu`, которое открывает
//! виджет в фокусе (лента вкладок, док). Меню, открытым мышью, не нужно.
//!
//! Ids пунктов не угадываются: первый включённый пункт выбирает сам egui —
//! тот же код, что ведёт фокус стрелками внутри меню (`MenuState`). От него
//! нужны лишь виджет-владелец (`Popup::anchor_widget`) и направление «вниз».

use egui::{Context, FocusDirection, Id, Key, Popup};

fn pending_key(popup: Id) -> Id {
    popup.with("menu_focus_pending")
}

/// Перевести фокус с `owner` на первый включённый пункт меню. Звать перед
/// `Popup::show` каждый кадр, пока открыто меню, вызванное с клавиатуры;
/// `opened` — меню открывают в этом кадре.
pub fn enter<'a>(popup: Popup<'a>, owner: Id, opened: bool) -> Popup<'a> {
    let ctx = popup.ctx().clone();
    let key = pending_key(popup.get_id());
    if !opened && !ctx.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
        return popup;
    }
    // Первый проход попапа — только измерение, пункты фокус ещё не берут:
    // ждём следующего. Направление без попапа увело бы фокус к соседу.
    if ctx.read_response(popup.get_id()).is_some() {
        ctx.data_mut(|d| d.remove_temp::<bool>(key));
        if ctx.memory(|m| m.has_focus(owner)) {
            ctx.memory_mut(|m| m.move_focus(FocusDirection::Down));
        }
    } else {
        ctx.data_mut(|d| d.insert_temp(key, true));
        ctx.request_repaint();
    }
    popup.anchor_widget(owner)
}

/// Вернуть фокус `owner`, если меню `popup` закрыли по Esc. Звать после
/// `Popup::show` того же меню, что и [`enter`].
pub fn leave(ctx: &Context, popup: Id, owner: Id) {
    if Popup::is_id_open(ctx, popup) {
        return;
    }
    ctx.data_mut(|d| d.remove_temp::<bool>(pending_key(popup)));
    // Esc снимает фокус ещё в начале прохода; занятый кем-то не трогаем.
    if ctx.input(|i| i.key_pressed(Key::Escape)) && ctx.memory(|m| m.focused()).is_none() {
        ctx.memory_mut(|m| m.request_focus(owner));
    }
}
