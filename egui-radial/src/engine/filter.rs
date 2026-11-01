//! Фильтр по подписям (спека §7.4): подстрока без учёта регистра.
//!
//! Свёртка регистра — посимвольный Unicode `char::to_lowercase` (одинаково
//! для строки и подписей; раскладка и транслитерация вне объёма). Свёрнутые
//! подписи кэшируются по `RadialId` в порядке обхода модели: пока состав и
//! подписи не менялись, повторной свёртки нет; при смене всё пересобирается в
//! те же буферы (память растёт только до наибольшего состава).

use std::ops::Range;

use crate::model::{Radial, RadialId};

/// Подпись в кэше.
#[derive(Clone, Debug)]
struct Entry {
    id: RadialId,
    raw: Range<usize>,
    folded: Range<usize>,
    matched: bool,
}

/// Что изменилось при [`FilterCache::update`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FilterUpdate {
    /// Строка фильтра (после обрезки пробелов) другая.
    pub(crate) query_changed: bool,
    /// Состав или подписи другие (подписи свёрнуты заново).
    pub(crate) labels_changed: bool,
}

/// Кэш свёрнутых подписей и строки фильтра. Живёт между кадрами (у движка
/// в `Memory`), память переиспользуется.
#[derive(Clone, Debug, Default)]
pub(crate) struct FilterCache {
    raw_query: String,
    query: String,
    raw: String,
    folded: String,
    entries: Vec<Entry>,
    #[cfg(test)]
    refolds: u64,
}

/// Дописать `src` в `dst` со свёрнутым регистром (без выделений сверх роста).
fn fold_into(src: &str, dst: &mut String) {
    for ch in src.chars() {
        dst.extend(ch.to_lowercase());
    }
}

impl FilterCache {
    /// Обновить по составу и строке фильтра; совпадения пересчитываются, если
    /// изменилось хоть что-то. Пробелы по краям строки не учитываются.
    pub(crate) fn update<A>(&mut self, radial: &Radial<'_, A>, query: &str) -> FilterUpdate {
        let query = query.trim();
        let query_changed = self.raw_query != query;
        if query_changed {
            self.raw_query.clear();
            self.raw_query.push_str(query);
            self.query.clear();
            fold_into(query, &mut self.query);
        }

        let same = self.entries.len() == radial.total_len()
            && radial
                .visit()
                .zip(&self.entries)
                .all(|(v, e)| e.id == v.id && self.raw[e.raw.clone()] == *v.data.label());
        if !same {
            #[cfg(test)]
            {
                self.refolds += 1;
            }
            self.raw.clear();
            self.folded.clear();
            self.entries.clear();
            for v in radial.visit() {
                let label = v.data.label();
                let r0 = self.raw.len();
                self.raw.push_str(label);
                let f0 = self.folded.len();
                fold_into(label, &mut self.folded);
                self.entries.push(Entry {
                    id: v.id,
                    raw: r0..self.raw.len(),
                    folded: f0..self.folded.len(),
                    matched: false,
                });
            }
        }

        if query_changed || !same {
            let active = !self.query.is_empty();
            for e in &mut self.entries {
                e.matched = active && self.folded[e.folded.clone()].contains(self.query.as_str());
            }
        }
        FilterUpdate {
            query_changed,
            labels_changed: !same,
        }
    }

    /// Фильтр задан (непустая строка).
    #[must_use]
    pub(crate) fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    /// Совпала ли подпись с номером `k` в порядке [`Radial::visit`].
    #[must_use]
    pub(crate) fn matched(&self, k: usize) -> bool {
        self.entries.get(k).is_some_and(|e| e.matched)
    }

    /// Сколько раз подписи сворачивались заново (для тестов бюджета).
    #[cfg(test)]
    pub(crate) fn refolds(&self) -> u64 {
        self.refolds
    }

    /// Адреса и вместимости буферов (для тестов переиспользования памяти).
    #[cfg(test)]
    pub(crate) fn buffers(&self) -> [(usize, usize); 3] {
        [
            (self.raw.as_ptr() as usize, self.raw.capacity()),
            (self.folded.as_ptr() as usize, self.folded.capacity()),
            (self.entries.as_ptr() as usize, self.entries.capacity()),
        ]
    }
}
