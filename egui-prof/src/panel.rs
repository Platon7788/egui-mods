//! [`ProfPanel`] — одна строка для типичного случая: состояние, конфиг,
//! тема и (необязательно) свой коллектор: [`LiveCollector`] (приём в своём
//! потоке — для плотной записи) или [`Collector`] (приём в кадре UI).
//!
//! Перерисовка с коллектором — только по событиям, без таймера: у
//! [`LiveCollector`] — «опубликован новый снимок», у [`Collector`] — «есть
//! новые данные» ([`Collector::set_on_data`]: первая запись после того,
//! как `update` слил всё и уснул). В простое кадров нет вовсе — ни при
//! включённой записи, ни при выключенной; хвост после выключения записи
//! (концы открытых зон) и включение записи из кода приходят тем же
//! событием. Записи самого потока UI событий не дают: приложение,
//! профилирующее собственный кадр, иначе крутило бы кадр → зоны → событие
//! → кадр вечно.
//!
//! Скрытая панель ([`ProfPanel::set_visible`]) с [`LiveCollector`]
//! отсоединяет историю от профайлера: история остаётся, но не пишется и
//! не будит ни поток приёма, ни UI.
//!
//! Сохранение, экспорт и база сравнения — в фоне
//! ([`ProfPanel::save_to`], [`ProfPanel::export_chrome_trace`],
//! [`ProfPanel::load_baseline`]; итоги — [`ProfEvents::io`]): приложению
//! остаётся выбрать путь.

use egui::{Context, Id, Ui, ViewportId};
use prof_core::{Capture, Collector, LiveCollector};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::config::ProfConfig;
use crate::events::ProfEvents;
use crate::io::{IoOp, IoTicket, ProfIo};
use crate::state::ProfState;
use crate::theme::ProfTheme;
use crate::widget::prof_view;

/// Панель «под ключ». С коллектором [`ProfPanel::show`] выполняет запросы
/// паузы и очистки ([`Collector`] ещё и сливает профайлер раз в кадр,
/// [`LiveCollector`] принимает сам в своём потоке). Сохранение, экспорт и
/// загрузку базы по запросам ([`ProfEvents::save_requested`],
/// [`ProfEvents::export_requested`], [`ProfEvents::baseline_requested`])
/// делают помощники [`ProfPanel::save_to`],
/// [`ProfPanel::export_chrome_trace`], [`ProfPanel::load_baseline`] —
/// приложению остаётся выбрать путь:
///
/// ```no_run
/// # fn pick() -> Option<std::path::PathBuf> { None }
/// # fn demo(ui: &mut egui::Ui, panel: &mut egui_prof::ProfPanel) {
/// let ev = panel.show(ui);
/// if ev.save_requested && let Some(path) = pick() {
///     let _ = panel.save_to(path); // фоновый поток; итог — в `ev.io` позже
/// }
/// if ev.baseline_requested && let Some(path) = pick() {
///     let _ = panel.load_baseline(path); // загрузится — станет базой сама
/// }
/// for done in &ev.io {
///     if let Some(e) = done.error() {
///         eprintln!("{}: {e}", done.path.display());
///     }
/// }
/// # }
/// ```
///
/// Несколько панелей над одним профайлером: держите один [`Collector`] в
/// приложении и зовите [`ProfPanel::show_capture`] с его захватом —
/// каждый `Collector` — синк профайлера со своей копией истории, два
/// коллектора получили бы одни и те же данные и держали их дважды.
#[derive(Debug)]
pub struct ProfPanel {
    /// Состояние вида.
    pub state: ProfState,
    /// Настройки.
    pub config: ProfConfig,
    /// Тема.
    pub theme: ProfTheme,
    /// Организация исследования C; используется только guided-методами.
    pub workspace: crate::ProfWorkspace,
    /// Команда IDE для «Открыть в IDE» (`code -g {file}:{line}:{column}`;
    /// см. [`ProfPanel::with_ide_command`]). `None` — панель IDE не
    /// запускает, [`ProfEvents::source_jump`] уходит приложению.
    pub ide_command: Option<String>,
    id: Id,
    source: Source,
    io: ProfIo,
    /// Вьюпорт, которому заказывается кадр по готовности `io` (`None` —
    /// панель ещё не рисовалась).
    io_viewport: Option<ViewportId>,
    latest_baseline: Option<(IoTicket, Id)>,
    source_epoch: u64,
    /// Фоновый запуск IDE (проверка пути, `spawn`, `wait`).
    ide: crate::IdeLauncher,
    /// Итог-ошибка запуска IDE, поставленный панелью: успешный запуск
    /// убирает его из карточки, если там всё ещё он.
    ide_notice: Option<crate::SourceNotice>,
}

