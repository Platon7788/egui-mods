//! Пошаговое исследование поверх тех же инструментов и единственного состояния.
//! Навигация хранит только маршруты: ни история, ни источник не удерживают Capture.

use std::hash::Hash;

use egui::{Id, RichText, Ui};
use prof_core::Capture;

use crate::{ProfConfig, ProfEvents, ProfState, ProfTheme, ProfView, ViewScope};

/// Ограничение относится только к подготовке подписи, исходные строки сохранены.
/// Длинный путь сохраняет начало и конец, чтобы имя файла оставалось различимым.
fn label_preview(text: &str) -> std::borrow::Cow<'_, str> {
    let Some((head, _)) = text.char_indices().nth(256) else {
        return text.into();
    };
    if text.char_indices().nth(512).is_none() {
        return text.into();
    }
    let tail = text
        .char_indices()
        .rev()
        .nth(255)
        .map_or(text.len(), |(i, _)| i);
    format!("{}…{}", &text[..head], &text[tail..]).into()
}

/// Для экрана используем секунды относительно текущего удержанного начала;
/// точные абсолютные наносекунды остаются в модели и подсказке.
fn range_preview(range: prof_core::TimeRange, origin: u64) -> String {
    let mut out = String::new();
    for (index, timestamp) in [range.start_ns, range.end_ns].into_iter().enumerate() {
        if index != 0 {
            out.push_str(" – ");
        }
        if timestamp < origin {
            out.push('−');
        }
        crate::fmt::write_timestamp(&mut out, timestamp.abs_diff(origin));
    }
    out
}

/// Происхождение данных; не определяет глобальное состояние инструментирования.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceKind {
    /// Снимок, которым управляет интегратор; по умолчанию только чтение.
    #[default]
    External,
    /// Живой приём, которым управляет панель или интегратор.
    Live,
    /// Загруженный файл; команды приёма недоступны.
    File,
    /// Источник не подключён.
    Empty,
}

/// Устойчивая идентичность сессии. При смене файла/процесса нужен новый `id`,
/// даже если поколение снимка совпало. Номер поколения меняется внутри сессии.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    /// Идентификатор сессии, а не очередного снимка.
    pub id: Id,
    /// Подпись, заданная приложением.
    pub label: String,
    /// Происхождение данных.
    pub kind: SourceKind,
    /// Полномочия панели; интегратор может сузить их независимо от типа источника.
    pub capabilities: SourceCapabilities,
}

/// Разрешённые намерения UI. Фактическую операцию выполняет владелец источника.
///
/// `#[non_exhaustive]`: новые полномочия не ломают приложения. Снаружи
/// структуру не собирают литералом: возьмите [`SourceInfo::new`] (или
/// `SourceCapabilities::default()`) и присвойте нужные поля.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceCapabilities {
    /// Пауза/возобновление приёма; не глобальное включение инструментирования.
    pub receiving: bool,
    /// Очистка сохранённой истории после подтверждения.
    pub clear: bool,
    /// Сохранение и экспорт снимка.
    pub write: bool,
    /// Приложение умеет включать учёт памяти (`prof_alloc::set_enabled`):
    /// в «Фактах» вопроса «Память» без событий памяти появляется кнопка
    /// «Включить учёт памяти» ([`ProfEvents::memory_accounting_requested`]).
    /// По умолчанию выключено — кнопки нет.
    pub memory_accounting: bool,
    /// История — этого процесса (панель владеет `Collector` / `LiveCollector`
    /// или интегратор так заявил): счётчики процесса, например «таблица
    /// стеков полна», относятся к ней. Для файла, чужого процесса и
    /// внешнего снимка — `false` (по умолчанию).
    pub in_process: bool,
}

/// Итог последней фоновой операции (или запуска IDE) в карточке источника.
/// Живёт до следующей операции, смены сессии или нажатия «Скрыть» — без
/// таймеров.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceNotice {
    /// Готовый текст («Сохранено: путь», «Ошибка: путь: причина»).
    pub text: String,
    /// Ошибка: рисуется акцентом, иначе приглушённо.
    pub error: bool,
}

