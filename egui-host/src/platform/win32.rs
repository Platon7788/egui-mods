//! Win32: атрибуты DWM, закрытие окна, уведомления сеанса и дисплея,
//! распознавание сообщений для msg-хука winit.
//!
//! Единственный модуль крейта с `unsafe`. Тип дескриптора наружу — `isize`
//! (`raw-window-handle` отдаёт `NonZeroIsize`); в `HWND` (`*mut c_void` в
//! windows-sys 0.61) он превращается только внутри этого файла.
#![allow(unsafe_code)]

use std::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    UnregisterPowerSettingNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_POWERSETTINGCHANGE, PostMessageW, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};
use windows_sys::core::{BOOL, GUID};

use crate::config::ChromeConfig;

/// Системное событие, распознанное в msg-хуке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SysEvent {
    SessionLocked,
    SessionUnlocked,
    DisplayOff,
    DisplayOn,
    DisplayChanged,
}

fn to_hwnd(hwnd: isize) -> HWND {
    hwnd as HWND
}

/// Дескриптор окна winit как `isize`; `None`, если дескриптор не Win32.
pub(crate) fn hwnd_of(window: &winit::window::Window) -> Option<isize> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Применяет атрибуты DWM. Ошибки HRESULT только логируются: отсутствие тени
/// или скругления — косметика, не поломка окна.
pub(crate) fn apply_dwm(hwnd: isize, chrome: &ChromeConfig, transparent: bool) {
    let hwnd = to_hwnd(hwnd);
    if chrome.shadow && !transparent {
        // Поля -1 = «стеклянный лист»: без расширенной рамки у окна без
        // декораций нет системной тени.
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        // SAFETY: `margins` живёт до конца вызова; `hwnd` — дескриптор окна
        // вызывающего (неверный дескриптор даст HRESULT, а не UB).
        let hr = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) };
        if hr < 0 {
            tracing::debug!(hr, "DwmExtendFrameIntoClientArea не удалось");
        }
    }
    if chrome.dark_mode {
        let dark: BOOL = 1;
        set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark, "DarkMode");
    }
    if chrome.round_corners {
        let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        set_attribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref,
            "CornerPreference",
        );
    }
}

fn set_attribute<T>(hwnd: HWND, attribute: i32, value: &T, name: &str) {
    // SAFETY: указатель и размер описывают `*value`, живущий весь вызов;
    // тип значения соответствует документации атрибута (BOOL / DWORD).
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            std::ptr::from_ref(value).cast::<c_void>(),
            size_of::<T>() as u32,
        )
    };
    if hr < 0 {
        tracing::debug!(hr, name, "DwmSetWindowAttribute не удалось");
    }
}

/// Просит окно закрыться штатно (`WM_CLOSE`), как крестик в заголовке.
pub(crate) fn close_self(hwnd: isize) {
    // SAFETY: `PostMessageW` потокобезопасна и принимает любой дескриптор;
    // неверный даст ошибку, а не UB. Указателей нет.
    let ok = unsafe { PostMessageW(to_hwnd(hwnd), WM_CLOSE, 0, 0) };
    if ok == 0 {
        tracing::debug!("PostMessageW(WM_CLOSE) не удалось");
    }
}

/// Подписки на уведомления сеанса и состояния дисплея; `Drop` отписывает.
/// Держать живой, пока окно существует.
#[derive(Debug)]
pub(crate) struct Notifications {
    hwnd: isize,
    session: bool,
    power: HPOWERNOTIFY,
}

