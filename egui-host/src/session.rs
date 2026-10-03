//! Состояние сеанса «скрыт ли он»: блокировка и выключенный дисплей. Чистая
//! логика без Win32 (запросы к системе приходят аргументами), поэтому
//! проверяется модульными тестами.

use crate::platform::win32::SysEvent;

use std::time::{Duration, Instant};

/// Решение ограничителя сверок с системой.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recheck {
    /// Сверять сейчас.
    Run,
    /// Рано: попросить фоновый срок через это время (один раз на окно).
    Defer(Duration),
    /// Рано, срок уже запрошен.
    Skip,
}

/// Ограничитель частоты сверок: не чаще раза за интервал, без таймеров.
/// Решение принимается на приходящем событии; пропущенная сверка оставляет
/// один фоновый срок, чтобы единичное событие не оставило ложное скрытие.
#[derive(Debug, Default)]
pub(crate) struct RecheckGate {
    last: Option<Instant>,
    deferred: bool,
}

impl RecheckGate {
    pub fn poll(&mut self, now: Instant, interval: Duration) -> Recheck {
        let next = self.last.and_then(|l| l.checked_add(interval));
        match next {
            Some(t) if now < t => {
                if self.deferred {
                    Recheck::Skip
                } else {
                    self.deferred = true;
                    Recheck::Defer(t - now)
                }
            }
            _ => {
                self.last = Some(now);
                self.deferred = false;
                Recheck::Run
            }
        }
    }
}

/// Что хост знает о сеансе: заблокирован ли он, выключен ли дисплей консоли.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionState {
    locked: bool,
    display_off: bool,
}

impl SessionState {
    /// Нужен ли запрос блокировки к системе: только если блокировка
    /// предполагается (дисплей консоли запросом не проверить, `reconcile` его
    /// не снимет).
    pub fn needs_lock_query(&self) -> bool {
        self.locked
    }

    /// Скрыт ли сеанс (блокировка или выключенный дисплей).
    pub fn hidden(&self) -> bool {
        self.locked || self.display_off
    }

    /// Учитывает системное событие. `display_applies` — относится ли дисплей
    /// консоли к этому процессу (`win32::display_state_applies`): в удалённом
    /// сеансе уведомления о дисплее консоли игнорируются.
    pub fn apply(&mut self, ev: SysEvent, display_applies: bool) {
        match ev {
            SysEvent::SessionLocked => self.locked = true,
            SysEvent::SessionUnlocked => self.locked = false,
            // Новое подключение: прежнее состояние дисплея устарело (если
            // консоль всё же погашена, придёт новое уведомление).
            SysEvent::SessionConnected => self.display_off = false,
            SysEvent::DisplayOff => self.display_off = display_applies,
            SysEvent::DisplayOn => self.display_off = false,
            SysEvent::DisplayChanged => {}
        }
    }

    /// Сверка с системой на пришедшем пробуждении, пока сеанс считается
    /// скрытым. `display_applies` — актуальный ответ `display_state_applies`;
    /// `locked_now` — ответ `session_locked` (`None`: запрос не удался).
    /// Дисплей консоли напрямую не опрашивается: пока он применим, верим
    /// уведомлению. `true` — `hidden()` изменилось.
    pub fn reconcile(&mut self, display_applies: bool, locked_now: Option<bool>) -> bool {
        let was = self.hidden();
        if !display_applies {
            self.display_off = false;
        }
        if let Some(l) = locked_now {
            self.locked = l;
        }
        self.hidden() != was
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::win32::SysEvent;

    #[test]
    fn lock_query_only_when_a_lock_is_believed() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff, true);
        assert!(!s.needs_lock_query(), "дисплей консоли запросом не снять");
        s.apply(SysEvent::SessionLocked, true);
        assert!(s.needs_lock_query());
    }

    #[test]
    fn recheck_gate_limits_a_wake_storm_and_defers_once() {
        use std::time::{Duration, Instant};
        let ms = Duration::from_millis(1);
        let t0 = Instant::now();
        let limit = Duration::from_secs(1);
        let mut gate = RecheckGate::default();
        let (mut runs, mut defers) = (Vec::new(), Vec::new());
        // Источник 1 кГц, 5 с виртуального времени.
        for i in 0..=5000u32 {
            let now = t0 + i * ms;
            match gate.poll(now, limit) {
                Recheck::Run => runs.push(i),
                Recheck::Defer(d) => defers.push((i, d)),
                Recheck::Skip => {}
            }
        }
        assert_eq!(
            runs,
            [0, 1000, 2000, 3000, 4000, 5000],
            "не чаще раза в секунду"
        );
        assert_eq!(defers.len(), 5, "одно отложенное пробуждение на окно");
        assert_eq!(defers[0], (1, 999 * ms), "срок — остаток окна");
    }

    #[test]
    fn recheck_gate_allows_the_first_check_at_once() {
        use std::time::{Duration, Instant};
        let mut gate = RecheckGate::default();
        assert_eq!(
            gate.poll(Instant::now(), Duration::from_secs(1)),
            Recheck::Run
        );
    }

    #[test]
    fn remote_session_ignores_display_state() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff, false);
        assert!(!s.hidden(), "в RDP/чужом сеансе дисплей консоли не в счёт");
    }

    #[test]
    fn console_session_follows_display_state() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff, true);
        assert!(s.hidden());
        s.apply(SysEvent::DisplayOn, true);
        assert!(!s.hidden());
    }

    #[test]
    fn lock_applies_in_any_session() {
        let mut s = SessionState::default();
        s.apply(SysEvent::SessionLocked, false);
        assert!(s.hidden());
        s.apply(SysEvent::SessionUnlocked, false);
        assert!(!s.hidden());
    }

    #[test]
    fn reconnect_forgets_a_stale_display_off_but_not_the_lock() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff, true);
        s.apply(SysEvent::SessionLocked, true);
        s.apply(SysEvent::SessionConnected, true);
        assert!(s.hidden(), "блокировка остаётся");
        s.apply(SysEvent::SessionUnlocked, true);
        assert!(
            !s.hidden(),
            "дисплей после переподключения считается включённым"
        );
    }

    #[test]
    fn reconcile_clears_display_off_when_it_no_longer_applies() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff, true);
        assert!(s.reconcile(false, None), "изменилось");
        assert!(!s.hidden());
    }

    #[test]
    fn reconcile_trusts_the_live_lock_state() {
        let mut s = SessionState::default();
        s.apply(SysEvent::SessionLocked, true);
        assert!(!s.reconcile(true, Some(true)), "блокировка подтверждена");
        assert!(s.hidden());
        assert!(!s.reconcile(true, None), "запрос не удался — не трогаем");
        assert!(s.hidden());
        assert!(
            s.reconcile(true, Some(false)),
            "пропущенный Unlock исправлен"
        );
        assert!(!s.hidden());
    }

    #[test]
    fn reconcile_keeps_a_real_console_display_off() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff, true);
        assert!(
            !s.reconcile(true, Some(false)),
            "дисплей консоли не проверить"
        );
        assert!(s.hidden());
    }

    #[test]
    fn reconcile_reports_only_changes_of_hidden() {
        let mut s = SessionState::default();
        s.apply(SysEvent::SessionLocked, true);
        s.apply(SysEvent::DisplayOff, true);
        // Дисплей перестал считаться, но блокировка держит скрытие.
        assert!(!s.reconcile(false, Some(true)));
        assert!(s.hidden());
    }
}
