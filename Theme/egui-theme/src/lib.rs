//! # egui-theme
//!
//! Ядро тем `egui-custom-mods`: токены палитры и применение их к
//! `egui::Visuals`.
//!
//! Паки (Night Rider, Dark Outlet, Day Rider, …) публикуют константу
//! [`ThemePalette`], дескриптор [`ThemePack`], необязательные байты
//! фонового канваса и тонкую обёртку `apply(ctx)`.
//!
//! Производные цвета (заливка выделения, подсветка hover, читаемая ссылка)
//! считаются **здесь** — методами [`ThemePalette`], — чтобы `Visuals` и мосты
//! в темы виджетов (`egui-theme-kit`) брали их из одного источника.
//!
//! Контраст: текстовые токены паков держат ≥ 4.5:1 (WCAG 2.x, уровень AA)
//! на `ground`/`surface`/`well`; проверка — [`contrast_ratio`], тест
//! `tests/contrast.rs`.

mod semantic;

#[cfg(feature = "canvas")]
pub mod canvas;

#[cfg(feature = "canvas")]
pub use canvas::Canvas;

pub use semantic::{
    CATEGORICAL_MIN_CONTRAST, CATEGORICAL_MIN_DELTA_E, LogLevel, SemanticTokens, delta_e,
    derive_categorical, derive_special,
};

use egui::{Color32, CornerRadius, Stroke, Style, ThemePreference, Visuals};

/// RGBA8-токен палитры (альфа — не премультиплицированная).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba8(pub u8, pub u8, pub u8, pub u8);

impl Rgba8 {
    /// Непрозрачный цвет.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b, 255)
    }

    /// Тот же цвет с другой альфой.
    #[must_use]
    pub const fn alpha(self, a: u8) -> Self {
        Self(self.0, self.1, self.2, a)
    }

    #[must_use]
    pub fn to_color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.0, self.1, self.2, self.3)
    }

    /// Линейная интерполяция по каналам в гамма-пространстве sRGB
    /// (`t` — доля `other`, зажимается в `0..=1`). Альфа интерполируется
    /// так же.
    #[must_use]
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let f = |a: u8, b: u8| (f32::from(a) * (1.0 - t) + f32::from(b) * t).round() as u8;
        Self(
            f(self.0, other.0),
            f(self.1, other.1),
            f(self.2, other.2),
            f(self.3, other.3),
        )
    }

    /// Наложить `self` (с его альфой) на непрозрачный `bg` — «source over»
    /// в гамма-пространстве, как смешивает egui. Результат непрозрачен.
    #[must_use]
    pub fn over(self, bg: Self) -> Self {
        let t = f32::from(self.3) / 255.0;
        Self::rgb(bg.0, bg.1, bg.2).lerp(self.alpha(255), t)
    }

    /// Относительная яркость по WCAG 2.x (альфа игнорируется; для
    /// полупрозрачного цвета сначала [`Self::over`]).
    #[must_use]
    pub fn relative_luminance(self) -> f32 {
        fn lin(c: u8) -> f32 {
            let c = f32::from(c) / 255.0;
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }
}

