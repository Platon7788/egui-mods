//! Раскладки видов (спека §5.1а): чистые функции без `Ui`.
//!
//! Раскладка по числу мест, диаметру и масштабированному стилю кладёт формы
//! узлов ([`Shape`]), якоря подписей и чипов, порядок обхода; отдаёт соседей
//! для стрелок и декор (хаб, подложка, дети). Движок одинаково работает с любой
//! раскладкой: попадание, фокус, страницы и чипы не знают, круг это или соты.
//!
//! # Расширение: свой [`Arrangement`]
//!
//! Модуль опубликован после этапа 3. Потребитель может реализовать
//! [`Arrangement`] у себя и проверить раскладку чистыми вызовами
//! ([`Arrangement::layout`], [`Arrangement::neighbor`], [`Arrangement::decor`])
//! с [`Params::new`]. **Рисовать** свою раскладку встроенными размещениями пока
//! нельзя: публичного вида (`CustomView`) нет — он появится по явной
//! потребности, добавить его можно без поломки этого API.
//!
//! Правила устойчивости (чтобы публичный API не ломался):
//!
//! - перечисления и структуры модуля — `#[non_exhaustive]`: потребитель не
//!   строит их литералами, а `match` по ним требует ветку `_`;
//! - [`Params`] строит крейт; поля только для чтения, [`Params::new`] —
//!   для тестов раскладки;
//! - [`Slot`] и [`Decor`] строятся через `new` и билдеры;
//! - **новые методы [`Arrangement`] добавляются только с реализацией по
//!   умолчанию**, новые поля — только в `#[non_exhaustive]`-типах;
//! - внутренним крючкам, которым нужны закрытые типы (тяга и лупа поля сот,
//!   жест, ориентация веера), в трейте места нет: они живут в диспетчере по
//!   виду, а не в трейте.
//!
//! Реализации крейта: орбита, соты `hex::{HexOrbitArrangement,
//! HexFieldArrangement}`, веер и тестовая `HexRing` — закрыты.

use std::f32::consts::PI;

use egui::{Align2, Pos2, Rect, Vec2, vec2};
use egui_mods_core::sanitize::{finite_or, positive_or};
use smallvec::SmallVec;

use crate::geom;
use crate::style::RadialStyle;

mod fan;
mod hex;
pub(crate) mod wheel;

pub use crate::geom::{Plate, Poly, Shape};
pub use fan::FanChildren;
pub(crate) use fan::{
    FAN_K_MIN, FanFrame, badge_box, cell_badge, cell_drawn, fan_arrangement, fan_fit, fan_frame,
};
pub(crate) use hex::{
    FieldFx, HEX_DRAW, HEX_ORBIT_CELLS, HUB_HEX_K, HexFieldArrangement, HexOrbitArrangement,
    LENS_SECS, PAN_SECS, Picture, clamp_pan, field_activation, filter_pan, pan_offset, picture,
    scale_k,
};
pub(crate) use wheel::WheelArrangement;

/// Диаметр, для которого заданы метрики стиля (спека §4.2).
pub(crate) const BASE_DIAMETER: f32 = 480.0;
/// Минимальная цель попадания, pt (спека §4.2).
pub(crate) const MIN_TARGET: f32 = 28.0;
/// Верхняя граница диаметра (защита от враждебных чисел).
const MAX_DIAMETER: f32 = 16384.0;
/// Отступ чипа от границы площади при прижиме, pt.
const CHIP_MARGIN: f32 = 2.0;
/// Зазор между узлом и подписью — доля размера узла.
const LABEL_GAP: f32 = 0.16;
/// Доля «полухорды», до которой ужимается узел, если мест больше, чем влезает.
const SHRINK: f32 = 0.96;
/// Наименьший значок, pt (половина наименьшего узла [`MIN_TARGET`]); стиль с
/// меньшим `icon_size` сохраняет свой.
const MIN_ICON: f32 = 14.0;
/// Наименьшая высота чипа, pt.
const MIN_CHIP_H: f32 = 20.0;
/// Наименьшее отношение ширины чипа к высоте.
const MIN_CHIP_ASPECT: f32 = 2.5;

/// Стиль для диаметра `diameter`: `normalized`, затем `scaled(d / 480)`, затем
/// нижние границы целей: узел и хаб не меньше `MIN_TARGET`, чип не ниже
/// 20 pt и не уже `2,5 · chip_h`. Мусорный диаметр → 480.
#[must_use]
pub fn scaled_style(style: &RadialStyle, diameter: f32) -> RadialStyle {
    let d = positive_or(diameter, BASE_DIAMETER).min(MAX_DIAMETER);
    let base = style.normalized();
    let mut s = base.scaled(d / BASE_DIAMETER);
    s.node_size = s.node_size.max(MIN_TARGET);
    s.hub_size = s.hub_size.max(MIN_TARGET);
    // Значок не мельчит вместе с диаметром: узел-то зажат снизу 28 pt
    // (без этого в `Tiny`/`Hub` значок 5–8 pt в круге 28 pt — точка).
    s.icon_size = s.icon_size.max(base.icon_size.min(MIN_ICON));
    s.chip_h = s.chip_h.max(MIN_CHIP_H);
    s.chip_w = s.chip_w.max(MIN_CHIP_ASPECT * s.chip_h);
    s
}

/// Направление навигации с клавиатуры.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dir {
    /// Стрелка влево.
    Left,
    /// Стрелка вправо.
    Right,
    /// Стрелка вверх.
    Up,
    /// Стрелка вниз.
    Down,
    /// `Home` — к первому месту (ребёнку).
    Home,
    /// `End` — к последнему месту (ребёнку).
    End,
}

/// Куда ведёт стрелка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Nav {
    /// На место кольца.
    Slot(usize),
    /// Внутрь — к чипам раскрытого узла (колесо: ↑/↓ внутрь/наружу).
    IntoChips,
    /// Наружу — из чипов к узлу.
    OutOfChips,
    /// На чип `j` раскрытого узла (ответ [`Arrangement::chip_neighbor`]).
    Chip(usize),
    /// Некуда.
    None,
}

/// Геометрия детей для стрелок ([`Arrangement::chip_neighbor_in`]): формы
/// детей раскрытого места кадра (по порядку детей), само место и то, как
/// показаны дети.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct ChipNav<'s> {
    /// Формы детей (в покое), индекс — номер ребёнка.
    pub chips: &'s [Shape],
    /// Место-родитель (`None` — неизвестно: стрелки без геометрии).
    pub parent: Option<&'s Slot>,
    /// Как разложены дети.
    pub mode: ChildMode,
}

impl<'s> ChipNav<'s> {
    /// Вход стрелок в детях: формы `chips`, место-родитель `parent`, режим
    /// `mode`.
    #[must_use]
    pub fn new(chips: &'s [Shape], parent: Option<&'s Slot>, mode: ChildMode) -> Self {
        Self {
            chips,
            parent,
            mode,
        }
    }
}

/// Якорь подписи: точка и выравнивание текста относительно неё (подпись
/// снаружи кольца «прилипает» к своей стороне).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct LabelAnchor {
    /// Точка привязки подписи.
    pub pos: Pos2,
    /// Выравнивание текста относительно `pos`.
    pub align: Align2,
}

/// Якорь чипов узла: чипы встают по дуге радиуса `radius` вокруг `center`,
/// веером вокруг угла `angle` (градусы, соглашение `geom`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ChipAnchor {
    /// Центр дуги чипов.
    pub center: Pos2,
    /// Радиус дуги чипов, pt.
    pub radius: f32,
    /// Угол середины веера чипов, градусы (соглашение `geom`: 0° — вправо,
    /// 90° — вниз).
    pub angle: f32,
}

/// Место узла в раскладке.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Slot {
    /// Форма попадания (и ограничивающий прямоугольник для регистрации).
    pub shape: Shape,
    /// Направление от центра панели, градусы (комета, подпись).
    pub angle: f32,
    /// Где подпись места.
    pub label: LabelAnchor,
    /// Где чипы раскрытого места.
    pub chip: ChipAnchor,
    /// Позиция в порядке обхода (перестановка `0..n`).
    pub order: usize,
    /// Осевые координаты клетки у сотовых раскладок (`None` у круга).
    pub(crate) cell: Option<(i32, i32)>,
}

impl Slot {
    /// Место с формой `shape` и направлением `angle` (градусы от центра
    /// панели). Подпись — по центру формы, чипы — по дуге вокруг центра формы
    /// на расстоянии полуразмера плюс 12 pt, порядок обхода — 0: раскладка
    /// обязана задать [`Self::order`] (перестановка `0..n`), иначе стрелки по
    /// умолчанию не отличат места.
    #[must_use]
    pub fn new(shape: Shape, angle: f32) -> Self {
        let b = shape.bounds();
        let center = b.center();
        let radius = 0.5 * b.width().max(b.height()) + 12.0;
        Self {
            shape,
            angle,
            label: LabelAnchor {
                pos: center,
                align: Align2::CENTER_CENTER,
            },
            chip: ChipAnchor {
                center,
                radius,
                angle,
            },
            order: 0,
            cell: None,
        }
    }

