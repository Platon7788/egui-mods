//! Модель данных: [`Radial`], [`Node`], [`Child`] и их оформление.
//!
//! Модель строится приложением каждый кадр и заимствует его данные
//! (`Node<'a, A>`, подписи `Cow<'a, str>`). Сборка не аллоцирует на узел:
//! подписи из `&'a str` заимствуются, до [`INLINE_CHILDREN`] детей хранятся
//! прямо в узле, верхний уровень — один `Vec`, который можно переиспользовать
//! между кадрами ([`Radial::into_buffer`] / [`Radial::with_buffer`]).
//!
//! Вложенность — ровно два уровня, по типу: у [`Child`] нет метода `child`.
//!
//! Идентичность узла — [`RadialId`]: хеш явного `.id(..)` либо пути подписей
//! (подпись родителя + подпись + номер повтора среди братьев). Id из подписи
//! меняется вместе с подписью («Загрузки (3)», смена языка), и узел теряет
//! выбор/раскрытие/анимацию; при `serde` и живых подписях `.id(..)` обязателен.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::ops::RangeInclusive;
use std::time::Duration;

use egui::{FontId, KeyboardShortcut};
use egui_mods_core::sanitize::finite_or;
use smallvec::SmallVec;

/// Сколько детей узла хранится без кучи. Больше — дети такого узла переезжают
/// в кучу: одно выделение до `2 * INLINE_CHILDREN` детей, дальше буфер растёт
/// удвоением (выделения на узел, не на ребёнка).
///
/// Компромисс размера: `NodeData` — 200 Б, `Node` при 4 детях inline — 1008 Б,
/// при 2 — 608 Б (замер в тесте `node_size_stays_small`; x86_64).
/// Билдеры двигают узел по значению, поэтому узел держим небольшим.
pub const INLINE_CHILDREN: usize = 2;

/// Затравка хеша явных id (`.id(..)`).
const EXPLICIT_SEED: u64 = 0x7261_6469_616c_2e69; // "radial.i"
/// Затравка хеша id из пути подписей.
const LABEL_SEED: u64 = 0x7261_6469_616c_2e6c; // "radial.l"

// ---------------------------------------------------------------------------
// RadialId
// ---------------------------------------------------------------------------

/// Идентичность узла панели: 64-битный хеш.
///
/// Хеш свой (FNV-1a с перемешиванием splitmix64, целые — little-endian), а не
/// `egui::Id`: значение одинаково на любой платформе, сборке и версии egui,
/// поэтому его можно сохранять в [`RadialState`](crate::state::RadialState)
/// через `serde`. Ключ для `Memory` — [`RadialId::egui_id`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RadialId(pub u64);

impl RadialId {
    /// Id из явного ключа (то же, что `.id(source)` у узла). Пространство явных
    /// id общее на всю панель: у ребёнка id не смешивается с родительским.
    ///
    /// Стабильность между запусками и платформами держится, только если
    /// стабилен `Hash` самого `source`: `&str`/`String`, целые, `bool`, `char`
    /// и кортежи из них. Ключи с `#[derive(Hash)]` над перечислениями
    /// (дискриминант — `isize`) тоже стабильны, а над указателями, `f32`-битами
    /// или чужими типами с недокументированным `Hash` — нет; для сохраняемого
    /// состояния берите строку или число.
    #[must_use]
    pub fn new(source: impl Hash) -> Self {
        let mut h = StableHasher::new(EXPLICIT_SEED);
        source.hash(&mut h);
        Self(h.finish())
    }

    /// Id из пути подписей: `parent` — id родителя (у узла верхнего уровня
    /// `None`), `repeat` — сколько братьев с той же подписью стоит раньше.
    ///
    /// Так строится id узла без `.id(..)`. Если у родителя явный id, путь
    /// ребёнка идёт от него — подпись родителя тогда на id ребёнка не влияет.
    #[must_use]
    pub fn from_label_path(parent: Option<RadialId>, label: &str, repeat: usize) -> Self {
        let mut h = StableHasher::new(LABEL_SEED);
        match parent {
            Some(p) => {
                h.write_u8(1);
                h.write_u64(p.0);
            }
            None => h.write_u8(0),
        }
        // Байты подписи напрямую, а не `str::hash` (его формат — деталь std).
        h.write(label.as_bytes());
        h.write_u64(label.len() as u64);
        h.write_u64(repeat as u64);
        Self(h.finish())
    }

    /// Значение хеша (так id хранится в `RadialState`).
    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }

    /// Ключ `egui::Id` узла внутри экземпляра панели `instance` (для `Memory`
    /// и `interact`): у двух панелей с одинаковым составом ключи разные.
    #[must_use]
    pub fn egui_id(self, instance: egui::Id) -> egui::Id {
        instance.with(("egui-radial.node", self.0))
    }
}

impl From<RadialId> for u64 {
    fn from(id: RadialId) -> Self {
        id.0
    }
}

/// Переносимый хешер: FNV-1a по байтам, целые всегда little-endian и `usize`
/// как `u64`, финал — splitmix64.
struct StableHasher(u64);

impl StableHasher {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

    fn new(seed: u64) -> Self {
        let mut h = Self(Self::OFFSET);
        h.write_u64(seed);
        h
    }
}

impl Hasher for StableHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }
    fn write_u8(&mut self, i: u8) {
        self.write(&[i]);
    }
    fn write_u16(&mut self, i: u16) {
        self.write(&i.to_le_bytes());
    }
    fn write_u32(&mut self, i: u32) {
        self.write(&i.to_le_bytes());
    }
    fn write_u64(&mut self, i: u64) {
        self.write(&i.to_le_bytes());
    }
    fn write_u128(&mut self, i: u128) {
        self.write(&i.to_le_bytes());
    }
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
    fn write_i8(&mut self, i: i8) {
        self.write_u8(i as u8);
    }
    fn write_i16(&mut self, i: i16) {
        self.write_u16(i as u16);
    }
    fn write_i32(&mut self, i: i32) {
        self.write_u32(i as u32);
    }
    fn write_i64(&mut self, i: i64) {
        self.write_u64(i as u64);
    }
    fn write_i128(&mut self, i: i128) {
        self.write_u128(i as u128);
    }
    fn write_isize(&mut self, i: isize) {
        self.write_u64(i as i64 as u64);
    }
    fn finish(&self) -> u64 {
        // splitmix64: FNV слабо перемешивает старшие биты.
        let mut z = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

// ---------------------------------------------------------------------------
// Оформление: Glyph, Badge, Hub, режимы
// ---------------------------------------------------------------------------

/// Значок узла: текст (обычно один символ шрифта значков) и необязательный
/// шрифт; без шрифта — шрифт стиля.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Glyph<'a> {
    /// Текст значка.
    pub text: Cow<'a, str>,
    /// Шрифт; `None` — из стиля панели.
    pub font: Option<FontId>,
}