/// Контраст двух непрозрачных цветов по WCAG 2.x: `1.0..=21.0`.
///
/// Пороги: 4.5 — обычный текст (AA), 3.0 — крупный текст и нетекстовые
/// элементы интерфейса.
#[must_use]
pub fn contrast_ratio(a: Rgba8, b: Rgba8) -> f32 {
    let (la, lb) = (a.relative_luminance(), b.relative_luminance());
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Смешать два токена (`t` — доля второго) в непрозрачный `Color32`.
///
/// Единственная реализация на все темы: `Visuals`, мосты `egui-theme-kit`.
#[must_use]
pub fn mix(a: Rgba8, b: Rgba8, t: f32) -> Color32 {
    let c = a.lerp(b, t);
    Color32::from_rgb(c.0, c.1, c.2)
}

/// Ближайший к `fg` цвет, читаемый на **каждом** из фонов `bgs` с
/// контрастом не ниже `min_ratio`.
///
/// `fg` сдвигается к белому или чёрному (что даёт больший запас на худшем
/// фоне) шагами по 1/64 — тон сохраняется, насколько это возможно. Если
/// порог недостижим, возвращается сам полюс. Результат непрозрачен.
#[must_use]
pub fn readable_on(fg: Rgba8, bgs: &[Rgba8], min_ratio: f32) -> Rgba8 {
    let worst = |c: Rgba8| {
        bgs.iter()
            .map(|&bg| contrast_ratio(c, bg))
            .fold(f32::INFINITY, f32::min)
    };
    let fg = fg.alpha(255);
    let white = Rgba8::rgb(255, 255, 255);
    let black = Rgba8::rgb(0, 0, 0);
    let pole = if worst(white) >= worst(black) {
        white
    } else {
        black
    };
    (0..=64)
        .map(|i| fg.lerp(pole, i as f32 / 64.0))
        .find(|&c| worst(c) >= min_ratio)
        .unwrap_or(pole)
}

/// Семантическая палитра хрома egui-приложения (тёмная или светлая).
///
/// Текстовые токены (`ink`, `ink_dim`, `muted`, `warn`, `danger`) — это
/// цвета **текста**: паки держат их ≥ 4.5:1 на `ground`, `surface` и `well`.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    /// Самая глубокая заливка: окна, панели.
    pub ground: Rgba8,
    /// Приподнятые панели, карточки, сайдбары; фон виджетов в покое.
    pub surface: Rgba8,
    /// Утопленные поля (ввод, комбобокс, список).
    pub well: Rgba8,
    /// Тонкие границы и разделители.
    pub hair: Rgba8,
    /// Основной текст.
    pub ink: Rgba8,
    /// Вторичный текст (подписи интерактивных виджетов в покое).
    pub ink_dim: Rgba8,
    /// Приглушённый текст (`ui.weak`, подсказки полей, адреса). Это текст,
    /// а не декор: ≥ 4.5:1, но тусклее `ink_dim`.
    pub muted: Rgba8,
    /// Акцент: прогресс, выделение, активный хром. Как текст напрямую не
    /// используется — ссылки берут [`ThemePalette::link`].
    pub accent: Rgba8,
    /// Текст на выделении (`Visuals::selection.stroke`): egui красит им
    /// выделенный текст и выбранные `selectable_label`, а ещё рамку поля
    /// ввода в фокусе. Должен читаться на [`ThemePalette::selection_fill`]
    /// поверх `ground`/`surface`/`well`.
    pub selection_ink: Rgba8,
    /// Заливка основного действия (CTA). В `Visuals` слота нет — токен для
    /// потребителя и мостов.
    pub cta: Rgba8,
    /// Текст на `cta` (≥ 4.5:1).
    pub cta_ink: Rgba8,
    /// «Успех». В `Visuals` слота нет — используют мосты (`graph` — вход,
    /// `tabs` — точка активной вкладки) и потребитель.
    pub ok: Rgba8,
    /// Предупреждение (`Visuals::warn_fg_color`), текст.
    pub warn: Rgba8,
    /// Ошибка (`Visuals::error_fg_color`), текст.
    pub danger: Rgba8,
    /// Радиус скругления виджетов (точки egui).
    pub corner: f32,
    /// `true` — тёмная тема, иначе светлая.
    pub is_dark: bool,
}

impl ThemePalette {
    /// Альфа заливки выделения поверх фона.
    #[must_use]
    pub fn selection_alpha(&self) -> u8 {
        if self.is_dark { 70 } else { 60 }
    }

    /// Полупрозрачная заливка выделения из акцента — для `Visuals` и для
    /// строк таблиц/листингов в мостах.
    #[must_use]
    pub fn selection_fill(&self) -> Color32 {
        self.accent.alpha(self.selection_alpha()).to_color32()
    }

    /// Доля акцента в подсветке hover.
    #[must_use]
    pub fn hover_mix(&self) -> f32 {
        if self.is_dark { 0.12 } else { 0.08 }
    }

    /// Доля акцента в заливке нажатого виджета.
    #[must_use]
    pub fn active_mix(&self) -> f32 {
        if self.is_dark { 0.22 } else { 0.14 }
    }

    /// Непрозрачная заливка виджета под курсором: `surface` с долей акцента.
    #[must_use]
    pub fn hover_fill(&self) -> Color32 {
        mix(self.surface, self.accent, self.hover_mix())
    }

    /// Полупрозрачная подсветка hover для строк и ячеек (кладётся поверх
    /// их собственного фона). На `surface` даёт [`Self::hover_fill`] (с точностью
    /// до округления альфы): акцент с альфой `hover_mix` — это и есть смешение.
    #[must_use]
    pub fn hover_overlay(&self) -> Color32 {
        let a = (self.hover_mix() * 255.0).round() as u8;
        self.accent.alpha(a).to_color32()
    }

