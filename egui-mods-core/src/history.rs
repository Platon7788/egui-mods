//! История переходов (Alt+← / Alt+→, Esc/Backspace).
//!
//! [`NavigationHistory<A>`] обобщена по типу якоря: адресные виджеты
//! (`egui-hex`, `egui-listing`) хранят [`Anchor`]; профилировщик хранит окно
//! времени, дерево — свой путь.
//!
//! Для адресных виджетов якорь — **адрес**, а не индекс строки: при
//! стриминге/переанализе индексы плывут, адреса — нет. `viewport_offset`
//! восстанавливает ту же визуальную позицию строки в окне, чтобы «назад»
//! возвращал ровно ту картинку, с которой ушли.

/// Адресная точка истории (адресный якорь для hex/listing).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub address: u64,
    /// Строк от верха body до строки курсора на момент ухода.
    pub viewport_offset: usize,
}

/// Двусторонний стек с ограничением глубины над якорем `A`.
///
/// `A` — любой тип точки: адрес ([`Anchor`]), окно времени,
/// путь в дереве. [`Self::push`] (отсев повтора подряд) требует
/// `PartialEq`; остальным методам ограничения не нужны.
#[derive(Clone, Debug)]
pub struct NavigationHistory<A> {
    back: Vec<A>,
    forward: Vec<A>,
    cap: usize,
    /// Общий предел обеих сторон; `None` — предел `cap` на каждую.
    total: Option<usize>,
}

impl<A> Default for NavigationHistory<A> {
    fn default() -> Self {
        Self::new(100)
    }
}

impl<A: PartialEq> NavigationHistory<A> {
    /// Запомнить точку, с которой уходим. Ветка «вперёд» сбрасывается —
    /// как в браузере, в том числе при дедупликации вершины `back`.
    pub fn push(&mut self, a: A) {
        // Не дублируем подряд одну и ту же точку (Enter-Enter на месте).
        let duplicate = self.back.last() == Some(&a);
        self.forward.clear();
        if duplicate {
            return;
        }
        self.back.push(a);
        self.trim();
    }
}

/// Убрать `excess` самых дальних (первых) точек стека.
fn drop_oldest<A>(stack: &mut Vec<A>, excess: usize) {
    if excess > 0 {
        stack.drain(..excess.min(stack.len()));
    }
}

