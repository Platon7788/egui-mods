//! Кадр движка: что видно, на какой странице, что совпало с фильтром.
//!
//! Кадр строится из `Radial` + `RadialState` + строки фильтра и не знает ни
//! `Ui`, ни геометрии: место `i` раскладки — это `items[i]` (узлы текущей
//! страницы и, если страниц больше одной, последним — циклический узел).
//! Буферы кадра живут между кадрами (у движка в `Memory`) и переиспользуются.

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
        }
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
}

/// Место кольца.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) kind: ItemKind,
    /// Id узла (`None` у циклического).
    pub(crate) id: Option<RadialId>,
    pub(crate) flags: Flags,
}

/// Чип раскрытого узла.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    pub(crate) node_index: usize,
    pub(crate) child_index: usize,
    pub(crate) id: RadialId,
    pub(crate) flags: Flags,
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
}

impl Target {
    /// Ключ цели в кадре `frame` (`None` — индекс вне кадра).
    #[must_use]
    pub(crate) fn key(self, frame: &Frame) -> Option<TargetKey> {
        match self {
            Self::Slot(i) => {
                let it = frame.items.get(i)?;
                Some(it.id.map_or(TargetKey::Nav, TargetKey::Node))
            }
            Self::Chip(j) => frame.chips.get(j).map(|c| TargetKey::Chip(c.id)),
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
    /// Выбранный узел пропал из состава (или сменил id) — выбор сброшен.
    /// Для отладочного предупреждения (спека §5.3). Признак копится (ИЛИ) до
    /// [`Frame::take_dropped`].
    dropped_selected: bool,
    /// То же для раскрытого узла (пропал, скрыт или потерял видимых детей).
    dropped_open: bool,
    /// На странице прошлого кадра было совпадение фильтра (автопереход при
    /// смене состава).
    page_had_match: bool,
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
            collapsed: false,
            filter_active: false,
            match_count: 0,
            first_match: None,
            nothing_found: false,
            dropped_selected: false,
            dropped_open: false,
            page_had_match: false,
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
    /// выбор/раскрытие сбрасываются (`dropped_*`), страница зажимается;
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
        let (sel0, open0) = (state.selected, state.open);
        state.clamp_to(radial, self.pages.count());
        // Скрытый узел или узел без видимых детей раскрывать нечем.
        if let Some(open) = state.open_id()
            && (!radial.is_visible(open)
                || !radial
                    .find(open)
                    .is_some_and(|v| v.node().children().iter().any(|c| c.data().is_visible())))
        {
            state.open = None;
        }
        self.dropped_selected |= sel0.is_some() && state.selected.is_none();
        self.dropped_open |= open0.is_some() && state.open.is_none();
        // Свёрнутая панель чипов не показывает (это не «пропажа»).
        if state.collapsed {
            state.open = None;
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
        self.collapsed = state.collapsed;

        // Раскрытый узел должен стоять на текущей странице.
        let range = self.pages.range(self.page);
        let open_pos = state.open_id().and_then(|open| {
            self.visible[range.clone()]
                .iter()
                .position(|&i| nodes[i].data().id() == open)
        });
        if open_pos.is_none() {
            state.open = None;
        }
        self.open_slot = open_pos;
        self.selected = state.selected_id();
        self.open = state.open_id();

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
                    open: state.open == Some(n.data().id().value()),
                },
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
            });
        }

        // Чипы раскрытого узла.
        self.chips.clear();
        if let Some(pos) = open_pos {
            let i = self.visible[range.start + pos];
            let n = &nodes[i];
            let entry = self.node_match[i].entry;
            for (j, c) in n.children().iter().enumerate() {
                let d = c.data();
                if !d.is_visible() {
                    continue;
                }
                let matched = self.filter.matched(entry + 1 + j);
                self.chips.push(Chip {
                    node_index: i,
                    child_index: j,
                    id: d.id(),
                    flags: Flags {
                        enabled: n.data().is_enabled() && d.is_enabled(),
                        matched,
                        dimmed: self.filter_active && !matched,
                        checked: checked_of(d),
                        selected: sel == Some(d.id().value()),
                        ..Flags::default()
                    },
                });
            }
        }
        self.page_had_match = self.filter_active && self.page_has_match(self.page);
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
            TargetKey::Chip(id) => self.chips.iter().position(|c| c.id == id).map(Target::Chip),
            TargetKey::Nav => self
                .items
                .iter()
                .position(|it| matches!(it.kind, ItemKind::Nav { .. }))
                .map(Target::Slot),
            TargetKey::Hub => Some(Target::Hub),
        }
    }

    /// Забрать накопленные признаки пропажи `(выбранного, раскрытого)` и
    /// сбросить их.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "предупреждение о пропаже — Task 13/17")
    )]
    pub(crate) fn take_dropped(&mut self) -> (bool, bool) {
        let r = (self.dropped_selected, self.dropped_open);
        self.dropped_selected = false;
        self.dropped_open = false;
        r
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
    };
    let nav = focus.and_then(|t| match t {
        Target::Slot(i) => match frame.items.get(i)?.kind {
            ItemKind::Nav {
                back_to_start,
                matches_elsewhere,
                ..
            } => Some((back_to_start, matches_elsewhere)),
            ItemKind::Node { .. } => None,
        },
        Target::Chip(_) | Target::Hub => None,
    });
    if let Some((back, matches)) = nav {
        s.title = if back {
            StatusTitle::BackToStart { matches }
        } else {
            StatusTitle::More { matches }
        };
    } else {
        // Без наведения — выбранный, затем раскрытый узел (видимые).
        let by_id = |id: Option<RadialId>| {
            id.filter(|&id| radial.is_visible(id))
                .and_then(|id| radial.find(id))
                .map(|v| v.data)
        };
        let data = focus
            .and_then(|t| frame.target_data(radial, t).map(|(d, _)| d))
            .or_else(|| by_id(frame.selected))
            .or_else(|| by_id(frame.open));
        if let Some(d) = data {
            s.title = StatusTitle::Label(d.label());
            s.hint = d.hint();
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
