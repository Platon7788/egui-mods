//! Общий разбор pointer-событий кадра для виджетов-таблиц, деревьев и жестов.
//!
//! egui отдаёт отпускание кнопки как `Event::PointerButton { pressed: false }`
//! с координатой самого события. Эта координата авторитетна: более поздний
//! hover в том же кадре не меняет адрес жеста. Виджеты (drag-and-drop,
//! ресайз колонок, цель сброса) везде берут **первое** отпускание кадра,
//! поэтому правило живёт здесь, а не копируется.
use egui::{Event, InputState, PointerButton, Pos2};

/// Первое отпускание кнопки мыши в событиях кадра: кнопка и её координата.
#[must_use]
pub fn first_release(input: &InputState) -> Option<(PointerButton, Pos2)> {
    first_release_in(&input.events)
}

/// [`first_release`] по произвольному списку событий.
#[must_use]
pub fn first_release_in(events: &[Event]) -> Option<(PointerButton, Pos2)> {
    events.iter().find_map(|event| match event {
        Event::PointerButton {
            pos,
            button,
            pressed: false,
            ..
        } => Some((*button, *pos)),
        _ => None,
    })
}

/// Первое отпускание кадра, разобранное для жестов основной кнопки.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PrimaryRelease {
    /// Координата отпускания **основной** кнопки, если первым было оно.
    pub primary: Option<Pos2>,
    /// Первым отпущена другая кнопка: жест основной кнопки отменяется.
    pub other: bool,
}

impl PrimaryRelease {
    /// Разобрать первое отпускание кадра.
    #[must_use]
    pub fn of(input: &InputState) -> Self {
        Self::from_first(first_release(input))
    }

    /// Разобрать уже найденное первое отпускание.
    #[must_use]
    pub fn from_first(first: Option<(PointerButton, Pos2)>) -> Self {
        Self {
            primary: first
                .filter(|(button, _)| *button == PointerButton::Primary)
                .map(|(_, pos)| pos),
            other: first.is_some_and(|(button, _)| button != PointerButton::Primary),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    fn release(button: PointerButton, x: f32) -> Event {
        Event::PointerButton {
            pos: Pos2::new(x, 0.0),
            button,
            pressed: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn first_release_wins_and_presses_are_ignored() {
        let press = Event::PointerButton {
            pos: Pos2::ZERO,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let events = [
            press,
            release(PointerButton::Secondary, 1.0),
            release(PointerButton::Primary, 2.0),
        ];
        assert_eq!(
            first_release_in(&events),
            Some((PointerButton::Secondary, Pos2::new(1.0, 0.0)))
        );
        assert_eq!(first_release_in(&events[..1]), None);
        assert_eq!(first_release_in(&[]), None);
    }

    #[test]
    fn primary_release_splits_primary_from_foreign() {
        let primary = first_release_in(&[release(PointerButton::Primary, 3.0)]);
        assert_eq!(
            PrimaryRelease::from_first(primary),
            PrimaryRelease {
                primary: Some(Pos2::new(3.0, 0.0)),
                other: false
            }
        );
        let secondary = first_release_in(&[
            release(PointerButton::Secondary, 1.0),
            release(PointerButton::Primary, 2.0),
        ]);
        assert_eq!(
            PrimaryRelease::from_first(secondary),
            PrimaryRelease {
                primary: None,
                other: true
            }
        );
        assert_eq!(PrimaryRelease::from_first(None), PrimaryRelease::default());
    }
}
