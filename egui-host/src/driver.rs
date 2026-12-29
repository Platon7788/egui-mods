//! Ядро цикла хоста без winit: решает, когда рисовать кадр и когда
//! запускать хуки приложения. Время приходит снаружи (`now`), поэтому ядро
//! проверяется на виртуальных часах (`testing::Harness`).

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::app::{CloseDecision, HostApp};
use crate::config::PacingConfig;
use crate::ctl::{Command, Frame, WindowCtl, WindowState, map_viewport_command, normalize};
use crate::info::{FrameCause, HostStats, Presence};
use crate::memo::cause_invalidates;
use crate::pacing::Pacer;
use crate::volume::VolumeChange;
use crate::wake::{Inbox, WakeState};

#[cfg(test)]
#[path = "driver_metadata_tests.rs"]
mod driver_metadata_tests;

#[cfg(test)]
#[path = "driver_shutdown_tests.rs"]
mod driver_shutdown_tests;

/// Что делать циклу после прохода `about_to_wait`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Рисовать кадр сейчас.
    Paint,
    /// Разовый кадр скрытого окна (`RequestPaintWhileHidden` или ожидающий
    /// снимок): UI строится, поверхность не трогается.
    PaintHidden,
    /// Спать до срока (`None` — до следующего события).
    Sleep(Option<Instant>),
}

/// Результат кадра.
pub(crate) struct FrameOut {
    pub output: egui::FullOutput,
    pub commands: Vec<Command>,
    /// Сильнейшая причина этого прохода (хост по ней решает, годится ли
    /// показанный ранее кадр для сравнения).
    pub cause: FrameCause,
    /// За время накопления запросов хоть одна причина требовала перерисовать
    /// окно с нуля (`memo::cause_invalidates`), даже если сильнейшая причина
    /// другая (`Focus`/`Input` затирают `OsRedraw`/`Show` при слиянии).
    pub screen_dirty: bool,
    /// Запросы снимка (`Context::request_screenshot`), ждущие этого кадра:
    /// хост рисует его обязательно и отдаёт пиксели обратным вызовам.
    pub screenshots: Vec<egui::ScreenshotCallback>,
}

impl Drop for FrameOut {
    /// `TexturesDelta` с остатком роняет debug-сборку из своего `Drop`. Во время
    /// раскрутки паники это оборвало бы процесс, и `Host::run` не вернул бы
    /// приложение.
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.output.textures_delta.clear();
        }
    }
}

/// Итог запроса закрытия.
#[derive(Debug, PartialEq)]
pub(crate) enum CloseOutcome {
    Close,
    /// Приложение отложило закрытие; команды для выполнения.
    Pending(Vec<Command>),
}

/// Ядро цикла: приложение, темп кадров, пробуждения.
pub(crate) struct Driver<A: HostApp> {
    ctx: egui::Context,
    app: Option<Box<A>>,
    pacer: Pacer,
    wake: Arc<WakeState>,
    inbox: Inbox<A::Msg>,
    state: WindowState,
    /// Пробуждение «сейчас» пришло, пока окно не рисует: нужен `background()`.
    background_pending: bool,
    poisoned: Option<String>,
    stats: HostStats,
    /// Причина кадра, запрошенного в слоте `redraw_at` (побеждает сильнейшая, см. `FrameCause::stronger`).
    /// Живёт только пока окно рисует: у скрытого окна запросы отбрасываются.
    pending_cause: Option<FrameCause>,
    /// Причина кадра, уже признанного наступившим в `about_to_wait`.
    due_cause: Option<FrameCause>,
    /// Принудительная причина (перерисовка по требованию ОС).
    forced_cause: Option<FrameCause>,
    /// Липкий признак «показанному кадру верить нельзя»: взводится любой
    /// причиной из `cause_invalidates`, потребляется в `frame()`.
    screen_dirty: bool,
    /// Платформенный вывод фоновых запусков (буфер обмена, курсор и т. п.),
    /// который Host применяет после прохода (`take_platform_output`).
    platform_output: egui::PlatformOutput,
    /// Запросы снимка, ждущие показанного кадра: из фоновых проходов (окно не
    /// рисует) и из кадров, которые показать не удалось.
    screenshots: Vec<egui::ScreenshotCallback>,
    /// Пришёл `RequestPaintWhileHidden`: следующий кадр скрытого окна строит
    /// UI. Разовый — снимается этим кадром (и любым видимым).
    paint_hidden: bool,
    /// Команду дал сам скрытый кадр: следующий — не раньше этого срока
    /// (фоновый темп или `repaint_delay` прохода), иначе цикл крутился бы.
    hidden_paint_not_before: Option<Instant>,
    /// Изменения томов, ещё не доставленные в `on_volume` (в порядке прихода,
    /// без слияния).
    volumes: VecDeque<VolumeChange>,
    /// Присутствие, о котором приложению уже сообщено (`on_presence`).
    reported: Presence,
    /// Пробуждение пришло, пока рендер `Broken`: нужна попытка восстановления
    /// сейчас (`take_recovery`).
    recovery_now: bool,
    /// Идёт пробная попытка восстановления: `Broken` снят временно, и
    /// `on_presence` не должен мигать `Focused`/`Background` при каждой
    /// неудаче. Сбрасывается итогом попытки (`Broken` снова, успех, неизменный
    /// кадр).
    trial: bool,
}

/// Выполняет `f`, превращая панику в текст сообщения.
fn guarded<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|p| panic_message(p.as_ref()))
}

pub(crate) fn panic_message(p: &(dyn Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&'static str>() {
        (*s).to_owned()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_owned()
    }
}

/// Переводит `ViewportCommand` в команды окна; запросы снимка — в `shots`,
/// `RequestPaintWhileHidden` — во флаг `paint_hidden`, неподдерживаемые — в
/// журнал.
fn map_viewport_commands<'a>(
    cmds: impl IntoIterator<Item = &'a egui::ViewportCommand>,
    out: &mut Vec<Command>,
    shots: &mut Vec<egui::ScreenshotCallback>,
    paint_hidden: &mut bool,
) {
    for c in cmds {
        match c {
            egui::ViewportCommand::Screenshot(cb) => {
                shots.push(cb.clone());
                continue;
            }
            egui::ViewportCommand::RequestPaintWhileHidden => {
                *paint_hidden = true;
                continue;
            }
            _ => {}
        }
        match map_viewport_command(c) {
            Some(m) => out.push(m),
            None => tracing::debug!(command = ?c, "ViewportCommand не поддерживается хостом"),
        }
    }
}

