//! Win32: атрибуты DWM, закрытие окна, подписка на события сеанса и дисплея
//! через сабкласс окна. `with_msg_hook` winit не подходит: он видит только
//! поставленные в очередь сообщения, а `WM_DISPLAYCHANGE` и
//! `WM_POWERBROADCAST` отправляются прямо в оконную процедуру.
//!
//! Единственный модуль крейта с `unsafe`. Тип дескриптора наружу — `isize`
//! (`raw-window-handle` отдаёт `NonZeroIsize`); в `HWND` (`*mut c_void` в
//! windows-sys 0.61) он превращается только внутри этого файла.
#![allow(unsafe_code)]

use std::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    UnregisterPowerSettingNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
    WTS_SESSIONSTATE_LOCK, WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSGetActiveConsoleSessionId,
    WTSINFOEXW, WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
    WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, GetSystemMetrics, PBT_POWERSETTINGCHANGE, PostMessageW,
    SM_REMOTESESSION, WM_CLOSE, WM_DISPLAYCHANGE, WM_NCDESTROY, WM_POWERBROADCAST,
    WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};
use windows_sys::core::GUID;

use crate::config::ChromeConfig;

/// Системное событие, распознанное в сабклассе окна.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SysEvent {
    SessionLocked,
    SessionUnlocked,
    /// Сеанс подключён к консоли или удалённо (`WTS_CONSOLE_CONNECT`,
    /// `WTS_REMOTE_CONNECT`): прежнее состояние дисплея устарело.
    SessionConnected,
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

/// Применяет атрибуты DWM (на Win10 до 20H1 тёмный режим — атрибут 19, здесь
/// он просто не применится, с записью в `debug!`). Ошибки HRESULT только логируются: отсутствие тени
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
        let dark: i32 = 1;
        set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark, "DarkMode");
    }
    if chrome.round_corners {
        let pref: i32 = DWMWCP_ROUND;
        set_attribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref,
            "CornerPreference",
        );
    }
}

fn set_attribute(hwnd: HWND, attribute: i32, value: &i32, name: &str) {
    // SAFETY: указатель и размер описывают `*value`, живущий весь вызов;
    // тип значения соответствует документации атрибута (BOOL / DWORD).
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            std::ptr::from_ref(value).cast::<c_void>(),
            size_of::<i32>() as u32,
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

type Sink = Box<dyn Fn(SysEvent)>;

/// Подписка окна на события сеанса и дисплея; `Drop` отписывает.
///
/// Контракт: держать, пока существует окно, и уничтожать **до** окна winit
/// на потоке окна (`RemoveWindowSubclass` работает только на потоке окна).
/// Если окно всё же уничтожено раньше, процедура уже сняла себя на
/// `WM_NCDESTROY`, и освобождение приёмника остаётся безопасным.
pub(crate) struct SysWatch {
    hwnd: isize,
    session: bool,
    power: HPOWERNOTIFY,
    /// `Box<Sink>`, превращённый в сырой указатель; принадлежит охраннику,
    /// освобождается в `Drop` после снятия сабкласса.
    sink: *mut Sink,
}

impl std::fmt::Debug for SysWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SysWatch")
            .field("hwnd", &self.hwnd)
            .finish_non_exhaustive()
    }
}

/// Подписывает окно на `WM_WTSSESSION_CHANGE` и состояние дисплея, ставит
/// сабкласс и вызывает `sink` для каждого распознанного события. Сбой любой
/// подписки логируется и допускается.
///
/// `sink` вызывается повторно-входимо внутри диспетчеризации winit (из
/// оконной процедуры): он обязан лишь записать состояние и запросить
/// пробуждение (очередь + событие), но не обращаться к `ApplicationHandler`.
/// Приёмник не должен паниковать (паника не может пройти через `extern "system"`
/// и иначе уронила бы процесс; она перехватывается и логируется) и не должен
/// держать блокировку поверх вызовов окна.
///
/// Вызывать только на потоке окна (как и `Drop`). Идентификатор сабкласса —
/// адрес приёмника, поэтому несколько подписок независимы.
pub(crate) fn install(hwnd: isize, sink: Box<dyn Fn(SysEvent)>) -> SysWatch {
    let h = to_hwnd(hwnd);
    // SAFETY: только FFI-вызов с дескриптором окна и флагом; без указателей.
    let session = unsafe { WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) } != 0;
    if !session {
        tracing::warn!("WTSRegisterSessionNotification не удалось");
    }
    // SAFETY: `GUID_CONSOLE_DISPLAY_STATE` — константа, живущая весь вызов;
    // с DEVICE_NOTIFY_WINDOW_HANDLE получатель — HWND (передан как HANDLE).
    let power = unsafe {
        RegisterPowerSettingNotification(
            h,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    };
    if power == 0 {
        tracing::warn!("RegisterPowerSettingNotification не удалось");
    }
    let sink = Box::into_raw(Box::new(sink));
    // SAFETY: `subclass_proc` имеет требуемую сигнатуру; `sink` — валидный
    // указатель, который охранник освободит только после `RemoveWindowSubclass`
    // (или после `WM_NCDESTROY`, когда процедура уже снята).
    let ok = unsafe { SetWindowSubclass(h, Some(subclass_proc), sink as usize, sink as usize) };
    if ok == 0 {
        tracing::warn!("SetWindowSubclass не удалось");
    }
    SysWatch {
        hwnd,
        session,
        power,
        sink,
    }
}