/// Контекст текущего запроса, не удостоверение свежести готового результата.
/// Фактическая версия результата доступна через [`ProfState::analysis_result_context`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnalysisContext {
    /// Идентичность сессии.
    pub source: Id,
    /// Версия текущего снимка.
    pub generation: u64,
    /// Выбранный инструмент.
    pub view: ProfView,
    /// Поддерживаемая CPU/Find область; `None` — собственные правила инструмента.
    pub scope: Option<ViewScope>,
    /// Запрошенный диапазон; `None` при отсутствии выделения/собственных правилах.
    pub range: Option<prof_core::TimeRange>,
    /// Ограничение одним потоком CPU/Find; `None` — все потоки инструмента.
    pub thread: Option<u32>,
    /// Один экземпляр зоны, отдельно от агрегированного колсайта.
    pub zone: Option<prof_core::ZoneRef>,
    /// Колсайт, выбранный в агрегатах.
    pub callsite: Option<prof_core::LocationId>,
}

impl SourceInfo {
    /// Создать описание без владения данными.
    pub fn new(
        id: impl Hash + std::fmt::Debug,
        label: impl Into<String>,
        kind: SourceKind,
    ) -> Self {
        Self {
            id: Id::unique(id),
            label: label.into(),
            kind,
            capabilities: SourceCapabilities {
                receiving: kind == SourceKind::Live,
                clear: kind == SourceKind::Live,
                write: kind != SourceKind::Empty,
                memory_accounting: false,
                in_process: false,
            },
        }
    }
}

/// Вопрос задаёт стартовый инструмент, но не ограничивает экспертные инструменты.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InvestigationQuestion {
    /// Время выполнения и вызовы.
    #[default]
    Execution,
    /// Учёт памяти аллокатора.
    Memory,
    /// Ожидания блокировок.
    Waits,
    /// Сравнение с явно загруженной базой.
    Changes,
}

/// Этап исследования; переход не меняет область данных неявно.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InvestigationStep {
    /// Выбор интервала на таймлайне.
    #[default]
    Scope,
    /// Агрегаты и наблюдения.
    Evidence,
    /// Детали выбранного объекта.
    Object,
    /// Проверка гипотезы.
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Route {
    question: InvestigationQuestion,
    step: InvestigationStep,
    view: ProfView,
}

/// Состояние организации C. Данные и результаты принадлежат [`ProfState`].
#[derive(Debug)]
pub struct ProfWorkspace {
    source: SourceInfo,
    applied_source: Option<Id>,
    route: Route,
    scope: ViewScope,
    routes: std::collections::VecDeque<Route>,
    clear_confirm: bool,
    notice: Option<SourceNotice>,
}

impl Default for ProfWorkspace {
    fn default() -> Self {
        Self {
            source: SourceInfo::new("external", "", SourceKind::External),
            applied_source: None,
            route: Route {
                question: InvestigationQuestion::Execution,
                step: InvestigationStep::Scope,
                view: ProfView::Timeline,
            },
            scope: ViewScope::Window,
            routes: std::collections::VecDeque::new(),
            clear_confirm: false,
            notice: None,
        }
    }
}