impl<A: HostApp> Driver<A> {
    /// Новое ядро без приложения.
    pub fn new(
        ctx: egui::Context,
        wake: Arc<WakeState>,
        inbox: Inbox<A::Msg>,
        pacing: &PacingConfig,
    ) -> Self {
        Self {
            ctx,
            app: None,
            pacer: Pacer::new(pacing),
            wake,
            inbox,
            state: WindowState::default(),
            background_pending: false,
            poisoned: None,
            stats: HostStats::default(),
            pending_cause: None,
            due_cause: None,
            forced_cause: None,
            screen_dirty: false,
            platform_output: egui::PlatformOutput::default(),
            screenshots: Vec::new(),
            paint_hidden: false,
            hidden_paint_not_before: None,
            volumes: VecDeque::new(),
            reported: Presence::Focused,
            recovery_now: false,
            trial: false,
        }
    }

    /// Хуки системных изменений, накопленных с прошлого прохода: смена
    /// присутствия (`on_presence`), затем тома (`on_volume`). Возвращает команды
    /// хуков. Вызывается до работы приложения в проходе: `on_wake`,
    /// `about_to_wait`, `frame`.
    fn sync_presence(&mut self) -> Vec<Command> {
        let mut cmds = self.presence_hook();
        cmds.extend(self.volume_hooks());
        cmds
    }

    /// Сообщает приложению о смене присутствия (`on_presence`), если она была.
    fn presence_hook(&mut self) -> Vec<Command> {
        // Попытка решилась (снова `Broken`) или окно скрыто: маска не нужна.
        if matches!(self.pacer.presence(), Presence::Broken | Presence::Hidden) {
            self.trial = false;
        }
        let now_presence = self.effective_presence();
        if now_presence == self.reported {
            return Vec::new();
        }
        self.reported = now_presence;
        if self.poisoned.is_some() {
            return Vec::new();
        }
        if self.app.is_none() {
            return Vec::new();
        }
        let mut ctl = WindowCtl::new(self.snapshot());
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let r = guarded(|| app.on_presence(now_presence, &mut ctl));
        if let Err(msg) = r {
            self.poison(msg);
        }
        ctl.take_commands()
    }

    /// Ставит изменение тома в очередь `on_volume`; хук вызывается на ближайшем
    /// проходе (`sync_presence`).
    pub fn push_volume(&mut self, change: VolumeChange) {
        if self.poisoned.is_none() {
            self.volumes.push_back(change);
        }
    }

    /// Раздаёт накопленные изменения томов (`on_volume`) по одному, в порядке
    /// прихода. Пока приложения нет — очередь ждёт; у отравлённого хоста
    /// сбрасывается. Паника хука отравляет хост, остаток не доставляется.
    fn volume_hooks(&mut self) -> Vec<Command> {
        if self.poisoned.is_some() {
            self.volumes.clear();
            return Vec::new();
        }
        if self.app.is_none() || self.volumes.is_empty() {
            return Vec::new();
        }
        let mut cmds = Vec::new();
        while let Some(change) = self.volumes.pop_front() {
            let mut ctl = WindowCtl::new(self.snapshot());
            let Some(app) = self.app.as_mut() else {
                break;
            };
            let r = guarded(|| app.on_volume(change, &mut ctl));
            cmds.extend(ctl.take_commands());
            if let Err(msg) = r {
                self.poison(msg);
                self.volumes.clear();
                break;
            }
        }
        cmds
    }

    pub fn poison(&mut self, msg: String) {
        tracing::error!(panic = %msg, "паника в приложении: хост отравлен");
        self.pacer.poison();
        self.poisoned = Some(msg);
        // Отправители получают `Closed`, накопленное не доставляется.
        self.wake.close();
        drop(self.inbox.close());
    }

    /// Состояние окна для `WindowCtl`/`Frame` с актуальными счётчиками.
    fn snapshot(&mut self) -> WindowState {
        self.stats.presence = self.effective_presence();
        self.stats.refresh = self.pacer.refresh();
        self.stats.posted = self.wake.posted_count();
        self.state.presence = self.stats.presence;
        self.state.stats = self.stats.clone();
        self.state.clone()
    }

    /// Ставит приложение и доставляет сообщения, пришедшие до его создания.
    pub fn set_app(&mut self, app: Box<A>, now: Instant) -> Vec<Command> {
        self.app = Some(app);
        self.reported = self.pacer.presence();
        let cmds = self.deliver();
        self.pacer.request(Duration::ZERO, now);
        cmds
    }

    pub fn pacer(&mut self) -> &mut Pacer {
        &mut self.pacer
    }

    /// Pacer только для чтения.
    pub fn pacer_ref(&self) -> &Pacer {
        &self.pacer
    }

    pub fn state_mut(&mut self) -> &mut WindowState {
        &mut self.state
    }

    /// Раздаёт короткую lossless FIFO пачку, затем отдаёт управление циклу.
    /// Бюджет кооперативный: уже начатый callback прервать нельзя.
    fn deliver(&mut self) -> Vec<Command> {
        if self.poisoned.is_some() || self.app.is_none() {
            return Vec::new();
        }
        let mut msgs = self.inbox.take_up_to(256);
        let budget = (self.pacer.refresh() / 4).min(Duration::from_millis(2));
        let started = Instant::now();
        if msgs.is_empty() {
            return Vec::new();
        }
        let mut ctl = WindowCtl::new(self.snapshot());
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let r = guarded(|| {
            while let Some(m) = msgs.pop_front() {
                app.on_message(m, &mut ctl);
                if started.elapsed() >= budget {
                    break;
                }
            }
        });
        if let Err(msg) = r {
            self.poison(msg);
        } else {
            drop(self.inbox.restore_front(msgs));
            if self.inbox.has_pending() {
                crate::wake::waker(&self.wake).wake();
            }
        }
        ctl.take_commands()
    }

    /// Снимок только оконных сведений для `run_logic`: события и время UI
    /// остаются у backend до следующего настоящего кадра.
    pub(crate) fn window_input(&self) -> egui::RawInput {
        let mut input = egui::RawInput {
            viewports: self.ctx.input(|i| i.raw.viewports.clone()),
            focused: self.state.focused,
            ..Default::default()
        };
        for info in input.viewports.values_mut() {
            info.events.clear();
        }
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(input.focused);
        input
    }

    /// Backend обновляет оконные сведения даже без UI-прохода. `InputState`
    /// и события последнего UI не меняются — это контракт egui `run_logic`.
    pub(crate) fn update_window_input(&self, input: &egui::RawInput) {
        self.ctx.input_mut(|i| {
            i.raw.focused = input.focused;
            i.raw.viewports.clone_from(&input.viewports);
            for info in i.raw.viewports.values_mut() {
                info.events.clear();
            }
        });
    }

