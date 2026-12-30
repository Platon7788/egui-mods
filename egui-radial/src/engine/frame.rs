//! Кадр движка: что видно, на какой странице, что совпало с фильтром.
//!
//! Кадр строится из `Radial` + `RadialState` + строки фильтра и не знает ни
//! `Ui`, ни геометрии: место `i` раскладки — это `items[i]` (узлы текущей
//! страницы и, если страниц больше одной, последним — циклический узел; у
//! раскладок с позициями при `free_slots` за ними — свободные слоты по
//! возрастанию позиции). Позицию в сетке раскладки несёт `Item::pos` (R10).
//! Буферы кадра живут между кадрами (у движка в `Memory`) и переиспользуются.

use smallvec::SmallVec;

use crate::arrange::ChildKind;
use crate::geom::{self, Class, Pages};
use crate::model::{NodeData, NodeKind, Radial, RadialId, Selection};
use crate::state::RadialState;

use super::events::RadialEvent;
use super::filter::FilterCache;

/// Вход построения кадра и применения команд.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameInput<'q> {
    /// Мест в кольце: `min(capacity панели, Arrangement::fit_capacity)`
    /// (`Engine::run` берёт минимум сам).
    pub(crate) capacity: usize,
    /// Строка фильтра приложения.
    pub(crate) query: &'q str,
    /// Кто ведёт выбор.
    pub(crate) selection: Selection,
    /// Класс размера (хаб в классе `Hub` шлёт `HubClicked`).
    pub(crate) class: Class,
    /// Фиксированных позиций у раскладки (`Arrangement::positions`; `0` —
    /// кольцо без позиций). `Engine::run` ставит его по раскладке сам.
    pub(crate) positions: usize,
    /// Свободные позиции `< capacity` — цели `ItemKind::Free` (`slots(true)`
    /// у сот, R10); без позиций не действует.
    pub(crate) free_slots: bool,
    /// Панель сворачивается (`HexField` — нет, R9): иначе
    /// `RadialState::collapsed` игнорируется.
    pub(crate) collapsible: bool,
    /// Детей на странице вместе с чипом «ещё…» (R-C4, `Arrangement::kids_page`;
    /// `Engine::run` ставит его по раскладке сам); `None` — все дети сразу.
    pub(crate) kids_page: Option<usize>,
    /// Раскрытие не из `RadialState::open` (R-W6, колесо): `Some(hot)` —
    /// раскрыт «горячий» сектор `hot` (`None` внутри — ничего не раскрыто);
    /// `state.open` не читается и не пишется, `Opened` не шлётся. `None` —
    /// раскрытие по состоянию, как у остальных видов.
    pub(crate) open_override: Option<Option<RadialId>>,
}

impl<'q> FrameInput<'q> {
    /// Вход с `Selection::Persistent` и классом `Full`.
    #[must_use]
    pub(crate) fn new(capacity: usize, query: &'q str) -> Self {
        Self {
            capacity,
            query,
            selection: Selection::Persistent,
            class: Class::Full,
            positions: 0,
            free_slots: false,
            collapsible: true,
            kids_page: None,
            open_override: None,
        }
    }

    /// Раскрытие горячим сектором колеса (см. [`Self::open_override`]).
    #[must_use]
    pub(crate) fn with_open_override(mut self, hot: Option<RadialId>) -> Self {
        self.open_override = Some(hot);
        self
    }

    /// Позиции раскладки и свободные слоты (R10).
    #[must_use]
    pub(crate) fn with_positions(mut self, n: usize, free_slots: bool) -> Self {
        self.positions = n;
        self.free_slots = free_slots;
        self
    }

    /// Сворачивается ли панель (по умолчанию — да; `HexField` — нет, R9).
    #[must_use]
    pub(crate) fn with_collapsible(mut self, on: bool) -> Self {
        self.collapsible = on;
        self
    }

    #[must_use]
    pub(crate) fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    #[must_use]
    pub(crate) fn with_class(mut self, class: Class) -> Self {
        self.class = class;
        self
    }
}

