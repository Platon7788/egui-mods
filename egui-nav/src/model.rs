//! Модель навигации: данные, а не колбэки.
//!
//! Приложение описывает панель деревом [`Nav`] → [`Group`] → [`Item`] с
//! действием `A` в каждом пункте. Идентификаторы [`NavId`] нужны состоянию
//! ([`crate::NavState`]): выбор и раскрытие хранятся по ним. Без явного
//! `with_id` идентификатор — путь подписей от корня (см. [`Nav::find`]).
//! При смене языка без `with_id` сохранённые выбор и раскрытие теряются —
//! это документированное поведение, не ошибка.

use std::collections::HashMap;
#[cfg(debug_assertions)]
use std::collections::HashSet;
use std::fmt;

use egui::{Color32, FontId, KeyboardShortcut};

/// Идентификатор группы или пункта: явный (`with_id`) или вычисленный по пути.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct NavId(String);

impl NavId {
    /// Идентификатор из строки.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Строковое представление (так id хранится в состоянии).
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NavId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Значок-глиф: текст (символ шрифта значков) и необязательный шрифт.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Glyph {
    /// Текст глифа.
    pub text: String,
    /// Шрифт; `None` — шрифт по умолчанию.
    pub font: Option<FontId>,
    /// Свой цвет значка в покое и у выбранной строки; `None` — цвет строки.
    /// Наведение, выключенный пункт и перетаскивание показывает стиль вида,
    /// как у значка без цвета.
    pub color: Option<Color32>,
}

impl Glyph {
    /// Наибольший размер глифа, pt. Больший зажимается при отрисовке, чтобы
    /// значки лежали на одной оси.
    pub const MAX_SIZE: f32 = 16.0;

    /// Глиф шрифтом по умолчанию.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font: None,
            color: None,
        }
    }

    /// Свой цвет значка (см. [`Glyph::color`](Glyph#structfield.color)),
    /// например смысловой оттенок раздела.
    #[must_use]
    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Задаёт шрифт глифа.
    #[must_use]
    pub fn font(mut self, font: FontId) -> Self {
        self.font = Some(font);
        self
    }
}

/// Вид бейджа.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeKind {
    /// Обычный.
    #[default]
    Neutral,
    /// Предупреждение.
    Warning,
    /// Ошибка.
    Critical,
}

/// Бейдж пункта: число или точка, нейтральный / предупреждение / ошибка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Badge {
    /// Вид.
    pub kind: BadgeKind,
    /// Число; `None` — точка без числа.
    pub value: Option<u32>,
}

impl Badge {
    /// Нейтральный бейдж с числом.
    #[must_use]
    pub fn count(value: u32) -> Self {
        Self {
            kind: BadgeKind::Neutral,
            value: Some(value),
        }
    }

    /// Нейтральная точка без числа.
    #[must_use]
    pub fn dot() -> Self {
        Self {
            kind: BadgeKind::Neutral,
            value: None,
        }
    }

    /// Делает бейдж предупреждением.
    #[must_use]
    pub fn warning(mut self) -> Self {
        self.kind = BadgeKind::Warning;
        self
    }

    /// Делает бейдж ошибкой.
    #[must_use]
    pub fn critical(mut self) -> Self {
        self.kind = BadgeKind::Critical;
        self
    }
}

