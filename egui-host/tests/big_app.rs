//! Приложение в сотни килобайт не должно зависеть от размера стека:
//! хост кладёт его в `Box` сразу после `create` и больше не перекладывает.
//!
//! Свойство осмысленно в debug-сборке: в release оптимизатор сам убирает
//! лишние копии, и тест проходил бы и без исправления. Тест идёт через
//! `Harness`; путь `Runner` (create → exiting → run) покрыт ревью, а не
//! тестом: ему нужно настоящее окно.
#![cfg(feature = "testing")]
// Только ради `zeroed` в `Big::new` (см. комментарий там).
#![allow(unsafe_code)]
use egui_host::{Frame, HostApp, testing::Harness};
use std::time::Duration;

/// 128 КБ. `create` возвращает `A` по значению, поэтому один-два экземпляра в
/// кадре пользовательского кода неизбежны (в debug-сборке даже `mem::zeroed`
/// держит временный массив: при 256 КБ переполняется сам `create` на 512 КБ).
/// Хост не вправе добавлять копии: до исправления `create` → `set_app` → поля
/// давали ещё несколько и поток переполнялся.
const BIG: usize = 128 * 1024;
/// Стек 512 КБ: четыре копии приложения не поместятся.
const STACK: usize = 512 * 1024;

struct Big {
    buf: [u8; BIG],
    frames: u32,
}

impl Big {
    /// Строится прямо в месте возврата: литерал `Big { buf: [0; BIG], .. }` в
    /// debug-сборке создал бы ещё и временный массив.
    fn new() -> Self {
        // SAFETY: нули – допустимое значение для `[u8; _]` и `u32`.
        unsafe { std::mem::zeroed() }
    }
}

impl HostApp for Big {
    type Msg = ();
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        self.frames += 1;
        self.buf[self.frames as usize] = 1;
        ui.label("big");
    }
}

#[test]
fn big_app_does_not_need_big_stack() {
    let t = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(|| {
            let mut h = Harness::new(|_, _, _| Big::new());
            h.advance(Duration::from_secs(1));
            assert!(h.app().frames > 0);
            assert_eq!(h.app().buf[1], 1);
            h.close();
            drop(h);
        })
        .unwrap();
    t.join()
        .expect("поток со стеком 512 КБ не должен переполниться");
}
