//! Неизменные кадры не доходят до GPU. Запуск:
//! `cargo test -p egui-host --test unchanged -- --ignored`.
//! (Отдельный файл: `Host::new` допускается один раз на процесс.)
//!
//! UI статичен, но каждый проход просит следующий (`request_repaint`), как при
//! наведении указателя или анимации наведения. Проходов много, а показан
//! должен быть почти только первый кадр. Затем UI меняется — кадр обязан
//! показаться.

use egui_host::{Frame, Host, HostApp, HostConfig, HostStats};

/// Сколько статичных проходов до изменения.
const STATIC_PASSES: u64 = 40;
/// Сколько проходов после изменения.
const AFTER_PASSES: u64 = 6;

#[derive(Default)]
struct Static {
    calls: u64,
    before: Option<HostStats>,
    after: Option<HostStats>,
}

impl HostApp for Static {
    type Msg = ();

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.calls += 1;
        let changed = self.calls > STATIC_PASSES;
        if self.calls == STATIC_PASSES + 1 {
            self.before = Some(frame.stats().clone());
        }
        ui.label(if changed {
            "изменено"
        } else {
            "статично"
        });
        if self.calls >= STATIC_PASSES + AFTER_PASSES {
            self.after = Some(frame.stats().clone());
            frame.exit();
        } else {
            ui.ctx().request_repaint();
        }
    }
}

#[test]
#[ignore = "открывает окно, идёт около 1 с"]
fn identical_frames_skip_the_gpu() {
    let host = Host::<()>::new().expect("Host::new");
    let app = host
        .run(HostConfig::new("egui-host unchanged"), |_| {
            Static::default()
        })
        .unwrap_or_else(|e| panic!("run: {e}"));
    let before = app.before.expect("статичная фаза завершилась");
    let after = app.after.expect("изменение отрисовано");
    println!(
        "до изменения: frames={} presents={} unchanged={} skipped={}; \
         после: frames={} presents={} unchanged={} skipped={}",
        before.frames,
        before.presents,
        before.unchanged,
        before.skipped,
        after.frames,
        after.presents,
        after.unchanged,
        after.skipped
    );
    // Учёт: каждый проход либо показан, либо пропущен как неизменный, либо не
    // состоялся из-за поверхности.
    assert_eq!(
        before.frames,
        before.presents + before.unchanged + before.skipped,
        "каждый проход учтён ровно один раз"
    );
    // Окно в первые проходы устаканивает раскладку (несколько кадров нужны),
    // но дальше кадры совпадают.
    assert!(
        before.unchanged >= STATIC_PASSES / 2,
        "статичные проходы пропускаются: unchanged={}",
        before.unchanged
    );
    assert!(
        before.presents <= STATIC_PASSES / 2,
        "показано немного: presents={}",
        before.presents
    );
    assert_eq!(
        after.frames,
        after.presents + after.unchanged + after.skipped,
        "инвариант frames = presents + unchanged + skipped"
    );
    assert_eq!(after.skipped, 0, "ошибок поверхности нет");
    assert!(
        after.presents > before.presents,
        "изменение показано: {} -> {}",
        before.presents,
        after.presents
    );
    assert!(!after.drawn || after.presents > 0);
}
