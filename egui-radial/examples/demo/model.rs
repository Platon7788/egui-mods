//! Модель демо: данные приложения и сборка `Radial` каждый кадр.
//!
//! Панель ничего не хранит о данных: подписи, бейджи, прогресс, отметки и
//! значения шагов — поля этой модели; события `RadialEvent` применяет
//! приложение (`App::apply_*`). Id узлов явные (`.id(..)`): выбор, раскрытие
//! и анимации живых значений переживают смену подписей.

use std::time::Duration;

use egui::{FontId, Key, KeyboardShortcut, Modifiers, Pos2, Vec2, pos2, vec2};
use egui_icons::Icon;
use egui_icons::icons::{
    ICON_ANALYTICS, ICON_AUTORENEW, ICON_BACKPACK, ICON_BOLT, ICON_BOOKMARK, ICON_BUG_REPORT,
    ICON_CHAT, ICON_DASHBOARD, ICON_DIRECTIONS_RUN, ICON_DOWNLOAD, ICON_FAVORITE, ICON_GPS_FIXED,
    ICON_GROUP, ICON_HEALING, ICON_LAYERS, ICON_MAP, ICON_MEMORY, ICON_MY_LOCATION, ICON_PERSON,
    ICON_PLAY_ARROW, ICON_SEARCH, ICON_SETTINGS, ICON_SHIELD, ICON_SPEED, ICON_STACKS, ICON_STAR,
    ICON_STOP, ICON_SWORDS, ICON_TUNE, ICON_VOLUME_UP,
};
use egui_radial::{Badge, Child, Glyph, Hub, Node, Radial};

/// Действия узлов всех панелей демо.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Overview,
    Summary,
    Journal,
    Map,
    Downloads,
    Profiler,
    Heaps,
    Leaks,
    Snapshots,
    Bookmarks,
    Search,
    Debug,
    Layers,
    Stacks,
    Battle(bool),
    Potion,
    Shield,
    Dash,
    Mark,
    Loot,
    Chat,
    Party,
    Character,
    /// Предмет сумки (список детей класса `Tiny`).
    Item(u8),
    /// Узел, добавленный в свободный слот сот (позиция).
    Slot(u8),
}

impl Act {
    /// Подпись действия для журнала.
    pub fn name(self) -> &'static str {
        match self {
            Self::Overview => "Обзор",
            Self::Summary => "Сводка",
            Self::Journal => "Журнал",
            Self::Map => "Карта",
            Self::Downloads => "Загрузки",
            Self::Profiler => "Профайлер",
            Self::Heaps => "Кучи",
            Self::Leaks => "Утечки",
            Self::Snapshots => "Снимки",
            Self::Bookmarks => "Закладки",
            Self::Search => "Поиск",
            Self::Debug => "Отладка",
            Self::Layers => "Слои",
            Self::Stacks => "Стеки",
            Self::Battle(true) => "Автобой: старт",
            Self::Battle(false) => "Автобой: стоп",
            Self::Potion => "Зелье",
            Self::Shield => "Щит",
            Self::Dash => "Рывок",
            Self::Mark => "Метка цели",
            Self::Loot => "Сбор",
            Self::Chat => "Чат",
            Self::Party => "Группа",
            Self::Character => "Персонаж",
            Self::Item(_) => "Предмет сумки",
            Self::Slot(_) => "Новый раздел",
        }
    }
}

/// Значок узла: глиф шрифта `egui-icons` (размер — до `icon_size` стиля).
pub fn glyph(icon: Icon) -> Glyph<'static> {
    Glyph::new(icon.codepoint).font(FontId::new(20.0, Icon::family()))
}

fn key(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, k)
}

/// Режим автобоя (дети «Режима» — переключатели, взаимоисключение ведёт
/// приложение).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Attack,
    Defend,
    Gather,
}

/// Цель на радаре.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub name: &'static str,
    /// Позиция в мире, м.
    pub pos: Pos2,
    /// Здоровье, `0..=1`.
    pub hp: f32,
    pub hostile: bool,
}