    /// Якорь подписи.
    #[must_use]
    pub fn label(mut self, pos: Pos2, align: Align2) -> Self {
        self.label = LabelAnchor { pos, align };
        self
    }

    /// Якорь чипов: дуга радиуса `radius` вокруг `center`, веер вокруг угла
    /// `angle`.
    #[must_use]
    pub fn chip(mut self, center: Pos2, radius: f32, angle: f32) -> Self {
        self.chip = ChipAnchor {
            center,
            radius,
            angle,
        };
        self
    }

    /// Позиция в порядке обхода.
    #[must_use]
    pub fn order(mut self, order: usize) -> Self {
        self.order = order;
        self
    }
}

/// Чем хаб раскладки является для ввода и рисования.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HubKind {
    /// Кнопка (`Orbit`; кнопка-хаб `HexField` в классе `Hub`): нажатие
    /// сворачивает панель или шлёт `HubClicked`.
    Button,
    /// Карточка `HexOrbit`: нажимается, как кнопка, и показывает строку
    /// состояния.
    Card,
    /// Невидимая остановка Tab `HexField` (R9) на прямоугольнике центральной
    /// клетки: не цель указателя (`Engine::resolve` её не отдаёт, egui её
    /// прямоугольник попадания пуст — `engine::input`), регистрируется только
    /// фокусируемой; клик с
    /// клавиатуры относится к roving-цели, без неё — ничего.
    FocusOnly,
}

/// Декор раскладки: хаб и его вид. Трек кольца рисует `paint::paint_ring`
/// сам (по радиусу кольца и стилю); треки сотовых видов — их рисование.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Decor {
    /// Форма хаба (попадание и рисование).
    pub hub: Shape,
    /// Что делает хаб.
    pub kind: HubKind,
    /// Место названия и подсказки внутри вида (веер — пустая часть подложки,
    /// R-F8; колесо — центр); `None` — строка состояния, как у орбиты.
    pub card: Option<Rect>,
}

impl Decor {
    /// Хаб формы `hub` и вида `kind`, без карточки (строка состояния, как у
    /// орбиты).
    #[must_use]
    pub fn new(hub: Shape, kind: HubKind) -> Self {
        Self {
            hub,
            kind,
            card: None,
        }
    }

    /// Место названия и подсказки внутри вида.
    #[must_use]
    pub fn card(mut self, card: Rect) -> Self {
        self.card = Some(card);
        self
    }
}

/// Ориентация четверти веера (R-F1): угол рамки, из которого он раскрыт.
/// Разрешённая — без `Auto` (её разрешает размещение, Task 6). Остальные виды
/// её не читают.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Quadrant {
    /// Вершина у левого верхнего угла (веер раскрыт вправо вниз).
    TopLeft,
    /// Вершина у правого верхнего угла (веер раскрыт влево вниз).
    TopRight,
    /// Вершина у левого нижнего угла (веер раскрыт вправо вверх).
    BottomLeft,
    /// Умолчание (`Corner::Auto` без подсказки — правый нижний угол, R-F4).
    #[default]
    BottomRight,
}

impl Quadrant {
    /// Отражение локальной четверти на экран с вершиной `origin` (R-F1):
    /// `TopLeft` → `(+1, +1)`, `TopRight` → `(−1, +1)`, `BottomLeft` →
    /// `(+1, −1)`, `BottomRight` → `(−1, −1)`.
    #[must_use]
    pub(crate) fn facing(self, origin: Pos2) -> geom::Facing {
        let (sx, sy) = match self {
            Self::TopLeft => (1.0, 1.0),
            Self::TopRight => (-1.0, 1.0),
            Self::BottomLeft => (1.0, -1.0),
            Self::BottomRight => (-1.0, -1.0),
        };
        geom::Facing { origin, sx, sy }
    }

    /// Ориентация по сторонам вершины: `left` — хаб у левого края (веер
    /// раскрыт вправо), `top` — у верхнего.
    #[must_use]
    pub(crate) const fn from_sides(left: bool, top: bool) -> Self {
        match (left, top) {
            (true, true) => Self::TopLeft,
            (false, true) => Self::TopRight,
            (true, false) => Self::BottomLeft,
            (false, false) => Self::BottomRight,
        }
    }

    /// Вершина у левого края.
    #[must_use]
    pub(crate) const fn left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    /// Вершина у верхнего края.
    #[must_use]
    pub(crate) const fn top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    /// Все четыре (индекс — [`Self::index`]).
    pub(crate) const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    /// Номер в [`Self::ALL`].
    #[must_use]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

/// Дети раскрытого сектора колеса ([`crate::Wheel::children`], R-W5):
/// выбор постоянный (без автоматики) — место детей у жеста не должно
/// прыгать, это мышечная память.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum ChildrenStyle {
    /// Плитки — четырёхугольники над сектором в полосе за колесом (клин
    /// растёт с числом детей). Умолчание.
    #[default]
    Tiles,
    /// Выноски — столбец скошенных плашек сбоку колеса с полными
    /// подписями и прямой линией-указателем.
    Callouts,
}

/// Подложка вида (R-C2): контур для рисования и оракулов и выпуклые части,
/// точно его покрывающие (попадание и регистрация — по частям). Пусто — у
/// видов без подложки (`Orbit`, соты; подложка орбиты — свой круг
/// `Orbit::backdrop`).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Backdrop {
    /// Контур подложки (`None` — подложки нет).
    pub outline: Option<geom::Plate>,
    /// Выпуклые части, точно покрывающие контур (попадание и регистрация).
    pub parts: Vec<geom::Poly>,
}

impl Backdrop {
    /// Без подложки (память частей сохраняется).
    pub(crate) fn clear(&mut self) {
        self.outline = None;
        self.parts.clear();
    }
}

/// Как разложены дети раскрытого узла (рисование и стрелки выбирают по нему
/// свою ветку).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChildMode {
    /// Чипы по дуге (орбита, соты) — умолчание.
    #[default]
    Chips,
    /// Второй ряд трапеций на своей ленте (веер, R-F7).
    Row,
    /// Столбец скошенных плашек сбоку с линией-указателем (веер, R-F7).
    Plates,
    /// Плитки над сектором (колесо, R-W4).
    Tiles,
    /// Выноски сбоку колеса (R-W5).
    Callouts,
}

/// Декор детей раскрытого узла: лента ряда (контур и выпуклые части —
/// поглощают без действия), линия-указатель плашек (`[вершины], ребёнок`) и
/// режим раскладки. Буферы переиспользуются.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ChildDeco {
    /// Контур ленты ряда детей (`None` — ленты нет).
    pub plate: Option<geom::Plate>,
    /// Выпуклые части ленты (поглощают ввод без действия).
    pub plate_parts: SmallVec<[geom::Poly; 8]>,
    /// Линия-указатель: три вершины ломаной и ребёнок, к которому она ведёт.
    pub leader: Option<([Pos2; 3], usize)>,
    /// Как разложены дети.
    pub mode: ChildMode,
}

impl ChildDeco {
    /// Без декора, режим — чипы.
    pub(crate) fn clear(&mut self) {
        self.plate = None;
        self.plate_parts.clear();
        self.leader = None;
        self.mode = ChildMode::Chips;
    }
}

/// Вид ребёнка для раскладки детей (модель ребёнка; `More` — чип «ещё…»
/// страниц детей, R-C4). Контейнер-ребёнок раскладывается как действие.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChildKind {
    /// Действие (и контейнер-ребёнок). Умолчание.
    #[default]
    Action,
    /// Переключатель.
    Toggle,
    /// Шаг «−/+».
    Stepper,
    /// Индикатор доли.
    Gauge,
    /// Чип «ещё…» следующей страницы детей (R-C4).
    More,
}

/// Вход раскладки детей: место родителя, число детей (с «ещё…» — он
/// последний), ширина по содержимому и вид ребёнка `j`, стиль и рамка прижима.
#[non_exhaustive]
pub struct ChildIn<'s> {
    /// Место-родитель.
    pub slot: &'s Slot,
    /// Индекс места-родителя в раскладке.
    pub slot_index: usize,
    /// Число детей (с «ещё…» — он последний).
    pub count: usize,
    /// Ширина ребёнка `j` по содержимому, pt.
    pub width: &'s dyn Fn(usize) -> f32,
    /// Вид ребёнка `j`.
    pub kind: &'s dyn Fn(usize) -> ChildKind,
    /// Стиль (уже под диаметр).
    pub style: &'s RadialStyle,
    /// Рамка прижима детей.
    pub bounds: Rect,
}

