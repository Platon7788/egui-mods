//! Вьюер панелей: тело панели и свои пункты контекстного меню вкладки.

use egui::Ui;
use egui_tabs::TabItem;

use crate::types::PanelCtx;

/// Встроенное действие контекстного меню вкладки, которое может запросить
/// [`DockViewer::context_menu`] своим пунктом.
///
/// Запрос подчиняется тем же правилам, что и встроенные пункты: «в окно» и
/// «в док» требуют [`crate::DockConfig::docking_enabled`] и разрешения
/// панели, «развернуть» недоступно плавающей группе, «закрыть» — панели с
/// `allow_close(false)`. Недоступное действие молча игнорируется.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TabMenuAction {
    /// Открепить вкладку в плавающее окно.
    Float,
    /// Вернуть вкладку из окна в док.
    DockBack,
    /// Развернуть группу на всю область или восстановить.
    ToggleMaximize,
    /// Закрыть вкладку (учитывает [`crate::DockConfig::defer_close`]).
    Close,
}

/// Отрисовка панелей дока ([`crate::dock_area_with`]).
///
/// Замена замыканию [`crate::dock_area`], когда нужны ещё и свои пункты
/// контекстного меню вкладки. Состояние приложения естественно живёт в
/// самом вьюере.
pub trait DockViewer<T: TabItem> {
    /// Тело **активной** панели каждой видимой группы; `ui` обрезан по телу
    /// панели.
    fn ui(&mut self, ui: &mut Ui, panel: &mut T, ctx: &PanelCtx);

    /// Свои пункты контекстного меню вкладки `panel` (по умолчанию — нет).
    ///
    /// Вызывается внутри открытого меню только пока оно показано; пункты
    /// встают **перед** встроенными, разделитель добавляется, лишь если
    /// что-то было добавлено. `panel` доступна мутабельно.
    ///
    /// Закрыть меню после своего пункта — `ui.close()`. Вернув
    /// `Some(action)`, можно попросить встроенное действие вместо
    /// собственного обработчика; меню при этом закроется само **всегда**,
    /// даже если действие недоступно (тогда оно просто игнорируется).
    /// Возвращайте `Some` только в кадре клика по своему пункту.
    fn context_menu(
        &mut self,
        ui: &mut Ui,
        panel: &mut T,
        ctx: &PanelCtx,
    ) -> Option<TabMenuAction> {
        let _ = (ui, panel, ctx);
        None
    }
}

/// Замыкание тела панели как вьюер без своих пунктов меню.
pub(crate) struct FnViewer<F>(pub F);

impl<T: TabItem, F: FnMut(&mut Ui, &mut T, &PanelCtx)> DockViewer<T> for FnViewer<F> {
    fn ui(&mut self, ui: &mut Ui, panel: &mut T, ctx: &PanelCtx) {
        (self.0)(ui, panel, ctx);
    }
}

/// Вьюер по ссылке: можно передать `&mut viewer` или `&mut dyn DockViewer<T>`.
impl<T: TabItem, V: DockViewer<T> + ?Sized> DockViewer<T> for &mut V {
    fn ui(&mut self, ui: &mut Ui, panel: &mut T, ctx: &PanelCtx) {
        (**self).ui(ui, panel, ctx);
    }

    fn context_menu(
        &mut self,
        ui: &mut Ui,
        panel: &mut T,
        ctx: &PanelCtx,
    ) -> Option<TabMenuAction> {
        (**self).context_menu(ui, panel, ctx)
    }
}
