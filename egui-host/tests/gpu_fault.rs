//! Сбои GPU в настоящем окне. Запуск:
//! `cargo test -p egui-host --features testing --test gpu_fault -- --ignored`.
//! С `EGUI_HOST_FORCE_WARP=1` — то же на программном адаптере.
//!
//! `Host::new` допускается один раз на процесс, поэтому каждый сценарий идёт в
//! своём: тест перезапускает этот же exe с именем сценария в окружении.
#![cfg(windows)]
#![allow(
    unsafe_code,
    reason = "RemoveDevice и закрытие окна извне: иначе настоящий сбой не вызвать"
)]

use egui_host::{Frame, Host, HostApp, HostConfig, HostError, Waker, WindowCtl, testing};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct3D12::ID3D12Device5;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
use windows::core::Interface;

const SCENARIO: &str = "EGUI_HOST_FAULT_SCENARIO";
/// Кадров после сбоя, доказывающих, что окно снова рисует.
const RECOVERED: u64 = 5;

static DEVICE: Mutex<Option<wgpu::Device>> = Mutex::new(None);
static HWND_VALUE: AtomicIsize = AtomicIsize::new(0);
static LOST_CALLS: AtomicU32 = AtomicU32::new(0);
static EXITED: AtomicBool = AtomicBool::new(false);
static CALLBACK_PANIC: AtomicBool = AtomicBool::new(false);

/// Callback отрисовки: достаёт устройство хоста, а по требованию паникует, как
/// ошибка в коде приложения.
struct Probe;

impl egui_wgpu::CallbackTrait for Probe {
    fn prepare(
        &self,
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        *DEVICE.lock().unwrap() = Some(device.clone());
        assert!(!CALLBACK_PANIC.load(Ordering::Acquire), "ошибка callback");
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        _pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
    }
}

/// Настоящая потеря устройства, как при перезапуске драйвера: wgpu о ней ещё
/// не знает (`wgpu::Device::destroy` испортил бы устройство внутри wgpu, и
/// захват отказал бы раньше, чем начнётся рисование).
fn remove_device() {
    let device = DEVICE.lock().unwrap().take().expect("устройство хоста");
    // SAFETY: устройство живо (держим копию); сам `ID3D12Device` не освобождаем
    // и не сохраняем, `RemoveDevice` — документированный вызов для проверки
    // обработки потери.
    unsafe {
        let hal = device
            .as_hal::<wgpu::hal::api::Dx12>()
            .expect("устройство DX12");
        let d3d: ID3D12Device5 = hal.raw_device().cast().expect("ID3D12Device5");
        d3d.RemoveDevice();
    }
}

struct App {
    scenario: String,
    waker: Waker,
    /// Показанных кадров к моменту сбоя.
    fault_at: Option<u64>,
    counter: u64,
    adapter: String,
}

impl App {
    fn inject(&self, frame: &mut Frame) {
        match self.scenario.as_str() {
            "removed" => remove_device(),
            "callback" => CALLBACK_PANIC.store(true, Ordering::Release),
            "host" => testing::panic_in_next_paint(),
            s => {
                let n = s.strip_prefix("configure").expect("сценарий");
                testing::fail_next_surface_configures(n.parse().unwrap());
                frame.resize_to(egui::vec2(500.0, 400.0), false);
            }
        }
    }
}