impl Drop for SysWatch {
    fn drop(&mut self) {
        let h = to_hwnd(self.hwnd);
        if self.session {
            // SAFETY: отписка того же окна, что подписывали (до его
            // уничтожения, как требует MSDN); сбой безвреден.
            unsafe { WTSUnRegisterSessionNotification(h) };
        }
        if self.power != 0 {
            // SAFETY: `power` получен из `RegisterPowerSettingNotification`
            // и освобождается только здесь, один раз.
            unsafe { UnregisterPowerSettingNotification(self.power) };
        }
        // SAFETY: идентичная пара (процедура, id), что при установке; если
        // процедура уже сняла себя на `WM_NCDESTROY`, вызов — безвредный
        // отказ.
        unsafe { RemoveWindowSubclass(h, Some(subclass_proc), self.sink as usize) };
        // SAFETY: указатель создан `Box::into_raw` в `install` и не
        // освобождался; процедура снята (здесь или на `WM_NCDESTROY`), так
        // что после этого её вызовов с этим `dwRefData` не будет.
        drop(unsafe { Box::from_raw(self.sink) });
    }
}
/// Вызывает приёмник, не пропуская панику наружу: через границу
/// `extern "system"` она вела бы к аварийному завершению процесса.
fn guarded_call(sink: &Sink, event: SysEvent) -> bool {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(event))).is_ok();
    if !ok {
        tracing::error!(?event, "паника в приёмнике системных событий");
    }
    ok
}

/// Оконная процедура сабкласса: распознаёт сообщения, зовёт приёмник и
/// ВСЕГДА передаёт сообщение дальше (ничего не поглощает).
unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    ref_data: usize,
) -> LRESULT {
    let event = match msg {
        WM_POWERBROADCAST => {
            // SAFETY: для WM_POWERBROADCAST/PBT_POWERSETTINGCHANGE `lParam`
            // указывает на `POWERBROADCAST_SETTING` (контракт Win32). Остаточный
            // риск: любой процесс может послать такое сообщение окну; Win32
            // не даёт это отличить, поэтому `decode_power` проверяет длину.
            unsafe { decode_power(wparam, lparam) }
        }
        _ => classify(msg, wparam, lparam),
    };
    if let Some(event) = event {
        // SAFETY: `ref_data` — указатель из `install`; он жив, пока
        // процедура установлена (охранник освобождает его после снятия).
        let sink = unsafe { &*(ref_data as *const Sink) };
        guarded_call(sink, event);
    }
    if msg == WM_NCDESTROY {
        // SAFETY: стандартная схема: снять сабкласс до пересылки уничтожения.
        unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), id) };
    }
    // SAFETY: пересылка исходных аргументов следующей процедуре цепочки.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Относится ли состояние дисплея консоли (`GUID_CONSOLE_DISPLAY_STATE`) к
/// этому процессу: только если он в активном сеансе консоли и сеанс не
/// удалённый. Чистое решение; запросы к системе — в `display_state_applies`.
/// `own` — сеанс процесса (`None`, если запрос не удался: тогда не доверяем).
pub(crate) fn display_state_applies_for(own: Option<u32>, console: u32, remote: bool) -> bool {
    const NO_CONSOLE: u32 = u32::MAX;
    !remote && console != NO_CONSOLE && own == Some(console)
}

/// Применимо ли сейчас состояние дисплея консоли к этому процессу (см.
/// `display_state_applies_for`). В удалённом сеансе уведомления о дисплее
/// консоли ничего не говорят о том, что видит пользователь.
pub(crate) fn display_state_applies() -> bool {
    let mut own_id = 0u32;
    // SAFETY: `own_id` живёт весь вызов; идентификатор — собственный процесс.
    let ok = unsafe { ProcessIdToSessionId(std::process::id(), &mut own_id) } != 0;
    // SAFETY: вызов без аргументов и указателей.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    // SAFETY: вызов с константой индекса, без указателей.
    let remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    display_state_applies_for(ok.then_some(own_id), console, remote)
}

