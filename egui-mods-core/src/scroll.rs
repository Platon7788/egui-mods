//! Прокрутка виртуальных списков: сколько колёсной дельты отдать родителю и
//! автопрокрутка по времени.
//!
//! Виджет со своей прокруткой ведёт себя как вложенный `ScrollArea` egui:
//! забирает из `smooth_scroll_delta` то, что прокрутил, а непрокрученный
//! остаток у края оставляет внешней прокрутке.

use egui::Ui;

/// Остаток колёсной дельты `delta` (px) для родителя после сдвига списка на
/// `moved_rows` строк (вниз — положительно). `at_edge` — список стоит у края
/// диапазона.
///
/// Внутри диапазона список забирает дельту целиком: иначе ошибка округления
/// (~1e-6) «прокручивала» родителя и снимала у него `stick_to_bottom`.
#[must_use]
pub fn wheel_rest(delta: f32, moved_rows: f64, at_edge: bool, row_h: f32) -> f32 {
    if !at_edge {
        return 0.0;
    }
    let used = (-moved_rows * f64::from(row_h)) as f32;
    let rest = delta - used;
    // Шум округления f32↔f64 — не прокрутка.
    if rest.abs() < 1e-3 { 0.0 } else { rest }
}

/// [`wheel_rest`] для позиции в `f64` строк: сдвиг `before` → `after` в
/// диапазоне `0..=max`.
#[must_use]
pub fn wheel_leftover(dy: f32, before: f64, after: f64, max: f64, row_h: f32) -> f32 {
    wheel_rest(dy, after - before, !(after > 0.0 && after < max), row_h)
}

/// Оставить внешней прокрутке вертикальный остаток `rest` (px).
pub fn leave_wheel_y(ui: &Ui, rest: f32) {
    ui.input_mut(|i| i.smooth_scroll_delta.y = rest);
}

/// Оставить внешней прокрутке горизонтальный остаток `rest` (px).
pub fn leave_wheel_x(ui: &Ui, rest: f32) {
    ui.input_mut(|i| i.smooth_scroll_delta.x = rest);
}

/// Длительность кадра для движения по времени: `stable_dt`, не больше
/// 0,1 с — после паузы без кадров список не прыгает; не число — ноль.
#[must_use]
pub fn frame_dt(ui: &Ui) -> f64 {
    f64::from(crate::sanitize::finite_or(ui.input(|i| i.stable_dt), 0.0)).clamp(0.0, 0.1)
}

/// Сдвиг автопрокрутки за этот кадр при скорости `rows_per_sec` строк/с:
/// не зависит от частоты кадров. Перерисовку просит вызывающий — и только
/// если список действительно сдвинулся.
#[must_use]
pub fn autoscroll_rows(ui: &Ui, rows_per_sec: f64) -> f64 {
    crate::sanitize::finite_or(rows_per_sec, 0.0) * frame_dt(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_the_range_the_list_takes_the_whole_delta() {
        // 0.1 строки прокрутки давали остаток ~1e-6 родителю.
        assert_eq!(wheel_leftover(-3.3, 10.0, 10.15, 100.0, 22.0), 0.0);
        assert_eq!(wheel_leftover(7.0, 10.0, 9.6818181, 100.0, 22.0), 0.0);
    }

    #[test]
    fn at_an_edge_the_unscrolled_rest_goes_to_the_parent() {
        // Вниз на 100 px, а до конца было 2 строки по 20 px: 60 px родителю.
        assert_eq!(wheel_leftover(-100.0, 98.0, 100.0, 100.0, 20.0), -60.0);
        // Уже у верха: всё родителю.
        assert_eq!(wheel_leftover(30.0, 0.0, 0.0, 100.0, 20.0), 30.0);
    }

    #[test]
    fn autoscroll_distance_depends_on_time_not_on_frame_count() {
        let distance = |fps: f64| {
            let ctx = egui::Context::default();
            let mut sum = 0.0;
            // Первые кадры устанавливают `stable_dt`; настоящий интервал egui
            // отдаёт только при непрерывной перерисовке.
            for i in 0..(fps as usize + 3) {
                let raw = egui::RawInput {
                    time: Some(i as f64 / fps),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    ui.ctx().request_repaint();
                    if i >= 3 {
                        sum += autoscroll_rows(ui, 30.0);
                    }
                });
                out.textures_delta.clear();
            }
            sum
        };
        let (slow, fast) = (distance(30.0), distance(240.0));
        assert!((slow - 30.0).abs() < 1.0, "{slow}");
        assert!((fast - 30.0).abs() < 1.0, "{fast}");
    }
}