/// Откуда панель берёт историю. `Option<Arc<Repaint>>` — событийная
/// перерисовка (`None` — ещё не подписана: подписка — в первом кадре,
/// где известны контекст, вьюпорт и поток UI).
#[derive(Debug)]
enum Source {
    None,
    Sync(Box<Collector>, Option<Arc<Repaint>>),
    Live(LiveCollector, Option<Arc<Repaint>>),
}

/// Заказ кадра по событию коллектора (из чужого потока): не чаще
/// `repaint_fps`, во вьюпорт панели, если видима и не на паузе. Панель обновляет поля
/// каждый кадр — смена частоты, вьюпорта и паузы действует сразу.
struct Repaint {
    ctx: Context,
    every_ns: AtomicU64,
    paused: AtomicBool,
    visible: AtomicBool,
    viewport: Mutex<ViewportId>,
}

impl std::fmt::Debug for Repaint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repaint")
            .field("every_ns", &self.every_ns)
            .field("paused", &self.paused)
            .field("visible", &self.visible)
            .finish_non_exhaustive()
    }
}

impl Repaint {
    /// Подписка первого кадра.
    fn new(ui: &Ui, visible: bool) -> Arc<Self> {
        Arc::new(Self {
            ctx: ui.ctx().clone(),
            every_ns: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            visible: AtomicBool::new(visible),
            viewport: Mutex::new(ui.ctx().viewport_id()),
        })
    }

    /// Свежие настройки кадра.
    fn update(&self, ui: &Ui, config: &ProfConfig, paused: bool) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let every_ns = (config.sanitized().repaint_interval_secs() * 1e9) as u64;
        self.every_ns.store(every_ns, Ordering::Relaxed);
        self.paused.store(paused, Ordering::Relaxed);
        *self.viewport.lock().unwrap_or_else(PoisonError::into_inner) = ui.ctx().viewport_id();
    }

    /// Событие коллектора: заказать кадр вьюпорту панели (не корневому —
    /// панель может жить в дочернем окне).
    fn request(&self) {
        if !self.visible.load(Ordering::Acquire) || self.paused.load(Ordering::Relaxed) {
            return;
        }
        let every = Duration::from_nanos(self.every_ns.load(Ordering::Relaxed));
        let viewport = *self.viewport.lock().unwrap_or_else(PoisonError::into_inner);
        self.ctx.request_repaint_after_for(every, viewport);
    }

    /// Обработчик для коллектора.
    fn hook(self: &Arc<Self>) -> Arc<dyn Fn() + Send + Sync> {
        let me = Arc::clone(self);
        Arc::new(move || me.request())
    }
}

impl ProfPanel {
    /// Панель без коллектора (захват передаётся в
    /// [`ProfPanel::show_capture`]).
    #[must_use]
    pub fn new(id: Id) -> Self {
        Self {
            state: ProfState::new(),
            config: ProfConfig::default(),
            theme: ProfTheme::default(),
            workspace: crate::ProfWorkspace::default(),
            ide_command: None,
            id,
            source: Source::None,
            io: ProfIo::new(),
            io_viewport: None,
            latest_baseline: None,
            source_epoch: 0,
            ide: crate::IdeLauncher::new(),
            ide_notice: None,
        }
    }

    /// С собственным коллектором (приём в кадре UI). Перерисовка — по
    /// событию «есть новые данные» ([`Collector::set_on_data`]), без
    /// опроса: панель подписывается в первом кадре (обработчик коллектора
    /// заменяется) и выключает [`ProfConfig::poll_repaint`].
    #[must_use]
    pub fn with_collector(mut self, collector: Collector) -> Self {
        self.source_epoch = self.source_epoch.wrapping_add(1);
        let label = self.workspace.source().label.clone();
        let mut info =
            crate::SourceInfo::new((self.id, self.source_epoch), label, crate::SourceKind::Live);
        info.capabilities.in_process = true;
        self.workspace.set_source(info);
        self.source = Source::Sync(Box::new(collector), None);
        self
    }