    /// Обрабатывает пользовательское событие пробуждения.
    pub fn on_wake(&mut self, now: Instant) -> Vec<Command> {
        #[cfg(feature = "prof")]
        let _zone = prof_core::profile_scope!("wake");
        self.stats.wakes += 1;
        let t = self.wake.take();
        let mut cmds = self.sync_presence();
        cmds.extend(self.deliver());
        if !cmds.is_empty() {
            cmds = normalize(cmds);
        }
        if self.pacer.is_not_painting() {
            if (t.now || t.after.is_some()) && self.pacer.presence() == Presence::Broken {
                // Данные при неисправном рендере — попытка восстановления
                // (с откатом), а не только `background()`.
                self.recovery_now |= self.pacer.note_wake_broken(now);
            }
            if t.now {
                self.background_pending = true;
            }
            if let Some(at) = t.after {
                let d = at.saturating_duration_since(now);
                self.pacer.request_background(d, now);
            }
        } else {
            if t.now {
                self.request_frame(FrameCause::Wake, now);
            }
            if let Some(at) = t.after {
                // Абсолютный срок переживает скрытие окна.
                self.pacer.request_deadline(at);
            }
        }
        cmds
    }

    /// Цикл собирается заснуть: фоновая работа, затем кадр или срок.
    pub fn about_to_wait(&mut self, now: Instant) -> (Next, Vec<Command>) {
        let mut cmds = self.sync_presence();
        if self.poisoned.is_some() {
            return (Next::Sleep(None), cmds);
        }
        if self.pacer.is_not_painting() {
            // Срок потребляется всегда, иначе устаревший срок крутил бы цикл.
            let due = self.pacer.take_background_due(now);
            if (self.background_pending || due) && self.app.is_some() {
                self.background_pending = false;
                cmds.extend(self.run_background());
                cmds = normalize(cmds);
            }
        } else {
            self.background_pending = false;
        }
        if self.poisoned.is_some() {
            return (Next::Sleep(None), cmds);
        }
        if self.wants_hidden_paint(now) {
            return (Next::PaintHidden, cmds);
        }
        if self.pacer.is_not_painting() {
            self.pending_cause = None;
            self.due_cause = None;
        }
        let due = self.pacer.take_due_slots(now);
        if due.redraw || due.deferred {
            // Причина — по сработавшему слоту: срок приложения — `Wake`,
            // запрошенный кадр — то, что запросили.
            self.due_cause = if due.redraw {
                FrameCause::merge(
                    self.pending_cause.take(),
                    due.deferred.then_some(FrameCause::Wake),
                )
            } else {
                FrameCause::merge(self.pending_cause.take(), Some(FrameCause::Wake))
            };
            (Next::Paint, cmds)
        } else {
            (Next::Sleep(self.pacer.deadline()), cmds)
        }
    }

    fn run_background(&mut self) -> Vec<Command> {
        #[cfg(feature = "prof")]
        let _zone = prof_core::profile_scope!("background");
        self.stats.background_runs += 1;
        let mut ctl = WindowCtl::new(self.snapshot());
        let input = self.window_input();
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let ctx = &self.ctx;
        let wake = &self.wake;
        wake.set_in_pass(true);
        let r = guarded(|| {
            ctx.run_logic(&input, |ctx| {
                app.background(ctx, &mut ctl);
            })
        });
        wake.set_in_pass(false);
        let mut cmds = ctl.take_commands();
        match r {
            Ok(out) => {
                self.platform_output.append(out.platform_output);
                map_viewport_commands(
                    out.viewport_commands.values().flatten(),
                    &mut cmds,
                    &mut self.screenshots,
                    &mut self.paint_hidden,
                );
                normalize(cmds)
            }
            Err(msg) => {
                self.poison(msg);
                cmds
            }
        }
    }

    /// Нужна ли попытка восстановления рендера по данным (`Broken`): пробуждение
    /// пришло вне отката либо наступил срок отложенной попытки. Потребляется.
    pub fn take_recovery(&mut self, now: Instant) -> bool {
        let flag = std::mem::take(&mut self.recovery_now);
        let due = self.pacer.take_retry_due(now);
        self.poisoned.is_none() && ((flag && self.pacer.presence() == Presence::Broken) || due)
    }

    /// Начинает попытку: фиксирует откат, снимает `Broken` и просит кадр
    /// (`Retry`). Счётчики лестницы сбрасывает Host.
    pub fn begin_recovery(&mut self, now: Instant) {
        self.pacer.begin_recovery(now);
        self.trial = true;
        self.pacer.set_broken(false, now);
        self.request_frame(FrameCause::Retry, now);
    }

    /// Событие окна вывело из `Broken` (`Resized`, `Focused`, перерисовка ОС):
    /// пробная попытка, как `begin_recovery`, но без отката данных. Присутствие
    /// для приложения остаётся `Broken`, пока попытка не решилась.
    pub fn begin_window_retry(&mut self, now: Instant) {
        self.trial = true;
        self.pacer.set_broken(false, now);
    }

    /// Присутствие для приложения: на пробной попытке `Broken`, а не временное
    /// `Focused`/`Background`.
    fn effective_presence(&self) -> Presence {
        match self.pacer.presence() {
            Presence::Focused | Presence::Background if self.trial => Presence::Broken,
            p => p,
        }
    }

    /// Захват поверхности удался: откат попыток сбрасывается.
    pub fn note_render_ok(&mut self) {
        self.trial = false;
        self.pacer.reset_recovery();
    }

    /// Сообщает приложению о пересоздании устройства GPU (`on_device_lost`).
    pub fn device_lost(&mut self) {
        if self.poisoned.is_some() {
            return;
        }
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let ctx = &self.ctx;
        if let Err(msg) = guarded(|| app.on_device_lost(ctx)) {
            self.poison(msg);
        }
    }

    /// Нужен разовый кадр скрытого окна: `RequestPaintWhileHidden` или
    /// ожидающий снимок. Только для `Hidden` — у `Broken` рендер неисправен.
    pub fn wants_hidden_paint(&self, now: Instant) -> bool {
        self.poisoned.is_none()
            && self.app.is_some()
            && self.pacer.presence() == Presence::Hidden
            && (self.paint_hidden || !self.screenshots.is_empty())
            && self.hidden_paint_not_before.is_none_or(|t| now >= t)
    }

    /// Возвращает запросы снимка непоказанного кадра: их выполнит следующий
    /// показанный.
    pub fn requeue_screenshots(&mut self, shots: Vec<egui::ScreenshotCallback>) {
        self.screenshots.extend(shots);
    }

    /// Забирает платформенный вывод фоновых запусков `background()`.
    pub fn take_platform_output(&mut self) -> egui::PlatformOutput {
        std::mem::take(&mut self.platform_output)
    }