/// Данные приложения.
pub struct Model {
    // Навигация (вкладка «Орбита», палитра, док).
    pub downloads: u32,
    pub profiler: f32,
    pub leaks_warn: bool,
    pub dark_mode: bool,
    pub sound: bool,
    pub zoom_step: f32,
    /// Узел «Отладка» орбиты скрыт (`Node::visible(false)`).
    pub debug_hidden: bool,
    // Автобой.
    pub battle_on: bool,
    pub mode: Mode,
    pub auto_heal: bool,
    pub hp_threshold: f32,
    pub kills: u32,
    // Быстрые действия.
    pub potions: u32,
    pub shield_ready: bool,
    // Орбита из сот и сотовое поле: позиции узлов, добавленных в свободные
    // слоты.
    pub hex_added: Vec<u8>,
    pub field_added: Vec<u8>,
    // Радар.
    pub targets: Vec<Target>,
    pub selected_target: Option<usize>,
}

impl Model {
    pub fn new() -> Self {
        let t = |name, x, y, hp, hostile| Target {
            name,
            pos: pos2(x, y),
            hp,
            hostile,
        };
        Self {
            downloads: 3,
            profiler: 0.42,
            leaks_warn: true,
            dark_mode: true,
            sound: false,
            zoom_step: 1.0,
            debug_hidden: false,
            battle_on: false,
            mode: Mode::Attack,
            auto_heal: true,
            hp_threshold: 40.0,
            kills: 0,
            potions: 5,
            shield_ready: true,
            hex_added: Vec::new(),
            field_added: Vec::new(),
            targets: vec![
                t("Волк", -120.0, -60.0, 0.82, true),
                t("Разбойник", 140.0, -110.0, 0.64, true),
                t("Кабан", 60.0, 130.0, 1.0, true),
                t("Торговец", -170.0, 120.0, 1.0, false),
                t("Страж", 220.0, 40.0, 0.9, false),
                t("Паук", -40.0, -190.0, 0.35, true),
                t("Голем", 280.0, -210.0, 0.75, true),
                t("Лис", -260.0, -20.0, 0.5, true),
            ],
            selected_target: Some(1),
        }
    }

    /// Здоровье выбранной цели (NaN — цели нет: индикатор без значения).
    pub fn target_hp(&self) -> f32 {
        self.selected_target
            .and_then(|i| self.targets.get(i))
            .map_or(f32::NAN, |t| t.hp)
    }