/// Как место появляется при раскрытии (A1): вылет из центра (все виды) или
/// поворот вершин вокруг `pivot` на `deg·(1 − q)` (веер «складывается» на
/// первый луч, R-F10).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum Fold {
    /// Вылет из центра. Умолчание.
    #[default]
    Fly,
    /// Поворот вершин вокруг `pivot` на `deg·(1 − q)`.
    Rotate {
        /// Центр поворота.
        pivot: Pos2,
        /// Угол сложенного положения, градусы.
        deg: f32,
    },
}

/// Подсказка стрелкам от клавиатуры (память между нажатиями).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct NavHint {
    /// «Столбец» ↑/↓ у поля сот (R11): x центра, с которого начали ходить
    /// по вертикали, в координатах поля без сдвига.
    pub column_x: Option<f32>,
    /// Раскрытое место (его дети — цель `Nav::IntoChips`, веер R-F9); ставит
    /// движок перед [`Arrangement::neighbor`].
    pub open: Option<usize>,
}

/// Вход раскладки.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Params<'s> {
    /// Центр панели.
    pub center: Pos2,
    /// Диаметр квадрата панели.
    pub diameter: f32,
    /// Стиль, уже приведённый [`scaled_style`] к `diameter`.
    pub style: &'s RadialStyle,
    /// Панель свёрнута: места всё равно раскладываются (анимация закрытия
    /// рисуется по ним). Регистрировать узлы свёрнутой панели — не дело
    /// раскладки (движок их пропускает). Орбита его не читает.
    pub collapsed: bool,
    /// Площадь, к которой прижимаются чипы (обычно квадрат панели; у HUD —
    /// `content_rect`).
    pub chip_bounds: Rect,
    /// Рамка списка детей класса `Tiny` (свой слой поверх панели): окно у
    /// `show`/`show_in`/popup, `Host` у HUD — список не обрезается узкой
    /// панелью и не выходит за рамку.
    pub list_bounds: Rect,
    /// Сдвиг поля (`HexField`, тестовая `HexRing`; `Orbit` не использует).
    pub pan: Vec2,
    /// Позиции мест у раскладок с фиксированной сеткой
    /// ([`Arrangement::positions`] > 0): место `i` стоит в клетке
    /// `positions[i]`. Пусто — место `i` в позиции `i` (кольцо орбиты).
    /// Позиция может оказаться вне сетки (мест больше, чем клеток, —
    /// вырожденный диаметр): такое место раскладка кладёт как сочтёт нужным,
    /// но кладёт (место `i` ↔ элемент кадра `i`).
    pub positions: &'s [u16],
    /// Класс размера `Hub` (< 160 pt): `HexField` кладёт кнопку-хаб вместо
    /// невидимой остановки Tab (R9). Ставит размещение из класса; орбиты его
    /// не читают.
    pub hub_class: bool,
    /// Ширина скошенного чипа сот по содержимому (волна 5): `(узел, ребёнок)`
    /// модели → ширина, pt (измеряет размещение текстом кадра). `None` —
    /// `chip_w` стиля (тесты раскладок). Раскладки с круглыми чипами её не
    /// читают.
    pub(crate) chip_width: Option<ChipWidth<'s>>,
    /// Масштаб вида `k` от его базы (R-F3, [`Arrangement::base_side`]): у
    /// видов с базой 480 — `d / 480`.
    pub scale: f32,
    /// Разрешённая ориентация веера (остальные виды не читают).
    pub quadrant: Quadrant,
    /// Вид детей колеса (остальные виды не читают).
    pub(crate) children: ChildrenStyle,
    /// Подложка колеса (`Wheel::plate`; остальные виды не читают).
    pub(crate) plate: bool,
    /// Пропорции колеса (`Wheel::hub_radius`, `Wheel::tile_depth`;
    /// остальные виды не читают).
    pub(crate) wheel: wheel::WheelGeom,
    /// Число мест раскладки (элементов кадра; ставит `Engine::relayout`):
    /// подложка, дети и карточка веера зависят от числа ячеек, а
    /// [`Arrangement::backdrop`] и [`Arrangement::children`] его не получают.
    /// Остальные виды не читают; вне движка — 0.
    pub count: usize,
}

/// Измеритель ширины скошенного чипа: `(node_index, child_index)` → pt.
#[derive(Clone, Copy)]
pub(crate) struct ChipWidth<'s>(pub(crate) &'s dyn Fn(usize, usize) -> f32);

impl std::fmt::Debug for ChipWidth<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChipWidth(..)")
    }
}

impl<'s> Params<'s> {
    /// Вход для проверки своей раскладки вне движка: центр, диаметр квадрата и
    /// стиль, **уже приведённый** [`scaled_style`] к `diameter`. Остальное —
    /// умолчания: развёрнутая панель, чипы и список в квадрате панели, без
    /// сдвига и позиций, масштаб `diameter / 480`, ориентация по умолчанию,
    /// число мест 0.
    #[must_use]
    pub fn new(center: Pos2, diameter: f32, style: &'s RadialStyle) -> Self {
        let d = positive_or(diameter, BASE_DIAMETER).min(MAX_DIAMETER);
        let square = Rect::from_center_size(center, Vec2::splat(d));
        Self {
            center,
            diameter: d,
            style,
            collapsed: false,
            chip_bounds: square,
            list_bounds: square,
            pan: Vec2::ZERO,
            positions: &[],
            hub_class: false,
            chip_width: None,
            scale: d / BASE_DIAMETER,
            quadrant: Quadrant::default(),
            children: ChildrenStyle::default(),
            plate: true,
            wheel: wheel::WheelGeom::default(),
            count: 0,
        }
    }

    /// Квадрат панели (тесты раскладок; размещения знают квадрат сами).
    #[must_use]
    #[cfg(test)]
    pub(crate) fn bounds(&self) -> Rect {
        Rect::from_center_size(self.center, Vec2::splat(self.diameter))
    }
}

/// Раскладка вида.
pub trait Arrangement {
    /// Сколько мест помещается без перекрытия (движок берёт
    /// `min(capacity, fit_capacity)` для страниц; не меньше 1).
    fn fit_capacity(&self, p: &Params<'_>) -> usize;

    /// Разложить `n` мест в `out` (вектор очищается, память переиспользуется).
    /// Мест может оказаться меньше `n`, если раскладка конечна (`HexRing`);
    /// при `n > fit_capacity` раскладка обязана не перекрывать узлы (ужимает).
    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>);

