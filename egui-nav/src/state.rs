//! Сохраняемое состояние панели: выбор, раскрытие, режим и ширина по видам.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::NavId;

/// Режим показа панели.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NavMode {
    /// Полная панель с подписями.
    #[default]
    Expanded,
    /// Узкая рейка только со значками.
    Mini,
    /// Не рисуется (ширина 0).
    Hidden,
}

/// Состояние одного вида (по ключу вида): режим, ширина и активный раздел
/// (`Rail`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
struct ViewState {
    mode: NavMode,
    width: Option<f32>,
    /// Активный раздел рейки; поле добавлено позже — старые сохранённые
    /// состояния без него читаются с `None`.
    #[cfg_attr(feature = "serde", serde(default))]
    section: Option<NavId>,
}

/// Состояние панели, которое приложение хранит и может сериализовать
/// (фича `serde`). Выбор и раскрытие общие для всех видов одного `Nav`;
/// режим и ширина хранятся по ключу вида.
///
/// Идентификаторы хранятся строками. Устаревший `selected` (удалённый,
/// скрытый или выключенный пункт) остаётся как есть до явного сброса.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct NavState {
    selected: Option<NavId>,
    open: BTreeSet<NavId>,
    closed_groups: BTreeSet<NavId>,
    views: BTreeMap<String, ViewState>,
}

impl NavState {
    /// Выбранный пункт.
    #[must_use]
    pub fn selected(&self) -> Option<&NavId> {
        self.selected.as_ref()
    }

    /// Выбирает пункт.
    pub fn select(&mut self, id: &NavId) {
        self.selected = Some(id.clone());
    }

    /// Снимает выбор.
    pub fn select_none(&mut self) {
        self.selected = None;
    }

    /// Раскрыт ли пункт с детьми (по умолчанию закрыт).
    #[must_use]
    pub fn is_open(&self, id: &NavId) -> bool {
        self.open.contains(id)
    }

    /// Раскрывает или сворачивает пункт.
    pub fn set_open(&mut self, id: &NavId, open: bool) {
        if open {
            self.open.insert(id.clone());
        } else {
            self.open.remove(id);
        }
    }

    /// Раскрыта ли группа (по умолчанию да).
    #[must_use]
    pub fn is_group_open(&self, id: &NavId) -> bool {
        !self.closed_groups.contains(id)
    }

    /// Раскрывает или сворачивает группу.
    pub fn set_group_open(&mut self, id: &NavId, open: bool) {
        if open {
            self.closed_groups.remove(id);
        } else {
            self.closed_groups.insert(id.clone());
        }
    }

    /// Режим вида (по умолчанию `Expanded`).
    #[must_use]
    pub fn mode(&self, view: &str) -> NavMode {
        self.views
            .get(view)
            .map_or_else(NavMode::default, |v| v.mode)
    }

    /// Задаёт режим вида.
    pub fn set_mode(&mut self, view: &str, mode: NavMode) {
        self.views.entry(view.to_owned()).or_default().mode = mode;
    }

    /// Сохранённая ширина вида.
    #[must_use]
    pub fn width(&self, view: &str) -> Option<f32> {
        self.views.get(view).and_then(|v| v.width)
    }

    /// Запоминает ширину вида.
    pub fn set_width(&mut self, view: &str, width: f32) {
        self.views.entry(view.to_owned()).or_default().width = Some(width);
    }

    /// Активный раздел вида `Rail`, заданный кликом или приложением. `None` —
    /// не задан: тогда `Rail` показывает раздел выбранного пункта, иначе
    /// первый доступный. Хранится по ключу вида: две рейки на одном
    /// `NavState` не мешают друг другу.
    #[must_use]
    pub fn section(&self, view: &str) -> Option<&NavId> {
        self.views.get(view).and_then(|v| v.section.as_ref())
    }

    /// Делает раздел (`Group`) активным в виде `view`. Id, который не
    /// является доступным разделом (удалённая группа, пункт, раздел без
    /// пунктов и действия), `Rail` пропускает и берёт правило по умолчанию.
    pub fn set_section(&mut self, view: &str, id: &NavId) {
        self.views.entry(view.to_owned()).or_default().section = Some(id.clone());
    }