impl<'a> Glyph<'a> {
    /// Значок из текста; `&'a str` заимствуется без выделения памяти.
    #[must_use]
    pub fn new(text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            text: text.into(),
            font: None,
        }
    }

    /// Свой шрифт значка.
    #[must_use]
    pub fn font(mut self, font: FontId) -> Self {
        self.font = Some(font);
        self
    }
}

/// Бейдж узла или хаба.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Badge {
    /// Число (например непрочитанные).
    Count(u32),
    /// Точка «есть новое».
    Dot,
    /// Предупреждение (цвет `warn` стиля).
    Warning,
    /// Критическое (цвет `critical` стиля).
    Critical,
}

impl Badge {
    /// Бейдж-число.
    #[must_use]
    pub const fn count(n: u32) -> Self {
        Self::Count(n)
    }
    /// Бейдж-точка.
    #[must_use]
    pub const fn dot() -> Self {
        Self::Dot
    }
    /// Предупреждающий бейдж.
    #[must_use]
    pub const fn warning() -> Self {
        Self::Warning
    }
    /// Критический бейдж.
    #[must_use]
    pub const fn critical() -> Self {
        Self::Critical
    }
}

/// Оформление кнопки-хаба: в свёрнутом состоянии показывает «статус».
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Hub<'a> {
    /// Значок хаба.
    pub glyph: Option<Glyph<'a>>,
    /// Бейдж хаба.
    pub badge: Option<Badge>,
    /// Кольцо прогресса, `0..=1`.
    pub progress: Option<f32>,
}

impl<'a> Hub<'a> {
    /// Пустой хаб.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Значок.
    #[must_use]
    pub fn glyph(mut self, glyph: Glyph<'a>) -> Self {
        self.glyph = Some(glyph);
        self
    }
    /// Бейдж.
    #[must_use]
    pub fn badge(mut self, badge: Badge) -> Self {
        self.badge = Some(badge);
        self
    }
    /// Прогресс `0..=1` (зажимается); NaN — прогресса нет.
    #[must_use]
    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = unit(progress);
        self
    }
}

/// Кто ведёт выбор (спека §7.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Selection {
    /// Панель ведёт `selected` (комета, метка). По умолчанию: панель-навигация
    /// (`show`) помнит выбранный пункт.
    #[default]
    Persistent,
    /// Выбранного нет, выбор — только событие.
    Momentary,
    /// Только отображение: панель ничего не пишет в `selected` и не шлёт
    /// `Selected`; отметки задаёт приложение (`checked`).
    None,
}

/// Когда показывать подписи узлов (спека §7.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Labels {
    /// У наведённого, сфокусированного, выбранного и совпавшего с фильтром.
    #[default]
    Auto,
    /// У всех узлов.
    Always,
    /// Нигде (название остаётся в строке состояния).
    None,
}

/// Фокусируемость панели с клавиатуры (спека §5.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum Focus {
    /// Хаб в порядке Tab. Умолчание перечисления — для встроенных панелей
    /// (`show`); `show_hud` подставляет `Off`, если вызов не задал иное.
    #[default]
    Tab,
    /// Фокус только по явному запросу (состояние / горячая клавиша).
    Manual,
    /// Фокусируемости нет; после клика фокус возвращается миру.
    Off,
}

/// Что делает открытый `show_popup`, когда окно теряет фокус (Alt+Tab,
/// щелчок в другое окно). Идущий жест колеса «нажал — смахнул — отпустил»
/// отменяется при любом значении (команды нет), удержание `hold_to_confirm`
/// — тоже (`HoldCancelled`); закрытие — событием `RadialEvent::Closed`,
/// **команды не исполняет никогда**. Срабатывает на переходе «фокус был →
/// фокуса нет» в кадре, где popup открыт: popup, открытый приложением в
/// окне без фокуса, сразу не закрывается.
///
/// У `show`, `show_in` и `show_hud` закрывать нечего (панель видна, пока её
/// показывают): жест там отменяется так же, остальное не меняется.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[non_exhaustive]
pub enum FocusLoss {
    /// Popup остаётся открытым (умолчание, поведение до появления
    /// настройки): жест колеса отменён, колесо ждёт в режиме «щелчком».
    #[default]
    KeepOpen,
    /// Закрыть, только если фокус ушёл посреди жеста колеса (кнопка
    /// зажата): жест — квазирежим, после его обрыва колесо в режиме
    /// «щелчком» не ожидается. Открытое щелчком колесо и popup остальных
    /// видов (жеста у них нет) остаются открытыми.
    CloseMidGesture,
    /// Закрыть всегда — как контекстное меню Windows при уходе из окна.
    Close,
}

// ---------------------------------------------------------------------------
// Узлы
// ---------------------------------------------------------------------------

/// Вид узла (и ребёнка). Значения уже очищены при построении.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum NodeKind<A> {
    /// Действие: выбор возвращает `RadialEvent::Action(A)` и попадает в
    /// `selected` (при `Selection::Persistent`).
    Action(A),
    /// Переключатель: выбор шлёт `Toggled { id, on: !on }`.
    Toggle {
        /// Текущее состояние.
        on: bool,
    },
    /// Шаг: значение в `min..=max` с шагом `step` (`step > 0`, конечны).
    Stepper {
        /// Текущее значение; `None` — приложение передало NaN (значение
        /// неизвестно, первый шаг идёт от `min`).
        value: Option<f32>,
        /// Нижняя граница.
        min: f32,
        /// Верхняя граница (`>= min`).
        max: f32,
        /// Шаг.
        step: f32,
    },
    /// Индикатор: доля `0..=1`; `None` — значения нет.
    Gauge {
        /// Значение.
        value: Option<f32>,
    },
    /// Контейнер: только раскрывает детей. Бывает лишь у [`Node`].
    Container,
}