/// Признаки узла (или чипа) для рисования и ввода.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flags {
    /// Включён (с учётом родителя у чипа). Выключенный рисуется приглушённо,
    /// нажатие поглощается без действия.
    pub(crate) enabled: bool,
    /// Совпал с фильтром (сам или через ребёнка) — обводка.
    pub(crate) matched: bool,
    /// Совпал ребёнок.
    pub(crate) child_matched: bool,
    /// Фильтр задан, а узел не совпал — приглушён цветом.
    pub(crate) dimmed: bool,
    /// Есть видимые дети (узел раскрывается).
    pub(crate) has_children: bool,
    /// Отметка: состояние переключателя или `checked` у действия.
    pub(crate) checked: Option<bool>,
    /// Выбран (`RadialState::selected`).
    pub(crate) selected: bool,
    /// Выбран один из детей.
    pub(crate) child_selected: bool,
    /// Раскрыт (показаны чипы).
    pub(crate) open: bool,
}

/// Что стоит на месте.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemKind {
    /// Узел верхнего уровня: индекс в `Radial::nodes`.
    Node { index: usize },
    /// Циклический узел страниц: «Ещё» → `target`, на последней странице
    /// «К началу» (`back_to_start`); несёт число совпадений фильтра на
    /// других страницах.
    Nav {
        target: usize,
        back_to_start: bool,
        matches_elsewhere: usize,
    },
    /// Свободный слот (R10): незанятая позиция `< capacity` при
    /// `free_slots`. Нажатие — `RadialEvent::SlotRequested(pos)`; не
    /// выбирается, не раскрывается, с фильтром не совпадает.
    Free { pos: u16 },
}

/// Место кольца.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) kind: ItemKind,
    /// Id узла (`None` у циклического и свободного слота).
    pub(crate) id: Option<RadialId>,
    pub(crate) flags: Flags,
    /// Позиция в сетке раскладки (R10); без позиций — индекс элемента.
    pub(crate) pos: u16,
}

impl Item {
    /// Устойчивый ключ элемента.
    #[must_use]
    pub(crate) fn key(&self) -> TargetKey {
        match (self.kind, self.id) {
            (ItemKind::Free { pos }, _) => TargetKey::Free(pos),
            (_, Some(id)) => TargetKey::Node(id),
            (_, None) => TargetKey::Nav,
        }
    }
}

/// Что стоит на месте чипа: ребёнок (его вид для раскладки) или чип «ещё…»
/// страниц детей (R-C4): текущая страница и их число.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChipKind {
    Child(ChildKind),
    More { page: usize, pages: usize },
}

impl ChipKind {
    /// Вид для раскладки детей.
    #[must_use]
    pub(crate) fn child_kind(self) -> ChildKind {
        match self {
            Self::Child(k) => k,
            Self::More { .. } => ChildKind::More,
        }
    }
}

/// Чип раскрытого узла. У чипа «ещё…» `child_index` — `usize::MAX` (данных
/// нет), `id` — свой служебный (переходы `ChipFx` по ключу).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    pub(crate) node_index: usize,
    pub(crate) child_index: usize,
    pub(crate) id: RadialId,
    pub(crate) flags: Flags,
    pub(crate) kind: ChipKind,
}

impl Chip {
    /// Устойчивый ключ чипа.
    #[must_use]
    pub(crate) fn key(&self) -> TargetKey {
        match self.kind {
            ChipKind::More { .. } => TargetKey::ChipMore,
            ChipKind::Child(_) => TargetKey::Chip(self.id),
        }
    }
}

/// Страница детей раскрытого узла (память кадра, R-C4): сбрасывается при
/// смене раскрытого узла.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KidPage {
    pub(crate) parent: RadialId,
    pub(crate) page: usize,
}

/// Служебный id чипа «ещё…» детей узла `parent` (ключ переходов `ChipFx`).
fn more_id(parent: RadialId) -> RadialId {
    RadialId::new(("egui-radial.kids-more", parent.0))
}

/// Вид ребёнка для раскладки детей (контейнер — как действие).
fn child_kind<A>(d: &NodeData<'_, A>) -> ChildKind {
    match d.kind() {
        NodeKind::Toggle { .. } => ChildKind::Toggle,
        NodeKind::Stepper { .. } => ChildKind::Stepper,
        NodeKind::Gauge { .. } => ChildKind::Gauge,
        NodeKind::Action(_) | NodeKind::Container => ChildKind::Action,
    }
}