    /// С собственным [`LiveCollector`]: приём в потоке `prof-ingest`,
    /// кадр UI только читает историю — для плотной записи (миллионы зон в
    /// секунду). Перерисовка — по событию «история изменилась»
    /// (обработчик `on_change` заменяется), без опроса.
    #[must_use]
    pub fn with_live(mut self, live: LiveCollector) -> Self {
        self.source_epoch = self.source_epoch.wrapping_add(1);
        let label = self.workspace.source().label.clone();
        let mut info =
            crate::SourceInfo::new((self.id, self.source_epoch), label, crate::SourceKind::Live);
        info.capabilities.in_process = true;
        self.workspace.set_source(info);
        self.source = Source::Live(live, None);
        self
    }

    /// Подпись источника в карточке guided-панели (вместо пустой у
    /// [`ProfPanel::with_live`] / [`ProfPanel::with_collector`]); id сессии
    /// не меняется. Порядок вызовов с `with_live` / `with_collector`
    /// безразличен.
    #[must_use]
    pub fn with_source_label(mut self, label: impl Into<String>) -> Self {
        self.workspace.source_label_mut(label.into());
        self
    }

    /// Встроенная команда IDE (opt-in): «Открыть в IDE» запускает её сама,
    /// без оболочки; кадр процесс не ждёт. Шаблон режется на слова
    /// (кавычки `"…"` группируют), в слова подставляются `{file}`,
    /// `{line}`, `{column}` (столбца нет — 1; одним проходом слева направо,
    /// значения копируются как есть), например
    /// `code -g {file}:{line}:{column}`. Только существующий абсолютный
    /// локальный файл (не опция `-…`, не UNC). Проверка пути и запуск идут
    /// в фоновом потоке `prof-ide` (`metadata` на медленном диске не
    /// задерживает кадр), он же делает `wait()` процесса; итог приходит кадром, который
    /// поток заказывает сам. [`ProfEvents::source_jump`] съеден панелью
    /// сразу; не удалось — ошибка в карточке источника (удачный запуск
    /// её убирает). На Windows имя без расширения и пути (`code`) при
    /// `NotFound` повторяется как `code.cmd`, консольное окно не
    /// создаётся. `None` или пустая строка — как раньше: событие уходит
    /// приложению.
    #[must_use]
    pub fn with_ide_command(mut self, command: Option<String>) -> Self {
        self.ide_command = command;
        self
    }

    /// С символизацией стеков: имена функций, `файл:строка` и встроенные
    /// функции вместо `модуль+смещение` ([`crate::ProfState::set_symbols`]).
    /// Символы приходят событием из потока `prof-symbols` — панель
    /// перерисовывается по нему, без опроса.
    #[must_use]
    pub fn with_symbols(mut self, symbols: Arc<crate::ProfSymbols>) -> Self {
        self.state.set_symbols(Some(symbols));
        self
    }

    /// С темой.
    #[must_use]
    pub fn with_theme(mut self, theme: ProfTheme) -> Self {
        self.theme = theme;
        self
    }

    /// Id панели.
    #[must_use]
    pub fn id(&self) -> Id {
        self.id
    }

    /// Коллектор панели (если задан [`ProfPanel::with_collector`]).
    #[must_use]
    pub fn collector(&self) -> Option<&Collector> {
        match &self.source {
            Source::Sync(c, _) => Some(&**c),
            _ => None,
        }
    }

    /// Коллектор панели для изменения (удержание, ручная очистка).
    pub fn collector_mut(&mut self) -> Option<&mut Collector> {
        match &mut self.source {
            Source::Sync(c, _) => Some(&mut **c),
            _ => None,
        }
    }

    /// Живой коллектор панели (если задан [`ProfPanel::with_live`]).
    #[must_use]
    pub fn live(&self) -> Option<&LiveCollector> {
        match &self.source {
            Source::Live(l, _) => Some(l),
            _ => None,
        }
    }

