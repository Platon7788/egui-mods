//! Ядро цикла хоста без winit: решает, когда рисовать кадр и когда
//! запускать хуки приложения. Время приходит снаружи (`now`), поэтому ядро
//! проверяется на виртуальных часах (`testing::Harness`).

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::app::{CloseDecision, HostApp};
use crate::config::PacingConfig;
use crate::ctl::{Command, Frame, WindowCtl, WindowState, map_viewport_command, normalize};
use crate::info::{FrameCause, HostStats};
use crate::memo::cause_invalidates;
use crate::pacing::Pacer;
use crate::wake::{Inbox, WakeState};

/// Что делать циклу после прохода `about_to_wait`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Рисовать кадр сейчас.
    Paint,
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

/// Переводит `ViewportCommand` в команды окна; неподдерживаемые — в журнал.
fn map_viewport_commands<'a>(
    cmds: impl IntoIterator<Item = &'a egui::ViewportCommand>,
    out: &mut Vec<Command>,
) {
    for c in cmds {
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
        }
    }

    fn poison(&mut self, msg: String) {
        tracing::error!(panic = %msg, "паника в приложении: хост отравлен");
        self.pacer.poison();
        self.poisoned = Some(msg);
        // Отправители получают `Closed`, накопленное не доставляется.
        self.wake.close();
        drop(self.inbox.drain());
    }

    /// Состояние окна для `WindowCtl`/`Frame` с актуальными счётчиками.
    fn snapshot(&mut self) -> WindowState {
        self.stats.presence = self.pacer.presence();
        self.stats.refresh = self.pacer.refresh();
        self.stats.posted = self.wake.posted_count();
        self.state.presence = self.stats.presence;
        self.state.stats = self.stats.clone();
        self.state.clone()
    }

    /// Ставит приложение и доставляет сообщения, пришедшие до его создания.
    pub fn set_app(&mut self, app: Box<A>, now: Instant) -> Vec<Command> {
        self.app = Some(app);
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

    /// Раздаёт накопленные сообщения приложению.
    fn deliver(&mut self) -> Vec<Command> {
        if self.poisoned.is_some() || self.app.is_none() {
            return Vec::new();
        }
        let msgs = self.inbox.drain();
        if msgs.is_empty() {
            return Vec::new();
        }
        let mut ctl = WindowCtl::new(self.snapshot());
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let r = guarded(|| {
            for m in msgs {
                app.on_message(m, &mut ctl);
            }
        });
        if let Err(msg) = r {
            self.poison(msg);
        }
        let mut cmds = ctl.take_commands();
        if self.rearm_repaint_gate(&mut cmds) {
            cmds = normalize(cmds);
        }
        cmds
    }

    /// Пока окно не рисует, `request_repaint()` рабочего потока не должен
    /// теряться: egui зовёт обратный вызов, только если задержка меньше
    /// накопленной `repaint_delay`, а она сбрасывается лишь проходом, и после
    /// кода приложения (`outstanding > 0`) остаётся нулевой. Пустые проходы
    /// `run_logic` (без кода приложения, не кадры и не `background`) возвращают
    /// её в `MAX`; обычно хватает двух, цикл ограничен тремя. Вывод проходов
    /// (буфер обмена, команды окна) не теряется. `true` — в `cmds` добавлены
    /// команды.
    fn rearm_repaint_gate(&mut self, cmds: &mut Vec<Command>) -> bool {
        if self.poisoned.is_some() || !self.pacer.is_not_painting() {
            return false;
        }
        let before = cmds.len();
        for _ in 0..3 {
            if !self.ctx.has_requested_repaint() {
                break;
            }
            self.wake.set_in_pass(true);
            let out = self.ctx.run_logic(&egui::RawInput::default(), |_| {});
            self.wake.set_in_pass(false);
            self.platform_output.append(out.platform_output);
            map_viewport_commands(out.viewport_commands.values().flatten(), cmds);
        }
        cmds.len() != before
    }

    /// Обрабатывает пользовательское событие пробуждения.
    pub fn on_wake(&mut self, now: Instant) -> Vec<Command> {
        #[cfg(feature = "prof")]
        let _zone = prof_core::profile_scope!("wake");
        self.stats.wakes += 1;
        let t = self.wake.take();
        let cmds = self.deliver();
        if self.pacer.is_not_painting() {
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
        let mut cmds = Vec::new();
        if self.poisoned.is_some() {
            return (Next::Sleep(None), cmds);
        }
        if self.pacer.is_not_painting() {
            // Срок потребляется всегда, иначе устаревший срок крутил бы цикл.
            let due = self.pacer.take_background_due(now);
            if (self.background_pending || due) && self.app.is_some() {
                self.background_pending = false;
                cmds = self.run_background();
            }
        } else {
            self.background_pending = false;
        }
        if self.poisoned.is_some() {
            return (Next::Sleep(None), cmds);
        }
        // Окно перестало рисовать сразу после кадра с вводом: шлюз egui ещё
        // закрыт (`outstanding == 1`), и первый запрос потока был бы
        // проглочен. Событийно: проход только когда цикл собирается заснуть, а
        // при открытом шлюзе это одно чтение. Зацикливания нет: пустой проход
        // отдаёт лишь накопленные команды (они потребляются), кода приложения
        // нет, обратный вызов egui в проходе игнорируется (`in_pass`), а после
        // прохода шлюз открыт и повторные проходы не запускаются.
        if self.rearm_repaint_gate(&mut cmds) {
            cmds = normalize(cmds);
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
        let Some(app) = self.app.as_mut() else {
            return Vec::new();
        };
        let ctx = &self.ctx;
        let wake = &self.wake;
        wake.set_in_pass(true);
        let r = guarded(|| {
            ctx.run_logic(&egui::RawInput::default(), |ctx| {
                app.background(ctx, &mut ctl);
            })
        });
        wake.set_in_pass(false);
        let mut cmds = ctl.take_commands();
        match r {
            Ok(out) => {
                self.platform_output.append(out.platform_output);
                map_viewport_commands(out.viewport_commands.values().flatten(), &mut cmds);
                self.rearm_repaint_gate(&mut cmds);
                normalize(cmds)
            }
            Err(msg) => {
                self.poison(msg);
                cmds
            }
        }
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
        self.pacer.note_unchanged();
    }

    /// Рисует кадр UI. `None` — хост отравлен (или приложения нет).
    pub fn frame(&mut self, input: egui::RawInput, now: Instant) -> Option<FrameOut> {
        // Контракт HostApp::ui: скрытому окну (и окну с неисправным рендером)
        // UI не строится.
        if self.poisoned.is_some() || self.app.is_none() || self.pacer.is_not_painting() {
            return None;
        }
        self.pacer.begin_paint(now);
        let (due, pending) = (self.due_cause.take(), self.pending_cause.take());
        let screen_dirty = std::mem::take(&mut self.screen_dirty);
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
        let mut commands = frame.ctl.take_commands();
        if let Some(v) = root {
            map_viewport_commands(&v.commands, &mut commands);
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
        self.pacer.end_paint(delay, anim, now);
        // Продолжение после кадра: либо анимация приложения, либо запрос egui.
        if delay != Duration::MAX || anim.is_some() {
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
    }

    impl HostApp for App {
        type Msg = u32;
        fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
            self.saw_focus = Some(frame.focused());
            if self.title {
                frame.set_title("a");
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title("b".into()));
                // Не поддерживается хостом — только журнал.
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Transparent(true));
            }
        }
        fn on_message(&mut self, _: u32, _: &mut WindowCtl) {
            if self.panic_msg {
                std::panic::panic_any(String::from("msg-boom"));
            }
        }
        fn background(&mut self, c: &egui::Context, _: &mut WindowCtl) {
            self.bg += 1;
            if self.bg_copy {
                c.copy_text("x".into());
            }
            if self.panic_bg {
                std::panic::panic_any(7_u8);
            }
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
}
