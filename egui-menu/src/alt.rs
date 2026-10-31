//! Активация меню «касанием» Alt, как в нативных меню Windows.

/// Автомат «Alt нажали и отпустили, между ними ничего не было».
///
/// Кадр за кадром получает состояние Alt и признак «в этом кадре был другой
/// ввод» (клавиша, текст, нажатие кнопки мыши). Alt+клавиша — это сочетание,
/// а не касание: оно меню не активирует.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AltTracker {
    held: bool,
    armed: bool,
}

impl AltTracker {
    /// Обновляет автомат; `true` — в этом кадре Alt отпущен «чисто».
    pub fn update(&mut self, alt_down: bool, other_input: bool) -> bool {
        if other_input {
            self.armed = false;
        }
        if alt_down && !self.held {
            self.armed = !other_input;
        }
        let tap = !alt_down && self.held && self.armed;
        if !alt_down {
            self.armed = false;
        }
        self.held = alt_down;
        tap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_press_and_release_is_a_tap() {
        let mut t = AltTracker::default();
        assert!(!t.update(true, false));
        assert!(!t.update(true, false));
        assert!(t.update(false, false));
        // Повторно не срабатывает.
        assert!(!t.update(false, false));
    }

    #[test]
    fn chord_is_not_a_tap() {
        let mut t = AltTracker::default();
        assert!(!t.update(true, false));
        assert!(!t.update(true, true)); // Alt+F
        assert!(!t.update(false, false));
        // Нажатие вместе с клавишей в одном кадре.
        assert!(!t.update(true, true));
        assert!(!t.update(false, false));
    }

    #[test]
    fn click_while_held_cancels() {
        let mut t = AltTracker::default();
        t.update(true, false);
        t.update(true, true); // Alt+клик
        assert!(!t.update(false, false));
        // Следующее касание снова работает.
        t.update(true, false);
        assert!(t.update(false, false));
    }

    #[test]
    fn release_with_other_input_in_the_same_frame_is_not_a_tap() {
        let mut t = AltTracker::default();
        t.update(true, false);
        assert!(!t.update(false, true));
    }
}
