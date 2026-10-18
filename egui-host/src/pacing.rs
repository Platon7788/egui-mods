//! Политика темпа кадров — *когда* хост рисует. Не зависит от winit/wgpu,
//! поэтому тестируется модульными тестами.
//!
//! Цикл событийный: кадр рисуется, только если его кто-то запросил (ввод,
//! собственный `repaint_delay` egui, пробуждение из фонового потока). Pacer
//! решает лишь, как скоро кадр может состояться:
//!
//! | presence     | темп                                                      |
//! |--------------|-----------------------------------------------------------|
//! | `Focused`    | частота монитора — реальный темп задаёт vsync (`Fifo`);   |
//! |              | пол здесь — страховка в ¾ интервала                       |
//! | `Background` | не чаще `max(background_interval, refresh)` (~30 fps по   |
//! |              | умолчанию): данные и анимации идут, но медленнее          |
//! | `Hidden`     | никогда: свёрнуто, в трее или сессия заблокирована;       |
//! |              | запросы запоминаются, при показе рисуется один кадр       |
//! | `Broken`     | никогда: рендер неисправен (только у видимого окна); кадр |
//! |              | только по событию окна (Resized / Focused /               |
//! |              | RedrawRequested) — Driver снимает Broken и запрашивает кадр |
//!
//! Простой (`repaint_delay == MAX`, ничего не анимируется) паркуется в любом
//! состоянии — таймера «сердцебиения» нет. Отдельный срок фоновой работы
//! (`request_background`) срабатывает и у скрытого окна, но кадр не рисует.

use std::time::{Duration, Instant};

use crate::config::PacingConfig;
use crate::info::Presence;

#[cfg(test)]
#[path = "pacing_limits_tests.rs"]
mod pacing_limits_tests;

/// Интервал обновления, пока монитор его не сообщил (60 Гц).
const FALLBACK_REFRESH: Duration = Duration::from_micros(16_667);

/// Первый откат попыток восстановления рендера по данным.
const RECOVERY_BACKOFF_MIN: Duration = Duration::from_secs(1);
/// Потолок отката (1, 2, 4, 8, 16, 30, 30 ... с).
const RECOVERY_BACKOFF_MAX: Duration = Duration::from_secs(30);

/// Какие слоты кадра сработали в `take_due_slots`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DueSlots {
    /// Запрошенный кадр (`request`).
    pub redraw: bool,
    /// Абсолютный срок приложения (`wake_after`).
    pub deferred: bool,
}

/// Политика темпа кадров.
#[derive(Debug)]
pub(crate) struct Pacer {
    /// Интервал обновления монитора, на котором стоит окно.
    refresh: Duration,
    /// Самый медленный темп видимого окна без фокуса.
    background: Duration,
    focused: bool,
    /// Свёрнуто (`Resized(0, 0)`).
    minimized: bool,
    in_tray: bool,
    /// Блокировка сессии или выключенный дисплей.
    session_hidden: bool,
    /// Рендер неисправен — кадры не рисуются.
    broken: bool,
    /// Отравлен: ничего больше не планировать.
    poisoned: bool,
    /// Когда рисовать следующий кадр. `None` — парковка до события.
    redraw_at: Option<Instant>,
    /// Срок фоновой работы (кадр не рисуется).
    bg_at: Option<Instant>,
    /// Будущий срок фона, доставшийся окну при показе: становится кадром
    /// (второй слот кадра, чтобы не затираться кадром показа).
    deferred: Option<Instant>,
    /// Начало последнего кадра; от него отсчитываются полы.
    last_paint: Option<Instant>,
    /// Срок, по которому `take_due_slots` выдал кадр: от него (а не от
    /// фактического начала кадра) отсчитывается следующий пол, если кадр
    /// опоздал меньше чем на интервал. Потребляется в `begin_paint`.
    due_anchor: Option<Instant>,
    /// Последний проход не показан (кадр неизменен): пол в фокусе — полный
    /// интервал монитора, а не ¾. Vsync такой проход не притормаживает.
    last_unchanged: bool,
    /// Откат следующей попытки восстановления по данным (при `Broken`).
    recovery_backoff: Duration,
    /// Раньше этого момента данные попытку не запускают (`None` — можно сразу).
    retry_at: Option<Instant>,
    /// Данные пришли в окне отката: попытка по сроку `retry_at`.
    retry_pending: bool,
}

impl Pacer {
    /// Новый Pacer: окно в фокусе, ничего не запланировано.
    #[must_use]
    pub fn new(cfg: &PacingConfig) -> Self {
        Self {
            refresh: FALLBACK_REFRESH,
            background: cfg.background_interval,
            focused: true,
            minimized: false,
            in_tray: false,
            session_hidden: false,
            broken: false,
            poisoned: false,
            redraw_at: None,
            bg_at: None,
            deferred: None,
            last_paint: None,
            due_anchor: None,
            last_unchanged: false,
            recovery_backoff: RECOVERY_BACKOFF_MIN,
            retry_at: None,
            retry_pending: false,
        }
    }