/// Пункт навигации: подпись, действие и необязательные значок, бейдж,
/// сочетание клавиш, дети (дерево любой глубины). Подсказка рейки
/// (`Sidebar::tooltips_in_mini`, `Rail::tooltips`) — сама подпись.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Item<A> {
    /// Подпись.
    pub label: String,
    /// Действие; `None` у контейнера (только раскрытие, без выбора).
    pub action: Option<A>,
    /// Значок.
    pub icon: Option<Glyph>,
    /// Бейдж.
    pub badge: Option<Badge>,
    /// Сочетание клавиш: выбирает пункт и возвращает его действие, как
    /// клик. Срабатывает, только если вид держит сочетания
    /// (`Sidebar/Rail/Switcher::shortcuts`, по умолчанию включено); у
    /// контейнера (без действия) не срабатывает — его сочетание остаётся
    /// остальным виджетам.
    pub shortcut: Option<KeyboardShortcut>,
    /// Берёт ли пункт выбор (по умолчанию да). `false` — кнопка: клик,
    /// Enter и сочетание возвращают действие, а `NavState::selected` и метка
    /// выбора остаются на прежнем месте («открыть окно настроек»). Клик по
    /// разделу `Rail` такой пункт первым не выбирает.
    pub selectable: bool,
    /// Выключенный пункт виден, но не выбирается.
    pub enabled: bool,
    /// Невидимый пункт (и его дети) не показывается.
    pub visible: bool,
    /// Дочерние пункты.
    pub children: Vec<Item<A>>,
    /// Явный идентификатор; `None` — по пути подписей.
    pub id: Option<NavId>,
    /// Пункт можно перетаскивать (по умолчанию нет). Действует только у
    /// вида с `reorder(true)`; см. [`crate::Reorder`].
    pub draggable: bool,
    /// Пункт — цель сброса при перетаскивании (по умолчанию да). Читается
    /// только у вида с `reorder(true)`; `false` — ни `Before`/`After`, ни
    /// `Into`.
    pub accepts_drop: bool,
}

impl<A> Item<A> {
    /// Пункт с действием.
    #[must_use]
    pub fn new(label: impl Into<String>, action: A) -> Self {
        Self::with_action(label.into(), Some(action))
    }

    /// Контейнер: только раскрывает детей, без выбора и действия.
    #[must_use]
    pub fn container(label: impl Into<String>) -> Self {
        Self::with_action(label.into(), None)
    }

    fn with_action(label: String, action: Option<A>) -> Self {
        Self {
            label,
            action,
            icon: None,
            badge: None,
            shortcut: None,
            selectable: true,
            enabled: true,
            visible: true,
            children: Vec::new(),
            id: None,
            draggable: false,
            accepts_drop: true,
        }
    }

    /// Значок.
    #[must_use]
    pub fn icon(mut self, icon: Glyph) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Бейдж.
    #[must_use]
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// Можно ли перетаскивать пункт (по умолчанию нет). Без `reorder(true)`
    /// у вида не действует. Выключенный пункт не перетаскивается.
    #[must_use]
    pub fn draggable(mut self, on: bool) -> Self {
        self.draggable = on;
        self
    }

    /// Принимает ли пункт сброс (по умолчанию да): `false` — пункт не цель
    /// ни для `Before`/`After`, ни для `Into`. Читается только у вида с
    /// `reorder(true)`.
    #[must_use]
    pub fn accepts_drop(mut self, on: bool) -> Self {
        self.accepts_drop = on;
        self
    }