    /// Ввод или событие окна: нужен кадр.
    pub fn request_frame(&mut self, cause: FrameCause, now: Instant) {
        self.note_cause(cause);
        self.pacer.request(Duration::ZERO, now);
    }

    /// Помечает причину ближайшего кадра, не запрашивая его. У окна, которое
    /// не рисует, запрос отбрасывается — причина не должна «протухнуть».
    pub fn note_cause(&mut self, cause: FrameCause) {
        if self.poisoned.is_none() && !self.pacer.is_not_painting() {
            self.pending_cause = FrameCause::merge(self.pending_cause, Some(cause));
            self.screen_dirty |= cause_invalidates(cause);
        }
    }

    /// Задаёт (или снимает) причину кадра, участвующую в выборе сильнейшей, — для кадра,
    /// который рисуется прямо сейчас.
    pub fn force_cause(&mut self, cause: Option<FrameCause>) {
        self.forced_cause = cause;
        self.screen_dirty |= cause.is_some_and(cause_invalidates);
    }

    /// Проход UI состоялся, а кадр нет (неудачный захват): причины
    /// сбрасываются, расписание `end_paint` не трогается (повтор запрашивает
    /// вызывающий через `request_frame(Retry)`). Повторный `begin_paint` здесь
    /// стёр бы расписание продолжения и сдвинул привязку пола.
    pub fn fail_paint(&mut self) {
        self.pending_cause = None;
        self.due_cause = None;
    }

    /// Проход только что завершённого кадра не показан (неизменен): пол
    /// следующего — полный интервал монитора (см. `Pacer::note_unchanged`).
    pub fn note_unchanged(&mut self) {
        self.trial = false;
        self.pacer.note_unchanged();
    }

    /// Рисует кадр UI. `None` — хост отравлен (или приложения нет).
    pub fn frame(&mut self, input: egui::RawInput, now: Instant) -> Option<FrameOut> {
        // Контракт HostApp::ui: скрытому окну (и окну с неисправным рендером)
        // UI не строится — кроме разового кадра по `RequestPaintWhileHidden`
        // или ожидающему снимку. Такой кадр не трогает темп кадров: его
        // продолжение не планируется (окно не рисует), следующий — по
        // следующей команде.
        let hidden = self.pacer.is_not_painting();
        if self.poisoned.is_some()
            || self.app.is_none()
            || (hidden && !self.wants_hidden_paint(now))
        {
            return None;
        }
        self.paint_hidden = false;
        self.hidden_paint_not_before = None;
        let presence_cmds = self.sync_presence();
        if self.poisoned.is_some() {
            return None;
        }
        if !hidden {
            self.pacer.begin_paint(now);
        }
        let (due, pending) = (self.due_cause.take(), self.pending_cause.take());
        // Признак «экрану верить нельзя» — для видимого кадра; скрытый на
        // экран ничего не выводит.
        let screen_dirty = !hidden && std::mem::take(&mut self.screen_dirty);
        // Сильнейшая из причин: принудительной, срока и накопленных запросов
        // (ввод, пришедший к уже наступившему сроку, не должен прятаться за
        // `EguiRepaint`, а `OsRedraw` — за `Show`).
        let cause = FrameCause::merge(self.forced_cause, FrameCause::merge(due, pending))
            .unwrap_or(FrameCause::Other);
        let mut frame = Frame::new(self.snapshot());
        let app = self.app.as_mut()?;
        let ctx = &self.ctx;
        // После паники в `run_ui` контекст egui остаётся посреди прохода и
        // больше не запускается: это гарантирует отравление.
        let wake = &self.wake;
        wake.set_in_pass(true);
        let r = guarded(|| ctx.run_ui(input, |ui| app.ui(ui, &mut frame)));
        wake.set_in_pass(false);
        let mut output = match r {
            Ok(o) => o,
            Err(msg) => {
                self.poison(msg);
                return None;
            }
        };
        let root = output.viewport_output.get(&egui::ViewportId::ROOT);
        let delay = root.map_or(Duration::MAX, |v| v.repaint_delay);
        let mut commands = presence_cmds;
        commands.extend(frame.ctl.take_commands());
        let mut screenshots = std::mem::take(&mut self.screenshots);
        if let Some(v) = root {
            map_viewport_commands(
                &v.commands,
                &mut commands,
                &mut screenshots,
                &mut self.paint_hidden,
            );
        }
        let commands = normalize(commands);
        let anim = match guarded(|| app.animation()) {
            Ok(a) => a,
            Err(msg) => {
                // Незабранные дельты текстур в debug-сборке роняют процесс.
                output.textures_delta.clear();
                self.poison(msg);
                return None;
            }
        };
        if !hidden {
            self.pacer.end_paint(delay, anim, now);
        } else if self.paint_hidden {
            // Команду дал сам скрытый кадр: следующий — по `repaint_delay`
            // прохода, но не чаще фонового темпа; цикл проснётся к сроку.
            let floor = self.pacer.hidden_paint_floor();
            let wait = if delay == Duration::MAX {
                floor
            } else {
                delay.max(floor)
            };
            self.hidden_paint_not_before = now.checked_add(wait);
            self.pacer.request_background(wait, now);
        }
        // Иначе у скрытого кадра продолжения нет: следующий — по команде.
        // Продолжение после кадра: либо анимация приложения, либо запрос egui.
        if !hidden && (delay != Duration::MAX || anim.is_some()) {
            let next = if anim.is_some_and(|a| a <= delay) {
                FrameCause::Animation
            } else {
                FrameCause::EguiRepaint
            };
            self.pending_cause = FrameCause::merge(self.pending_cause, Some(next));
        }
        self.stats.frames += 1;
        self.stats.frames_by_cause.add(cause);
        Some(FrameOut {
            output,
            commands,
            cause,
            screen_dirty,
            screenshots,
        })
    }

    /// Запрос закрытия окна.
    pub fn close_requested(&mut self) -> CloseOutcome {
        if self.poisoned.is_some() || self.app.is_none() {
            return CloseOutcome::Close;
        }
        let mut ctl = WindowCtl::new(self.snapshot());
        let Some(app) = self.app.as_mut() else {
            return CloseOutcome::Close;
        };
        match guarded(|| app.on_close_requested(&mut ctl)) {
            Ok(CloseDecision::Close) => CloseOutcome::Close,
            Ok(CloseDecision::Pending) => {
                let mut cmds = ctl.take_commands();
                if self.pacer.is_hidden() {
                    cmds.insert(0, Command::Restore);
                }
                CloseOutcome::Pending(cmds)
            }
            Err(msg) => {
                self.poison(msg);
                CloseOutcome::Close
            }
        }
    }