/// Расшифровывает `WTSINFOEX_LEVEL1.SessionFlags`: `Some(true)` — сеанс
/// заблокирован.
pub(crate) fn decode_session_flags(flags: i32) -> Option<bool> {
    // Инверсия LOCK/UNLOCK у Win7 / 2008 R2 здесь неприменима: tier-1 msvc-цели
    // Rust — Windows 10+, документированные значения верны.
    match flags as u32 {
        WTS_SESSIONSTATE_LOCK => Some(true),
        WTS_SESSIONSTATE_UNLOCK => Some(false),
        _ => None,
    }
}

/// Заблокирован ли сеанс процесса (`WTSSessionInfoEx`). `None` — запрос не
/// удался или ответ неожиданного вида.
pub(crate) fn session_locked() -> Option<bool> {
    let mut buf: *mut u16 = std::ptr::null_mut();
    let mut bytes = 0u32;
    // SAFETY: выходные указатели живут весь вызов; сервер текущей машины и
    // текущий сеанс — константы API. Буфер освобождается `WTSFreeMemory` ниже.
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut bytes,
        )
    } != 0;
    if !ok || buf.is_null() {
        return None;
    }
    let info = buf.cast::<WTSINFOEXW>();
    let flags = if bytes as usize >= size_of::<WTSINFOEXW>() {
        // SAFETY: буфер выделен системой, в нём не меньше `size_of::<WTSINFOEXW>()`
        // байт; поля читаются через `addr_of!`/`read_unaligned` без ссылок
        // (выравнивание буфера не гарантировано). Читается `Level`, затем (для
        // уровня 1) вариант объединения `WTSInfoExLevel1`.
        unsafe {
            let level = std::ptr::addr_of!((*info).Level).read_unaligned();
            (level == 1).then(|| {
                std::ptr::addr_of!((*info).Data.WTSInfoExLevel1.SessionFlags).read_unaligned()
            })
        }
    } else {
        None
    };
    // SAFETY: `buf` получен от `WTSQuerySessionInformationW` и освобождается
    // один раз; после этого не используется.
    unsafe { WTSFreeMemory(buf.cast::<c_void>()) };
    flags.and_then(decode_session_flags)
}

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

/// Распознаёт сообщения сеанса и смены разрешения. Чистая функция; питание
/// (`WM_POWERBROADCAST`) требует разыменования `lparam` — см. `decode_power`.
pub(crate) fn classify(msg: u32, wparam: usize, _lparam: isize) -> Option<SysEvent> {
    match msg {
        WM_WTSSESSION_CHANGE => match wparam as u32 {
            WTS_SESSION_LOCK => Some(SysEvent::SessionLocked),
            WTS_SESSION_UNLOCK => Some(SysEvent::SessionUnlocked),
            WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => Some(SysEvent::SessionConnected),
            _ => None,
        },
        WM_DISPLAYCHANGE => Some(SysEvent::DisplayChanged),
        _ => None,
    }
}

