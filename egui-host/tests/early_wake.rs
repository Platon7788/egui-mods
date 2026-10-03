//! Пробуждение между `Host::new()` и `Host::run(..)` не должно подвешивать
//! хост (баг E-NxT: заставка рисуется и всё замирает). Здесь `wake()`
//! вызывается синхронно до `run`. Запуск:
//! `cargo test -p egui-host --all-features --test early_wake -- --ignored --test-threads=1`.
//! (Отдельный файл: `Host::new` допускается один раз на процесс.)

#[path = "common/early_app.rs"]
mod early_app;

use early_app::{Animating, assert_ran, watchdog};
use egui_host::Host;

#[test]
#[ignore = "открывает окно, идёт около 2 с"]
fn wake_before_run_does_not_wedge() {
    watchdog("wake до run");
    let host = Host::<()>::new().expect("Host::new");
    let waker = host.waker();
    waker.wake();
    waker.wake_after(std::time::Duration::from_millis(
        std::env::var("EARLY_WAKE_AFTER_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100000),
    ));
    early_app::maybe_pump();
    std::thread::sleep(std::time::Duration::from_millis(
        std::env::var("EARLY_WAKE_GAP_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
    ));
    let app = host
        .run(early_app::config("egui-host early-wake"), |_| {
            Animating::new()
        })
        .unwrap_or_else(|e| panic!("run: {e}"));
    assert_ran(&app);
}