impl ProfWorkspace {
    /// Контекст без копирования снимка и без обхода событий.
    pub fn analysis_context(&self, capture: &Capture, state: &ProfState) -> AnalysisContext {
        let scope = match state.view() {
            ProfView::Timeline => Some(ViewScope::Window),
            ProfView::Stats => Some(state.stats_scope()),
            ProfView::Flame => Some(state.flame_scope()),
            ProfView::CallTree => Some(state.tree_scope()),
            ProfView::FindZone => Some(state.find_scope()),
            _ => None,
        };
        let range = match scope {
            Some(ViewScope::Window) => Some(state.window()),
            Some(ViewScope::Selection) => state.selection(),
            Some(ViewScope::History) => Some(capture.time_range()),
            None => None,
        };
        AnalysisContext {
            source: self.source.id,
            generation: capture.generation(),
            view: state.view(),
            scope,
            range,
            thread: state.analysis_thread(state.view()),
            zone: state.selected_zone(),
            callsite: state.selected_location(),
        }
    }
    /// Заменить описание. Новый идентификатор сбрасывает выбор при следующем показе.
    pub fn set_source(&mut self, source: SourceInfo) {
        self.source = source;
    }
    pub(crate) fn source_label_mut(&mut self, label: String) {
        self.source.label = label;
    }
    /// Итог последней операции в карточке источника.
    pub fn notice(&self) -> Option<&SourceNotice> {
        self.notice.as_ref()
    }
    /// Задать (`Some`) или скрыть (`None`) итог в карточке источника;
    /// [`crate::ProfPanel`] ставит его сам по итогам `save_to` /
    /// `export_chrome_trace` / `load_baseline`.
    pub fn set_notice(&mut self, notice: Option<SourceNotice>) {
        self.notice = notice;
    }
    /// Текущее описание источника.
    pub fn source(&self) -> &SourceInfo {
        &self.source
    }
    /// Текущий вопрос.
    pub fn question(&self) -> InvestigationQuestion {
        self.route.question
    }
    /// Текущий этап.
    pub fn step(&self) -> InvestigationStep {
        self.route.step
    }
    /// Открыть экспертный инструмент, в том числе из внешней навигации.
    pub fn open_view(&mut self, view: ProfView, state: &mut ProfState) {
        self.navigate(Route { view, ..self.route }, state);
    }
    /// Выбранная область CPU-агрегатов и поиска.
    pub fn scope(&self) -> ViewScope {
        self.scope
    }
    /// Явно выбрать общую область поддерживающих её инструментов.
    pub fn set_scope(&mut self, scope: ViewScope, state: &mut ProfState) {
        self.scope = scope;
        state.set_stats_scope(scope);
        state.set_flame_scope(scope);
        state.set_tree_scope(scope);
        state.set_find_scope(scope);
    }
    /// Выбрать вопрос и перейти к фактам, сохранив интервал и выбор.
    pub fn set_question(&mut self, question: InvestigationQuestion, state: &mut ProfState) {
        self.navigate(
            Route {
                question,
                step: InvestigationStep::Evidence,
                view: default_view(question),
            },
            state,
        );
    }
    /// Выбрать этап; область расчёта сохраняется.
    pub fn set_step(&mut self, step: InvestigationStep, state: &mut ProfState) {
        self.observe_view(state);
        let view = if step == InvestigationStep::Scope {
            ProfView::Timeline
        } else if self.route.view == ProfView::Timeline {
            default_view(self.route.question)
        } else {
            self.route.view
        };
        self.navigate(
            Route {
                step,
                view,
                ..self.route
            },
            state,
        );
    }
    fn navigate(&mut self, route: Route, state: &mut ProfState) {
        if self.route != route {
            if self.routes.len() == 32 {
                self.routes.pop_front();
            }
            self.routes.push_back(self.route);
            self.route = route;
        }
        state.set_view(route.view);
    }
    fn observe_view(&mut self, state: &mut ProfState) {
        if self.route.view != state.view() {
            self.navigate(
                Route {
                    view: state.view(),
                    step: if state.view() == ProfView::Source {
                        InvestigationStep::Object
                    } else {
                        self.route.step
                    },
                    ..self.route
                },
                state,
            );
        }
    }
    /// Вернуться к предыдущему маршруту без удержания старого снимка.
    pub fn back(&mut self, state: &mut ProfState) -> bool {
        let Some(route) = self.routes.pop_back() else {
            return false;
        };
        self.route = route;
        state.set_view(route.view);
        true
    }
    pub(crate) fn prepare(&mut self, state: &mut ProfState) {
        state.in_process = self.source.capabilities.in_process;
        if self.applied_source == Some(self.source.id) {
            return;
        }
        if self.applied_source.is_none() {
            self.route.view = state.view();
            // Вид, выбранный интегратором до первого показа, определяет стартовый
            // вопрос/этап. Явно настроенный маршрут пользователя не переопределяем.
            if self.routes.is_empty() && self.route.step == InvestigationStep::Scope {
                self.route.question = match state.view() {
                    ProfView::Memory => InvestigationQuestion::Memory,
                    ProfView::Locks => InvestigationQuestion::Waits,
                    ProfView::Compare => InvestigationQuestion::Changes,
                    _ => InvestigationQuestion::Execution,
                };
                self.route.step = match state.view() {
                    ProfView::Timeline => InvestigationStep::Scope,
                    ProfView::Source => InvestigationStep::Object,
                    _ => InvestigationStep::Evidence,
                };
            }
        }
        if self.applied_source.is_some() {
            self.route.view = state.view();
            // Смена сессии не должна принимать старый результат с тем же generation.
            // Настройки символизации интегратора сохраняются, выбор и фоновые задачи — нет.
            let symbols = state.symbols().cloned();
            let path_map = state.source_path_map().to_vec();
            let remote = state.allow_remote_sources();
            let internal = state.show_internal_frames();
            let density = state.density();
            let budgets = state.budgets().clone();
            // База прежней сессии и ждущие освобождения уходят рабочему
            // потоку новой панели (сброс не уничтожает историю на потоке UI).
            let retiring = state.take_retirements();
            *state = ProfState::new();
            state.adopt_retirements(retiring);
            state.set_symbols(symbols);
            state.set_source_path_map(path_map);
            state.set_allow_remote_sources(remote);
            state.set_show_internal_frames(internal);
            state.set_density(density);
            state.set_budgets(budgets);
            self.routes.clear();
            self.clear_confirm = false;
            self.notice = None;
            self.scope = ViewScope::Window;
        }
        self.applied_source = Some(self.source.id);
        state.set_view(self.route.view);
    }
}

