//! Как `early_wake`, но `wake()` приходит из потока, запущенного прямо перед
//! `run` (E-NxT: поток SDK лицензий), с небольшим разбросом задержки.
//! Запуск: `cargo test -p egui-host --all-features --test early_wake_thread -- --ignored --test-threads=1`.

#[path = "common/early_app.rs"]
mod early_app;

use early_app::{Animating, assert_ran, watchdog};
use egui_host::Host;
use std::time::Duration;

#[test]
#[ignore = "открывает окно, идёт около 2 с"]
fn wake_from_thread_during_run_does_not_wedge() {
    watchdog("wake из потока");
    let host = Host::<()>::new().expect("Host::new");
    let waker = host.waker();
    let jitter: u64 = std::env::var("EARLY_WAKE_JITTER_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(150);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(jitter));
        waker.wake();
        let storm: u64 = std::env::var("EARLY_WAKE_STORM_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let t0 = std::time::Instant::now();
        while t0.elapsed() < Duration::from_millis(storm) {
            std::thread::sleep(Duration::from_micros(300));
            waker.wake();
        }
    });
    let app = host
        .run(early_app::config("egui-host early-wake-thread"), |_| {
            let create_ms: u64 = std::env::var("EARLY_WAKE_CREATE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            std::thread::sleep(Duration::from_millis(create_ms));
            Animating::new()
        })
        .unwrap_or_else(|e| panic!("run: {e}"));
    assert_ran(&app);
}