    /// Непрозрачная заливка нажатого виджета.
    #[must_use]
    pub fn active_fill(&self) -> Color32 {
        mix(self.surface, self.accent, self.active_mix())
    }

    /// Заливка виджета под курсором: `surface`, сдвинутая на 6 % к
    /// светлому полюсу (белому в тёмных паках, чёрному в светлых). Без
    /// примеси акцента — hover читается светлотой, а не синевой.
    #[must_use]
    pub fn widget_hover_fill(&self) -> Color32 {
        let pole = if self.is_dark { WHITE } else { BLACK };
        mix(self.surface, pole, 0.06)
    }

    /// Заливка нажатого виджета: `surface`, сдвинутая на 12 % к чёрному
    /// (темнее покоя и hover в любом паке).
    #[must_use]
    pub fn widget_pressed_fill(&self) -> Color32 {
        mix(self.surface, BLACK, 0.12)
    }

    /// Рамка виджета в покое: `hair`, сдвинутый до 3:1 на `ground`,
    /// `surface` и `well` (WCAG 1.4.11) — кнопка видна без hover.
    #[must_use]
    pub fn outline(&self) -> Rgba8 {
        readable_on(self.hair, &[self.ground, self.surface, self.well], 3.0)
    }

    /// Заливка под акцентный контент (текст, галочки, полосы прогресса):
    /// `cta`, если на нём `cta_ink` держит 4.5:1; иначе `accent`, сдвинутый
    /// к чёрному ровно до 4.5:1 с белым. `accent` остаётся для линий,
    /// колец, кареток и тинта выделения — он ярче и читается на фонах, но
    /// под текстом на нём не хватает контраста.
    #[must_use]
    pub fn accent_fill(&self) -> Rgba8 {
        if self.cta_is_text_safe() {
            self.cta
        } else {
            shade_until(self.accent, WHITE, 4.5)
        }
    }

    /// Чернила на [`Self::accent_fill`]: `cta_ink` для `cta`, иначе белый.
    #[must_use]
    pub fn on_accent(&self) -> Rgba8 {
        if self.cta_is_text_safe() {
            self.cta_ink
        } else {
            WHITE
        }
    }

    fn cta_is_text_safe(&self) -> bool {
        contrast_ratio(self.cta_ink, self.cta) >= 4.5
    }

    /// Заливка статуса под текст: цвет статуса (он подобран как текст на
    /// тёмном фоне, поэтому как заливка слишком светел), сдвинутый к
    /// чёрному, пока [`Self::on_status`] не наберёт 4.5:1.
    #[must_use]
    pub fn status_fill(&self, status: Status) -> Rgba8 {
        let base = match status {
            Status::Ok => self.ok,
            Status::Warn => self.warn,
            Status::Danger => self.danger,
        };
        self.solid_fill(base)
    }

    /// Произвольный цвет `base`, сдвинутый к чёрному (к белому для тёмных
    /// чернил), пока [`Self::on_status`] не наберёт на нём 4.5:1 — заливка
    /// под текст для своих цветов (например «вопрос» модалки).
    #[must_use]
    pub fn solid_fill(&self, base: Rgba8) -> Rgba8 {
        shade_until(base, self.on_status(), 4.5)
    }

    /// Чернила на [`Self::status_fill`] — те же, что на акцентной заливке.
    #[must_use]
    pub fn on_status(&self) -> Rgba8 {
        self.on_accent()
    }

    /// Цвет акцентного текста (ссылки, подпись виджета под курсором и при
    /// нажатии): акцент, сдвинутый до 4.5:1 на `ground`, `surface`, `well`
    /// и на заливки hover/нажатия ([`Self::widget_hover_fill`],
    /// [`Self::widget_pressed_fill`]) ([`readable_on`]). Акцент хорош для
    /// заливок и линий, но как текст на фонах паков не дотягивает до AA.
    #[must_use]
    pub fn link(&self) -> Rgba8 {
        let opq = |c: Color32| Rgba8::rgb(c.r(), c.g(), c.b());
        readable_on(
            self.accent,
            &[
                self.ground,
                self.surface,
                self.well,
                opq(self.widget_hover_fill()),
                opq(self.widget_pressed_fill()),
            ],
            4.5,
        )
    }
}

