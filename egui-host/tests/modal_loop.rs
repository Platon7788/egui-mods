//! Окно живёт, пока Windows крутит свой цикл сообщений (меню, перенос окна), и
//! приложение успевает сохраниться при завершении сеанса. Запуск:
//! `cargo test -p egui-host --test modal_loop -- --ignored`.
//!
//! `Host::new` допускается один раз на процесс: сценарий идёт в своём.
#![cfg(windows)]
#![allow(unsafe_code, reason = "сообщения окну извне, как их шлёт система")]

use egui_host::{Frame, Host, HostApp, HostConfig, Waker};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GUI_INMENUMODE, GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW,
    SC_KEYMENU, SendMessageW, WM_CANCELMODE, WM_ENDSESSION, WM_QUERYENDSESSION, WM_SYSCOMMAND,
};

const SCENARIO: &str = "EGUI_HOST_MODAL_SCENARIO";

static HWND_VALUE: AtomicIsize = AtomicIsize::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static EXITED: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

struct App {
    waker: Waker,
}

impl HostApp for App {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        let n = FRAMES.fetch_add(1, Ordering::AcqRel);
        ui.label(format!("кадр {n}"));
        if DONE.load(Ordering::Acquire) {
            frame.exit();
        }
        // Срок по часам, а не событие: именно он в чужом цикле и пропадал.
        self.waker.wake_after(Duration::from_millis(30));
    }

    fn on_exit(&mut self) {
        // Сохранение настроек занимает время.
        std::thread::sleep(Duration::from_millis(200));
        EXITED.store(true, Ordering::Release);
    }
}

fn hwnd() -> HWND {
    HWND(HWND_VALUE.load(Ordering::Acquire) as *mut _)
}

fn in_menu() -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` живёт весь вызов, размер заполнен.
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd(), None);
        GetGUIThreadInfo(thread, &mut info).unwrap();
    }
    info.flags.contains(GUI_INMENUMODE)
}

fn wait(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..200 {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    fail(what);
}

fn fail(what: &str) -> ! {
    eprintln!("не дождались: {what}");
    std::process::exit(3);
}

/// Открывает системное меню окна (как Alt+Пробел) и считает кадры, пока оно
/// висит.
fn menu_scenario() {
    wait("первые кадры", || {
        FRAMES.load(Ordering::Acquire) >= 5
    });
    // SAFETY: окно этого же процесса; сообщения ставятся в очередь.
    unsafe {
        PostMessageW(
            Some(hwnd()),
            WM_SYSCOMMAND,
            WPARAM(SC_KEYMENU as usize),
            LPARAM(' ' as isize),
        )
        .unwrap();
    }
    wait("меню", in_menu);
    std::thread::sleep(Duration::from_millis(200));
    let before = FRAMES.load(Ordering::Acquire);
    std::thread::sleep(Duration::from_secs(1));
    let shown = FRAMES.load(Ordering::Acquire) - before;
    let still = in_menu();
    // SAFETY: как выше.
    unsafe { PostMessageW(Some(hwnd()), WM_CANCELMODE, WPARAM(0), LPARAM(0)) }.unwrap();
    DONE.store(true, Ordering::Release);
    println!("кадров за секунду в меню: {shown}");
    if !still || shown < 15 {
        eprintln!("меню открыто: {still}, кадров за секунду: {shown}");
        std::process::exit(4);
    }
    wait("закрытие меню", || {
        EXITED.load(Ordering::Acquire)
    });
}

/// Завершение сеанса: после ответа на `WM_ENDSESSION` процесс могут убить,
/// значит `on_exit` обязан закончиться до него.
fn session_scenario() {
    wait("первые кадры", || {
        FRAMES.load(Ordering::Acquire) >= 5
    });
    // SAFETY: окно этого же процесса; вызов ждёт ответа оконной процедуры.
    let (agreed, cancelled, saved) = unsafe {
        let agreed = SendMessageW(hwnd(), WM_QUERYENDSESSION, None, None).0;
        // Завершение отменили: приложение продолжает работать.
        SendMessageW(hwnd(), WM_ENDSESSION, Some(WPARAM(0)), None);
        let cancelled = !EXITED.load(Ordering::Acquire);
        SendMessageW(hwnd(), WM_ENDSESSION, Some(WPARAM(1)), None);
        (agreed, cancelled, EXITED.load(Ordering::Acquire))
    };
    if agreed != 1 || !cancelled || !saved {
        eprintln!("согласие: {agreed}, отмена не закрыла: {cancelled}, on_exit до ответа: {saved}");
        std::process::exit(5);
    }
}

/// Тело сценария; в обычном прогоне (без переменной) ничего не делает.
#[test]
#[ignore = "внутренний: его запускают остальные тесты файла"]
fn child() {
    let Ok(scenario) = std::env::var(SCENARIO) else {
        return;
    };
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        fail("конец сценария за 20 с");
    });
    let host = Host::<()>::new().expect("Host::new");
    let waker = host.waker();
    let config = HostConfig::new("egui-host modal loop").size(egui::vec2(400.0, 300.0));
    let driver = std::thread::spawn(move || {
        wait("окно", || HWND_VALUE.load(Ordering::Acquire) != 0);
        match scenario.as_str() {
            "menu" => menu_scenario(),
            _ => session_scenario(),
        }
    });
    host.run(config, move |cc| {
        let window = cc.native_window();
        if let RawWindowHandle::Win32(h) = window.window_handle().unwrap().as_raw() {
            HWND_VALUE.store(h.hwnd.get(), Ordering::Release);
        }
        App { waker }
    })
    .unwrap_or_else(|e| panic!("run: {e}"));
    driver.join().unwrap();
}

/// Два окна сразу отбирали бы друг у друга фокус, а с ним и меню.
static ONE_WINDOW: Mutex<()> = Mutex::new(());

fn run(scenario: &str) {
    let _one = ONE_WINDOW.lock().unwrap_or_else(|p| p.into_inner());
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--ignored", "--nocapture"])
        .env(SCENARIO, scenario)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{scenario}: {}\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
#[ignore = "открывает окно"]
fn frames_continue_while_a_menu_is_open() {
    run("menu");
}

#[test]
#[ignore = "открывает окно"]
fn session_end_runs_on_exit_before_the_reply() {
    run("session");
}