    /// Хаб.
    fn decor(&self, p: &Params<'_>) -> Decor;

    /// Число фиксированных позиций (клеток сетки, R10); `0` — кольцо без
    /// позиций (место `i` — элемент кадра `i`, свободных слотов нет).
    fn positions(&self, _p: &Params<'_>) -> usize {
        0
    }

    /// Заглушки (пунктир) незанятых позиций: `used` — позиции узлов и
    /// циклического узла, `capacity` — вместимость страницы. Какие позиции
    /// показывать (все или `< capacity`), решает вид. `out` очищается.
    fn placeholders(&self, _used: &[u16], _capacity: usize, _p: &Params<'_>, out: &mut Vec<Shape>) {
        out.clear();
    }

    /// Куда ведёт стрелка `dir` от места `i`. По умолчанию — кольцо в порядке
    /// обхода: ←/↑ назад, →/↓ вперёд (по кругу), Home/End — края; чипов
    /// стрелки не касаются (`IntoChips`/`OutOfChips` — у колеса). `hint` —
    /// память клавиатуры (столбец ↑/↓ у поля сот); кольцо её не читает.
    fn neighbor(&self, slots: &[Slot], i: usize, dir: Dir, _hint: NavHint) -> Nav {
        ring_neighbor(slots, i, dir).map_or(Nav::None, Nav::Slot)
    }

    /// Куда ведёт стрелка `dir` от ребёнка `j` из `count` у раскрытого места
    /// (чипы, плитки, выноски). По умолчанию — по кругу: ←/↑ назад, →/↓
    /// вперёд, Home/End — края. Ответы: [`Nav::Chip`] — на другого ребёнка,
    /// [`Nav::OutOfChips`] — к месту-родителю, [`Nav::None`] — остаться.
    fn chip_neighbor(&self, j: usize, count: usize, dir: Dir) -> Nav {
        if count == 0 {
            return Nav::None;
        }
        let j = j.min(count - 1);
        Nav::Chip(match dir {
            Dir::Left | Dir::Up => (j + count - 1) % count,
            Dir::Right | Dir::Down => (j + 1) % count,
            Dir::Home => 0,
            Dir::End => count - 1,
        })
    }

    /// Стрелка `dir` от ребёнка `j` с геометрией кадра ([`ChipNav`]): так
    /// раскладка может решать по положению детей (веер, R-F9: ряд — по
    /// проекциям на ряд и радиус, плашки — по столбцу; внутрь —
    /// [`Nav::OutOfChips`]). Движок зовёт этот метод; по умолчанию —
    /// [`Self::chip_neighbor`] без геометрии.
    fn chip_neighbor_in(&self, nav: &ChipNav<'_>, j: usize, dir: Dir) -> Nav {
        self.chip_neighbor(j, nav.chips.len(), dir)
    }

    /// Обрезка мест (R12): места видны и ловят ввод только внутри этого
    /// прямоугольника (`None` — без обрезки). Поле сот обрезается квадратом
    /// панели: сдвинутое поле уходит за край.
    fn clip(&self, _p: &Params<'_>) -> Option<Rect> {
        None
    }

    /// Чипы раскрытого узла — скошенные пилюли с шириной по содержимому
    /// ([`layout_chamfer_chips`], волна 5) вместо овальных пилюль одной
    /// ширины. Соты — да, орбита — нет.
    fn chamfer_chips(&self) -> bool {
        false
    }

    /// Сторона квадрата вида при `k = 1`, pt (R-F3): веер и колесо — свой
    /// габарит, остальные — 480 (метрики стиля).
    fn base_side(&self) -> f32 {
        BASE_DIAMETER
    }

    /// Хаб − центр квадрата вида (R-F5): HUD и popup веера ставят панель по
    /// хабу. По умолчанию хаб в центре.
    fn hub_offset(&self, _p: &Params<'_>) -> Vec2 {
        Vec2::ZERO
    }

    /// Подложка вида (R-C2): контур и выпуклые части в `out`. По умолчанию —
    /// без подложки.
    fn backdrop(&self, _p: &Params<'_>, out: &mut Backdrop) {
        out.clear();
    }

    /// Формы `c.count` детей раскрытого места `c.slot` в `out` (очищается) и
    /// их декор `deco` (очищен движком). По умолчанию — чипы по дуге якоря:
    /// скошенные с шириной по содержимому ([`layout_chamfer_chips`]) при
    /// [`Self::chamfer_chips`], иначе овальные ([`layout_chips`]); режим
    /// [`ChildMode::Chips`]. Раскладка обязана отдать ровно `c.count` форм
    /// (форма `j` ↔ ребёнок `j` кадра).
    fn children(
        &self,
        c: &ChildIn<'_>,
        _p: &Params<'_>,
        out: &mut Vec<Shape>,
        deco: &mut ChildDeco,
    ) {
        deco.mode = ChildMode::Chips;
        if self.chamfer_chips() {
            layout_chamfer_chips(c.slot.chip, c.count, c.width, c.style, c.bounds, out);
        } else {
            layout_chips(c.slot.chip, c.count, c.style, c.bounds, out);
        }
    }

    /// Детей на странице вместе с чипом «ещё…» (R-C4); `None` — все дети
    /// сразу (орбита, соты).
    fn kids_page(&self) -> Option<usize> {
        None
    }

    /// Как место `i` появляется при раскрытии (R-F10). По умолчанию — вылет.
    fn fold(&self, _i: usize, _p: &Params<'_>) -> Fold {
        Fold::Fly
    }
}

/// Порядок обхода места `i` по позициям: ранг `positions[i]` среди
/// `positions[..n]` (перестановка `0..n` при уникальных позициях). Пустые
/// позиции — порядок `i`.
#[must_use]
pub(crate) fn order_by_position(positions: &[u16], n: usize, i: usize) -> usize {
    match positions.get(i) {
        Some(&p) => positions.iter().take(n).filter(|&&q| q < p).count(),
        None => i,
    }
}

/// Сосед по кольцу в порядке `Slot::order` (см. [`Arrangement::neighbor`]).
#[must_use]
pub fn ring_neighbor(slots: &[Slot], i: usize, dir: Dir) -> Option<usize> {
    let n = slots.len();
    let cur = slots.get(i)?.order;
    let want = match dir {
        Dir::Left | Dir::Up => (cur + n - 1) % n,
        Dir::Right | Dir::Down => (cur + 1) % n,
        Dir::Home => 0,
        Dir::End => n - 1,
    };
    slots.iter().position(|s| s.order == want)
}

/// Выравнивание подписи снаружи кольца по направлению `angle`.
fn side_align(angle: f32) -> Align2 {
    let (s, c) = angle.to_radians().sin_cos();
    if c > 0.35 {
        Align2::LEFT_CENTER
    } else if c < -0.35 {
        Align2::RIGHT_CENTER
    } else if s < 0.0 {
        Align2::CENTER_BOTTOM
    } else {
        Align2::CENTER_TOP
    }
}

/// Формы `count` чипов по якорю: дуга радиуса `anchor.radius`, шаг
/// `chip_spread_deg`, веер симметрично вокруг угла узла; каждый чип прижат к
/// `bounds`. `out` очищается.
pub fn layout_chips(
    anchor: ChipAnchor,
    count: usize,
    style: &RadialStyle,
    bounds: Rect,
    out: &mut Vec<Shape>,
) {
    out.clear();
    let size = vec2(style.chip_w, style.chip_h);
    let mid = (count as f32 - 1.0) * 0.5;
    for j in 0..count {
        let a = anchor.angle + (j as f32 - mid) * style.chip_spread_deg;
        let c = geom::polar(anchor.center.x, anchor.center.y, anchor.radius, a);
        let c = geom::clamp_chip(c, size, bounds, CHIP_MARGIN);
        out.push(Shape::Pill {
            rect: Rect::from_center_size(c, size),
            r: style.chip_h * 0.5,
        });
    }
}

/// Скошенный чип: ширина не меньше стольких высот (короткая подпись не
/// превращает чип в «обрубок»)…
const CHAMFER_MIN_ASPECT: f32 = 2.5;
/// …и не больше стольких (длинная подпись — с многоточием, полное имя — в
/// строке состояния).
const CHAMFER_MAX_ASPECT: f32 = 6.0;
/// Зазор между соседними скошенными чипами веера — доля высоты чипа.
const CHAMFER_GAP_K: f32 = 0.15;
/// Наибольший угловой шаг веера скошенных чипов, градусы (малый радиус дуги:
/// чипы не обходят узел по кругу).
const CHAMFER_MAX_STEP: f32 = 60.0;

/// Ширина скошенного чипа: измеренная `w` (мусор → `chip_w`), зажатая в
/// `[2,5; 6]·chip_h`.
#[must_use]
pub(crate) fn chamfer_width(w: f32, style: &RadialStyle) -> f32 {
    let h = style.chip_h;
    egui_mods_core::sanitize::finite_or(w, style.chip_w)
        .clamp(CHAMFER_MIN_ASPECT * h, CHAMFER_MAX_ASPECT * h)
}

/// Чипы с центрами `a`, `b` и ширинами `wa`, `wb` (высота `h`) разведены
/// зазором `g`: по горизонтали **или** по вертикали (прямоугольники
/// чипов не пересекаются).
fn chips_apart(a: Pos2, b: Pos2, (wa, wb): (f32, f32), h: f32, g: f32) -> bool {
    const EPS: f32 = 1e-3;
    (a.x - b.x).abs() >= (wa + wb) * 0.5 + g - EPS || (a.y - b.y).abs() >= h + g - EPS
}

/// Угловой шаг от чипа под углом `a` (ширина `wa`) к следующему (ширина
/// `wb`) на дуге `c, r`, градусы: наименьший не меньше `spread`, при котором
/// их прямоугольники разведены ([`chips_apart`]) — грубый проход по 2°,
/// затем деление пополам; не нашёлся — [`CHAMFER_MAX_STEP`].
fn chamfer_step(c: Pos2, r: f32, a: f32, (wa, wb): (f32, f32), h: f32, g: f32, spread: f32) -> f32 {
    let max = CHAMFER_MAX_STEP.max(spread);
    if !(r > 0.0 && r.is_finite() && a.is_finite()) {
        return spread;
    }
    let pa = geom::polar(c.x, c.y, r, a);
    let ok = |d: f32| chips_apart(pa, geom::polar(c.x, c.y, r, a + d), (wa, wb), h, g);
    if ok(spread) {
        return spread;
    }
    let mut lo = spread;
    let mut hi = None;
    let mut d = spread;
    while d < max {
        d = (d + 2.0).min(max);
        if ok(d) {
            hi = Some(d);
            break;
        }
        lo = d;
    }
    let Some(mut hi) = hi else {
        return max;
    };
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        if ok(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

/// Скошенные чипы сот (волна 5, спека §9.2): высота `chip_h`, ширина —
/// `width(j)` (`chamfer_width`), срез `geom::chamfer_cut`. Веер по дуге
/// якоря вокруг угла узла: каждый следующий чип — на наименьшем шаге не
/// меньше `chip_spread_deg`, при котором он не задевает предыдущего
/// (`chamfer_step`: широкие чипы у верха и низа расходятся сильнее, у боков
/// — как прежде); середина веера — на угле узла (три прохода: размах веера
/// зависит от его начала). Каждый чип прижат к `bounds`. Без выделений:
/// ширины — в `out`.
pub fn layout_chamfer_chips(
    anchor: ChipAnchor,
    count: usize,
    width: &dyn Fn(usize) -> f32,
    style: &RadialStyle,
    bounds: Rect,
    out: &mut Vec<Shape>,
) {
    out.clear();
    let h = style.chip_h;
    let cut = geom::chamfer_cut(h);
    for j in 0..count {
        let w = chamfer_width(width(j), style);
        out.push(Shape::Chamfer {
            rect: Rect::from_center_size(Pos2::ZERO, vec2(w, h)),
            cut,
        });
    }
    let w_of = |out: &[Shape], j: usize| out[j].bounds().width();
    let g = CHAMFER_GAP_K * h;
    let (c, r) = (anchor.center, anchor.radius);
    let step = |out: &[Shape], a: f32, j: usize| {
        let w = (w_of(out, j - 1), w_of(out, j));
        chamfer_step(c, r, a, w, h, g, style.chip_spread_deg)
    };
    // Размах веера от начала `a0`.
    let span = |out: &[Shape], a0: f32| {
        let mut a = a0;
        for j in 1..count {
            a += step(out, a, j);
        }
        a - a0
    };
    let mut a0 = anchor.angle - span(out, anchor.angle) * 0.5;
    for _ in 0..2 {
        a0 = anchor.angle - span(out, a0) * 0.5;
    }
    let mut a = a0;
    for j in 0..count {
        if j > 0 {
            a += step(out, a, j);
        }
        let size = out[j].bounds().size();
        let p = geom::polar(c.x, c.y, r, a);
        let p = geom::clamp_chip(p, size, bounds, CHIP_MARGIN);
        out[j] = Shape::Chamfer {
            rect: Rect::from_center_size(p, size),
            cut,
        };
    }
}

/// Высота строки списка детей класса `Tiny`, pt (не масштабируется: список
/// читается как меню при любом диаметре панели).
pub(crate) const LIST_ROW_H: f32 = 28.0;
/// Зазор между строками списка, pt (строки меню идут вплотную, без
/// разделителей).
pub(crate) const LIST_ROW_GAP: f32 = 0.0;
/// Скругление строки списка, pt (фон наведения и фокуса — внутри подложки).
pub(crate) const LIST_ROW_R: f32 = 5.0;
/// Внутренний отступ подложки списка, pt.
pub(crate) const LIST_PAD: f32 = 4.0;
/// Ширина подложки списка, pt (уже — только если не помещается в рамку).
pub(crate) const LIST_W: f32 = 196.0;
/// Зазор между узлом и подложкой списка, pt.
pub(crate) const LIST_GAP: f32 = 6.0;
/// Отступ подложки от края рамки, pt.
pub(crate) const LIST_MARGIN: f32 = 4.0;
/// Видимых строк не больше (длиннее — прокрутка): список остаётся у узла, а
/// не на всю высоту окна.
pub(crate) const LIST_MAX_ROWS: usize = 12;

/// Список детей у узла (класс `Tiny`): подложка, видимая часть и предел
/// прокрутки. Строки — формы чипов движка (`Shape::Pill`) со сдвигом
/// прокрутки; строка видна и попадает только внутри `viewport`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ListLayout {
    /// Подложка списка (непрозрачна, поглощает нажатия).
    pub(crate) card: Rect,
    /// Видимая часть строк (подложка без внутреннего отступа).
    pub(crate) viewport: Rect,
    /// Наибольшая прокрутка, pt (0 — всё помещается).
    pub(crate) max_scroll: f32,
    /// Прокрутка этого кадра (уже зажатая), pt.
    pub(crate) scroll: f32,
    /// Список справа от узла (иначе слева).
    pub(crate) right: bool,
}

/// Вход раскладки списка: узел-родитель, центр панели и рамка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ListAnchor {
    /// Ограничивающий прямоугольник раскрытого узла.
    pub(crate) node: Rect,
    /// Центр панели (список уходит от него в сторону узла).
    pub(crate) center: Pos2,
    /// Квадрат панели: список встаёт за его краем (кольцо не закрывается),
    /// а если там нет места — у самого узла.
    pub(crate) panel: Rect,
    /// Рамка: окно (`show`, `show_in`, popup) или `Host` (HUD).
    pub(crate) bounds: Rect,
}

/// Разложить список `count` строк у узла: сторона — от центра панели к узлу
/// (справа или слева), за краем квадрата панели (кольцо остаётся видно);
/// не помещается — другая сторона, затем вплотную к узлу; высота — по рамке
/// (не больше [`LIST_MAX_ROWS`] строк),
/// остальное — прокрутка `scroll` (зажимается в `0..=max_scroll`). Первая
/// строка — на уровне узла, подложка прижата к рамке. Мусор в рамке и узле
/// не паникует (не конечное → окно `0..1e6`). `out` очищается.
pub(crate) fn layout_list(
    a: ListAnchor,
    count: usize,
    scroll: f32,
    out: &mut Vec<Shape>,
) -> ListLayout {
    out.clear();
    let fin = |v: f32, d: f32| egui_mods_core::sanitize::finite_or(v, d).clamp(-1e6, 1e6);
    let b = Rect::from_min_max(
        egui::pos2(fin(a.bounds.min.x, 0.0), fin(a.bounds.min.y, 0.0)),
        egui::pos2(fin(a.bounds.max.x, 1e6), fin(a.bounds.max.y, 1e6)),
    );
    let b = if b.width() >= 0.0 && b.height() >= 0.0 {
        b
    } else {
        Rect::from_min_size(b.min, Vec2::ZERO)
    };
    let node = Rect::from_center_size(
        egui::pos2(
            fin(a.node.center().x, b.center().x),
            fin(a.node.center().y, b.center().y),
        ),
        egui::vec2(
            fin(a.node.width(), 0.0).max(0.0),
            fin(a.node.height(), 0.0).max(0.0),
        ),
    );
    let inner = b.shrink(LIST_MARGIN);
    let inner = if inner.is_positive() {
        inner
    } else {
        Rect::from_center_size(b.center(), Vec2::ZERO)
    };
    let w = LIST_W.min(inner.width());
    let n = count as f32;
    let content = 2.0 * LIST_PAD + n * LIST_ROW_H + (n - 1.0).max(0.0) * LIST_ROW_GAP;
    let cap = 2.0 * LIST_PAD
        + LIST_MAX_ROWS as f32 * LIST_ROW_H
        + (LIST_MAX_ROWS - 1) as f32 * LIST_ROW_GAP;
    let h = content.min(cap).min(inner.height());

    // Сторона: от центра панели к узлу, за краем квадрата панели; не
    // помещается — другая сторона; затем то же у самого узла; нигде — где
    // больше места (прижим к рамке).
    let panel = if a.panel.is_finite() && a.panel.is_positive() {
        a.panel.union(node)
    } else {
        node
    };
    let prefer_right = node.center().x >= fin(a.center.x, node.center().x);
    let x_of = |right: bool, r: Rect| {
        if right {
            r.right() + LIST_GAP
        } else {
            r.left() - LIST_GAP - w
        }
    };
    let fits = |x: f32| x >= inner.left() - 1e-3 && x + w <= inner.right() + 1e-3;
    let candidates = [
        (prefer_right, panel),
        (!prefer_right, panel),
        (prefer_right, node),
        (!prefer_right, node),
    ];
    let (right, x0) = match candidates.iter().find(|&&(r, at)| fits(x_of(r, at))) {
        Some(&(r, at)) => (r, x_of(r, at)),
        None => {
            let room_r = inner.right() - (node.right() + LIST_GAP);
            let room_l = (node.left() - LIST_GAP) - inner.left();
            let r = room_r >= room_l;
            (r, x_of(r, node))
        }
    };
    let x0 = x0.clamp(inner.left(), (inner.right() - w).max(inner.left()));
    let y0 = node.center().y - LIST_PAD - LIST_ROW_H * 0.5;
    let y0 = y0.clamp(inner.top(), (inner.bottom() - h).max(inner.top()));
    let card = Rect::from_min_size(egui::pos2(x0, y0), egui::vec2(w, h));
    let viewport = card.shrink(LIST_PAD);
    let max_scroll = (content - h).max(0.0);
    let scroll = egui_mods_core::sanitize::finite_or(scroll, 0.0).clamp(0.0, max_scroll);
    let row_w = (w - 2.0 * LIST_PAD).max(0.0);
    for j in 0..count {
        let top = card.top() + LIST_PAD + j as f32 * (LIST_ROW_H + LIST_ROW_GAP) - scroll;
        out.push(Shape::Pill {
            rect: Rect::from_min_size(
                egui::pos2(card.left() + LIST_PAD, top),
                egui::vec2(row_w, LIST_ROW_H),
            ),
            r: LIST_ROW_R,
        });
    }
    ListLayout {
        card,
        viewport,
        max_scroll,
        scroll,
        right,
    }
}

/// Прокрутка, при которой строка `j` видна целиком (ближайшая к `scroll`).
#[must_use]
pub(crate) fn list_scroll_to(l: &ListLayout, j: usize, scroll: f32) -> f32 {
    let top = j as f32 * (LIST_ROW_H + LIST_ROW_GAP);
    let view = l.viewport.height().max(0.0);
    let s = if top < scroll {
        top
    } else if top + LIST_ROW_H > scroll + view {
        top + LIST_ROW_H - view
    } else {
        scroll
    };
    s.clamp(0.0, l.max_scroll)
}

/// Орбита (спека §9.1): кольцо радиуса `ring_radius`, узлы — круги
/// `node_size` равными углами от верха по часовой стрелке.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct OrbitArrangement;

impl Arrangement for OrbitArrangement {
    fn fit_capacity(&self, p: &Params<'_>) -> usize {
        let (r, node) = (p.style.ring_radius, p.style.node_size);
        if node >= 2.0 * r {
            return 1;
        }
        // Хорда соседей 2R·sin(π/n) не меньше размера узла.
        let k = (PI / (node / (2.0 * r)).asin()).floor();
        if k.is_finite() {
            k.max(1.0) as usize
        } else {
            1
        }
    }

    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let st = p.style;
        let ring = st.ring_radius;
        let mut node_r = st.node_size * 0.5;
        if n > 1 {
            // Полухорда соседей: больше — узлы перекрываются.
            let half_chord = ring * (PI / n as f32).sin();
            if node_r > half_chord {
                node_r = half_chord * SHRINK;
            }
        }
        let label_r = ring + node_r + st.node_size * LABEL_GAP;
        let c = p.center;
        for i in 0..n {
            let a = -90.0 + 360.0 * i as f32 / n as f32;
            out.push(Slot {
                shape: Shape::Circle {
                    c: geom::polar(c.x, c.y, ring, a),
                    r: node_r,
                },
                angle: a,
                label: LabelAnchor {
                    pos: geom::polar(c.x, c.y, label_r, a),
                    align: side_align(a),
                },
                chip: ChipAnchor {
                    center: c,
                    radius: st.chip_radius,
                    angle: a,
                },
                order: i,
                cell: None,
            });
        }
    }