impl HostApp for App {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        // Каждый кадр другой: иначе хост его законно пропустит.
        self.counter += 1;
        ui.label(format!("кадр {}", self.counter));
        let (_, rect) = ui.allocate_space(egui::vec2(20.0, 20.0));
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, Probe));
        let presents = frame.stats().presents;
        match self.fault_at {
            None if presents >= 3 => {
                self.fault_at = Some(presents);
                self.inject(frame);
            }
            Some(at) if presents >= at + RECOVERED => {
                // Иначе «восстановление» — молчаливый откат на WARP.
                assert_eq!(*frame.gpu().adapter, *self.adapter, "прежний адаптер");
                frame.exit();
            }
            _ => {}
        }
        self.waker.wake_after(Duration::from_millis(30));
    }

    fn background(&mut self, _ctx: &egui::Context, _win: &mut WindowCtl) {
        // Неисправный рендер (`Broken`) восстанавливается по данным.
        self.waker.wake_after(Duration::from_millis(100));
    }

    fn on_device_lost(&mut self, _ctx: &egui::Context) {
        LOST_CALLS.fetch_add(1, Ordering::AcqRel);
    }

    fn on_exit(&mut self) {
        EXITED.store(true, Ordering::Release);
    }
}

/// Тело сценария; в обычном прогоне (без переменной) ничего не делает.
#[test]
#[ignore = "внутренний: его запускают остальные тесты файла"]
fn child() {
    let Ok(scenario) = std::env::var(SCENARIO) else {
        return;
    };
    // Сторож: окно, застрявшее без кадров, само не закончит тест.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(25));
        eprintln!("не восстановилось за 25 с");
        std::process::exit(3);
    });
    let host = Host::<()>::new().expect("Host::new");
    let waker = host.waker();
    let name = scenario.clone();
    let config = HostConfig::new("egui-host gpu fault").size(egui::vec2(400.0, 300.0));
    if scenario == "callback" {
        // Отравленный хост кадров не рисует и ждёт закрытия окна.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(4));
            let hwnd = HWND(HWND_VALUE.load(Ordering::Acquire) as *mut _);
            // SAFETY: окно этого же процесса; сообщение лишь ставится в очередь.
            unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
        });
    }
    let r = host.run(config, move |cc| {
        let window = cc.native_window();
        if let RawWindowHandle::Win32(h) = window.window_handle().unwrap().as_raw() {
            HWND_VALUE.store(h.hwnd.get(), Ordering::Release);
        }
        App {
            scenario: name,
            waker,
            fault_at: None,
            counter: 0,
            adapter: cc.gpu.adapter.to_string(),
        }
    });
    let lost = LOST_CALLS.load(Ordering::Acquire);
    assert!(EXITED.load(Ordering::Acquire), "on_exit вызван");
    match (scenario.as_str(), r) {
        ("removed", Ok(_)) => assert_eq!(lost, 1, "одно пересоздание на одну потерю"),
        ("callback" | "host", Err(HostError::Panicked { message, app })) => {
            let want = if scenario == "host" {
                "внесённая паника хоста"
            } else {
                "ошибка callback"
            };
            assert!(message.contains(want), "{message}");
            assert!(app.is_some(), "приложение возвращено");
            assert_eq!(lost, 0, "ошибка кода — не потеря устройства");
        }
        (s, Ok(_)) if s.starts_with("configure") => {
            assert_eq!(lost, 0, "устройство исправно");
        }
        (s, Ok(_)) => panic!("{s}: ожидалась ошибка"),
        (s, Err(e)) => panic!("{s}: {e}"),
    }
}

fn run(scenario: &str) {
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
fn removed_device_is_recreated() {
    run("removed");
}

#[test]
#[ignore = "открывает окно"]
fn failed_configure_is_retried() {
    run("configure1");
}

#[test]
#[ignore = "открывает окно"]
fn failed_reconfigure_recreates_the_surface() {
    run("configure2");
}

/// Не удалась и настройка новой поверхности: у неё нет обработчика ошибок, и
/// захват без проверки паниковал бы внутри wgpu.
#[test]
#[ignore = "открывает окно"]
fn fresh_surface_that_failed_to_configure_is_not_acquired() {
    run("configure3");
}

#[test]
#[ignore = "открывает окно"]
fn panic_in_paint_callback_returns_the_app() {
    run("callback");
}

#[test]
#[ignore = "открывает окно"]
fn panic_inside_the_host_returns_the_app() {
    run("host");
}
