//! Клавиатурная навигация по вертикальному списку строк: общие правила для
//! таблицы и дерева (клавиша → целевая позиция, докрутка, кэш позиции курсора).
//!
//! Модуль не знает ни о строках, ни о выделении: он работает с позициями в
//! **порядке показа** (`0..n`), а хранение курсора и выбор по режиму остаются
//! за виджетом.
use egui::{InputState, Key};

/// Клавиши вертикальной навигации: ↑ ↓ PgUp PgDn Home End.
pub const NAV_KEYS: [Key; 6] = [
    Key::ArrowDown,
    Key::ArrowUp,
    Key::PageDown,
    Key::PageUp,
    Key::Home,
    Key::End,
];

/// Целевая позиция после клавиш кадра. `current` — позиция курсора в порядке
/// показа (`None` — курсора нет: первая клавиша ставит его на строку 0),
/// `n` — число строк, `page_rows` — размер страницы для PgUp/PgDn. `None` —
/// клавиш навигации не было либо строк нет. Результат всегда `< n`.
#[must_use]
pub fn nav_target(
    input: &InputState,
    current: Option<usize>,
    n: usize,
    page_rows: usize,
) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let mut d = current;
    let mut moved = false;
    if input.key_pressed(Key::ArrowDown) {
        d = Some(d.map_or(0, |d| (d + 1).min(n - 1)));
        moved = true;
    }
    if input.key_pressed(Key::ArrowUp) {
        d = Some(d.map_or(0, |d| d.saturating_sub(1)));
        moved = true;
    }
    if input.key_pressed(Key::PageDown) {
        d = Some(d.map_or(0, |d| d.saturating_add(page_rows).min(n - 1)));
        moved = true;
    }
    if input.key_pressed(Key::PageUp) {
        d = Some(d.map_or(0, |d| d.saturating_sub(page_rows)));
        moved = true;
    }
    if input.key_pressed(Key::Home) {
        d = Some(0);
        moved = true;
    }
    if input.key_pressed(Key::End) {
        d = Some(n - 1);
        moved = true;
    }
    // Курсор мог указывать за конец списка (строки убавились).
    moved.then(|| d.map_or(0, |d| d.min(n - 1)))
}

/// Докрутить так, чтобы строка `disp` попала в окно из `page_rows` строк
/// (`scroll_row` — верхняя видимая строка, `max_scroll_row` — предел).
pub fn ensure_visible(scroll_row: &mut f64, disp: usize, page_rows: usize, max_scroll_row: f64) {
    let top = *scroll_row;
    let page = page_rows as f64;
    let d = disp as f64;
    if d < top {
        *scroll_row = d.clamp(0.0, max_scroll_row);
    } else if d > top + page - 1.0 {
        *scroll_row = (d - (page - 1.0)).clamp(0.0, max_scroll_row);
    }
}

/// Кэш позиции курсора в порядке показа: `(ключ курсора, поколение вида,
/// позиция)`. Поиск позиции под сортировкой — O(n), поэтому он делается
/// только на клавишах навигации и запоминается.
pub type PositionCache<K> = Option<(K, u64, usize)>;

/// Позиция `key` в порядке показа через кэш. `still_there(d)` проверяет, что
/// на закэшированной позиции `d` по-прежнему тот же ключ; `find` — полный
/// поиск (O(n)), его результат запоминается.
pub fn cached_position<K: Copy + PartialEq>(
    cache: &mut PositionCache<K>,
    key: K,
    generation: u64,
    still_there: impl FnOnce(usize) -> bool,
    find: impl FnOnce() -> Option<usize>,
) -> Option<usize> {
    if let Some((k, g, d)) = *cache
        && k == key
        && g == generation
        && still_there(d)
    {
        return Some(d);
    }
    let d = find()?;
    *cache = Some((key, generation, d));
    Some(d)
}

