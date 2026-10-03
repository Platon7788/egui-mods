//! `Host::with_gpu(..)` без `run` и сразу `drop`: возврат без паники и без
//! зависания (рабочий поток полного прогрева GPU дожидается один раз).
//! Отдельный файл: `Host::new`/`with_gpu` допускается один раз на процесс.

use std::time::{Duration, Instant};

use egui_host::{GpuConfig, Host};

#[test]
fn with_gpu_then_drop_returns_promptly() {
    let t0 = Instant::now();
    let host = Host::<()>::with_gpu(GpuConfig::default(), false).expect("Host::with_gpu");
    drop(host);
    let took = t0.elapsed();
    assert!(
        took < Duration::from_secs(10),
        "drop без run завис: {took:?}"
    );
}
