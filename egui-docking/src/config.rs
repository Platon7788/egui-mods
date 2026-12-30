//! Настройки дока и их нормализация.

use egui::Vec2;
use egui_mods_core::sanitize::{clamp_or, non_negative_or};
use egui_tabs::TabControlConfig;

/// Шаг клавиатурного сдвига разделителя, px
/// ([`DockConfig::keyboard_splitters`]).
pub(crate) const KEYBOARD_STEP: f32 = 10.0;

/// Точный шаг (с зажатым `Shift`), px ([`DockConfig::keyboard_splitters`]).
pub(crate) const KEYBOARD_FINE_STEP: f32 = 1.0;

/// Подписи пунктов меню вкладки и узлов AccessKit.
///
/// Поля публичны: меняйте нужные через `..Default::default()`. Структура
/// не `#[non_exhaustive]` ради этой идиомы — новые поля будут добавляться
/// **только** со значением по умолчанию, существующий код продолжит
/// собираться и вести себя так же.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockLabels {
    /// «Вынести в окно».
    pub float: String,
    /// «Вернуть в док» (у вкладки плавающего окна).
    pub dock: String,
    /// «Развернуть группу».
    pub maximize: String,
    /// «Восстановить раскладку».
    pub restore: String,
    /// «Закрыть».
    pub close: String,
    /// Разделитель сплита (AccessKit).
    pub splitter: String,
    /// Пустой док.
    pub empty: String,
}

impl Default for DockLabels {
    fn default() -> Self {
        Self {
            float: "Открепить в окно".to_owned(),
            dock: "Вернуть в док".to_owned(),
            maximize: "Развернуть".to_owned(),
            restore: "Восстановить".to_owned(),
            close: "Закрыть".to_owned(),
            splitter: "Разделитель".to_owned(),
            empty: "Нет панелей".to_owned(),
        }
    }
}

impl DockLabels {
    /// Английские подписи (по умолчанию — русские); свой язык —
    /// `DockLabels { close: "Schließen".into(), ..DockLabels::english() }`.
    #[must_use]
    pub fn english() -> Self {
        Self {
            float: "Move to window".to_owned(),
            dock: "Return to dock".to_owned(),
            maximize: "Maximize".to_owned(),
            restore: "Restore".to_owned(),
            close: "Close".to_owned(),
            splitter: "Splitter".to_owned(),
            empty: "No panels".to_owned(),
        }
    }
}

/// Настройки дока.
///
/// **Докинг, контекстное меню вкладки и разворот двойным кликом выключены
/// по умолчанию** ([`Self::docking_enabled`], [`Self::context_menu`] и
/// [`Self::maximize_on_double_click`] `= false`; все три включает
/// [`Self::docking`]): док рисует фиксированную раскладку — сплиты и группы вкладок; вкладки
/// переключаются, закрываются и переставляются внутри своей ленты,
/// разделители тянутся ([`Self::resizable_splits`]), но перетаскивания
/// панелей между группами, сплита, выноса в окно и возврата в док нет.
///
/// Поля публичны: меняйте нужные через `DockConfig { .., ..Default::default() }`.
/// Структура не `#[non_exhaustive]` ради этой идиомы — новые поля будут
/// добавляться **только** с отключённым по умолчанию поведением (opt-in),
/// поэтому существующий код собирается и ведёт себя прежде.
///
/// Числа проверяются каждый кадр (`egui_mods_core::sanitize`): NaN / ∞ —
/// значение по умолчанию, отрицательные — ноль. Паники от «плохой»
/// конфигурации нет.
#[derive(Clone, Debug, PartialEq)]
pub struct DockConfig {
    /// Глобальный флаг докинга. Панель может дополнительно запретить его
    /// себе ([`crate::DockPanel::allow_dock`]).
    pub docking_enabled: bool,
    /// Разделители сплитов тянутся мышью (и в режиме без докинга).
    pub resizable_splits: bool,
    /// Толщина разделителя, px.
    pub splitter_width: f32,
    /// Минимальный размер группы (вместе с лентой вкладок): разделитель не
    /// сжимает группу меньше, пока на это хватает места.
    pub min_group_size: Vec2,
    /// На сколько px курсор должен уйти за ленту вкладок, чтобы вкладка
    /// «оторвалась» и начался докинг (до этого — обычная перестановка).
    pub tear_off_distance: f32,
    /// Сторона кнопки цели сброса («компас» над группой и кнопки у краёв
    /// области), px.
    pub drop_target_size: f32,
    /// Доля места новой части при сбросе к краю всей области
    /// ([`crate::DockTarget::Root`]), `0.05..=0.95`.
    pub edge_drop_fraction: f32,
    /// Доля места новой части при сбросе сбоку от группы, `0.05..=0.95`.
    pub group_drop_fraction: f32,
    /// Размер нового плавающего окна.
    pub float_size: Vec2,
    /// Двойной клик по вкладке закреплённой группы разворачивает группу
    /// на всю область (повторный — восстанавливает). По умолчанию выключено
    /// (opt-in).
    pub maximize_on_double_click: bool,
    /// Отдать закрытие наружу: вместо удаления — событие
    /// [`crate::DockEvent::CloseRequested`], панель удаляет приложение.
    pub defer_close: bool,
    /// Контекстное меню вкладки (вынести / вернуть / развернуть / закрыть).
    /// По умолчанию выключено (opt-in). Без него не показываются и пункты
    /// [`crate::DockViewer::context_menu`].
    pub context_menu: bool,
    /// Доступность с клавиатуры (opt-in, по умолчанию `false`): разделители
    /// получают клавиатурный фокус (Tab) и двигаются стрелками на
    /// 10 px (`Shift` — на 1 px; для
    /// вертикального разделителя — `←`/`→`, для горизонтального — `↑`/`↓`),
    /// `Home` / `End` — к минимуму / максимуму с учётом
    /// [`Self::min_group_size`]. Каждое изменение доли даёт
    /// [`crate::DockEvents::layout_changed`] один раз. В AccessKit у
    /// разделителя появляется числовое значение (доля первой части, %).
    /// Требует [`Self::resizable_splits`]. Выключено — поведение прежнее,
    /// разделители не фокусируются.
    pub keyboard_splitters: bool,
    /// Настройки лент вкладок групп. `defer_close` ленты док включает
    /// всегда (закрытием управляет [`Self::defer_close`]).
    pub tabs: TabControlConfig,
    /// Подписи.
    pub labels: DockLabels,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            docking_enabled: false,
            resizable_splits: true,
            splitter_width: 4.0,
            min_group_size: Vec2::new(80.0, 60.0),
            tear_off_distance: 18.0,
            drop_target_size: 30.0,
            edge_drop_fraction: 0.25,
            group_drop_fraction: 0.5,
            float_size: Vec2::new(360.0, 260.0),
            maximize_on_double_click: false,
            defer_close: false,
            context_menu: false,
            keyboard_splitters: false,
            tabs: TabControlConfig {
                drag_reorder: true,
                ..TabControlConfig::default()
            },
            labels: DockLabels::default(),
        }
    }
}