/// Первая колонка из `vis_cols`, подходящая для F2-редактирования
/// (`editable` — «Text-ячейка, разрешённая к правке»).
#[must_use]
pub fn first_editable_column(
    vis_cols: &[usize],
    editable: impl Fn(usize) -> bool,
) -> Option<usize> {
    vis_cols.iter().copied().find(|&c| editable(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers};

    fn input_with(keys: &[Key]) -> InputState {
        let mut input = InputState::default();
        for &key in keys {
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        input
    }

    #[test]
    fn keys_map_to_targets_and_clamp_to_the_list() {
        let n = 10;
        assert_eq!(nav_target(&input_with(&[]), Some(3), n, 4), None);
        assert_eq!(
            nav_target(&input_with(&[Key::ArrowDown]), Some(3), n, 4),
            Some(4)
        );
        assert_eq!(
            nav_target(&input_with(&[Key::ArrowDown]), Some(9), n, 4),
            Some(9)
        );
        assert_eq!(
            nav_target(&input_with(&[Key::ArrowUp]), Some(0), n, 4),
            Some(0)
        );
        assert_eq!(
            nav_target(&input_with(&[Key::PageDown]), Some(8), n, 4),
            Some(9)
        );
        assert_eq!(
            nav_target(&input_with(&[Key::PageUp]), Some(2), n, 4),
            Some(0)
        );
        assert_eq!(
            nav_target(&input_with(&[Key::Home]), Some(5), n, 4),
            Some(0)
        );
        assert_eq!(nav_target(&input_with(&[Key::End]), None, n, 4), Some(9));
        // Без курсора первая стрелка встаёт на строку 0.
        assert_eq!(
            nav_target(&input_with(&[Key::ArrowUp]), None, n, 4),
            Some(0)
        );
        assert_eq!(
            nav_target(&input_with(&[Key::ArrowDown]), None, n, 4),
            Some(0)
        );
        assert_eq!(nav_target(&input_with(&[Key::End]), Some(3), 0, 4), None);
    }

    #[test]
    fn ensure_visible_scrolls_only_when_the_row_leaves_the_window() {
        let mut top = 10.0;
        ensure_visible(&mut top, 12, 5, 100.0);
        assert_eq!(top, 10.0, "строка в окне");
        ensure_visible(&mut top, 3, 5, 100.0);
        assert_eq!(top, 3.0, "выше окна — наверх");
        ensure_visible(&mut top, 20, 5, 100.0);
        assert_eq!(top, 16.0, "ниже окна — последней строкой окна");
        ensure_visible(&mut top, 500, 5, 18.0);
        assert_eq!(top, 18.0, "предел прокрутки");
    }

    #[test]
    fn position_cache_reuses_only_a_matching_entry() {
        let mut cache: PositionCache<u32> = None;
        let finds = std::cell::Cell::new(0);
        let look = |cache: &mut PositionCache<u32>, key, generation, there: bool| {
            cached_position(
                cache,
                key,
                generation,
                |_| there,
                || {
                    finds.set(finds.get() + 1);
                    Some(7)
                },
            )
        };
        assert_eq!(look(&mut cache, 1, 1, true), Some(7));
        assert_eq!(look(&mut cache, 1, 1, true), Some(7));
        assert_eq!(finds.get(), 1, "второй раз из кэша");
        assert_eq!(look(&mut cache, 1, 2, true), Some(7));
        assert_eq!(look(&mut cache, 2, 2, true), Some(7));
        assert_eq!(look(&mut cache, 2, 2, false), Some(7));
        assert_eq!(finds.get(), 4, "другое поколение, ключ и сдвиг строки");
        assert_eq!(cached_position(&mut cache, 9, 9, |_| true, || None), None);
    }

    #[test]
    fn first_editable_column_keeps_the_display_order() {
        assert_eq!(first_editable_column(&[4, 2, 7], |c| c >= 2), Some(4));
        assert_eq!(first_editable_column(&[4, 2, 7], |c| c == 7), Some(7));
        assert_eq!(first_editable_column(&[], |_| true), None);
    }
}
