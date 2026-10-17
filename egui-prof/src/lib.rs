//! # egui-prof
//!
//! Панель профайлера для egui поверх [`prof_core`]: таймлайн потоков с
//! LOD, полоса кадров, миникарта истории, таблица статистики
//! (`egui-vtable`), дерево вызовов (`egui-vtree`), флейм-граф, журнал
//! сообщений, виды анализа (выводы, «найти зону», сравнение, блокировки,
//! память) с расчётом в фоне и вид «Стек / Исходник» (стек выбранного
//! объекта, горячие стеки, файл исходника с подсветкой строки).
//!
//! Раскладка одна: исследование — вопрос → область → факты → объект →
//! проверка поверх [`ProfState`]. Карточка источника (пауза, очистка,
//! сохранение, экспорт, сводка потерь), один инструмент на всю рабочую
//! область. Источник и его полномочия задаёт [`SourceInfo`]
//! (`SourceInfo::new`); готовая панель — [`ProfPanel`], приложение со своим
//! [`ProfState`] зовёт [`prof_workspace`] со своим [`ProfWorkspace`].
//!
//! Символизация стеков — по желанию: общий [`ProfSymbols`]
//! (`ProfState::set_symbols`, `ProfPanel::with_symbols`) разрешает адреса
//! в фоновом потоке и будит кадр событием; без него кадры — `модуль+смещение`.
//! «Открыть в IDE» — событие [`SourceJump`] или встроенная команда
//! (`ProfPanel::with_ide_command`, запуск в фоне через [`IdeLauncher`]).
//!
//! Собственные выделения панели в учёт памяти программы не попадают:
//! кадр панели идёт под `prof_core::mem::quiet()`, поток фоновых
//! расчётов «тихий». Хвост кадра egui после прохода (тесселяция,
//! отрисовка) — плагин [`FrameTailPlugin`]: панель в своём вьюпорте
//! ([`ProfConfig::own_viewport`]) — не пишется, встроенная — пул
//! `egui-frame` ([`EGUI_FRAME_POOL`]).
//!
//! Запись и анализ живут в `prof-core`; этот крейт только показывает
//! [`prof_core::Capture`]. Перерисовка — по событиям, без опроса: живой
//! захват будит UI сам ([`prof_core::LiveCollector::set_on_change`]).
//!
//! ```no_run
//! # fn demo(ui: &mut egui::Ui, live: prof_core::LiveCollector) {
//! use egui_prof::ProfPanel;
//!
//! // Раз при создании; дальше — `panel.show(ui)` каждый кадр.
//! let mut panel = ProfPanel::new(egui::Id::unique("profiler")).with_live(live);
//! let ev = panel.show(ui); // пауза и очистка выполняются сами
//! # let _ = ev;
//! # }
//! ```
//!
//! Подписи — [`ProfStrings`] (русский и английский наборы,
//! `ProfTheme::strings`); фоновые файловые операции без панели — [`ProfIo`].

#![deny(unsafe_code)]

mod calltree;
mod camera;
mod compare_view;
mod config;
mod events;
mod find_view;
mod flame;
pub mod fmt;
mod frame_tail;
mod framebar;
mod help;
mod ide;
mod insights_view;
mod io;
mod jobs;
mod location_colors;
mod locks_view;
mod memory_view;
mod messages;
mod minimap;
mod nav;
mod panel;
mod range_jobs;
mod recording;
mod search_nav;
mod source_view;
mod state;
mod stats;
mod strings;
mod symbols;
mod theme;
mod timeline;
mod toolbar;
mod widget;
mod workspace;
mod yscale;

pub use config::{Density, FrameBarScale, PlotScale, ProfConfig, RulerMode, WheelMode};
pub use events::{LiveView, ProfEvents, ProfView, SourceJump, SourceLink, TimeFlag, ViewScope};
pub use frame_tail::{
    EGUI_FRAME_POOL, FrameTailPlugin, close_frame_tail, open_frame_tail_guards,
    show_viewport_immediate,
};
pub use ide::{IdeError, IdeLauncher, check_jump_target, ide_args, open_in_ide, spawn_detached};
pub use io::{
    IoDone, IoOp, IoOutput, IoTicket, ProfIo, ProfIoConfig, ProfIoShutdown, write_atomically,
};
pub use memory_view::MemoryTab;
pub use panel::ProfPanel;
/// Символизация стеков (`SymbolConfig`, `Symbolizer`, `ModuleStatus`…) —
/// тот же крейт, что использует панель.
pub use prof_symbols;
pub use source_view::{HotStacksQuery, StackSubject};
pub use state::{DebugStats, LanePrefs, ProfState};
pub use strings::ProfStrings;
pub use symbols::ProfSymbols;
pub use theme::ProfTheme;
pub use workspace::{
    AnalysisContext, InvestigationQuestion, InvestigationStep, ProfWorkspace, SourceCapabilities,
    SourceInfo, SourceKind, SourceNotice, prof_workspace,
};