    /// Сочетание клавиш (см. [`Item::shortcut`](Item#structfield.shortcut)).
    #[must_use]
    pub fn shortcut(mut self, shortcut: KeyboardShortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Берёт ли пункт выбор (см.
    /// [`Item::selectable`](Item#structfield.selectable)).
    #[must_use]
    pub fn selectable(mut self, on: bool) -> Self {
        self.selectable = on;
        self
    }

    /// Включён ли пункт.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Виден ли пункт.
    #[must_use]
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Добавляет дочерний пункт.
    #[must_use]
    pub fn child(mut self, child: Item<A>) -> Self {
        self.children.push(child);
        self
    }

    /// Явный идентификатор (рекомендуется, если состояние сериализуется или
    /// подписи локализуются).
    #[must_use]
    pub fn with_id(mut self, id: NavId) -> Self {
        self.id = Some(id);
        self
    }
}

/// Группа: заголовок с пунктами. В `Rail` та же группа — раздел рейки.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Group<A> {
    /// Заголовок. Пустое название — группа без заголовка, всегда раскрыта
    /// (строки-заголовка нет, свернуть её нечем); предназначено для
    /// [`Nav::pinned_bottom`]. `Group::action` такой группы в `Sidebar`
    /// недостижим.
    pub title: String,
    /// Пункты верхнего уровня.
    pub items: Vec<Item<A>>,
    /// Значок раздела (для `Rail`).
    pub icon: Option<Glyph>,
    /// Действие раздела (для `Rail`).
    pub action: Option<A>,
    /// Бейдж раздела.
    pub badge: Option<Badge>,
    /// Сворачивается ли группа по клику на заголовок (по умолчанию да).
    /// У группы с пустым названием не действует: она всегда раскрыта.
    pub collapsible: bool,
    /// Явный идентификатор; `None` — по заголовку.
    pub id: Option<NavId>,
    /// Группу (раздел `Rail`) можно перетаскивать среди групп (по умолчанию
    /// нет); у закреплённой группы — разрешение её пунктам участвовать в
    /// перетаскивании. Действует только у вида с `reorder(true)`.
    pub draggable: bool,
}

impl<A> Group<A> {
    /// Пустая сворачиваемая группа.
    ///
    /// Пустое название (`Group::new("")`) — группа без заголовка, всегда
    /// раскрыта; предназначено для [`Nav::pinned_bottom`]. `Group::action`
    /// такой группы в `Sidebar` недостижим.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            items: Vec::new(),
            icon: None,
            action: None,
            badge: None,
            collapsible: true,
            id: None,
            draggable: false,
        }
    }

    /// Можно ли перетаскивать группу (по умолчанию нет). Обычная группа
    /// (раздел `Rail`, группа `Sidebar`) тогда перемещается среди групп
    /// (`Before`/`After`, без `Into`). Закреплённая группа
    /// ([`Nav::pinned_bottom`]) сама не перемещается никогда; `true` у неё
    /// лишь пускает её пункты в перетаскивание (источники — с
    /// `Item::draggable`, цели — по `Item::accepts_drop`). Без `reorder(true)`
    /// у вида не действует.
    #[must_use]
    pub fn draggable(mut self, on: bool) -> Self {
        self.draggable = on;
        self
    }

    /// Добавляет пункт.
    #[must_use]
    pub fn item(mut self, item: Item<A>) -> Self {
        self.items.push(item);
        self
    }

    /// Значок раздела.
    #[must_use]
    pub fn icon(mut self, icon: Glyph) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Действие раздела.
    #[must_use]
    pub fn action(mut self, action: A) -> Self {
        self.action = Some(action);
        self
    }

    /// Бейдж раздела.
    #[must_use]
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }

    /// Сворачивается ли группа. У группы с пустым названием не действует:
    /// она всегда раскрыта.
    #[must_use]
    pub fn collapsible(mut self, collapsible: bool) -> Self {
        self.collapsible = collapsible;
        self
    }

    /// Явный идентификатор.
    #[must_use]
    pub fn with_id(mut self, id: NavId) -> Self {
        self.id = Some(id);
        self
    }
}

/// Дерево навигации: группы и закреплённая нижняя группа.
#[derive(Clone, Debug, PartialEq)]
pub struct Nav<A> {
    /// Группы в порядке показа.
    pub groups: Vec<Group<A>>,
    /// Группа, закреплённая внизу (видна всегда).
    pub pinned_bottom: Option<Group<A>>,
}

impl<A> Default for Nav<A> {
    fn default() -> Self {
        Self::new()
    }
}

