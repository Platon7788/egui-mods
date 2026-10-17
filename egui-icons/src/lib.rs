//! Значки Material Symbols Rounded (заполненный стиль) для egui.
//!
//! * [`icons`] — константы `ICON_*` для всех ~3700 значков шрифта (имена как
//!   у Google Fonts: `ICON_ADD`, `ICON_DELETE`, …); генерируются при сборке из
//!   таблицы кодов, лежащей рядом со шрифтом.
//! * [`install`] — шрифт ставится через egui 0.37 `FontProvider`: значки есть в
//!   семействе [`Icon::family`] и запасными в конце Proportional и Monospace.
//!   Провайдер живёт отдельно от `FontDefinitions`, поэтому полный
//!   `Context::set_fonts` значки не стирает и порядок установки шрифтов
//!   неважен.
//! * [`IconRole`] и [`IconTheme`] — цвет значка по смыслу действия (создать,
//!   изменить, откатить, удалить). Тему кладёт в контекст `egui-theme-kit`
//!   (фича `icons`) при применении пака; без неё значки рисуются цветом
//!   текста.
//!
//! ```
//! use egui_icons::icons::{ICON_ADD, ICON_DELETE};
//! let ctx = egui::Context::default();
//! egui_icons::install(&ctx);
//! # let mut out = ctx.run_ui(Default::default(), |ui| {
//! ui.label(ICON_ADD.rich_text().size(18.0));
//! let _ = egui_icons::icon_button(ui, ICON_DELETE);
//! # });
//! # out.textures_delta.clear();
//! ```

use std::sync::Arc;

use egui::epaint::text::{FontData, FontInsert, FontPriority, FontProvider, InsertFontFamily};
use egui::{Button, Color32, Context, FontFamily, Id, Response, RichText, Ui, Visuals, Widget};

/// Константы значков: `ICON_<ИМЯ>` из таблицы кодов Material Symbols.
pub mod icons {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}

/// Имя семейства, в котором шрифт значков — основной.
pub const FONT_FAMILY: &str = "egui-icons";

const FONT_NAME: &str = "egui-icons:material-symbols-rounded-filled";
const FONT: &[u8] = include_bytes!("../assets/MaterialSymbolsRounded_Filled-Regular.ttf");

/// Значок: кодовая точка шрифта Material Symbols.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Icon {
    /// Символ значка (одна кодовая точка из частной зоны Unicode).
    pub codepoint: &'static str,
}

impl Icon {
    /// Значок по символу шрифта; обычно — константы [`icons`].
    #[must_use]
    pub const fn new(codepoint: &'static str) -> Self {
        Self { codepoint }
    }

    /// Семейство, где шрифт значков стоит первым ([`FONT_FAMILY`]).
    #[must_use]
    pub fn family() -> FontFamily {
        FontFamily::Name(FONT_FAMILY.into())
    }

    /// Текст значка в его семействе: цвет и размер задаются поверх.
    #[must_use]
    pub fn rich_text(self) -> RichText {
        RichText::new(self.codepoint).family(Self::family())
    }

    /// Роль действия по таблице по умолчанию ([`IconRole::of`]).
    #[must_use]
    pub fn role(self) -> Option<IconRole> {
        IconRole::of(self)
    }

    /// Цвет по роли из темы контекста ([`IconTheme::install`]); `None` —
    /// нейтральный значок или темы нет.
    #[must_use]
    pub fn color(self, ctx: &Context) -> Option<Color32> {
        let role = self.role()?;
        IconTheme::get(ctx).map(|t| t.color(role))
    }
}

impl From<Icon> for RichText {
    fn from(icon: Icon) -> Self {
        icon.rich_text()
    }
}

impl From<Icon> for egui::WidgetText {
    fn from(icon: Icon) -> Self {
        icon.rich_text().into()
    }
}

impl From<Icon> for &'static str {
    fn from(icon: Icon) -> Self {
        icon.codepoint
    }
}

impl From<Icon> for String {
    fn from(icon: Icon) -> Self {
        icon.codepoint.to_owned()
    }
}

/// Шрифт значков как `FontInsert`: для собственного `FontDefinitions` или
/// `Context::add_font`. Обычно достаточно [`install`].
#[must_use]
pub fn font_insert() -> FontInsert {
    // Без вертикальной поправки: в своём семействе середина значка совпадает
    // с серединой строки в пределах полупикселя (tests/centering.rs; +0.05
    // из egui_material_icons опускал его на 2 px). В строке с другим текстовым
    // шрифтом поправку подбирают под его метрики (`tweak.y_offset_factor`).
    let data = FontData::from_static(FONT);
    FontInsert::new(
        FONT_NAME,
        data,
        vec![
            InsertFontFamily {
                family: Icon::family(),
                priority: FontPriority::Highest,
            },
            InsertFontFamily {
                family: FontFamily::Proportional,
                priority: FontPriority::Lowest,
            },
            InsertFontFamily {
                family: FontFamily::Monospace,
                priority: FontPriority::Lowest,
            },
        ],
    )
}