/// Данные узла, общие для [`Node`] и [`Child`]: подпись, вид, оформление.
///
/// Читается через методы; меняется модификаторами `Node`/`Child`.
#[derive(Clone, Debug)]
pub struct NodeData<'a, A> {
    pub(crate) id: RadialId,
    pub(crate) explicit_id: bool,
    pub(crate) label: Cow<'a, str>,
    pub(crate) kind: NodeKind<A>,
    pub(crate) glyph: Option<Glyph<'a>>,
    pub(crate) badge: Option<Badge>,
    pub(crate) progress: Option<f32>,
    pub(crate) checked: Option<bool>,
    pub(crate) hint: Option<Cow<'a, str>>,
    pub(crate) value_text: Option<Cow<'a, str>>,
    pub(crate) shortcut: Option<KeyboardShortcut>,
    pub(crate) enabled: bool,
    pub(crate) visible: bool,
    pub(crate) hold: Option<Duration>,
    pub(crate) wheel_step: Option<bool>,
}

impl<'a, A> NodeData<'a, A> {
    fn new(label: Cow<'a, str>, kind: NodeKind<A>) -> Self {
        Self {
            id: RadialId(0),
            explicit_id: false,
            label,
            kind,
            glyph: None,
            badge: None,
            progress: None,
            checked: None,
            hint: None,
            value_text: None,
            shortcut: None,
            enabled: true,
            visible: true,
            hold: None,
            wheel_step: None,
        }
    }

    /// Id узла. Окончателен, когда узел добавлен в [`Radial`]; до этого
    /// известен только явный (`.id(..)`).
    #[must_use]
    pub fn id(&self) -> RadialId {
        self.id
    }
    /// Id задан явно (`.id(..)`), а не выведен из подписи.
    #[must_use]
    pub fn has_explicit_id(&self) -> bool {
        self.explicit_id
    }
    /// Подпись.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
    /// Вид узла.
    #[must_use]
    pub fn kind(&self) -> &NodeKind<A> {
        &self.kind
    }
    /// Действие узла-действия.
    #[must_use]
    pub fn action(&self) -> Option<&A> {
        match &self.kind {
            NodeKind::Action(a) => Some(a),
            _ => None,
        }
    }
    /// Значок.
    #[must_use]
    pub fn glyph(&self) -> Option<&Glyph<'a>> {
        self.glyph.as_ref()
    }
    /// Бейдж.
    #[must_use]
    pub fn badge(&self) -> Option<Badge> {
        self.badge
    }
    /// Прогресс `0..=1`.
    #[must_use]
    pub fn progress(&self) -> Option<f32> {
        self.progress
    }
    /// Отметка: у переключателя — его состояние, у остальных — `.checked(..)`.
    #[must_use]
    pub fn checked(&self) -> Option<bool> {
        match self.kind {
            NodeKind::Toggle { on } => Some(on),
            _ => self.checked,
        }
    }
    /// Подсказка (строка состояния).
    #[must_use]
    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }
    /// Текст значения шага или индикатора вместо числа.
    #[must_use]
    pub fn value_text(&self) -> Option<&str> {
        self.value_text.as_deref()
    }
    /// Сочетание клавиш (работает, только если у панели включены `shortcuts`).
    #[must_use]
    pub fn shortcut(&self) -> Option<KeyboardShortcut> {
        self.shortcut
    }
    /// Сочетание, которое панель исполнит: у узла с удержанием его нет.
    pub(crate) fn working_shortcut(&self) -> Option<KeyboardShortcut> {
        self.shortcut.filter(|_| self.hold.is_none())
    }
    /// Включён сам узел (без учёта родителя; см. [`Radial::is_enabled`]).
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
    /// Видим сам узел (без учёта родителя; см. [`Radial::is_visible`]).
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    /// Длительность удержания для подтверждения; `None` — удержания нет.
    #[must_use]
    pub fn hold_to_confirm(&self) -> Option<Duration> {
        self.hold
    }
    /// Шаг колесом у узла: `None` — как задано у панели (`wheel_step`).
    #[must_use]
    pub fn wheel_step(&self) -> Option<bool> {
        self.wheel_step
    }
}

/// Прогресс/доля: NaN → `None`, иначе зажим в `0..=1` (`±∞` — к границе).
fn unit(v: f32) -> Option<f32> {
    (!v.is_nan()).then(|| v.clamp(0.0, 1.0))
}

/// Очищенный шаг: границы конечны и упорядочены, шаг положителен, значение
/// зажато (NaN → `None`).
fn stepper_kind<A>(value: f32, range: RangeInclusive<f32>, step: f32) -> NodeKind<A> {
    let (lo, hi) = range.into_inner();
    let lo = finite_or(lo, 0.0);
    let hi = finite_or(hi, lo + 1.0);
    let (min, max) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    let span = max - min;
    let default_step = if span > 0.0 && span.is_finite() {
        span / 20.0
    } else {
        1.0
    };
    let step = if step.is_finite() && step > 0.0 {
        step
    } else {
        default_step
    };
    let value = (!value.is_nan()).then(|| value.clamp(min, max));
    NodeKind::Stepper {
        value,
        min,
        max,
        step,
    }
}

