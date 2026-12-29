//! Win32: атрибуты DWM, закрытие окна, подписка на события сеанса и дисплея
//! через сабкласс окна. `with_msg_hook` winit не подходит: он видит только
//! поставленные в очередь сообщения, а `WM_DISPLAYCHANGE` и
//! `WM_POWERBROADCAST` отправляются прямо в оконную процедуру.
//!
//! Единственный модуль крейта с `unsafe`. Тип дескриптора наружу — `isize`
//! (`raw-window-handle` отдаёт `NonZeroIsize`); в `HWND` (`*mut c_void` в
//! windows-sys 0.61) он превращается только внутри этого файла.
// Модуль целиком — тонкий слой FFI над windows-sys: `unsafe`-блоки есть почти в
// каждой функции (DWM, WTS, сабкласс окна, разбор структур `lparam`) и в тестах
// с реальными окнами, поэтому сужение до отдельных функций дало бы десяток
// одинаковых атрибутов без выигрыша в защите. Область разрешения ограничена
// этим одним файлом (в остальных модулях крейта действует `deny`); границу
// держит каждый блок: у него свой `// SAFETY:` с инвариантами, а у `unsafe fn` —
// раздел `# Safety`.
#![allow(
    unsafe_code,
    reason = "модуль целиком — FFI Win32; инварианты у каждого блока"
)]

use std::cell::Cell;
use std::ffi::c_void;
use std::time::{Duration, Instant};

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
    NOTIFY_FOR_THIS_SESSION, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
    WTS_SESSIONSTATE_UNLOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
    WTSRegisterSessionNotification, WTSSessionInfoEx, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BROADCAST_QUERY_DENY, DBT_DEVICEARRIVAL, DBT_DEVICEQUERYREMOVE, DBT_DEVICEQUERYREMOVEFAILED,
    DBT_DEVICEREMOVECOMPLETE, DBT_DEVICEREMOVEPENDING, DBT_DEVTYP_VOLUME, DEV_BROADCAST_HDR,
    DEV_BROADCAST_VOLUME, DEVICE_NOTIFY_WINDOW_HANDLE, DispatchMessageW, KillTimer, MSG,
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PBT_POWERSETTINGCHANGE, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT, SetTimer, USER_TIMER_MAXIMUM,
    USER_TIMER_MINIMUM, WM_CLOSE, WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_ENDSESSION,
    WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_NCDESTROY, WM_POWERBROADCAST, WM_QUIT, WM_TIMER,
    WM_WTSSESSION_CHANGE, WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};
use windows_sys::core::GUID;

use crate::config::ChromeConfig;
use crate::volume::VolumeChange;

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
    /// Изменение тома (`WM_DEVICECHANGE`, `DBT_DEVTYP_VOLUME`).
    Volume(VolumeChange),
    /// Windows вошла в свой цикл сообщений (перенос, размер, меню окна):
    /// `about_to_wait` до его конца не придёт.
    ModalLoop,
    /// Сработал таймер чужого цикла ([`set_modal_timer`]).
    ModalTick,
    /// Сеанс завершается (`WM_ENDSESSION`): после ответа процесс могут убить.
    SessionEnding,
}

thread_local! {
    /// Обработчик winit сейчас на стеке: вложенных событий winit не выполняет,
    /// а копит.
    static IN_HANDLER: Cell<bool> = const { Cell::new(false) };
    /// Выход по завершению сеанса выполнен (`on_exit` отработал).
    static EXIT_DONE: Cell<bool> = const { Cell::new(false) };
}

/// Отмечает обработчик winit на стеке, пока жив.
pub(crate) struct HandlerGuard(bool);

pub(crate) fn enter_handler() -> HandlerGuard {
    HandlerGuard(IN_HANDLER.replace(true))
}

impl Drop for HandlerGuard {
    fn drop(&mut self) {
        IN_HANDLER.set(self.0);
    }
}

/// Сообщает оконной процедуре, что `on_exit` отработал.
pub(crate) fn exit_done() {
    EXIT_DONE.set(true);
}