    /// Хаб — круг `hub_size`, но не дальше [`HUB_RING_GAP`] от кольца узлов
    /// (`ring_radius − node_size/2`): крупный `hub_size` не накрывает узлы ни
    /// формой, ни попаданием, бейдж хаба на диагонали не ложится на узел.
    /// Цель попадания (`MIN_TARGET`) важнее зазора.
    fn decor(&self, p: &Params<'_>) -> Decor {
        let st = p.style;
        let gap = HUB_RING_GAP * positive_or(p.diameter, BASE_DIAMETER) / BASE_DIAMETER;
        let room = st.ring_radius - st.node_size * 0.5 - gap;
        let r = (st.hub_size * 0.5).min(room).max(MIN_TARGET * 0.5);
        Decor {
            hub: Shape::Circle {
                c: p.center,
                r: finite_or(r, MIN_TARGET * 0.5),
            },
            kind: HubKind::Button,
            card: None,
        }
    }
}

/// Наименьший зазор между хабом орбиты и кольцом узлов, pt при 480: место
/// бейджа хаба (он стоит на диагонали круга и выступает наружу).
const HUB_RING_GAP: f32 = 10.0;

/// Тестовая раскладка: соты на кольце `ring(2)` (12 мест и 12 позиций), хаб
/// — шестигранник `1.75·S` (кнопка или невидимая остановка Tab). Проверяет,
/// что движок не завязан на круг; сдвиг `pan` двигает всё.
#[cfg(test)]
#[derive(Clone, Debug)]
pub(crate) struct HexRing {
    cells: Vec<(i32, i32)>,
    hub: HubKind,
}