/// Цель ввода в индексах **текущего** кадра: место кольца, чип или хаб.
/// Между кадрами индексы сдвигаются (страница, состав) — хранить и передавать
/// в команды нужно [`TargetKey`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Slot(usize),
    Chip(usize),
    Hub,
}

/// Устойчивый ключ цели: переживает смену страницы и состава. Нажатие,
/// закреплённое в кадре N, отпускается в кадре N+1 по ключу — и попадает в
/// тот же узел или никуда, но не в сдвинутый индекс.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TargetKey {
    /// Узел верхнего уровня.
    Node(RadialId),
    /// Чип: id ребёнка (id уникальны на всю панель, индекс не нужен).
    Chip(RadialId),
    /// Циклический узел страниц.
    Nav,
    /// Хаб.
    Hub,
    /// Свободный слот: позиция (R10).
    Free(u16),
    /// Чип «ещё…» страниц детей раскрытого узла (R-C4): следующая страница
    /// детей, событий нет.
    ChipMore,
}

impl Target {
    /// Ключ цели в кадре `frame` (`None` — индекс вне кадра).
    #[must_use]
    pub(crate) fn key(self, frame: &Frame) -> Option<TargetKey> {
        match self {
            Self::Slot(i) => frame.items.get(i).map(Item::key),
            Self::Chip(j) => frame.chips.get(j).map(Chip::key),
            Self::Hub => Some(TargetKey::Hub),
        }
    }
}

/// Цель с данными для команд и строки состояния.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TargetRef {
    pub(crate) id: RadialId,
    pub(crate) flags: Flags,
    /// Чип (а не узел кольца).
    pub(crate) chip: bool,
}

/// Совпадения узла верхнего уровня.
#[derive(Clone, Copy, Debug, Default)]
struct NodeMatch {
    /// Номер узла в порядке `Radial::visit` (дети — следом).
    entry: usize,
    own: bool,
    child: bool,
    /// Первый включённый видимый совпавший ребёнок.
    first_child: Option<RadialId>,
}

/// Кадр движка.
#[derive(Clone, Debug)]
pub(crate) struct Frame {
    /// Индексы видимых узлов верхнего уровня (порядок видимости).
    pub(crate) visible: Vec<usize>,
    /// Места текущей страницы.
    pub(crate) items: Vec<Item>,
    /// Чипы раскрытого узла (видимые дети).
    pub(crate) chips: Vec<Chip>,
    pub(crate) pages: Pages,
    pub(crate) page: usize,
    /// Место раскрытого узла.
    pub(crate) open_slot: Option<usize>,
    /// Выбранный узел после приведения состояния.
    pub(crate) selected: Option<RadialId>,
    /// Раскрытый узел после приведения состояния.
    pub(crate) open: Option<RadialId>,
    /// Раскрытие ведёт «горячий» сектор, а не `RadialState::open` (колесо,
    /// `FrameInput::open_override`).
    pub(crate) hot_open: bool,
    pub(crate) collapsed: bool,
    /// Фильтр задан.
    pub(crate) filter_active: bool,
    /// Совпавших видимых узлов верхнего уровня (сами или через детей).
    pub(crate) match_count: usize,
    /// Первое совпадение в порядке видимости (узел, затем его дети); выключенные
    /// пропускаются.
    pub(crate) first_match: Option<RadialId>,
    /// Фильтр задан и ничего не совпало — «Ничего не найдено».
    pub(crate) nothing_found: bool,
    /// Занятые позиции страницы (буфер [`assign_positions`]).
    used: SmallVec<[bool; 64]>,
    /// На странице прошлого кадра было совпадение фильтра (автопереход при
    /// смене состава).
    page_had_match: bool,
    /// Страница детей раскрытого узла (R-C4); `None` — ничего не раскрыто.
    pub(crate) kid_page: Option<KidPage>,
    pub(crate) filter: FilterCache,
    node_match: Vec<NodeMatch>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            visible: Vec::new(),
            items: Vec::new(),
            chips: Vec::new(),
            pages: geom::paginate(0, 2),
            page: 0,
            open_slot: None,
            selected: None,
            open: None,
            hot_open: false,
            collapsed: false,
            filter_active: false,
            match_count: 0,
            first_match: None,
            nothing_found: false,
            page_had_match: false,
            kid_page: None,
            used: SmallVec::new(),
            filter: FilterCache::default(),
            node_match: Vec::new(),
        }
    }
}