impl<A> NavigationHistory<A> {
    /// Пустая история глубиной `cap` в каждую сторону (`0` → `1`).
    #[must_use]
    pub fn new(cap: usize) -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
            cap: cap.max(1),
            total: None,
        }
    }

    /// Привести стеки к действующему пределу, теряя самые дальние точки.
    fn trim(&mut self) {
        let Some(total) = self.total else {
            for stack in [&mut self.back, &mut self.forward] {
                let excess = stack.len().saturating_sub(self.cap);
                drop_oldest(stack, excess);
            }
            return;
        };
        let mut excess = self.len().saturating_sub(total);
        // Сначала укорачивается длинная сторона (до длины короткой),
        // остаток делится поровну.
        let gap = self.back.len().abs_diff(self.forward.len()).min(excess);
        if self.back.len() > self.forward.len() {
            drop_oldest(&mut self.back, gap);
        } else {
            drop_oldest(&mut self.forward, gap);
        }
        excess -= gap;
        drop_oldest(&mut self.forward, excess.div_ceil(2));
        drop_oldest(&mut self.back, excess / 2);
    }

    /// Глубина истории в каждую сторону.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// Изменить глубину в каждую сторону (`0` → `1`).
    ///
    /// При уменьшении удаляются самые дальние точки обоих стеков;
    /// ближайшие переходы и их порядок сохраняются. Увеличение глубины
    /// не меняет накопленную историю и не восстанавливает удаленные точки.
    pub fn set_capacity(&mut self, cap: usize) {
        self.cap = cap.max(1);
        self.trim();
    }

    /// Общий предел точек обеих сторон, если задан.
    #[must_use]
    pub fn total_capacity(&self) -> Option<usize> {
        self.total
    }

    /// Общий предел вместо предела на каждую сторону (`Some(0)` → `Some(1)`);
    /// `None` (по умолчанию) возвращает предел [`Self::capacity`] на сторону.
    ///
    /// Пока общий предел задан, глубина стороны не действует. При
    /// уменьшении теряются самые дальние точки более длинной стороны.
    pub fn set_total_capacity(&mut self, total: Option<usize>) {
        self.total = total.map(|t| t.max(1));
        self.trim();
    }

    /// Оставить только точки, для которых `keep` вернул `true`, в обеих
    /// сторонах; порядок остальных сохраняется. Например, убрать записи
    /// закрытой вкладки. Возвращает число удалённых точек.
    ///
    /// Соседние одинаковые точки, сошедшиеся после удаления, не склеиваются:
    /// сравнение якорей здесь не требуется.
    pub fn retain(&mut self, mut keep: impl FnMut(&A) -> bool) -> usize {
        let before = self.len();
        self.back.retain(&mut keep);
        self.forward.retain(&mut keep);
        before - self.len()
    }

    /// Точки «назад», начиная с ближайшей.
    pub fn iter_back(&self) -> impl DoubleEndedIterator<Item = &A> + ExactSizeIterator {
        self.back.iter().rev()
    }

    /// Точки «вперёд», начиная с ближайшей.
    pub fn iter_forward(&self) -> impl DoubleEndedIterator<Item = &A> + ExactSizeIterator {
        self.forward.iter().rev()
    }

    /// Все точки в порядке посещения: от самой старой «назад» до самой
    /// дальней «вперёд». Текущей позиции в истории нет — она между сторонами.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &A> {
        self.back.iter().chain(self.forward.iter().rev())
    }

    /// [`Self::back`] с пропуском недоступных точек: шаг к ближайшей, для
    /// которой `resolve` вернул `Some`.
    ///
    /// Пропущенные точки не теряются, а уходят во «вперёд» вместе с текущей:
    /// адрес может снова стать доступным. Если не подошла ни одна,
    /// история не меняется и возвращается `None`; отличить это от пустой
    /// истории можно по [`Self::can_back`].
    pub fn back_resolved<T>(
        &mut self,
        current: A,
        resolve: impl FnMut(&A) -> Option<T>,
    ) -> Option<(A, T)> {
        let found = step_resolved(&mut self.back, &mut self.forward, current, resolve);
        self.trim();
        found
    }

    /// [`Self::forward`] с пропуском недоступных точек — симметрично
    /// [`Self::back_resolved`].
    pub fn forward_resolved<T>(
        &mut self,
        current: A,
        resolve: impl FnMut(&A) -> Option<T>,
    ) -> Option<(A, T)> {
        let found = step_resolved(&mut self.forward, &mut self.back, current, resolve);
        self.trim();
        found
    }

    /// Точка, куда вернёт [`Self::back`] (история не меняется).
    #[must_use]
    pub fn peek_back(&self) -> Option<&A> {
        self.back.last()
    }

    /// Точка, куда вернёт [`Self::forward`] (история не меняется).
    #[must_use]
    pub fn peek_forward(&self) -> Option<&A> {
        self.forward.last()
    }

    /// Назад: текущая точка уходит во «вперёд», возвращается предыдущая.
    pub fn back(&mut self, current: A) -> Option<A> {
        let prev = self.back.pop()?;
        self.forward.push(current);
        self.trim();
        Some(prev)
    }

    /// Вперёд: симметрично `back` (включая обрезку по пределу).
    pub fn forward(&mut self, current: A) -> Option<A> {
        let next = self.forward.pop()?;
        self.back.push(current);
        self.trim();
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

/// Шаг из `from` в `to` к ближайшей точке, прошедшей `resolve`.
fn step_resolved<A, T>(
    from: &mut Vec<A>,
    to: &mut Vec<A>,
    current: A,
    mut resolve: impl FnMut(&A) -> Option<T>,
) -> Option<(A, T)> {
    let (at, value) = from
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, a)| resolve(a).map(|v| (i, v)))?;
    to.push(current);
    to.extend(from.drain(at + 1..).rev());
    from.pop().map(|a| (a, value))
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
    fn capacity_shrink_preserves_nearest_points_in_both_directions() {
        let anchor = |address| Anchor {
            address,
            viewport_offset: address as usize,
        };
        let mut h = NavigationHistory::new(10);
        for address in 1..=6 {
            h.push(anchor(address));
        }
        let mut current = anchor(7);
        for expected in [6, 5, 4] {
            current = h.back(current).expect("ближайшая точка назад");
            assert_eq!(current, anchor(expected));
        }
        h.set_capacity(2);
        assert_eq!(h.capacity(), 2);
        assert_eq!(h.len(), 4);
        assert_eq!(h.peek_back(), Some(&anchor(3)));
        assert_eq!(h.peek_forward(), Some(&anchor(5)));
        let mut back = h.clone();
        assert_eq!(back.back(anchor(4)), Some(anchor(3)));
        assert_eq!(back.back(anchor(3)), Some(anchor(2)));
        assert_eq!(back.back(anchor(2)), None);
        assert_eq!(h.forward(anchor(4)), Some(anchor(5)));
        assert_eq!(h.forward(anchor(5)), Some(anchor(6)));
        assert_eq!(h.forward(anchor(6)), None);
    }

    #[test]
    fn capacity_growth_and_reapplication_preserve_history() {
        let mut h = NavigationHistory::new(3);
        h.push(a(1));
        h.push(a(2));
        assert_eq!(h.back(a(3)), Some(a(2)));
        h.set_capacity(10);
        h.set_capacity(10);
        assert_eq!(h.capacity(), 10);
        assert_eq!(h.len(), 2);
        assert_eq!(h.peek_back(), Some(&a(1)));
        assert_eq!(h.peek_forward(), Some(&a(3)));
        assert_eq!(h.forward(a(2)), Some(a(3)));
        assert_eq!(h.back(a(3)), Some(a(2)));
        assert_eq!(h.back(a(2)), Some(a(1)));
    }

    #[test]
    fn zero_capacity_keeps_one_point_and_needs_no_anchor_traits() {
        // Якорь намеренно не реализует Clone/PartialEq: настройка глубины
        // не требует копирования или сравнения точек.
        struct Point(u8);
        let mut h = NavigationHistory {
            back: vec![Point(1), Point(2)],
            forward: vec![Point(4), Point(3)],
            cap: 2,
            total: None,
        };
        h.set_capacity(0);
        assert_eq!(h.capacity(), 1);
        assert_eq!(h.len(), 2);
        assert_eq!(h.peek_back().map(|p| p.0), Some(2));
        assert_eq!(h.peek_forward().map(|p| p.0), Some(3));
        assert_eq!(h.back(Point(9)).map(|p| p.0), Some(2));
        assert_eq!(h.peek_forward().map(|p| p.0), Some(9));
        assert_eq!(h.forward(Point(2)).map(|p| p.0), Some(9));
        h.clear();
        h.set_capacity(0);
        assert!(h.is_empty());
        assert_eq!(h.capacity(), 1);
    }

    #[test]
    fn both_stacks_never_exceed_cap() {
        // Детерминированная «случайная» последовательность операций: ни
        // `back`, ни `forward` не должны вырасти сверх cap.
        let cap = 3;
        let mut h = NavigationHistory::new(cap);
        let mut x: u64 = 0x1234_5678;
        for i in 0..2_000u64 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            match (x >> 33) % 3 {
                0 => h.push(a(i)),
                1 => {
                    h.back(a(i));
                }
                _ => {
                    h.forward(a(i));
                }
            }
            assert!(h.back.len() <= cap, "back > cap на шаге {i}");
            assert!(h.forward.len() <= cap, "forward > cap на шаге {i}");
        }
    }

    #[test]
    fn forward_trims_back_to_cap() {
        // Через публичный API сумма стеков ≤ cap, поэтому переполнение
        // `back` из `forward` моделируем прямой сборкой состояния.
        let mut h = NavigationHistory::new(2);
        h.back = vec![a(1), a(2)];
        h.forward = vec![a(3)];
        assert_eq!(h.forward(a(4)), Some(a(3)));
        assert_eq!(h.back, vec![a(2), a(4)], "самая старая точка отброшена");
    }

    #[test]
    fn generic_anchor_type_works_and_default_param_is_address() {
        // Окно времени профилировщика: у `f64` только `PartialEq`.
        #[derive(Copy, Clone, Debug, PartialEq)]
        struct Win {
            start: f64,
            span: f64,
        }
        let w = |s: f64| Win {
            start: s,
            span: 10.0,
        };
        let mut h: NavigationHistory<Win> = NavigationHistory::new(4);
        h.push(w(1.0));
        h.push(w(1.0));
        h.push(w(2.0));
        assert_eq!(h.len(), 2, "повтор подряд отсеян");
        assert_eq!(h.peek_back(), Some(&w(2.0)));
        assert_eq!(h.back(w(3.0)), Some(w(2.0)));
        assert_eq!(h.peek_forward(), Some(&w(3.0)));
        assert_eq!(h.forward(w(2.0)), Some(w(3.0)));
        assert_eq!(h.capacity(), 4);
    }

    #[test]
    fn retain_removes_points_from_both_directions_and_keeps_order() {
        let mut h = NavigationHistory::new(10);
        for i in 1..=6 {
            h.push(a(i));
        }
        h.back(a(7));
        h.back(a(6));
        // back: 1..=4, forward (ближайшая первой): 6, 7.
        let all: Vec<u64> = h.iter().map(|p| p.address).collect();
        assert_eq!(all, [1, 2, 3, 4, 6, 7]);
        assert_eq!(h.retain(|p| p.address % 2 == 1), 3);
        let addresses =
            |it: &mut dyn Iterator<Item = &Anchor>| it.map(|p| p.address).collect::<Vec<_>>();
        assert_eq!(addresses(&mut h.iter_back()), [3, 1]);
        assert_eq!(addresses(&mut h.iter_forward()), [7]);
        assert_eq!(h.retain(|_| true), 0);
    }

    #[test]
    fn total_capacity_limits_both_directions_together() {
        let mut h = NavigationHistory::new(2);
        assert_eq!(h.total_capacity(), None);
        h.set_total_capacity(Some(5));
        for i in 0..10 {
            h.push(a(i));
        }
        assert_eq!(h.len(), 5, "предел стороны не действует");
        for i in 0..3 {
            h.back(a(100 + i));
            assert_eq!(h.len(), 5, "шаг не теряет точек");
        }
        // back: 5, 6; forward: 3 точки.
        h.set_total_capacity(Some(3));
        assert_eq!((h.back.len(), h.forward.len()), (2, 1));
        assert_eq!(h.peek_back(), Some(&a(6)));
        assert_eq!(h.peek_forward(), Some(&a(102)));
        h.set_total_capacity(Some(0));
        assert_eq!((h.len(), h.total_capacity()), (1, Some(1)));
        h.set_total_capacity(None);
        for i in 0..4 {
            h.push(a(i));
        }
        assert_eq!(h.len(), 2, "снова предел стороны");
    }

    #[test]
    fn resolved_steps_skip_dead_points_without_losing_them() {
        let mut h = NavigationHistory::new(10);
        for i in 1..=4 {
            h.push(a(i));
        }
        let live = |dead: &'static [u64]| {
            move |p: &Anchor| (!dead.contains(&p.address)).then_some(p.address)
        };
        assert_eq!(h.back_resolved(a(5), live(&[3, 4])), Some((a(2), 2)));
        // Обратно: мёртвые снова пропускаются, живые доступны.
        assert_eq!(h.forward_resolved(a(2), live(&[3, 4])), Some((a(5), 5)));
        // Точки ожили — обычный шаг их находит.
        assert_eq!(h.back(a(5)), Some(a(4)));
        assert_eq!(h.back(a(4)), Some(a(3)));
        // Ни одной живой: история не меняется.
        let before: Vec<Anchor> = h.iter().copied().collect();
        assert_eq!(h.back_resolved(a(3), |_| None::<()>), None);
        assert_eq!(h.iter().copied().collect::<Vec<_>>(), before);
        assert!(h.can_back());
    }

    #[test]
    fn push_dedups_consecutive() {
        let mut h = NavigationHistory::new(10);
        h.push(a(1));
        h.push(a(1));
        assert_eq!(h.len(), 1);
    }
}
