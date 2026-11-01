//! Модель демо: дерево с порядком в данных приложения. Крейт `egui-nav`
//! порядок не меняет — `NavOutput::reorder` применяет `Model::apply`, затем
//! `Nav` строится заново из этого дерева. Id пунктов явные (`with_id`), так
//! выбор и раскрытие переживают перестановку.

use egui::{FontId, Key, KeyboardShortcut, Modifiers};
use egui_icons::Icon;
use egui_icons::icons::{
    ICON_ACCOUNT_CIRCLE, ICON_ANALYTICS, ICON_BOOKMARK, ICON_BUG_REPORT, ICON_CODE, ICON_DOWNLOAD,
    ICON_FOLDER, ICON_HOME, ICON_LAYERS, ICON_LOCAL_FIRE_DEPARTMENT, ICON_LOCK, ICON_MEMORY,
    ICON_SETTINGS, ICON_SPEED, ICON_STACKS,
};
use egui_nav::{Badge, DropPosition, Glyph, Group, Item, Nav, NavId, Reorder};

/// Действие пункта: имя раздела, которое демо показывает справа.
#[derive(Clone, Debug, PartialEq)]
pub struct Act(pub &'static str);

/// Id пункта «Новый пункт», который вставляет переключатель.
pub const INSERTED: &str = "new";

/// Значок: глиф шрифта `egui-icons` размером 16 pt (`Glyph::MAX_SIZE`).
pub fn glyph(icon: Icon) -> Glyph {
    Glyph::new(icon.codepoint).font(FontId::new(Glyph::MAX_SIZE, Icon::family()))
}

/// Пункт дерева в данных приложения.
#[derive(Clone)]
pub struct Node {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: Option<Icon>,
    pub badge: Option<Badge>,
    pub shortcut: Option<Key>,
    pub enabled: bool,
    /// Контейнер: без действия, только раскрывает детей.
    pub container: bool,
    /// Можно перетаскивать (имеет значение при `reorder(true)`).
    pub draggable: bool,
    /// Принимает сброс.
    pub accepts_drop: bool,
    pub children: Vec<Node>,
}

impl Node {
    /// Перетаскиваемый пункт с действием.
    fn leaf(id: &'static str, label: &'static str, icon: Option<Icon>) -> Self {
        Self {
            id,
            label,
            icon,
            badge: None,
            shortcut: None,
            enabled: true,
            container: false,
            draggable: true,
            accepts_drop: true,
            children: Vec::new(),
        }
    }

    fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }

    fn shortcut(mut self, key: Key) -> Self {
        self.shortcut = Some(key);
        self
    }

    /// Закреплённый на месте пункт: его нельзя тащить и нельзя на него бросать.
    fn fixed(mut self) -> Self {
        self.draggable = false;
        self.accepts_drop = false;
        self
    }

    fn child(mut self, child: Node) -> Self {
        self.children.push(child);
        self
    }
}

/// Раздел (группа `Nav`; в `Rail` — раздел рейки).
#[derive(Clone)]
pub struct Section {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: Icon,
    pub draggable: bool,
    pub items: Vec<Node>,
}

/// Изменяемые части дерева: кнопки демо правят их, `Nav` строится заново.
pub struct Model {
    pub sections: Vec<Section>,
    /// «Символы» доступны для выбора.
    pub symbols_enabled: bool,
    /// У «Обзора» есть бейдж.
    pub overview_badge: bool,
    /// Длинная подпись у первого пункта.
    pub long_label: bool,
}

