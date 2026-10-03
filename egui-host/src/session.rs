//! Состояние сеанса «скрыт ли он»: блокировка и выключенный дисплей. Чистая
//! логика без Win32 (запросы к системе приходят аргументами), поэтому
//! проверяется модульными тестами.

use crate::platform::win32::SysEvent;

/// Что хост знает о сеансе: заблокирован ли он, выключен ли дисплей консоли.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionState {
    locked: bool,
    display_off: bool,
}

impl SessionState {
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