/// Подключить шрифт значков к `ctx`. Повторный вызов для того же контекста
/// ничего не делает. Шрифт встраивается в бинарь (≈1,5 МБ) и не копируется:
/// egui получает статический срез.
pub fn install(ctx: &Context) {
    let flag = Id::unique("egui-icons::installed");
    if ctx.data(|d| d.get_temp::<bool>(flag)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(flag, true));
    ctx.add_font_provider(Arc::new(IconsProvider));
    // Провайдер включается со следующего прохода: значки, нарисованные в
    // этом, — «тофу». Один кадр сверху, чтобы они не ждали ввода.
    ctx.request_repaint();
}

/// Отдаёт шрифт значков при сборке семейств: [`FONT_FAMILY`] — им одним,
/// Proportional и Monospace — в конец цепочки, после настроенных шрифтов.
struct IconsProvider;

impl FontProvider for IconsProvider {
    fn fonts_for_family(&self, family: &FontFamily) -> Vec<FontInsert> {
        let ours = match family {
            FontFamily::Proportional | FontFamily::Monospace => true,
            FontFamily::Name(name) => &**name == FONT_FAMILY,
        };
        if ours {
            vec![font_insert()]
        } else {
            Vec::new()
        }
    }
}

/// Кнопка-значок без рамки, кегль 18; цвет — по роли ([`Icon::color`]),
/// иначе цвет текста.
pub fn icon_button(ui: &mut Ui, icon: Icon) -> Response {
    let mut text = icon.rich_text().size(18.0);
    if let Some(color) = icon.color(ui.ctx()) {
        text = text.color(color);
    }
    Button::new(text).frame(false).ui(ui)
}

/// Смысл действия, обозначенного значком: один значок везде значит одно и то
/// же («+» — создание, корзина — удаление), поэтому цвет выводится из
/// значка, без разметки у каждой кнопки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconRole {
    /// Создание и подтверждение: добавить, применить, запустить.
    Create,
    /// Правка, переходы и вывод: изменить, связать, копировать, сохранить.
    Edit,
    /// Обратимые откаты: отменить, повторить, сбросить.
    Revert,
    /// Необратимое или удаляющее: удалить, снять привязку, остановить.
    Danger,
}

impl IconRole {
    /// Роль по таблице по умолчанию; `None` — нейтральный значок (закрыть,
    /// стрелки, настройки, фильтр).
    #[must_use]
    pub fn of(icon: Icon) -> Option<Self> {
        use icons::*;
        const CREATE: &[Icon] = &[
            ICON_ADD,
            ICON_CHECK,
            ICON_PLAY_ARROW,
            ICON_REPEAT,
            ICON_CALL_SPLIT,
        ];
        const EDIT: &[Icon] = &[
            ICON_SAVE,
            ICON_EDIT,
            ICON_LINK,
            ICON_TUNE,
            ICON_CONTENT_COPY,
            ICON_FILE_COPY,
            ICON_CONTENT_PASTE,
            ICON_UPLOAD_FILE,
            ICON_FILE_OPEN,
            ICON_HISTORY,
            ICON_COMPARE_ARROWS,
            ICON_BUILD,
            ICON_VISIBILITY,
        ];
        const REVERT: &[Icon] = &[ICON_UNDO, ICON_REDO, ICON_RESTART_ALT];
        const DANGER: &[Icon] = &[
            ICON_DELETE,
            ICON_DELETE_SWEEP,
            ICON_DELETE_FOREVER,
            ICON_LINK_OFF,
            ICON_STOP,
        ];
        [
            (CREATE, Self::Create),
            (EDIT, Self::Edit),
            (REVERT, Self::Revert),
            (DANGER, Self::Danger),
        ]
        .into_iter()
        .find_map(|(list, role)| list.contains(&icon).then_some(role))
    }
}

/// Цвета ролей значков.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconTheme {
    pub create: Color32,
    pub edit: Color32,
    pub revert: Color32,
    pub danger: Color32,
}

impl IconTheme {
    /// Из `Visuals` egui: правка — цвет ссылки, откат — предупреждение,
    /// удаление — ошибка, создание — зелёный под тёмную/светлую тему. Пакам
    /// тем — мост `egui_theme_kit::widgets::icon_theme` из палитры.
    #[must_use]
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            create: if v.dark_mode {
                Color32::from_rgb(0x6c, 0xc6, 0x6c)
            } else {
                Color32::from_rgb(0x2e, 0x7d, 0x32)
            },
            edit: v.hyperlink_color,
            revert: v.warn_fg_color,
            danger: v.error_fg_color,
        }
    }

    /// Цвет роли.
    #[must_use]
    pub fn color(&self, role: IconRole) -> Color32 {
        match role {
            IconRole::Create => self.create,
            IconRole::Edit => self.edit,
            IconRole::Revert => self.revert,
            IconRole::Danger => self.danger,
        }
    }

    /// Положить тему в контекст: [`Icon::color`] и [`icon_button`] читают её
    /// оттуда, виджетам не нужен доступ к теме.
    pub fn install(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }

    /// Тема контекста, если её положили ([`Self::install`]).
    #[must_use]
    pub fn get(ctx: &Context) -> Option<Self> {
        ctx.data(|d| d.get_temp(Self::id()))
    }

    fn id() -> Id {
        Id::unique("egui-icons::theme")
    }
}