    pub fn target_name(&self) -> &'static str {
        self.selected_target
            .and_then(|i| self.targets.get(i))
            .map_or("нет цели", |t| t.name)
    }

    /// Удар по цели: −15 %; на нуле — победа и новая цель с полным здоровьем.
    pub fn hit_target(&mut self) {
        if let Some(t) = self.selected_target.and_then(|i| self.targets.get_mut(i)) {
            t.hp -= 0.15;
            if t.hp <= 0.0 {
                t.hp = 1.0;
                self.kills += 1;
            }
        }
    }

    /// Навигация: 13 узлов при ёмкости 8 — две страницы; «Память» на второй
    /// (фильтр «пам» переходит к ней сам).
    pub fn nav(&self) -> Radial<'static, Act> {
        let leaks = Child::new("Утечки", Act::Leaks).id("mem.leaks");
        let leaks = if self.leaks_warn {
            leaks.badge(Badge::warning())
        } else {
            leaks
        };
        let downloads = Node::new("Загрузки", Act::Downloads)
            .id("downloads")
            .glyph(glyph(ICON_DOWNLOAD))
            .hint("Файлы в очереди");
        let downloads = if self.downloads > 0 {
            downloads.badge(Badge::count(self.downloads))
        } else {
            downloads
        };
        Radial::new()
            .node(
                Node::new("Обзор", Act::Overview)
                    .id("overview")
                    .glyph(glyph(ICON_DASHBOARD))
                    .hint("Сводка сессии")
                    .shortcut(key(Key::F2))
                    .child(Child::new("Сводка", Act::Summary).id("overview.sum"))
                    .child(Child::new("Журнал", Act::Journal).id("overview.log")),
            )
            .node(
                Node::new("Карта", Act::Map)
                    .id("map")
                    .glyph(glyph(ICON_MAP))
                    .shortcut(key(Key::F3)),
            )
            .node(downloads)
            .node(
                Node::new("Профайлер", Act::Profiler)
                    .id("profiler")
                    .glyph(glyph(ICON_SPEED))
                    .progress(self.profiler)
                    .hint("Захват идёт"),
            )
            .node(
                Node::container("Настройки")
                    .id("settings")
                    .glyph(glyph(ICON_SETTINGS))
                    .child(Child::toggle("Тёмная", self.dark_mode).id("settings.dark"))
                    .child(Child::toggle("Звук", self.sound).id("settings.sound"))
                    .child(
                        Child::stepper("Масштаб", self.zoom_step, 0.5..=2.0, 0.25)
                            .id("settings.zoom"),
                    ),
            )
            .node(
                Node::new("Закладки", Act::Bookmarks)
                    .id("bookmarks")
                    .glyph(glyph(ICON_BOOKMARK)),
            )
            .node(
                Node::new("Поиск", Act::Search)
                    .id("search")
                    .glyph(glyph(ICON_SEARCH)),
            )
            .node(
                Node::new("Отладка", Act::Debug)
                    .id("debug")
                    .glyph(glyph(ICON_BUG_REPORT))
                    .enabled(false)
                    .visible(!self.debug_hidden)
                    .hint("Нет процесса"),
            )
            .node(
                Node::new("Слои", Act::Layers)
                    .id("layers")
                    .glyph(glyph(ICON_LAYERS)),
            )
            .node(
                Node::new("Стеки", Act::Stacks)
                    .id("stacks")
                    .glyph(glyph(ICON_STACKS)),
            )
            .node(
                Node::new("Память", Act::Heaps)
                    .id("memory")
                    .glyph(glyph(ICON_MEMORY))
                    .badge(Badge::dot())
                    .child(Child::new("Кучи", Act::Heaps).id("mem.heaps"))
                    .child(leaks)
                    .child(Child::new("Снимки", Act::Snapshots).id("mem.snap")),
            )
            .node(
                Node::new("Аналитика", Act::Overview)
                    .id("analytics")
                    .glyph(glyph(ICON_ANALYTICS)),
            )
    }

    /// Витрина скошенных чипов сот (волна 5): дети всех видов содержимого —
    /// короткая и длинная подписи, значок с бейджем, шаг, индикатор,
    /// прогресс, переключатель, выключенный, удержание. Id детей —
    /// `«prefix».вид`, узла — `«prefix».showcase`.
    fn showcase(&self, prefix: &'static str) -> Node<'static, Act> {
        Node::container("Витрина")
            .id(format!("{prefix}.showcase"))
            .glyph(glyph(ICON_STAR))
            .hint("Все виды чипов")
            .child(Child::new("Да", Act::Summary).id(format!("{prefix}.short")))
            .child(
                Child::new("Очень длинная подпись действия", Act::Journal)
                    .id(format!("{prefix}.long")),
            )
            .child(
                Child::new("Чат", Act::Chat)
                    .id(format!("{prefix}.chat"))
                    .glyph(glyph(ICON_CHAT))
                    .badge(Badge::count(12)),
            )
            .child(
                Child::stepper("Масштаб", self.zoom_step, 0.5..=2.0, 0.25)
                    .id(format!("{prefix}.step")),
            )
            .child(Child::gauge("Заряд", 0.42).id(format!("{prefix}.gauge")))
            .child(
                Child::new("Загрузка", Act::Downloads)
                    .id(format!("{prefix}.progress"))
                    .progress(self.profiler),
            )
            .child(Child::toggle("Звук", self.sound).id(format!("{prefix}.toggle")))
            .child(
                Child::new("Нельзя", Act::Debug)
                    .id(format!("{prefix}.off"))
                    .enabled(false),
            )
            .child(
                Child::new("Сброс", Act::Snapshots)
                    .id(format!("{prefix}.hold"))
                    .hold_to_confirm(Duration::from_millis(1500)),
            )
    }

    /// Орбита из сот: 9 узлов на 12 позициях — с детьми, бейджем,
    /// прогрессом, переключатель, шаг, выключенный; узлы, добавленные в
    /// свободные слоты, — в конце (позицию ставит `RadialState::slots`).
    pub fn hex(&self) -> Radial<'static, Act> {
        let leaks = Child::new("Утечки", Act::Leaks).id("hex.mem.leaks");
        let leaks = if self.leaks_warn {
            leaks.badge(Badge::warning())
        } else {
            leaks
        };
        let downloads = Node::new("Загрузки", Act::Downloads)
            .id("hex.downloads")
            .glyph(glyph(ICON_DOWNLOAD))
            .hint("Файлы в очереди");
        let downloads = if self.downloads > 0 {
            downloads.badge(Badge::count(self.downloads))
        } else {
            downloads
        };
        let mut r = Radial::new()
            .node(
                Node::new("Обзор", Act::Overview)
                    .id("hex.overview")
                    .glyph(glyph(ICON_DASHBOARD))
                    .hint("Сводка сессии")
                    .child(Child::new("Сводка", Act::Summary).id("hex.overview.sum"))
                    .child(Child::new("Журнал", Act::Journal).id("hex.overview.log")),
            )
            .node(
                Node::new("Карта", Act::Map)
                    .id("hex.map")
                    .glyph(glyph(ICON_MAP)),
            )
            .node(downloads)
            .node(
                Node::new("Профайлер", Act::Profiler)
                    .id("hex.profiler")
                    .glyph(glyph(ICON_SPEED))
                    .progress(self.profiler)
                    .hint("Захват идёт"),
            )
            .node(
                Node::toggle("Звук", self.sound)
                    .id("hex.sound")
                    .glyph(glyph(ICON_VOLUME_UP))
                    .hint("Озвучка событий"),
            )
            .node(
                Node::stepper("Масштаб", self.zoom_step, 0.5..=2.0, 0.25)
                    .id("hex.zoom")
                    .hint("Колесо или половины"),
            )
            .node(
                Node::container("Память")
                    .id("hex.memory")
                    .glyph(glyph(ICON_MEMORY))
                    .badge(Badge::dot())
                    .child(Child::new("Кучи", Act::Heaps).id("hex.mem.heaps"))
                    .child(leaks)
                    .child(Child::new("Снимки", Act::Snapshots).id("hex.mem.snap")),
            )
            .node(
                Node::new("Поиск", Act::Search)
                    .id("hex.search")
                    .glyph(glyph(ICON_SEARCH)),
            )
            .node(
                Node::new("Отладка", Act::Debug)
                    .id("hex.debug")
                    .glyph(glyph(ICON_BUG_REPORT))
                    .enabled(false)
                    .hint("Нет процесса"),
            )
            .node(self.showcase("hex"));
        for &k in &self.hex_added {
            r.push(
                Node::new("Новый", Act::Slot(k))
                    .id(("hex.new", k))
                    .glyph(glyph(ICON_STAR)),
            );
        }
        r
    }

    /// Веер (модель макета v7): обзор, поиск, слои, профайлер с детьми и
    /// индикатором, закладки, загрузки с бейджем, ещё два узла — «Ещё» на
    /// седьмой ячейке. `kids` — детей у профайлера (3..=10; больше 6 —
    /// страница «ещё…» плашек), `showcase` — ещё пять узлов: шаг,
    /// переключатель, индикатор, удержание и «Витрина» (9 детей всех видов).
    pub fn fan(&self, kids: usize, showcase: bool) -> Radial<'static, Act> {
        self.fan_kids(kids, false, showcase)
    }

    /// Модель колеса: та же, что у веера, плюс два ребёнка у «Карты» (сектор
    /// слева — плитки над ним); `kids` 7 — наибольшее число плиток без
    /// «ещё…» (R-W4), больше — 6 плиток + «ещё…»; `showcase` — 13 узлов при
    /// 8 секторах: страницы колеса.
    pub fn wheel(&self, kids: usize, showcase: bool) -> Radial<'static, Act> {
        self.fan_kids(kids, true, showcase)
    }

    /// Модель веера/колеса: `kids` (3..=10) детей профайлера, (`map_kids`)
    /// дети «Карты», (`showcase`) узлы-элементы и «Витрина» в конце.
    fn fan_kids(&self, kids: usize, map_kids: bool, showcase: bool) -> Radial<'static, Act> {
        use egui_icons::icons::{ICON_HOME, ICON_MONITOR_HEART, ICON_VIEW_QUILT, ICON_WATER_DROP};
        let leaks = Child::new("Утечки", Act::Leaks)
            .id("fan.prof.leaks")
            .glyph(glyph(ICON_WATER_DROP));
        let leaks = if self.leaks_warn {
            leaks.badge(Badge::warning())
        } else {
            leaks
        };
        let mut profiler = Node::new("Профайлер", Act::Profiler)
            .id("fan.profiler")
            .glyph(glyph(ICON_MONITOR_HEART))
            .progress(self.profiler)
            .hint("Захват идёт")
            .child(
                Child::new("Кадры", Act::Journal)
                    .id("fan.prof.frames")
                    .glyph(glyph(ICON_VIEW_QUILT))
                    .badge(Badge::count(60)),
            )
            .child(
                // Индикатор, как «Память» макета v7 (шкала по внутренней хорде
                // плитки и ребёнка ряда; прогресс узла — по периметру).
                Child::gauge("Память", 0.62)
                    .id("fan.prof.memory")
                    .glyph(glyph(ICON_MEMORY)),
            )
            .child(leaks);
        let more = [
            ("Стеки", Act::Stacks, "fan.prof.stacks", ICON_STACKS),
            ("Снимки", Act::Snapshots, "fan.prof.snap", ICON_ANALYTICS),
            ("Потоки", Act::Stacks, "fan.prof.threads", ICON_BOLT),
            ("Скорость", Act::Snapshots, "fan.prof.speed", ICON_SPEED),
            ("Слои", Act::Layers, "fan.prof.layers", ICON_LAYERS),
            ("Поиск", Act::Search, "fan.prof.search", ICON_SEARCH),
            ("Метки", Act::Bookmarks, "fan.prof.marks", ICON_BOOKMARK),
        ];
        for (label, act, id, icon) in more.into_iter().take(kids.saturating_sub(3)) {
            profiler = profiler.child(Child::new(label, act).id(id).glyph(glyph(icon)));
        }
        let downloads = Node::new("Загрузки", Act::Downloads)
            .id("fan.downloads")
            .glyph(glyph(ICON_DOWNLOAD))
            .hint("Файлы в очереди");
        let downloads = if self.downloads > 0 {
            downloads.badge(Badge::count(self.downloads))
        } else {
            downloads
        };
        let mut r = Radial::new()
            .node(
                Node::new("Обзор", Act::Overview)
                    .id("fan.overview")
                    .glyph(glyph(ICON_HOME))
                    .hint("Сводка сессии")
                    .child(Child::new("Сводка", Act::Summary).id("fan.overview.sum"))
                    .child(Child::new("Журнал", Act::Journal).id("fan.overview.log")),
            )
            .node(
                Node::new("Поиск", Act::Search)
                    .id("fan.search")
                    .glyph(glyph(ICON_SEARCH))
                    .hint("По проекту"),
            )
            .node(
                Node::new("Слои", Act::Layers)
                    .id("fan.layers")
                    .glyph(glyph(ICON_LAYERS)),
            )
            .node(profiler)
            .node(
                Node::new("Закладки", Act::Bookmarks)
                    .id("fan.bookmarks")
                    .glyph(glyph(ICON_BOOKMARK)),
            )
            .node(downloads)
            .node({
                let map = Node::new("Карта", Act::Map)
                    .id("fan.map")
                    .glyph(glyph(ICON_MAP));
                if map_kids {
                    map.child(Child::new("Высоты", Act::Layers).id("fan.map.height"))
                        .child(Child::new("Метки", Act::Bookmarks).id("fan.map.marks"))
                } else {
                    map
                }
            })
            .node(
                Node::new("Отладка", Act::Debug)
                    .id("fan.debug")
                    .glyph(glyph(ICON_BUG_REPORT))
                    .enabled(false)
                    .hint("Нет процесса"),
            );
        if showcase {
            r.push(
                Node::toggle("Звук", self.sound)
                    .id("fan.sound")
                    .glyph(glyph(ICON_VOLUME_UP))
                    .hint("Переключатель"),
            );
            r.push(
                Node::stepper("Масштаб", self.zoom_step, 0.5..=2.0, 0.25)
                    .id("fan.zoom")
                    .value_text(format!("×{}", self.zoom_step))
                    .wheel_step(true)
                    .hint("Половины или колесо мыши"),
            );
            r.push(
                Node::gauge("Заряд", self.profiler)
                    .id("fan.charge")
                    .glyph(glyph(ICON_BOLT)),
            );
            r.push(
                Node::new("Сброс", Act::Snapshots)
                    .id("fan.reset")
                    .glyph(glyph(ICON_AUTORENEW))
                    .hold_to_confirm(Duration::from_millis(1200))
                    .hint("Удерживайте"),
            );
            r.push(self.showcase("fan"));
        }
        r
    }

    /// Сотовое поле: 24 узла от центра — с детьми (в том числе в кольце 2),
    /// бейджем, прогрессом, переключатель, шаг, выключенный; узлы,
    /// добавленные в свободные слоты, — в конце (позицию ставит
    /// `RadialState::slots`).
    pub fn field(&self) -> Radial<'static, Act> {
        let plain = |label: &'static str, act: Act, id: &'static str, icon: Icon| {
            Node::new(label, act).id(id).glyph(glyph(icon))
        };
        let downloads = plain("Загрузки", Act::Downloads, "field.downloads", ICON_DOWNLOAD)
            .hint("Файлы в очереди");
        let downloads = if self.downloads > 0 {
            downloads.badge(Badge::count(self.downloads))
        } else {
            downloads
        };
        let mut r = Radial::new()
            .node(
                plain("Обзор", Act::Overview, "field.overview", ICON_DASHBOARD)
                    .hint("Сводка сессии")
                    .child(Child::new("Сводка", Act::Summary).id("field.overview.sum"))
                    .child(Child::new("Журнал", Act::Journal).id("field.overview.log")),
            )
            .node(plain("Карта", Act::Map, "field.map", ICON_MAP))
            .node(downloads)
            .node(
                plain("Профайлер", Act::Profiler, "field.profiler", ICON_SPEED)
                    .progress(self.profiler)
                    .hint("Захват идёт"),
            )
            .node(
                Node::toggle("Звук", self.sound)
                    .id("field.sound")
                    .glyph(glyph(ICON_VOLUME_UP))
                    .hint("Озвучка событий"),
            )
            .node(
                Node::stepper("Масштаб", self.zoom_step, 0.5..=2.0, 0.25)
                    .id("field.zoom")
                    .hint("Колесо или половины"),
            )
            .node(plain("Поиск", Act::Search, "field.search", ICON_SEARCH))
            .node(plain(
                "Закладки",
                Act::Bookmarks,
                "field.bookmarks",
                ICON_BOOKMARK,
            ))
            .node(
                Node::container("Память")
                    .id("field.memory")
                    .glyph(glyph(ICON_MEMORY))
                    .badge(Badge::dot())
                    .child(Child::new("Кучи", Act::Heaps).id("field.mem.heaps"))
                    .child(Child::new("Утечки", Act::Leaks).id("field.mem.leaks"))
                    .child(Child::new("Снимки", Act::Snapshots).id("field.mem.snap")),
            )
            .node(plain("Слои", Act::Layers, "field.layers", ICON_LAYERS))
            .node(plain("Стеки", Act::Stacks, "field.stacks", ICON_STACKS))
            .node(
                plain("Отладка", Act::Debug, "field.debug", ICON_BUG_REPORT)
                    .enabled(false)
                    .hint("Нет процесса"),
            )
            .node(plain(
                "Аналитика",
                Act::Overview,
                "field.analytics",
                ICON_ANALYTICS,
            ))
            .node(plain("Чат", Act::Chat, "field.chat", ICON_CHAT))
            .node(plain("Группа", Act::Party, "field.party", ICON_GROUP))
            .node(plain(
                "Персонаж",
                Act::Character,
                "field.character",
                ICON_PERSON,
            ))
            .node(plain("Щит", Act::Shield, "field.shield", ICON_SHIELD))
            .node(plain("Рывок", Act::Dash, "field.dash", ICON_DIRECTIONS_RUN))
            .node(plain("Метка цели", Act::Mark, "field.mark", ICON_GPS_FIXED))
            .node(plain("Сбор", Act::Loot, "field.loot", ICON_BACKPACK))
            .node(plain(
                "Избранное",
                Act::Bookmarks,
                "field.favorite",
                ICON_FAVORITE,
            ))
            .node(plain("Зелье", Act::Potion, "field.potion", ICON_HEALING))
            .node(plain("Настройки", Act::Overview, "field.tune", ICON_TUNE))
            .node(plain("Рядом", Act::Mark, "field.near", ICON_MY_LOCATION))
            .node(self.showcase("field"));
        for &k in &self.field_added {
            r.push(
                Node::new("Новый", Act::Slot(k))
                    .id(("field.new", k))
                    .glyph(glyph(ICON_STAR)),
            );
        }
        r
    }

    /// Панель автобоя (U8): Старт/Стоп с удержанием, режимы-переключатели,
    /// шаг порога HP, индикатор цели, автолечение.
    pub fn battle(&self) -> Radial<'static, Act> {
        let hold = Duration::from_millis(700);
        let mode = |label, m: Mode, id| Child::toggle(label, self.mode == m).id(id);
        Radial::new()
            .node(
                Node::new("Старт", Act::Battle(true))
                    .id("b.start")
                    .glyph(glyph(ICON_PLAY_ARROW))
                    .enabled(!self.battle_on)
                    .hold_to_confirm(hold)
                    .hint("Удерживайте"),
            )
            .node(
                Node::new("Стоп", Act::Battle(false))
                    .id("b.stop")
                    .glyph(glyph(ICON_STOP))
                    .enabled(self.battle_on)
                    .hold_to_confirm(hold)
                    .hint("Удерживайте"),
            )
            .node(
                Node::container("Режим")
                    .id("b.mode")
                    .glyph(glyph(ICON_TUNE))
                    .child(mode("Атака", Mode::Attack, "b.mode.atk"))
                    .child(mode("Защита", Mode::Defend, "b.mode.def"))
                    .child(mode("Сбор", Mode::Gather, "b.mode.gat")),
            )
            .node(
                Node::stepper("Порог HP", self.hp_threshold, 0.0..=100.0, 5.0)
                    .id("b.thr")
                    .wheel_step(true)
                    .hint("Лечиться ниже"),
            )
            .node(
                Node::gauge(self.target_name(), self.target_hp())
                    .id("b.target")
                    .glyph(glyph(ICON_GPS_FIXED)),
            )
            .node(
                Node::toggle("Автолечение", self.auto_heal)
                    .id("b.heal")
                    .glyph(glyph(ICON_FAVORITE)),
            )
    }

    /// Хаб автобоя: статус в свёрнутом виде — значок, победы, здоровье цели.
    pub fn battle_hub(&self) -> Hub<'static> {
        let hub = Hub::new()
            .glyph(glyph(if self.battle_on {
                ICON_SWORDS
            } else {
                ICON_AUTORENEW
            }))
            .progress(self.target_hp());
        if self.kills > 0 {
            hub.badge(Badge::count(self.kills))
        } else if self.battle_on {
            hub.badge(Badge::dot())
        } else {
            hub
        }
    }

    /// Вторая панель: быстрые действия.
    pub fn quick(&self) -> Radial<'static, Act> {
        Radial::new()
            .node(
                Node::new("Зелье", Act::Potion)
                    .id("q.potion")
                    .glyph(glyph(ICON_HEALING))
                    .badge(Badge::count(self.potions))
                    .enabled(self.potions > 0),
            )
            .node(
                Node::new("Щит", Act::Shield)
                    .id("q.shield")
                    .glyph(glyph(ICON_SHIELD))
                    .enabled(self.shield_ready),
            )
            .node(
                Node::new("Рывок", Act::Dash)
                    .id("q.dash")
                    .glyph(glyph(ICON_DIRECTIONS_RUN)),
            )
            .node(
                Node::new("Метка", Act::Mark)
                    .id("q.mark")
                    .glyph(glyph(ICON_MY_LOCATION)),
            )
            .node(
                Node::new("Сбор", Act::Loot)
                    .id("q.loot")
                    .glyph(glyph(ICON_BACKPACK)),
            )
    }

    /// Быстрые действия с «Сумкой» — 14 детей всех видов (в классе `Tiny`
    /// — список в своём слое, Task 21): док-панель и вкладка с рамкой.
    pub fn quick_bag(&self) -> Radial<'static, Act> {
        let mut bag = Node::container("Сумка")
            .id("q.bag")
            .glyph(glyph(ICON_BACKPACK))
            .badge(Badge::count(14))
            .child(
                Child::new("Зелье лечения", Act::Potion)
                    .id("bag.potion")
                    .glyph(glyph(ICON_HEALING))
                    .badge(Badge::count(self.potions)),
            )
            .child(Child::toggle("Автосбор", self.sound).id("bag.auto"))
            .child(
                Child::stepper("Порог HP", self.hp_threshold, 0.0..=100.0, 5.0)
                    .id("bag.thr")
                    .wheel_step(true),
            )
            .child(Child::gauge("Вес", 0.62).id("bag.weight"))
            .child(
                Child::new("Свиток", Act::Item(0))
                    .id("bag.scroll")
                    .progress(0.35),
            )
            .child(
                Child::new("Бомба", Act::Item(1))
                    .id("bag.bomb")
                    .hold_to_confirm(Duration::from_millis(600)),
            )
            .child(
                Child::new("Ключ", Act::Item(2))
                    .id("bag.key")
                    .enabled(false),
            );
        for (i, name) in [
            "Верёвка",
            "Факел",
            "Карта",
            "Компас",
            "Хлеб",
            "Вода",
            "Стрелы",
        ]
        .into_iter()
        .enumerate()
        {
            bag.push_child(Child::new(name, Act::Item(3 + i as u8)).id(("bag", i)));
        }
        let mut r = self.quick();
        r.push(bag);
        r
    }

    /// Палитра по Ctrl+Space (U3): панели док-макета Vailcore.
    pub fn palette(&self) -> Radial<'static, Act> {
        Radial::new()
            .node(
                Node::new("Персонаж", Act::Character)
                    .id("p.char")
                    .glyph(glyph(ICON_PERSON)),
            )
            .node(
                Node::new("Группа", Act::Party)
                    .id("p.party")
                    .glyph(glyph(ICON_GROUP)),
            )
            .node(
                Node::new("Цель", Act::Mark)
                    .id("p.target")
                    .glyph(glyph(ICON_GPS_FIXED)),
            )
            .node(
                Node::new("Действия", Act::Dash)
                    .id("p.actions")
                    .glyph(glyph(ICON_BOLT)),
            )
            .node(
                Node::new("Чат", Act::Chat)
                    .id("p.chat")
                    .glyph(glyph(ICON_CHAT))
                    .badge(Badge::count(2)),
            )
            .node(
                Node::new("Карта", Act::Map)
                    .id("p.map")
                    .glyph(glyph(ICON_MAP)),
            )
    }
}

/// Камера радара: центр мира в экранной точке + масштаб.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pan: Vec2,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pan: vec2(0.0, 0.0),
            zoom: 1.0,
        }
    }
}