#[cfg(test)]
impl HexRing {
    pub(crate) fn new() -> Self {
        Self {
            cells: geom::ring(2),
            hub: HubKind::Button,
        }
    }

    /// Хаб — невидимая остановка Tab (как у `HexField`).
    pub(crate) fn focus_only() -> Self {
        Self {
            hub: HubKind::FocusOnly,
            ..Self::new()
        }
    }

    fn hex(&self, pos: usize, p: &Params<'_>) -> Option<(Pos2, (i32, i32))> {
        let &(q, r) = self.cells.get(pos)?;
        Some((
            p.center + p.pan + geom::axial_to_px(q, r, p.style.hex_size),
            (q, r),
        ))
    }
}

#[cfg(test)]
impl Arrangement for HexRing {
    fn fit_capacity(&self, _p: &Params<'_>) -> usize {
        self.cells.len()
    }

    fn positions(&self, _p: &Params<'_>) -> usize {
        self.cells.len()
    }

    fn layout(&self, n: usize, p: &Params<'_>, out: &mut Vec<Slot>) {
        out.clear();
        let s = p.style.hex_size;
        let center = p.center + p.pan;
        for i in 0..n {
            let pos = p.positions.get(i).map_or(i, |&k| usize::from(k));
            // Конечная раскладка: позиции вне кольца не кладутся (мест меньше).
            let Some((c, cell)) = self.hex(pos, p) else {
                break;
            };
            let off = c - center;
            let angle = off.y.atan2(off.x).to_degrees();
            out.push(Slot {
                shape: Shape::Hex { c, s },
                angle,
                label: LabelAnchor {
                    pos: c + vec2(0.0, s),
                    align: Align2::CENTER_TOP,
                },
                chip: ChipAnchor {
                    center,
                    radius: p.style.chip_radius,
                    angle,
                },
                order: order_by_position(p.positions, n, i),
                cell: Some(cell),
            });
        }
    }

    fn decor(&self, p: &Params<'_>) -> Decor {
        let s = p.style.hex_size;
        Decor {
            hub: Shape::Hex {
                c: p.center + p.pan,
                s: 1.75 * s,
            },
            kind: self.hub,
            card: None,
        }
    }

    fn placeholders(&self, used: &[u16], _capacity: usize, p: &Params<'_>, out: &mut Vec<Shape>) {
        out.clear();
        let s = p.style.hex_size;
        for pos in 0..self.cells.len() {
            if used.iter().any(|&u| usize::from(u) == pos) {
                continue;
            }
            if let Some((c, _)) = self.hex(pos, p) {
                out.push(Shape::Hex { c, s });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Visuals, pos2};

    const SQRT_3: f32 = 1.732_050_8;

    fn style(d: f32) -> RadialStyle {
        scaled_style(&RadialStyle::from_visuals(&Visuals::dark()), d)
    }

    fn params(st: &RadialStyle, d: f32) -> Params<'_> {
        Params {
            center: pos2(300.0, 200.0),
            diameter: d,
            style: st,
            collapsed: false,
            chip_bounds: Rect::from_center_size(pos2(300.0, 200.0), Vec2::splat(d)),
            list_bounds: Rect::from_min_size(Pos2::ZERO, Vec2::splat(1000.0)),
            pan: Vec2::ZERO,
            positions: &[],
            hub_class: false,
            chip_width: None,
            scale: d / BASE_DIAMETER,
            quadrant: Quadrant::default(),
            children: ChildrenStyle::default(),
            plate: true,
            wheel: crate::arrange::wheel::WheelGeom::default(),
            count: 0,
        }
    }

    fn center(s: &Shape) -> Pos2 {
        s.bounds().center()
    }

    /// Радиус вписанной окружности формы (для проверки неперекрытия).
    fn inner_r(s: &Shape) -> f32 {
        match *s {
            Shape::Circle { r, .. } => r,
            Shape::Hex { s, .. } => s * SQRT_3 * 0.5,
            _ => unreachable!(),
        }
    }

    fn assert_no_overlap(slots: &[Slot], ctx: &str) {
        for (i, a) in slots.iter().enumerate() {
            for b in &slots[i + 1..] {
                let d = (center(&a.shape) - center(&b.shape)).length();
                let need = inner_r(&a.shape) + inner_r(&b.shape);
                assert!(d + 1e-3 >= need, "{ctx}: {d} < {need}");
            }
        }
    }

    #[test]
    fn scaled_style_keeps_min_target_and_survives_garbage() {
        let s = style(160.0);
        assert!((s.ring_radius - 124.0 / 3.0).abs() < 1e-3);
        for d in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            let s = style(d);
            assert!(s.ring_radius.is_finite() && s.ring_radius > 0.0, "{d}");
        }
    }