/// Ссылка на узел дерева: группа или пункт.
#[derive(Clone, Copy, Debug)]
pub(crate) enum NodeRef<'a, A> {
    /// Группа.
    Group(&'a Group<A>),
    /// Пункт.
    Item(&'a Item<A>),
}

/// Узел обхода [`Nav::walk`]: узел дерева с вычисленным идентификатором.
#[derive(Clone, Debug)]
pub(crate) struct NavNode<'a, A> {
    /// Идентификатор (явный или по пути).
    pub id: NavId,
    /// Глубина: 0 — группа, 1 — пункт верхнего уровня и т. д.
    pub depth: usize,
    /// Подписи от корня до узла включительно.
    pub path: Vec<&'a str>,
    /// Узел из закреплённой нижней группы.
    pub pinned: bool,
    /// Сам узел.
    pub node: NodeRef<'a, A>,
    /// Узел или кто-то из предков невидим (`Item::visible == false`).
    pub hidden: bool,
}

/// Пункт плоского списка [`Nav::flatten`].
#[derive(Clone, Debug, PartialEq)]
pub struct FlatItem<'a, A> {
    /// Идентификатор.
    pub id: NavId,
    /// Подписи от корня (заголовок группы первым) до пункта включительно.
    pub path: Vec<&'a str>,
    /// Действие; `None` у контейнера.
    pub action: Option<&'a A>,
    /// Включён ли пункт.
    pub enabled: bool,
}

impl<A> Nav<A> {
    /// Пустая панель.
    #[must_use]
    pub fn new() -> Self {
        Self {
            groups: Vec::new(),
            pinned_bottom: None,
        }
    }

    /// Добавляет группу.
    #[must_use]
    pub fn group(mut self, group: Group<A>) -> Self {
        self.groups.push(group);
        self
    }

    /// Закрепляет группу внизу (повторный вызов заменяет прежнюю).
    #[must_use]
    pub fn pinned_bottom(mut self, group: Group<A>) -> Self {
        self.pinned_bottom = Some(group);
        self
    }

    /// Обход дерева в прямом порядке (группа, затем её пункты вглубь;
    /// закреплённая группа последней) с вычисленными идентификаторами.
    ///
    /// Правила id: явный `with_id`, иначе автоматический ключ — путь подписей
    /// от корня через `/`; если у одноимённого соседа есть предшественник —
    /// суффикс `#N` (`Файлы`, `Файлы#1`), и он остаётся в ключах потомков
    /// (`А#1/Файлы`). В подписях экранируются `\` → `\\`, `/` → `\/`,
    /// `#` → `\#`: группа `A/B` не совпадает с пунктом `B` группы `A`, а
    /// подпись `Файлы#1` — со вторым `Файлы`. Повтор считается среди всех
    /// соседей, включая невидимых, поэтому id не зависит от видимости. В
    /// debug дубликат id во всём `Nav` (в том числе явного) — паника.
    ///
    /// Невидимые пункты и их потомки тоже входят в обход с `hidden == true`
    /// (их id нужны, чтобы не терять состояние); вид отбрасывает их сам.
    ///
    /// Цена — `O(узлов + длина подписей)`: номера повтора у длинных списков
    /// соседей — через хэш, путь узла копируется один раз. Виды обходят
    /// `Nav` ровно один раз за кадр.
    pub(crate) fn walk(&self) -> Vec<NavNode<'_, A>> {
        #[cfg(test)]
        WALKS.with(|w| w.set(w.get() + 1));
        let mut out = Vec::new();
        let mut w = Walker {
            out: &mut out,
            path: Vec::new(),
            #[cfg(debug_assertions)]
            seen: HashSet::new(),
        };
        let count = self.groups.len() + usize::from(self.pinned_bottom.is_some());
        let mut repeats = Repeats::new(count);
        let roots = self
            .groups
            .iter()
            .map(|g| (g, false))
            .chain(self.pinned_bottom.iter().map(|g| (g, true)));
        for (group, pinned) in roots {
            let n = repeats.next(&group.title);
            let key = auto_key(None, &group.title, n);
            let idx = w.enter(
                group.id.as_ref(),
                &key,
                0,
                pinned,
                NodeRef::Group(group),
                false,
                &group.title,
            );
            w.items(&group.items, &key, 1, pinned, false);
            w.leave(idx);
        }
        out
    }

    /// Идентификатор первого пункта (или группы) с равным действием.
    #[must_use]
    pub fn find(&self, action: &A) -> Option<NavId>
    where
        A: PartialEq,
    {
        self.walk().into_iter().find_map(|n| {
            let a = match n.node {
                NodeRef::Group(g) => g.action.as_ref(),
                NodeRef::Item(i) => i.action.as_ref(),
            };
            (a == Some(action)).then_some(n.id)
        })
    }

    /// Плоский список видимых пунктов (без групп) в порядке показа; невидимый
    /// пункт скрывает и своих детей. Раскрытие не учитывается.
    #[must_use]
    pub fn flatten(&self) -> Vec<FlatItem<'_, A>> {
        self.walk()
            .into_iter()
            .filter(|n| !n.hidden)
            .filter_map(|n| match n.node {
                NodeRef::Group(_) => None,
                NodeRef::Item(i) => Some(FlatItem {
                    id: n.id,
                    path: n.path,
                    action: i.action.as_ref(),
                    enabled: i.enabled,
                }),
            })
            .collect()
    }
}