fn checked_of<A>(d: &NodeData<'_, A>) -> Option<bool> {
    match d.kind() {
        NodeKind::Toggle { on } => Some(*on),
        _ => d.checked(),
    }
}

impl Frame {
    /// Построить кадр. Состояние приводится к составу (`clamp_to`): пропавший
    /// выбор/раскрытие сбрасываются, страница зажимается;
    /// раскрытый узел вне текущей страницы или скрытый закрывается. При смене
    /// строки фильтра, если на текущей странице совпадений нет, а на другой
    /// есть, — переход на страницу первого совпадения и одно `PageChanged`.
    /// В простое (ничего не изменилось) `events` не трогается.
    pub(crate) fn build<A>(
        &mut self,
        radial: &Radial<'_, A>,
        state: &mut RadialState,
        input: &FrameInput<'_>,
        events: &mut Vec<RadialEvent<A>>,
    ) {
        let upd = self.filter.update(radial, input.query);
        self.filter_active = self.filter.is_active();
        let nodes = radial.nodes_slice();

        // Совпадения по узлам верхнего уровня (видимость учитывается здесь).
        self.node_match.clear();
        self.node_match.resize(nodes.len(), NodeMatch::default());
        for (k, v) in radial.visit().enumerate() {
            let m = &mut self.node_match[v.node_index];
            if v.child_index.is_none() {
                m.entry = k;
                m.own = v.data.is_visible() && self.filter.matched(k);
            } else if v.data.is_visible() && self.filter.matched(k) {
                m.child = true;
                let parent = nodes[v.node_index].data();
                if m.first_child.is_none() && v.data.is_enabled() && parent.is_enabled() {
                    m.first_child = Some(v.id);
                }
            }
        }

        self.visible.clear();
        self.visible.extend(
            nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.data().is_visible())
                .map(|(i, _)| i),
        );
        self.pages = geom::paginate(self.visible.len(), input.capacity);

        // Приведение состояния к составу.
        state.clamp_to(radial, self.pages.count());
        // Раскрытый узел: по состоянию или горячий сектор колеса (R-W6) —
        // тогда `state.open` не читается и не пишется.
        let hot = input.open_override.is_some();
        let mut want = match input.open_override {
            Some(h) => h,
            None => state.open_id(),
        };
        // Скрытый узел или узел без видимых детей раскрывать нечем.
        if let Some(open) = want
            && (!radial.is_visible(open)
                || !radial
                    .find(open)
                    .is_some_and(|v| v.node().children().iter().any(|c| c.data().is_visible())))
        {
            want = None;
        }
        // Свёрнутая панель чипов не показывает (несворачиваемая
        // `RadialState::collapsed` не читает).
        let collapsed = state.collapsed && input.collapsible;
        if collapsed {
            want = None;
        }
        if !hot && want != state.open_id() {
            state.open = want.map(RadialId::value);
        }

        // Совпадения в порядке видимости.
        self.match_count = 0;
        self.first_match = None;
        let mut first_match_pos = None;
        for (pos, &i) in self.visible.iter().enumerate() {
            let m = &self.node_match[i];
            if !(m.own || m.child) {
                continue;
            }
            self.match_count += 1;
            if self.first_match.is_none() {
                let enabled = nodes[i].data().is_enabled();
                self.first_match = if m.own && enabled {
                    Some(nodes[i].data().id())
                } else {
                    m.first_child
                };
                if self.first_match.is_some() {
                    first_match_pos = Some(pos);
                }
            }
        }
        self.nothing_found = self.filter_active && self.match_count == 0;

