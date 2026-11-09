//! Сборка синтетических событий ввода.
//!
//! Последовательности (`click`, `press`, `key`, …) возвращают `Vec<Event>`
//! для одного кадра; одиночные события (`pointer_button`, `key_event`,
//! `wheel`) — чтобы собрать нестандартную последовательность руками.

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};

/// Нажатие (`pressed = true`) или отпускание кнопки мыши в `pos`.
#[must_use]
pub fn pointer_button(pos: Pos2, button: PointerButton, pressed: bool, m: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: m,
    }
}

/// Клик кнопкой `button` за один кадр: движение в `pos`, нажатие,
/// отпускание.
#[must_use]
pub fn click_button(pos: Pos2, button: PointerButton, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        pointer_button(pos, button, true, m),
        pointer_button(pos, button, false, m),
    ]
}

/// Клик основной кнопкой за один кадр: движение в `pos`, нажатие,
/// отпускание.
#[must_use]
pub fn click(pos: Pos2, m: Modifiers) -> Vec<Event> {
    click_button(pos, PointerButton::Primary, m)
}

/// Клик правой кнопкой за один кадр.
#[must_use]
pub fn right_click(pos: Pos2, m: Modifiers) -> Vec<Event> {
    click_button(pos, PointerButton::Secondary, m)
}

/// Два клика основной кнопкой в одном кадре — egui распознаёт двойной
/// клик, если между нажатиями меньше `max_double_click_delay` (0.3 с);
/// в одном кадре интервал нулевой.
#[must_use]
pub fn double_click(pos: Pos2, m: Modifiers) -> Vec<Event> {
    let mut v = click(pos, m);
    v.extend(click(pos, m).into_iter().skip(1));
    v
}

/// Движение в `pos` и нажатие основной кнопки (без отпускания).
#[must_use]
pub fn press(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        pointer_button(pos, PointerButton::Primary, true, m),
    ]
}

/// Движение в `pos` и отпускание основной кнопки.
#[must_use]
pub fn release(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        pointer_button(pos, PointerButton::Primary, false, m),
    ]
}

/// Событие касания фазы `phase` (устройство 0, палец 0).
fn touch_event(pos: Pos2, phase: TouchPhase) -> Event {
    Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(0),
        phase,
        pos,
        force: None,
    }
}

/// Начало касания так, как его шлёт `egui-winit`: `Event::Touch`, затем
/// `PointerMoved` и нажатие основной кнопки (одним кадром).
#[must_use]
pub fn touch_start(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        touch_event(pos, TouchPhase::Start),
        Event::PointerMoved(pos),
        pointer_button(pos, PointerButton::Primary, true, m),
    ]
}

/// Движение пальца: `Event::Touch` и `PointerMoved`.
#[must_use]
pub fn touch_move(pos: Pos2) -> Vec<Event> {
    vec![touch_event(pos, TouchPhase::Move), Event::PointerMoved(pos)]
}

/// Конец касания, как у `egui-winit`: `Event::Touch`, отпускание основной
/// кнопки и `PointerGone` — всё в одном кадре (палец убран с экрана,
/// указателя больше нет).
#[must_use]
pub fn touch_end(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        touch_event(pos, TouchPhase::End),
        pointer_button(pos, PointerButton::Primary, false, m),
        Event::PointerGone,
    ]
}

/// Тап одним кадром: начало и конец касания в `pos`.
#[must_use]
pub fn tap(pos: Pos2, m: Modifiers) -> Vec<Event> {
    let mut v = touch_start(pos, m);
    v.extend(touch_end(pos, m));
    v
}

/// Одиночное событие клавиши (`repeat = false`).
#[must_use]
pub fn key_event(key: Key, pressed: bool, m: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: m,
    }
}

/// Нажатие и отпускание клавиши в одном кадре. Отдельное отпускание
/// важно: без него следующее нажатие той же клавиши egui считает
/// автоповтором.
#[must_use]
pub fn key(key: Key, m: Modifiers) -> Vec<Event> {
    vec![key_event(key, true, m), key_event(key, false, m)]
}

/// Ввод текста (`Event::Text`).
#[must_use]
pub fn text(s: &str) -> Vec<Event> {
    vec![Event::Text(s.to_owned())]
}

/// Прокрутка колесом на `delta` точек (`MouseWheelUnit::Point`,
/// `TouchPhase::Move`, `MouseWheelSource::Wheel`).
#[must_use]
pub fn wheel(delta: Vec2, m: Modifiers) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta,
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences_have_expected_shape() {
        let p = Pos2::new(3.0, 4.0);
        assert_eq!(click(p, Modifiers::NONE).len(), 3);
        assert_eq!(
            double_click(p, Modifiers::NONE),
            vec![
                Event::PointerMoved(p),
                pointer_button(p, PointerButton::Primary, true, Modifiers::NONE),
                pointer_button(p, PointerButton::Primary, false, Modifiers::NONE),
                pointer_button(p, PointerButton::Primary, true, Modifiers::NONE),
                pointer_button(p, PointerButton::Primary, false, Modifiers::NONE),
            ]
        );
        assert_eq!(
            key(Key::A, Modifiers::CTRL),
            vec![
                key_event(Key::A, true, Modifiers::CTRL),
                key_event(Key::A, false, Modifiers::CTRL)
            ]
        );
        assert!(matches!(
            right_click(p, Modifiers::NONE)[1],
            Event::PointerButton {
                button: PointerButton::Secondary,
                pressed: true,
                ..
            }
        ));
    }

    #[test]
    fn double_click_is_recognized() {
        let rig = crate::Rig::new([200.0, 100.0]).warmed_up();
        let rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let dbl = std::cell::Cell::new(false);
        let show = |ui: &mut egui::Ui| {
            let r = ui.allocate_response(Vec2::splat(40.0), egui::Sense::click());
            rect.set(r.rect);
            dbl.set(dbl.get() | r.double_clicked());
        };
        rig.frame(vec![], show);
        rig.frame(double_click(rect.get().center(), Modifiers::NONE), show);
        assert!(dbl.get());
    }
}