#[cfg(test)]
thread_local! {
    /// Число обходов `Nav::walk` в этом потоке (тесты цены кадра).
    pub(crate) static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Состояние обхода: выход, путь подписей текущего узла и (в debug) уже
/// встреченные id.
struct Walker<'a, 'o, A> {
    out: &'o mut Vec<NavNode<'a, A>>,
    /// Подписи от корня до текущего узла включительно.
    path: Vec<&'a str>,
    #[cfg(debug_assertions)]
    seen: HashSet<NavId>,
}

impl<'a, A> Walker<'a, '_, A> {
    /// Кладёт узел (путь пока пустой) и входит в него: путь растёт на
    /// `label`. Путь узлу отдаёт [`Walker::leave`] после обхода детей.
    /// Возвращает индекс узла.
    fn enter(
        &mut self,
        explicit: Option<&NavId>,
        auto: &str,
        depth: usize,
        pinned: bool,
        node: NodeRef<'a, A>,
        hidden: bool,
        label: &'a str,
    ) -> usize {
        let id = explicit.cloned().unwrap_or_else(|| NavId::new(auto));
        // Проверка дубликатов — только в debug: в release ни вставки, ни
        // клона id.
        #[cfg(debug_assertions)]
        {
            let fresh = self.seen.insert(id.clone());
            debug_assert!(fresh, "egui-nav: повторяющийся идентификатор `{id}`");
        }
        self.path.push(label);
        self.out.push(NavNode {
            id,
            depth,
            path: Vec::new(),
            pinned,
            node,
            hidden,
        });
        self.out.len() - 1
    }

    /// Выход из узла `idx`: его путь — текущий (одна копия на узел).
    fn leave(&mut self, idx: usize) {
        self.out[idx].path.clone_from(&self.path);
        self.path.pop();
    }

    fn items(
        &mut self,
        items: &'a [Item<A>],
        parent_key: &str,
        depth: usize,
        pinned: bool,
        parent_hidden: bool,
    ) {
        let mut repeats = Repeats::new(items.len());
        for item in items {
            let n = repeats.next(&item.label);
            let key = auto_key(Some(parent_key), &item.label, n);
            let hidden = parent_hidden || !item.visible;
            let idx = self.enter(
                item.id.as_ref(),
                &key,
                depth,
                pinned,
                NodeRef::Item(item),
                hidden,
                &item.label,
            );
            self.items(&item.children, &key, depth + 1, pinned, hidden);
            self.leave(idx);
        }
    }
}

/// Список соседей длиннее этого считает повторы подписей хэшем; короче —
/// линейным поиском без выделения памяти под таблицу.
const LINEAR_REPEATS: usize = 8;

