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
//! зависит фильтр и раскладка: число пунктов, у каждого id, путь подписей
//! (группа, предки, подпись) и наличие действия; а также показанные
//! «Недавние» (см. [`Cache`]). Смена `enabled`, значка или
//! бейджа результат не меняет (они читаются из `Nav` каждый кадр), поэтому
//! в отпечаток не входит. Отпечаток считается каждый кадр за
//! `O(сумма длин подписей)` без выделений памяти. Сам источник — это
//! единственный обход `Nav::walk` кадра вида (`O(пунктов)`): из него же
//! берутся сочетания клавиш пунктов и выбор.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use egui::{Context, KeyboardShortcut};
use egui_mods_core::shortcut::{consume_first, has_shortcut_input};

use crate::model::{FlatItem, Item, Nav, NavId, NodeRef};
use crate::state::NavState;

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

    /// Выбрать доступный пункт `flat[index]` с действием: `selected` (кроме
    /// `Item::selectable(false)`) и его действие; иначе — ничего.
    pub(super) fn select(&self, state: &mut NavState, index: usize) -> Option<A>
    where
        A: Clone,
    {
        let f = self.flat.get(index).filter(|f| f.enabled)?;
        let action = f.action?.clone();
        if self.items[index].selectable {
            state.select(&f.id);
        }
        Some(action)
    }

    /// Съедает сочетание пункта этого кадра (как `common::shortcut::consume`,
    /// но по уже готовому источнику): кандидаты — доступные пункты с
    /// действием (`enabled` уже учитывает выключенных предков, невидимых в
    /// источнике нет).
    pub(super) fn consume_shortcut(&self, ctx: &Context, state: &mut NavState) -> Option<A>
    where
        A: Clone,
    {
        if !has_shortcut_input(ctx) {
            return None;
        }
        let candidates: Vec<(KeyboardShortcut, usize)> = self
            .flat
            .iter()
            .zip(&self.items)
            .enumerate()
            .filter(|(_, (f, _))| f.enabled && f.action.is_some())
            .filter_map(|(i, (_, item))| item.shortcut.map(|sc| (sc, i)))
            .collect();
        let i = consume_first(ctx, &candidates)?;
        self.select(state, i)
    }

    /// Отпечаток для кэша: пути подписей и наличие действия.
    pub(super) fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.flat.len().hash(&mut h);
        for f in &self.flat {
            // Id входит: от него зависят строки «Недавних» (явный `with_id`
            // может смениться при тех же подписях).
            f.id.as_str().hash(&mut h);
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
    /// Приглушённый заголовок блока «Недавние».
    Recent,
    /// Приглушённая подпись группы (заголовок группы пункта `flat[i]`).
    Group(usize),
    /// Приглушённая подпись контейнера `flat[i]`.
    Container(usize),
    /// Пункт результата `matches[i]`.
    Item(usize),
}

/// Результат фильтра и раскладка строк для запроса `query`.
///
/// **«Недавние»** (только с пустым запросом): блок над полным списком —
/// заголовок `Line::Recent` и строки недавних пунктов, которые ещё есть в
/// источнике, видимы, включены и с действием. Их записи идут **первыми** в
/// `matches` (`matches[..recent.len()]`), полный список под ними не
/// меняется (пункт может быть и там, и там). Так курсор и клавиатура
/// работают с недавними как с обычными строками, без особых случаев; строки
/// блока отличаются только id отклика (`paint::recent_row_id`), чтобы два
/// отклика одного пункта не столкнулись.
#[derive(Clone, Debug)]
pub(super) struct Cache {
    pub query: String,
    pub fingerprint: u64,
    /// Недавние, по которым построен блок (`NavState::recent`, обрезанные
    /// пределом; пусто, если блок выключен или запрос не пуст).
    pub recent_ids: Vec<NavId>,
    /// Индексы в источнике недавних, которые в нём есть (с действием, без
    /// учёта `enabled`), без повторов.
    pub recent_found: Vec<usize>,
    /// Показанные недавние: `recent_found`, включённые на момент постройки.
    pub recent: Vec<usize>,
    pub matches: Vec<Match>,
    pub lines: Vec<Line>,
}

impl Cache {
    /// Годится ли кэш для запроса `query`, отпечатка и недавних `recent_ids`
    /// источника `src`. Смена `enabled` недавнего пункта меняет блок, поэтому
    /// проверяется каждый кадр — за `O(недавних)`, без выделений.
    pub(super) fn is_valid<A>(
        &self,
        src: &Source<'_, A>,
        query: &str,
        fingerprint: u64,
        recent_ids: &[NavId],
    ) -> bool {
        self.query == query
            && self.fingerprint == fingerprint
            && self.recent_ids == recent_ids
            && shown(&src.flat, &self.recent_found).eq(self.recent.iter().copied())
    }

    /// Посчитать для источника `src`, запроса `query` и недавних
    /// `recent_ids` (новые первыми; учитываются только при пустом запросе).
    ///
    /// С пустым запросом — блок «Недавние» (если в нём есть что показать),
    /// затем все пункты с действием в исходном порядке, перед пунктами
    /// группы — подпись группы (если у группы есть название), контейнеры —
    /// подписями на своём месте. С запросом — только совпадения, без
    /// подписей и без «Недавних».
    pub(super) fn build<A>(
        src: &Source<'_, A>,
        query: &str,
        fingerprint: u64,
        recent_ids: &[NavId],
    ) -> Self {
        let empty = query.trim().is_empty();
        // Поиск недавних — `O(недавних × пунктов)`, только при постройке.
        let mut recent_found: Vec<usize> = Vec::new();
        if empty {
            for id in recent_ids {
                if let Some(i) = src
                    .flat
                    .iter()
                    .position(|f| &f.id == id && f.action.is_some())
                    && !recent_found.contains(&i)
                {
                    recent_found.push(i);
                }
            }
        }
        let recent: Vec<usize> = shown(&src.flat, &recent_found).collect();
        let r = recent.len();
        let mut matches: Vec<Match> = recent
            .iter()
            .map(|&index| Match {
                index,
                ranges: Vec::new(),
            })
            .collect();
        matches.extend(filter_rows(&src.flat, query));
        let lines = if empty {
            let mut lines = Vec::with_capacity(src.flat.len() + r + 1);
            if r > 0 {
                lines.push(Line::Recent);
                lines.extend((0..r).map(Line::Item));
            }
            let mut next = r;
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
            recent_ids: recent_ids.to_vec(),
            recent_found,
            recent,
            matches,
            lines,
        }
    }
}

/// Показываемые из найденных недавних `found`: включённые.
fn shown<'s, A>(
    flat: &'s [FlatItem<'_, A>],
    found: &'s [usize],
) -> impl Iterator<Item = usize> + 's {
    found
        .iter()
        .copied()
        .filter(|&i| flat.get(i).is_some_and(|f| f.enabled))
}