    #[test]
    fn scaled_style_floors_hub_chip_and_node_targets() {
        for d in [120.0, 160.0, 220.0, 480.0] {
            let s = style(d);
            assert!(s.node_size >= MIN_TARGET, "d={d}: {}", s.node_size);
            assert!(s.hub_size >= MIN_TARGET, "d={d}: {}", s.hub_size);
            assert!(s.icon_size >= MIN_ICON, "d={d}: {}", s.icon_size);
            assert!(
                s.icon_size <= s.node_size * 0.5 + 1e-3,
                "d={d}: {}",
                s.icon_size
            );
            assert!(s.chip_h >= MIN_CHIP_H, "d={d}: {}", s.chip_h);
            assert!(
                s.chip_w >= MIN_CHIP_ASPECT * s.chip_h,
                "d={d}: {}",
                s.chip_w
            );
        }
        // На макетном диаметре границы ничего не меняют.
        let s = style(480.0);
        assert_eq!((s.hub_size, s.chip_w, s.chip_h), (60.0, 78.0, 26.0));
        assert_eq!(s.icon_size, 20.0);
        // Свой мелкий значок стиля граница не раздувает.
        let mut small = RadialStyle::from_visuals(&egui::Visuals::dark());
        small.icon_size = 10.0;
        assert_eq!(scaled_style(&small, 120.0).icon_size, 10.0);
    }

    #[test]
    fn orbit_places_n_slots_without_overlap() {
        let o = OrbitArrangement;
        let mut out = Vec::new();
        for d in [480.0, 300.0, 200.0, 160.0] {
            let st = style(d);
            let p = params(&st, d);
            let fit = o.fit_capacity(&p);
            assert!(fit >= 1);
            if d >= 480.0 {
                assert!(fit >= 8, "макет: 8 узлов на орбите, fit={fit}");
            }
            for n in 1..=fit + 6 {
                o.layout(n, &p, &mut out);
                assert_eq!(out.len(), n);
                assert_no_overlap(&out, &format!("d={d} n={n}"));
                for (i, s) in out.iter().enumerate() {
                    assert_eq!(s.order, i);
                    if n <= fit {
                        let Shape::Circle { r, .. } = s.shape else {
                            unreachable!()
                        };
                        assert_eq!(r, st.node_size * 0.5, "в пределах fit узел не ужат");
                    }
                    // Подпись снаружи кольца.
                    let lr = (s.label.pos - p.center).length();
                    assert!(lr > st.ring_radius, "d={d} n={n}");
                }
            }
            // От верха по часовой стрелке (экран: y вниз).
            o.layout(4, &p, &mut out);
            let c: Vec<Pos2> = out.iter().map(|s| center(&s.shape)).collect();
            assert!((c[0].x - p.center.x).abs() < 1e-3 && c[0].y < p.center.y);
            assert!(c[1].x > p.center.x, "второй — справа");
            assert!(c[2].y > p.center.y, "третий — снизу");
            assert_eq!(out[0].label.align, Align2::CENTER_BOTTOM);
            assert_eq!(out[1].label.align, Align2::LEFT_CENTER);
        }
    }

    #[test]
    fn hexring_same_trait_different_geometry() {
        let st = style(480.0);
        let p = params(&st, 480.0);
        let arrs: [&dyn Arrangement; 2] = [&OrbitArrangement, &HexRing::new()];
        let mut outs: [Vec<Slot>; 2] = [Vec::new(), Vec::new()];
        for (a, out) in arrs.iter().zip(outs.iter_mut()) {
            a.layout(6, &p, out);
            assert_eq!(out.len(), 6);
            assert_no_overlap(out, "6");
            // Хаб не задевает узлы.
            let hub = a.decor(&p).hub;
            for s in out.iter() {
                assert!(!hub.contains(center(&s.shape)));
            }
        }
        assert!(matches!(outs[0][0].shape, Shape::Circle { .. }));
        assert!(matches!(outs[1][0].shape, Shape::Hex { .. }));
        assert!(matches!(arrs[0].decor(&p).hub, Shape::Circle { .. }));
        assert!(matches!(arrs[1].decor(&p).hub, Shape::Hex { .. }));
        assert_ne!(center(&outs[0][1].shape), center(&outs[1][1].shape));

        // HexRing конечна: 12 мест, лишние не появляются.
        let h = HexRing::new();
        assert_eq!(h.fit_capacity(&p), 12);
        let mut out = Vec::new();
        h.layout(20, &p, &mut out);
        assert_eq!(out.len(), 12);
        assert_no_overlap(&out, "hex 12");

        // Свёрнутая панель: места всё равно есть (анимация закрытия).
        let pc = Params {
            collapsed: true,
            ..p
        };
        for a in arrs {
            a.layout(3, &pc, &mut out);
            assert_eq!(out.len(), 3);
        }
    }

    #[test]
    fn neighbors_for_arrow_keys_cover_all_slots_in_ring_order() {
        let st = style(480.0);
        let p = params(&st, 480.0);
        let arrs: [&dyn Arrangement; 2] = [&OrbitArrangement, &HexRing::new()];
        let mut out = Vec::new();
        for a in arrs {
            for n in 1..=8 {
                a.layout(n, &p, &mut out);
                let mut seen = vec![false; n];
                let mut i = 0;
                for _ in 0..n {
                    seen[i] = true;
                    let next = match a.neighbor(&out, i, Dir::Right, NavHint::default()) {
                        Nav::Slot(s) => s,
                        other => panic!("{other:?}"),
                    };
                    assert_eq!(
                        a.neighbor(&out, next, Dir::Left, NavHint::default()),
                        Nav::Slot(i)
                    );
                    assert_eq!(
                        a.neighbor(&out, i, Dir::Down, NavHint::default()),
                        Nav::Slot(next)
                    );
                    i = next;
                }
                assert_eq!(i, 0, "n={n}: круг замкнулся");
                assert!(seen.iter().all(|&s| s), "n={n}: обойдены все");
                assert_eq!(
                    a.neighbor(&out, n / 2, Dir::Home, NavHint::default()),
                    Nav::Slot(0)
                );
                assert_eq!(
                    a.neighbor(&out, 0, Dir::End, NavHint::default()),
                    Nav::Slot(n - 1)
                );
                assert_eq!(
                    a.neighbor(&out, 0, Dir::Up, NavHint::default()),
                    Nav::Slot(n - 1)
                );
                assert_eq!(
                    a.neighbor(&out, n, Dir::Right, NavHint::default()),
                    Nav::None
                );
            }
            assert_eq!(a.neighbor(&[], 0, Dir::Home, NavHint::default()), Nav::None);
        }
    }

    #[test]
    fn chips_fan_around_node_angle_and_stay_inside() {
        let st = style(480.0);
        let p = params(&st, 480.0);
        let bounds = p.bounds();
        let mut out = Vec::new();
        for k in 0..36 {
            let a = k as f32 * 10.0;
            let anchor = ChipAnchor {
                center: p.center,
                radius: st.chip_radius,
                angle: a,
            };
            layout_chips(anchor, 3, &st, bounds, &mut out);
            assert_eq!(out.len(), 3);
            for s in &out {
                assert!(bounds.contains_rect(s.bounds()), "a={a}: {s:?}");
            }
        }
        layout_chips(
            ChipAnchor {
                center: p.center,
                radius: st.chip_radius,
                angle: -90.0,
            },
            1,
            &st,
            bounds,
            &mut out,
        );
        let c = out[0].bounds().center();
        assert!((c.x - p.center.x).abs() < 1e-3 && c.y < p.center.y);
    }