        // Автопереход — при смене строки фильтра или когда смена состава
        // увела совпадение с текущей страницы (на ней было — стало нет). Иначе
        // ушедшего пользователем на страницу без совпадений тянуло бы назад.
        let trigger = upd.query_changed
            || (upd.labels_changed && self.page_had_match && self.page == state.page);
        if trigger && self.filter_active && self.match_count > 0 && !self.page_has_match(state.page)
        {
            let target = first_match_pos
                .or_else(|| self.visible.iter().position(|&i| self.matched_node(i)))
                .map_or(state.page, |p| self.pages.page_of(p));
            if target != state.page {
                state.page = target;
                events.push(RadialEvent::PageChanged(target));
            }
        }
        self.page = state.page;
        self.collapsed = collapsed;

        // Раскрытый узел должен стоять на текущей странице.
        let range = self.pages.range(self.page);
        let open_pos = want.and_then(|open| {
            self.visible[range.clone()]
                .iter()
                .position(|&i| nodes[i].data().id() == open)
        });
        if open_pos.is_none() {
            want = None;
            if !hot {
                state.open = None;
            }
        }
        self.open_slot = open_pos;
        self.selected = state.selected_id();
        self.open = want;
        self.hot_open = hot;

        // Места страницы.
        self.items.clear();
        let sel = state.selected;
        for &i in &self.visible[range.clone()] {
            let n = &nodes[i];
            let m = self.node_match[i];
            let matched = m.own || m.child;
            let has_children = n.children().iter().any(|c| c.data().is_visible());
            self.items.push(Item {
                kind: ItemKind::Node { index: i },
                id: Some(n.data().id()),
                flags: Flags {
                    enabled: n.data().is_enabled(),
                    matched,
                    child_matched: m.child,
                    dimmed: self.filter_active && !matched,
                    has_children,
                    checked: checked_of(n.data()),
                    selected: sel == Some(n.data().id().value()),
                    child_selected: n
                        .children()
                        .iter()
                        .any(|c| sel == Some(c.data().id().value())),
                    open: want == Some(n.data().id()),
                },
                pos: 0,
            });
        }
        if self.pages.has_nav() {
            let elsewhere = self
                .visible
                .iter()
                .enumerate()
                .filter(|&(p, &i)| !range.contains(&p) && self.matched_node(i))
                .count();
            let last = self.page + 1 == self.pages.count();
            self.items.push(Item {
                kind: ItemKind::Nav {
                    target: self.pages.next(self.page),
                    back_to_start: last,
                    matches_elsewhere: elsewhere,
                },
                id: None,
                flags: Flags {
                    enabled: true,
                    matched: elsewhere > 0,
                    dimmed: self.filter_active && elsewhere == 0,
                    ..Flags::default()
                },
                pos: 0,
            });
        }

        // Позиции (R10) и свободные слоты.
        if input.positions == 0 {
            for (i, it) in self.items.iter_mut().enumerate() {
                it.pos = u16::try_from(i).unwrap_or(u16::MAX);
            }
        } else {
            let cap = input.capacity.min(input.positions);
            let nav = self.pages.has_nav();
            assign_positions(&mut self.items, &state.slots, cap, nav, &mut self.used);
            if input.free_slots {
                for k in 0..cap {
                    if self.used.get(k).is_some_and(|&u| !u) {
                        let pos = u16::try_from(k).unwrap_or(u16::MAX);
                        self.items.push(Item {
                            kind: ItemKind::Free { pos },
                            id: None,
                            flags: Flags {
                                enabled: true,
                                dimmed: self.filter_active,
                                ..Flags::default()
                            },
                            pos,
                        });
                    }
                }
            }
        }

