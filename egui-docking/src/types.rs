//! Публичные типы: идентификаторы, панель, цели сброса, события.

use egui::{Color32, Rect};
use egui_tabs::{Badge, TabItem, TabStatus};

/// Стабильный идентификатор панели — ключ раскладки ([`crate::DockLayout`]).
///
/// Задаётся приложением: числом ([`Self::new`]) или именем
/// ([`Self::named`], FNV-1a — одинаков между запусками и версиями
/// компилятора, в отличие от `std::hash`). Уникальность внутри одного
/// [`crate::DockState`] — забота приложения.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
pub struct PanelId(pub u64);

impl PanelId {
    /// Id из числа.
    #[must_use]
    pub const fn new(v: u64) -> Self {
        Self(v)
    }

    /// Id из имени (FNV-1a 64 по байтам UTF-8): `"stats"` всегда даёт
    /// один и тот же id.
    #[must_use]
    pub const fn named(name: &str) -> Self {
        let b = name.as_bytes();
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut i = 0;
        while i < b.len() {
            h ^= b[i] as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
            i += 1;
        }
        Self(h)
    }
}

impl From<u64> for PanelId {
    fn from(v: u64) -> Self {
        Self(v)
    }
}

impl From<&str> for PanelId {
    fn from(name: &str) -> Self {
        Self::named(name)
    }
}

/// Идентификатор группы вкладок (листа дерева или плавающего окна).
///
/// Живёт в пределах одного [`crate::DockState`] и в раскладку не
/// сохраняется: после [`crate::DockState::from_layout`] группы получают
/// новые id. Группу, которой больше нет, API просто не находит.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupId(pub(crate) u64);

impl GroupId {
    /// Числовое значение (для отладки и ключей `egui::Id`).
    #[must_use]
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Ось разделения.
///
/// Перечисление намеренно исчерпывающее (закрытое множество из двух осей):
/// `match` по нему не требует ветки `_`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SplitAxis {
    /// Дети рядом, слева направо (вертикальный разделитель).
    Horizontal,
    /// Дети друг под другом, сверху вниз (горизонтальный разделитель).
    Vertical,
}

/// Зона сброса относительно группы или всей области докинга.
///
/// Перечисление намеренно исчерпывающее (закрытое множество: центр и четыре
/// стороны, как «компас» цели): `match` по нему не требует ветки `_`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DropZone {
    /// Вкладкой в группу (для области — в первую группу или новый корень).
    Center,
    /// Сплитом слева: новая часть левее.
    Left,
    /// Сплитом справа: новая часть правее.
    Right,
    /// Сплитом сверху: новая часть выше.
    Top,
    /// Сплитом снизу: новая часть ниже.
    Bottom,
}

impl DropZone {
    /// Все зоны в порядке отрисовки «компаса».
    pub const ALL: [Self; 5] = [
        Self::Center,
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
    ];

    /// Ось сплита и «новая часть первая» для боковых зон; `None` — центр.
    #[must_use]
    pub(crate) fn split(self) -> Option<(SplitAxis, bool)> {
        match self {
            Self::Center => None,
            Self::Left => Some((SplitAxis::Horizontal, true)),
            Self::Right => Some((SplitAxis::Horizontal, false)),
            Self::Top => Some((SplitAxis::Vertical, true)),
            Self::Bottom => Some((SplitAxis::Vertical, false)),
        }
    }

    /// Часть `rect` со стороны зоны долей `frac` (центр — весь `rect`).
    #[must_use]
    pub fn part_of(self, rect: Rect, frac: f32) -> Rect {
        if !rect.is_finite() || !rect.is_positive() {
            return Rect::NOTHING;
        }
        let frac = egui_mods_core::sanitize::clamp_or(frac, 0.0, 1.0, 0.5);
        let (w, h) = (rect.width() * frac, rect.height() * frac);
        match self {
            Self::Center => rect,
            Self::Left => Rect::from_min_max(rect.min, egui::pos2(rect.left() + w, rect.bottom())),
            Self::Right => Rect::from_min_max(egui::pos2(rect.right() - w, rect.top()), rect.max),
            Self::Top => Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + h)),
            Self::Bottom => {
                Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - h), rect.max)
            }
        }
    }
}