    /// Скрыть (`false`) или показать панель. С [`LiveCollector`] скрытая
    /// панель отсоединяет историю от профайлера
    /// ([`LiveCollector::detach`]): история остаётся (её можно показать,
    /// сохранить), но профайлер в неё не пишет — в режиме «по требованию»
    /// без других синков запись выключается, — а поток приёма и UI не
    /// просыпаются. Показ подключает снова ([`LiveCollector::attach`]);
    /// разрыв помечается в истории осознанно — не потеря и не утечки.
    /// [`ProfPanel::show`] состояние не меняет: скрытая панель, если её
    /// всё же нарисовать, показывает замершую историю с пометкой
    /// «скрыта: не пишется».
    ///
    /// Возвращает, поддерживает ли источник скрытие: без коллектора и с
    /// [`Collector`] (он принимает только в [`ProfPanel::show`] — без
    /// кадров не растёт) — `false`, ничего не делается.
    #[allow(clippy::must_use_candidate)]
    pub fn set_visible(&mut self, visible: bool) -> bool {
        match &self.source {
            Source::Live(live, repaint) => {
                // Detach принимает финальный хвост и вправе опубликовать его.
                // Подавляем пробуждение скрытой панели до этой публикации,
                // сохраняя сам хвост и независимое состояние паузы.
                if let Some(repaint) = repaint {
                    repaint.visible.store(visible, Ordering::Release);
                }
                live.set_attached(visible);
                true
            }
            _ => false,
        }
    }

    /// Панель показана: история подключена к профайлеру (без
    /// [`LiveCollector`] — всегда `true`).
    #[must_use]
    pub fn is_visible(&self) -> bool {
        match &self.source {
            Source::Live(live, _) => live.is_attached(),
            _ => true,
        }
    }

    /// Сохранить историю панели в `.prof` в фоне (снимок — на момент
    /// вызова). Итог — в [`ProfEvents::io`] кадра после завершения (кадр
    /// заказывается событием готовности, без опроса).
    ///
    /// # Errors
    ///
    /// У панели нет своей истории (панель без коллектора: свой захват
    /// сохраняйте через [`ProfIo`]) или поток не создан.
    pub fn save_to(&mut self, path: impl Into<PathBuf>) -> std::io::Result<IoTicket> {
        let capture = self.capture_arc()?;
        self.io.save(capture, path, ())
    }

    /// Экспортировать историю панели в Chrome Trace JSON в фоне (см.
    /// [`ProfPanel::save_to`]).
    ///
    /// # Errors
    ///
    /// Как у [`ProfPanel::save_to`].
    pub fn export_chrome_trace(&mut self, path: impl Into<PathBuf>) -> std::io::Result<IoTicket> {
        let capture = self.capture_arc()?;
        self.io.export_chrome_trace(capture, path, ())
    }

    /// Загрузить `.prof` в фоне и сделать базой сравнения
    /// ([`crate::ProfState::set_baseline`], подпись — путь). Итог (и
    /// ошибка) — в [`ProfEvents::io`].
    ///
    /// # Errors
    ///
    /// Поток не создан.
    pub fn load_baseline(&mut self, path: impl Into<PathBuf>) -> std::io::Result<IoTicket> {
        let ticket = self.io.load(path, ())?;
        if let Some((previous, _)) = self
            .latest_baseline
            .replace((ticket, self.workspace.source().id))
        {
            self.io.cancel(previous);
        }
        Ok(ticket)
    }

    /// Фоновых операций в работе (сохранение, экспорт, загрузка базы).
    #[must_use]
    pub fn io_busy(&self) -> usize {
        self.io.busy()
    }

    /// Снимок истории панели для фоновой записи.
    fn capture_arc(&self) -> std::io::Result<Arc<Capture>> {
        match &self.source {
            Source::Live(live, _) => Ok(live.read()),
            // Sync-коллектор может владеть Own-хранилищами: их клон копирует
            // данные. Это явная операция сохранения, а не путь каждого кадра.
            Source::Sync(c, _) => Ok(Arc::new(c.capture().clone())),
            Source::None => Err(std::io::ErrorKind::NotFound.into()),
        }
    }

    /// Итоги фоновых операций — в события кадра; загруженная база —
    /// сразу в состояние. Кадр по готовности — вьюпорту панели.
    fn finish_io(&mut self, ui: &Ui, ev: &mut ProfEvents) {
        let viewport = ui.ctx().viewport_id();
        if self.io_viewport != Some(viewport) {
            self.io_viewport = Some(viewport);
            self.io.set_repaint(ui.ctx(), viewport);
        }
        let mut changed = false;
        for done in self.io.take_done() {
            let session = self.workspace.source().id;
            let mut notice = io_notice(&self.theme, &done);
            if done.op == IoOp::Load {
                // База показывается и объявляется загруженной, только если
                // она применена: отменённая / вытесненная новой / из
                // прошлой сессии загрузка карточку не трогает.
                if self.latest_baseline == Some((done.ticket, session)) {
                    if let Some(capture) = done.capture() {
                        self.state.set_baseline(Some((
                            Arc::clone(capture),
                            done.path.display().to_string(),
                        )));
                    }
                } else {
                    notice = None;
                }
            }
            if notice.is_some() {
                self.workspace.set_notice(notice);
                changed = true;
            }
            ev.io.push(done);
        }
        if changed {
            // Итог в карточке виден сразу, без движения мыши.
            ui.ctx().request_repaint();
        }
    }