/// Сколько `WM_ENDSESSION` ждёт `on_exit`. Windows считает приложение
/// зависшим через 5 с.
const EXIT_WAIT: Duration = Duration::from_millis(4500);

/// Доводит до конца выход, запрошенный из `WM_ENDSESSION`.
///
/// Приложение из оконной процедуры трогать нельзя, поэтому событие уже
/// отправлено обычным путём (через очередь winit), а здесь очередь
/// прокручивается, пока его не обработают, — как в любом модальном цикле
/// Windows. Когда на стеке обработчик winit, ждать нечего: вложенное событие
/// winit отложит до его конца.
fn pump_until_exit() {
    if IN_HANDLER.get() {
        tracing::warn!("завершение сеанса пришло внутри обработчика: on_exit — после него");
        return;
    }
    let deadline = Instant::now() + EXIT_WAIT;
    while !EXIT_DONE.get() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            tracing::error!("on_exit не уложился в срок завершения сеанса");
            return;
        }
        let mut msg = MSG::default();
        // SAFETY: `msg` — валидный буфер на время вызова; окно не задано, значит
        // берутся сообщения этого потока.
        if unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_QUIT {
                // SAFETY: без указателей. Возвращаем чужое сообщение на место.
                unsafe { PostQuitMessage(msg.wParam as i32) };
                return;
            }
            // SAFETY: `msg` заполнен `PeekMessageW`.
            unsafe { DispatchMessageW(&msg) };
        } else {
            // SAFETY: дескрипторов нет (0 и null), ждём только сообщения.
            unsafe {
                MsgWaitForMultipleObjectsEx(
                    0,
                    std::ptr::null(),
                    left.as_millis() as u32,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
        }
    }
}

/// Идентификатор таймера чужого цикла (winit таймеров окну не ставит).
const MODAL_TIMER: usize = 0x6567_7569;