impl DockConfig {
    /// Полный набор IDE: докинг, контекстное меню вкладки, разворот
    /// двойным кликом (остальное — по умолчанию).
    #[must_use]
    pub fn docking() -> Self {
        Self {
            docking_enabled: true,
            context_menu: true,
            maximize_on_double_click: true,
            ..Self::default()
        }
    }
}

/// Нормализованные числа конфигурации на кадр.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Metrics {
    pub splitter: f32,
    /// Толщина зоны захвата разделителя (не меньше 6 px).
    pub splitter_hit: f32,
    pub min_size: Vec2,
    pub tear_off: f32,
    pub target: f32,
    pub edge_frac: f32,
    pub group_frac: f32,
    pub float_size: Vec2,
}

impl Metrics {
    pub fn new(c: &DockConfig) -> Self {
        // Числовые defaults без построения labels и конфигурации вкладок.
        let splitter = clamp_or(c.splitter_width, 0.0, 64.0, 4.0);
        let min_size = Vec2::new(
            clamp_or(c.min_group_size.x, 0.0, 10_000.0, 80.0),
            clamp_or(c.min_group_size.y, 0.0, 10_000.0, 60.0),
        );
        let float_size = Vec2::new(
            clamp_or(c.float_size.x, 40.0, 10_000.0, 360.0),
            clamp_or(c.float_size.y, 40.0, 10_000.0, 260.0),
        );
        Self {
            splitter,
            splitter_hit: splitter.max(6.0),
            min_size,
            tear_off: non_negative_or(c.tear_off_distance, 18.0).min(10_000.0),
            target: clamp_or(c.drop_target_size, 8.0, 200.0, 30.0),
            edge_frac: clamp_or(c.edge_drop_fraction, 0.05, 0.95, 0.25),
            group_frac: clamp_or(c.group_drop_fraction, 0.05, 0.95, 0.5),
            float_size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_labels_have_no_russian() {
        let russian = |s: String| s.chars().any(|c| ('а'..='я').contains(&c));
        assert!(!russian(format!("{:?}", DockLabels::english())));
        assert!(
            russian(format!("{:?}", DockLabels::default())),
            "умолчание — русское"
        );
    }

    #[test]
    fn docking_is_off_by_default() {
        let d = DockConfig::default();
        assert!(!d.docking_enabled && !d.context_menu && !d.maximize_on_double_click);
        assert!(d.tabs.drag_reorder, "перестановка внутри ленты включена");
        let c = DockConfig::docking();
        assert!(c.docking_enabled && c.context_menu && c.maximize_on_double_click);
    }

    #[test]
    fn metrics_sanitize_bad_numbers() {
        let c = DockConfig {
            splitter_width: f32::NAN,
            min_group_size: Vec2::new(f32::INFINITY, -5.0),
            tear_off_distance: f32::NEG_INFINITY,
            drop_target_size: f32::NAN,
            edge_drop_fraction: 7.0,
            group_drop_fraction: f32::NAN,
            float_size: Vec2::new(f32::NAN, 1.0),
            ..DockConfig::default()
        };
        let m = Metrics::new(&c);
        let d = DockConfig::default();
        assert_eq!(m.splitter, d.splitter_width);
        assert_eq!(m.min_size, Vec2::new(d.min_group_size.x, 0.0));
        assert_eq!(m.tear_off, d.tear_off_distance);
        assert_eq!(m.target, d.drop_target_size);
        assert_eq!(m.edge_frac, 0.95);
        assert_eq!(m.group_frac, d.group_drop_fraction);
        assert_eq!(m.float_size, Vec2::new(d.float_size.x, 40.0));
        assert!(m.splitter_hit >= 6.0);
    }
}