    /// Список детей класса `Tiny`: при любых рамках, положениях узла и числе
    /// строк подложка внутри рамки (с отступом), строки — по ширине подложки
    /// и подряд, прокрутка зажата, переворот сторон у краёв; мусор не
    /// паникует.
    #[test]
    fn list_layout_stays_in_bounds_flips_and_scrolls() {
        let mut out = Vec::new();
        let screens = [
            Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0)),
            Rect::from_min_size(pos2(300.0, 200.0), vec2(240.0, 180.0)),
            Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 60.0)),
            Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)),
        ];
        for b in screens {
            for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
                let c = pos2(b.left() + b.width() * fx, b.top() + b.height() * fy);
                let node = Rect::from_center_size(c, Vec2::splat(28.0));
                for n in [0usize, 1, 32, 1000] {
                    for scroll in [0.0, 50.0, 1e9, f32::NAN, -5.0] {
                        let a = ListAnchor {
                            node,
                            center: b.center(),
                            panel: node.expand(40.0),
                            bounds: b,
                        };
                        let l = layout_list(a, n, scroll, &mut out);
                        assert_eq!(out.len(), n);
                        let inner = b.shrink(LIST_MARGIN);
                        if inner.is_positive() {
                            assert!(
                                inner.expand(1e-3).contains_rect(l.card),
                                "{b:?} {c:?} n={n}: {l:?}"
                            );
                        }
                        assert!(l.scroll.is_finite() && (0.0..=l.max_scroll).contains(&l.scroll));
                        assert!(l.card.is_finite() && l.viewport.is_finite());
                        for (j, s) in out.iter().enumerate() {
                            let r = s.bounds();
                            assert!(r.is_finite());
                            assert!((r.left() - (l.card.left() + LIST_PAD)).abs() < 1e-3);
                            if j > 0 {
                                let prev = out[j - 1].bounds();
                                assert!(
                                    (r.top() - prev.top() - (LIST_ROW_H + LIST_ROW_GAP)).abs()
                                        < 1e-2
                                );
                            }
                        }
                        if let (Some(first), Some(last)) = (out.first(), out.last()) {
                            // Прокрутка до края показывает крайнюю строку целиком.
                            if l.scroll == 0.0 {
                                assert!((first.bounds().top() - l.viewport.top()).abs() < 1e-2);
                            }
                            if l.scroll == l.max_scroll && l.max_scroll > 0.0 {
                                assert!(
                                    (last.bounds().bottom() - l.viewport.bottom()).abs() < 1e-2
                                );
                            }
                        }
                    }
                }
            }
        }

        // Стороны: узел справа от центра — список справа; у правого края —
        // переворот налево.
        let b = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let at = |x: f32| ListAnchor {
            node: Rect::from_center_size(pos2(x, 300.0), Vec2::splat(28.0)),
            center: pos2(x - 40.0, 300.0),
            panel: Rect::from_center_size(pos2(x, 300.0), Vec2::splat(28.0)),
            bounds: b,
        };
        let l = layout_list(at(400.0), 3, 0.0, &mut out);
        assert!(l.right && l.card.left() >= 414.0);
        let l = layout_list(at(960.0), 3, 0.0, &mut out);
        assert!(!l.right && l.card.right() <= 946.0 + 1e-3, "{l:?}");
        // Узел слева от центра — список слева, у левого края — направо.
        let at = |x: f32| ListAnchor {
            node: Rect::from_center_size(pos2(x, 300.0), Vec2::splat(28.0)),
            center: pos2(x + 40.0, 300.0),
            panel: Rect::from_center_size(pos2(x, 300.0), Vec2::splat(28.0)),
            bounds: b,
        };
        assert!(!layout_list(at(600.0), 3, 0.0, &mut out).right);
        assert!(layout_list(at(30.0), 3, 0.0, &mut out).right);
        // За краем квадрата панели, если там есть место: кольцо не закрыто.
        let a = ListAnchor {
            node: Rect::from_center_size(pos2(300.0, 300.0), Vec2::splat(28.0)),
            center: pos2(340.0, 340.0),
            panel: Rect::from_center_size(pos2(340.0, 340.0), Vec2::splat(180.0)),
            bounds: b,
        };
        let l = layout_list(a, 3, 0.0, &mut out);
        assert!(
            !l.right && l.card.right() <= 250.0 - LIST_GAP + 1e-3,
            "{l:?}"
        );
        // У левого края рамки — за правым краем панели.
        let a = ListAnchor {
            node: Rect::from_center_size(pos2(30.0, 300.0), Vec2::splat(28.0)),
            center: pos2(80.0, 300.0),
            panel: Rect::from_center_size(pos2(80.0, 300.0), Vec2::splat(180.0)),
            bounds: b,
        };
        let l = layout_list(a, 3, 0.0, &mut out);
        assert!(l.right && l.card.left() >= 170.0 + LIST_GAP - 1e-3, "{l:?}");

        // 32 строки в окне 700: прокрутка есть, первая строка — у узла.
        let l = layout_list(at(30.0), 32, 0.0, &mut out);
        assert!(l.max_scroll > 0.0 && l.card.height() <= 700.0 - 2.0 * LIST_MARGIN);
        // Прокрутка к строке за краем делает её видимой целиком.
        let s = list_scroll_to(&l, 31, 0.0);
        let l2 = layout_list(at(30.0), 32, s, &mut out);
        assert!(
            l2.viewport.expand(1e-2).contains_rect(out[31].bounds()),
            "{l2:?}"
        );
        assert_eq!(list_scroll_to(&l2, 0, s), 0.0);

        // Мусор: NaN в рамке и узле.
        let junk = ListAnchor {
            node: Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(f32::INFINITY, 5.0)),
            center: pos2(f32::NAN, f32::NAN),
            panel: Rect::NOTHING,
            bounds: Rect::from_min_max(pos2(f32::NAN, f32::NEG_INFINITY), pos2(5.0, f32::NAN)),
        };
        let l = layout_list(junk, 5, f32::INFINITY, &mut out);
        assert!(l.card.is_finite() && out.iter().all(|s| s.bounds().is_finite()));
    }

    /// Скошенные чипы (волна 5): ширина по содержимому в `[2,5; 6]·h`, высота
    /// `chip_h`, центры на дуге якоря, веер симметричен вокруг угла узла,
    /// соседи не перекрываются при любом угле узла и любых ширинах (без
    /// прижима); мусорные ширины и радиус — без паники.
    #[test]
    fn chamfer_chips_fan_without_overlap_and_width_by_content() {
        let st = style(480.0);
        let far = Rect::from_center_size(pos2(0.0, 0.0), Vec2::splat(1e5));
        let widths = [
            40.0_f32, 210.0, 90.0, 130.0, 65.0, 180.0, 70.0, 100.0, 150.0,
        ];
        let mut out = Vec::new();
        for deg in (0..360).step_by(15) {
            for count in 1..=6 {
                let anchor = ChipAnchor {
                    center: pos2(0.0, 0.0),
                    radius: 194.0,
                    angle: deg as f32,
                };
                let w = |j: usize| widths[(j + deg as usize / 15) % widths.len()];
                layout_chamfer_chips(anchor, count, &w, &st, far, &mut out);
                assert_eq!(out.len(), count);
                for (j, s) in out.iter().enumerate() {
                    let Shape::Chamfer { rect, cut } = *s else {
                        panic!("не скошенный: {s:?}");
                    };
                    assert!((rect.height() - st.chip_h).abs() < 1e-3);
                    assert!((rect.width() - chamfer_width(w(j), &st)).abs() < 1e-3);
                    assert_eq!(cut, geom::chamfer_cut(st.chip_h));
                    let r = (rect.center() - anchor.center).length();
                    assert!((r - 194.0).abs() < 1e-2, "deg {deg}: радиус {r}");
                }
                for (i, a) in out.iter().enumerate() {
                    for b in &out[i + 1..] {
                        let (a, b) = (a.bounds(), b.bounds());
                        assert!(
                            !a.shrink(0.5).intersects(b.shrink(0.5)),
                            "deg {deg} n {count}: {a:?} и {b:?}"
                        );
                    }
                }
            }
        }
        // Равные ширины: веер симметричен вокруг угла узла.
        let anchor = ChipAnchor {
            center: pos2(0.0, 0.0),
            radius: 194.0,
            angle: -90.0,
        };
        layout_chamfer_chips(anchor, 3, &|_| 80.0, &st, far, &mut out);
        let c: Vec<Pos2> = out.iter().map(|s| s.bounds().center()).collect();
        assert!(c[1].x.abs() < 0.5 && (c[0].x + c[2].x).abs() < 0.5, "{c:?}");
        // Зажим ширины и мусор.
        assert_eq!(chamfer_width(1.0, &st), 2.5 * st.chip_h);
        assert_eq!(chamfer_width(1e9, &st), 6.0 * st.chip_h);
        assert_eq!(chamfer_width(f32::NAN, &st), st.chip_w);
        for r in [0.0, f32::NAN, f32::INFINITY, -5.0] {
            let a = ChipAnchor {
                radius: r,
                ..anchor
            };
            layout_chamfer_chips(a, 4, &|_| f32::NAN, &st, far, &mut out);
            assert!(out.iter().all(|s| s.bounds().is_finite()), "r {r}: {out:?}");
        }
        layout_chamfer_chips(anchor, 0, &|_| 80.0, &st, far, &mut out);
        assert!(out.is_empty());
    }
}
