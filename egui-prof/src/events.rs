//! События кадра панели.

use std::borrow::Cow;

use prof_core::{CallsiteState, LocationId, TimeRange};

/// Вид панели (вкладка переключателя).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProfView {
    /// Таймлайн на всю высоту.
    #[default]
    Timeline,
    /// Таймлайн + флейм-граф окна.
    Flame,
    /// Таймлайн + таблица статистики.
    Stats,
    /// Таймлайн + дерево вызовов.
    CallTree,
    /// Таймлайн + журнал сообщений.
    Messages,
    /// Таймлайн + выводы правил (insights).
    Insights,
    /// Таймлайн + «найти зону»: экземпляры колсайта, гистограмма.
    FindZone,
    /// Таймлайн + сравнение с базой.
    Compare,
    /// Таймлайн + блокировки (`prof_core::sync`).
    Locks,
    /// Таймлайн + память (`prof_core::mem`, `prof-alloc`): сводка, зоны,
    /// утечки, churn по кадрам, размеры, пулы.
    Memory,
}

impl ProfView {
    /// Все виды в порядке вкладок.
    pub const ALL: [Self; 10] = [
        Self::Timeline,
        Self::Flame,
        Self::Stats,
        Self::CallTree,
        Self::Messages,
        Self::Insights,
        Self::FindZone,
        Self::Compare,
        Self::Locks,
        Self::Memory,
    ];
}

/// Ссылка на исходник колсайта (`go_to_source`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceLink {
    /// Колсайт.
    pub location: LocationId,
    /// `file!()` колсайта.
    pub file: Cow<'static, str>,
    /// `line!()` колсайта.
    pub line: u32,
    /// Путь функции.
    pub function: Cow<'static, str>,
}

/// Что произошло за кадр [`crate::prof_view`]. Всё, что меняет данные
/// приложения (пауза коллектора, очистка, сохранение), — запросы: панель
/// сама ничего не делает с [`prof_core::Collector`]; это делает
/// приложение (или [`crate::ProfPanel`]).
#[must_use]
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ProfEvents {
    /// Сменилась выделенная зона ([`crate::ProfState::selected_zone`]).
    pub zone_selection_changed: bool,
    /// Сменился выделенный колсайт
    /// ([`crate::ProfState::selected_location`]).
    pub location_selection_changed: bool,
    /// Пользователь попросил открыть исходник (двойной клик в
    /// статистике/дереве, пункт контекстного меню).
    pub go_to_source: Option<SourceLink>,
    /// Пользователь сдвинул или масштабировал окно (не следование за
    /// хвостом). Новое окно — [`crate::ProfState::window`].
    pub window_changed: Option<TimeRange>,
    /// Запрошена пауза (`Some(true)`) или продолжение записи
    /// (`Some(false)`): вызовите `Collector::set_paused`.
    pub pause_requested: Option<bool>,
    /// Запрошена очистка истории (`Collector::clear`).
    pub clear_requested: bool,
    /// Запрошено сохранение `.prof` (`prof_core::export::save_capture`).
    pub save_requested: bool,
    /// Запрошен экспорт Chrome Trace
    /// (`prof_core::export::write_chrome_trace`).
    pub export_requested: bool,
    /// Сменился вид.
    pub view_changed: Option<ProfView>,
    /// Выбран кадр в полосе кадров: номер кадра с начала записи
    /// (`FrameSet::frame_number`).
    pub frame_selected: Option<u64>,
    /// Запрошена загрузка базы для сравнения (вид «Сравнение»): откройте
    /// файл и передайте его в [`crate::ProfState::set_baseline`].
    pub baseline_requested: bool,
    /// Запрошено управление записью колсайта (контекстное меню, только
    /// при [`crate::ProfConfig::live`]): примените
    /// `prof_core::set_callsite_state` (это делает [`crate::ProfPanel`]).
    pub callsite_state: Option<(LocationId, CallsiteState)>,
}