    /// Выход: закрывает канал пробуждений, зовёт `on_exit`, возвращает приложение.
    pub fn exit(&mut self) -> Option<Box<A>> {
        self.wake.close();
        drop(self.inbox.close());
        if let Some(app) = self.app.as_mut() {
            if let Err(msg) = guarded(|| app.on_exit()) {
                tracing::error!(panic = %msg, "паника в on_exit");
                if self.poisoned.is_none() {
                    self.poisoned = Some(msg);
                }
            }
        }
        self.app.take()
    }

    pub fn poisoned(&self) -> Option<&str> {
        self.poisoned.as_deref()
    }

    pub fn stats(&self) -> &HostStats {
        &self.stats
    }

    /// Счётчики для записи Host'ом: `skipped`, `timer_wakes` и тайминги фаз.
    pub fn stats_mut(&mut self) -> &mut HostStats {
        &mut self.stats
    }

    /// Приложение (для `Harness::app`).
    #[cfg(any(test, feature = "testing"))]
    pub fn app(&self) -> Option<&A> {
        self.app.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::{Drives, VolumeKind};
    use crate::wake::channel;

    #[derive(Default)]
    struct App {
        title: bool,
        panic_msg: bool,
        panic_bg: bool,
        panic_anim: bool,
        panic_exit: bool,
        panic_lost: bool,
        lost: u32,
        bg_copy: bool,
        pending_close: bool,
        exited: bool,
        saw_focus: Option<bool>,
        bg: u32,
        pres: Vec<Presence>,
        seen: Vec<Presence>,
        vols: Vec<(VolumeChange, Presence)>,
        panic_vol: bool,
        order: Vec<&'static str>,
        /// Сколько кадров подряд `ui` просит снимок.
        shots: u32,
        bg_shot: bool,
    }

    impl HostApp for App {
        type Msg = u32;
        fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
            self.saw_focus = Some(frame.focused());
            if self.shots > 0 {
                self.shots -= 1;
                ui.ctx().request_screenshot(|_| {});
            }
            if self.title {
                frame.set_title("a");
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title("b".into()));
                // Не поддерживается хостом — только журнал.
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Transparent(true));
            }
        }
        fn on_message(&mut self, _: u32, w: &mut WindowCtl) {
            self.seen.push(w.presence());
            self.order.push("message");
            if self.panic_msg {
                std::panic::panic_any(String::from("msg-boom"));
            }
        }
        fn background(&mut self, c: &egui::Context, _: &mut WindowCtl) {
            self.bg += 1;
            if self.bg_shot {
                c.request_screenshot(|_| {});
            }
            if self.bg_copy {
                c.copy_text("x".into());
            }
            if self.panic_bg {
                std::panic::panic_any(7_u8);
            }
        }
        fn on_volume(&mut self, c: VolumeChange, w: &mut WindowCtl) {
            self.vols.push((c, w.presence()));
            self.order.push("volume");
            if self.panic_vol {
                panic!("vol-boom");
            }
        }
        fn on_presence(&mut self, p: Presence, _: &mut WindowCtl) {
            self.pres.push(p);
            self.order.push("presence");
        }
        fn on_close_requested(&mut self, _: &mut WindowCtl) -> CloseDecision {
            if self.pending_close {
                CloseDecision::Pending
            } else {
                CloseDecision::Close
            }
        }
        fn on_device_lost(&mut self, _: &egui::Context) {
            self.lost += 1;
            if self.panic_lost {
                panic!("lost-boom");
            }
        }
        fn on_exit(&mut self) {
            self.exited = true;
            if self.panic_exit {
                panic!("exit-boom");
            }
        }
        fn animation(&self) -> Option<Duration> {
            if self.panic_anim {
                panic!("anim-boom");
            }
            None
        }
    }

    fn driver(app: App) -> (Driver<App>, crate::wake::Sender<u32>, Instant) {
        let wake = WakeState::new(Arc::new(|| {}));
        let (tx, inbox) = channel(&wake);
        let mut d = Driver::new(
            egui::Context::default(),
            wake,
            inbox,
            &PacingConfig::default(),
        );
        let now = Instant::now();
        d.set_app(Box::new(app), now);
        (d, tx, now)
    }

    #[test]
    fn frame_merges_commands_and_state() {
        let (mut d, _tx, now) = driver(App {
            title: true,
            ..App::default()
        });
        d.state_mut().focused = true;
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        assert_eq!(out.commands, vec![Command::SetTitle("b".into())]);
        assert_eq!(d.app().unwrap().saw_focus, Some(true));
        assert_eq!(d.stats().frames, 1);
    }

    fn dirty_after(causes: &[FrameCause], force: Option<FrameCause>) -> bool {
        let (mut d, _tx, now) = driver(App::default());
        let mut first = d.frame(egui::RawInput::default(), now).unwrap();
        first.output.textures_delta.clear();
        for &c in causes {
            d.request_frame(c, now);
        }
        d.force_cause(force);
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        let dirty = out.screen_dirty;
        d.force_cause(None);
        // Признак потребляется кадром.
        let mut next = d.frame(egui::RawInput::default(), now).unwrap();
        next.output.textures_delta.clear();
        assert!(!next.screen_dirty, "потребляется в frame()");
        dirty
    }

    #[test]
    fn merged_cause_keeps_the_screen_invalidation() {
        use FrameCause as C;
        // Сильнейшая причина — Focus/Input, но OsRedraw/Show тоже были.
        assert!(dirty_after(&[C::OsRedraw, C::Focus], None));
        assert!(dirty_after(&[C::Focus, C::OsRedraw], None));
        assert!(dirty_after(&[C::Input, C::Show], None));
        assert!(dirty_after(&[C::Show, C::Input], None));
        assert!(dirty_after(&[C::Input], Some(C::OsRedraw)));
        assert!(dirty_after(&[C::Input, C::Retry], None));
        // Без таких причин кадр не грязный.
        assert!(!dirty_after(&[C::Focus, C::Input, C::Wake], None));
        assert!(!dirty_after(&[], None));
    }

    #[test]
    fn fail_paint_keeps_the_schedule_and_clears_causes() {
        let (mut d, _tx, now) = driver(App::default());
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        d.pacer().request(Duration::from_millis(50), now);
        let before = d.pacer_ref().deadline();
        d.request_frame(FrameCause::Input, now);
        d.fail_paint();
        // Продолжение, запрошенное в проходе, не стёрто (`begin_paint` стёр бы).
        assert!(d.pacer_ref().deadline().is_some());
        assert!(d.pacer_ref().deadline() <= before);
        // Причины сброшены: следующий кадр без запроса идёт как `Other`.
        d.request_frame(FrameCause::Retry, now);
        let mut next = d.frame(egui::RawInput::default(), now).unwrap();
        next.output.textures_delta.clear();
        assert_eq!(next.cause, FrameCause::Retry);
    }

    #[test]
    fn message_panic_poisons_everything() {
        let (mut d, tx, now) = driver(App {
            panic_msg: true,
            ..App::default()
        });
        tx.send(1).unwrap();
        let _ = d.on_wake(now);
        assert_eq!(d.poisoned(), Some("msg-boom"));
        assert!(d.frame(egui::RawInput::default(), now).is_none());
        assert_eq!(d.about_to_wait(now).0, Next::Sleep(None));
        assert_eq!(d.close_requested(), CloseOutcome::Close);
    }

    #[test]
    fn device_lost_hook_called_once() {
        let (mut d, _tx, _now) = driver(App::default());
        d.device_lost();
        assert_eq!(d.app().unwrap().lost, 1);
        assert!(d.poisoned().is_none());
    }

    #[test]
    fn device_lost_panic_poisons() {
        let (mut d, _tx, now) = driver(App {
            panic_lost: true,
            ..App::default()
        });
        d.device_lost();
        assert_eq!(d.poisoned(), Some("lost-boom"));
        d.device_lost();
        assert_eq!(d.app().unwrap().lost, 1);
        assert!(d.frame(egui::RawInput::default(), now).is_none());
    }

    #[test]
    fn background_panic_with_unknown_payload() {
        let (mut d, _tx, now) = driver(App {
            panic_bg: true,
            ..App::default()
        });
        d.pacer().set_minimized(true, now);
        d.background_pending = true;
        let _ = d.about_to_wait(now);
        assert_eq!(d.poisoned(), Some("panic"));
        assert_eq!(d.app().unwrap().bg, 1);
    }

    #[test]
    fn pending_close_while_hidden_restores_first() {
        let (mut d, _tx, now) = driver(App {
            pending_close: true,
            ..App::default()
        });
        d.pacer().set_minimized(true, now);
        assert_eq!(
            d.close_requested(),
            CloseOutcome::Pending(vec![Command::Restore])
        );
    }

    #[test]
    fn stale_background_deadline_in_broken_state_does_not_spin() {
        let (mut d, _tx, now) = driver(App::default());
        if let Some(mut out) = d.frame(egui::RawInput::default(), now) {
            out.output.textures_delta.clear();
        }
        d.pacer().set_broken(true, now);
        d.pacer().request_background(Duration::ZERO, now);
        let (next, _) = d.about_to_wait(now);
        assert_eq!(next, Next::Sleep(None));
        assert_eq!(d.app().unwrap().bg, 1);
        let (next, _) = d.about_to_wait(now);
        assert_eq!(next, Next::Sleep(None));
        assert_eq!(d.app().unwrap().bg, 1, "срок потреблён, повтора нет");
    }

    #[test]
    fn exit_calls_on_exit_and_returns_app() {
        let (mut d, tx, _now) = driver(App::default());
        let app = d.exit().unwrap();
        assert!(app.exited);
        assert!(tx.send(1).is_err(), "после выхода send отказывает");
    }

    #[test]
    fn animation_panic_does_not_abort_on_unapplied_textures() {
        let (mut d, _tx, now) = driver(App {
            panic_anim: true,
            ..App::default()
        });
        assert!(d.frame(egui::RawInput::default(), now).is_none());
        assert_eq!(d.poisoned(), Some("anim-boom"));
    }

    #[test]
    fn poison_closes_the_channel() {
        let (mut d, tx, now) = driver(App {
            panic_msg: true,
            ..App::default()
        });
        tx.send(1).unwrap();
        let _ = d.on_wake(now);
        assert!(d.poisoned().is_some());
        assert!(tx.send(2).is_err());
    }

    #[test]
    fn on_exit_panic_is_recorded() {
        let (mut d, _tx, _now) = driver(App {
            panic_exit: true,
            ..App::default()
        });
        assert!(d.exit().is_some());
        assert_eq!(d.poisoned(), Some("exit-boom"));
    }

    #[test]
    fn screenshot_request_rides_its_frame_and_requeued_one_the_next() {
        let (mut d, _tx, now) = driver(App {
            shots: 1,
            ..App::default()
        });
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        assert_eq!(out.screenshots.len(), 1, "снимок едет со своим кадром");
        assert!(out.commands.is_empty(), "снимок — не команда окна");
        // Кадр не показан: запрос ждёт следующего.
        d.requeue_screenshots(std::mem::take(&mut out.screenshots));
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        assert_eq!(out.screenshots.len(), 1);
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        assert!(
            out.screenshots.is_empty(),
            "выполненный запрос не повторяется"
        );
    }

    #[test]
    fn screenshot_from_background_waits_for_the_first_painted_frame() {
        let (mut d, _tx, now) = driver(App {
            bg_shot: true,
            ..App::default()
        });
        d.pacer().set_minimized(true, now);
        d.background_pending = true;
        let _ = d.about_to_wait(now);
        assert_eq!(d.app().unwrap().bg, 1);
        d.pacer().set_minimized(false, now);
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        assert_eq!(out.screenshots.len(), 1);
    }

    #[test]
    fn hidden_window_never_runs_ui() {
        let (mut d, _tx, now) = driver(App::default());
        d.pacer().set_minimized(true, now);
        assert!(d.frame(egui::RawInput::default(), now).is_none());
        assert_eq!(d.app().unwrap().saw_focus, None);
        assert_eq!(d.stats().frames, 0);
    }

    #[test]
    fn background_platform_output_is_kept_for_the_host() {
        let (mut d, _tx, now) = driver(App {
            bg_copy: true,
            ..App::default()
        });
        d.pacer().set_minimized(true, now);
        d.background_pending = true;
        let _ = d.about_to_wait(now);
        let out = d.take_platform_output();
        assert!(!out.commands.is_empty());
        assert!(d.take_platform_output().commands.is_empty());
    }
    // ------------------------------------------------ 12g: Broken и данные

    const SEC: Duration = Duration::from_secs(1);

    /// Один шаг «хоста» при Broken: попытка восстановления по данным. Попытка
    /// неудачна — лестница снова доходит до `Broken`.
    fn host_step(d: &mut Driver<App>, now: Instant) -> bool {
        if !d.take_recovery(now) {
            return false;
        }
        d.begin_recovery(now);
        assert!(!d.pacer_ref().is_broken(), "попытка снимает Broken");
        let mut out = d
            .frame(egui::RawInput::default(), now)
            .expect("кадр попытки");
        out.output.textures_delta.clear();
        assert_eq!(out.cause, FrameCause::Retry, "попытка считается Retry");
        d.pacer().set_broken(true, now);
        true
    }

    fn broken_driver() -> (Driver<App>, Instant) {
        let (mut d, _tx, t0) = driver(App::default());
        let mut out = d.frame(egui::RawInput::default(), t0).unwrap();
        out.output.textures_delta.clear();
        d.pacer().set_broken(true, t0);
        (d, t0)
    }

    fn wake_storm_attempts(d: &mut Driver<App>, t0: Instant, total: Duration) -> Vec<Duration> {
        let mut attempts = Vec::new();
        let mut t = Duration::ZERO;
        while t <= total {
            let now = t0 + t;
            crate::wake::waker(&d.wake).wake();
            let _ = d.on_wake(now);
            if host_step(d, now) {
                attempts.push(t);
            }
            let _ = d.about_to_wait(now);
            if host_step(d, now) {
                attempts.push(t);
            }
            t += Duration::from_millis(50);
        }
        attempts
    }

    #[test]
    fn broken_wake_storm_retries_only_at_backoff_instants() {
        let (mut d, t0) = broken_driver();
        let attempts = wake_storm_attempts(&mut d, t0, Duration::from_secs(70));
        let expect: Vec<Duration> = [0, 1, 3, 7, 15, 31, 61].map(|s| s * SEC).to_vec();
        assert_eq!(attempts, expect, "1, 2, 4, 8, 16, 30 с между попытками");
        assert_eq!(d.stats().frames_by_cause.retry, expect.len() as u64);
    }

    #[test]
    fn broken_pending_wake_fires_at_the_backoff_deadline_without_more_wakes() {
        let (mut d, t0) = broken_driver();
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t0);
        assert!(host_step(&mut d, t0), "первая попытка сразу");
        // Данные пришли в окне отката: ждём срока, а не спим вечно.
        let t_wake = t0 + SEC / 2;
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t_wake);
        assert!(!host_step(&mut d, t_wake));
        let (next, _) = d.about_to_wait(t_wake);
        assert_eq!(
            next,
            Next::Sleep(Some(t0 + SEC)),
            "WaitUntil на срок отката"
        );
        assert!(host_step(&mut d, t0 + SEC), "попытка по сроку");
        // Больше данных нет: ни срока, ни попыток.
        let (next, _) = d.about_to_wait(t0 + SEC);
        assert_eq!(next, Next::Sleep(None));
        assert!(!host_step(&mut d, t0 + 100 * SEC));
    }

    #[test]
    fn broken_without_data_stays_parked() {
        let (mut d, t0) = broken_driver();
        let (next, _) = d.about_to_wait(t0 + 10 * SEC);
        assert_eq!(next, Next::Sleep(None));
        assert!(!host_step(&mut d, t0 + 10 * SEC));
    }

    #[test]
    fn broken_success_resets_the_backoff() {
        let (mut d, t0) = broken_driver();
        let attempts = wake_storm_attempts(&mut d, t0, Duration::from_secs(4));
        assert_eq!(attempts, [0, 1, 3].map(|s| s * SEC));
        d.note_render_ok();
        let t1 = t0 + 10 * SEC;
        d.pacer().set_broken(true, t1);
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t1);
        assert!(
            host_step(&mut d, t1),
            "после успеха первая попытка снова сразу"
        );
        let t2 = t1 + SEC;
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t2);
        assert!(host_step(&mut d, t2), "и снова откат начинается с 1 с");
    }

    #[test]
    fn recovery_trial_does_not_flap_presence() {
        let (mut d, t0) = broken_driver();
        let _ = d.about_to_wait(t0);
        assert_eq!(d.app().unwrap().pres, [Presence::Broken]);
        for i in 0..3u64 {
            let now = t0 + 40 * (i as u32 + 1) * SEC; // за пределами отката
            crate::wake::waker(&d.wake).wake();
            let _ = d.on_wake(now);
            assert!(d.take_recovery(now));
            d.begin_recovery(now);
            // Цикл заходит в about_to_wait между снятием Broken и кадром.
            let _ = d.about_to_wait(now);
            let mut out = d.frame(egui::RawInput::default(), now).unwrap();
            out.output.textures_delta.clear();
            d.pacer().set_broken(true, now);
            let _ = d.about_to_wait(now);
        }
        assert_eq!(
            d.app().unwrap().pres,
            [Presence::Broken],
            "неудачные попытки не мигают присутствием"
        );
        // Успех — настоящая смена.
        let now = t0 + 200 * SEC;
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(now);
        assert!(d.take_recovery(now));
        d.begin_recovery(now);
        let _ = d.about_to_wait(now);
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        d.note_render_ok();
        let _ = d.about_to_wait(now);
        assert_eq!(d.app().unwrap().pres, [Presence::Broken, Presence::Focused]);
    }

    #[test]
    fn window_event_retry_does_not_flap_presence() {
        let (mut d, t0) = broken_driver();
        let _ = d.about_to_wait(t0);
        let now = t0 + SEC;
        d.begin_window_retry(now);
        let _ = d.about_to_wait(now);
        let mut out = d.frame(egui::RawInput::default(), now).unwrap();
        out.output.textures_delta.clear();
        d.pacer().set_broken(true, now);
        let _ = d.about_to_wait(now);
        assert_eq!(d.app().unwrap().pres, [Presence::Broken]);
    }

    #[test]
    fn app_code_sees_the_same_presence_as_the_hook_during_a_trial() {
        let (mut d, tx, t0) = driver(App::default());
        let mut out = d.frame(egui::RawInput::default(), t0).unwrap();
        out.output.textures_delta.clear();
        d.pacer().set_broken(true, t0);
        let _ = d.about_to_wait(t0);
        d.begin_window_retry(t0 + SEC);
        tx.send(1).unwrap();
        let _ = d.on_wake(t0 + SEC);
        assert_eq!(
            d.app().unwrap().seen,
            [Presence::Broken],
            "ctl.presence() маскируется, как и хук"
        );
    }

    #[test]
    fn trial_is_dropped_when_the_window_hides() {
        let (mut d, t0) = broken_driver();
        let _ = d.about_to_wait(t0);
        d.begin_window_retry(t0 + SEC);
        d.pacer().set_minimized(true, t0 + SEC);
        let _ = d.about_to_wait(t0 + SEC);
        d.pacer().set_minimized(false, t0 + 2 * SEC);
        let _ = d.about_to_wait(t0 + 2 * SEC);
        assert_eq!(
            d.app().unwrap().pres.last(),
            Some(&Presence::Focused),
            "после скрытия пробная маска не липнет"
        );
    }

    #[test]
    fn hidden_broken_window_does_not_recover_on_data() {
        let (mut d, t0) = broken_driver();
        d.pacer().set_minimized(true, t0);
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t0);
        assert!(!host_step(&mut d, t0));
        let _ = d.about_to_wait(t0);
        assert!(!host_step(&mut d, t0 + 100 * SEC));
    }

    #[test]
    fn stale_retry_is_dropped_when_the_window_leaves_broken() {
        let (mut d, t0) = broken_driver();
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t0);
        assert!(host_step(&mut d, t0));
        crate::wake::waker(&d.wake).wake();
        let _ = d.on_wake(t0 + SEC / 2); // отложено до t0 + 1 с
        // Событие окна выводит из Broken до срока.
        d.pacer().set_broken(false, t0 + SEC / 2);
        let (next, _) = d.about_to_wait(t0 + 5 * SEC);
        assert!(matches!(next, Next::Paint | Next::Sleep(None)));
        d.pacer().set_broken(true, t0 + 6 * SEC);
        assert!(
            !host_step(&mut d, t0 + 7 * SEC),
            "устаревший срок не стреляет"
        );
    }

    fn vol(kind: VolumeKind, letter: char) -> VolumeChange {
        VolumeChange {
            kind,
            drives: Drives::from_mask(1 << (letter as u32 - 'A' as u32)),
            network: false,
        }
    }

    #[test]
    fn volume_changes_arrive_in_order_and_are_not_merged() {
        let (mut d, _tx, t0) = driver(App::default());
        let a = vol(VolumeKind::Arrived, 'E');
        let r = vol(VolumeKind::Removed, 'E');
        // Прибыл, исчез, снова прибыл между двумя проходами: ничего не слито.
        d.push_volume(a);
        d.push_volume(r);
        d.push_volume(a);
        let _ = d.about_to_wait(t0);
        let got: Vec<_> = d.app().unwrap().vols.iter().map(|v| v.0).collect();
        assert_eq!(got, [a, r, a]);
        let _ = d.about_to_wait(t0);
        assert_eq!(
            d.app().unwrap().vols.len(),
            3,
            "каждое доставлено ровно раз"
        );
    }

    #[test]
    fn volume_hook_runs_after_presence_and_before_messages() {
        let (mut d, tx, t0) = driver(App::default());
        d.pacer().set_minimized(true, t0); // Focused -> Hidden
        d.push_volume(vol(VolumeKind::Arrived, 'F'));
        tx.send(1).unwrap();
        let _ = d.on_wake(t0);
        assert_eq!(d.app().unwrap().order, ["presence", "volume", "message"]);
        assert_eq!(
            d.app().unwrap().vols[0].1,
            Presence::Hidden,
            "ctl.presence() хука — текущее"
        );
    }

    #[test]
    fn volume_hook_runs_for_a_hidden_window_without_a_frame() {
        let (mut d, _tx, t0) = driver(App::default());
        d.pacer().set_minimized(true, t0);
        let _ = d.about_to_wait(t0);
        d.push_volume(vol(VolumeKind::Removed, 'G'));
        let (next, _) = d.about_to_wait(t0 + SEC);
        assert_eq!(d.app().unwrap().vols.len(), 1);
        assert!(
            matches!(next, Next::Sleep(_)),
            "кадр скрытому окну не нужен"
        );
        assert_eq!(d.stats().frames, 0);
    }

    #[test]
    fn volume_hook_panic_poisons_and_drops_the_rest() {
        let (mut d, _tx, t0) = driver(App {
            panic_vol: true,
            ..App::default()
        });
        d.push_volume(vol(VolumeKind::Arrived, 'E'));
        d.push_volume(vol(VolumeKind::Removed, 'E'));
        let _ = d.about_to_wait(t0);
        assert_eq!(d.poisoned(), Some("vol-boom"));
        assert_eq!(d.app().unwrap().vols.len(), 1, "после паники хук молчит");
        d.push_volume(vol(VolumeKind::Arrived, 'H'));
        let _ = d.about_to_wait(t0);
        assert_eq!(d.app().unwrap().vols.len(), 1);
        assert!(d.frame(egui::RawInput::default(), t0).is_none());
    }

    #[test]
    fn volume_changes_before_the_app_exists_are_not_lost_or_delivered_early() {
        let wake = WakeState::new(Arc::new(|| {}));
        let (_tx, inbox) = channel(&wake);
        let mut d: Driver<App> = Driver::new(
            egui::Context::default(),
            wake,
            inbox,
            &PacingConfig::default(),
        );
        let now = Instant::now();
        d.push_volume(vol(VolumeKind::Arrived, 'E'));
        let _ = d.about_to_wait(now);
        d.set_app(Box::new(App::default()), now);
        let _ = d.about_to_wait(now);
        assert_eq!(
            d.app().unwrap().vols.len(),
            1,
            "событие до `create` доставлено после него"
        );
    }
}