/// Подписывает окно на `WM_WTSSESSION_CHANGE` и на смену состояния дисплея
/// (`WM_POWERBROADCAST`). Сбой подписки логируется и допускается.
pub(crate) fn register_notifications(hwnd: isize) -> Notifications {
    // SAFETY: только FFI-вызов с дескриптором окна и флагом; без указателей.
    let session =
        unsafe { WTSRegisterSessionNotification(to_hwnd(hwnd), NOTIFY_FOR_THIS_SESSION) } != 0;
    if !session {
        tracing::warn!("WTSRegisterSessionNotification не удалось");
    }
    // SAFETY: `GUID_CONSOLE_DISPLAY_STATE` — константа, живущая весь вызов;
    // с DEVICE_NOTIFY_WINDOW_HANDLE получатель — HWND (передан как HANDLE).
    let power = unsafe {
        RegisterPowerSettingNotification(
            to_hwnd(hwnd),
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    };
    if power == 0 {
        tracing::warn!("RegisterPowerSettingNotification не удалось");
    }
    Notifications {
        hwnd,
        session,
        power,
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        if self.session {
            // SAFETY: отписка того же окна, что подписывали; сбой безвреден.
            unsafe { WTSUnRegisterSessionNotification(to_hwnd(self.hwnd)) };
        }
        if self.power != 0 {
            // SAFETY: `power` получен из `RegisterPowerSettingNotification`
            // и ещё не освобождён (отписка только здесь, один раз).
            unsafe { UnregisterPowerSettingNotification(self.power) };
        }
    }
}

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

/// Распознаёт сообщения сеанса и смены разрешения. Чистая функция; питание
/// (`WM_POWERBROADCAST`) требует разыменования `lparam` — см. `classify_power`.
pub(crate) fn classify(msg: u32, wparam: usize, _lparam: isize) -> Option<SysEvent> {
    match msg {
        WM_WTSSESSION_CHANGE => match wparam as u32 {
            WTS_SESSION_LOCK => Some(SysEvent::SessionLocked),
            WTS_SESSION_UNLOCK => Some(SysEvent::SessionUnlocked),
            _ => None,
        },
        WM_DISPLAYCHANGE => Some(SysEvent::DisplayChanged),
        _ => None,
    }
}

/// Распознаёт `WM_POWERBROADCAST`/`PBT_POWERSETTINGCHANGE` для
/// `GUID_CONSOLE_DISPLAY_STATE`: 0 — выкл., 1 и 2 (затемнён) — вкл.
///
/// # Safety
/// `lparam` должен быть адресом валидной `POWERBROADCAST_SETTING` с
/// `DataLength` байтами данных (контракт Win32 для этого сообщения) либо 0.
unsafe fn classify_power(wparam: usize, lparam: isize) -> Option<SysEvent> {
    if wparam as u32 != PBT_POWERSETTINGCHANGE || lparam == 0 {
        return None;
    }
    let setting = lparam as *const POWERBROADCAST_SETTING;
    // SAFETY: по контракту функции указатель валиден; читаем поля через
    // `addr_of!`, не создавая ссылку на массив длины 1 (данных может быть
    // больше, чем объявлено).
    let (guid, len, first) = unsafe {
        (
            std::ptr::addr_of!((*setting).PowerSetting).read_unaligned(),
            std::ptr::addr_of!((*setting).DataLength).read_unaligned(),
            std::ptr::addr_of!((*setting).Data).cast::<u8>().read(),
        )
    };
    if !guid_eq(&guid, &GUID_CONSOLE_DISPLAY_STATE) || len == 0 {
        return None;
    }
    match first {
        0 => Some(SysEvent::DisplayOff),
        1 | 2 => Some(SysEvent::DisplayOn),
        _ => None,
    }
}

/// Для `EventLoopBuilder::with_msg_hook` winit 0.30 (`FnMut(*const c_void) ->
/// bool`): `msg` указывает на `MSG`. Сообщение не потребляется — вызывающий
/// возвращает `false`. Нулевой указатель даёт `None`.
///
/// Функция безопасна по сигнатуре, потому что `unsafe` запрещён вне этого
/// файла; вызывать её можно только с указателем, полученным от winit.
pub(crate) fn classify_raw(msg: *const c_void) -> Option<SysEvent> {
    if msg.is_null() {
        return None;
    }
    // SAFETY: winit передаёт в хук указатель на живой `MSG` на время вызова;
    // читаем поля копированием.
    let (message, wparam, lparam) = unsafe {
        let m = msg.cast::<MSG>();
        ((*m).message, (*m).wParam, (*m).lParam)
    };
    if message == WM_POWERBROADCAST {
        // SAFETY: для WM_POWERBROADCAST/PBT_POWERSETTINGCHANGE `lParam` —
        // указатель на `POWERBROADCAST_SETTING` (контракт Win32).
        return unsafe { classify_power(wparam, lparam) };
    }
    classify(message, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Буфер с реальной `POWERBROADCAST_SETTING` и 4 байтами данных.
    #[repr(C)]
    struct PowerBuf {
        setting: POWERBROADCAST_SETTING,
        _extra: [u8; 3],
    }

    fn power_buf(guid: GUID, state: u32) -> PowerBuf {
        let b = state.to_le_bytes();
        PowerBuf {
            setting: POWERBROADCAST_SETTING {
                PowerSetting: guid,
                DataLength: 4,
                Data: [b[0]],
            },
            _extra: [b[1], b[2], b[3]],
        }
    }

    fn msg(message: u32, wparam: usize, lparam: isize) -> MSG {
        MSG {
            message,
            wParam: wparam,
            lParam: lparam,
            ..MSG::default()
        }
    }

    fn raw(m: &MSG) -> Option<SysEvent> {
        classify_raw(std::ptr::from_ref(m).cast())
    }

    #[test]
    fn session_messages() {
        assert_eq!(
            classify(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0),
            Some(SysEvent::SessionLocked)
        );
        assert_eq!(
            classify(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize, 0),
            Some(SysEvent::SessionUnlocked)
        );
        assert_eq!(classify(WM_WTSSESSION_CHANGE, 1, 0), None);
        assert_eq!(
            classify(WM_DISPLAYCHANGE, 0, 0),
            Some(SysEvent::DisplayChanged)
        );
        assert_eq!(classify(0x0200, 0, 0), None);
    }

    #[test]
    fn raw_session_and_unrelated() {
        assert_eq!(
            raw(&msg(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0)),
            Some(SysEvent::SessionLocked)
        );
        assert_eq!(
            raw(&msg(WM_DISPLAYCHANGE, 0, 0)),
            Some(SysEvent::DisplayChanged)
        );
        assert_eq!(raw(&msg(0x0200, 0, 0)), None);
        assert_eq!(classify_raw(std::ptr::null()), None);
    }

    #[test]
    fn power_states() {
        for (state, want) in [
            (0, Some(SysEvent::DisplayOff)),
            (1, Some(SysEvent::DisplayOn)),
            (2, Some(SysEvent::DisplayOn)),
            (7, None),
        ] {
            let buf = power_buf(GUID_CONSOLE_DISPLAY_STATE, state);
            let m = msg(
                WM_POWERBROADCAST,
                PBT_POWERSETTINGCHANGE as usize,
                std::ptr::from_ref(&buf) as isize,
            );
            assert_eq!(raw(&m), want, "state {state}");
        }
    }

    #[test]
    fn power_foreign_guid_and_other_wparam() {
        let other = GUID {
            data1: 1,
            ..GUID_CONSOLE_DISPLAY_STATE
        };
        let buf = power_buf(other, 0);
        let m = msg(
            WM_POWERBROADCAST,
            PBT_POWERSETTINGCHANGE as usize,
            std::ptr::from_ref(&buf) as isize,
        );
        assert_eq!(raw(&m), None);

        let buf = power_buf(GUID_CONSOLE_DISPLAY_STATE, 0);
        let m = msg(WM_POWERBROADCAST, 0x0004, std::ptr::from_ref(&buf) as isize);
        assert_eq!(raw(&m), None);
        let m = msg(WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE as usize, 0);
        assert_eq!(raw(&m), None);
    }
}