/// Модификаторы, общие для `Node` и `Child`.
macro_rules! modifiers {
    () => {
        /// Явный id: стабилен при смене подписи. Хеш `source` с постоянной
        /// затравкой ([`RadialId::new`]); повтор id в одной панели — паника в
        /// debug.
        #[must_use]
        pub fn id(mut self, source: impl Hash) -> Self {
            self.data.id = RadialId::new(source);
            self.data.explicit_id = true;
            self
        }
        /// Значок.
        #[must_use]
        pub fn glyph(mut self, glyph: Glyph<'a>) -> Self {
            self.data.glyph = Some(glyph);
            self
        }
        /// Бейдж.
        #[must_use]
        pub fn badge(mut self, badge: Badge) -> Self {
            self.data.badge = Some(badge);
            self
        }
        /// Кольцо прогресса `0..=1` (зажимается); NaN — прогресса нет.
        #[must_use]
        pub fn progress(mut self, progress: f32) -> Self {
            self.data.progress = unit(progress);
            self
        }
        /// Отметка. У переключателя задаёт его состояние; у действия — метку
        /// «отмечено» (выбор при `Selection::None`).
        #[must_use]
        pub fn checked(mut self, checked: bool) -> Self {
            match &mut self.data.kind {
                NodeKind::Toggle { on } => *on = checked,
                _ => self.data.checked = Some(checked),
            }
            self
        }
        /// Подсказка в строке состояния.
        #[must_use]
        pub fn hint(mut self, hint: impl Into<Cow<'a, str>>) -> Self {
            self.data.hint = Some(hint.into());
            self
        }
        /// Текст значения у шага и индикатора вместо числа и процентов:
        /// единицы, свой разделитель, имя значения («2,5×», «50 мс»,
        /// «Высокое»). Его же произносит экранный диктор. Само значение и
        /// события (`Stepped`) не меняются; при неизвестном значении (NaN) —
        /// прочерк, у остальных узлов текст не действует.
        #[must_use]
        pub fn value_text(mut self, text: impl Into<Cow<'a, str>>) -> Self {
            self.data.value_text = Some(text.into());
            self
        }
        /// Сочетание клавиш (действует при включённых `shortcuts` панели).
        #[must_use]
        pub fn shortcut(mut self, shortcut: KeyboardShortcut) -> Self {
            self.data.shortcut = Some(shortcut);
            self
        }
        /// Включён ли узел (по умолчанию да).
        #[must_use]
        pub fn enabled(mut self, enabled: bool) -> Self {
            self.data.enabled = enabled;
            self
        }
        /// Видим ли узел (по умолчанию да).
        #[must_use]
        pub fn visible(mut self, visible: bool) -> Self {
            self.data.visible = visible;
            self
        }
        /// Подтверждение удержанием (opt-in). `Duration::ZERO` — удержания нет.
        ///
        /// Действует у действия и у переключателя без детей: клик их больше
        /// не выполняет. Мышь — держать основную кнопку на узле; клавиатура —
        /// держать Enter/Space на узле в фокусе; AccessKit `Click` — дважды за
        /// 3 с (первый взводит). Сочетание клавиш такого узла не работает.
        /// Пока держат, панель шлёт `HoldProgress` (шаг 1/20) и просит кадры;
        /// по окончании — действие узла. Отмена (`HoldCancelled`): отпустили
        /// раньше, окно потеряло фокус, указатель ушёл с формы узла или из
        /// окна, Esc, панель или узел выключены, панель свёрнута, узел ушёл со
        /// страницы, popup закрывается; у клавиатуры — и уход фокуса с узла.
        #[must_use]
        pub fn hold_to_confirm(mut self, duration: Duration) -> Self {
            self.data.hold = (!duration.is_zero()).then_some(duration);
            self
        }
        /// Шаг колесом у этого узла; без вызова — как у панели (`wheel_step`).
        #[must_use]
        pub fn wheel_step(mut self, on: bool) -> Self {
            self.data.wheel_step = Some(on);
            self
        }
        /// Данные узла.
        #[must_use]
        pub fn data(&self) -> &NodeData<'a, A> {
            &self.data
        }
    };
}

/// Узел верхнего уровня.
///
/// ```
/// use egui_radial::model::{Child, Node, Radial};
/// let r = Radial::new().node(Node::container("Режим").child(Child::new("Атака", 1)));
/// assert_eq!(r.total_len(), 2);
/// ```
#[derive(Clone, Debug)]
pub struct Node<'a, A> {
    data: NodeData<'a, A>,
    children: SmallVec<[Child<'a, A>; INLINE_CHILDREN]>,
}

impl<'a, A> Node<'a, A> {
    fn with_kind(label: impl Into<Cow<'a, str>>, kind: NodeKind<A>) -> Self {
        Self {
            data: NodeData::new(label.into(), kind),
            children: SmallVec::new(),
        }
    }

    /// Узел-действие.
    #[must_use]
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self::with_kind(label, NodeKind::Action(action))
    }
    /// Переключатель.
    #[must_use]
    pub fn toggle(label: impl Into<Cow<'a, str>>, checked: bool) -> Self {
        Self::with_kind(label, NodeKind::Toggle { on: checked })
    }
    /// Шаг. Границы упорядочиваются (не конечные → `0` / `min + 1`), шаг
    /// `<= 0` или не конечный → диапазон / 20 (`1` при пустом диапазоне),
    /// значение зажимается, NaN → `None`.
    #[must_use]
    pub fn stepper(
        label: impl Into<Cow<'a, str>>,
        value: f32,
        range: RangeInclusive<f32>,
        step: f32,
    ) -> Self {
        Self::with_kind(label, stepper_kind(value, range, step))
    }
    /// Индикатор: доля `0..=1` (зажимается), NaN — значения нет.
    #[must_use]
    pub fn gauge(label: impl Into<Cow<'a, str>>, value: f32) -> Self {
        Self::with_kind(label, NodeKind::Gauge { value: unit(value) })
    }
    /// Контейнер: только раскрывает детей.
    #[must_use]
    pub fn container(label: impl Into<Cow<'a, str>>) -> Self {
        Self::with_kind(label, NodeKind::Container)
    }

    modifiers!();

    /// Добавить ребёнка (билдер). До [`INLINE_CHILDREN`] детей — без кучи.
    #[must_use]
    pub fn child(mut self, child: Child<'a, A>) -> Self {
        self.push_child(child);
        self
    }

    /// Добавить ребёнка (в цикле). До [`INLINE_CHILDREN`] детей — без кучи;
    /// больше — дети переезжают в кучу (см. [`INLINE_CHILDREN`]).
    pub fn push_child(&mut self, child: Child<'a, A>) {
        self.children.push(child);
    }

    /// Дети.
    #[must_use]
    pub fn children(&self) -> &[Child<'a, A>] {
        &self.children
    }
}