/// Дерево по умолчанию. «Обзор» и «Закладки» закреплены на месте, «Данные» —
/// раздел, который нельзя тащить; «Архив» — контейнер, принимающий сброс.
pub(crate) fn default_sections() -> Vec<Section> {
    let analysis = Section {
        id: "analysis",
        title: "Анализ",
        icon: ICON_ANALYTICS,
        draggable: true,
        items: vec![
            Node::leaf("overview", "Обзор", Some(ICON_HOME)).fixed(),
            Node::leaf("frames", "Кадры", Some(ICON_SPEED)).badge(Badge::count(1377)),
            Node::leaf("hot", "Горячие стеки", Some(ICON_LOCAL_FIRE_DEPARTMENT))
                .shortcut(Key::Num1),
            Node::leaf("memory", "Память", Some(ICON_MEMORY))
                .badge(Badge::dot())
                .shortcut(Key::Num2),
            Node::leaf("leaks", "Утечки", Some(ICON_BUG_REPORT)).badge(Badge::count(3).critical()),
        ],
    };
    let mut archive = Node::leaf("archive", "Архив", None)
        .child(Node::leaf("week", "Прошлая неделя", None))
        .child(Node::leaf("month", "Прошлый месяц", None));
    archive.container = true;
    let sources = Section {
        id: "sources",
        title: "Источники",
        icon: ICON_FOLDER,
        draggable: true,
        items: vec![
            Node::leaf("files", "Файлы", Some(ICON_FOLDER))
                .child(Node::leaf("src", "Исходники", Some(ICON_CODE)))
                .child(Node::leaf("dumps", "Дампы", None))
                .child(archive),
            Node::leaf("symbols", "Символы", Some(ICON_LAYERS)).badge(Badge::count(12).warning()),
            Node::leaf("bookmarks", "Закладки", Some(ICON_BOOKMARK)).fixed(),
        ],
    };
    let mut locked = Node::leaf("locked", "Защищённые сессии", Some(ICON_LOCK)).fixed();
    locked.enabled = false;
    let data = Section {
        id: "data",
        title: "Данные",
        icon: ICON_DOWNLOAD,
        draggable: false,
        items: vec![Node::leaf("export", "Экспорт", Some(ICON_DOWNLOAD)), locked],
    };
    vec![analysis, sources, data]
}

impl Model {
    pub fn new(long_label: bool) -> Self {
        Self {
            sections: default_sections(),
            symbols_enabled: true,
            overview_badge: false,
            long_label,
        }
    }

    /// Вставлен ли «Новый пункт».
    pub fn inserted(&self) -> bool {
        self.find(INSERTED).is_some()
    }

    /// Вставляет «Новый пункт» перед «Кадрами» или убирает его.
    pub fn set_inserted(&mut self, on: bool) {
        if on == self.inserted() {
            return;
        }
        if !on {
            self.detach(INSERTED);
            return;
        }
        let node = Node::leaf(INSERTED, "Новый пункт", Some(ICON_STACKS)).badge(Badge::dot());
        if !self.insert(node.clone(), "frames", DropPosition::Before) {
            self.sections[0].items.push(node);
        }
    }