    /// «Открыть в IDE» встроенной командой (если задана): проверка и запуск
    /// в фоновом потоке, итог (в карточке — только ошибка) приходит
    /// кадром, который поток сам заказывает.
    fn run_ide(&mut self, ctx: &egui::Context, ev: &mut ProfEvents) {
        let mut changed = false;
        for result in self.ide.take_done() {
            match result {
                Ok(()) => {
                    if let Some(mine) = self.ide_notice.take()
                        && self.workspace.notice() == Some(&mine)
                    {
                        self.workspace.set_notice(None);
                        changed = true;
                    }
                }
                Err(e) => {
                    changed |= self.show_ide_error(&e);
                }
            }
        }
        if let Some(template) = self.ide_command.as_deref().filter(|t| !t.trim().is_empty())
            && let Some(jump) = ev.source_jump.take()
        {
            let template = template.to_owned();
            let job = move || crate::open_in_ide(&template, &jump.file, jump.line, jump.column);
            if let Err(e) = self.ide.launch(ctx, job) {
                changed |= self.show_ide_error(&crate::IdeError::Io(e));
            }
        }
        if changed {
            ctx.request_repaint();
        }
    }

    fn show_ide_error(&mut self, e: &crate::IdeError) -> bool {
        let notice = crate::SourceNotice {
            text: format!("IDE: {}", ide_message(&self.theme.strings, e)),
            error: true,
        };
        self.ide_notice = Some(notice.clone());
        self.workspace.set_notice(Some(notice));
        true
    }

    /// Нарисовать панель (с [`Collector`] — сперва слить профайлер).
    ///
    /// Пауза панели — пауза коллектора: профайлер продолжает сливаться,
    /// данные выбрасываются — память не растёт, история замирает; событий
    /// перерисовки на паузе нет.
    pub fn show(&mut self, ui: &mut Ui) -> ProfEvents {
        self.show_inner(ui, false, None)
    }

    /// Нарисовать исследование C с тем же событийным коллектором и IO.
    pub fn show_guided(&mut self, ui: &mut Ui) -> ProfEvents {
        self.show_guided_inner(ui, None)
    }

    /// [`ProfPanel::show_guided`] со слотом приложения: `extra` рисуется в
    /// карточке источника, в одной строке с «приём идёт / Пауза» (флажки
    /// учёта памяти, глубина стеков — то, чем владеет приложение).
    pub fn show_guided_with(&mut self, ui: &mut Ui, extra: impl FnOnce(&mut Ui)) -> ProfEvents {
        let mut extra = Some(extra);
        let mut slot = |ui: &mut Ui| {
            if let Some(extra) = extra.take() {
                extra(ui);
            }
        };
        self.show_guided_inner(ui, Some(&mut slot))
    }