/// Вложенный пункт (второй уровень). Любой вид, кроме контейнера; своих
/// детей не бывает:
///
/// ```compile_fail
/// use egui_radial::model::{Child, Node, Radial};
/// let r = Radial::new().node(Node::container("Режим").child(
///     Child::new("Атака", 1).child(Child::new("Глубже", 2)),
/// ));
/// ```
#[derive(Clone, Debug)]
pub struct Child<'a, A> {
    data: NodeData<'a, A>,
}

impl<'a, A> Child<'a, A> {
    fn with_kind(label: impl Into<Cow<'a, str>>, kind: NodeKind<A>) -> Self {
        Self {
            data: NodeData::new(label.into(), kind),
        }
    }

    /// Пункт-действие.
    #[must_use]
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self::with_kind(label, NodeKind::Action(action))
    }
    /// Переключатель.
    #[must_use]
    pub fn toggle(label: impl Into<Cow<'a, str>>, checked: bool) -> Self {
        Self::with_kind(label, NodeKind::Toggle { on: checked })
    }
    /// Шаг (очистка — как у [`Node::stepper`]).
    #[must_use]
    pub fn stepper(
        label: impl Into<Cow<'a, str>>,
        value: f32,
        range: RangeInclusive<f32>,
        step: f32,
    ) -> Self {
        Self::with_kind(label, stepper_kind(value, range, step))
    }
    /// Индикатор (как у [`Node::gauge`]).
    #[must_use]
    pub fn gauge(label: impl Into<Cow<'a, str>>, value: f32) -> Self {
        Self::with_kind(label, NodeKind::Gauge { value: unit(value) })
    }

    modifiers!();
}

// ---------------------------------------------------------------------------
// Radial
// ---------------------------------------------------------------------------

/// Состав панели: узлы верхнего уровня с детьми.
///
/// Id детей и узлов без `.id(..)` вычисляются при добавлении узла
/// ([`Radial::node`]/[`Radial::push`]).
#[derive(Clone, Debug)]
pub struct Radial<'a, A> {
    nodes: Vec<Node<'a, A>>,
    total: usize,
    /// Фильтр подписей узлов верхнего уровня: нет бита подписи — такой
    /// подписи раньше не было, номер повтора 0 без обхода (иначе сборка без
    /// `.id` — O(n²) сравнений подписей за кадр).
    labels: BitFilter,
    /// Фильтр id (только debug): нет бита — повтора нет, обход для проверки
    /// уникальности не нужен.
    #[cfg(debug_assertions)]
    ids: BitFilter,
}

/// Битовый фильтр на 512 бит (без выделений): «точно не было» или «может
/// быть было».
#[derive(Clone, Copy, Debug, Default)]
struct BitFilter([u64; 8]);

impl BitFilter {
    /// Отметить хеш `h`; `true` — бит уже стоял (значение могло быть).
    fn insert(&mut self, h: u64) -> bool {
        let bit = (h % 512) as usize;
        let (w, m) = (bit / 64, 1u64 << (bit % 64));
        let seen = self.0[w] & m != 0;
        self.0[w] |= m;
        seen
    }
}

/// Хеш подписи для фильтра (FNV-1a; к `RadialId` отношения не имеет).
fn label_hash(label: &str) -> u64 {
    label.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl<A> Default for Radial<'_, A> {
    fn default() -> Self {
        Self::new()
    }
}

/// Буфер узлов, переживающий кадр: [`Radial::into_buffer`] отдаёт выделенную
/// память, [`Radial::with_buffer`] берёт её на следующем кадре.
///
/// Буфер всегда пуст (заимствования кадра в нём не живут).
#[derive(Debug)]
pub struct RadialBuffer<A> {
    nodes: Vec<Node<'static, A>>,
}

impl<A> Default for RadialBuffer<A> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

impl<A> RadialBuffer<A> {
    /// Вместимость (узлов верхнего уровня без перевыделения).
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.nodes.capacity()
    }
}

/// Пустой вектор другого типа с той же памятью. Для типов одного размера и
/// выравнивания (`Node<'x, A>` при любом `'x`) стандартная библиотека собирает
/// `into_iter().map().collect()` на месте, без нового выделения; иначе —
/// обычный новый `Vec` (корректно, но с выделением).
fn recycle<T, U>(mut v: Vec<T>) -> Vec<U> {
    v.clear();
    v.into_iter().map(|_| unreachable!("вектор пуст")).collect()
}

impl<'a, A> Radial<'a, A> {
    /// Пустая панель.
    #[must_use]
    pub fn new() -> Self {
        Self::on(Vec::new())
    }

    /// Пустая панель на векторе узлов `nodes` (пустом).
    fn on(nodes: Vec<Node<'a, A>>) -> Self {
        Self {
            nodes,
            total: 0,
            labels: BitFilter::default(),
            #[cfg(debug_assertions)]
            ids: BitFilter::default(),
        }
    }

    /// Пустая панель с местом под `n` узлов верхнего уровня (одно выделение).
    #[must_use]
    pub fn with_capacity(n: usize) -> Self {
        Self::on(Vec::with_capacity(n))
    }

    /// Пустая панель на памяти прошлого кадра: сборка без выделений, пока
    /// узлов не больше прошлой вместимости.
    #[must_use]
    pub fn with_buffer(buffer: RadialBuffer<A>) -> Self {
        Self::on(recycle(buffer.nodes))
    }

    /// Освободить узлы и вернуть память для следующего кадра.
    #[must_use]
    pub fn into_buffer(self) -> RadialBuffer<A> {
        RadialBuffer {
            nodes: recycle(self.nodes),
        }
    }

    /// Добавить узел (билдер).
    #[must_use]
    pub fn node(mut self, node: Node<'a, A>) -> Self {
        self.push(node);
        self
    }