fn default_view(question: InvestigationQuestion) -> ProfView {
    match question {
        InvestigationQuestion::Execution => ProfView::Stats,
        InvestigationQuestion::Memory => ProfView::Memory,
        InvestigationQuestion::Waits => ProfView::Locks,
        InvestigationQuestion::Changes => ProfView::Compare,
    }
}

fn view_label(view: ProfView, s: &crate::ProfStrings) -> &str {
    match view {
        ProfView::Timeline => &s.view_timeline,
        ProfView::Flame => &s.view_flame,
        ProfView::Stats => &s.view_stats,
        ProfView::CallTree => &s.view_tree,
        ProfView::Messages => &s.view_messages,
        ProfView::Insights => &s.view_insights,
        ProfView::FindZone => &s.view_find,
        ProfView::Compare => &s.view_compare,
        ProfView::Locks => &s.view_locks,
        ProfView::Memory => &s.view_memory,
        ProfView::Source => &s.view_source,
    }
}

/// Показать панель профайлера над внешним снимком. Управление источником
/// возвращается событиями; владение захватом остаётся у приложения.
///
/// `extra` — слот приложения: рисуется в карточке источника, в той же
/// строке, что «приём идёт / Пауза» и «Сохранить…» (управление, которым
/// владеет приложение: учёт памяти, глубина стеков); `None` — без слота.
#[allow(clippy::too_many_arguments)]
pub fn prof_workspace(
    ui: &mut Ui,
    id: Id,
    capture: &Capture,
    config: &ProfConfig,
    theme: &ProfTheme,
    state: &mut ProfState,
    workspace: &mut ProfWorkspace,
    extra: Option<&mut dyn FnMut(&mut Ui)>,
) -> ProfEvents {
    let _quiet = prof_core::mem::quiet();
    // Значки панели (назад / вперёд, предупреждения) — из egui-icons. Под
    // `quiet`: первое подключение выделяет память — это не память программы.
    egui_icons::install(ui.ctx());
    workspace.prepare(state);
    workspace.observe_view(state);
    let theme = theme.sanitized();
    let theme = theme.as_ref();
    let s = &theme.strings;
    if workspace.source.kind != SourceKind::Live || !workspace.source.capabilities.clear {
        workspace.clear_confirm = false;
    }
    let mut config = config.sanitized();
    if workspace.source.kind != SourceKind::Live {
        config.live = false;
    }
    let config = &config;
    let mut commands = ProfEvents::default();
    let previous_view = state.view();
    let viewport_height = egui_mods_core::sanitize::positive_or(ui.available_height(), 480.0);
    let viewport_width = egui_mods_core::sanitize::positive_or(ui.available_width(), 800.0);
    let mut events = ui
        .push_id(id.with("investigation"), |ui| {
            ui.set_max_width(viewport_width);
            ui.visuals_mut().override_text_color = Some(theme.text);
            // Заголовок переносится при узкой ширине; высота не вытесняет инструмент
            // за пределы панели благодаря внешней области прокрутки.
            egui::ScrollArea::vertical()
                .id_salt("workspace_scroll")
                .max_height(viewport_height)
                .show(ui, |ui| {
                    let content_top = ui.cursor().min.y;
                    egui::Frame::new()
                        .fill(theme.strip_bg)
                        .corner_radius(8)
                        .stroke(egui::Stroke::new(1.0, theme.separator))
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.heading(s.workspace_title.as_ref());
                            ui.horizontal_wrapped(|ui| {
                                let kind = match workspace.source.kind {
                                    SourceKind::Live => &s.workspace_live,
                                    SourceKind::File => &s.workspace_file,
                                    SourceKind::External => &s.workspace_external,
                                    SourceKind::Empty => &s.workspace_empty,
                                };
                                ui.label(format!(
                                    "{}: {} {}",
                                    s.workspace_source,
                                    kind,
                                    label_preview(&workspace.source.label)
                                ));
                                ui.label(format!(
                                    "{}: {}",
                                    s.workspace_capture_version,
                                    capture.generation()
                                ));
                                ui.label(format!(
                                    "{}: {}",
                                    s.workspace_zones,
                                    capture.zone_count()
                                ));
                            });
                            let integrity = capture.integrity();
                            let label = if integrity.is_complete() {
                                &s.workspace_complete
                            } else {
                                &s.workspace_incomplete
                            };
                            ui.label(RichText::new(label.as_ref()).color(
                                if integrity.is_complete() {
                                    theme.text_weak
                                } else {
                                    theme.accent
                                },
                            ));
                            if integrity.orphan_zones > 0 || integrity.unmatched_ends > 0 {
                                ui.label(s.workspace_repaired.as_ref());
                            }
                            crate::toolbar::refresh_summary(state, capture, theme);
                            if !state.info.is_empty() || state.selected_location.is_some() {
                                ui.horizontal_wrapped(|ui| {
                                    crate::toolbar::summary_ui(ui, capture, theme, state);
                                    crate::toolbar::selected_location_ui(ui, capture, theme, state);
                                });
                            }
                            crate::memory_view::history_gap_ui(ui, capture, theme);
                            ui.horizontal_wrapped(|ui| {
                                if workspace.source.kind == SourceKind::Live {
                                    if workspace.source.capabilities.receiving {
                                        ui.label(if state.detached {
                                            s.workspace_history_detached.as_ref()
                                        } else if state.is_paused() {
                                            s.workspace_paused.as_ref()
                                        } else {
                                            s.workspace_receiving.as_ref()
                                        });
                                        if ui
                                            .button(if state.is_paused() {
                                                s.workspace_resume.as_ref()
                                            } else {
                                                s.workspace_pause.as_ref()
                                            })
                                            .clicked()
                                        {
                                            state.set_paused(!state.is_paused());
                                            commands.pause_requested = Some(state.is_paused());
                                        }
                                    }
                                    if state.live_view() == crate::LiveView::Held {
                                        ui.label(s.workspace_held.as_ref());
                                    }
                                    if state.live_view() == crate::LiveView::Detached {
                                        ui.label(s.workspace_detached.as_ref());
                                    }
                                    if state.live_view() != crate::LiveView::Detached
                                        && ui
                                            .button(s.workspace_freeze.as_ref())
                                            .on_hover_text(s.freeze_view.as_ref())
                                            .clicked()
                                    {
                                        state.detach();
                                    }
                                    if ui.button(s.workspace_follow.as_ref()).clicked() {
                                        state.go_live();
                                    }
                                    if workspace.source.capabilities.clear
                                        && ui.button(s.workspace_clear.as_ref()).clicked()
                                    {
                                        workspace.clear_confirm = true;
                                    }
                                }
                                if workspace.source.capabilities.write {
                                    if ui.button(s.workspace_save.as_ref()).clicked() {
                                        commands.save_requested = true;
                                    }
                                    if ui.button(s.workspace_export.as_ref()).clicked() {
                                        commands.export_requested = true;
                                    }
                                    if ui.button(s.workspace_baseline.as_ref()).clicked() {
                                        commands.baseline_requested = true;
                                    }
                                }
                                if let Some(extra) = extra {
                                    extra(ui);
                                }
                            });
                            if let Some(notice) = &workspace.notice {
                                let mut dismiss = false;
                                ui.horizontal_wrapped(|ui| {
                                    let color = if notice.error {
                                        theme.accent
                                    } else {
                                        theme.text_weak
                                    };
                                    ui.label(
                                        RichText::new(label_preview(&notice.text)).color(color),
                                    );
                                    dismiss = ui
                                        .small_button(s.workspace_notice_dismiss.as_ref())
                                        .clicked();
                                });
                                if dismiss {
                                    workspace.notice = None;
                                }
                            }
                            if workspace.clear_confirm {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(s.workspace_clear_confirm.as_ref());
                                    if ui.button(s.workspace_clear.as_ref()).clicked() {
                                        commands.clear_requested = true;
                                        workspace.clear_confirm = false;
                                    }
                                    if ui.button(s.workspace_cancel.as_ref()).clicked() {
                                        workspace.clear_confirm = false;
                                    }
                                });
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(s.workspace_question.as_ref());
                        for (question, label) in [
                            (InvestigationQuestion::Execution, &s.workspace_cpu),
                            (InvestigationQuestion::Memory, &s.workspace_memory),
                            (InvestigationQuestion::Waits, &s.workspace_waits),
                            (InvestigationQuestion::Changes, &s.workspace_compare),
                        ] {
                            if ui
                                .selectable_label(workspace.question() == question, label.as_ref())
                                .clicked()
                            {
                                workspace.set_question(question, state);
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (step, label) in [
                            (InvestigationStep::Scope, &s.workspace_scope_step),
                            (InvestigationStep::Evidence, &s.workspace_evidence_step),
                            (InvestigationStep::Object, &s.workspace_object_step),
                            (InvestigationStep::Check, &s.workspace_check_step),
                        ] {
                            if ui
                                .selectable_label(workspace.step() == step, label.as_ref())
                                .clicked()
                            {
                                workspace.set_step(step, state);
                            }
                        }
                        if ui
                            .add_enabled(
                                !workspace.routes.is_empty(),
                                egui::Button::new(s.workspace_back.as_ref()),
                            )
                            .clicked()
                        {
                            workspace.back(state);
                        }
                    });
                    if matches!(
                        state.view(),
                        ProfView::Timeline
                            | ProfView::Stats
                            | ProfView::Flame
                            | ProfView::CallTree
                            | ProfView::FindZone
                    ) {
                        workspace.scope = match state.view() {
                            ProfView::Stats => state.stats_scope(),
                            ProfView::Flame => state.flame_scope(),
                            ProfView::CallTree => state.tree_scope(),
                            ProfView::FindZone => state.find_scope(),
                            _ => workspace.scope,
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(s.workspace_analysis_scope.as_ref());
                            for (scope, label) in [
                                (ViewScope::Window, &s.workspace_window),
                                (ViewScope::Selection, &s.workspace_selection),
                                (ViewScope::History, &s.workspace_history),
                            ] {
                                if ui
                                    .add_enabled(
                                        scope != ViewScope::Selection
                                            || state.selection().is_some(),
                                        egui::Button::new(label.as_ref())
                                            .selected(workspace.scope == scope),
                                    )
                                    .clicked()
                                {
                                    workspace.set_scope(scope, state);
                                }
                            }
                            let range = match workspace.scope {
                                ViewScope::Window => Some(state.window()),
                                ViewScope::Selection => state.selection(),
                                ViewScope::History => Some(prof_core::TimeRange {
                                    start_ns: capture.start_ns(),
                                    end_ns: capture.end_ns(),
                                }),
                            };
                            if let Some(range) = range {
                                ui.label(format!(
                                    "{}: {}",
                                    s.workspace_range,
                                    range_preview(range, capture.start_ns())
                                ))
                                .on_hover_text(format!("{}–{} ns", range.start_ns, range.end_ns));
                            } else {
                                ui.label(s.workspace_no_selection.as_ref());
                            }
                        });
                    }
                    let hint = match workspace.step() {
                        InvestigationStep::Scope => &s.workspace_scope_hint,
                        InvestigationStep::Evidence => match workspace.question() {
                            InvestigationQuestion::Execution => &s.workspace_cpu_hint,
                            InvestigationQuestion::Memory => &s.workspace_memory_hint,
                            InvestigationQuestion::Waits => &s.workspace_waits_hint,
                            InvestigationQuestion::Changes => &s.workspace_compare_hint,
                        },
                        InvestigationStep::Object => &s.workspace_object_hint,
                        InvestigationStep::Check => &s.workspace_check_hint,
                    };
                    ui.label(RichText::new(hint.as_ref()).color(theme.text_weak));
                    if workspace.step() == InvestigationStep::Evidence
                        && workspace.question() == InvestigationQuestion::Memory
                        && workspace.source.capabilities.memory_accounting
                        && capture.mem().is_empty()
                        && ui.button(s.workspace_enable_memory.as_ref()).clicked()
                    {
                        commands.memory_accounting_requested = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(s.workspace_tools.as_ref());
                        egui::ComboBox::from_id_salt("expert_tool")
                            .selected_text(view_label(state.view(), s))
                            .show_ui(ui, |ui| {
                                for view in ProfView::ALL {
                                    if ui
                                        .selectable_label(state.view() == view, view_label(view, s))
                                        .clicked()
                                    {
                                        workspace.navigate(
                                            Route {
                                                view,
                                                ..workspace.route
                                            },
                                            state,
                                        );
                                    }
                                }
                            });
                        if state.analysis_pending(state.view()) {
                            ui.label(s.workspace_busy.as_ref());
                        }
                        if let Some(error) = state.analysis_error(state.view()) {
                            ui.label(RichText::new(error).color(theme.accent));
                        }
                        if let Some((generation, range)) =
                            state.analysis_result_context(state.view())
                        {
                            ui.label(format!("{}: {generation}", s.workspace_accepted_version));
                            if let Some(range) = range {
                                ui.label(format!(
                                    "{}: {}",
                                    s.workspace_accepted_range,
                                    range_preview(range, capture.start_ns())
                                ))
                                .on_hover_text(format!("{}–{} ns", range.start_ns, range.end_ns));
                            } else {
                                ui.label(s.workspace_history.as_ref());
                            }
                            if state.analysis_result_stale(state.view(), capture) {
                                ui.label(s.workspace_stale.as_ref());
                            }
                        } else if let Some(generation) =
                            state.analysis_accepted_generation(state.view())
                        {
                            ui.label(format!("{}: {generation}", s.workspace_accepted_version));
                            if state.analysis_result_stale(state.view(), capture) {
                                ui.label(s.workspace_stale.as_ref());
                            }
                        }
                        if let Some(thread) = state.analysis_result_thread(state.view()) {
                            let thread = thread.map_or_else(
                                || s.workspace_all_threads.to_string(),
                                |id| id.to_string(),
                            );
                            ui.label(format!("{}: {thread}", s.workspace_result_thread));
                        }
                    });
                    let focus_search = ui
                        .ctx()
                        .pointer_hover_pos()
                        .is_some_and(|p| ui.clip_rect().contains(p))
                        && ui.input_mut(|input| {
                            input.consume_key(egui::Modifiers::COMMAND, egui::Key::F)
                        });
                    egui::CollapsingHeader::new(s.workspace_navigation.as_ref())
                        .id_salt("navigation_options")
                        .open(focus_search.then_some(true))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                crate::toolbar::navigation(
                                    ui,
                                    id.with("tool"),
                                    capture,
                                    &config.sanitized(),
                                    theme,
                                    state,
                                    &mut commands,
                                    focus_search,
                                )
                            });
                            if ui.button(s.help.as_ref()).clicked() {
                                state.set_help_open(!state.help_open());
                            }
                        });
                    // Запрос горячих стеков может относиться к другому колсайту,
                    // чем сохранённый глобальный выбор: не показываем старый объект.
                    let (object_zone, object_callsite) = if state.view() == ProfView::Source {
                        if let Some(query) = state.hot_stacks_query() {
                            let callsite = match query {
                                crate::HotStacksQuery::Zone(id) => Some(id),
                                crate::HotStacksQuery::Messages { callsite, .. } => callsite,
                                _ => None,
                            };
                            (None, callsite)
                        } else if let Some(subject) = state.stack_subject() {
                            match subject {
                                crate::StackSubject::Zone(zone) => (Some(zone), None),
                                _ => (None, None),
                            }
                        } else {
                            (state.selected_zone(), state.selected_location())
                        }
                    } else {
                        (state.selected_zone(), state.selected_location())
                    };
                    if workspace.step() == InvestigationStep::Object
                        || object_zone.is_some()
                        || object_callsite.is_some()
                    {
                        egui::Frame::new()
                            .fill(theme.strip_bg)
                            .corner_radius(8)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                if let Some(reference) = object_zone {
                                    if let Some((lane, zone)) = capture.find(reference) {
                                        ui.strong(s.workspace_instance.as_ref());
                                        ui.label(format!(
                                            "{}: {} / {}: {}",
                                            s.col_thread,
                                            lane.thread_id(),
                                            s.workspace_depth,
                                            reference.depth
                                        ));
                                        let range = prof_core::TimeRange {
                                            start_ns: zone.start_ns,
                                            end_ns: zone.end_or(capture.end_ns()),
                                        };
                                        ui.label(format!(
                                            "{}: {}",
                                            s.workspace_range,
                                            range_preview(range, capture.start_ns())
                                        ))
                                        .on_hover_text(
                                            format!("{}–{} ns", range.start_ns, range.end_ns),
                                        );
                                        if let Some(location) = capture.location(zone.location) {
                                            ui.label(label_preview(&location.name));
                                            if ui.button(s.workspace_open_source.as_ref()).clicked()
                                            {
                                                state.show_source(&location.file, location.line);
                                            }
                                        }
                                        let inclusive = zone.duration_or(capture.end_ns());
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(format!(
                                                "{}: {}",
                                                s.workspace_inclusive,
                                                crate::fmt::duration(inclusive)
                                            ));
                                            ui.label(format!(
                                                "{}: {}",
                                                s.workspace_self_time,
                                                crate::fmt::duration(
                                                    zone.self_ns(capture.end_ns())
                                                )
                                            ));
                                        });
                                        if zone.is_open() {
                                            ui.label(s.workspace_open_zone.as_ref());
                                        }
                                    } else {
                                        ui.label(s.workspace_evicted_object.as_ref());
                                    }
                                } else if let Some(location) =
                                    object_callsite.and_then(|id| capture.location(id))
                                {
                                    ui.label(format!(
                                        "{}: {}",
                                        s.workspace_callsite,
                                        label_preview(&location.name)
                                    ));
                                    ui.label(format!(
                                        "{}:{}",
                                        label_preview(&location.file),
                                        location.line
                                    ));
                                    if ui.button(s.workspace_open_source.as_ref()).clicked() {
                                        state.show_source(&location.file, location.line);
                                    }
                                } else if state.view() == ProfView::Source
                                    && (state.hot_stacks_query().is_some()
                                        || state.stack_subject().is_some())
                                {
                                    ui.label(s.workspace_source_object.as_ref());
                                } else {
                                    ui.label(s.workspace_no_object.as_ref());
                                }
                            });
                    }
                    if workspace.source.kind == SourceKind::Empty {
                        ui.label(s.workspace_empty_hint.as_ref());
                    }
                    // ScrollArea даёт содержимому бесконечную высоту: считаем остаток
                    // настоящего viewport, сохраняя минимальную область инструмента.
                    let height = (viewport_height - (ui.cursor().min.y - content_top)).max(240.0);
                    ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
                        let events = crate::widget::render(
                            ui,
                            id.with("tool"),
                            capture,
                            config,
                            theme,
                            state,
                        );
                        // Остальные события инструментов сохраняются целиком ниже.
                        events
                    })
                    .inner
                })
                .inner
        })
        .inner;
    if commands.pause_requested.is_some() {
        events.pause_requested = commands.pause_requested;
    }
    events.clear_requested |= commands.clear_requested;
    events.save_requested |= commands.save_requested;
    events.export_requested |= commands.export_requested;
    events.baseline_requested |= commands.baseline_requested;
    events.memory_accounting_requested |= commands.memory_accounting_requested;
    if commands.clear_requested {
        state.pick_zone(None, None, &mut events);
        state.clear_pending = true;
    }
    if commands.window_changed.is_some() {
        events.window_changed = commands.window_changed;
    }
    events.zone_selection_changed |= commands.zone_selection_changed;
    events.location_selection_changed |= commands.location_selection_changed;
    if previous_view != state.view() {
        events.view_changed = Some(state.view());
    }
    workspace.observe_view(state);
    events
}