/// Ставит (`Some`) или снимает таймер, который будит окно внутри цикла
/// сообщений Windows. Вне такого цикла не нужен: сроки ведёт `ControlFlow`.
pub(crate) fn set_modal_timer(hwnd: isize, after: Option<Duration>) {
    let h = to_hwnd(hwnd);
    match after {
        Some(d) => {
            let ms = u32::try_from(d.as_millis()).unwrap_or(USER_TIMER_MAXIMUM);
            let ms = ms.clamp(USER_TIMER_MINIMUM, USER_TIMER_MAXIMUM);
            // SAFETY: свой HWND, процедуры нет (придёт `WM_TIMER`). Повторный
            // вызов с тем же идентификатором заменяет срок.
            if unsafe { SetTimer(h, MODAL_TIMER, ms, None) } == 0 {
                tracing::warn!("SetTimer не удалось: кадры во время меню остановятся");
            }
        }
        None => {
            // SAFETY: свой HWND; отсутствие таймера — безвредный отказ.
            unsafe { KillTimer(h, MODAL_TIMER) };
        }
    }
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

/// Какое уведомление о дисплее слушаем: `GUID_SESSION_DISPLAY_STATUS` —
/// дисплей **сеанса** приложения (Windows 8+; Microsoft: «все приложения
/// интерактивного сеанса должны использовать именно его»). Консольный
/// `GUID_CONSOLE_DISPLAY_STATE` описывает монитор консоли и в RDP врал бы.
const DISPLAY_GUID: GUID = GUID_SESSION_DISPLAY_STATUS;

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
    // SAFETY: `DISPLAY_GUID` — константа, живущая весь вызов;
    // с DEVICE_NOTIFY_WINDOW_HANDLE получатель — HWND (передан как HANDLE).
    let power =
        unsafe { RegisterPowerSettingNotification(h, &DISPLAY_GUID, DEVICE_NOTIFY_WINDOW_HANDLE) };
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

impl SysWatch {
    /// Заново регистрирует уведомление о дисплее сеанса и возвращает, удалось
    /// ли это. Вызывается на `SessionConnected`: состояние дисплея после
    /// подключения неизвестно, а запросить его нельзя. Это попытка «в меру
    /// возможного»: Windows обычно присылает текущее значение сразу после
    /// регистрации, но это наблюдаемое поведение, а не документированная
    /// гарантия; без него остаётся защита вводом. Событийно, без таймеров.
    pub(crate) fn renew_display(&mut self) -> bool {
        let h = to_hwnd(self.hwnd);
        if self.power != 0 {
            // SAFETY: `power` получен из `RegisterPowerSettingNotification` и
            // освобождается только здесь или в `Drop`, один раз (после
            // освобождения обнуляется).
            unsafe { UnregisterPowerSettingNotification(self.power) };
            self.power = 0;
        }
        // SAFETY: как в `install`: константа GUID и дескриптор окна.
        self.power = unsafe {
            RegisterPowerSettingNotification(h, &DISPLAY_GUID, DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        if self.power == 0 {
            tracing::warn!("RegisterPowerSettingNotification (повтор) не удалось");
        }
        self.power != 0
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
///
/// # Safety
/// Вызывается только системой как `SUBCLASSPROC` окна `hwnd`, установленная
/// через `SetWindowSubclass` в `install`:
/// - `ref_data` — тот самый указатель на `Sink` (`Box::into_raw`), который
///   передан при установке; он жив, пока сабкласс не снят (охранник
///   освобождает `Sink` только после `RemoveWindowSubclass`);
/// - `wparam`/`lparam` — аргументы сообщения `msg` от Win32 без изменений:
///   для `WM_POWERBROADCAST` и `WM_DEVICECHANGE` их разбирают `decode_power`
///   и `decode_device_change` на условиях их собственных `# Safety`;
/// - вызов идёт в потоке окна; паника приёмника перехватывается в
///   `guarded_call` и через границу FFI не уходит.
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
        WM_DEVICECHANGE => {
            // SAFETY: для пяти событий тома `lParam` указывает на
            // `DEV_BROADCAST_HDR` либо равен 0 (контракт Win32); для остальных
            // `wParam` `decode_device_change` `lParam` не читает. Остаточный риск:
            // чужой процесс может послать событие тома с битым `lParam`;
            // `dbch_size` его не закрывает (он из того же буфера), сужает
            // только фильтр по `wParam`.
            unsafe { decode_device_change(wparam, lparam) }
        }
        _ => classify(msg, wparam, lparam),
    };
    if let Some(event) = event {
        // SAFETY: `ref_data` — указатель из `install`; он жив, пока
        // процедура установлена (охранник освобождает его после снятия).
        let sink = unsafe { &*(ref_data as *const Sink) };
        guarded_call(sink, event);
        if event == SysEvent::SessionEnding {
            // Паника здесь не пройдёт через границу FFI: обработчики winit
            // выполняются под его собственным `catch_unwind`.
            pump_until_exit();
        }
    }
    if msg == WM_NCDESTROY {
        // SAFETY: стандартная схема: снять сабкласс до пересылки уничтожения.
        unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), id) };
    }
    // SAFETY: пересылка исходных аргументов следующей процедуре цепочки.
    let forwarded = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    if msg == WM_DEVICECHANGE {
        device_change_reply(wparam, forwarded)
    } else {
        forwarded
    }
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

/// События `WM_DEVICECHANGE`, чей `lParam` — `DEV_BROADCAST_*` и которые
/// `decode_volume` умеет разбирать. Для остальных `lParam` читать нельзя:
/// `DBT_DEVNODES_CHANGED` и `DBT_CONFIG*` идут с `lParam == 0`.
fn carries_volume_struct(wparam: usize) -> bool {
    matches!(
        u32::try_from(wparam),
        Ok(DBT_DEVICEARRIVAL
            | DBT_DEVICEQUERYREMOVE
            | DBT_DEVICEQUERYREMOVEFAILED
            | DBT_DEVICEREMOVEPENDING
            | DBT_DEVICEREMOVECOMPLETE)
    )
}

/// Разбирает `WM_DEVICECHANGE`: рассылку тома (`DEV_BROADCAST_VOLUME`).
/// Тома приходят окнам верхнего уровня без регистрации; дескрипторные
/// уведомления (`DBT_DEVTYP_HANDLE`) требуют `RegisterDeviceNotification` и
/// здесь не разбираются.
///
/// # Safety
/// Для пяти событий тома (`DBT_DEVICEARRIVAL`, `QUERYREMOVE`,
/// `QUERYREMOVEFAILED`, `REMOVEPENDING`, `REMOVECOMPLETE`) `lparam` должен быть
/// 0 либо адресом буфера, начинающегося с `DEV_BROADCAST_HDR`, длиной не
/// меньше `dbch_size` (контракт Win32). Для любого другого `wparam` функция
/// `lparam` не читает.
///
/// Остаточный риск: любой процесс может послать окну `WM_DEVICECHANGE` с
/// произвольным `lParam`, а нарушение доступа не перехватывает `catch_unwind`.
/// `dbch_size` читается из того же чужого буфера и этот риск не закрывает;
/// сужает его только фильтр по `wParam` (структуру несут лишь события
/// `0x8000..=0x8006` и `0xFFFF`). Как у `decode_power`, остаётся подложное
/// событие тома с битым `lParam`.
unsafe fn decode_device_change(wparam: usize, lparam: isize) -> Option<SysEvent> {
    // Минимальный размер до конца `dbcv_flags` (без хвостового выравнивания).
    const MIN_VOLUME: u32 = (std::mem::offset_of!(DEV_BROADCAST_VOLUME, dbcv_flags) + 2) as u32;
    if lparam == 0 || !carries_volume_struct(wparam) {
        return None;
    }
    let hdr = lparam as *const DEV_BROADCAST_HDR;
    // SAFETY: по контракту буфер начинается с заголовка; поля читаются через
    // `addr_of!`/`read_unaligned`, без ссылок.
    let (size, devtype) = unsafe {
        (
            std::ptr::addr_of!((*hdr).dbch_size).read_unaligned(),
            std::ptr::addr_of!((*hdr).dbch_devicetype).read_unaligned(),
        )
    };
    if devtype != DBT_DEVTYP_VOLUME || size < MIN_VOLUME {
        return None;
    }
    let vol = lparam as *const DEV_BROADCAST_VOLUME;
    // SAFETY: `size >= MIN_VOLUME` — в буфере есть `dbcv_unitmask` и
    // `dbcv_flags`.
    let (mask, flags) = unsafe {
        (
            std::ptr::addr_of!((*vol).dbcv_unitmask).read_unaligned(),
            std::ptr::addr_of!((*vol).dbcv_flags).read_unaligned(),
        )
    };
    crate::volume::decode_volume(wparam, devtype, mask, flags).map(SysEvent::Volume)
}

/// Ответ на `WM_DEVICECHANGE` после пересылки по цепочке. Запрос съёма
/// (`DBT_DEVICEQUERYREMOVE`) хост не отклоняет никогда: ответ «согласен»
/// (`TRUE`), если только предыдущая процедура цепочки явно не отказала
/// (`BROADCAST_QUERY_DENY`). Для остальных событий ответ не используется.
fn device_change_reply(wparam: usize, forwarded: LRESULT) -> LRESULT {
    if u32::try_from(wparam) == Ok(DBT_DEVICEQUERYREMOVE)
        && forwarded != BROADCAST_QUERY_DENY as LRESULT
    {
        1
    } else {
        forwarded
    }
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
        WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => Some(SysEvent::ModalLoop),
        WM_TIMER if wparam == MODAL_TIMER => Some(SysEvent::ModalTick),
        // `wParam == 0` — завершение отменили.
        WM_ENDSESSION if wparam != 0 => Some(SysEvent::SessionEnding),
        _ => None,
    }
}