/// Вид статуса для [`ThemePalette::status_fill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Успех ([`ThemePalette::ok`]).
    Ok,
    /// Предупреждение ([`ThemePalette::warn`]).
    Warn,
    /// Ошибка ([`ThemePalette::danger`]).
    Danger,
}

const WHITE: Rgba8 = Rgba8::rgb(255, 255, 255);
const BLACK: Rgba8 = Rgba8::rgb(0, 0, 0);

/// Сдвигает `base` от `ink` (к чёрному под светлыми чернилами, к белому под
/// тёмными) шагами по 1/64, пока контраст с `ink` не достигнет `min`.
/// Недостижимый порог — полюс.
fn shade_until(base: Rgba8, ink: Rgba8, min: f32) -> Rgba8 {
    let pole = if ink.relative_luminance() >= 0.18 {
        BLACK
    } else {
        WHITE
    };
    let base = base.alpha(255);
    (0..=64)
        .map(|i| base.lerp(pole, i as f32 / 64.0))
        .find(|&c| contrast_ratio(ink, c) >= min)
        .unwrap_or(pole)
}

/// Именованный пак: палитра и необязательный тайловый фон.
///
/// Каждый крейт-пак публикует `pub static PACK: ThemePack`, так что хост
/// хранит `&'static ThemePack` в настройках, показывает паки в списке и
/// переключает их в рантайме без `match` по крейтам.
#[derive(Debug, Clone, Copy)]
pub struct ThemePack {
    /// Стабильный идентификатор для настроек (`"night-rider"`).
    pub id: &'static str,
    /// Отображаемое имя (`"Night Rider"`).
    pub name: &'static str,
    pub palette: ThemePalette,
    /// Тайловый PNG-фон, если пак его поставляет (фича `canvas` пака).
    pub canvas_png: Option<&'static [u8]>,
}

/// Паки сравниваются по [`ThemePack::id`]: это сравнение идентичности, а не
/// палитры (в ней есть `f32`).
impl PartialEq for ThemePack {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ThemePack {}

impl std::hash::Hash for ThemePack {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl ThemePack {
    /// Применить палитру пака к контексту (см. [`apply`]).
    pub fn apply(&self, ctx: &egui::Context) {
        apply(ctx, &self.palette);
    }

    /// Собрать `Visuals`, не трогая контекст.
    #[must_use]
    pub fn visuals(&self) -> Visuals {
        visuals(&self.palette)
    }

    /// Собрать готовый `Style` пака (см. [`style`]), не трогая контекст.
    #[must_use]
    pub fn style(&self) -> Style {
        style(&self.palette)
    }