    /// Сбрасывает активный раздел вида `view` (дальше — правило по
    /// умолчанию, см. [`NavState::section`]).
    pub fn clear_section(&mut self, view: &str) {
        if let Some(v) = self.views.get_mut(view) {
            v.section = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_defaults() {
        let s = NavState::default();
        let id = NavId::new("a");
        assert_eq!(s.selected(), None);
        assert!(!s.is_open(&id));
        assert!(s.is_group_open(&id));
        assert_eq!(s.mode("sidebar"), NavMode::Expanded);
        assert_eq!(s.width("sidebar"), None);
    }

    #[test]
    fn selection_and_open_flags() {
        let mut s = NavState::default();
        let id = NavId::new("a");
        s.select(&id);
        assert_eq!(s.selected(), Some(&id));
        s.set_open(&id, true);
        s.set_group_open(&id, false);
        assert!(s.is_open(&id));
        assert!(!s.is_group_open(&id));
        s.set_open(&id, false);
        s.set_group_open(&id, true);
        assert!(!s.is_open(&id));
        assert!(s.is_group_open(&id));
        s.select_none();
        assert_eq!(s.selected(), None);
    }

    #[test]
    fn stale_selected_is_kept_until_reset() {
        let mut s = NavState::default();
        s.select(&NavId::new("удалённый"));
        assert_eq!(s.selected().map(NavId::as_str), Some("удалённый"));
    }

    #[test]
    fn state_modes_and_widths_are_per_view() {
        let mut s = NavState::default();
        s.set_mode("rail", NavMode::Mini);
        s.set_width("sidebar", 240.0);
        assert_eq!(s.mode("rail"), NavMode::Mini);
        assert_eq!(s.mode("sidebar"), NavMode::Expanded);
        assert_eq!(s.width("sidebar"), Some(240.0));
        assert_eq!(s.width("rail"), None);
        s.set_mode("sidebar", NavMode::Hidden);
        assert_eq!(s.width("sidebar"), Some(240.0));
    }

    #[test]
    fn section_is_per_view_and_independent_of_mode_and_width() {
        let mut s = NavState::default();
        let g = NavId::new("g");
        assert_eq!(s.section("a"), None);
        s.set_width("a", 200.0);
        s.set_section("a", &g);
        s.set_mode("a", NavMode::Mini);
        assert_eq!(s.section("a"), Some(&g));
        assert_eq!(s.section("b"), None);
        assert_eq!(s.width("a"), Some(200.0));
        s.clear_section("a");
        assert_eq!(s.section("a"), None);
        assert_eq!(s.mode("a"), NavMode::Mini);
        // Сброс у вида без записи ничего не создаёт.
        s.clear_section("нет");
        assert_eq!(s, {
            let mut t = NavState::default();
            t.set_width("a", 200.0);
            t.set_mode("a", NavMode::Mini);
            t
        });
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_roundtrip() {
        let mut s = NavState::default();
        s.select(&NavId::new("a/b"));
        s.set_open(&NavId::new("a"), true);
        s.set_group_open(&NavId::new("g"), false);
        s.set_mode("rail", NavMode::Mini);
        s.set_width("sidebar", 250.0);
        s.set_section("rail", &NavId::new("g"));
        let text = serde_json::to_string(&s).unwrap();
        let back: NavState = serde_json::from_str(&text).unwrap();
        assert_eq!(s, back);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_reads_view_state_saved_before_section_existed() {
        let old = r#"{"selected":null,"open":[],"closed_groups":[],
            "views":{"rail":{"mode":"Mini","width":120.0}}}"#;
        let back: NavState = serde_json::from_str(old).unwrap();
        assert_eq!(back.mode("rail"), NavMode::Mini);
        assert_eq!(back.width("rail"), Some(120.0));
        assert_eq!(back.section("rail"), None);
    }
}
