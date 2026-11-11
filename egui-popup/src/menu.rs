//! Меню в скине: расширение `egui::Popup` и меню у точки и под кнопкой.

use egui::{
    Align, Id, InnerResponse, Layout, PopupAnchor, PopupCloseBehavior, PopupKind, Pos2, Response,
    SetOpenCommand, Ui,
};
use egui_mods_core::overlay::OverlaySkin;

/// Скин на штатном `egui::Popup` — когда нужен его конструктор
/// (`Popup::menu`, `Popup::context_menu`, `open_memory`, своя
/// `close_behavior`), а не [`crate::Popup`].
///
/// ```
/// use egui_mods_core::overlay::OverlaySkin;
/// use egui_popup::SkinPopupExt as _;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let r = ui.button("Sort ▾");
/// egui::Popup::menu(&r)
///     .skin_menu(&skin)
///     .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
///     .show(|ui| ui.label("by name"));
/// # });
/// ```
pub trait SkinPopupExt<'a>: Sized {
    /// Рамка и стиль панели скина ([`OverlaySkin::frame`],
    /// [`OverlaySkin::apply`]).
    fn skin(self, skin: &OverlaySkin) -> Self;

    /// Меню в скине: рамка скина, стиль [`OverlaySkin::apply_menu`] (пункты
    /// без рамок), `PopupKind::Menu` (клавиатурная навигация стрелками) и
    /// раскладка `top_down_justified` — как у `egui::Popup::menu`.
    /// Вложенные подменю наследуют тот же стиль.
    fn skin_menu(self, skin: &OverlaySkin) -> Self;
}

impl<'a> SkinPopupExt<'a> for egui::Popup<'a> {
    fn skin(self, skin: &OverlaySkin) -> Self {
        let owned = *skin;
        self.frame(skin.frame())
            .style(move |s: &mut egui::Style| owned.apply(s))
    }

    fn skin_menu(self, skin: &OverlaySkin) -> Self {
        let owned = *skin;
        self.kind(PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .frame(skin.frame())
            .style(move |s: &mut egui::Style| owned.apply_menu(s))
    }
}

/// Меню у точки `pos` (в координатах слоя `ui`) в скине: для меню, которые
/// открывает событие виджета с позицией (ячейка hex, узел графа, строка
/// таблицы), а не правый клик по `Response` ([`crate::context_menu`]).
///
/// Состояние «открыто» — в памяти попапов egui (одно меню на окно):
/// `open = Some(SetOpenCommand::Bool(true))` в кадре события, иначе `None`.
/// `close` — когда закрывать: `CloseOnClick` — выбор пункта;
/// `CloseOnClickOutside` — в меню есть поля или подменю. Esc закрывает
/// всегда. `id` — роль меню, не содержимое. `None` — меню закрыто.
///
/// ```
/// use egui::{Id, SetOpenCommand, PopupCloseBehavior, pos2};
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let clicked_at = Some(pos2(40.0, 60.0)); // событие виджета
/// let open = clicked_at.map(|_| SetOpenCommand::Bool(true));
/// let pos = clicked_at.unwrap_or_default();
/// egui_popup::menu_at(ui, Id::unique("cell-menu"), pos, open, PopupCloseBehavior::CloseOnClick, &skin, |ui| {
///     let _ = ui.button("Copy");
/// });
/// # });
/// ```
pub fn menu_at<R>(
    ui: &Ui,
    id: Id,
    pos: Pos2,
    open: Option<SetOpenCommand>,
    close: PopupCloseBehavior,
    skin: &OverlaySkin,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    let ctx = ui.ctx();
    let pos = ctx
        .layer_transform_to_global(ui.layer_id())
        .map_or(pos, |t| t * pos);
    // Точка — из последней команды открытия: потом событие (и `pos`) уже
    // не приходит, а меню должно стоять, где открылось.
    let key = id.with("egui-popup.menu-at");
    if matches!(
        open,
        Some(SetOpenCommand::Bool(true) | SetOpenCommand::Toggle)
    ) && pos.is_finite()
    {
        ctx.data_mut(|d| d.insert_temp(key, pos));
    }
    let at = ctx.data(|d| d.get_temp::<Pos2>(key)).unwrap_or(pos);
    if !at.is_finite() {
        return None;
    }
    // Подменю наследуют `close` и стиль меню скина: egui кладёт их в
    // `UiStackInfo` меню из `close_behavior`/`style`.
    let shown = egui::Popup::new(id, ctx.clone(), PopupAnchor::Position(at), ui.layer_id())
        .skin_menu(skin)
        .open_memory(open)
        .close_behavior(close)
        .show(content);
    if shown.is_none() {
        ctx.data_mut(|d| d.remove::<Pos2>(key));
    }
    shown
}

/// Выпадающее меню под кнопкой `response` в скине (клик по кнопке
/// открывает и закрывает, как `egui::Popup::menu`); `close` — когда ещё
/// закрывать (см. [`menu_at`]). `None` — меню закрыто.
///
/// ```
/// use egui::PopupCloseBehavior;
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let chip = ui.button("Windows ▾");
/// egui_popup::menu_below(&chip, PopupCloseBehavior::CloseOnClick, &skin, |ui| {
///     let _ = ui.button("Strings");
/// });
/// # });
/// ```
pub fn menu_below<R>(
    response: &Response,
    close: PopupCloseBehavior,
    skin: &OverlaySkin,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    egui::Popup::menu(response)
        .skin_menu(skin)
        .close_behavior(close)
        .show(content)
}
