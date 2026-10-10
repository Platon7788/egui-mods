//! Ошибки программных операций дока: [`DockError`] и [`Rejected`].

use crate::types::{DockPanel, GroupId, PanelId};

/// Причина отказа программной операции [`crate::DockState`].
///
/// Каждый путь отказа имеет свой вариант. Перечисление `#[non_exhaustive]`:
/// в `match` нужна ветка `_` (новые причины добавляются без слома API).
/// Операции, принимающие владельцев `T`, возвращают их вместе с ошибкой в
/// [`Rejected`]; остальные — только [`DockError`]. При отказе состояние
/// дока не меняется.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DockError {
    /// Панели с таким id в доке нет.
    UnknownPanel(PanelId),
    /// Группы с таким id в доке нет (удалена или никогда не существовала).
    UnknownGroup(GroupId),
    /// Операция требует группу дерева, а это — плавающее окно (сплит
    /// плавающей группы, разворот окна).
    NotDocked(GroupId),
    /// Операция требует плавающее окно, а группа лежит в дереве
    /// ([`crate::DockState::dock_floating`], [`crate::DockState::dock_panel_back`]).
    NotFloating(GroupId),
    /// Цель бессмысленна для этой операции: `Center` при сплите, перенос в
    /// свою же группу (центром, в окно, сплитом группы из одной панели),
    /// окно само в себя, `Float` как цель возврата в док.
    InvalidTarget,
    /// Передан пустой набор панелей там, где нужна хотя бы одна.
    EmptyPanels,
    /// Структурный предел дерева ([`crate::LayoutLimits::default`]): сплит
    /// сделал бы дерево глубже или больше допустимого.
    SplitBudget,
}

impl std::fmt::Display for DockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownPanel(p) => write!(f, "dock operation rejected: unknown panel {}", p.0),
            Self::UnknownGroup(g) => {
                write!(f, "dock operation rejected: unknown group {}", g.get())
            }
            Self::NotDocked(g) => write!(
                f,
                "dock operation rejected: group {} is a floating window",
                g.get()
            ),
            Self::NotFloating(g) => write!(
                f,
                "dock operation rejected: group {} is not a floating window",
                g.get()
            ),
            Self::InvalidTarget => f.write_str("dock operation rejected: invalid target"),
            Self::EmptyPanels => f.write_str("dock operation rejected: no panels given"),
            Self::SplitBudget => {
                f.write_str("dock operation rejected: split would exceed the tree budget")
            }
        }
    }
}

impl std::error::Error for DockError {}

/// Отказ операции, принимавшей владельцев: причина и **все переданные
/// панели**, ни одна не уничтожена. Забрать их — [`Self::into_panels`]
/// (иначе они уничтожатся вместе с ошибкой).
pub struct Rejected<T> {
    pub(crate) error: DockError,
    pub(crate) panels: Vec<DockPanel<T>>,
}

impl<T> Rejected<T> {
    pub(crate) fn new(error: DockError, panels: Vec<DockPanel<T>>) -> Self {
        Self { error, panels }
    }

    /// Причина отказа.
    #[must_use]
    pub fn error(&self) -> DockError {
        self.error
    }

    /// Возвращённые панели в исходном порядке.
    #[must_use]
    pub fn panels(&self) -> &[DockPanel<T>] {
        &self.panels
    }

    /// Забрать панели.
    #[must_use]
    pub fn into_panels(self) -> Vec<DockPanel<T>> {
        self.panels
    }

    /// Разобрать на причину и панели.
    #[must_use]
    pub fn into_parts(self) -> (DockError, Vec<DockPanel<T>>) {
        (self.error, self.panels)
    }
}

impl<T> std::fmt::Debug for Rejected<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rejected")
            .field("error", &self.error)
            .field("panels", &self.panels.len())
            .finish()
    }
}

impl<T> std::fmt::Display for Rejected<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl<T> std::error::Error for Rejected<T> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}
