//! История переходов (Alt+← / Alt+→, Esc/Backspace).
//!
//! Якорь — **адрес**, а не индекс строки: при стриминге/переанализе
//! индексы плывут, адреса — нет. `viewport_offset` восстанавливает ту же
//! визуальную позицию строки в окне, чтобы «назад» возвращал ровно ту
//! картинку, с которой ушли.

/// Точка истории.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub address: u64,
    /// Строк от верха body до строки курсора на момент ухода.
    pub viewport_offset: usize,
}

/// Двусторонний стек с ограничением глубины.
#[derive(Clone, Debug)]
pub struct NavigationHistory {
    back: Vec<Anchor>,
    forward: Vec<Anchor>,
    cap: usize,
}

impl Default for NavigationHistory {
    fn default() -> Self {
        Self::new(100)
    }
}

impl NavigationHistory {
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
            cap: cap.max(1),
        }
    }

    /// Запомнить точку, с которой уходим. Ветка «вперёд» сбрасывается —
    /// как в браузере.
    pub fn push(&mut self, a: Anchor) {
        // Не дублируем подряд одну и ту же точку (Enter-Enter на месте).
        if self.back.last() == Some(&a) {
            return;
        }
        self.forward.clear();
        self.back.push(a);
        if self.back.len() > self.cap {
            let excess = self.back.len() - self.cap;
            self.back.drain(..excess);
        }
    }

    /// Назад: текущая точка уходит во «вперёд», возвращается предыдущая.
    pub fn back(&mut self, current: Anchor) -> Option<Anchor> {
        let prev = self.back.pop()?;
        self.forward.push(current);
        if self.forward.len() > self.cap {
            let excess = self.forward.len() - self.cap;
            self.forward.drain(..excess);
        }
        Some(prev)
    }

    /// Вперёд: симметрично `back`.
    pub fn forward(&mut self, current: Anchor) -> Option<Anchor> {
        let next = self.forward.pop()?;
        self.back.push(current);
        Some(next)
    }

    #[must_use]
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    #[must_use]
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.back.len() + self.forward.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(addr: u64) -> Anchor {
        Anchor {
            address: addr,
            viewport_offset: 3,
        }
    }

    #[test]
    fn push_then_back_returns_previous() {
        let mut h = NavigationHistory::new(10);
        h.push(a(1));
        assert_eq!(h.back(a(2)), Some(a(1)));
        assert!(!h.can_back());
        assert!(h.can_forward());
    }

    #[test]
    fn back_pushes_current_to_forward() {
        let mut h = NavigationHistory::new(10);
        h.push(a(1));
        h.back(a(2));
        assert_eq!(h.forward(a(1)), Some(a(2)));
        assert_eq!(h.back(a(2)), Some(a(1)));
    }

    #[test]
    fn push_clears_forward() {
        let mut h = NavigationHistory::new(10);
        h.push(a(1));
        h.back(a(2));
        h.push(a(3));
        assert!(!h.can_forward());
    }

    #[test]
    fn cap_trims_oldest() {
        let mut h = NavigationHistory::new(3);
        for i in 0..10 {
            h.push(a(i));
        }
        assert_eq!(h.len(), 3);
        assert_eq!(h.back(a(99)), Some(a(9)));
        assert_eq!(h.back(a(9)), Some(a(8)));
        assert_eq!(h.back(a(8)), Some(a(7)));
        assert_eq!(h.back(a(7)), None);
    }

    #[test]
    fn push_dedups_consecutive() {
        let mut h = NavigationHistory::new(10);
        h.push(a(1));
        h.push(a(1));
        assert_eq!(h.len(), 1);
    }
}