        // Чипы раскрытого узла (страницами детей при `kids_page`, R-C4).
        self.chips.clear();
        // Страница детей — с нуля при смене раскрытого узла.
        let fresh = self.kid_page.map(|k| k.parent) != self.open;
        self.kid_page = match (self.open, self.kid_page) {
            (Some(p), Some(k)) if k.parent == p => Some(k),
            (Some(p), _) => Some(KidPage { parent: p, page: 0 }),
            (None, _) => None,
        };
        if let Some(pos) = open_pos {
            let i = self.visible[range.start + pos];
            self.push_chips(radial, i, input, upd.query_changed || fresh, sel);
        }
        self.page_had_match = self.filter_active && self.page_has_match(self.page);
    }

    /// Чипы раскрытого узла `i`: видимые дети страницы детей и, если страниц
    /// больше одной, последним — чип «ещё…». `refilter` — строка фильтра
    /// сменилась или узел раскрыт заново: если на странице детей нет
    /// совпадения, а на другой есть, — страница первого совпадения (как у
    /// страниц узлов, без перетягивания ушедшего пользователем).
    fn push_chips<A>(
        &mut self,
        radial: &Radial<'_, A>,
        i: usize,
        input: &FrameInput<'_>,
        refilter: bool,
        sel: Option<u64>,
    ) {
        let n = &radial.nodes_slice()[i];
        let entry = self.node_match[i].entry;
        let visible = || {
            n.children()
                .iter()
                .enumerate()
                .filter(|(_, c)| c.data().is_visible())
        };
        let total = visible().count();
        let pages = geom::paginate(total, input.kids_page.unwrap_or(total));
        let paged = input.kids_page.is_some() && pages.has_nav();
        let matched_at = |v: usize| {
            visible()
                .nth(v)
                .is_some_and(|(j, _)| self.filter.matched(entry + 1 + j))
        };
        let mut page = self.kid_page.map_or(0, |k| k.page);
        if !paged || page >= pages.count() {
            page = 0;
        }
        if paged && refilter && self.filter_active && !pages.range(page).any(matched_at) {
            if let Some(v) = (0..total).find(|&v| matched_at(v)) {
                page = pages.page_of(v);
            }
        }
        if let Some(k) = self.kid_page.as_mut() {
            k.page = page;
        }
        let shown = if paged { pages.range(page) } else { 0..total };
        let parent_on = n.data().is_enabled();
        for (v, (j, c)) in visible().enumerate() {
            if !shown.contains(&v) {
                continue;
            }
            let d = c.data();
            let matched = self.filter.matched(entry + 1 + j);
            self.chips.push(Chip {
                node_index: i,
                child_index: j,
                id: d.id(),
                flags: Flags {
                    enabled: parent_on && d.is_enabled(),
                    matched,
                    dimmed: self.filter_active && !matched,
                    checked: checked_of(d),
                    selected: sel == Some(d.id().value()),
                    ..Flags::default()
                },
                kind: ChipKind::Child(child_kind(d)),
            });
        }
        if paged {
            let elsewhere = (0..total).any(|v| !shown.contains(&v) && matched_at(v));
            self.chips.push(Chip {
                node_index: i,
                child_index: usize::MAX,
                id: more_id(n.data().id()),
                flags: Flags {
                    enabled: parent_on,
                    matched: elsewhere,
                    dimmed: self.filter_active && !elsewhere,
                    ..Flags::default()
                },
                kind: ChipKind::More {
                    page,
                    pages: pages.count(),
                },
            });
        }
    }

    /// Следующая страница детей по кругу (`Activate(ChipMore)`, R-C4):
    /// `true` — страниц больше одной и страница сменилась. Кадр после неё
    /// нужно пересобрать.
    pub(crate) fn next_kid_page(&mut self) -> bool {
        let Some(&Chip {
            kind: ChipKind::More { page, pages },
            ..
        }) = self.chips.last()
        else {
            return false;
        };
        match self.kid_page.as_mut() {
            Some(k) if pages > 1 => {
                k.page = (page + 1) % pages;
                true
            }
            _ => false,
        }
    }

    fn matched_node(&self, i: usize) -> bool {
        self.node_match.get(i).is_some_and(|m| m.own || m.child)
    }

    fn page_has_match(&self, page: usize) -> bool {
        self.visible[self.pages.range(page)]
            .iter()
            .any(|&i| self.matched_node(i))
    }

    /// Данные цели (циклический узел и хаб данных не имеют — `None`).
    pub(crate) fn target_data<'r, 'a, A>(
        &self,
        radial: &'r Radial<'a, A>,
        t: Target,
    ) -> Option<(&'r NodeData<'a, A>, TargetRef)> {
        let nodes = radial.nodes_slice();
        match t {
            Target::Slot(s) => {
                let it = *self.items.get(s)?;
                let ItemKind::Node { index } = it.kind else {
                    return None;
                };
                let r = TargetRef {
                    id: it.id?,
                    flags: it.flags,
                    chip: false,
                };
                Some((nodes.get(index)?.data(), r))
            }
            Target::Chip(c) => {
                let ch = *self.chips.get(c)?;
                let d = nodes.get(ch.node_index)?.children().get(ch.child_index)?;
                let r = TargetRef {
                    id: ch.id,
                    flags: ch.flags,
                    chip: true,
                };
                Some((d.data(), r))
            }
            Target::Hub => None,
        }
    }

    /// Цель по ключу в текущем кадре; узла нет на странице/в чипах — `None`.
    #[must_use]
    pub(crate) fn resolve_key(&self, key: TargetKey) -> Option<Target> {
        match key {
            TargetKey::Node(id) => self
                .items
                .iter()
                .position(|it| it.id == Some(id))
                .map(Target::Slot),
            TargetKey::Chip(id) => self
                .chips
                .iter()
                .position(|c| c.id == id && matches!(c.kind, ChipKind::Child(_)))
                .map(Target::Chip),
            TargetKey::ChipMore => self
                .chips
                .iter()
                .position(|c| matches!(c.kind, ChipKind::More { .. }))
                .map(Target::Chip),
            TargetKey::Nav => self
                .items
                .iter()
                .position(|it| matches!(it.kind, ItemKind::Nav { .. }))
                .map(Target::Slot),
            TargetKey::Hub => Some(Target::Hub),
            TargetKey::Free(pos) => self
                .items
                .iter()
                .position(|it| it.kind == ItemKind::Free { pos })
                .map(Target::Slot),
        }
    }
}

