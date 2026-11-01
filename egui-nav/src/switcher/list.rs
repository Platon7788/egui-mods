//! Источник строк `Switcher` и кэш результата фильтра.
//!
//! **Источник** — видимые пункты `Nav` в порядке обхода (как
//! `Nav::flatten`), вместе с самими `Item` (значок, бейдж). Пункт под
//! выключенным предком считается выключенным: в `Sidebar`/`Rail` до него не
//! добраться (выключенный контейнер не раскрывается), сочетания его тоже
//! пропускают.
//!
//! **Кэш** (`Cache` в памяти egui по id вида) хранит результат
//! [`filter_rows`] и раскладку строк списка. Считается заново, только когда
//! сменился текст запроса или **отпечаток** источника — хэш всего, от чего
//! зависит фильтр и раскладка: число пунктов, у каждого путь подписей
//! (группа, предки, подпись) и наличие действия. Смена `enabled`, значка или
//! бейджа результат не меняет (они читаются из `Nav` каждый кадр), поэтому
//! в отпечаток не входит. Отпечаток считается каждый кадр за
//! `O(сумма длин подписей)` без выделений памяти. Сам источник строится
//! обходом `Nav::walk` в каждом рисуемом кадре (как у остальных видов): он
//! выделяет память на пункт и стоит `O(пунктов)` плюс `O(k²)` на номера
//! повтора авто-id среди `k` соседей (линейный поиск в `repeat_number`).
//! До нескольких сотен пунктов в группе это незаметно; 10 000 соседей —
//! ~150 мс на кадр в debug. Ускорение обхода — на общем ревью.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::model::{FlatItem, Item, Nav, NodeRef};

use super::filter::{Match, filter_rows};

/// Видимые пункты `Nav`: плоский список для фильтра и сами пункты.
pub(super) struct Source<'a, A> {
    /// Плоский список (`enabled` — с учётом выключенных предков).
    pub flat: Vec<FlatItem<'a, A>>,
    /// Пункт каждой записи `flat` (тот же индекс).
    pub items: Vec<&'a Item<A>>,
}

impl<'a, A> Source<'a, A> {
    pub(super) fn new(nav: &'a Nav<A>) -> Self {
        let mut flat = Vec::new();
        let mut items = Vec::new();
        // Глубина выключенного предка: его поддерево выключено.
        let mut off_below: Option<usize> = None;
        for n in nav.walk() {
            if off_below.is_some_and(|d| n.depth <= d) {
                off_below = None;
            }
            let NodeRef::Item(item) = n.node else {
                continue;
            };
            if n.hidden {
                continue;
            }
            let enabled = item.enabled && off_below.is_none();
            if !item.enabled && off_below.is_none() {
                off_below = Some(n.depth);
            }
            flat.push(FlatItem {
                id: n.id,
                path: n.path,
                action: item.action.as_ref(),
                enabled,
            });
            items.push(item);
        }
        Self { flat, items }
    }

    /// Отпечаток для кэша: пути подписей и наличие действия.
    pub(super) fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.flat.len().hash(&mut h);
        for f in &self.flat {
            f.path.len().hash(&mut h);
            for p in &f.path {
                p.hash(&mut h);
            }
            f.action.is_some().hash(&mut h);
        }
        h.finish()
    }
}

/// Строка списка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    /// Приглушённая подпись группы (заголовок группы пункта `flat[i]`).
    Group(usize),
    /// Приглушённая подпись контейнера `flat[i]`.
    Container(usize),
    /// Пункт результата `matches[i]`.
    Item(usize),
}

/// Результат фильтра и раскладка строк для запроса `query`.
#[derive(Clone, Debug)]
pub(super) struct Cache {
    pub query: String,
    pub fingerprint: u64,
    pub matches: Arc<Vec<Match>>,
    pub lines: Arc<Vec<Line>>,
}

impl Cache {
    /// Посчитать для источника `src` и запроса `query`.
    ///
    /// С пустым запросом — все пункты с действием в исходном порядке, перед
    /// пунктами группы — подпись группы (если у группы есть название),
    /// контейнеры — подписями на своём месте. С запросом — только
    /// совпадения, без подписей.
    pub(super) fn build<A>(src: &Source<'_, A>, query: &str, fingerprint: u64) -> Self {
        let matches = filter_rows(&src.flat, query);
        let lines = if query.trim().is_empty() {
            let mut lines = Vec::with_capacity(src.flat.len());
            let mut next = 0usize;
            let mut group: Option<&str> = None;
            for (i, f) in src.flat.iter().enumerate() {
                let g = f.path.first().copied().unwrap_or_default();
                if group != Some(g) {
                    group = Some(g);
                    if !g.is_empty() {
                        lines.push(Line::Group(i));
                    }
                }
                if f.action.is_some() {
                    lines.push(Line::Item(next));
                    next += 1;
                } else {
                    lines.push(Line::Container(i));
                }
            }
            lines
        } else {
            (0..matches.len()).map(Line::Item).collect()
        };
        Self {
            query: query.to_owned(),
            fingerprint,
            matches: Arc::new(matches),
            lines: Arc::new(lines),
        }
    }
}