/// Распознаёт `PBT_POWERSETTINGCHANGE` для `GUID_CONSOLE_DISPLAY_STATE`
/// (данные — DWORD): 0 — выкл., 1 и 2 (затемнён) — вкл.
///
/// # Safety
/// `lparam` должен быть 0 либо адресом валидной `POWERBROADCAST_SETTING`
/// с `DataLength` байтами данных (контракт Win32 для этого сообщения).
unsafe fn decode_power(wparam: usize, lparam: isize) -> Option<SysEvent> {
    if wparam as u32 != PBT_POWERSETTINGCHANGE || lparam == 0 {
        return None;
    }
    let setting = lparam as *const POWERBROADCAST_SETTING;
    // SAFETY: по контракту указатель валиден; поля читаются через `addr_of!`
    // и `read_unaligned`, без ссылок на массив длины 1.
    let (guid, len) = unsafe {
        (
            std::ptr::addr_of!((*setting).PowerSetting).read_unaligned(),
            std::ptr::addr_of!((*setting).DataLength).read_unaligned(),
        )
    };
    if !guid_eq(&guid, &GUID_CONSOLE_DISPLAY_STATE) || len < 4 {
        return None;
    }
    // SAFETY: `DataLength >= 4` — в буфере есть полный DWORD с адреса `Data`.
    let state = unsafe {
        std::ptr::addr_of!((*setting).Data)
            .cast::<u32>()
            .read_unaligned()
    };
    match state {
        0 => Some(SysEvent::DisplayOff),
        1 | 2 => Some(SysEvent::DisplayOn),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    const DATA_OFF: usize = offset_of!(POWERBROADCAST_SETTING, Data);

    /// Строит реальную `POWERBROADCAST_SETTING` в выровненном буфере и
    /// декодирует её.
    fn decode(guid: GUID, data_len: u32, state: u32, wparam: u32) -> Option<SysEvent> {
        #[repr(C, align(8))]
        struct Buf([u8; 64]);
        let mut buf = Buf([0; 64]);
        let p = buf.0.as_mut_ptr();
        // SAFETY: буфер выровнен по 8 и вмещает структуру плюс DWORD данных;
        // запись идёт через указатели в границах буфера.
        unsafe {
            p.cast::<GUID>().write(guid);
            p.add(offset_of!(POWERBROADCAST_SETTING, DataLength))
                .cast::<u32>()
                .write(data_len);
            p.add(DATA_OFF).cast::<u32>().write_unaligned(state);
            decode_power(wparam as usize, p as isize)
        }
    }

    fn display(data_len: u32, state: u32) -> Option<SysEvent> {
        decode(
            GUID_CONSOLE_DISPLAY_STATE,
            data_len,
            state,
            PBT_POWERSETTINGCHANGE,
        )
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
        assert_eq!(
            classify(WM_WTSSESSION_CHANGE, 5, 0),
            None,
            "LOGON — не наше"
        );
        assert_eq!(
            classify(WM_DISPLAYCHANGE, 0, 0),
            Some(SysEvent::DisplayChanged)
        );
        assert_eq!(classify(0x0200, 0, 0), None);
        assert_eq!(classify(WM_POWERBROADCAST, 0, 0), None);
    }

    #[test]
    fn connect_messages_are_recognized() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT,
        };
        assert_eq!(
            classify(WM_WTSSESSION_CHANGE, WTS_REMOTE_CONNECT as usize, 0),
            Some(SysEvent::SessionConnected)
        );
        assert_eq!(
            classify(WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT as usize, 0),
            Some(SysEvent::SessionConnected)
        );
    }

    #[test]
    fn display_state_applies_only_to_the_local_console_session() {
        const NONE: u32 = u32::MAX;
        assert!(display_state_applies_for(Some(1), 1, false));
        assert!(!display_state_applies_for(Some(1), 1, true), "RDP");
        assert!(!display_state_applies_for(Some(2), 1, false), "не консоль");
        assert!(
            !display_state_applies_for(Some(1), NONE, false),
            "консоли нет"
        );
        assert!(
            !display_state_applies_for(None, 1, false),
            "запрос не удался"
        );
    }

    #[test]
    fn session_flags_decode() {
        assert_eq!(
            decode_session_flags(WTS_SESSIONSTATE_LOCK as i32),
            Some(true)
        );
        assert_eq!(
            decode_session_flags(WTS_SESSIONSTATE_UNLOCK as i32),
            Some(false)
        );
        assert_eq!(decode_session_flags(-1), None);
        assert_eq!(decode_session_flags(7), None);
    }

    /// Живой запрос: в интерактивном разблокированном сеансе блокировки нет.
    /// Не в общем прогоне: в службе или на заблокированном столе результат другой.
    #[test]
    #[ignore = "нужен интерактивный разблокированный сеанс"]
    fn live_session_is_unlocked() {
        assert_eq!(session_locked(), Some(false));
    }

    #[test]
    fn power_states() {
        assert_eq!(display(4, 0), Some(SysEvent::DisplayOff));
        assert_eq!(display(4, 1), Some(SysEvent::DisplayOn));
        assert_eq!(display(4, 2), Some(SysEvent::DisplayOn));
        assert_eq!(display(4, 7), None);
        // Старшие байты DWORD значимы: 0x100 не равно 0.
        assert_eq!(display(4, 0x100), None);
    }

    #[test]
    fn power_rejects_short_data_foreign_guid_and_other_wparam() {
        assert_eq!(display(1, 0), None);
        assert_eq!(display(0, 0), None);
        let other = GUID {
            data1: 1,
            ..GUID_CONSOLE_DISPLAY_STATE
        };
        assert_eq!(decode(other, 4, 0, PBT_POWERSETTINGCHANGE), None);
        assert_eq!(decode(GUID_CONSOLE_DISPLAY_STATE, 4, 0, 0x0004), None);
        // SAFETY: нулевой `lparam` допустим по контракту.
        assert_eq!(
            unsafe { decode_power(PBT_POWERSETTINGCHANGE as usize, 0) },
            None
        );
    }

    #[test]
    fn sink_panic_is_contained() {
        let ok: Sink = Box::new(|_| {});
        assert!(guarded_call(&ok, SysEvent::DisplayOn));
        let bad: Sink = Box::new(|_| panic!("тестовая паника"));
        assert!(!guarded_call(&bad, SysEvent::DisplayOn));
    }
}
