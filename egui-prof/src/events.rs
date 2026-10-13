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
    /// Таймлайн + «Стек / Исходник»: стек выбранного объекта (зона,
    /// сообщение, ожидание блокировки, выделение, утечка) с именами
    /// функций, горячие стеки колсайта и исходник с подсветкой строки.
    Source,
}

impl ProfView {
    /// Все виды в порядке вкладок.
    pub const ALL: [Self; 11] = [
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
        Self::Source,
    ];
}

/// Состояние живого вида (не записи: запись идёт во всех трёх).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LiveView {
    /// Окно едет за хвостом записи: правый край — последнее событие.
    #[default]
    Following,
    /// Удержано наведением ([`crate::ProfConfig::live_hold_on_hover`]):
    /// курсор над таймлайном или полосой кадров — окно стоит, под
    /// курсором те же зоны. Уход курсора — снова [`LiveView::Following`].
    Held,
    /// Отцеплено действием пользователя (масштаб, сдвиг, выбор зоны или
    /// кадра, переход из вида, «вся история», «заморозить вид»): окно
    /// стоит, пока не вернуть к живому ([`crate::ProfState::go_live`],
    /// кнопка «Живой», клавиша End, плашка «К живому»).
    Detached,
}

/// Область, по которой считают статистика, флейм-граф и дерево вызовов.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewScope {
    /// Видимое окно таймлайна (по умолчанию).
    #[default]
    Window,
    /// Выделенный диапазон времени ([`crate::ProfState::selection`]):
    /// считается в фоне, кадр UI не ждёт расчёта. Без выделения вид пуст
    /// и подсказывает, как выделить.
    Selection,
    /// Вся хранимая история. Поддерживается статистикой, флейм-графом,
    /// деревом и поиском; расчёт не блокирует кадр UI.
    History,
}

/// Флажок-закладка времени на линейке (клавиша M, меню «Флажки»).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TimeFlag {
    /// Момент, нс оси захвата.
    pub time_ns: u64,
    /// Подпись (по умолчанию — порядковый номер).
    pub label: String,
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

/// Открыть место в исходнике во внешнем редакторе (IDE): кадр стека или
/// строка вида «Стек / Исходник» ([`ProfEvents::source_jump`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceJump {
    /// Канонический путь обычного файла, найденного на диске (с
    /// переотображением путей `ProfState::set_source_path_map`); путь,
    /// как записан в символах, наружу не уходит — событие приходит только
    /// для найденного файла.
    pub file: String,
    /// Строка (с 1).
    pub line: u32,
    /// Столбец (DWARF; в PDB столбцов нет).
    pub column: Option<u32>,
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
    /// Пользователь попросил открыть место исходника в IDE (двойной клик
    /// по кадру или строке вида «Стек / Исходник», кнопка «Открыть в
    /// IDE»).
    pub source_jump: Option<SourceJump>,
    /// Пользователь сдвинул или масштабировал окно (не следование за
    /// хвостом): окно, к которому идёт камера
    /// ([`crate::ProfState::window_target`]; без анимации — оно же
    /// [`crate::ProfState::window`]).
    pub window_changed: Option<TimeRange>,
    /// Камера окна или полосы кадров ещё движется (анимация масштаба,
    /// перехода, бросок) — [`crate::ProfState::is_animating`]; панель
    /// сама заказывает кадры, пока это `true`.
    pub window_animating: bool,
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
    /// Пользователь нажал «Включить учёт памяти» (только при
    /// [`crate::SourceCapabilities::memory_accounting`], когда у записи
    /// нет событий памяти): включите учёт (`prof_alloc::set_enabled`);
    /// выполняет приложение. Выключения панель не просит.
    pub memory_accounting_requested: bool,
    /// Запрошено управление записью колсайта (контекстное меню, только
    /// при [`crate::ProfConfig::live`]): примените
    /// `prof_core::set_callsite_state` (это делает [`crate::ProfPanel`]).
    pub callsite_state: Option<(LocationId, CallsiteState)>,
    /// Завершились фоновые сохранение, экспорт или загрузка базы,
    /// запущенные [`crate::ProfPanel::save_to`] /
    /// [`crate::ProfPanel::export_chrome_trace`] /
    /// [`crate::ProfPanel::load_baseline`] (только у [`crate::ProfPanel`];
    /// загруженная база уже применена). Покажите итог или ошибку.
    pub io: Vec<crate::IoDone>,
    /// Сменилось состояние живого вида ([`crate::ProfState::live_view`]):
    /// новое состояние.
    pub live_view_changed: Option<LiveView>,
    /// Сменилось выделение диапазона времени
    /// ([`crate::ProfState::selection`]): новое (`None` — снято).
    pub selection_changed: Option<Option<TimeRange>>,
    /// Флажки времени поставлены, удалены или переименованы
    /// ([`crate::ProfState::flags`]) — сохраните их, если нужно.
    pub flags_changed: bool,
}
