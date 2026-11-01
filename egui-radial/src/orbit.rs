//! Вид «Орбита» (спека §9.1): публичный билдер [`Orbit`] над движком и
//! раскладкой `OrbitArrangement`.
//!
//! Узлы стоят на кольце вокруг хаба равными углами от верха по часовой
//! стрелке; дети раскрытого узла вылетают чипами по дуге того же угла.
//! Размещения — `show` / `show_in` (`crate::place::inline`); рисование —
//! `crate::paint`.

use egui::{Align2, AsIdSalt, IdSalt};

use crate::model::{Focus, Hub, Labels, Selection};
use crate::place::Size;
use crate::style::RadialStyle;

/// Круговая панель «Орбита» (спека §9.1): узлы на кольце вокруг хаба.
///
/// ```no_run
/// # fn f(ui: &mut egui::Ui, state: &mut egui_radial::RadialState) {
/// use egui_radial::{Node, Orbit, Radial};
/// let radial = Radial::new().node(Node::new("Обзор", 1)).node(Node::new("Карта", 2));
/// let out = Orbit::new("nav").capacity(8).show(ui, &radial, state);
/// # let _ = out;
/// # }
/// ```
///
/// Клавиатура и фокус — Task 10; сочетания клавиш, `wheel_step`, `movable` и
/// `order` добавляют задачи 10–12.
#[derive(Clone, Debug)]
#[must_use]
pub struct Orbit<'a> {
    pub(crate) salt: IdSalt,
    pub(crate) style: Option<RadialStyle>,
    pub(crate) size: Size,
    pub(crate) selection: Selection,
    pub(crate) labels: Labels,
    pub(crate) capacity: usize,
    pub(crate) filter: &'a str,
    pub(crate) animate: bool,
    pub(crate) enabled: bool,
    pub(crate) align: Align2,
    pub(crate) focus: Focus,
    pub(crate) hub: Hub<'a>,
    pub(crate) backdrop: bool,
}

impl<'a> Orbit<'a> {
    /// Панель с солью `id`. У встроенных размещений `Id` экземпляра —
    /// `ui.scope_id().with_salt(IdSalt::new(id))`; два экземпляра на одном `Id` в одном
    /// проходе — паника в debug.
    pub fn new(id: impl AsIdSalt) -> Self {
        Self {
            salt: IdSalt::new(id),
            style: None,
            size: Size::default(),
            selection: Selection::default(),
            labels: Labels::default(),
            capacity: 8,
            filter: "",
            animate: true,
            enabled: true,
            align: Align2::CENTER_CENTER,
            focus: Focus::default(),
            hub: Hub::default(),
            backdrop: false,
        }
    }

    /// Подложка площади — диск цвета `RadialStyle::bg` под кольцом (по
    /// умолчанию **выключена**: пустое место панели прозрачно и пропускает
    /// ввод миру). Включённая подложка — нарисованный непрозрачный элемент и
    /// потому **поглощает** нажатия (без действия; область — описанный около
    /// диска квадрат, как у узлов). `fill_opacity` умножает её цвет. Полезна
    /// для HUD над пёстрым миром.
    pub fn backdrop(mut self, on: bool) -> Self {
        self.backdrop = on;
        self
    }

    /// Стиль (по умолчанию — `RadialStyle::from_visuals` текущего `Ui`).
    /// Нулевой `anim_secs` выключает анимацию, как и [`Self::animate`].
    pub fn style(mut self, style: RadialStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Размер квадрата (по умолчанию `Size::Fit { min: 160, max: 640 }`).
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Кто ведёт выбор (по умолчанию `Selection::Persistent`; комета едет к
    /// выбранному только в этом режиме).
    pub fn selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    /// Где показывать подписи (по умолчанию `Labels::Auto`). Класс размера
    /// может подавить подписи: `Compact` — только `Auto`, `Tiny` и `Hub` — нет.
    pub fn labels(mut self, labels: Labels) -> Self {
        self.labels = labels;
        self
    }

    /// Мест в кольце (по умолчанию 8; больше узлов — страницы).
    pub fn capacity(mut self, capacity: usize) -> Self {
        self.capacity = capacity;
        self
    }

    /// Строка фильтра (пустая — фильтра нет).
    pub fn filter(mut self, query: &'a str) -> Self {
        self.filter = query;
        self
    }

    /// Анимация раскрытия, чипов и кометы (по умолчанию включена). ОС-настройку
    /// «пониженная анимация» egui не сообщает — выключатель на приложении.
    pub fn animate(mut self, on: bool) -> Self {
        self.animate = on;
        self
    }

    /// Панель включена (выключенная рисуется приглушённо и поглощает ввод).
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    /// Положение квадрата в избыточной области (по умолчанию по центру).
    pub fn align(mut self, align: Align2) -> Self {
        self.align = align;
        self
    }

    /// Фокусируемость с клавиатуры (по умолчанию `Focus::Tab`).
    pub fn focus(mut self, focus: Focus) -> Self {
        self.focus = focus;
        self
    }

    /// Оформление хаба: значок, бейдж и кольцо прогресса — «статус»
    /// свёрнутой панели.
    pub fn hub(mut self, hub: Hub<'a>) -> Self {
        self.hub = hub;
        self
    }
}