/// Распределить позиции страницы (R10): циклический узел (последний элемент
/// при `nav`) — позиция `capacity − 1`; узел с `pins[k] == Some(id)` (`k <
/// capacity`, не позиция циклического, позиция свободна, узел ещё не
/// поставлен — из двух слотов на один id действует меньший) — позиция `k`;
/// остальные — свободные позиции по возрастанию. Узел другой страницы,
/// скрытый или неизвестный пина не получает (его нет в `items`). `used` —
/// занятые позиции на выходе (длина — не меньше `capacity`). Если элементов
/// больше `capacity` (вырожденная вместимость), лишние получают позиции
/// `capacity..` по порядку — раскладка их всё равно кладёт.
pub(crate) fn assign_positions(
    items: &mut [Item],
    pins: &[Option<u64>],
    capacity: usize,
    nav: bool,
    used: &mut SmallVec<[bool; 64]>,
) {
    let n = items.len();
    let cap = capacity.max(n);
    used.clear();
    used.resize(cap, false);
    // `u16::MAX` — метка «позиции ещё нет».
    for it in items.iter_mut() {
        it.pos = u16::MAX;
    }
    let to_u16 = |k: usize| u16::try_from(k).unwrap_or(u16::MAX - 1);
    let nodes = if nav { n.saturating_sub(1) } else { n };
    if nav && let Some(last) = items.last_mut() {
        let nav_pos = cap - 1;
        last.pos = to_u16(nav_pos);
        used[nav_pos] = true;
    }
    for (k, pin) in pins.iter().enumerate().take(capacity) {
        let Some(id) = *pin else {
            continue;
        };
        if used[k] {
            continue;
        }
        if let Some(it) = items[..nodes]
            .iter_mut()
            .find(|it| it.pos == u16::MAX && it.id.is_some_and(|i| i.value() == id))
        {
            it.pos = to_u16(k);
            used[k] = true;
        }
    }
    let mut next = 0;
    for it in items[..nodes].iter_mut().filter(|it| it.pos == u16::MAX) {
        while used[next] {
            next += 1;
        }
        it.pos = to_u16(next);
        used[next] = true;
    }
}

/// Заголовок строки состояния.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StatusTitle<'r> {
    None,
    /// Подпись узла.
    Label(&'r str),
    /// Циклический узел «Ещё» (совпадения на других страницах).
    More {
        matches: usize,
    },
    /// Циклический узел «К началу».
    BackToStart {
        matches: usize,
    },
    /// Свободный слот (R10).
    FreeSlot,
    /// Чип «ещё…» страниц детей (R-C4): текущая страница (с нуля) и их число.
    KidsMore {
        page: usize,
        pages: usize,
    },
}