    /// Добавить узел (в цикле). Вычисляет id узла и детей без явного id; в
    /// debug паникует при повторе id.
    pub fn push(&mut self, mut node: Node<'a, A>) {
        let maybe_seen = self.labels.insert(label_hash(&node.data.label));
        if !node.data.explicit_id {
            // Обход для номера повтора — только если подпись могла быть.
            let repeat = if maybe_seen {
                self.nodes
                    .iter()
                    .filter(|n| n.data.label == node.data.label)
                    .count()
            } else {
                0
            };
            node.data.id = RadialId::from_label_path(None, &node.data.label, repeat);
        }
        let parent = node.data.id;
        for i in 0..node.children.len() {
            if node.children[i].data.explicit_id {
                continue;
            }
            let repeat = node.children[..i]
                .iter()
                .filter(|c| c.data.label == node.children[i].data.label)
                .count();
            let c = &mut node.children[i].data;
            c.id = RadialId::from_label_path(Some(parent), &c.label, repeat);
        }
        #[cfg(debug_assertions)]
        self.debug_check_unique(&node);
        self.total += 1 + node.children.len();
        self.nodes.push(node);
    }

    /// Повтор id (явного или совпавшего хеша) — ошибка приложения: выбор и
    /// раскрытие стали бы неоднозначны.
    /// Полный обход — только для id, чей бит фильтра уже стоял (иначе
    /// O(total²) сравнений за кадр в debug).
    #[cfg(debug_assertions)]
    fn debug_check_unique(&mut self, node: &Node<'a, A>) {
        let new = std::iter::once(&node.data).chain(node.children.iter().map(|c| &c.data));
        for (k, d) in new.enumerate() {
            if !self.ids.insert(d.id.0) {
                continue;
            }
            let earlier_in_node = std::iter::once(&node.data)
                .chain(node.children.iter().map(|c| &c.data))
                .take(k)
                .any(|e| e.id == d.id);
            let clash = earlier_in_node || self.visit().any(|v| v.id == d.id);
            debug_assert!(
                !clash,
                "egui-radial: повтор RadialId {:#x} у узла «{}» — задайте уникальный .id(..)",
                d.id.0, d.label
            );
        }
    }

    /// Узлы верхнего уровня.
    pub fn nodes(&self) -> std::slice::Iter<'_, Node<'a, A>> {
        self.nodes.iter()
    }

    /// Узлы верхнего уровня срезом (индексный доступ движка).
    pub(crate) fn nodes_slice(&self) -> &[Node<'a, A>] {
        &self.nodes
    }

    /// Число узлов верхнего уровня.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Узлов нет.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Число узлов вместе с детьми.
    #[must_use]
    pub fn total_len(&self) -> usize {
        self.total
    }

    /// Число видимых узлов верхнего уровня.
    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.nodes.iter().filter(|n| n.data.visible).count()
    }

    /// Сквозной обход «узел, его дети, следующий узел…» без выделений.
    #[must_use]
    pub fn visit(&self) -> VisitIter<'_, 'a, A> {
        VisitIter {
            nodes: &self.nodes,
            node: 0,
            child: None,
        }
    }

    /// Узел или ребёнок по id.
    #[must_use]
    pub fn find(&self, id: RadialId) -> Option<Visit<'_, 'a, A>> {
        self.visit().find(|v| v.id == id)
    }

    /// Есть ли узел с таким id.
    #[must_use]
    pub fn contains(&self, id: RadialId) -> bool {
        self.find(id).is_some()
    }

    /// Видим ли узел с учётом родителя; неизвестный id — `false`.
    #[must_use]
    pub fn is_visible(&self, id: RadialId) -> bool {
        self.find(id)
            .is_some_and(|v| v.data.visible && v.parent_data().is_none_or(|p| p.visible))
    }

    /// Включён ли узел с учётом родителя; неизвестный id — `false`.
    #[must_use]
    pub fn is_enabled(&self, id: RadialId) -> bool {
        self.find(id)
            .is_some_and(|v| v.data.enabled && v.parent_data().is_none_or(|p| p.enabled))
    }
}

/// Шаг обхода [`Radial::visit`].
#[derive(Debug)]
pub struct Visit<'r, 'a, A> {
    /// Id узла.
    pub id: RadialId,
    /// Данные узла.
    pub data: &'r NodeData<'a, A>,
    /// Глубина: `0` — верхний уровень, `1` — ребёнок.
    pub depth: u8,
    /// Id родителя (у ребёнка).
    pub parent: Option<RadialId>,
    /// Индекс узла верхнего уровня (у ребёнка — его родителя).
    pub node_index: usize,
    /// Индекс ребёнка у родителя (`None` у узла верхнего уровня).
    pub child_index: Option<usize>,
    node: &'r Node<'a, A>,
}

impl<A> Clone for Visit<'_, '_, A> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<A> Copy for Visit<'_, '_, A> {}

impl<'r, 'a, A> Visit<'r, 'a, A> {
    /// Данные родителя (у ребёнка).
    #[must_use]
    pub fn parent_data(&self) -> Option<&'r NodeData<'a, A>> {
        self.child_index.map(|_| &self.node.data)
    }
    /// Узел верхнего уровня, к которому относится шаг (сам узел или родитель).
    #[must_use]
    pub fn node(&self) -> &'r Node<'a, A> {
        self.node
    }
}

/// Итератор [`Radial::visit`].
#[derive(Debug)]
pub struct VisitIter<'r, 'a, A> {
    nodes: &'r [Node<'a, A>],
    node: usize,
    /// `None` — следующим отдаётся сам узел `node`; `Some(i)` — его ребёнок `i`.
    child: Option<usize>,
}