    fn show_guided_inner(
        &mut self,
        ui: &mut Ui,
        extra: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ProfEvents {
        let kind = match self.source {
            Source::None => crate::SourceKind::Empty,
            _ => crate::SourceKind::Live,
        };
        if self.workspace.source().kind != kind {
            let label = self.workspace.source().label.clone();
            let mut info = crate::SourceInfo::new(self.id.with("owned"), label, kind);
            info.capabilities.in_process = kind == crate::SourceKind::Live;
            self.workspace.set_source(info);
        }
        self.show_inner(ui, true, extra)
    }

    fn show_inner(
        &mut self,
        ui: &mut Ui,
        guided: bool,
        mut extra: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ProfEvents {
        // Слив коллектора, подписка и кадр панели — работа профайлера, не
        // программы: их выделения в учёт памяти не пишутся.
        let _quiet = prof_core::mem::quiet();
        // Смена сессии инвалидирует выбор/кэши независимо от renderer и до
        // ingest: старое paused-состояние не должно выбрасывать новый поток.
        self.workspace.prepare(&mut self.state);
        let paused = self.state.is_paused();
        let mut ev = match &mut self.source {
            Source::None => {
                self.state.detached = false;
                let empty = Capture::new();
                draw(
                    ui,
                    self.id,
                    &empty,
                    &self.config,
                    &self.theme,
                    &mut self.state,
                    &mut self.workspace,
                    guided,
                    extra.take(),
                )
            }
            Source::Sync(collector, repaint) => {
                collector.set_paused(paused);
                // Подписка — до `update`: он засыпает, только если есть кого
                // будить.
                subscribe(
                    repaint,
                    ui,
                    &self.config,
                    paused,
                    true,
                    |hook, ui_thread| {
                        collector.set_ignore_thread(Some(ui_thread));
                        collector.set_on_data(Some(hook));
                    },
                );
                let _ = collector.update();
                self.state.detached = false;
                self.config.live = true;
                self.config.poll_repaint = false;
                let ev = draw(
                    ui,
                    self.id,
                    collector.capture(),
                    &self.config,
                    &self.theme,
                    &mut self.state,
                    &mut self.workspace,
                    guided,
                    extra.take(),
                );
                if let Some(paused) = ev.pause_requested {
                    collector.set_paused(paused);
                }
                if ev.clear_requested {
                    collector.clear();
                }
                apply_callsite_state(&ev);
                ev
            }
            Source::Live(live, repaint) => {
                live.set_paused(paused);
                self.config.live = true;
                self.config.poll_repaint = false;
                let visible = live.is_attached();
                subscribe(
                    repaint,
                    ui,
                    &self.config,
                    paused,
                    visible,
                    |hook, ui_thread| {
                        live.set_ignore_thread(Some(ui_thread));
                        live.set_on_change(Some(hook));
                    },
                );
                self.state.detached = !live.is_attached();
                // Снимок истории (`Arc`): приём его не ждёт и не блокирует.
                let ev = {
                    let capture = live.read();
                    draw(
                        ui,
                        self.id,
                        &capture,
                        &self.config,
                        &self.theme,
                        &mut self.state,
                        &mut self.workspace,
                        guided,
                        extra.take(),
                    )
                };
                if let Some(paused) = ev.pause_requested {
                    live.set_paused(paused);
                }
                if ev.clear_requested {
                    live.clear();
                }
                apply_callsite_state(&ev);
                ev
            }
        };
        self.finish_io(ui, &mut ev);
        self.run_ide(ui.ctx(), &mut ev);
        ev
    }

    /// Нарисовать панель над чужим захватом (общий коллектор приложения,
    /// загруженный файл). Запросы паузы/очистки — вызывающему; база,
    /// загруженная [`ProfPanel::load_baseline`], применяется.
    pub fn show_capture(&mut self, ui: &mut Ui, capture: &Capture) -> ProfEvents {
        self.show_capture_inner(ui, capture, false, None)
    }

    /// Исследование C над снимком приложения; описание источника задаётся через
    /// [`Self::workspace`]. При смене сессии задайте новый идентификатор.
    pub fn show_guided_capture(&mut self, ui: &mut Ui, capture: &Capture) -> ProfEvents {
        self.show_capture_inner(ui, capture, true, None)
    }

    /// [`ProfPanel::show_guided_capture`] со слотом приложения (см.
    /// [`ProfPanel::show_guided_with`]).
    pub fn show_guided_capture_with(
        &mut self,
        ui: &mut Ui,
        capture: &Capture,
        extra: impl FnOnce(&mut Ui),
    ) -> ProfEvents {
        let mut extra = Some(extra);
        let mut slot = |ui: &mut Ui| {
            if let Some(extra) = extra.take() {
                extra(ui);
            }
        };
        self.show_capture_inner(ui, capture, true, Some(&mut slot))
    }

    fn show_capture_inner(
        &mut self,
        ui: &mut Ui,
        capture: &Capture,
        guided: bool,
        extra: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ProfEvents {
        let _quiet = prof_core::mem::quiet();
        self.workspace.prepare(&mut self.state);
        self.state.detached = false;
        let mut ev = draw(
            ui,
            self.id,
            capture,
            &self.config,
            &self.theme,
            &mut self.state,
            &mut self.workspace,
            guided,
            extra,
        );
        self.finish_io(ui, &mut ev);
        self.run_ide(ui.ctx(), &mut ev);
        ev
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    ui: &mut Ui,
    id: Id,
    capture: &Capture,
    config: &ProfConfig,
    theme: &ProfTheme,
    state: &mut ProfState,
    workspace: &mut crate::ProfWorkspace,
    guided: bool,
    extra: Option<&mut dyn FnMut(&mut Ui)>,
) -> ProfEvents {
    if guided {
        crate::prof_workspace_with(ui, id, capture, config, theme, state, workspace, extra)
    } else {
        prof_view(ui, id, capture, config, theme, state)
    }
}

/// Текст ошибки запуска IDE на языке темы.
fn ide_message(s: &crate::ProfStrings, e: &crate::IdeError) -> String {
    use crate::IdeError as E;
    match e {
        E::EmptyCommand => s.ide_empty.to_string(),
        E::OptionLikePath(p) => format!("{}: {p}", s.ide_path_option),
        E::NetworkPath(p) => format!("{}: {p}", s.ide_path_network),
        E::NotAbsolute(p) => format!("{}: {p}", s.ide_path_relative),
        E::NotRegularFile(p) => format!("{}: {p}", s.ide_path_not_file),
        e => format!("{}: {e}", s.workspace_io_failed),
    }
}

/// Итог фоновой операции для карточки источника: успех — приглушённо,
/// ошибка — акцентом, с путём. Отмена (замена базы новой) итога не даёт.
fn io_notice(theme: &ProfTheme, done: &crate::IoDone) -> Option<crate::SourceNotice> {
    if done.is_cancelled() {
        return None;
    }
    let s = &theme.strings;
    let path = done.path.display();
    Some(match done.error() {
        Some(e) => crate::SourceNotice {
            text: format!("{}: {path}: {e}", s.workspace_io_failed),
            error: true,
        },
        None => {
            let what = match done.op {
                IoOp::Save => &s.workspace_io_saved,
                IoOp::ExportChromeTrace => &s.workspace_io_exported,
                IoOp::Load => &s.workspace_io_loaded,
            };
            crate::SourceNotice {
                text: format!("{what}: {path}"),
                error: false,
            }
        }
    })
}

/// Событийная перерисовка: в первом кадре — подписать коллектор
/// (`attach(обработчик, поток UI)`), дальше — обновлять частоту, вьюпорт
/// и независимые состояния паузы/видимости.
fn subscribe(
    slot: &mut Option<Arc<Repaint>>,
    ui: &Ui,
    config: &ProfConfig,
    paused: bool,
    visible: bool,
    attach: impl FnOnce(Arc<dyn Fn() + Send + Sync>, u32),
) {
    let repaint = match slot {
        Some(r) => Arc::clone(r),
        None => {
            let r = Repaint::new(ui, visible);
            // Поток UI — этот (кадр рисуется здесь): его записи событий не
            // дают, иначе самопрофилирование кадра крутило бы кадры вечно.
            attach(r.hook(), prof_core::current_thread_id());
            *slot = Some(Arc::clone(&r));
            r
        }
    };
    repaint.visible.store(visible, Ordering::Release);
    repaint.update(ui, config, paused);
}

/// Запрос управления записью колсайта — в таблицу процесса (панель со
/// своим коллектором показывает этот же процесс).
fn apply_callsite_state(ev: &ProfEvents) {
    if let Some((location, state)) = ev.callsite_state {
        prof_core::set_callsite_state(location, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn jump(file: &str) -> ProfEvents {
        let mut ev = ProfEvents::default();
        ev.source_jump = Some(crate::SourceJump {
            file: file.to_owned(),
            line: 3,
            column: None,
        });
        ev
    }

    /// Контекст после пустого прохода: заказов кадра нет, пока не закажет фон.
    fn fresh_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        for _ in 0..8 {
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
            if !ctx.has_requested_repaint() {
                break;
            }
        }
        assert!(!ctx.has_requested_repaint());
        ctx
    }

    fn rustc_available() -> bool {
        std::process::Command::new("rustc")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Ждёт кадр, заказанный фоновым потоком (событийно: итог уже в канале),
    /// и применяет итоги к панели.
    fn settle(panel: &mut ProfPanel, ctx: &egui::Context) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !ctx.has_requested_repaint() {
            assert!(std::time::Instant::now() < deadline, "итог IDE не пришёл");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panel.run_ide(ctx, &mut ProfEvents::default());
    }

    #[test]
    fn ide_command_is_opt_in_and_consumes_the_jump_only_when_set() {
        let file = std::env::temp_dir().join(format!("egui-prof-jump-{}.rs", std::process::id()));
        std::fs::write(&file, "fn main() {}").unwrap();
        let path = file.display().to_string();
        let ctx = fresh_ctx();

        // По умолчанию панель IDE не трогает: событие уходит приложению.
        let mut panel = ProfPanel::new(Id::new("ide"));
        let mut ev = jump(&path);
        panel.run_ide(&ctx, &mut ev);
        assert!(ev.source_jump.is_some());
        assert!(panel.workspace.notice().is_none());
        // Пустая команда — то же.
        let mut panel = panel.with_ide_command(Some("  ".into()));
        panel.run_ide(&ctx, &mut ev);
        assert!(ev.source_jump.is_some());

        // Не запустилась: событие съедено сразу, ошибка приходит из фона
        // кадром, который заказал поток (на русском по умолчанию).
        panel.ide_command = Some("egui-prof-no-such-ide {file}".into());
        let mut ev = jump(&path);
        panel.run_ide(&ctx, &mut ev);
        assert!(ev.source_jump.is_none());
        assert!(panel.workspace.notice().is_none(), "кадр не ждёт");
        settle(&mut panel, &ctx);
        let n = panel.workspace.notice().expect("ошибка запуска");
        assert!(n.error && n.text.starts_with("IDE: Ошибка: "), "{}", n.text);

        // Плохой путь: проверка тоже в фоне, текст из набора строк.
        let ctx = fresh_ctx();
        panel.workspace.set_notice(None);
        panel.theme = panel.theme.clone().english();
        let mut ev = jump("relative.rs");
        panel.run_ide(&ctx, &mut ev);
        assert!(ev.source_jump.is_none());
        settle(&mut panel, &ctx);
        let n = panel.workspace.notice().unwrap();
        assert_eq!(n.text, "IDE: path is not absolute: relative.rs");
        assert!(n.error);

        if rustc_available() {
            // Удачный запуск убирает прежнюю ошибку IDE...
            let ctx = fresh_ctx();
            panel.ide_command = Some("rustc --version".into());
            let mut ev = jump(&path);
            panel.run_ide(&ctx, &mut ev);
            assert!(ev.source_jump.is_none());
            settle(&mut panel, &ctx);
            assert!(panel.workspace.notice().is_none());

            // ...но чужой итог не трогает.
            let other = crate::SourceNotice {
                text: "Saved: x".into(),
                error: false,
            };
            panel.workspace.set_notice(Some(other.clone()));
            let ctx = fresh_ctx();
            let mut ev = jump(&path);
            panel.run_ide(&ctx, &mut ev);
            settle(&mut panel, &ctx);
            assert_eq!(panel.workspace.notice(), Some(&other));
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn hidden_repaint_hook_survives_subscribe_and_pause_is_independent() {
        let rig = egui_test_rig::Rig::new([500.0, 300.0]);
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        rig.ctx().set_request_repaint_callback(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let cfg = ProfConfig::default();
        let mut slot = None;
        let mut hook = None;
        // Событие сразу при первой подписке тоже не будит скрытую панель.
        drop(rig.frame_dt(0.0, vec![], |ui| {
            subscribe(&mut slot, ui, &cfg, false, false, |callback, _| {
                let before = wakes.load(Ordering::Relaxed);
                callback();
                assert_eq!(wakes.load(Ordering::Relaxed), before);
                hook = Some(callback);
            });
        }));
        let callback = hook.unwrap();
        wakes.store(0, Ordering::Relaxed);
        callback();
        assert_eq!(wakes.load(Ordering::Relaxed), 0);
        let repaint = slot.as_ref().unwrap().clone();
        for (paused, visible, should_wake) in [
            (false, false, false),
            (false, true, true),
            (true, true, false),
            (false, false, false),
            (false, true, true),
        ] {
            drop(rig.frame_dt(0.0, vec![], |ui| {
                subscribe(&mut slot, ui, &cfg, paused, visible, |_, _| {
                    panic!("existing subscription must be reused");
                });
            }));
            assert_eq!(repaint.visible.load(Ordering::Acquire), visible);
            assert_eq!(repaint.paused.load(Ordering::Relaxed), paused);
            wakes.store(0, Ordering::Relaxed);
            callback();
            assert_eq!(wakes.load(Ordering::Relaxed) > 0, should_wake);
        }
    }
}