/// Куда переместить панель или плавающую группу
/// ([`crate::DockState::move_panel`], [`crate::DockState::dock_floating`]).
///
/// Перечисление `#[non_exhaustive]`: новые виды целей (например, «в
/// конкретное место ленты») добавятся без слома API — в `match` нужна
/// ветка `_`.
#[derive(Copy, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DockTarget {
    /// В группу (`Center`) или сплитом рядом с ней (стороны). Боковые зоны
    /// у плавающей группы трактуются как `Center`.
    Group(GroupId, DropZone),
    /// К краю всей области: новый сплит над корнем (доля
    /// [`crate::DockConfig::edge_drop_fraction`]). `Center` — в первую
    /// группу, а в пустом доке — новый корень.
    Root(DropZone),
    /// В новое плавающее окно с прямоугольником `rect` (экранные точки).
    Float(Rect),
}

/// Панель дока: данные приложения `T` + id + политика докинга.
///
/// `T` реализует [`TabItem`] (заголовок, иконка, бейдж, статус вкладки —
/// как в `egui-tabs`); панель делегирует ему всё, кроме закрытия, которое
/// дополнительно ограничено [`Self::allow_close`].
///
/// Флаги — «запреты» уровня панели поверх глобального
/// [`crate::DockConfig::docking_enabled`] (по умолчанию выключен):
/// разрешение панели само докинг не включает.
///
/// # Именование
/// Для каждого флага три метода: `allow_*` (билдер при создании),
/// `set_allow_*` (на лету) и `can_*` (итог: флаг панели с учётом зависимых
/// условий; глобальный флаг дока не входит).
#[derive(Clone, Debug)]
pub struct DockPanel<T> {
    id: PanelId,
    /// Данные приложения.
    pub value: T,
    allow_dock: bool,
    allow_float: bool,
    allow_close: bool,
}

impl<T> DockPanel<T> {
    /// Панель с id и данными; докинг, вынос в окно и закрытие разрешены
    /// (при включённом глобальном докинге).
    pub fn new(id: impl Into<PanelId>, value: T) -> Self {
        Self {
            id: id.into(),
            value,
            allow_dock: true,
            allow_float: true,
            allow_close: true,
        }
    }

    /// Разрешить панели участвовать в докинге (перетаскивание между
    /// группами, сплит, вынос в окно). `false` — панель закреплена в своей
    /// группе даже при включённом докинге (перестановка внутри ленты
    /// остаётся — это функция `egui-tabs`).
    #[must_use]
    pub fn allow_dock(mut self, on: bool) -> Self {
        self.allow_dock = on;
        self
    }

    /// Разрешить вынос в плавающее окно (требует и [`Self::allow_dock`]).
    #[must_use]
    pub fn allow_float(mut self, on: bool) -> Self {
        self.allow_float = on;
        self
    }

    /// Разрешить закрытие из UI (крестик, средняя кнопка, меню, × окна).
    #[must_use]
    pub fn allow_close(mut self, on: bool) -> Self {
        self.allow_close = on;
        self
    }

    /// Id панели.
    #[must_use]
    pub fn id(&self) -> PanelId {
        self.id
    }

    /// Панель участвует в докинге (флаг панели, без учёта глобального).
    #[must_use]
    pub fn can_dock(&self) -> bool {
        self.allow_dock
    }

    /// Панель можно вынести в окно (флаги панели, без учёта глобального).
    #[must_use]
    pub fn can_float(&self) -> bool {
        self.allow_dock && self.allow_float
    }

    /// Изменить [`Self::allow_dock`] на лету.
    pub fn set_allow_dock(&mut self, on: bool) {
        self.allow_dock = on;
    }

    /// Изменить [`Self::allow_float`] на лету.
    pub fn set_allow_float(&mut self, on: bool) {
        self.allow_float = on;
    }

    /// Изменить [`Self::allow_close`] на лету.
    pub fn set_allow_close(&mut self, on: bool) {
        self.allow_close = on;
    }
}

impl<T: TabItem> DockPanel<T> {
    /// Закрываемая из UI: флаг панели и [`TabItem::is_closable`].
    #[must_use]
    pub fn can_close(&self) -> bool {
        self.allow_close && self.value.is_closable()
    }
}

impl<T: TabItem> TabItem for DockPanel<T> {
    fn title(&self) -> &str {
        self.value.title()
    }
    fn icon(&self) -> Option<&str> {
        self.value.icon()
    }
    fn badge(&self) -> Option<Badge> {
        self.value.badge()
    }
    fn status(&self) -> TabStatus {
        self.value.status()
    }
    fn tooltip(&self) -> Option<&str> {
        self.value.tooltip()
    }
    fn tab_color(&self) -> Option<Color32> {
        self.value.tab_color()
    }
    fn dot_color(&self) -> Option<Color32> {
        self.value.dot_color()
    }
    fn text_color(&self) -> Option<Color32> {
        self.value.text_color()
    }
    fn is_closable(&self) -> bool {
        self.can_close()
    }
    fn is_pinned(&self) -> bool {
        self.value.is_pinned()
    }
    fn show_preview(&self) -> bool {
        self.value.show_preview()
    }
}

