//! Окно раскладки пути `Virtual`: галлеи только видимых строк (с небольшим
//! запасом) и вытеснение давно не показанных.
//!
//! Ключ записи — номер строки; всё, от чего зависит раскладка (текст, язык,
//! цвета, шрифт, масштаб, атлас, ревизия слоя перекраски `spans`), проверяет
//! владелец окна и при смене
//! очищает окно целиком. Вытеснение — по давности показа (LRU): строки
//! текущего кадра не вытесняются никогда, поэтому окно не «мигает».

use egui::Galley;
use std::collections::HashMap;
use std::sync::Arc;

/// Разложенная строка окна.
struct Slot {
    galley: Arc<Galley>,
    /// Отброшенные токены строки (некорректный пользовательский лексер).
    invalid: usize,
    /// Кадр последнего показа.
    used: u64,
}

#[derive(Default)]
pub(super) struct LineWindow {
    slots: HashMap<usize, Slot>,
    /// Счётчик кадров для давности показа.
    frame: u64,
    /// Буфер кандидатов на вытеснение (ёмкость переиспользуется).
    victims: Vec<(u64, usize)>,
}

impl LineWindow {
    /// Сколько строк держать сверх показанных в кадре: вдвое больше
    /// видимых, но не меньше `MIN_SPARE`.
    const MIN_SPARE: usize = 128;

    pub fn clear(&mut self) {
        self.slots.clear();
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Начать кадр: строки, полученные через [`Self::get`] дальше, считаются
    /// показанными в нём.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Галлея строки, если она в окне; отмечает строку показанной.
    pub fn get(&mut self, line: usize) -> Option<&Arc<Galley>> {
        let frame = self.frame;
        self.slots.get_mut(&line).map(|slot| {
            slot.used = frame;
            &slot.galley
        })
    }

    pub fn contains(&self, line: usize) -> bool {
        self.slots.contains_key(&line)
    }

    pub fn insert(&mut self, line: usize, galley: Arc<Galley>, invalid: usize) {
        let used = self.frame;
        self.slots.insert(
            line,
            Slot {
                galley,
                invalid,
                used,
            },
        );
    }

    /// Отброшенные токены строк `lines`, которые есть в окне.
    pub fn invalid_in(&self, lines: std::ops::Range<usize>) -> usize {
        lines
            .filter_map(|line| self.slots.get(&line))
            .map(|slot| slot.invalid)
            .sum()
    }

    /// Вытеснить давно не показанные строки, если окно переросло
    /// `shown + запас` вдвое; строки текущего кадра остаются.
    pub fn evict(&mut self, shown: usize) {
        let keep = shown + (2 * shown).max(Self::MIN_SPARE);
        if self.slots.len() <= 2 * keep {
            return;
        }
        let frame = self.frame;
        self.victims.clear();
        self.victims.extend(
            self.slots
                .iter()
                .filter(|(_, slot)| slot.used != frame)
                .map(|(&line, slot)| (slot.used, line)),
        );
        let excess = self.slots.len().saturating_sub(keep);
        if excess < self.victims.len() {
            self.victims.select_nth_unstable(excess);
        }
        for &(_, line) in self.victims.iter().take(excess) {
            self.slots.remove(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn galley() -> Arc<Galley> {
        let rig = egui_test_rig::Rig::new([100.0, 100.0]);
        let mut galley = None;
        rig.frame(vec![], |ui| {
            galley = Some(ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    "x".into(),
                    egui::FontId::monospace(14.0),
                    egui::Color32::WHITE,
                )
            }));
        });
        galley.unwrap()
    }

    #[test]
    fn eviction_keeps_lines_of_the_current_frame_and_drops_the_oldest() {
        let g = galley();
        let mut window = LineWindow::default();
        // Кадры 1..=10: по 100 строк, каждая — новая.
        for frame in 0..10 {
            window.begin_frame();
            for line in frame * 100..frame * 100 + 100 {
                window.insert(line, g.clone(), 0);
            }
            window.evict(100);
        }
        // Предел: 100 показанных + 200 запаса, вытеснение — при росте вдвое.
        assert!(window.len() <= 600, "{}", window.len());
        for line in 900..1000 {
            assert!(window.contains(line), "строка текущего кадра {line}");
        }
        assert!(!window.contains(0), "самая старая вытеснена");
        // Показ старой строки обновляет её давность.
        window.begin_frame();
        let kept = (0..900).rev().find(|&l| window.contains(l)).unwrap();
        assert!(window.get(kept).is_some());
        window.clear();
        assert_eq!(window.len(), 0);
    }
}