#[cfg(test)]
mod message_fairness_tests {
    use super::*;
    use crate::wake::{Sender, channel};

    struct BurstApp {
        messages: Vec<u32>,
        sender: Sender<u32>,
    }
    impl HostApp for BurstApp {
        type Msg = u32;
        fn ui(&mut self, _: &mut egui::Ui, _: &mut Frame) {}
        fn on_message(&mut self, message: u32, _: &mut WindowCtl) {
            self.messages.push(message);
            if message == 0 {
                self.sender.send(10_000).unwrap();
            }
        }
    }

    #[test]
    fn worker_burst_yields_between_bounded_fifo_batches_and_rearms_its_tail() {
        let posts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&posts);
        let wake = WakeState::new(Arc::new(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }));
        let (sender, inbox) = channel(&wake);
        let mut driver = Driver::new(
            egui::Context::default(),
            Arc::clone(&wake),
            inbox,
            &PacingConfig::default(),
        );
        let now = Instant::now();
        driver.set_app(
            Box::new(BurstApp {
                messages: Vec::new(),
                sender: sender.clone(),
            }),
            now,
        );
        for message in 0..10_000 {
            sender.send(message).unwrap();
        }
        driver.on_wake(now);
        let first = driver.app().unwrap().messages.len();
        assert!(
            (1..=256).contains(&first),
            "один проход не должен съесть весь storm: {first}"
        );
        assert!(
            posts.load(std::sync::atomic::Ordering::Relaxed) >= 2,
            "хвост получает новое пробуждение"
        );
        for _ in 0..10_001 {
            if driver.app().unwrap().messages.len() == 10_001 {
                break;
            }
            let before = posts.load(std::sync::atomic::Ordering::Relaxed);
            driver.on_wake(now);
            if driver.app().unwrap().messages.len() < 10_001 {
                assert!(
                    posts.load(std::sync::atomic::Ordering::Relaxed) > before,
                    "каждый непустой хвост обязан снова разбудить цикл"
                );
            }
        }
        assert_eq!(
            driver.app().unwrap().messages,
            (0..=10_000).collect::<Vec<_>>(),
            "новое сообщение из callback идёт после старого хвоста"
        );
    }
}