    fn find(&self, id: &str) -> Option<&Node> {
        fn walk<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
            nodes.iter().find_map(|n| {
                if n.id == id {
                    Some(n)
                } else {
                    walk(&n.children, id)
                }
            })
        }
        self.sections.iter().find_map(|s| walk(&s.items, id))
    }

    /// Вынимает узел из дерева вместе с поддеревом.
    fn detach(&mut self, id: &str) -> Option<Node> {
        fn walk(nodes: &mut Vec<Node>, id: &str) -> Option<Node> {
            if let Some(pos) = nodes.iter().position(|n| n.id == id) {
                return Some(nodes.remove(pos));
            }
            nodes.iter_mut().find_map(|n| walk(&mut n.children, id))
        }
        self.sections
            .iter_mut()
            .find_map(|s| walk(&mut s.items, id))
    }

    /// Вставляет узел относительно цели (пункт или раздел); `false` — цели нет.
    fn insert(&mut self, node: Node, target: &str, position: DropPosition) -> bool {
        // Цель — раздел: `Into` кладёт в конец его пунктов.
        if let Some(section) = self.sections.iter_mut().find(|s| s.id == target) {
            section.items.push(node);
            return true;
        }
        fn walk(
            nodes: &mut Vec<Node>,
            node: &mut Option<Node>,
            target: &str,
            p: DropPosition,
        ) -> bool {
            if let Some(pos) = nodes.iter().position(|n| n.id == target) {
                let Some(moved) = node.take() else {
                    return true;
                };
                match p {
                    DropPosition::Before => nodes.insert(pos, moved),
                    DropPosition::After => nodes.insert(pos + 1, moved),
                    DropPosition::Into => nodes[pos].children.push(moved),
                }
                return true;
            }
            nodes
                .iter_mut()
                .any(|n| walk(&mut n.children, node, target, p))
        }
        let mut slot = Some(node);
        self.sections
            .iter_mut()
            .any(|s| walk(&mut s.items, &mut slot, target, position))
    }

    /// Применяет перестановку из `NavOutput::reorder`: порядок — данные
    /// приложения, крейт `Nav` не меняет.
    pub fn apply(&mut self, r: &Reorder) {
        let (moved, target) = (r.moved.as_str(), r.target.as_str());
        if let Some(from) = self.sections.iter().position(|s| s.id == moved) {
            // Группа едет только среди групп.
            let section = self.sections.remove(from);
            let to = self.sections.iter().position(|s| s.id == target);
            match (to, r.position) {
                (Some(i), DropPosition::Before) => self.sections.insert(i, section),
                (Some(i), _) => self.sections.insert(i + 1, section),
                (None, _) => self.sections.insert(from, section),
            }
            return;
        }
        let Some(node) = self.detach(moved) else {
            return;
        };
        if !self.insert(node.clone(), target, r.position) {
            // Цель не нашлась: вернуть узел в конец первого раздела.
            self.sections[0].items.push(node);
        }
    }

    /// `Nav` из текущего дерева; права на перетаскивание — из флагов узлов
    /// (при выключенном `reorder` у вида они ничего не делают).
    pub fn nav(&self) -> Nav<Act> {
        let mut nav = Nav::new();
        for s in &self.sections {
            let mut group = Group::new(s.title)
                .with_id(NavId::new(s.id))
                .icon(glyph(s.icon))
                .draggable(s.draggable);
            for n in &s.items {
                group = group.item(self.item(n));
            }
            nav = nav.group(group);
        }
        let bottom = Group::new("")
            .item(
                Item::new("Настройки", Act("Настройки"))
                    .with_id(NavId::new("settings"))
                    .icon(glyph(ICON_SETTINGS)),
            )
            .item(
                Item::new("Аккаунт", Act("Аккаунт"))
                    .with_id(NavId::new("account"))
                    .icon(glyph(ICON_ACCOUNT_CIRCLE)),
            );
        nav.pinned_bottom(bottom)
    }

    fn item(&self, n: &Node) -> Item<Act> {
        let ctrl = |key| KeyboardShortcut::new(Modifiers::CTRL, key);
        let label = match n.id {
            "overview" if self.long_label => {
                "Обзор сессии отладки: все потоки, кадры, горячие стеки и утечки памяти за прошедшую неделю"
            }
            _ => n.label,
        };
        let mut item = if n.container {
            Item::container(label)
        } else {
            Item::new(label, Act(n.label))
        };
        item = item
            .with_id(NavId::new(n.id))
            .draggable(n.draggable)
            .accepts_drop(n.accepts_drop)
            .enabled(n.enabled && (n.id != "symbols" || self.symbols_enabled));
        if let Some(icon) = n.icon {
            item = item.icon(glyph(icon));
        }
        let badge = match n.id {
            "overview" if self.overview_badge => Some(Badge::count(5)),
            _ => n.badge,
        };
        if let Some(badge) = badge {
            item = item.badge(badge);
        }
        if let Some(key) = n.shortcut {
            item = item.shortcut(ctrl(key));
        }
        for c in &n.children {
            item = item.child(self.item(c));
        }
        item
    }
}