/// Живая часть строки состояния (форматирует рисование: локализация и
/// единицы — его дело).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StatusLive {
    None,
    /// Состояние переключателя.
    Toggle(bool),
    /// Значение шага (`None` — неизвестно) и шаг (число знаков).
    Value {
        value: Option<f32>,
        step: f32,
    },
    /// Значение индикатора, доля.
    Gauge(Option<f32>),
    /// Прогресс узла-действия, доля.
    Progress(f32),
    /// Фильтр ничего не нашёл.
    NothingFound,
}

/// Строка состояния.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Status<'r> {
    pub(crate) title: StatusTitle<'r>,
    pub(crate) live: StatusLive,
    pub(crate) hint: Option<&'r str>,
    /// Текст значения (`value_text`).
    pub(crate) value_text: Option<&'r str>,
    /// Сочетание узла, если оно работает (без удержания).
    pub(crate) shortcut: Option<egui::KeyboardShortcut>,
}

/// Строка состояния — чистая функция цели под курсором/фокусом `focus`
/// (мусорная цель — как `None`), затем выбранного, затем раскрытого узла.
/// «Ничего не найдено» перекрывает живую часть.
#[must_use]
pub(crate) fn status<'r, A>(
    radial: &'r Radial<'_, A>,
    frame: &Frame,
    focus: Option<Target>,
) -> Status<'r> {
    let mut s = Status {
        title: StatusTitle::None,
        live: StatusLive::None,
        hint: None,
        value_text: None,
        shortcut: None,
    };
    let special = focus.and_then(|t| match t {
        Target::Slot(i) => match frame.items.get(i)?.kind {
            ItemKind::Nav {
                back_to_start: true,
                matches_elsewhere: matches,
                ..
            } => Some(StatusTitle::BackToStart { matches }),
            ItemKind::Nav {
                matches_elsewhere: matches,
                ..
            } => Some(StatusTitle::More { matches }),
            ItemKind::Free { .. } => Some(StatusTitle::FreeSlot),
            ItemKind::Node { .. } => None,
        },
        Target::Chip(j) => match frame.chips.get(j)?.kind {
            ChipKind::More { page, pages } => Some(StatusTitle::KidsMore { page, pages }),
            ChipKind::Child(_) => None,
        },
        Target::Hub => None,
    });
    if let Some(title) = special {
        s.title = title;
    } else {
        // Без наведения — выбранный, затем раскрытый узел (видимые). При
        // активном фильтре выбранный с другой страницы уступает первому
        // совпадению: строка говорит о том, что фильтр нашёл.
        let by_id = |id: Option<RadialId>| {
            id.filter(|&id| radial.is_visible(id))
                .and_then(|id| radial.find(id))
                .map(|v| v.data)
        };
        // Выбранный на странице: сам узел кольца или ребёнок узла кольца
        // (`child_selected` поднят только у родителя выбранного).
        let on_page = |id: RadialId| {
            frame
                .items
                .iter()
                .any(|it| it.id == Some(id) || it.flags.child_selected)
        };
        let selected = frame
            .selected
            .filter(|&id| !frame.filter_active || on_page(id));
        let first = frame.first_match.filter(|_| frame.filter_active);
        let data = focus
            .and_then(|t| frame.target_data(radial, t).map(|(d, _)| d))
            .or_else(|| by_id(selected))
            .or_else(|| by_id(first))
            .or_else(|| by_id(frame.selected))
            .or_else(|| by_id(frame.open));
        if let Some(d) = data {
            s.title = StatusTitle::Label(d.label());
            s.hint = d.hint();
            s.value_text = d.value_text();
            s.shortcut = d.working_shortcut();
            s.live = match *d.kind() {
                NodeKind::Toggle { on } => StatusLive::Toggle(on),
                NodeKind::Stepper { value, step, .. } => StatusLive::Value { value, step },
                NodeKind::Gauge { value } => StatusLive::Gauge(value),
                _ => d.progress().map_or(StatusLive::None, StatusLive::Progress),
            };
        }
    }
    if frame.nothing_found {
        s.live = StatusLive::NothingFound;
    }
    s
}