    #[must_use]
    pub fn is_dark(&self) -> bool {
        self.palette.is_dark
    }
}

/// Применить палитру к контексту: предпочтение темы + `Visuals`.
///
/// Меняется **только** `Style::visuals` (в тёмном и светлом стилях) —
/// шрифты, отступы и настройки взаимодействия потребителя сохраняются.
/// Плотные отступы паков — отдельно, [`compact_spacing`]. Хосту со своим
/// `Style` удобнее [`style`] / [`style_onto`].
pub fn apply(ctx: &egui::Context, t: &ThemePalette) {
    let v = visuals(t);
    ctx.set_theme(preference(t));
    ctx.all_styles_mut(|s| s.visuals = v.clone());
}

/// Предпочтение темы egui под палитру (`Dark` / `Light`) — то, что ставит
/// [`apply`].
#[must_use]
pub fn preference(t: &ThemePalette) -> ThemePreference {
    if t.is_dark {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    }
}

/// Готовый [`Style`] палитры: `Style::default()` с [`visuals`] палитры.
///
/// Вся раскладка темы — заливки, радиусы, обводки и цвет текста виджетов
/// по состояниям, окна, меню, выделение — живёт в `Style::visuals`;
/// отступы, шрифты и взаимодействие остаются по умолчанию egui. Хост
/// берёт готовый стиль и накладывает свои правки, не повторяя раскладку:
///
/// ```
/// # let ctx = egui::Context::default();
/// # let palette = &egui_theme_slate_rider::PALETTE;
/// let mut style = egui_theme::style(palette);
/// // `Visuals::text_options` — часть visuals: правки visuals — после `style`.
/// style.visuals.text_options.subpixel_binning = false;
/// style.interaction.tooltip_delay = 0.3;
/// style.spacing.item_spacing = egui::vec2(6.0, 6.0);
/// ctx.set_theme(egui_theme::preference(palette));
/// ctx.all_styles_mut(|s| *s = style.clone());
/// ```
///
/// Так применённый стиль совпадает с [`apply`] на контексте со стилем по
/// умолчанию (тест `style_matches_apply_on_default_context`). Чтобы
/// сохранить уже настроенный стиль хоста — [`style_onto`].
#[must_use]
pub fn style(t: &ThemePalette) -> Style {
    let mut s = Style::default();
    style_onto(&mut s, t);
    s
}

/// Наложить палитру на существующий стиль: меняется только
/// `Style::visuals` — ровно то, что [`apply`] делает с каждым стилем
/// контекста.
pub fn style_onto(style: &mut Style, t: &ThemePalette) {
    style.visuals = visuals(t);
}

/// Плотные отступы, под которые рисовались паки (раньше их ставил
/// [`apply`], затирая стиль потребителя). Вызывайте явно:
///
/// ```
/// # let ctx = egui::Context::default();
/// ctx.all_styles_mut(egui_theme::compact_spacing);
/// ```
pub fn compact_spacing(style: &mut Style) {
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(8);
    style.interaction.tooltip_delay = 0.3;
}

/// Собрать [`Visuals`] из палитры (контекст не меняется).
#[must_use]
pub fn visuals(t: &ThemePalette) -> Visuals {
    let mut v = if t.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let ground = t.ground.to_color32();
    let surface = t.surface.to_color32();
    let well = t.well.to_color32();
    let hair = t.hair.to_color32();
    let ink = t.ink.to_color32();
    let ink_dim = t.ink_dim.to_color32();
    let muted = t.muted.to_color32();
    let accent = t.accent.to_color32();
    // NaN не протекает: `clamp` NaN → NaN, `as u8` NaN → 0.
    let radius = CornerRadius::same(t.corner.round().clamp(0.0, 8.0) as u8);

    v.dark_mode = t.is_dark;
    // Без глобального `override_text_color`: он сплющил бы текст во всех
    // состояниях (hover/active/disabled одинаковы) и перекрыл бы `fg_stroke`
    // по состояниям ниже. Обычный текст — из `noninteractive`, «слабый» —
    // из `weak_text_color`.
    v.override_text_color = None;
    v.weak_text_color = Some(muted);
    v.panel_fill = ground;
    v.window_fill = ground;
    v.window_stroke = Stroke::new(1.0, hair);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;
    v.extreme_bg_color = well;
    v.faint_bg_color = surface;
    v.code_bg_color = well;
    v.hyperlink_color = t.link().to_color32();
    v.warn_fg_color = t.warn.to_color32();
    v.error_fg_color = t.danger.to_color32();
    v.selection.bg_fill = t.selection_fill();
    // `selection.stroke` — это цвет текста на выделении (и рамка поля в
    // фокусе), а не акцентная линия: акцент на полупрозрачном акценте
    // давал контраст ~2:1.
    v.selection.stroke = Stroke::new(1.0, t.selection_ink.to_color32());

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
        w.expansion = 0.0;
        w.fg_stroke = Stroke::new(1.0, ink);
        w.bg_fill = surface;
        w.weak_bg_fill = surface;
        w.bg_stroke = Stroke::new(1.0, hair);
    }