/// Контекст отрисовки панели (третий аргумент замыкания
/// [`crate::dock_area`]).
#[derive(Copy, Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PanelCtx {
    /// Панель.
    pub panel: PanelId,
    /// Её группа.
    pub group: GroupId,
    /// Группа в плавающем окне.
    pub floating: bool,
    /// Группа в фокусе (последняя, где нажимали мышью или активировали).
    pub focused: bool,
    /// Группа развёрнута на всю область.
    pub maximized: bool,
    /// Прямоугольник тела панели (под лентой вкладок).
    pub rect: Rect,
}

/// Событие дока за кадр.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DockEvent {
    /// Пользователь активировал вкладку (клик, клавиатура, меню).
    Activated(PanelId),
    /// Панель закрыта и удалена из дока.
    Closed(PanelId),
    /// Запрошено закрытие при [`crate::DockConfig::defer_close`]: панель
    /// ещё в доке, удалите её сами ([`crate::DockState::remove_panel`]).
    CloseRequested(PanelId),
    /// Панель перенесена в другую группу или в новый сплит.
    Moved(PanelId),
    /// Панель вынесена в плавающее окно.
    Floated(PanelId),
    /// Панель из плавающего окна вернулась в дерево.
    Docked(PanelId),
    /// Развёрнутая группа сменилась (`None` — восстановлена раскладка).
    MaximizeToggled(Option<GroupId>),
    /// `+` или двойной клик по пустому месту ленты группы
    /// (`TabControlConfig::show_add_button` / `add_on_double_click`).
    AddRequested(GroupId),
    /// Панель в фокусе ([`crate::DockState::focused_panel`]) сменилась за
    /// кадр: клик или клавиатура перевели фокус в другую группу, в группе
    /// фокуса сменилась активная вкладка, панель закрыли. Не больше одного
    /// за кадр, последним. Раскладку не меняет. Смены, сделанные самим
    /// приложением между кадрами, не сообщаются.
    FocusChanged(Option<PanelId>),
}

/// Итог кадра [`crate::dock_area`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DockEvents {
    pub(crate) list: Vec<DockEvent>,
    pub(crate) layout_changed: bool,
    pub(crate) dragging: bool,
}

impl DockEvents {
    /// Все события кадра в порядке возникновения.
    #[must_use]
    pub fn events(&self) -> &[DockEvent] {
        &self.list
    }

    /// Закрытые за кадр панели.
    pub fn closed(&self) -> impl Iterator<Item = PanelId> + '_ {
        self.list.iter().filter_map(|e| match e {
            DockEvent::Closed(p) => Some(*p),
            _ => None,
        })
    }

    /// Запросы закрытия ([`crate::DockConfig::defer_close`]).
    pub fn close_requested(&self) -> impl Iterator<Item = PanelId> + '_ {
        self.list.iter().filter_map(|e| match e {
            DockEvent::CloseRequested(p) => Some(*p),
            _ => None,
        })
    }

    /// Последняя активированная за кадр панель.
    #[must_use]
    pub fn activated(&self) -> Option<PanelId> {
        self.list.iter().rev().find_map(|e| match e {
            DockEvent::Activated(p) => Some(*p),
            _ => None,
        })
    }

    /// Раскладка изменилась (перенос, сплит, вынос, закрытие, перестановка
    /// вкладок, активная вкладка, изменение разделителя, разворот) — повод
    /// сохранить [`crate::DockState::layout`].
    /// Для разделителя сигнал выдаётся один раз при завершении или отмене
    /// изменённого жеста; геометрия обновляется уже в промежуточных кадрах.
    #[must_use]
    pub fn layout_changed(&self) -> bool {
        self.layout_changed
    }

    /// Идёт перетаскивание панели или плавающего окна по целям докинга.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    pub(crate) fn push(&mut self, e: DockEvent) {
        match e {
            DockEvent::AddRequested(_)
            | DockEvent::CloseRequested(_)
            | DockEvent::FocusChanged(_) => {}
            _ => self.layout_changed = true,
        }
        self.list.push(e);
    }
}
