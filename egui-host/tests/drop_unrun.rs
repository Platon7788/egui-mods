//! `Host::new()` без `run` и сразу `drop`: возврат без паники и без зависания
//! (рабочий поток прогрева GPU дожидается один раз, а не бросается на выходе
//! из процесса посреди инициализации драйвера). Отдельный файл: `Host::new`
//! допускается один раз на процесс.

use std::time::{Duration, Instant};

use egui_host::Host;

#[test]
fn new_then_drop_returns_promptly() {
    let t0 = Instant::now();
    let host = Host::<()>::new().expect("Host::new");
    drop(host);
    let took = t0.elapsed();
    assert!(
        took < Duration::from_secs(10),
        "drop без run завис: {took:?}"
    );
}
