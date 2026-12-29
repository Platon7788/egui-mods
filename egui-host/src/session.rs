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

/// Что хост знает о сеансе: заблокирован ли он, выключен ли его дисплей
/// (`GUID_SESSION_DISPLAY_STATUS`: уже про сеанс процесса, поэтому поправка на
/// консоль/RDP не нужна).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionState {
    locked: bool,
    display_off: bool,
}

impl SessionState {
    /// Нужен ли запрос блокировки к системе: только если блокировка
    /// предполагается (дисплей сеанса запросом не проверить, `reconcile` его
    /// не снимет).
    pub fn needs_lock_query(&self) -> bool {
        self.locked
    }

    /// Скрыт ли сеанс (блокировка или выключенный дисплей).
    pub fn hidden(&self) -> bool {
        self.locked || self.display_off
    }

    /// Учитывает системное событие.
    pub fn apply(&mut self, ev: SysEvent) {
        match ev {
            SysEvent::SessionLocked => self.locked = true,
            SysEvent::SessionUnlocked => self.locked = false,
            // Новое подключение: прежнее состояние дисплея устарело (если
            // дисплей сеанса всё же погашен, придёт новое уведомление).
            SysEvent::SessionConnected => self.display_off = false,
            SysEvent::DisplayOff => self.display_off = true,
            SysEvent::DisplayOn => self.display_off = false,
            // Тома сеанс не затрагивают (их разбирает хост).
            SysEvent::DisplayChanged
            | SysEvent::Volume(_)
            | SysEvent::ModalLoop
            | SysEvent::ModalTick
            | SysEvent::SessionEnding => {}
        }
    }

    /// Сверка с системой на пришедшем пробуждении, пока сеанс считается
    /// скрытым. `locked_now` — ответ `session_locked` (`None`: запрос не
    /// удался). Дисплей сеанса напрямую не опрашивается: верим уведомлению.
    /// `true` — `hidden()` изменилось.
    pub fn reconcile(&mut self, locked_now: Option<bool>) -> bool {
        let was = self.hidden();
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
        s.apply(SysEvent::DisplayOff);
        assert!(!s.needs_lock_query(), "дисплей сеанса запросом не снять");
        s.apply(SysEvent::SessionLocked);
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
    fn session_follows_display_status() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff);
        assert!(s.hidden());
        s.apply(SysEvent::DisplayOn);
        assert!(!s.hidden());
    }

    #[test]
    fn lock_applies_in_any_session() {
        let mut s = SessionState::default();
        s.apply(SysEvent::SessionLocked);
        assert!(s.hidden());
        s.apply(SysEvent::SessionUnlocked);
        assert!(!s.hidden());
    }

    #[test]
    fn reconnect_forgets_a_stale_display_off_but_not_the_lock() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff);
        s.apply(SysEvent::SessionLocked);
        s.apply(SysEvent::SessionConnected);
        assert!(s.hidden(), "блокировка остаётся");
        s.apply(SysEvent::SessionUnlocked);
        assert!(
            !s.hidden(),
            "дисплей после переподключения считается включённым"
        );
    }

    #[test]
    fn reconcile_trusts_the_live_lock_state() {
        let mut s = SessionState::default();
        s.apply(SysEvent::SessionLocked);
        assert!(!s.reconcile(Some(true)), "блокировка подтверждена");
        assert!(s.hidden());
        assert!(!s.reconcile(None), "запрос не удался — не трогаем");
        assert!(s.hidden());
        assert!(s.reconcile(Some(false)), "пропущенный Unlock исправлен");
        assert!(!s.hidden());
    }

    #[test]
    fn reconcile_keeps_a_real_display_off() {
        let mut s = SessionState::default();
        s.apply(SysEvent::DisplayOff);
        assert!(!s.reconcile(Some(false)), "дисплей сеанса не проверить");
        assert!(s.hidden());
    }

    #[test]
    fn reconcile_reports_only_changes_of_hidden() {
        let mut s = SessionState::default();
        s.apply(SysEvent::SessionLocked);
        s.apply(SysEvent::DisplayOff);
        // Подтверждённая блокировка и выключенный дисплей держат скрытие вместе.
        assert!(!s.reconcile(Some(true)));
        assert!(s.hidden());
    }
}
