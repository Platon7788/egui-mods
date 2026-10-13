//! # egui-prof
//!
//! Панель профайлера для egui поверх [`prof_core`]: таймлайн потоков с
//! LOD, полоса кадров, миникарта истории, таблица статистики
//! (`egui-vtable`), дерево вызовов (`egui-vtree`), флейм-граф, журнал
//! сообщений, переключатель видов (`egui-tabs`), виды анализа (выводы,
//! «найти зону», сравнение, блокировки, память) с расчётом в фоне и вид
//! «Стек / Исходник» (стек выбранного объекта, горячие стеки, файл
//! исходника с подсветкой строки).
//!
//! Символизация стеков — по желанию: общий [`ProfSymbols`]
//! (`ProfState::set_symbols`, `ProfPanel::with_symbols`) разрешает адреса
//! в фоновом потоке и будит кадр событием; без него кадры — `модуль+смещение`.
//! «Открыть в IDE» — событие [`SourceJump`] или встроенная команда
//! (`ProfPanel::with_ide_command`, запуск в фоне через [`IdeLauncher`]).
//!
//! Организация C (по желанию) — вопрос → область → факты → объект →
//! проверка поверх того же [`ProfState`]: `ProfPanel::show_guided*` или
//! [`prof_workspace`] со своим [`ProfWorkspace`]; источник и его
//! полномочия задаёт [`SourceInfo`] (`SourceInfo::new`). Прежние
//! [`prof_view`], `ProfPanel::show` / `show_capture` сохраняют классическую
//! организацию.
//!
//! Собственные выделения панели в учёт памяти программы не попадают:
//! кадр [`prof_view`] идёт под `prof_core::mem::quiet()`, поток фоновых
//! расчётов «тихий». Хвост кадра egui после прохода (тесселяция,
//! отрисовка) — плагин [`FrameTailPlugin`]: панель в своём вьюпорте
//! ([`ProfConfig::own_viewport`]) — не пишется, встроенная — пул
//! `egui-frame` ([`EGUI_FRAME_POOL`]).
//!
//! Запись и анализ живут в `prof-core`; этот крейт только показывает
//! [`prof_core::Capture`]. Живым захватом владеет приложение через
//! [`prof_core::Collector`] — один слив профайлера на кадр, сколько
//! угодно панелей читают один `&Capture`.
//!
//! ```no_run
//! # fn demo(ui: &mut egui::Ui, collector: &mut prof_core::Collector,
//! #         state: &mut egui_prof::ProfState) {
//! use egui_prof::{ProfConfig, ProfTheme, prof_view};
//!
//! collector.update(); // раз в кадр
//! let ev = prof_view(
//!     ui,
//!     egui::Id::new("profiler"),
//!     collector.capture(),
//!     &ProfConfig::default(),
//!     &ProfTheme::dark(),
//!     state,
//! );
//! if let Some(paused) = ev.pause_requested {
//!     collector.set_paused(paused); // память не растёт, история замирает
//! }
//! if ev.clear_requested {
//!     collector.clear();
//! }
//! # }
//! ```
//!
//! Для одной панели «под ключ» — [`ProfPanel`] (скрытие без потери
//! истории, фоновые сохранение, экспорт и база сравнения). Подписи —
//! [`ProfStrings`] (русский и английский наборы, `ProfTheme::strings`);
//! фоновые файловые операции без панели — [`ProfIo`].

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

pub use config::{
    Density, FrameBarDrag, FrameBarScale, PlotScale, ProfConfig, RulerMode, WheelMode,
};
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
pub use widget::prof_view;
pub use workspace::{
    AnalysisContext, InvestigationQuestion, InvestigationStep, ProfWorkspace, SourceCapabilities,
    SourceInfo, SourceKind, SourceNotice, prof_workspace, prof_workspace_with,
};