/// Распознаёт `PBT_POWERSETTINGCHANGE` для `DISPLAY_GUID`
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
    if !guid_eq(&guid, &DISPLAY_GUID) || len < 4 {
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
    use windows_sys::Win32::System::SystemServices::{
        GUID_CONSOLE_DISPLAY_STATE, GUID_SESSION_DISPLAY_STATUS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BROADCAST_QUERY_DENY, DBT_DEVICEARRIVAL, DBT_DEVICEQUERYREMOVE, DBT_DEVICEREMOVECOMPLETE,
        DBT_DEVTYP_DEVICEINTERFACE, DBT_DEVTYP_VOLUME, DBTF_NET, DEV_BROADCAST_VOLUME,
    };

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
            GUID_SESSION_DISPLAY_STATUS,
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
            ..GUID_SESSION_DISPLAY_STATUS
        };
        assert_eq!(decode(other, 4, 0, PBT_POWERSETTINGCHANGE), None);
        assert_eq!(decode(GUID_SESSION_DISPLAY_STATUS, 4, 0, 0x0004), None);
        // SAFETY: нулевой `lparam` допустим по контракту.
        assert_eq!(
            unsafe { decode_power(PBT_POWERSETTINGCHANGE as usize, 0) },
            None
        );
    }

    /// Строит `DEV_BROADCAST_VOLUME` в выровненном буфере и декодирует
    /// `WM_DEVICECHANGE`. `size` — значение `dbcv_size`.
    fn volume_msg(wparam: u32, size: u32, devtype: u32, mask: u32, flags: u16) -> Option<SysEvent> {
        let v = DEV_BROADCAST_VOLUME {
            dbcv_size: size,
            dbcv_devicetype: devtype,
            dbcv_reserved: 0,
            dbcv_unitmask: mask,
            dbcv_flags: flags,
        };
        // SAFETY: `v` живёт весь вызов, поля заполнены, как у настоящей
        // рассылки.
        unsafe { decode_device_change(wparam as usize, std::ptr::from_ref(&v) as isize) }
    }

    const VOL_SIZE: u32 = size_of::<DEV_BROADCAST_VOLUME>() as u32;

    #[test]
    fn device_change_decodes_a_real_volume_struct() {
        let ev = volume_msg(
            DBT_DEVICEARRIVAL,
            VOL_SIZE,
            DBT_DEVTYP_VOLUME,
            1 << 3,
            DBTF_NET,
        );
        let Some(SysEvent::Volume(c)) = ev else {
            panic!("ожидался Volume, получено {ev:?}");
        };
        assert_eq!(c.kind, crate::VolumeKind::Arrived);
        assert_eq!(c.drives.iter().collect::<Vec<_>>(), ['D']);
        assert!(c.network);
    }

    #[test]
    fn device_change_without_a_struct_never_reads_lparam() {
        // DBT_DEVNODES_CHANGED (0x0007), CONFIGCHANGED (0x0018) и прочие
        // события без структуры несут lParam 0; чужой отправитель может
        // подложить мусор: читать по нему нельзя.
        // SAFETY: функция обязана вернуть `None` до любого чтения; адрес 0x10
        // не отображён в память, любое чтение было бы нарушением доступа.
        unsafe {
            for w in [
                0x0007usize,
                0x0017,
                0x0018,
                0x0019,
                0x8005,
                0x8006,
                0xFFFF,
                0,
                usize::MAX,
            ] {
                let got = decode_device_change(w, 0x10);
                // 0x8005/0x8006/0xFFFF структуру несут, но это не события
                // тома: отбрасываются по wParam так же, до чтения.
                assert_eq!(got, None, "wparam {w:#x}");
            }
        }
    }

    #[test]
    fn device_change_ignores_foreign_or_malformed_broadcasts() {
        // Не том (интерфейс устройства).
        assert_eq!(
            volume_msg(
                DBT_DEVICEARRIVAL,
                VOL_SIZE,
                DBT_DEVTYP_DEVICEINTERFACE,
                1,
                0
            ),
            None
        );
        // Заголовок короче заявленного типом: поля маски нет в буфере.
        assert_eq!(
            volume_msg(DBT_DEVICEARRIVAL, 12, DBT_DEVTYP_VOLUME, 1, 0),
            None
        );
        assert_eq!(
            volume_msg(DBT_DEVICEARRIVAL, 0, DBT_DEVTYP_VOLUME, 1, 0),
            None
        );
        // Событие без данных тома (DBT_DEVNODES_CHANGED шлётся с lParam 0).
        // SAFETY: нулевой `lparam` допустим по контракту.
        assert_eq!(unsafe { decode_device_change(0x0007, 0) }, None);
        assert_eq!(
            unsafe { decode_device_change(DBT_DEVICEARRIVAL as usize, 0) },
            None
        );
    }

    #[test]
    fn query_remove_is_granted_unless_the_chain_denied_it() {
        let deny = BROADCAST_QUERY_DENY as LRESULT;
        assert_eq!(device_change_reply(DBT_DEVICEQUERYREMOVE as usize, 0), 1);
        assert_eq!(device_change_reply(DBT_DEVICEQUERYREMOVE as usize, 1), 1);
        assert_eq!(
            device_change_reply(DBT_DEVICEQUERYREMOVE as usize, deny),
            deny,
            "чужой отказ не перебиваем"
        );
        // Остальные события ответа не требуют: возвращаем то, что дала цепочка.
        assert_eq!(device_change_reply(DBT_DEVICEARRIVAL as usize, 5), 5);
        assert_eq!(device_change_reply(DBT_DEVICEREMOVECOMPLETE as usize, 0), 0);
    }

    /// Окно без отображения и без фокуса (message-only): на нём проверяется
    /// настоящий сабкласс — установка, доставка в приёмник, ответ системе.
    struct MsgWindow(HWND);

    impl MsgWindow {
        fn new() -> Self {
            use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE};
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            // SAFETY: предопределённый класс STATIC, родитель HWND_MESSAGE
            // даёт окно только для сообщений; остальные аргументы нулевые.
            let h = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!h.is_null(), "CreateWindowExW");
            Self(h)
        }
    }

    impl Drop for MsgWindow {
        fn drop(&mut self) {
            // SAFETY: окно создано здесь же, в этом потоке.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.0) };
        }
    }

    #[test]
    fn subclass_delivers_volume_broadcast_and_grants_query_remove() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        let win = MsgWindow::new();
        let got: Rc<RefCell<Vec<SysEvent>>> = Rc::default();
        let sink = Rc::clone(&got);
        let watch = install(
            win.0 as isize,
            Box::new(move |ev| sink.borrow_mut().push(ev)),
        );
        let v = DEV_BROADCAST_VOLUME {
            dbcv_size: VOL_SIZE,
            dbcv_devicetype: DBT_DEVTYP_VOLUME,
            dbcv_reserved: 0,
            dbcv_unitmask: 1 << 7,
            dbcv_flags: 0,
        };
        let lp = std::ptr::from_ref(&v) as isize;
        // SAFETY: окно живёт в этом потоке; `v` живёт весь вызов.
        let reply =
            unsafe { SendMessageW(win.0, WM_DEVICECHANGE, DBT_DEVICEQUERYREMOVE as usize, lp) };
        assert_eq!(reply, 1, "запрос съёма принят");
        // SAFETY: как выше.
        unsafe { SendMessageW(win.0, WM_DEVICECHANGE, DBT_DEVICEARRIVAL as usize, lp) };
        // Рассылка без данных не должна ничего доставлять и падать.
        // SAFETY: lParam 0 допустим.
        unsafe { SendMessageW(win.0, WM_DEVICECHANGE, 0x0007, 0) };
        let kinds: Vec<_> = got
            .borrow()
            .iter()
            .map(|e| match e {
                SysEvent::Volume(c) => (c.kind, c.drives.mask()),
                other => panic!("лишнее событие {other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                (crate::VolumeKind::RemovePending, 1 << 7),
                (crate::VolumeKind::Arrived, 1 << 7)
            ]
        );
        drop(watch);
    }

    #[test]
    fn registers_the_session_scoped_display_guid() {
        // 2B84C20E-AD23-4DDF-93DB-05FFBD7EFCA5 — по документации Microsoft
        // («Power Setting GUIDs»), не по константе windows-sys.
        let doc = GUID::from_u128(0x2b84c20e_ad23_4ddf_93db_05ffbd7efca5);
        assert!(guid_eq(&DISPLAY_GUID, &doc));
        assert!(!guid_eq(&DISPLAY_GUID, &GUID_CONSOLE_DISPLAY_STATE));
    }

    #[test]
    fn console_display_state_is_no_longer_ours() {
        let console = decode(GUID_CONSOLE_DISPLAY_STATE, 4, 0, PBT_POWERSETTINGCHANGE);
        assert_eq!(console, None, "уведомление консоли — не про наш сеанс");
    }

    #[test]
    fn subclass_delivers_session_display_status_including_dim_as_on() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        let win = MsgWindow::new();
        let got: Rc<RefCell<Vec<SysEvent>>> = Rc::default();
        let sink = Rc::clone(&got);
        let watch = install(
            win.0 as isize,
            Box::new(move |ev| sink.borrow_mut().push(ev)),
        );
        let send = |guid: GUID, state: u32| {
            #[repr(C, align(8))]
            struct Buf([u8; 64]);
            let mut buf = Buf([0; 64]);
            let p = buf.0.as_mut_ptr();
            // SAFETY: буфер выровнен и вмещает структуру плюс DWORD; запись
            // в границах; `SendMessageW` синхронна и буфер переживает вызов.
            unsafe {
                p.cast::<GUID>().write(guid);
                p.add(offset_of!(POWERBROADCAST_SETTING, DataLength))
                    .cast::<u32>()
                    .write(4);
                p.add(DATA_OFF).cast::<u32>().write_unaligned(state);
                SendMessageW(
                    win.0,
                    WM_POWERBROADCAST,
                    PBT_POWERSETTINGCHANGE as usize,
                    p as isize,
                )
            }
        };
        send(GUID_SESSION_DISPLAY_STATUS, 0);
        send(GUID_SESSION_DISPLAY_STATUS, 2);
        send(GUID_SESSION_DISPLAY_STATUS, 1);
        send(GUID_CONSOLE_DISPLAY_STATE, 0);
        assert_eq!(
            *got.borrow(),
            [
                SysEvent::DisplayOff,
                SysEvent::DisplayOn,
                SysEvent::DisplayOn
            ]
        );
        drop(watch);
    }

    #[test]
    fn display_registration_can_be_renewed_and_still_delivers() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        let win = MsgWindow::new();
        let got: Rc<RefCell<Vec<SysEvent>>> = Rc::default();
        let sink = Rc::clone(&got);
        let mut watch = install(
            win.0 as isize,
            Box::new(move |ev| sink.borrow_mut().push(ev)),
        );
        assert!(watch.renew_display(), "перерегистрация удалась");
        assert!(watch.renew_display(), "и повторно");
        #[repr(C, align(8))]
        struct Buf([u8; 64]);
        let mut buf = Buf([0; 64]);
        let p = buf.0.as_mut_ptr();
        // SAFETY: буфер выровнен и вмещает структуру плюс DWORD; запись в
        // границах; `SendMessageW` синхронна.
        unsafe {
            p.cast::<GUID>().write(GUID_SESSION_DISPLAY_STATUS);
            p.add(offset_of!(POWERBROADCAST_SETTING, DataLength))
                .cast::<u32>()
                .write(4);
            p.add(DATA_OFF).cast::<u32>().write_unaligned(0);
            SendMessageW(
                win.0,
                WM_POWERBROADCAST,
                PBT_POWERSETTINGCHANGE as usize,
                p as isize,
            );
        }
        assert!(got.borrow().contains(&SysEvent::DisplayOff));
        drop(watch);
    }

    #[test]
    fn sink_panic_is_contained() {
        let ok: Sink = Box::new(|_| {});
        assert!(guarded_call(&ok, SysEvent::DisplayOn));
        let bad: Sink = Box::new(|_| panic!("тестовая паника"));
        assert!(!guarded_call(&bad, SysEvent::DisplayOn));
    }
}