impl<'r, 'a, A> Iterator for VisitIter<'r, 'a, A> {
    type Item = Visit<'r, 'a, A>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let node = self.nodes.get(self.node)?;
            match self.child {
                None => {
                    self.child = Some(0);
                    return Some(Visit {
                        id: node.data.id,
                        data: &node.data,
                        depth: 0,
                        parent: None,
                        node_index: self.node,
                        child_index: None,
                        node,
                    });
                }
                Some(i) => {
                    if let Some(c) = node.children.get(i) {
                        self.child = Some(i + 1);
                        return Some(Visit {
                            id: c.data.id,
                            data: &c.data,
                            depth: 1,
                            parent: Some(node.data.id),
                            node_index: self.node,
                            child_index: Some(i),
                            node,
                        });
                    }
                    self.node += 1;
                    self.child = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Act {
        A,
        B,
    }

    fn id_of(r: &Radial<'_, Act>, label: &str) -> RadialId {
        r.visit()
            .find(|v| v.data.label() == label)
            .map(|v| v.id)
            .unwrap()
    }

    #[test]
    fn ids_are_stable_for_explicit_id_and_change_with_label_path_otherwise() {
        let build = |a: &'static str, b: &'static str| {
            Radial::new()
                .node(Node::new(a, Act::A).id("fixed"))
                .node(Node::new(b, Act::B).child(Child::new("ch", Act::A)))
        };
        let r1 = build("Загрузки (1)", "Режим");
        let r2 = build("Загрузки (2)", "Режим");
        let r3 = build("Загрузки (2)", "Режим 2");
        // Явный id не зависит от подписи.
        assert_eq!(id_of(&r1, "Загрузки (1)"), RadialId::new("fixed"));
        assert_eq!(id_of(&r1, "Загрузки (1)"), id_of(&r2, "Загрузки (2)"));
        // Без явного id — путь подписей: стабилен при той же подписи...
        assert_eq!(id_of(&r1, "Режим"), id_of(&r2, "Режим"));
        assert_eq!(id_of(&r1, "ch"), id_of(&r2, "ch"));
        // ...и меняется вместе с подписью (у ребёнка — с подписью родителя).
        assert_ne!(id_of(&r2, "Режим"), id_of(&r3, "Режим 2"));
        assert_ne!(id_of(&r2, "ch"), id_of(&r3, "ch"));
        // Явный id и id из подписи с тем же текстом различаются (разные затравки).
        assert_ne!(
            RadialId::new("Режим"),
            RadialId::from_label_path(None, "Режим", 0)
        );
        // Хеш детерминирован между запусками: зафиксированное значение.
        assert_eq!(RadialId::new("fixed"), RadialId::new(String::from("fixed")));
        assert_eq!(
            RadialId::from_label_path(None, "Режим", 0),
            id_of(&r1, "Режим")
        );
    }

    /// Значения закреплены: их меняет только осознанная смена формата хеша
    /// (она ломает сохранённые `RadialState`).
    #[test]
    fn radial_id_golden_values_are_pinned() {
        assert_eq!(RadialId::new("fixed").0, 0x4c71_56ed_2c40_da84);
        assert_eq!(RadialId::new(("node", 3usize)).0, 0xf522_0a23_ee55_9c90);
        assert_eq!(
            RadialId::from_label_path(None, "Режим", 0).0,
            0x5c1a_4948_9f8c_7412
        );
    }

    /// Замер (x86_64): `NodeData` 176 Б, `Child` 176 Б, `Node` 896 Б при
    /// `INLINE_CHILDREN = 4` и 544 Б при 2. Порог ловит разрастание узла.
    #[test]
    fn node_size_stays_small() {
        let node = std::mem::size_of::<Node<'_, ()>>();
        assert!(node <= 616, "Node = {node} Б");
    }

    #[test]
    fn push_child_matches_builder_child() {
        let mut n = Node::container("p");
        for _ in 0..INLINE_CHILDREN + 1 {
            n.push_child(Child::new("c", Act::A));
        }
        let r = Radial::new().node(n);
        assert_eq!(r.total_len(), INLINE_CHILDREN + 2);
        let b = Radial::new().node(
            Node::container("p")
                .child(Child::new("c", Act::A))
                .child(Child::new("c", Act::A))
                .child(Child::new("c", Act::A)),
        );
        let ids = |r: &Radial<'_, Act>| r.visit().map(|v| v.id).collect::<Vec<_>>();
        assert_eq!(ids(&r), ids(&b));
    }

    #[test]
    fn repeated_labels_get_distinct_ids_by_repeat_number() {
        let r = Radial::new()
            .node(Node::new("Копия", Act::A))
            .node(Node::new("Копия", Act::B))
            .node(
                Node::container("Папка")
                    .child(Child::new("x", Act::A))
                    .child(Child::new("x", Act::B)),
            );
        let ids: Vec<RadialId> = r.visit().map(|v| v.id).collect();
        assert_eq!(ids.len(), 5);
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(ids[0], RadialId::from_label_path(None, "Копия", 0));
        assert_eq!(ids[1], RadialId::from_label_path(None, "Копия", 1));
        let parent = ids[2];
        assert_eq!(ids[3], RadialId::from_label_path(Some(parent), "x", 0));
        assert_eq!(ids[4], RadialId::from_label_path(Some(parent), "x", 1));
    }

    #[test]
    fn stepper_value_is_clamped_and_nan_dropped() {
        let n = Node::<Act>::stepper("s", 5.0, 0.0..=1.0, 0.1);
        assert_eq!(
            n.data().kind(),
            &NodeKind::Stepper {
                value: Some(1.0),
                min: 0.0,
                max: 1.0,
                step: 0.1
            }
        );
        // Перевёрнутый диапазон упорядочивается, NaN-значение отбрасывается,
        // нулевой шаг -> диапазон / 20.
        let n = Node::<Act>::stepper("s", f32::NAN, 10.0..=0.0, 0.0);
        assert_eq!(
            n.data().kind(),
            &NodeKind::Stepper {
                value: None,
                min: 0.0,
                max: 10.0,
                step: 0.5
            }
        );
        // NaN-шаг и NaN-границы.
        let c = Child::<Act>::stepper("s", -3.0, f32::NAN..=f32::INFINITY, f32::NAN);
        let NodeKind::Stepper {
            value,
            min,
            max,
            step,
        } = *c.data().kind()
        else {
            panic!("не шаг")
        };
        assert!(min.is_finite() && max.is_finite() && min <= max);
        assert!(step.is_finite() && step > 0.0);
        assert_eq!(value, Some(min));
        // Вырожденный диапазон: шаг всё равно положителен.
        let n = Node::<Act>::stepper("s", 2.0, 2.0..=2.0, -1.0);
        let NodeKind::Stepper { value, step, .. } = *n.data().kind() else {
            panic!("не шаг")
        };
        assert_eq!(value, Some(2.0));
        assert!(step > 0.0);
    }

    #[test]
    fn gauge_and_progress_sanitize_nan_and_range() {
        let g = Node::<Act>::gauge("g", f32::NAN);
        assert_eq!(g.data().kind(), &NodeKind::Gauge { value: None });
        let g = Node::<Act>::gauge("g", 1.7);
        assert_eq!(g.data().kind(), &NodeKind::Gauge { value: Some(1.0) });
        let g = Child::<Act>::gauge("g", -0.5);
        assert_eq!(g.data().kind(), &NodeKind::Gauge { value: Some(0.0) });

        let n = Node::new("a", Act::A).progress(f32::NAN);
        assert_eq!(n.data().progress(), None);
        let n = Node::new("a", Act::A).progress(2.0);
        assert_eq!(n.data().progress(), Some(1.0));
        let n = Node::new("a", Act::A).progress(0.25);
        assert_eq!(n.data().progress(), Some(0.25));
        // Повторный NaN снимает ранее заданный прогресс.
        let n = Node::new("a", Act::A).progress(0.5).progress(f32::NAN);
        assert_eq!(n.data().progress(), None);
        let h = Hub::new().progress(f32::NAN);
        assert_eq!(h.progress, None);
        let h = Hub::new().progress(-1.0);
        assert_eq!(h.progress, Some(0.0));
        // Нулевое удержание — удержания нет.
        let n = Node::new("a", Act::A).hold_to_confirm(Duration::ZERO);
        assert_eq!(n.data().hold_to_confirm(), None);
    }

    #[test]
    fn child_cannot_have_children() {
        // Отсутствие `Child::child` проверяет doctest `compile_fail` у `Child`.
        // Здесь — следствие: обход модели не глубже одного уровня вложенности.
        let r = Radial::new().node(
            Node::container("c")
                .child(Child::new("a", Act::A))
                .child(Child::toggle("t", true)),
        );
        assert!(r.visit().all(|v| v.depth <= 1));
        assert_eq!(r.visit().filter(|v| v.depth == 1).count(), 2);
        let parent = r.nodes().next().unwrap().data().id();
        assert!(
            r.visit()
                .filter(|v| v.depth == 1)
                .all(|v| v.parent == Some(parent))
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "RadialId")]
    fn explicit_id_collision_is_detected_in_debug() {
        let _ = Radial::new()
            .node(Node::new("a", Act::A).id("same"))
            .node(Node::container("b").child(Child::new("c", Act::B).id("same")));
    }

    #[test]
    fn find_and_helpers_follow_parent_visibility_and_enabled() {
        let r = Radial::new()
            .node(Node::new("a", Act::A).id("a"))
            .node(
                Node::container("p")
                    .id("p")
                    .visible(false)
                    .child(Child::new("c", Act::B).id("c")),
            )
            .node(
                Node::container("q")
                    .id("q")
                    .enabled(false)
                    .child(Child::new("d", Act::B).id("d")),
            );
        assert_eq!(r.len(), 3);
        assert_eq!(r.total_len(), 5);
        assert_eq!(r.visible_len(), 2);
        let c = r.find(RadialId::new("c")).unwrap();
        assert_eq!(c.depth, 1);
        assert_eq!(c.parent, Some(RadialId::new("p")));
        assert!(c.data.is_visible());
        assert!(!r.is_visible(RadialId::new("c")));
        assert!(!r.is_enabled(RadialId::new("d")));
        assert!(r.is_enabled(RadialId::new("a")));
        assert!(r.find(RadialId::new("нет")).is_none());
        assert!(!r.is_visible(RadialId::new("нет")));
    }

    #[test]
    fn modifiers_are_recorded() {
        let sc = egui::KeyboardShortcut::new(egui::Modifiers::CTRL, egui::Key::K);
        let n = Node::new("a", Act::A)
            .glyph(Glyph::new("\u{e88a}").font(egui::FontId::proportional(18.0)))
            .badge(Badge::count(3))
            .checked(true)
            .hint("подсказка")
            .shortcut(sc)
            .enabled(false)
            .hold_to_confirm(Duration::from_millis(600))
            .wheel_step(true);
        let d = n.data();
        assert_eq!(d.glyph().map(|g| &*g.text), Some("\u{e88a}"));
        assert_eq!(d.badge(), Some(Badge::Count(3)));
        assert_eq!(d.checked(), Some(true));
        assert_eq!(d.hint(), Some("подсказка"));
        assert_eq!(d.shortcut(), Some(sc));
        assert!(!d.is_enabled() && d.is_visible());
        assert_eq!(d.hold_to_confirm(), Some(Duration::from_millis(600)));
        assert_eq!(d.wheel_step(), Some(true));
        assert_eq!(d.action(), Some(&Act::A));
        // `checked` у переключателя меняет его состояние.
        let t = Node::<Act>::toggle("t", false).checked(true);
        assert_eq!(t.data().kind(), &NodeKind::Toggle { on: true });
        assert_eq!(t.data().checked(), Some(true));
        assert_eq!(Selection::default(), Selection::Persistent);
        assert_eq!(Labels::default(), Labels::Auto);
        assert_eq!(Focus::default(), Focus::Tab);
    }

    #[test]
    fn buffer_roundtrip_keeps_capacity() {
        let r: Radial<'_, Act> = Radial::with_capacity(16).node(Node::new("a", Act::A));
        let buf = r.into_buffer();
        let cap = buf.capacity();
        assert!(cap >= 16);
        let r: Radial<'_, Act> = Radial::with_buffer(buf);
        assert!(r.is_empty());
        assert_eq!(r.into_buffer().capacity(), cap);
    }
}