    /// Текущее присутствие: `Hidden` > `Broken` > `Focused` > `Background`.
    #[must_use]
    pub fn presence(&self) -> Presence {
        if self.minimized || self.in_tray || self.session_hidden {
            Presence::Hidden
        } else if self.broken {
            Presence::Broken
        } else if self.focused {
            Presence::Focused
        } else {
            Presence::Background
        }
    }

    /// Рендер помечен неисправным (даже если окно сейчас скрыто и presence —
    /// `Hidden`).
    #[must_use]
    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Окно скрыто (`Hidden`).
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.presence() == Presence::Hidden
    }

    /// Окно не рисует кадры (`Hidden` или `Broken`). Driver выполняет
    /// `background()` / `take_background_due` всякий раз, когда это `true`,
    /// поэтому `bg_at`, перенесённый из `Hidden` в видимое `Broken` окно,
    /// потребляется и не может зациклить цикл.
    pub fn is_not_painting(&self) -> bool {
        matches!(self.presence(), Presence::Hidden | Presence::Broken)
    }

    /// Интервал обновления монитора (из `refresh_rate_millihertz`). Бессмысленные
    /// значения игнорируются: битый EDID не должен ни стопорить, ни топить цикл.
    pub fn set_refresh(&mut self, interval: Duration) {
        if (Duration::from_millis(1)..=Duration::from_millis(100)).contains(&interval) {
            self.refresh = interval;
        }
    }

    /// Текущий интервал обновления монитора.
    #[must_use]
    pub fn refresh(&self) -> Duration {
        self.refresh
    }

    /// Фокус окна изменился.
    pub fn set_focused(&mut self, v: bool, now: Instant) {
        self.update(now, |p| p.focused = v);
    }

    /// Окно свёрнуто / развёрнуто.
    pub fn set_minimized(&mut self, v: bool, now: Instant) {
        self.update(now, |p| p.minimized = v);
    }

    /// Окно убрано в трей / показано.
    pub fn set_in_tray(&mut self, v: bool, now: Instant) {
        self.update(now, |p| p.in_tray = v);
    }

    /// Сессия заблокирована или дисплей выключен / снова доступны.
    pub fn set_session_hidden(&mut self, v: bool, now: Instant) {
        self.update(now, |p| p.session_hidden = v);
    }

    /// Рендер неисправен / восстановлен.
    pub fn set_broken(&mut self, v: bool, now: Instant) {
        if !v {
            // Срок отложенной попытки относится к состоянию `Broken`.
            self.retry_pending = false;
        }
        self.update(now, |p| p.broken = v);
    }

    /// Пробуждение с данными при `Broken` (видимое окно): `true` — попытку
    /// восстановления можно начать сейчас; `false` — идёт откат, попытка
    /// запомнена и наступит по сроку (`deadline`), без опроса.
    pub fn note_wake_broken(&mut self, now: Instant) -> bool {
        if self.poisoned || self.presence() != Presence::Broken {
            return false;
        }
        match self.retry_at {
            Some(t) if now < t => {
                self.retry_pending = true;
                false
            }
            _ => true,
        }
    }

    /// Попытка восстановления по данным началась: следующая — не раньше чем
    /// через текущий откат, который удваивается (до потолка).
    pub fn begin_recovery(&mut self, now: Instant) {
        self.retry_at = now.checked_add(self.recovery_backoff);
        self.recovery_backoff = (self.recovery_backoff * 2).min(RECOVERY_BACKOFF_MAX);
        self.retry_pending = false;
    }

    /// Рендер снова рисует (удачный захват): откат сбрасывается.
    pub fn reset_recovery(&mut self) {
        self.recovery_backoff = RECOVERY_BACKOFF_MIN;
        self.retry_at = None;
        self.retry_pending = false;
    }

    /// Наступил срок отложенной попытки (потребляется). Вне `Broken`
    /// устаревший запрос отбрасывается.
    pub fn take_retry_due(&mut self, now: Instant) -> bool {
        if !self.retry_pending {
            return false;
        }
        if self.presence() != Presence::Broken {
            self.retry_pending = false;
            return false;
        }
        if self.retry_at.is_none_or(|t| now >= t) {
            self.retry_pending = false;
            return true;
        }
        false
    }

    /// Срок отложенной попытки восстановления, пока она актуальна.
    fn retry_deadline(&self) -> Option<Instant> {
        if self.retry_pending && self.presence() == Presence::Broken {
            self.retry_at
        } else {
            None
        }
    }

    /// Отравить Pacer: больше ничего не планировать.
    pub fn poison(&mut self) {
        self.poisoned = true;
        self.due_anchor = None;
        self.redraw_at = None;
        self.bg_at = None;
        self.deferred = None;
    }

    /// Применить смену присутствия. Переход в «не рисует» сбрасывает запрошенные
    /// кадры (отложенный срок фона возвращается в `bg_at`); возврат рисует один
    /// кадр, чтобы окно не показало устаревшее содержимое. Просроченный срок
    /// фона при показе отбрасывается (его покрывает кадр показа), будущий —
    /// становится отложенным кадром.
    fn update(&mut self, now: Instant, change: impl FnOnce(&mut Self)) {
        let was = self.is_not_painting();
        change(self);
        match (was, self.is_not_painting()) {
            (false, true) => {
                self.redraw_at = None;
                self.due_anchor = None;
                if let Some(d) = self.deferred.take() {
                    self.bg_at = Some(self.bg_at.map_or(d, |t| t.min(d)));
                }
            }
            (true, false) => {
                let bg = self.bg_at.take();
                self.request(Duration::ZERO, now);
                if let Some(b) = bg.filter(|&b| b > now && !self.poisoned) {
                    self.deferred = Some(b);
                }
            }
            _ => {
                // Уже запланированный focused-кадр тоже не обходит новый
                // непредставимый background floor после потери фокуса.
                if self
                    .last_paint
                    .is_some_and(|last| last.checked_add(self.floor()).is_none())
                {
                    self.redraw_at = None;
                }
            }
        }
    }

    /// Минимальный интервал между началами кадров в текущем присутствии.
    #[must_use]
    pub fn floor(&self) -> Duration {
        match self.presence() {
            // ¾ интервала: стационарный темп держит vsync, запас не даёт
            // дрожащему пробуждению пропустить целый vblank.
            Presence::Focused if self.last_unchanged => self.refresh,
            Presence::Focused => self.refresh * 3 / 4,
            Presence::Background => self.background.max(self.refresh),
            Presence::Hidden | Presence::Broken => Duration::MAX,
        }
    }

    /// Только что завершённый проход пропущен как неизменный (не показан).
    ///
    /// Захват поверхности (ожидание vsync) такой проход не притормозил, поэтому
    /// пол следующего прохода в фокусе — полный интервал монитора (после
    /// показанного кадра остаётся ¾: темп держит vsync). Уже запланированный
    /// `end_paint` запрос подтягивается к новому полу; привязка отсчёта
    /// (`last_paint`, срок `due_anchor`) не меняется.
    pub fn note_unchanged(&mut self) {
        self.last_unchanged = true;
        if let (Some(at), Some(last)) = (self.redraw_at, self.last_paint) {
            self.redraw_at = last.checked_add(self.floor()).map(|floor| at.max(floor));
        }
    }

    /// Ожидаемая длительность кадра для `predicted_dt` egui.
    #[must_use]
    pub fn predicted_dt(&self) -> Duration {
        match self.presence() {
            Presence::Background => self.background.max(self.refresh),
            _ => self.refresh,
        }
    }

    /// Запросить кадр через `delay` (`ZERO` — как только позволит пол,
    /// `MAX` — egui простаивает, ничего не делать). Сливается с более ранним.
    pub fn request(&mut self, delay: Duration, now: Instant) {
        if self.poisoned {
            return;
        }
        // Задержка, переполняющая `Instant` (например `Duration::MAX` от egui),
        // означает «никогда», как и `MAX`.
        let Some(mut at) = now.checked_add(delay) else {
            return;
        };
        if self.is_not_painting() {
            return;
        }
        if let Some(last) = self.last_paint {
            let Some(floor) = last.checked_add(self.floor()) else {
                // Непредставимый пол — кадр пока недопустим, не ранний retry.
                self.redraw_at = None;
                return;
            };
            at = at.max(floor);
        }
        self.redraw_at = Some(self.redraw_at.map_or(at, |t| t.min(at)));
    }

    /// Абсолютный срок, выданный `wake_after`. Видимое окно получает кадр в
    /// этот момент, но не раньше пола темпа (`floor`, применяется при чтении
    /// срока, см. `deferred_due_at`); срок живёт в слоте `deferred`, поэтому при скрытии он
    /// переходит в фоновую работу, а при показе снова становится кадром.
    /// Скрытое окно кладёт срок сразу в `bg_at`. Сливается с более ранним.
    pub fn request_deadline(&mut self, at: Instant) {
        if self.poisoned {
            return;
        }
        let slot = if self.is_not_painting() {
            &mut self.bg_at
        } else {
            &mut self.deferred
        };
        *slot = Some(slot.map_or(at, |t| t.min(at)));
    }

    /// Запросить срок фоновой работы (кадр не рисуется; для скрытого окна).
    /// Наименьший промежуток между скрытыми кадрами, которые просит сам
    /// скрытый кадр (`RequestPaintWhileHidden` из `ui`): фоновый темп.
    #[must_use]
    pub fn hidden_paint_floor(&self) -> Duration {
        self.background.max(self.refresh)
    }

    pub fn request_background(&mut self, delay: Duration, now: Instant) {
        if self.poisoned {
            return;
        }
        let Some(at) = now.checked_add(delay) else {
            return;
        };
        self.bg_at = Some(self.bg_at.map_or(at, |t| t.min(at)));
    }

    /// Кадр начинается: отметить его и потребить расписание.
    ///
    /// Кадр по сроку (`take_due_slots`) привязывает отсчёт пола к сроку, а не
    /// к моменту пробуждения: иначе каждый интервал удлинялся бы на задержку
    /// пробуждения и погрешность таймера. Опоздание на пол/2 и больше —
    /// повторная привязка к `now`: иначе пробуждение чуть меньше чем на пол
    /// позже срока дало бы два кадра подряд через несколько миллисекунд (и
    /// длинная пауза не рождает пачку догоняющих кадров). Кадр без срока (прямой) привязан к `now`.
    pub fn begin_paint(&mut self, now: Instant) {
        let anchor = self
            .due_anchor
            .take()
            .filter(|&due| due <= now && now - due < self.floor() / 2);
        self.last_paint = Some(anchor.unwrap_or(now));
        self.last_unchanged = false;
        self.redraw_at = None;
        // Отложенный срок — абсолютный: уже наступивший покрывается этим
        // кадром, будущий остаётся как есть (take_due выдаёт его в свой час,
        // не раньше пола: пол применяет `deferred_due_at`).
        if self.deferred.is_some_and(|d| d <= now) {
            self.deferred = None;
        }
    }

    /// После кадра: запланировать продолжение, которое просил egui, либо
    /// темп анимации хоста (`animation` — период непрерывной анимации).
    pub fn end_paint(&mut self, egui_delay: Duration, animation: Option<Duration>, now: Instant) {
        let delay = match animation {
            Some(d) => d.min(egui_delay),
            None => egui_delay,
        };
        self.request(delay, now);
    }

    /// Цикл засыпает: `true` — рисовать сейчас (срок потребляется). Иначе спать
    /// до [`Self::deadline`] или парковаться при `None`.
    #[cfg(test)]
    pub fn take_due(&mut self, now: Instant) -> bool {
        let due = self.take_due_slots(now);
        due.redraw || due.deferred
    }

    /// Как [`Self::take_due`], но сообщает, какой слот сработал: запрос кадра
    /// (`redraw_at`) или абсолютный срок приложения (`deferred`).
    pub fn take_due_slots(&mut self, now: Instant) -> DueSlots {
        let mut due = DueSlots::default();
        let mut anchor: Option<Instant> = None;
        if let Some(t) = self.redraw_at.filter(|&t| now >= t) {
            self.redraw_at = None;
            due.redraw = true;
            anchor = Some(t);
        }
        if let Some(t) = self.deferred_due_at().filter(|&t| now >= t) {
            self.deferred = None;
            due.deferred = true;
            anchor = Some(anchor.map_or(t, |a| a.max(t)));
        }
        if anchor.is_some() {
            self.due_anchor = anchor;
        }
        due
    }

    /// Срок отложенного кадра с учётом пола темпа. Пол применяется при чтении,
    /// а не при записи: в `deferred` остаётся исходный абсолютный срок, и он
    /// без искажений переходит между `bg_at` и кадром при скрытии/показе.
    /// `checked_add`: вне отрисовки `floor()` равен `Duration::MAX`.
    fn deferred_due_at(&self) -> Option<Instant> {
        let d = self.deferred?;
        match self.last_paint {
            Some(last) => Some(d.max(last.checked_add(self.floor())?)),
            None => Some(d),
        }
    }

    /// Пора выполнить фоновую работу (срок потребляется).
    pub fn take_background_due(&mut self, now: Instant) -> bool {
        if self.bg_at.is_some_and(|t| now >= t) {
            self.bg_at = None;
            true
        } else {
            false
        }
    }

    /// Ближайший срок: кадр или фоновая работа.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        [
            self.redraw_at,
            self.deferred_due_at(),
            self.bg_at,
            self.retry_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn cfg() -> PacingConfig {
        PacingConfig::default()
    }

    fn painted(now: Instant) -> Pacer {
        let mut p = Pacer::new(&cfg());
        p.begin_paint(now);
        p
    }

    /// Число проходов за секунду виртуального времени при запросе «сразу».
    fn passes_per_second(p: &mut Pacer, t: Instant, unchanged: bool) -> usize {
        let end = t + Duration::from_secs(1);
        let mut now = t;
        let mut n = 0;
        while let Some(d) = p.deadline() {
            if d >= end {
                break;
            }
            now = d.max(now);
            assert!(p.take_due(now));
            p.begin_paint(now);
            p.end_paint(Duration::ZERO, None, now);
            if unchanged {
                p.note_unchanged();
            }
            n += 1;
        }
        n
    }

    #[test]
    fn unchanged_stream_is_capped_at_the_refresh_rate() {
        let t = Instant::now();
        let mut p = painted(t);
        p.end_paint(Duration::ZERO, None, t);
        p.note_unchanged();
        let refresh = Duration::from_micros(16_667);
        assert_eq!(p.deadline(), Some(t + refresh), "полный интервал");
        let n = passes_per_second(&mut p, t, true);
        let max = (Duration::from_secs(1).as_nanos() / refresh.as_nanos()) as usize;
        assert!(n <= max, "{n} проходов за секунду, предел {max}");
        assert!(n >= max - 1, "{n}: не медленнее монитора");
    }

    #[test]
    fn presented_stream_keeps_the_three_quarter_floor() {
        let t = Instant::now();
        let mut p = painted(t);
        p.end_paint(Duration::ZERO, None, t);
        assert_eq!(p.deadline(), Some(t + p.floor()));
        assert_eq!(p.floor(), Duration::from_micros(16_667) * 3 / 4);
        let n = passes_per_second(&mut p, t, false);
        assert!(n >= 79, "{n}");
    }

    #[test]
    fn presented_pass_after_unchanged_restores_the_floor() {
        let t = Instant::now();
        let mut p = painted(t);
        p.end_paint(Duration::ZERO, None, t);
        p.note_unchanged();
        let t2 = t + Duration::from_micros(16_667);
        assert!(p.take_due(t2));
        p.begin_paint(t2);
        p.end_paint(Duration::ZERO, None, t2);
        assert_eq!(p.deadline(), Some(t2 + p.floor()), "кадр показан: пол ¾");
    }

    #[test]
    fn unchanged_keeps_the_due_anchor() {
        let t = Instant::now();
        let mut p = painted(t);
        p.end_paint(Duration::ZERO, None, t);
        p.note_unchanged();
        let refresh = Duration::from_micros(16_667);
        // Пробуждение на 2 мс позже срока: отсчёт идёт от срока, не от now.
        let now = t + refresh + 2 * MS;
        assert!(p.take_due(now));
        p.begin_paint(now);
        p.end_paint(Duration::ZERO, None, now);
        p.note_unchanged();
        assert_eq!(p.deadline(), Some(t + refresh * 2));
    }

    #[test]
    fn unchanged_does_not_slow_other_presence() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        p.end_paint(Duration::ZERO, None, t);
        let d = p.deadline();
        p.note_unchanged();
        assert_eq!(p.deadline(), d, "фон уже не быстрее монитора");
    }

    #[test]
    fn idle_parks_with_no_deadline() {
        let t = Instant::now();
        let mut p = painted(t);
        p.end_paint(Duration::MAX, None, t);
        assert_eq!(p.deadline(), None);
        assert!(!p.take_due(t + Duration::from_secs(60)));
    }

    #[test]
    fn focused_follows_the_monitor_not_a_fixed_60() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_refresh(Duration::from_micros(6_944)); // 144 Гц
        p.end_paint(Duration::ZERO, Some(Duration::ZERO), t);
        let gap = p.deadline().unwrap() - t;
        assert!(gap < Duration::from_micros(6_944), "{gap:?}");
        assert!(gap > 4 * MS, "{gap:?}");
    }

    #[test]
    fn background_is_slower_but_never_frozen() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        p.end_paint(Duration::ZERO, Some(Duration::ZERO), t);
        assert_eq!(p.deadline(), Some(t + cfg().background_interval));
    }

    #[test]
    fn hidden_never_schedules_and_paints_once_on_show() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_minimized(true, t);
        for i in 0..100 {
            p.request(Duration::ZERO, t + i * MS);
            p.end_paint(Duration::ZERO, Some(Duration::ZERO), t + i * MS);
        }
        assert_eq!(p.deadline(), None, "no frame while minimised");
        let shown = t + Duration::from_secs(5);
        p.set_minimized(false, shown);
        assert!(p.take_due(shown));
        assert!(!p.take_due(shown), "exactly one frame");
    }

    #[test]
    fn showing_paints_even_when_nothing_was_pending() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_in_tray(true, t);
        p.set_in_tray(false, t + MS);
        assert_eq!(p.deadline(), Some(t + p.floor()));
    }

    #[test]
    fn huge_delay_is_treated_as_idle_not_now() {
        let t = Instant::now();
        let huge = Duration::MAX - 16 * MS;
        let mut p = painted(t);
        p.request(huge, t);
        assert_eq!(p.deadline(), None);

        p.set_minimized(true, t);
        p.request(huge, t);
        let shown = t + Duration::from_secs(5);
        p.set_minimized(false, shown);
        assert!(p.take_due(shown));
        assert!(!p.take_due(shown), "exactly one frame");
    }

    #[test]
    fn occluded_surface_does_not_spin() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_session_hidden(true, t);
        p.request(Duration::ZERO, t);
        assert!(!p.take_due(t + Duration::from_secs(1)));
        p.set_session_hidden(false, t + Duration::from_secs(1));
        assert_eq!(p.deadline(), Some(t + Duration::from_secs(1)));
    }

    #[test]
    fn delayed_request_is_honoured_and_merged_with_earlier_one() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request(500 * MS, t + 20 * MS);
        p.request(200 * MS, t + 20 * MS);
        assert_eq!(p.deadline(), Some(t + 220 * MS));
    }

    #[test]
    fn input_burst_is_capped_by_the_floor() {
        let t = Instant::now();
        let mut p = painted(t);
        // Мышь 1 кГц: 10 событий за кадр → один срок.
        for i in 0..10 {
            p.request(Duration::ZERO, t + i * MS / 2);
        }
        assert_eq!(p.deadline(), Some(t + p.floor()));
    }

    #[test]
    fn bogus_refresh_rates_are_ignored() {
        let mut p = Pacer::new(&cfg());
        p.set_refresh(Duration::ZERO);
        p.set_refresh(Duration::from_secs(1));
        assert_eq!(p.refresh(), Duration::from_micros(16_667));
        assert_eq!(p.floor(), Duration::from_micros(16_667) * 3 / 4);
    }

    #[test]
    fn animation_every_paces_continuous_frames() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.begin_paint(t);
        p.end_paint(Duration::MAX, Some(100 * MS), t);
        assert_eq!(p.deadline(), Some(t + 100 * MS));
    }

    #[test]
    fn background_deadline_fires_while_hidden() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.begin_paint(t);
        p.set_minimized(true, t);
        p.request_background(250 * MS, t);
        assert_eq!(p.deadline(), Some(t + 250 * MS));
        assert!(!p.take_background_due(t + 249 * MS));
        assert!(p.take_background_due(t + 250 * MS));
        assert_eq!(p.deadline(), None);
        assert!(!p.take_due(t + 250 * MS), "фон не рисует кадр");
    }

    #[test]
    fn broken_ignores_requests_until_cleared() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.begin_paint(t);
        p.set_broken(true, t);
        assert_eq!(p.presence(), Presence::Broken);
        p.request(Duration::ZERO, t);
        p.end_paint(Duration::ZERO, Some(MS), t);
        assert_eq!(p.deadline(), None);
        p.set_broken(false, t + MS);
        assert_eq!(
            p.deadline(),
            Some(t + p.floor()),
            "выход из Broken — один кадр"
        );
    }

    #[test]
    fn poisoned_never_schedules_again() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.request(Duration::ZERO, t);
        p.request_background(MS, t);
        assert!(p.deadline().is_some());
        p.poison();
        assert_eq!(p.deadline(), None);
        p.request(Duration::ZERO, t);
        p.request_background(MS, t);
        p.set_minimized(true, t);
        p.set_minimized(false, t);
        assert_eq!(p.deadline(), None);
    }

    #[test]
    fn session_lock_hides() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.set_session_hidden(true, t);
        assert!(p.is_hidden());
        p.request(Duration::ZERO, t);
        assert_eq!(p.deadline(), None);
    }

    #[test]
    fn predicted_dt_follows_presence() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.set_refresh(Duration::from_micros(6_944));
        assert_eq!(p.predicted_dt(), Duration::from_micros(6_944));
        p.set_focused(false, t);
        assert_eq!(p.predicted_dt(), Duration::from_micros(33_333));
    }

    #[test]
    fn show_drops_stale_background_deadline() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_minimized(true, t);
        p.request_background(250 * MS, t);
        let shown = t + Duration::from_secs(1);
        p.set_minimized(false, shown);
        assert_eq!(p.deadline(), Some(shown.max(t + p.floor())));
        assert!(!p.take_background_due(t + Duration::from_secs(2)));
    }

    #[test]
    fn is_broken_reports_the_flag_even_when_hidden() {
        let t = Instant::now();
        let mut p = painted(t);
        assert!(!p.is_broken());
        p.set_broken(true, t);
        p.set_minimized(true, t);
        assert_eq!(p.presence(), Presence::Hidden);
        assert!(
            p.is_broken(),
            "выход из Broken должен видеть и скрытое окно"
        );
        p.set_broken(false, t);
        assert!(!p.is_broken());
    }

    #[test]
    fn hidden_wins_over_broken() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_broken(true, t);
        p.set_minimized(true, t);
        assert_eq!(p.presence(), Presence::Hidden);
        p.set_minimized(false, t + MS);
        assert_eq!(p.presence(), Presence::Broken);
        assert_eq!(p.deadline(), None);
        p.set_broken(false, t + 2 * MS);
        assert!(p.take_due(t + Duration::from_secs(1)));
        assert!(!p.take_due(t + Duration::from_secs(1)), "ровно один кадр");
    }

    #[test]
    fn broken_to_hidden_to_visible_is_one_frame() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_broken(true, t);
        p.set_minimized(true, t);
        p.set_broken(false, t + MS);
        assert_eq!(p.presence(), Presence::Hidden);
        let shown = t + Duration::from_secs(1);
        p.set_minimized(false, shown);
        assert!(p.take_due(shown));
        assert!(!p.take_due(shown));
    }

    #[test]
    fn request_background_merges_to_earliest() {
        let t = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.request_background(500 * MS, t);
        p.request_background(200 * MS, t);
        assert_eq!(p.deadline(), Some(t + 200 * MS));
    }

    #[test]
    fn deadline_picks_earlier_of_frame_and_background() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request(100 * MS, t);
        p.request_background(300 * MS, t);
        assert_eq!(p.deadline(), Some(t + 100 * MS));
        let mut q = painted(t);
        q.request_background(50 * MS, t);
        q.request(100 * MS, t);
        assert_eq!(q.deadline(), Some(t + 50 * MS));
    }

    #[test]
    fn animation_does_not_delay_earlier_egui_request() {
        let t = Instant::now();
        let mut p = painted(t);
        p.end_paint(20 * MS, Some(100 * MS), t);
        assert_eq!(p.deadline(), Some(t + (20 * MS).max(p.floor())));
    }

    #[test]
    fn show_turns_future_background_deadline_into_frame() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_minimized(true, t);
        p.request_background(10 * Duration::from_secs(1), t);
        let shown = t + Duration::from_secs(1);
        p.set_minimized(false, shown);
        assert!(p.take_due(shown), "кадр показа");
        assert_eq!(p.deadline(), Some(t + Duration::from_secs(10)));
        assert!(!p.take_background_due(t + Duration::from_secs(20)));
        assert!(p.take_due(t + Duration::from_secs(10)));
        assert!(!p.take_due(t + Duration::from_secs(10)));
    }

    #[test]
    fn visible_wake_after_survives_hide() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request_deadline(t + 500 * MS);
        p.set_minimized(true, t + 100 * MS);
        assert!(!p.take_due(t + Duration::from_secs(1)));
        assert_eq!(p.deadline(), Some(t + 500 * MS));
        assert!(!p.take_background_due(t + 499 * MS));
        assert!(p.take_background_due(t + 500 * MS));
    }

    #[test]
    fn visible_wake_after_fires_a_frame_at_its_time() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request_deadline(t + 100 * MS);
        p.begin_paint(t + 50 * MS);
        assert_eq!(p.deadline(), Some(t + 100 * MS));
        assert!(!p.take_due(t + 99 * MS));
        assert!(p.take_due(t + 100 * MS));
        assert!(!p.take_due(t + 100 * MS));
    }

    #[test]
    fn request_deadline_merges_earliest_and_respects_poison_and_hidden() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request_deadline(t + 300 * MS);
        p.request_deadline(t + 200 * MS);
        p.request_deadline(t + 400 * MS);
        assert_eq!(p.deadline(), Some(t + 200 * MS));
        let mut h = painted(t);
        h.set_minimized(true, t);
        h.request_deadline(t + 50 * MS);
        assert!(!h.take_due(t + MS * 60));
        assert!(h.take_background_due(t + 50 * MS));
        let mut x = painted(t);
        x.poison();
        x.request_deadline(t + MS);
        assert_eq!(x.deadline(), None);
    }

    #[test]
    fn painting_drops_a_covered_deferred_deadline() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request_deadline(t + 5 * MS);
        p.begin_paint(t + 5 * MS);
        assert_eq!(p.deadline(), None);
    }

    /// Кадров за секунду при `wake_after(1 мс)` на каждом шаге.
    fn frames_with_1ms_deadlines(mut p: Pacer, t: Instant) -> u64 {
        let mut frames = 0;
        for i in 1..=1000u32 {
            let now = t + i * MS;
            p.request_deadline(now + MS);
            if p.take_due(now) {
                p.begin_paint(now);
                frames += 1;
            }
        }
        frames
    }

    #[test]
    fn deferred_deadline_obeys_focused_floor() {
        let t = Instant::now();
        let p = painted(t);
        let max = Duration::from_secs(1).as_nanos() / p.floor().as_nanos() + 1;
        let n = frames_with_1ms_deadlines(p, t);
        assert!(u128::from(n) <= max, "{n} > {max}");
    }

    #[test]
    fn deferred_deadline_obeys_background_floor() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        let max = Duration::from_secs(1).as_nanos() / p.floor().as_nanos() + 1;
        let n = frames_with_1ms_deadlines(p, t);
        assert!(u128::from(n) <= max, "{n} > {max}");
    }

    #[test]
    fn deferred_deadline_is_reported_at_the_floor() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request_deadline(t + MS);
        assert_eq!(p.deadline(), Some(t + p.floor()));
        assert!(!p.take_due(t + MS));
        assert!(p.take_due(t + p.floor()));
    }

    #[test]
    fn recovery_backoff_doubles_to_the_cap_and_resets() {
        let t0 = Instant::now();
        let mut p = Pacer::new(&cfg());
        p.set_broken(true, t0);
        let mut gaps = Vec::new();
        for _ in 0..8 {
            let at = p.retry_at.unwrap_or(t0);
            assert!(p.note_wake_broken(at), "в срок попытка разрешена");
            p.begin_recovery(at);
            gaps.push(p.retry_at.unwrap() - at);
        }
        let s = Duration::from_secs;
        assert_eq!(gaps, [s(1), s(2), s(4), s(8), s(16), s(30), s(30), s(30)]);
        p.reset_recovery();
        assert!(p.note_wake_broken(t0), "после успеха снова сразу");
        p.begin_recovery(t0);
        assert_eq!(p.retry_at, Some(t0 + s(1)));
    }

    #[test]
    fn recovery_does_not_apply_when_not_broken_presence() {
        let t0 = Instant::now();
        let mut p = Pacer::new(&cfg());
        assert!(!p.note_wake_broken(t0), "Focused");
        p.set_broken(true, t0);
        p.set_minimized(true, t0);
        assert!(!p.note_wake_broken(t0), "Hidden поверх Broken");
    }

    #[test]
    fn background_deadline_fires_in_broken_too() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_minimized(true, t);
        p.request_background(250 * MS, t);
        p.set_broken(true, t);
        p.set_minimized(false, t + MS);
        assert!(p.is_not_painting());
        assert!(p.take_background_due(t + 250 * MS));
        assert_eq!(p.deadline(), None);
    }

    /// Виртуальный цикл: egui просит кадр без задержки после каждого кадра,
    /// каждое пробуждение приходит на `late` позже срока. Возвращает моменты
    /// начала кадров за `span`.
    fn run_late_wakes(p: &mut Pacer, t: Instant, late: Duration, span: Duration) -> Vec<Instant> {
        let mut paints = Vec::new();
        let end = t + span;
        let mut now = t;
        p.begin_paint(now);
        p.end_paint(Duration::ZERO, None, now);
        while let Some(due) = p.deadline() {
            now = due + late;
            if now > end {
                break;
            }
            if p.take_due(now) {
                p.begin_paint(now);
                paints.push(now);
                p.end_paint(Duration::ZERO, None, now);
            }
        }
        paints
    }

    #[test]
    fn background_cadence_does_not_drift_by_wake_latency() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        let floor = p.floor();
        let late = 4 * MS;
        let paints = run_late_wakes(&mut p, t, late, Duration::from_secs(1));
        // 30 кадров в секунду (интервал 33,333 мс), а не ~26.8 при дрейфе.
        let n = paints.len() as i64;
        assert!((n - 30).abs() <= 1, "{n} кадров за секунду");
        for w in paints.windows(2) {
            assert!(w[1] - w[0] >= floor - late, "{:?}", w[1] - w[0]);
        }
    }

    #[test]
    fn long_stall_reanchors_without_a_catch_up_burst() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        let floor = p.floor();
        p.end_paint(Duration::ZERO, None, t);
        // Срок наступил, но цикл проснулся лишь через 200 мс.
        let stalled = t + floor + 200 * MS;
        assert!(p.take_due(stalled));
        p.begin_paint(stalled);
        p.end_paint(Duration::ZERO, None, stalled);
        assert!(!p.take_due(stalled + MS), "пачки догоняющих кадров нет");
        assert_eq!(p.deadline(), Some(stalled + floor), "привязка к now");
    }

    #[test]
    fn very_late_wake_does_not_produce_two_close_paints() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        let floor = p.floor();
        p.end_paint(Duration::ZERO, None, t);
        // Пробуждение на 0,9 пола позже срока.
        let now = t + floor + floor * 9 / 10;
        assert!(p.take_due(now));
        p.begin_paint(now);
        p.end_paint(Duration::ZERO, None, now);
        let next = p.deadline().unwrap();
        assert!(next - now >= floor / 2, "{:?}", next - now);
    }

    #[test]
    fn wake_just_under_half_floor_late_keeps_the_anchor() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        let floor = p.floor();
        p.end_paint(Duration::ZERO, None, t);
        // Срок = t + floor; пробуждение на floor/2 - 1 мс позже срока.
        let due = t + floor;
        let now = due + floor / 2 - MS;
        assert!(p.take_due(now));
        p.begin_paint(now);
        p.end_paint(Duration::ZERO, None, now);
        assert_eq!(
            p.deadline(),
            Some(due + floor),
            "привязка к сроку сохранена"
        );
        let next = p.deadline().unwrap();
        assert!(next - now >= floor / 2, "{:?}", next - now);
    }

    #[test]
    fn direct_paint_anchors_at_now() {
        let t = Instant::now();
        let mut p = painted(t);
        p.set_focused(false, t);
        p.begin_paint(t + 10 * MS);
        p.end_paint(Duration::ZERO, None, t + 10 * MS);
        assert_eq!(p.deadline(), Some(t + 10 * MS + p.floor()));
    }

    #[test]
    fn focused_cadence_also_follows_the_schedule() {
        let t = Instant::now();
        let mut p = painted(t);
        let floor = p.floor();
        let paints = run_late_wakes(&mut p, t, 2 * MS, Duration::from_secs(1));
        let n = paints.len() as i64;
        let expected = (Duration::from_secs(1).as_nanos() / floor.as_nanos()) as i64;
        assert!((n - expected).abs() <= 1, "{n} против {expected}");
    }

    #[test]
    fn take_due_slots_tells_deadline_from_request() {
        let t = Instant::now();
        let mut p = painted(t);
        p.request_deadline(t + 100 * MS);
        p.request(Duration::from_secs(5), t);
        let due = p.take_due_slots(t + 100 * MS);
        assert_eq!(
            due,
            DueSlots {
                redraw: false,
                deferred: true
            }
        );
        let due = p.take_due_slots(t + Duration::from_secs(6));
        assert_eq!(
            due,
            DueSlots {
                redraw: true,
                deferred: false
            }
        );
    }
}