/// Номера повтора подписей среди соседей одного списка.
enum Repeats<'a> {
    Linear(Vec<(&'a str, usize)>),
    Hashed(HashMap<&'a str, usize>),
}

impl<'a> Repeats<'a> {
    fn new(len: usize) -> Self {
        if len > LINEAR_REPEATS {
            Self::Hashed(HashMap::with_capacity(len))
        } else {
            Self::Linear(Vec::new())
        }
    }

    /// Сколько одноимённых соседей уже встречено (номер повтора этого).
    fn next(&mut self, label: &'a str) -> usize {
        let n = match self {
            Self::Linear(v) => match v.iter().position(|(l, _)| *l == label) {
                Some(i) => &mut v[i].1,
                None => {
                    v.push((label, 0));
                    &mut v.last_mut().expect("только что добавлен").1
                }
            },
            Self::Hashed(m) => m.entry(label).or_insert(0),
        };
        let current = *n;
        *n += 1;
        current
    }
}

/// Автоматический ключ: ключ родителя (`None` у группы), `/`,
/// экранированная подпись и у повтора `#N`.
fn auto_key(parent: Option<&str>, label: &str, repeat: usize) -> String {
    let mut key = String::with_capacity(parent.map_or(0, str::len) + label.len() + 4);
    if let Some(p) = parent {
        key.push_str(p);
        key.push('/');
    }
    for c in label.chars() {
        if matches!(c, '\\' | '/' | '#') {
            key.push('\\');
        }
        key.push(c);
    }
    if repeat > 0 {
        key.push('#');
        key.push_str(&repeat.to_string());
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(label: &str, a: u32) -> Item<u32> {
        Item::new(label, a)
    }

    fn ids(nav: &Nav<u32>) -> Vec<String> {
        nav.walk().iter().map(|n| n.id.to_string()).collect()
    }

    #[test]
    fn auto_id_is_path_with_repeat_number() {
        let nav = Nav::new()
            .group(
                Group::new("А")
                    .item(leaf("Файлы", 1))
                    .item(leaf("Файлы", 2)),
            )
            .group(Group::new("Б").item(leaf("Файлы", 3)));
        assert_eq!(ids(&nav), ["А", "А/Файлы", "А/Файлы#1", "Б", "Б/Файлы"]);
    }

    #[test]
    fn auto_id_survives_insertion_of_an_unrelated_sibling() {
        let before = Nav::new().group(Group::new("А").item(leaf("Файлы", 1)));
        let after = Nav::new().group(
            Group::new("А")
                .item(leaf("Другое", 9))
                .item(leaf("Файлы", 1)),
        );
        assert_eq!(before.find(&1), after.find(&1));
        assert_eq!(after.find(&1).unwrap().as_str(), "А/Файлы");
    }

    #[test]
    fn explicit_id_wins() {
        let nav = Nav::new().group(
            Group::new("А").with_id(NavId::new("g")).item(
                leaf("Файлы", 1)
                    .with_id(NavId::new("files"))
                    .child(leaf("Вложенный", 2)),
            ),
        );
        assert_eq!(ids(&nav), ["g", "files", "А/Файлы/Вложенный"]);
    }

    #[test]
    fn find_returns_id_of_matching_action() {
        let nav = Nav::new()
            .group(Group::new("А").item(Item::container("К").child(leaf("Глубокий", 7))))
            .pinned_bottom(Group::new("Низ").item(leaf("Настройки", 8)));
        assert_eq!(nav.find(&7).unwrap().as_str(), "А/К/Глубокий");
        assert_eq!(nav.find(&8).unwrap().as_str(), "Низ/Настройки");
        assert_eq!(nav.find(&99), None);
    }

    #[test]
    fn flatten_lists_paths_and_skips_invisible() {
        let nav = Nav::new().group(
            Group::new("А")
                .item(Item::container("К").child(leaf("Б", 1)))
                .item(leaf("Скрытый", 2).visible(false).child(leaf("Потомок", 3)))
                .item(leaf("Выкл", 4).enabled(false)),
        );
        let flat = nav.flatten();
        let paths: Vec<_> = flat.iter().map(|f| f.path.join(">")).collect();
        assert_eq!(paths, ["А>К", "А>К>Б", "А>Выкл"]);
        assert_eq!(flat[0].action, None);
        assert_eq!(flat[1].action, Some(&1));
        assert!(!flat[2].enabled);
    }

    #[test]
    fn hidden_item_keeps_repeat_numbering_stable() {
        let nav = Nav::new().group(
            Group::new("А")
                .item(leaf("Х", 1).visible(false))
                .item(leaf("Х", 2)),
        );
        assert_eq!(nav.find(&2).unwrap().as_str(), "А/Х#1");
    }

    #[test]
    fn auto_id_escapes_separators() {
        // Группа «A/B» и пункт «B» группы «A»; подпись «Ф#1» и второй «Ф».
        let nav = Nav::new().group(Group::new("A/B")).group(
            Group::new("A")
                .item(leaf("B", 1))
                .item(leaf("Ф", 2))
                .item(leaf("Ф", 3))
                .item(leaf("Ф#1", 4))
                .item(leaf("x\\y", 5)),
        );
        assert_eq!(
            ids(&nav),
            ["A\\/B", "A", "A/B", "A/Ф", "A/Ф#1", "A/Ф\\#1", "A/x\\\\y"]
        );
        // Пути подписей — без экранирования.
        let flat = nav.flatten();
        assert_eq!(flat[3].path, ["A", "Ф#1"]);
    }

    #[test]
    fn repeat_number_of_parent_stays_in_child_ids() {
        let nav = Nav::new()
            .group(Group::new("А").item(leaf("Х", 1)))
            .group(Group::new("А").item(leaf("Х", 2)));
        assert_eq!(ids(&nav), ["А", "А/Х", "А#1", "А#1/Х"]);
    }

    #[test]
    fn long_sibling_lists_number_repeats_like_short_ones() {
        // Больше `LINEAR_REPEATS` соседей — номера через хэш, тот же порядок.
        let mut g = Group::new("Г");
        for i in 0..40 {
            g = g.item(leaf(if i % 2 == 0 { "Ч" } else { "Н" }, i));
        }
        let nav = Nav::new().group(g);
        let walked = nav.walk();
        assert_eq!(walked[1].id.as_str(), "Г/Ч");
        assert_eq!(walked[3].id.as_str(), "Г/Ч#1");
        assert_eq!(walked[39].id.as_str(), "Г/Ч#19");
        assert_eq!(walked[40].id.as_str(), "Г/Н#19");
        assert_eq!(walked[40].path, ["Г", "Н"]);
    }

    #[test]
    fn walk_paths_are_label_paths() {
        let nav = Nav::new().group(
            Group::new("А").item(Item::container("К").child(leaf("Л", 1).child(leaf("М", 2)))),
        );
        let paths: Vec<Vec<&str>> = nav.walk().into_iter().map(|n| n.path).collect();
        assert_eq!(
            paths,
            [
                vec!["А"],
                vec!["А", "К"],
                vec!["А", "К", "Л"],
                vec!["А", "К", "Л", "М"]
            ]
        );
    }

    #[test]
    fn glyph_and_badge_builders() {
        assert_eq!(Glyph::MAX_SIZE, 16.0);
        let g = Glyph::new("x").font(FontId::proportional(12.0));
        assert_eq!(g.font, Some(FontId::proportional(12.0)));
        let b = Badge::count(3).critical();
        assert_eq!((b.kind, b.value), (BadgeKind::Critical, Some(3)));
        assert_eq!(Badge::dot().warning().value, None);
        assert!(Group::<u32>::new("г").collapsible);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "повторяющийся идентификатор")]
    fn duplicate_explicit_id_panics_in_debug() {
        let _ = Nav::new()
            .group(
                Group::new("А")
                    .item(leaf("Один", 1).with_id(NavId::new("x")))
                    .item(leaf("Два", 2).with_id(NavId::new("x"))),
            )
            .walk();
    }
}