    // Обычные подписи и текст панелей.
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, ink);
    // Интерактивные в покое чуть тусклее, hover/active — полный ink.
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, ink_dim);
    v.widgets.open.fg_stroke = Stroke::new(1.0, ink);
    // Правило состояний: покой — собственная заливка и видимая рамка (3:1);
    // hover — заливка чуть к светлому полюсу, текст — читаемый акцент
    // (`link`) и рамка акцента 1 px; нажатие — заливка темнее. Заливки
    // акцентом нет, `expansion` нулевой: ничто не выходит за свой rect.
    let link = t.link().to_color32();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.outline().to_color32());
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, link);
    // Нажатие — яркий `ink`, не акцент: в egui `strong_text_color()` = текст
    // нажатого виджета, иначе весь `ui.strong(..)` стал бы акцентным.
    v.widgets.active.fg_stroke = Stroke::new(1.0, ink);
    v.widgets.hovered.bg_fill = t.widget_hover_fill();
    v.widgets.hovered.weak_bg_fill = t.widget_hover_fill();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.active.bg_fill = t.widget_pressed_fill();
    v.widgets.active.weak_bg_fill = t.widget_pressed_fill();
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.open.bg_stroke = Stroke::new(1.0, accent);

    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(is_dark: bool) -> ThemePalette {
        ThemePalette {
            ground: Rgba8::rgb(0, 0, 0),
            surface: Rgba8::rgb(0, 0, 0),
            well: Rgba8::rgb(0, 0, 0),
            hair: Rgba8::rgb(0, 0, 0),
            ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
            ink_dim: Rgba8::rgb(0xAA, 0xAA, 0xAA),
            muted: Rgba8::rgb(0x66, 0x66, 0x66),
            accent: Rgba8::rgb(0, 0, 0xFF),
            selection_ink: Rgba8::rgb(0xEE, 0xEE, 0xFF),
            cta: Rgba8::rgb(0, 0, 0xFF),
            cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
            ok: Rgba8::rgb(0, 0xFF, 0),
            warn: Rgba8::rgb(0xFF, 0xFF, 0),
            danger: Rgba8::rgb(0xFF, 0, 0),
            corner: 2.0,
            is_dark,
        }
    }

    #[test]
    fn ink_tokens_wired_into_widget_states() {
        let t = sample(true);
        let v = visuals(&t);
        // Обычный текст панелей — ink, покой интерактивных — ink_dim,
        // приглушённый (`ui.weak`) — muted.
        assert_eq!(v.widgets.noninteractive.fg_stroke.color, t.ink.to_color32());
        assert_eq!(v.widgets.inactive.fg_stroke.color, t.ink_dim.to_color32());
        assert_eq!(v.weak_text_color, Some(t.muted.to_color32()));
    }

    #[test]
    fn selection_text_uses_selection_ink() {
        let t = sample(true);
        let v = visuals(&t);
        assert_eq!(v.selection.stroke.color, t.selection_ink.to_color32());
        assert_eq!(v.selection.bg_fill, t.selection_fill());
    }

    #[test]
    fn packs_compare_by_id() {
        let a = ThemePack {
            id: "x",
            name: "X",
            palette: sample(true),
            canvas_png: None,
        };
        let b = ThemePack {
            name: "другое имя",
            palette: sample(false),
            ..a
        };
        assert_eq!(a, b, "идентичность пака — это id");
        let c = ThemePack { id: "y", ..a };
        assert_ne!(a, c);
    }

    #[test]
    fn text_colors_react_to_widget_state() {
        let t = sample(true);
        let v = visuals(&t);
        // Нет глобального override: иначе текст одинаков во всех состояниях.
        assert!(v.override_text_color.is_none());
        assert_eq!(v.text_color(), t.ink.to_color32(), "обычный текст — ink");
        assert_eq!(v.weak_text_color(), t.muted.to_color32(), "weak — muted");
        assert_eq!(v.widgets.inactive.text_color(), t.ink_dim.to_color32());
        assert_eq!(v.widgets.hovered.text_color(), t.link().to_color32());
        // `strong_text_color` = текст нажатого виджета (у egui так) = ink:
        // `ui.strong(..)` не должен становиться акцентным.
        assert_eq!(v.strong_text_color(), t.ink.to_color32());
        assert_ne!(
            v.widgets.inactive.text_color(),
            v.widgets.hovered.text_color(),
            "hover должен отличаться от покоя"
        );
    }

    #[test]
    fn light_mode_flag() {
        let v = visuals(&sample(false));
        assert!(!v.dark_mode);
    }

    #[test]
    fn apply_keeps_consumer_style() {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = egui::vec2(21.0, 13.0);
            s.interaction.tooltip_delay = 1.5;
            s.override_text_style = Some(egui::TextStyle::Monospace);
        });
        apply(&ctx, &sample(true));
        ctx.all_styles_mut(|s| {
            assert_eq!(s.spacing.item_spacing, egui::vec2(21.0, 13.0));
            assert_eq!(s.interaction.tooltip_delay, 1.5);
            assert_eq!(s.override_text_style, Some(egui::TextStyle::Monospace));
            assert_eq!(s.visuals.panel_fill, Color32::BLACK, "visuals применены");
        });
    }

    #[test]
    fn style_matches_apply_on_default_context() {
        for dark in [true, false] {
            let t = sample(dark);
            let applied = egui::Context::default();
            apply(&applied, &t);
            let manual = egui::Context::default();
            manual.set_theme(preference(&t));
            let s = style(&t);
            manual.all_styles_mut(|m| *m = s.clone());
            assert_eq!(applied.theme(), manual.theme());
            for theme in [egui::Theme::Dark, egui::Theme::Light] {
                // `Style: PartialEq` сравнивает `number_formatter` (замыкание
                // в `Arc`) по указателю — два `Style::default()` не равны.
                // Поэтому — по всем полям через Debug, visuals — напрямую.
                let (a, m) = (applied.style_of(theme), manual.style_of(theme));
                assert_eq!(a.visuals, m.visuals, "{theme:?}, dark = {dark}");
                assert_eq!(
                    format!("{a:?}"),
                    format!("{m:?}"),
                    "{theme:?}, dark = {dark}"
                );
            }
            assert_eq!(s.visuals, visuals(&t));
        }
    }

    #[test]
    fn style_onto_keeps_host_settings() {
        let t = sample(true);
        let mut s = Style::default();
        s.spacing.item_spacing = egui::vec2(6.0, 6.0);
        s.interaction.tooltip_delay = 0.3;
        style_onto(&mut s, &t);
        assert_eq!(s.spacing.item_spacing, egui::vec2(6.0, 6.0));
        assert_eq!(s.interaction.tooltip_delay, 0.3);
        assert_eq!(s.visuals, visuals(&t));
        // Раскладка радиусов и обводок — из палитры.
        let r = CornerRadius::same(2);
        assert_eq!(s.visuals.widgets.inactive.corner_radius, r);
        assert_eq!(s.visuals.window_corner_radius, r);
        assert_eq!(
            s.visuals.widgets.inactive.bg_stroke.color,
            t.outline().to_color32()
        );
    }

    #[test]
    fn wcag_reference_values() {
        let white = Rgba8::rgb(255, 255, 255);
        let black = Rgba8::rgb(0, 0, 0);
        assert!((contrast_ratio(white, black) - 21.0).abs() < 1e-3);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-6);
        // Эталон: #767676 на белом — 4.54:1.
        let gray = Rgba8::rgb(0x76, 0x76, 0x76);
        assert!((contrast_ratio(gray, white) - 4.54).abs() < 0.01);
        assert_eq!(contrast_ratio(gray, white), contrast_ratio(white, gray));
    }

    #[test]
    fn over_and_mix_agree() {
        // Акцент с альфой `hover_mix` поверх surface — это ровно hover_fill.
        let t = sample(true);
        let a = (t.hover_mix() * 255.0).round() as u8;
        let composed = t.accent.alpha(a).over(t.surface);
        let direct = t.hover_fill();
        assert!((i16::from(composed.2) - i16::from(direct.b())).abs() <= 1);
        assert_eq!(Rgba8::rgb(10, 20, 30).over(Rgba8::rgb(0, 0, 0)).3, 255);
    }

    #[test]
    fn readable_on_reaches_threshold_or_pole() {
        let bg = Rgba8::rgb(0x30, 0x30, 0x30);
        let c = readable_on(Rgba8::rgb(0x47, 0x6B, 0xA2), &[bg], 4.5);
        assert!(contrast_ratio(c, bg) >= 4.5);
        // Уже читаемый цвет не трогаем.
        let ink = Rgba8::rgb(0xF0, 0xF0, 0xF0);
        assert_eq!(readable_on(ink, &[bg], 4.5), ink);
        // Недостижимый порог — полюс.
        assert_eq!(readable_on(ink, &[bg], 99.0), Rgba8::rgb(255, 255, 255));
        // Пустой список фонов — любой цвет читаем.
        assert_eq!(readable_on(ink, &[], 4.5), ink);
    }

    #[test]
    fn mix_is_clamped_and_nan_safe() {
        let a = Rgba8::rgb(0, 0, 0);
        let b = Rgba8::rgb(200, 100, 50);
        assert_eq!(mix(a, b, 2.0), Color32::from_rgb(200, 100, 50));
        assert_eq!(mix(a, b, -1.0), Color32::BLACK);
        assert_eq!(mix(a, b, f32::NAN), Color32::BLACK);
    }
}
