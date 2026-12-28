//! Мосты «палитра → тема виджета».
//!
//! Принцип: **палитра управляет хромом** (фон, текст, линии, выделение,
//! акцент), **пресет крейта — семантикой** (цвета токенов листинга, категорий
//! байтов, рёбер графа). Поэтому мосты крейтов с пресетами (hex, code-editor,
//! listing, graph, prof) берут за основу `*Theme::dark()`/`light()` по
//! `palette.is_dark`, остальные — `*Theme::default()`, и переопределяют только
//! структурные цвета — смысловые остаются согласованными между собой.
//!
//! Мосты живут здесь, а не в виджетных крейтах, чтобы те ничего не знали о
//! темах; из-за orphan rule это свободные функции, а не `impl From`.
//!
//! Производные цвета — выделение ([`ThemePalette::selection_fill`](egui_theme::ThemePalette::selection_fill)),
//! подсветка hover ([`ThemePalette::hover_overlay`](egui_theme::ThemePalette::hover_overlay)), смешение
//! ([`egui_theme::mix`]) — берутся из ядра, как и в `egui::Visuals`
//! ([`egui_theme::visuals`]): один источник на все виджеты.
//!
//! Текст: основной — `ink`, вторичный (заголовки колонок, подписи) —
//! `ink_dim`, приглушённый (адреса, байты) — `muted`; все три держат
//! ≥ 4.5:1 на фонах паков.

use egui_theme::ThemePalette;

/// Цвета разделителя: покой, наведение, активный жест. Доступны без `dock`.
/// Покой поднят до 3:1 на ground/surface/well, если палитра позволяет порог.
#[must_use]
pub fn splitter_colors(p: &ThemePalette) -> [egui::Color32; 3] {
    let rest = egui_theme::readable_on(p.hair, &[p.ground, p.surface, p.well], 3.0);
    [
        rest.to_color32(),
        egui_theme::mix(rest, p.accent, 0.5),
        p.accent.to_color32(),
    ]
}

/// Цвет с заданной альфой.
#[cfg(any(
    feature = "hex",
    feature = "graph",
    feature = "vtable",
    feature = "window",
    feature = "dock"
))]
#[inline]
fn a(c: egui_theme::Rgba8, alpha: u8) -> egui::Color32 {
    c.alpha(alpha).to_color32()
}

#[cfg(feature = "hex")]
/// Тема `egui-hex` из палитры.
#[must_use]
pub fn hex_theme(p: &ThemePalette) -> egui_hex::HexTheme {
    let mut t = if p.is_dark {
        egui_hex::HexTheme::dark()
    } else {
        egui_hex::HexTheme::light()
    };
    t.bg = p.ground.to_color32();
    t.fg = p.ink.to_color32();
    t.fg_dim = p.ink_dim.to_color32();
    t.hair = p.hair.to_color32();
    t.accent = p.accent.to_color32();
    t.header_bg = p.surface.to_color32();
    t.header_fg = p.muted.to_color32();
    t.addr = p.muted.to_color32();
    t.selection = p.selection_fill();
    t.selection_outline = a(p.accent, 200);
    // Курсор — заливка под цифры: `accent_fill` (на нём читается
    // `on_accent`), а не яркий `accent`, под которым текст темнел до чёрного.
    t.cursor = a(p.accent_fill(), 150);
    // Цифры под курсором — чернила, читаемые на заливке, сложенной с фоном
    // (полупрозрачный курсор в светлом паке светлее `accent_fill`).
    let under = p.accent_fill().alpha(150).over(p.ground);
    t.cursor_text = [p.on_accent(), p.ink, p.ground]
        .into_iter()
        .max_by(|&x, &y| {
            egui_theme::contrast_ratio(x, under).total_cmp(&egui_theme::contrast_ratio(y, under))
        })
        .unwrap_or(p.on_accent())
        .to_color32();
    t.cursor_inactive = a(p.accent, 60);
    t.hover = p.hover_overlay();
    t.text = p.ink.to_color32();
    t.overlay = overlay_skin(p);
    t.overview_bg = p.well.to_color32();
    t.patched = p.warn.to_color32();
    t.hole = p.danger.to_color32();
    t.bookmark = p.warn.to_color32();
    // Связанный диапазон (синхронизация с листингом) — мягкая подложка
    // «ok»-тона, как в пресетах крейта; не спорит с выделением (accent).
    t.linked = a(p.ok, if p.is_dark { 50 } else { 45 });
    t
}

#[cfg(feature = "code-editor")]
/// Тема редактора из палитры; семантика синтаксиса остаётся в пресете.
#[must_use]
pub fn code_editor_theme(p: &ThemePalette) -> code_editor::EditorTheme {
    let mut t = if p.is_dark {
        code_editor::EditorTheme::dark()
    } else {
        code_editor::EditorTheme::light()
    };
    t.background = p.ground.to_color32();
    t.gutter_background = p.well.to_color32();
    t.gutter_text = p.ink_dim.to_color32();
    t.border = p.hair.to_color32();
    t.selection = p.selection_fill();
    t.cursor = p.accent.to_color32();
    t.syntax.plain = p.ink.to_color32();
    t.error = p.danger.to_color32();
    t.warning = p.warn.to_color32();
    t.breakpoint = p.danger.to_color32();
    t.overlay = overlay_skin(p);
    // Подложки слоёв — полупрозрачный акцент (вхождения), чернила (строка
    // каретки) и warn (поиск): текст под ними сохраняет контраст, см. тест.
    let occurrence = p.accent.alpha(if p.is_dark { 48 } else { 40 });
    let current_line = p.ink.alpha(if p.is_dark { 12 } else { 8 });
    let search_match = p.warn.alpha(if p.is_dark { 65 } else { 60 });
    t.occurrence = occurrence.to_color32();
    t.current_line = current_line.to_color32();
    t.search_match = search_match.to_color32();
    // Классы токенов остаются оттенками пресета (семантика синтаксиса), но
    // подтянуты до 4.5:1 на фоне и на подложках вхождений и строки каретки
    // (поиск — только `plain`, ниже; иначе тёплая подложка искажает тона) — иначе на фоне
    // пака (особенно светлом) часть классов не читается. `dim` — приглушённый
    // текст пака (≥ 3:1), не обязан быть читаемым как основной.
    let opq = |c: egui::Color32| egui_theme::Rgba8::rgb(c.r(), c.g(), c.b());
    let bgs = [
        p.ground,
        occurrence.over(p.ground),
        current_line.over(p.ground),
    ];
    let s = &mut t.syntax;
    for c in [
        &mut s.keyword,
        &mut s.type_name,
        &mut s.string,
        &mut s.number,
        &mut s.comment,
        &mut s.attribute,
        &mut s.operator,
        &mut s.punctuation,
        &mut s.function,
        &mut s.import,
        &mut s.global,
        &mut s.local,
        &mut s.param,
        &mut s.preprocessor,
        &mut s.label,
    ] {
        *c = egui_theme::readable_on(opq(*c), &bgs, 4.5).to_color32();
    }
    s.dim = egui_theme::readable_on(p.muted, &[p.ground], 3.0).to_color32();
    t.symbol_link = egui_theme::readable_on(p.link(), &bgs, 4.5).to_color32();
    // Inline-текст и метки gutter — приглушённые, но читаемые (≥ 4.5:1) на
    // своём фоне; метка слегка подкрашена акцентом, чтобы отличаться от
    // номеров строк.
    t.inline_text = egui_theme::readable_on(p.ink_dim, &bgs, 4.5).to_color32();
    t.gutter_label = egui_theme::readable_on(
        opq(egui_theme::mix(p.ink_dim, p.accent, 0.35)),
        &[p.well],
        4.5,
    )
    .to_color32();
    t
}

#[cfg(feature = "listing")]
/// Тема `egui-listing` из палитры (цвета токенов — из пресета крейта).
#[must_use]
pub fn listing_theme(p: &ThemePalette) -> egui_listing::ListingTheme {
    let mut t = if p.is_dark {
        egui_listing::ListingTheme::dark()
    } else {
        egui_listing::ListingTheme::light()
    };
    t.bg = p.ground.to_color32();
    t.fg = p.ink.to_color32();
    t.fg_dim = p.ink_dim.to_color32();
    t.hair = p.hair.to_color32();
    t.accent = p.accent.to_color32();
    t.overlay = overlay_skin(p);
    t.selection = p.selection_fill();
    t.hover = p.hover_overlay();
    t.sticky_bg = p.surface.to_color32();
    t.addr = p.muted.to_color32();
    t.bytes = p.muted.to_color32();
    t.plain = p.ink.to_color32();
    t.arrow_active = p.accent.to_color32();
    t.progress = p.accent.to_color32();
    t.bookmark = p.warn.to_color32();
    t.tag_warning = p.danger.to_color32();
    t
}

#[cfg(feature = "graph")]
/// Тема `egui-graph` из палитры (цвета рёбер по смыслу — из пресета).
#[must_use]
pub fn graph_theme(p: &ThemePalette) -> egui_graph::GraphTheme {
    let mut t = if p.is_dark {
        egui_graph::GraphTheme::dark()
    } else {
        egui_graph::GraphTheme::light()
    };
    t.bg = p.ground.to_color32();
    t.node_bg = p.surface.to_color32();
    t.node_border = p.hair.to_color32();
    t.header_bg = p.well.to_color32();
    t.title = p.ink.to_color32();
    t.subtitle = p.ink_dim.to_color32();
    t.text = p.ink.to_color32();
    t.text_dim = p.muted.to_color32();
    t.selection = p.accent.to_color32();
    t.selection_glow = a(p.accent, 90);
    t.marquee = p.accent.to_color32();
    t.marquee_fill = a(p.accent, 30);
    t.minimap_bg = p.well.to_color32();
    t.minimap_border = p.hair.to_color32();
    t.overlay_bg = p.surface.to_color32();
    t.overlay_fg = p.ink_dim.to_color32();
    t.focus_ring = p.accent.to_color32();
    t.overlay = overlay_skin(p);
    t.entry = p.ok.to_color32();
    t.exit = p.danger.to_color32();
    t.block = p.accent.to_color32();
    t
}

#[cfg(feature = "vtable")]
/// Тема `egui-vtable` (её же использует `egui-vtree`).
#[must_use]
pub fn table_theme(p: &ThemePalette) -> egui_vtable::TableTheme {
    let mut t = egui_vtable::TableTheme::default();
    t.bg = p.ground.to_color32();
    t.fg = p.ink.to_color32();
    t.fg_dim = p.ink_dim.to_color32();
    t.hair = a(p.hair, 160);
    t.selection = p.selection_fill();
    t.hover = p.hover_overlay();
    t.header_bg = p.surface.to_color32();
    t.accent = p.accent.to_color32();
    // Цель перетаскивания строк — акцент, «сюда нельзя» — danger палитры.
    t.drop_target = p.accent.to_color32();
    t.drop_denied = p.danger.to_color32();
    // Отмеченный чекбокс несёт галочку: та же пара, что у прогресса.
    t.check_fill = Some(p.accent_fill().to_color32());
    t.check_mark = Some(p.on_accent().to_color32());
    // Заливка прогресса несёт текст: `accent_fill` + `on_accent` (≥ 4.5:1).
    t.meter_fill = p.accent_fill().to_color32();
    t.meter_track = p.well.to_color32();
    t.meter_filled_text = p.on_accent().to_color32();
    t.meter_unfilled_text = p.ink.to_color32();
    t.meter_unknown = p.muted.to_color32();
    t.meter_invalid = p.danger.to_color32();
    t
}

#[cfg(feature = "tabs")]
// Тема `egui-tabs` — основа [`tab_theme_for`] (публичный вход), здесь только
// палитра → поля `TabTheme`.
//
// Форма вкладок — трапеция со скосом слева. Заливка активной берётся
// из `TabItem::tab_color()` или из `accent`; для неактивных — той же
// палитры, но с приглушением через `inactive_saturation`/`_darken`.
// `tab_bg` / `tab_bg_hover` — база для кнопок `+`/`▾` в strip'е.
//
// Это пара к пресету с поверхностью (`TabControlConfig::default()`: шов
// `hair`, `dot_dirty = accent`); под цветную заливку её донастраивает
// `tab_theme_for`.
fn tab_theme(p: &ThemePalette) -> egui_tabs::TabTheme {
    let mut t = egui_tabs::TabTheme::default();
    // Лента темнее фона контента (`ground`): силуэт активной вкладки читается
    // и «перетекает» в контент. Тёмные паки — к чёрному, светлые — к `hair`
    // (светло-серая полоса под белой активной).
    let strip = p.ground.lerp(
        if p.is_dark {
            egui_theme::Rgba8::rgb(0, 0, 0)
        } else {
            p.hair
        },
        if p.is_dark { 0.28 } else { 0.38 },
    );
    t.strip_bg = strip.to_color32();
    t.tab_bg = p.surface.to_color32();
    // Hover — светлота, а не акцент: как у кнопок egui (`Visuals`).
    t.tab_bg_hover = p.widget_hover_fill();
    // Нижняя линия ленты — ровно «волосок»: смешана с фоном ленты, чтобы не
    // резать глаз на тёмных паках (чистый `hair` у Night Rider — #484848).
    t.separator = egui_theme::mix(strip, p.hair, 0.6);
    t.text = p.ink.to_color32();
    t.text_muted = p.muted.to_color32();
    t.close = p.danger.to_color32();
    t.accent = p.accent.to_color32();
    t.dot_active = p.ok.to_color32();
    t.dot_inactive = p.muted.to_color32();
    t.dot_warning = p.warn.to_color32();
    t.dot_error = p.danger.to_color32();
    t.dot_dirty = p.accent.to_color32();
    // Мягкая тень под трапецией — «наплыв» вкладок над контентом.
    t.tab_shadow = if p.is_dark {
        egui::Color32::from_black_alpha(80)
    } else {
        egui::Color32::from_black_alpha(45)
    };
    // «Мягкий» тег (`TabTheme::tag`): полупрозрачная подложка, контрастная
    // к тексту вкладки (`ink`), — читается на любом `tab_color`. В тёмной
    // теме подложка затемняет, в светлой — высветляет.
    t.tag_fill = if p.is_dark {
        egui::Color32::from_black_alpha(80)
    } else {
        egui::Color32::from_white_alpha(110)
    };
    t.tag_text = p.ink.to_color32();
    // «Мутность» неактивных зависит от темы: в тёмной паке нужен более
    // сильный контраст (сильнее desaturation), в светлой — мягче.
    t.inactive_saturation = if p.is_dark { 0.50 } else { 0.60 };
    t.inactive_darken = if p.is_dark { 0.40 } else { 0.20 };
    // Градиент осветляет верх на 20-30% — в тёмной теме заметнее.
    t.gradient_lighten = if p.is_dark { 0.28 } else { 0.20 };
    // Автоконтраст заголовка на произвольном `tab_color`: тёмные и светлые
    // чернила — из палитры, а не чистые чёрный/белый.
    let (dark_ink, light_ink) = if p.is_dark {
        (p.ground, p.ink)
    } else {
        (p.ink, p.ground)
    };
    t.text_on_light = dark_ink.to_color32();
    t.text_on_dark = light_ink.to_color32();
    // Заголовок на заливке — AA, не 3:1: цветные вкладки не читались.
    t.min_text_contrast = 4.5;
    // Превью содержимого вкладки: карточка `surface` с рамкой `hair`, радиус —
    // как у палитры, тень плотнее в тёмной теме.
    t.preview_bg = p.surface.to_color32();
    t.preview_border = p.hair.to_color32();
    t.preview_rounding = p.corner.max(4.0);
    t.preview_shadow.color = if p.is_dark {
        egui::Color32::from_black_alpha(110)
    } else {
        egui::Color32::from_black_alpha(50)
    };
    // Сегментированный стиль: неактивные — поверхность (наведение — как у
    // кнопок ленты), рамка — `hair`, кольцо фокуса — акцент 1 px.
    t.segment_bg = p.surface.to_color32();
    t.segment_bg_hover = t.tab_bg_hover;
    t.segment_border = p.hair.to_color32();
    t.focus_ring = p.accent.to_color32();
    // Поверхности вкладок: активная заливается тем же `ground`, что и
    // фон контента дока (`dock_theme().content_bg` берёт `active_bg` отсюда —
    // единый источник), поэтому вкладка «перетекает» в контент без шва.
    // Неактивная — между лентой и активной. Шов соседей — `hair` с малой
    // альфой.
    t.active_bg = p.ground.to_color32();
    t.inactive_bg = egui_theme::mix(strip, p.ground, 0.5);
    t.seam = p.hair.alpha(if p.is_dark { 110 } else { 90 }).to_color32();
    t
}

#[cfg(feature = "tabs")]
/// Тема `egui-tabs` в паре с конфигом ленты `cfg`.
///
/// Форма вкладок — трапеция со скосом слева. Заливка активной берётся из
/// `TabItem::tab_color()` или из `accent`; неактивные — той же палитры с
/// приглушением (`inactive_saturation` / `_darken`). `tab_bg` /
/// `tab_bg_hover` — база кнопок `+` / `▾` в ленте.
///
/// Базовая пара — поверхность вместо цветной заливки, шов `hair`,
/// `dot_dirty = accent`. Под цветную заливку
/// ([`egui_tabs::TabFill::Colored`], `TabControlConfig::compact()`) такая
/// тема не годится: шов на заливке лишний, а точка «не сохранено» цвета
/// акцента сливается с заливкой активной вкладки (1.0:1). Эта функция
/// донастраивает тему по виду заливки:
///
/// - `Surface` — пара поверхностей (шов `hair`, `active_bg` / `inactive_bg`
///   из палитры); `dot_dirty` — акцент, сдвинутый до 3:1 на обеих
///   поверхностях, если иначе не читается;
/// - иначе (`Colored`) — `seam` прозрачный, `dot_dirty` — `cta_ink`,
///   сдвинутый до 3:1 (WCAG 1.4.11) на заливках активной и неактивной
///   вкладки, включая наведение. Цвет, заданный вкладке через
///   `TabItem::tab_color`, мост не знает — он считается от `accent`.
///
/// Остальные поля не зависят от заливки. Для `Surface` `dot_dirty` — чистый
/// акцент, если он уже читается на поверхностях.
///
/// Порог 3:1 проверен тестом на поставляемых паках и пресетах; для
/// произвольной палитры сдвиг `readable_on` — лучшее, что есть: при
/// недостижимом контрасте точка может остаться ниже 3:1 (проверяйте свою
/// палитру).
#[must_use]
pub fn tab_theme_for(p: &ThemePalette, cfg: &egui_tabs::TabControlConfig) -> egui_tabs::TabTheme {
    let mut t = tab_theme(p);
    match cfg.fill {
        egui_tabs::TabFill::Surface => {
            let hover = egui_theme::mix(opq(t.inactive_bg), opq(t.active_bg), 0.5);
            let bgs = [opq(t.active_bg), opq(t.inactive_bg), opq(hover)];
            t.dot_dirty = egui_theme::readable_on(p.accent, &bgs, 3.0).to_color32();
        }
        _ => {
            t.seam = egui::Color32::TRANSPARENT;
            // База цветной заливки (`TabItem::tab_color` = None) — `accent_fill`,
            // затемнённый ровно настолько, чтобы чернила `on_accent` держали
            // 4.5:1 и на активной вкладке под курсором (она светлеет на 6 %).
            // Яркий `accent` как заливка давал 2.96:1 с белым — тёмный текст.
            let ink = p.on_accent();
            t.text_on_dark = ink.to_color32();
            let base = p.accent_fill();
            let black = egui_theme::Rgba8::rgb(0, 0, 0);
            t.accent = (0..=64)
                .map(|i| base.lerp(black, i as f32 / 64.0).to_color32())
                .find(|&c| {
                    egui_theme::contrast_ratio(ink, opq(t.colored_fill(c, true, 1.0))) >= 4.5
                })
                .unwrap_or(black.to_color32());
            // Те же заливки, что красит лента (`TabTheme::colored_fill`):
            // активная / неактивная, покой и наведение.
            let bgs = [false, true].into_iter().flat_map(|active| {
                [0.0, 1.0].map(|hover| opq(t.colored_fill(t.accent, active, hover)))
            });
            let bgs: Vec<_> = bgs.collect();
            t.dot_dirty = egui_theme::readable_on(p.cta_ink, &bgs, 3.0).to_color32();
        }
    }
    t
}

#[cfg(feature = "tabs")]
fn opq(c: egui::Color32) -> egui_theme::Rgba8 {
    egui_theme::Rgba8::rgb(c.r(), c.g(), c.b())
}

#[cfg(feature = "window")]
/// Тема `egui-window` (плавающее tool-окно).
///
/// Поверхности и текст — из палитры: тело — `surface`, заголовок — `well`,
/// разделитель и рамка — `hair`, текст — `ink`, стрелка сворачивания —
/// `ink_dim` (hover — `ok`), «во весь экран» — `ink_dim` (hover — `accent`),
/// кольцо фокуса — `accent`, штриховка ресайза — `muted` (hover —
/// `accent`). Крестик — `danger`, тень — по светлоте темы. Радиус окна
/// (`corner_radius`) остаётся по умолчанию (`egui_window::CORNER_RADIUS`):
/// `ThemePalette::corner` — радиус виджетов (2.0 у трёх паков) и сузил бы окна.
#[must_use]
pub fn window_theme(p: &ThemePalette) -> egui_window::WindowTheme {
    let mut t = egui_window::WindowTheme::DEFAULT;
    t.body_bg = Some(p.surface.to_color32());
    t.title_bg = Some(p.well.to_color32());
    t.title_separator = Some(p.hair.to_color32());
    t.border = Some(p.hair.to_color32());
    t.text = Some(p.ink.to_color32());
    t.close = p.danger.to_color32();
    // Внутренняя рабочая область следует палитре, как остальные поверхности.
    t.body_frame_fill = Some(p.well.to_color32());
    t.body_frame_stroke = Some(egui::Stroke::new(1.0, p.hair.to_color32()));
    // Одна размытая тень (`Shadow::as_shape`): плотнее в тёмной теме.
    t.shadow = if p.is_dark {
        egui::Color32::from_black_alpha(96)
    } else {
        egui::Color32::from_black_alpha(48)
    };
    t.collapse = Some(p.ink_dim.to_color32());
    t.collapse_hover = p.ok.to_color32();
    t.maximize = Some(p.ink_dim.to_color32());
    t.maximize_hover = p.accent.to_color32();
    // Кольцо фокуса кнопок заголовка — как у модалки и `Visuals`.
    t.focus = Some(p.accent.to_color32());
    t.resize_grip = Some(a(p.muted, 160));
    t.resize_grip_hover = Some(p.accent.to_color32());
    t
}

#[cfg(feature = "modal")]
/// Тема `egui-modal`.
///
/// База — [`egui_modal::ModalTheme::from_visuals`] от `Visuals` палитры
/// (карточка, тень, шрифты). Сверху: карточка — `ground`, линии — `hair`,
/// заголовок — `ink`, обычная кнопка — `surface`/`ink_dim` (как виджеты
/// egui в покое), основное действие — `accent_fill`, опасное и иконка ошибки —
/// `status_fill(Danger)`, предупреждение — `status_fill(Warn)`, успех —
/// `status_fill(Ok)`, информация — `accent_fill`, вопрос — `solid_fill(muted)`
/// (заливки несут светлые чернила, а не почти чёрные), кольцо фокуса — `accent`. Чернила кнопок
/// модалка выбирает сама по контрасту WCAG.
#[must_use]
pub fn modal_theme(p: &ThemePalette) -> egui_modal::ModalTheme {
    let mut t = egui_modal::ModalTheme::from_visuals(&egui_theme::visuals(p));
    t.card_fill = p.ground.to_color32();
    t.card_stroke = egui::Stroke::new(1.0, p.hair.to_color32());
    t.separator = p.hair.to_color32();
    // Оконный заголовок (`ModalHeader::Window`) — из тех же токенов, что
    // `window_theme`: подложка `well`, линия `hair`, текст `ink`, крестик
    // `danger`; радиус карточки — `egui_window::CORNER_RADIUS` (по умолчанию).
    t.title_bg = p.well.to_color32();
    t.title_color = p.ink.to_color32();
    t.close = p.danger.to_color32();
    t.default_fill = p.surface.to_color32();
    t.default_ink = p.ink_dim.to_color32();
    // Заливки несут светлые чернила: цвета статусов подобраны как текст на
    // тёмном и как заливка слишком светлы (модалка брала бы тёмные чернила).
    t.primary = p.accent_fill().to_color32();
    t.danger = p.status_fill(egui_theme::Status::Danger).to_color32();
    t.warn = p.status_fill(egui_theme::Status::Warn).to_color32();
    t.success = p.status_fill(egui_theme::Status::Ok).to_color32();
    t.info = p.accent_fill().to_color32();
    t.question = p.solid_fill(p.muted).to_color32();
    t.focus_ring = p.accent.to_color32();
    t.backdrop = if p.is_dark {
        egui::Color32::from_black_alpha(140)
    } else {
        egui::Color32::from_black_alpha(90)
    };
    t
}

#[cfg(feature = "toast")]
/// Тема `egui-toast`.
///
/// База — [`egui_toast::ToastTheme::from_visuals`] от `Visuals` палитры
/// (шрифты, тень, скругление). Сверху: карточка — `ground`, обводка —
/// `hair`, текст — `ink`, пояснение — `ink_dim`, полосы видов —
/// `accent` (инфо), `ok`, `warn`, `danger`, кнопка действия —
/// `cta`/`cta_ink`, крестик — `danger`.
#[must_use]
pub fn toast_theme(p: &ThemePalette) -> egui_toast::ToastTheme {
    let mut t = egui_toast::ToastTheme::from_visuals(&egui_theme::visuals(p));
    t.card_fill = p.ground.to_color32();
    t.card_stroke = egui::Stroke::new(1.0, p.hair.to_color32());
    t.text = p.ink.to_color32();
    t.detail = p.ink_dim.to_color32();
    t.info = p.accent.to_color32();
    t.success = p.ok.to_color32();
    t.warning = p.warn.to_color32();
    t.error = p.danger.to_color32();
    t.action_fill = p.cta.to_color32();
    t.action_text = p.cta_ink.to_color32();
    t.close = p.danger.to_color32();
    t
}

#[cfg(feature = "nav")]
/// Тема `egui-nav` (боковая панель навигации).
///
/// База — [`egui_nav::NavStyle::from_visuals`] от `Visuals` палитры (размеры
/// остаются по умолчанию). Сверху: фон — `surface`; выбранный пункт —
/// нейтральный сдвиг `surface` к `ink` на 6 % (не акцент: состояния — сменой
/// цвета, без заливки акцентом); разделители — `hair`; `accent`, `warn`,
/// `critical` — `accent`, `warn`, `danger`. Тексты — `ink`, смешанный с
/// `surface`, и доведённый `readable_on` до порога на **обоих** фонах
/// (панели и выбранной строки): `fg` — `ink` 12 % к фону, не ниже 4.5:1;
/// `fg_hover` — сам `ink`, не ниже 4.5:1; `fg_dim` — `ink` 40 % к фону, не
/// ниже 3:1 (заголовки групп, подсказки); `fg_disabled` — `ink` 60 % к
/// фону (выключенное, порог не требуется).
#[must_use]
pub fn nav_theme(p: &ThemePalette) -> egui_nav::NavStyle {
    use egui_theme::{Rgba8, readable_on};
    let to_rgba = |c: egui::Color32| Rgba8::rgb(c.r(), c.g(), c.b());
    let mut s = egui_nav::NavStyle::from_visuals(&egui_theme::visuals(p));
    let selected = egui_theme::mix(p.surface, p.ink, 0.06);
    let bgs = [p.surface, to_rgba(selected)];
    let toward_bg = |t: f32, min: f32| {
        let c = to_rgba(egui_theme::mix(p.ink, p.surface, t));
        readable_on(c, &bgs, min).to_color32()
    };
    s.bg = p.surface.to_color32();
    s.selected_bg = selected;
    s.line = p.hair.to_color32();
    s.accent = p.accent.to_color32();
    s.warn = p.warn.to_color32();
    s.critical = p.danger.to_color32();
    s.fg = toward_bg(0.12, 4.5);
    s.fg_hover = readable_on(p.ink, &bgs, 4.5).to_color32();
    s.fg_dim = toward_bg(0.40, 3.0);
    s.fg_disabled = egui_theme::mix(p.ink, p.surface, 0.60);
    s
}

#[cfg(feature = "radial")]
/// Тема `egui-radial` (круговые и сотовые панели).
///
/// База — [`egui_radial::RadialStyle::from_visuals`] от `Visuals` палитры
/// (метрики и время остаются по умолчанию). Сверху: фон площади — `ground`
/// (подписи узлов и строка состояния лежат на фоне панели); узел и хаб —
/// `surface`, под курсором — `widget_hover_fill` (нейтральный сдвиг светлоты,
/// без акцента: состояния — сменой цвета внутри формы); контуры — `outline`
/// (`hair`, доведённый до 3:1); внешний трек — `outline`, сдвинутый к
/// `ground` и к холодному оттенку (`egui_radial::style::track_tone`), с
/// непрозрачностью стиля по умолчанию (декор, порог контраста не нужен);
/// `warn`, `critical` — `warn`, `danger`.
/// Цвета на формах доводятся `readable_on` до порога на **всех** фонах, где
/// они рисуются (`ground`, узел, узел под курсором — чип в покое залит
/// цветом наведения): `fg` — `ink` 12 % к `surface`, не ниже 4.5:1 (значок,
/// подпись, текст чипа); `fg_hover` и контур фокуса — сам `ink`, не ниже
/// 4.5:1; `fg_dim` — `muted`, не ниже 4.5:1 (живая часть строки состояния —
/// текст); `accent` — `link` (акцент как текст), не ниже 4.5:1: им
/// подписан выбранный чип, а сам `accent` паков на узле даёт лишь 3–4,2:1;
/// `fg_disabled` — `ink` 60 % к `surface` (порог не требуется).
/// От `egui-nav` мост не зависит.
#[must_use]
pub fn radial_theme(p: &ThemePalette) -> egui_radial::RadialStyle {
    use egui_theme::{Rgba8, readable_on};
    let to_rgba = |c: egui::Color32| Rgba8::rgb(c.r(), c.g(), c.b());
    let mut s = egui_radial::RadialStyle::from_visuals(&egui_theme::visuals(p));
    let hover = p.widget_hover_fill();
    let bgs = [p.ground, p.surface, to_rgba(hover)];
    let on = |c: Rgba8, min: f32| readable_on(c, &bgs, min).to_color32();
    s.bg = p.ground.to_color32();
    s.node_bg = p.surface.to_color32();
    s.node_bg_hover = hover;
    s.line = p.outline().to_color32();
    // Трек — `outline`, сдвинутый к `ground` и к холодному оттенку (как
    // `from_visuals`); непрозрачность — умолчание стиля.
    s.track_color = egui_radial::style::track_tone(s.line, s.bg);
    s.fg = on(to_rgba(egui_theme::mix(p.ink, p.surface, 0.12)), 4.5);
    s.fg_hover = on(p.ink, 4.5);
    s.fg_dim = on(p.muted, 4.5);
    s.fg_disabled = egui_theme::mix(p.ink, p.surface, 0.60);
    // Акцент панели — ещё и текст (подпись выбранного чипа), поэтому не сам
    // `accent` (в паках 3,0–4,2:1 на узле), а `link` — акцент, доведённый до
    // 4.5:1.
    s.accent = on(p.link(), 4.5);
    s.focus_ring = s.fg_hover;
    s.warn = p.warn.to_color32();
    s.critical = p.danger.to_color32();
    s
}

#[cfg(feature = "icons")]
/// Цвета ролей значков `egui-icons`: создание — `ok`, правка — `accent`,
/// откат — `warn`, удаление — `danger`. [`crate::ActiveTheme`] кладёт тему в
/// контекст при применении и смене пака (`egui_icons::IconTheme::install`).
#[must_use]
pub fn icon_theme(p: &ThemePalette) -> egui_icons::IconTheme {
    egui_icons::IconTheme {
        create: p.ok.to_color32(),
        edit: p.accent.to_color32(),
        revert: p.warn.to_color32(),
        danger: p.danger.to_color32(),
    }
}

#[cfg(feature = "prof")]
/// Тема `egui-prof` (панель профайлера).
///
/// База — `ProfTheme::dark()`/`light()` по `palette.is_dark`: семантика
/// (раскраска зон по имени, цвета графиков и уровней сообщений) остаётся
/// из пресета. Палитра управляет хромом: фоны — `ground`/`surface`/`well`,
/// текст — `ink`/`ink_dim`/`muted`, линии — `hair`, акцент и выделение —
/// `accent`/`selection_fill`; бюджет кадра — `warn`, превышение — `danger`,
/// чернила на полосах зон — как у вкладок (из палитры). Память: пик —
/// `warn`, утечки — `danger`, «живо» — `accent`, «судьба неизвестна» —
/// `warn`↔`ink_dim` (все доведены до читаемого текста, AA 4.5:1 на
/// `ground`/`surface`; таблица — на `ground`), линии пулов — `accent`, `ok`, `warn`, `danger`
/// и их смеси `accent`↔`danger`, `accent`↔`ok` (не ниже 3:1 — графика), столбики выделений —
/// `accent`, освобождения — `ok` (текст, AA). Стеки и исходник (вид «Стек /
/// Исходник»): встроенные кадры — `accent`↔`ok`, кадры без символов —
/// `ink_dim`, счётчики строк — `warn` (текст, AA на `ground`/`surface`),
/// подсветка строки исходника — `ground`↔`warn` 22 % (текст таблицы `ink`
/// на ней — AA). Вложенная тема таблицы строится мостом [`table_theme`].
///
/// Строки панели (`ProfTheme::strings`, язык) мост не трогает: они — не
/// палитра. Результат несёт русский набор по умолчанию; язык ставит
/// приложение — `prof_theme(p).with_strings(egui_prof::ProfStrings::en())`
/// (или `.english()`).
#[must_use]
pub fn prof_theme(p: &ThemePalette) -> egui_prof::ProfTheme {
    let mut t = if p.is_dark {
        egui_prof::ProfTheme::dark()
    } else {
        egui_prof::ProfTheme::light()
    };
    // Хром.
    t.bg = p.ground.to_color32();
    t.strip_bg = p.surface.to_color32();
    t.lane_bg = p.ground.to_color32();
    t.lane_bg_alt = egui_theme::mix(p.ground, p.surface, 0.5);
    t.lane_header_bg = p.surface.to_color32();
    t.text = p.ink.to_color32();
    t.text_weak = p.ink_dim.to_color32();
    t.grid = a(p.hair, 110);
    t.separator = p.hair.to_color32();
    t.ruler_bg = p.surface.to_color32();
    t.ruler_text = p.muted.to_color32();
    t.ruler_tick = p.hair.to_color32();
    t.scroll_track = p.well.to_color32();
    t.scroll_thumb = egui_theme::mix(p.hair, p.ink_dim, 0.5);
    t.accent = p.accent.to_color32();
    t.range_fill = p.selection_fill();
    // Выделение и контуры зон.
    t.hover_outline = p.ink.to_color32();
    t.selected_outline = p.accent.to_color32();
    let (dark_ink, light_ink) = if p.is_dark {
        (p.ground, p.ink)
    } else {
        (p.ink, p.ground)
    };
    t.text_on_light = dark_ink.to_color32();
    t.text_on_dark = light_ink.to_color32();
    // Кадры: бюджет — предупреждение, превышение — опасность.
    t.frame_bar_bg = p.well.to_color32();
    t.frame_over_budget = p.danger.to_color32();
    t.frame_selected = p.accent.to_color32();
    t.budget_line = p.warn.to_color32();
    // Миникарта.
    t.minimap_bg = p.well.to_color32();
    t.minimap_window = a(p.accent, 40);
    t.minimap_window_stroke = p.accent.to_color32();
    // Ручки рамки окна — графика, видимая на фоне миникарты (≥ 3:1).
    t.minimap_handle =
        egui_theme::readable_on(p.accent.lerp(p.ink, 0.35), &[p.well], 3.0).to_color32();
    // Уровни сообщений, которые совпадают по смыслу с палитрой.
    t.msg_warn = p.warn.to_color32();
    t.msg_error = p.danger.to_color32();
    // Ожидание блокировки — «опасность», читаемая (AA) на фонах панели: это
    // и полоса, и ссылка в подробностях вида «Блокировки».
    t.lock_wait = egui_theme::readable_on(p.danger, &[p.ground, p.surface], 4.5).to_color32();
    // Память: текст (пик, утечки, освобождения) — AA на фонах панели;
    // линии графиков — не ниже 3:1 (WCAG для графики).
    let bgs = [p.ground, p.surface];
    let text = |c| egui_theme::readable_on(c, &bgs, 4.5).to_color32();
    let line = |c| egui_theme::readable_on(c, &bgs, 3.0).to_color32();
    t.mem_peak = text(p.warn);
    t.mem_leak = text(p.danger);
    t.mem_free = text(p.ok);
    // Список выделений и дерево стеков: «живо» — акцент, «судьба
    // неизвестна» — предупреждение (текст, AA; таблица — на `ground`).
    t.mem_live = text(p.accent);
    t.mem_unknown = text(p.warn.lerp(p.ink_dim, 0.25));
    t.mem_alloc = p.accent.to_color32();
    t.mem_line = line(p.accent);
    t.mem_fill = a(p.accent, 36);
    t.mem_pools = [
        p.accent,
        p.ok,
        p.warn,
        p.danger,
        p.accent.lerp(p.danger, 0.5),
        p.accent.lerp(p.ok, 0.5),
    ]
    .map(line);
    // Стеки и исходник: подписи кадров и счётчики — текст (AA на фонах
    // панели и таблицы), фон строки кадра в исходнике — тёплая подсветка,
    // на которой текст таблицы читается.
    // Живой вид: плашки «К живому» / «удержано» и точка кнопки «Живой» —
    // «опасность» (идёт запись), доведённая до читаемых на ней чернил
    // (AA); подписи осей Y — текст (AA на фонах панели), сетка — `hair`,
    // засечка «обрезано» на полосе кадров — `ink`.
    let badge_ink = if egui_theme::contrast_ratio(p.ink, p.danger)
        >= egui_theme::contrast_ratio(p.ground, p.danger)
    {
        p.ink
    } else {
        p.ground
    };
    t.live_badge = egui_theme::readable_on(p.danger, &[badge_ink], 4.5).to_color32();
    t.live_badge_ink = badge_ink.to_color32();
    t.axis_text = text(p.ink_dim);
    t.axis_grid = a(p.hair, 140);
    t.frame_clipped = p.ink.to_color32();
    // Выделение и навигация: заливка выделенного диапазона — выделение
    // палитры; его края и общий курсор времени — графика (≥ 3:1) на фонах
    // дорожек, полосы кадров и миникарты; флажки — текст (AA) на линейке.
    let tracks = [p.ground, p.surface, p.well];
    t.selection_fill = p.selection_fill();
    t.selection_edge = egui_theme::readable_on(p.accent, &tracks, 3.0).to_color32();
    t.cursor_line = egui_theme::readable_on(p.ink_dim, &tracks, 3.0).to_color32();
    t.flag = text(p.ok);
    t.stack_inline = text(p.accent.lerp(p.ok, 0.35));
    t.stack_unresolved = text(p.ink_dim);
    t.source_count = text(p.warn);
    t.source_line_bg = egui_theme::mix(p.ground, p.warn, 0.22);
    // Вложенная тема — тем же мостом, что и самостоятельная таблица.
    t.table = table_theme(p);
    t
}

#[cfg(feature = "dock")]
/// Тема `egui-docking` (док панелей).
///
/// База — `DockTheme::dark()`/`light()` по `palette.is_dark`. Из палитры:
/// фон области и тела панелей — `ground`, разделитель — `hair` (под
/// курсором — `hair`↔`accent` пополам, при перетаскивании — `accent`),
/// превью места сброса — `selection_fill` с обводкой `accent`, кнопки целей — `surface` (под
/// курсором — `surface`↔`accent` 35 %) с рамкой `hair` и схемой `ink_dim`,
/// текст пустого дока — `ink_dim`, скин контекстного меню — [`overlay_skin`]. Вложенные темы лент и окон — теми же
/// токенами, что у [`tab_theme_for`] и [`window_theme`].
#[must_use]
pub fn dock_theme(p: &ThemePalette) -> egui_docking::DockTheme {
    let mut t = if p.is_dark {
        egui_docking::DockTheme::dark()
    } else {
        egui_docking::DockTheme::light()
    };
    t.bg = p.ground.to_color32();
    // Тело панели = заливка активной вкладки (`TabTheme::active_bg`): единый
    // источник, иначе вкладка `TabFill::Surface` не сольётся с контентом.
    t.tabs = tab_theme(p);
    t.content_bg = t.tabs.active_bg;
    [t.splitter, t.splitter_hover, t.splitter_active] = splitter_colors(p);
    t.drop_preview_fill = p.selection_fill();
    t.drop_preview_stroke = p.accent.to_color32();
    t.target_bg = p.surface.to_color32();
    t.target_hover_bg = egui_theme::mix(p.surface, p.accent, 0.35);
    t.target_border = p.hair.to_color32();
    t.target_glyph = p.ink_dim.to_color32();
    t.empty_text = p.ink_dim.to_color32();
    t.window = window_theme(p);
    t.overlay = overlay_skin(p);
    t
}

/// Темы всех виджетов, для которых включены мосты, — из **одной** палитры
/// одним вызовом.
///
/// Поля есть только у включённых фич (`hex`, `listing`, …); без мостов
/// структура пуста. Держите её рядом с активным паком и пересобирайте при
/// смене темы ([`crate::ActiveTheme`] делает это сам) — так ни один виджет
/// не останется в цветах прежней палитры.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct WidgetThemes {
    #[cfg(feature = "code-editor")]
    pub code_editor: code_editor::EditorTheme,
    #[cfg(feature = "hex")]
    pub hex: egui_hex::HexTheme,
    #[cfg(feature = "listing")]
    pub listing: egui_listing::ListingTheme,
    #[cfg(feature = "graph")]
    pub graph: egui_graph::GraphTheme,
    /// `egui-vtable` и `egui-vtree`.
    #[cfg(feature = "vtable")]
    pub table: egui_vtable::TableTheme,
    #[cfg(feature = "tabs")]
    pub tabs: egui_tabs::TabTheme,
    #[cfg(feature = "window")]
    pub window: egui_window::WindowTheme,
    #[cfg(feature = "modal")]
    pub modal: egui_modal::ModalTheme,
    #[cfg(feature = "toast")]
    pub toast: egui_toast::ToastTheme,
    #[cfg(feature = "nav")]
    pub nav: egui_nav::NavStyle,
    #[cfg(feature = "radial")]
    pub radial: egui_radial::RadialStyle,
    #[cfg(feature = "prof")]
    pub prof: egui_prof::ProfTheme,
    #[cfg(feature = "dock")]
    pub dock: egui_docking::DockTheme,
    #[cfg(feature = "icons")]
    pub icons: egui_icons::IconTheme,
}

impl WidgetThemes {
    /// Собрать все включённые мосты из палитры.
    #[must_use]
    #[cfg_attr(
        not(any(
            feature = "hex",
            feature = "listing",
            feature = "graph",
            feature = "vtable",
            feature = "tabs",
            feature = "window",
            feature = "modal",
            feature = "toast",
            feature = "nav",
            feature = "radial",
            feature = "dock",
            feature = "code-editor",
            feature = "icons"
        )),
        allow(unused_variables)
    )]
    pub fn from_palette(p: &egui_theme::ThemePalette) -> Self {
        Self {
            #[cfg(feature = "code-editor")]
            code_editor: code_editor_theme(p),
            #[cfg(feature = "hex")]
            hex: hex_theme(p),
            #[cfg(feature = "listing")]
            listing: listing_theme(p),
            #[cfg(feature = "graph")]
            graph: graph_theme(p),
            #[cfg(feature = "vtable")]
            table: table_theme(p),
            #[cfg(feature = "tabs")]
            tabs: tab_theme_for(p, &egui_tabs::TabControlConfig::default()),
            #[cfg(feature = "window")]
            window: window_theme(p),
            #[cfg(feature = "modal")]
            modal: modal_theme(p),
            #[cfg(feature = "toast")]
            toast: toast_theme(p),
            #[cfg(feature = "nav")]
            nav: nav_theme(p),
            #[cfg(feature = "radial")]
            radial: radial_theme(p),
            #[cfg(feature = "prof")]
            prof: prof_theme(p),
            #[cfg(feature = "dock")]
            dock: dock_theme(p),
            #[cfg(feature = "icons")]
            icons: icon_theme(p),
        }
    }
}

#[cfg(feature = "overlay")]
/// Скин оверлеев (подсказки и панели) из палитры.
///
/// Фон — `surface`, поля ввода — `well`, наведение — `widget_hover_fill`
/// (нейтральный непрозрачный сдвиг, без акцентной заливки). Цвета текста
/// доведены [`egui_theme::readable_on`] на `surface`, `well` и заливке
/// наведения: `fg`/`fg_dim`/`warn`/`danger` ≥ 4.5:1, `accent` — [`ThemePalette::link`]
/// (≥ 4.5:1, им красятся подпись под курсором и при нажатии), крестик `close` —
/// `danger` ≥ 3:1.
#[must_use]
pub fn overlay_skin(p: &ThemePalette) -> egui_mods_core::overlay::OverlaySkin {
    let opq = |c: egui::Color32| egui_theme::Rgba8::rgb(c.r(), c.g(), c.b());
    let hover = p.widget_hover_fill();
    let bgs = [p.surface, p.well, opq(hover)];
    let text = |c: egui_theme::Rgba8| egui_theme::readable_on(c, &bgs, 4.5).to_color32();
    let mut skin = if p.is_dark {
        egui_mods_core::overlay::OverlaySkin::dark()
    } else {
        egui_mods_core::overlay::OverlaySkin::light()
    };
    skin.bg = p.surface.to_color32();
    skin.fg = text(p.ink);
    skin.fg_dim = text(p.ink_dim);
    skin.border = p.hair.to_color32();
    skin.accent = p.link().to_color32();
    skin.selection_bg = p.selection_fill();
    skin.selection_fg = p.selection_ink.to_color32();
    skin.field_bg = p.well.to_color32();
    skin.hover_bg = hover;
    skin.warn = text(p.warn);
    skin.danger = text(p.danger);
    skin.close = egui_theme::readable_on(p.danger, &bgs, 3.0).to_color32();
    skin.corner = p.corner.round().clamp(0.0, 255.0) as u8;
    skin.is_dark = p.is_dark;
    skin
}

#[cfg(test)]
mod tests {
    #![allow(unused_imports)]
    use super::*;

    /// Попапы, которые рисует сам egui (`ComboBox`, `on_hover_text`),
    /// выглядят как панели в скине оверлеев.
    #[cfg(all(feature = "overlay", feature = "packs"))]
    #[test]
    fn popup_frame_matches_the_overlay_skin() {
        for pack in crate::packs() {
            let style = egui_theme::style(&pack.palette);
            let popup = egui::Frame::popup(&style);
            let panel = overlay_skin(&pack.palette).frame();
            assert_eq!(popup.fill, panel.fill, "{}", pack.id);
            assert_eq!(popup.stroke, panel.stroke, "{}", pack.id);
            assert_eq!(popup.shadow, panel.shadow, "{}", pack.id);
            assert_eq!(popup.corner_radius, panel.corner_radius, "{}", pack.id);
        }
    }

    #[cfg(all(feature = "hex", feature = "packs"))]
    #[test]
    fn hex_bridge_overlay_is_the_shared_skin() {
        for pack in crate::packs() {
            let theme = hex_theme(&pack.palette);
            assert_eq!(theme.overlay, overlay_skin(&pack.palette));
            assert_eq!(theme.overlay.bg, pack.palette.surface.to_color32());
        }
    }

    #[cfg(all(feature = "code-editor", feature = "packs"))]
    #[test]
    fn editor_bridge_is_available_in_aggregate_and_tracks_palette() {
        for pack in crate::packs() {
            let theme = code_editor_theme(&pack.palette);
            let themes = WidgetThemes::from_palette(&pack.palette);
            assert_eq!(themes.code_editor, theme);
            assert_eq!(theme.background, pack.palette.ground.to_color32());
            assert_eq!(theme.syntax.plain, pack.palette.ink.to_color32());
            assert_eq!(theme.selection, pack.palette.selection_fill());
            assert_eq!(theme.error, pack.palette.danger.to_color32());
        }
    }

    /// Контраст и различимость цветов редактора по всем пакам.
    #[cfg(all(feature = "code-editor", feature = "packs"))]
    #[test]
    fn editor_bridge_colors_are_readable_and_distinct_in_every_pack() {
        let rgb = |c: egui::Color32| egui_theme::Rgba8::rgb(c.r(), c.g(), c.b());
        // Полупрозрачный цвет темы (хранится премультиплицированным) поверх фона.
        let over = |c: egui::Color32, bg: egui_theme::Rgba8| {
            let [r, g, b, a] = c.to_srgba_unmultiplied();
            egui_theme::Rgba8(r, g, b, a).over(bg)
        };
        let ratio = |a, b| egui_theme::contrast_ratio(a, b);
        for pack in crate::packs() {
            let p = &pack.palette;
            let t = code_editor_theme(p);
            let name = pack.id;
            let ground = p.ground;
            let well = p.well;
            assert_eq!(t.overlay, overlay_skin(p), "{name}: overlay");
            // Фоны, на которых лежит текст: чистый и под каждой подложкой слоя.
            let backs = [
                ("ground", ground),
                ("occurrence", over(t.occurrence, ground)),
                ("current_line", over(t.current_line, ground)),
                ("search_match", over(t.search_match, ground)),
            ];
            for (what, back) in backs {
                if what == "search_match" {
                    continue;
                }
                let classes = [
                    ("plain", t.syntax.plain),
                    ("keyword", t.syntax.keyword),
                    ("type_name", t.syntax.type_name),
                    ("string", t.syntax.string),
                    ("number", t.syntax.number),
                    ("comment", t.syntax.comment),
                    ("attribute", t.syntax.attribute),
                    ("operator", t.syntax.operator),
                    ("punctuation", t.syntax.punctuation),
                    ("function", t.syntax.function),
                    ("import", t.syntax.import),
                    ("global", t.syntax.global),
                    ("local", t.syntax.local),
                    ("param", t.syntax.param),
                    ("preprocessor", t.syntax.preprocessor),
                    ("label", t.syntax.label),
                ];
                for (class, c) in classes {
                    let r = ratio(rgb(c), back);
                    assert!(r >= 4.5, "{name}: {class} on {what} = {r:.2}");
                }
            }
            // Подложка найденного: основной текст читается.
            let found = ratio(rgb(t.syntax.plain), over(t.search_match, ground));
            assert!(found >= 4.5, "{name}: plain on search_match = {found:.2}");
            let dim = ratio(rgb(t.syntax.dim), ground);
            assert!(dim >= 3.0, "{name}: dim = {dim:.2}");
            for (what, c, back) in [
                ("symbol_link", t.symbol_link, ground),
                (
                    "symbol_link/occurrence",
                    t.symbol_link,
                    over(t.occurrence, ground),
                ),
                ("inline_text", t.inline_text, ground),
                (
                    "inline_text/current_line",
                    t.inline_text,
                    over(t.current_line, ground),
                ),
                ("gutter_label", t.gutter_label, well),
                ("gutter_text", t.gutter_text, well),
            ] {
                let r = ratio(rgb(c), back);
                assert!(r >= 4.5, "{name}: {what} = {r:.2}");
            }
            // Подложка вхождений заметна на фоне, но не перекрывает текст.
            let seen = ratio(over(t.occurrence, ground), ground);
            assert!(seen > 1.0, "{name}: occurrence invisible");
            // Классы токенов различимы попарно: евклидова разность в RGB.
            let s = &t.syntax;
            let distinct = [
                ("function", s.function),
                ("import", s.import),
                ("global", s.global),
                ("local", s.local),
                ("param", s.param),
                ("preprocessor", s.preprocessor),
                ("label", s.label),
                ("plain", s.plain),
                ("dim", s.dim),
            ];
            for (i, (an, a)) in distinct.iter().enumerate() {
                for (bn, b) in &distinct[i + 1..] {
                    let d = |x: u8, y: u8| f32::from(x.abs_diff(y)).powi(2);
                    let dist = (d(a.r(), b.r()) + d(a.g(), b.g()) + d(a.b(), b.b())).sqrt();
                    assert!(
                        dist >= 24.0,
                        "{name}: {an} {a:?} ~ {bn} {b:?} (distance {dist:.1})"
                    );
                }
            }
        }
    }

    #[cfg(all(
        feature = "packs",
        any(
            feature = "hex",
            feature = "listing",
            feature = "graph",
            feature = "vtable",
            feature = "tabs",
            feature = "window",
            feature = "modal",
            feature = "toast",
            feature = "nav",
            feature = "radial"
        )
    ))]
    fn each_palette(mut f: impl FnMut(&egui_theme::ThemePalette)) {
        for pack in crate::packs() {
            f(&pack.palette);
        }
    }

    #[cfg(all(feature = "hex", feature = "packs"))]
    #[test]
    fn hex_bridge_uses_palette_chrome() {
        each_palette(|p| {
            let t = hex_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.fg, p.ink.to_color32());
            assert_eq!(t.accent, p.accent.to_color32());
            // Семантика (категории байтов) остаётся из пресета крейта.
            let preset = if p.is_dark {
                egui_hex::HexTheme::dark()
            } else {
                egui_hex::HexTheme::light()
            };
            assert_eq!(t.cat_printable, preset.cat_printable);
            // Фон и текст различимы.
            assert_ne!(t.bg, t.fg);
        });
    }

    #[cfg(all(feature = "listing", feature = "packs"))]
    #[test]
    fn listing_bridge_keeps_token_colors() {
        each_palette(|p| {
            let t = listing_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            let preset = if p.is_dark {
                egui_listing::ListingTheme::dark()
            } else {
                egui_listing::ListingTheme::light()
            };
            assert_eq!(t.mnemonic, preset.mnemonic);
            assert_eq!(t.accent, p.accent.to_color32());
            assert_eq!(t.overlay, overlay_skin(p));
            assert_eq!(t.overlay.bg, p.surface.to_color32());
            assert_eq!(t.mark_palette, preset.mark_palette);
        });
    }

    #[cfg(all(feature = "graph", feature = "packs"))]
    #[test]
    fn graph_bridge_sets_chrome() {
        each_palette(|p| {
            let t = graph_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.node_bg, p.surface.to_color32());
            assert_eq!(t.entry, p.ok.to_color32());
            // Подсказка узла — общий скин оверлеев.
            assert_eq!(t.overlay, overlay_skin(p));
        });
    }

    #[cfg(all(feature = "vtable", feature = "packs"))]
    #[test]
    fn table_bridge_sets_chrome() {
        each_palette(|p| {
            let t = table_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.header_bg, p.surface.to_color32());
            assert_ne!(t.hair, t.bg);
            // Текст заголовков колонок — ink_dim, как у hex/listing, а не
            // muted (~3:1 до правки).
            assert_eq!(t.fg_dim, p.ink_dim.to_color32());
            assert!(egui_theme::contrast_ratio(p.ink_dim, p.surface) >= 4.5);
        });
    }

    /// Подсветка цели сброса строк (рамка/линия) и отметка «нельзя» —
    /// графика, не текст: ≥ 3:1 к фону таблицы (WCAG 1.4.11), и они
    /// различимы между собой.
    #[cfg(all(feature = "vtable", feature = "packs"))]
    #[test]
    fn table_bridge_drop_colors_are_visible() {
        use egui_mods_core::color::{AA_NON_TEXT, contrast_ratio};
        each_palette(|p| {
            let t = table_theme(p);
            assert_eq!(t.drop_target, p.accent.to_color32());
            assert_eq!(t.drop_denied, p.danger.to_color32());
            for (what, c) in [
                ("drop_target", t.drop_target),
                ("drop_denied", t.drop_denied),
            ] {
                let r = contrast_ratio(c, t.bg);
                assert!(r >= AA_NON_TEXT, "{what} {r:.2}:1 (dark={})", p.is_dark);
            }
            assert_ne!(t.drop_target, t.drop_denied);
        });
    }

    /// Подпись у указателя при перетаскивании (`drag_label` таблицы и
    /// дерева) рисуется цветами темы: текст `fg` на `bg` — ≥ 4.5:1,
    /// рамка `drop_target` / `drop_denied` на `bg` — ≥ 3:1.
    #[cfg(all(feature = "vtable", feature = "packs"))]
    #[test]
    fn table_bridge_drag_label_is_readable() {
        use egui_mods_core::color::{AA_NON_TEXT, contrast_ratio};
        each_palette(|p| {
            let t = table_theme(p);
            let r = contrast_ratio(t.fg, t.bg);
            assert!(r >= 4.5, "fg/bg {r:.2}:1 (dark={})", p.is_dark);
            for (what, c) in [
                ("drop_target", t.drop_target),
                ("drop_denied", t.drop_denied),
            ] {
                let r = contrast_ratio(c, t.bg);
                assert!(r >= AA_NON_TEXT, "{what} {r:.2}:1 (dark={})", p.is_dark);
            }
        });
    }

    /// Выделение и hover во всех мостах — те же, что в `egui::Visuals`
    /// (один источник — методы `ThemePalette`).
    #[cfg(all(
        feature = "packs",
        feature = "hex",
        feature = "listing",
        feature = "vtable"
    ))]
    #[test]
    fn bridges_share_selection_and_hover_with_visuals() {
        each_palette(|p| {
            let v = egui_theme::visuals(p);
            let (hex, listing, table) = (hex_theme(p), listing_theme(p), table_theme(p));
            for sel in [hex.selection, listing.selection, table.selection] {
                assert_eq!(sel, v.selection.bg_fill);
            }
            for hover in [hex.hover, listing.hover, table.hover] {
                assert_eq!(hover, p.hover_overlay());
            }
        });
    }

    #[cfg(all(feature = "tabs", feature = "packs"))]
    #[test]
    fn tab_theme_for_pairs_seam_and_dirty_dot_with_fill() {
        use egui_tabs::TabControlConfig;
        let opq = |c: egui::Color32| egui_theme::Rgba8::rgb(c.r(), c.g(), c.b());
        let cr = |a: egui::Color32, b: egui::Color32| egui_theme::contrast_ratio(opq(a), opq(b));
        let presets = [
            ("default", TabControlConfig::default()),
            ("compact", TabControlConfig::compact()),
        ];
        for pack in crate::packs() {
            let p = &pack.palette;
            let base = tab_theme(p);
            for (name, cfg) in &presets {
                let t = tab_theme_for(p, cfg);
                let colored = !matches!(cfg.fill, egui_tabs::TabFill::Surface);
                // Шов: на цветной заливке выключен, на поверхности — как в мосте.
                if colored {
                    assert_eq!(t.seam, egui::Color32::TRANSPARENT, "{}/{name}", pack.id);
                } else {
                    assert_eq!(t.seam, base.seam, "{}/{name}", pack.id);
                    assert_eq!(
                        (t.active_bg, t.inactive_bg),
                        (base.active_bg, base.inactive_bg)
                    );
                }
                // Заливки, на которых лежит точка «не сохранено».
                let fills = if colored {
                    let mut v = Vec::new();
                    for active in [true, false] {
                        for hover in [0.0, 0.5, 1.0] {
                            v.push(t.colored_fill(t.accent, active, hover));
                        }
                    }
                    v
                } else {
                    vec![t.active_bg, t.inactive_bg]
                };
                for fill in fills {
                    let r = cr(t.dot_dirty, fill);
                    assert!(
                        r >= 3.0,
                        "{}/{name}: dot_dirty на {fill:?} — {r:.2}:1",
                        pack.id
                    );
                }
            }
            // `tab_theme` не менялся: пара «IDE».
            assert_eq!(base.dot_dirty, p.accent.to_color32());
            assert_eq!(
                base.seam,
                p.hair.alpha(if p.is_dark { 110 } else { 90 }).to_color32()
            );
        }
    }

    #[cfg(all(feature = "tabs", feature = "packs"))]
    #[test]
    fn tab_bridge_distinguishes_states() {
        each_palette(|p| {
            let t = tab_theme(p);
            // Hover-состояние strip-кнопок отличается от базовой заливки.
            assert_ne!(t.tab_bg, t.tab_bg_hover);
            // Hover кнопок strip'а совпадает с hover виджетов egui.
            assert_eq!(t.tab_bg_hover, p.widget_hover_fill());
            // Акцент палитры прокидывается как есть — это база активной
            // вкладки, когда `TabItem::tab_color()` = None.
            assert_eq!(t.accent, p.accent.to_color32());
            // Пресет тега: полупрозрачная подложка, текст — чернила темы.
            assert!(t.tag_fill.a() > 0 && t.tag_fill.a() < 255);
            assert_eq!(t.tag("PE").text_color, p.ink.to_color32());
            // Чернила автоконтраста читаются на своих полюсах.
            let lum = |c: egui::Color32| egui::Rgba::from(c).intensity();
            assert!(lum(t.text_on_light) < lum(t.text_on_dark));
            assert_eq!(t.preview_bg, p.surface.to_color32());
            // Сегменты: неактивный отличим от наведённого, рамка — `hair`.
            assert_ne!(t.segment_bg, t.segment_bg_hover);
            assert_eq!(t.segment_border, p.hair.to_color32());
            assert_eq!(t.focus_ring, p.accent.to_color32());
            // Поверхности вкладок: активная = фон контента, неактивная отличима.
            assert_eq!(t.active_bg, p.ground.to_color32());
            assert_ne!(t.inactive_bg, t.active_bg);
            // Лента темнее активной вкладки (читается силуэт), неактивная — между.
            assert!(lum(t.strip_bg) < lum(t.inactive_bg) && lum(t.inactive_bg) < lum(t.active_bg));
            assert!(t.seam.a() > 0 && t.seam.a() < 255);
        });
    }

    #[cfg(all(feature = "window", feature = "packs"))]
    #[test]
    fn window_bridge_uses_palette_surfaces_and_readable_title() {
        each_palette(|p| {
            let t = window_theme(p);
            assert_eq!(t.body_bg, Some(p.surface.to_color32()));
            assert_eq!(t.text, Some(p.ink.to_color32()));
            assert_eq!(t.body_frame_fill, Some(p.well.to_color32()));
            assert_eq!(
                t.body_frame_stroke,
                Some(egui::Stroke::new(1.0, p.hair.to_color32()))
            );
            assert_ne!(t.body_bg, t.title_bg, "заголовок отличим от тела");
            // Текст заголовка читается на своём фоне (WCAG AA).
            assert!(egui_theme::contrast_ratio(p.ink, p.well) >= 4.5);
            assert_eq!(t.close, p.danger.to_color32());
        });
    }

    /// Радиус окна мост не трогает: `ThemePalette::corner` (2.0 у трёх
    /// паков, 6.0 у Slate Rider) — радиус виджетов, а окно исторически
    /// 6 points; привязка сузила бы окна трёх паков.
    #[cfg(all(feature = "window", feature = "packs"))]
    #[test]
    fn window_bridge_keeps_default_corner_radius() {
        each_palette(|p| {
            assert_eq!(window_theme(p).corner_radius, egui_window::CORNER_RADIUS);
        });
    }

    /// Тема тостов берётся из палитры, текст кнопки действия читается.
    #[cfg(all(feature = "toast", feature = "packs"))]
    #[test]
    fn toast_bridge_uses_palette_and_is_readable() {
        each_palette(|p| {
            let t = toast_theme(p);
            assert_eq!(t.card_fill, p.ground.to_color32());
            assert_eq!(t.error, p.danger.to_color32());
            assert_eq!(t.action_fill, p.cta.to_color32());
            assert!(
                egui_theme::contrast_ratio(p.ink, p.ground) >= 4.5,
                "текст тоста читается на карточке"
            );
            assert!(
                egui_theme::contrast_ratio(p.ink_dim, p.ground) >= 4.5,
                "пояснение (ink_dim) читается на карточке"
            );
            assert!(
                egui_theme::contrast_ratio(p.danger, p.ground) >= 3.0,
                "красный крестик различим на карточке (≥ 3:1, не текст)"
            );
            let ink = t.action_ink();
            assert!(
                egui_mods_core::color::contrast_ratio(ink, t.action_fill) >= 4.5,
                "кнопка действия читается"
            );
        });
    }

    /// Панель навигации: текст читается на фоне панели и на выбранной строке
    /// во всех паках, выбор — нейтральный сдвиг, не акцент; метрики не тронуты.
    #[cfg(all(feature = "nav", feature = "packs"))]
    #[test]
    fn nav_theme_has_readable_text_on_all_packs() {
        use egui_mods_core::color::contrast_ratio;
        each_palette(|p| {
            let s = nav_theme(p);
            let base = egui_nav::NavStyle::from_visuals(&egui_theme::visuals(p));
            for (who, c, min) in [
                ("fg", s.fg, 4.5),
                ("fg_hover", s.fg_hover, 4.5),
                ("fg_dim", s.fg_dim, 3.0),
            ] {
                for (on, bg) in [("bg", s.bg), ("selected_bg", s.selected_bg)] {
                    let r = contrast_ratio(c, bg);
                    assert!(r >= min, "{who} на {on}: {r:.2}:1 < {min}");
                }
            }
            assert!(
                contrast_ratio(s.fg_hover, s.bg) >= contrast_ratio(s.fg, s.bg),
                "hover не слабее покоя"
            );
            assert_eq!(s.bg, p.surface.to_color32());
            assert_ne!(s.selected_bg, s.accent);
            assert_ne!(s.selected_bg, s.bg);
            assert_eq!(s.line, p.hair.to_color32());
            assert_eq!(s.accent, p.accent.to_color32());
            assert_eq!(s.warn, p.warn.to_color32());
            assert_eq!(s.critical, p.danger.to_color32());
            // Размеры мост не меняет.
            let metrics = |x: &egui_nav::NavStyle| {
                [
                    x.row_height,
                    x.icon_size,
                    x.indent,
                    x.width,
                    x.mini_width,
                    x.min_width,
                    x.max_width,
                    x.header_height,
                    x.fade,
                    x.anim_secs,
                ]
            };
            assert_eq!(metrics(&s), metrics(&base));
            assert_eq!(
                (s.corner_radius, s.marker_width),
                (base.corner_radius, base.marker_width)
            );
        });
    }

    /// Круговая панель: форма стиля та же, что у `from_visuals` (метрики,
    /// время и непрозрачность не тронуты, числа конечны), цвета — из палитры
    /// и непрозрачны (кроме `fg_disabled` — порога нет, но тоже непрозрачен);
    /// состояния — сдвиг светлоты, не акцент.
    #[cfg(all(feature = "radial", feature = "packs"))]
    #[test]
    fn radial_theme_matches_from_visuals_shape() {
        each_palette(|p| {
            let s = radial_theme(p);
            let base = egui_radial::RadialStyle::from_visuals(&egui_theme::visuals(p));
            let metrics = |x: &egui_radial::RadialStyle| {
                [
                    x.node_size,
                    x.ring_radius,
                    x.hex_size,
                    x.hub_size,
                    x.chip_w,
                    x.chip_h,
                    x.chip_radius,
                    x.chip_spread_deg,
                    x.icon_size,
                    x.anim_secs,
                    x.stagger_ms,
                    x.fill_opacity,
                ]
            };
            assert_eq!(metrics(&s), metrics(&base), "метрики — как у from_visuals");
            assert!(metrics(&s).iter().all(|v| v.is_finite() && *v > 0.0));
            for (who, c) in [
                ("fg", s.fg),
                ("fg_hover", s.fg_hover),
                ("fg_dim", s.fg_dim),
                ("fg_disabled", s.fg_disabled),
                ("node_bg", s.node_bg),
                ("node_bg_hover", s.node_bg_hover),
                ("line", s.line),
                ("accent", s.accent),
                ("focus_ring", s.focus_ring),
                ("warn", s.warn),
                ("critical", s.critical),
                ("bg", s.bg),
            ] {
                assert!(c.is_opaque(), "{who} непрозрачен: {c:?}");
            }
            assert_eq!(s.bg, p.ground.to_color32());
            assert_eq!(s.node_bg, p.surface.to_color32());
            assert_eq!(s.node_bg_hover, p.widget_hover_fill());
            assert_ne!(s.node_bg_hover, s.node_bg, "наведение различимо");
            assert_ne!(s.node_bg_hover, s.accent, "наведение — не заливка акцентом");
            assert_eq!(s.line, p.outline().to_color32());
            assert!(s.track_color.is_opaque(), "track_color непрозрачен");
            assert_eq!(
                s.track_color,
                egui_radial::style::track_tone(s.line, s.bg),
                "трек — outline к ground"
            );
            assert_eq!(s.track_opacity, base.track_opacity);
            assert_eq!(s.warn, p.warn.to_color32());
            assert_eq!(s.critical, p.danger.to_color32());
            assert_eq!(s.focus_ring, s.fg_hover);
            assert_ne!(s.fg, s.fg_disabled);
            // Выключенный сектор колеса — тон `node_bg → bg` (`disabled_bg`
            // колеса): из непрозрачных он непрозрачен — сквозь сектор popup
            // не читается чужое содержимое (приёмка Task 20).
            let off = egui_mods_core::color::mix_toward(s.node_bg, s.bg, 0.4);
            assert!(
                off.is_opaque(),
                "выключенный тон колеса непрозрачен: {off:?}"
            );
            // Полная проверка контраста — `egui-radial/tests/contrast.rs`.
            let r = egui_mods_core::color::contrast_ratio(s.fg_hover, s.node_bg_hover);
            assert!(r >= 4.5, "fg_hover на наведённом узле: {r:.2}:1");
        });
    }

    /// Кнопки модалки (обычная, основная, опасная) читаются в покое и под
    /// курсором: ≥ 4.5:1 во всех паках и в стандартных `Visuals` egui.
    #[cfg(feature = "modal")]
    #[test]
    fn modal_buttons_meet_wcag() {
        use egui_modal::ButtonKind;
        use egui_mods_core::color::contrast_ratio;
        let check = |who: &str, t: &egui_modal::ModalTheme| {
            for kind in [ButtonKind::Default, ButtonKind::Primary, ButtonKind::Danger] {
                let c = t.button_colors(kind);
                for (state, bg) in [("покой", c.fill), ("hover", c.hover)] {
                    let r = contrast_ratio(c.ink, bg);
                    assert!(r >= 4.5, "{who}: {kind:?} ({state}) — {r:.2}:1");
                }
            }
        };
        check(
            "egui dark",
            &egui_modal::ModalTheme::from_visuals(&egui::Visuals::dark()),
        );
        check(
            "egui light",
            &egui_modal::ModalTheme::from_visuals(&egui::Visuals::light()),
        );
        #[cfg(feature = "packs")]
        each_palette(|p| {
            let t = modal_theme(p);
            check(
                if p.is_dark {
                    "тёмный пак"
                } else {
                    "светлый пак"
                },
                &t,
            );
            assert_eq!(t.primary, p.cta.to_color32());
            assert_eq!(t.card_fill, p.ground.to_color32());
        });
    }

    #[cfg(all(feature = "prof", feature = "packs"))]
    #[test]
    fn prof_bridge_maps_chrome_and_nested_themes() {
        each_palette(|p| {
            let t = prof_theme(p);
            // Строки — не палитра: мост их не трогает, язык — у приложения.
            assert_eq!(t.strings, egui_prof::ProfStrings::ru());
            let en = prof_theme(p).with_strings(egui_prof::ProfStrings::en());
            assert_eq!(en.strings, egui_prof::ProfStrings::en());
            assert_eq!(en.bg, t.bg);
            assert_eq!(t.bg, p.ground.to_color32());
            assert_eq!(t.text, p.ink.to_color32());
            assert_eq!(t.accent, p.accent.to_color32());
            assert_eq!(t.frame_over_budget, p.danger.to_color32());
            // Вложенные темы — те же, что дают самостоятельные мосты.
            assert_eq!(t.table.bg, table_theme(p).bg);
            // Текст панели читается на её фоне (WCAG AA).
            assert!(egui_theme::contrast_ratio(p.ink, p.ground) >= 4.5);
            assert!(egui_theme::contrast_ratio(p.muted, p.surface) >= 4.5);
            // Пометки ограничений записи (семантика пресета) читаются на
            // фонах панели, таблицы и подсказок.
            for (what, bg) in [("ground", p.ground), ("surface", p.surface)] {
                let r = egui_mods_core::color::contrast_ratio(t.restricted, bg.to_color32());
                assert!(r >= 4.5, "restricted на {what}: {r:.2}:1");
                // Ожидание блокировки — и полоса, и ссылка в подробностях.
                let r = egui_mods_core::color::contrast_ratio(t.lock_wait, bg.to_color32());
                assert!(r >= 4.5, "lock_wait на {what}: {r:.2}:1");
                // Память: пик, утечки и освобождения — текст (AA), линии
                // дорожек памяти — графика (3:1).
                for (name, c) in [
                    ("mem_peak", t.mem_peak),
                    ("mem_leak", t.mem_leak),
                    ("mem_free", t.mem_free),
                    ("mem_live", t.mem_live),
                    ("mem_unknown", t.mem_unknown),
                ] {
                    let r = egui_mods_core::color::contrast_ratio(c, bg.to_color32());
                    assert!(r >= 4.5, "{name} на {what}: {r:.2}:1");
                }
                for (i, c) in std::iter::once(t.mem_line).chain(t.mem_pools).enumerate() {
                    let r = egui_mods_core::color::contrast_ratio(c, bg.to_color32());
                    assert!(r >= 3.0, "линия памяти #{i} на {what}: {r:.2}:1");
                }
            }
            // Стеки и исходник: подписи кадров и счётчики строк читаются на
            // фонах панели и таблицы; текст таблицы — на подсветке строки;
            // подсветка отлична от фона и выделения таблицы.
            for (what, bg) in [
                ("ground", p.ground.to_color32()),
                ("surface", p.surface.to_color32()),
                ("table.bg", t.table.bg),
            ] {
                for (name, c) in [
                    ("stack_inline", t.stack_inline),
                    ("stack_unresolved", t.stack_unresolved),
                    ("source_count", t.source_count),
                ] {
                    let r = egui_mods_core::color::contrast_ratio(c, bg);
                    assert!(r >= 4.5, "{name} на {what}: {r:.2}:1");
                }
            }
            // Живой вид и оси: чернила плашек читаются на плашке, подписи
            // осей — на фонах дорожек, засечка «обрезано» видна на фоне
            // полосы кадров.
            let r = egui_mods_core::color::contrast_ratio(t.live_badge_ink, t.live_badge);
            assert!(r >= 4.5, "чернила плашки живого вида: {r:.2}:1");
            for (what, bg) in [
                ("lane_bg", t.lane_bg),
                ("lane_bg_alt", t.lane_bg_alt),
                ("frame_bar_bg", t.frame_bar_bg),
            ] {
                let r = egui_mods_core::color::contrast_ratio(t.axis_text, bg);
                assert!(r >= 4.5, "axis_text на {what}: {r:.2}:1");
            }
            let r = egui_mods_core::color::contrast_ratio(t.frame_clipped, t.frame_bar_bg);
            assert!(r >= 3.0, "засечка «обрезано»: {r:.2}:1");
            // Камера: ручки рамки окна миникарты видны на её фоне.
            let r = egui_mods_core::color::contrast_ratio(t.minimap_handle, t.minimap_bg);
            assert!(r >= 3.0, "ручки рамки миникарты: {r:.2}:1");
            // Выделение и навигация: края выделения и курсор времени видны
            // на фонах дорожек, полосы кадров и миникарты; флажки читаются
            // на линейке.
            for (what, bg) in [
                ("lane_bg", t.lane_bg),
                ("lane_bg_alt", t.lane_bg_alt),
                ("frame_bar_bg", t.frame_bar_bg),
                ("minimap_bg", t.minimap_bg),
            ] {
                for (name, c) in [
                    ("selection_edge", t.selection_edge),
                    ("cursor_line", t.cursor_line),
                ] {
                    let r = egui_mods_core::color::contrast_ratio(c, bg);
                    assert!(r >= 3.0, "{name} на {what}: {r:.2}:1");
                }
            }
            let r = egui_mods_core::color::contrast_ratio(t.flag, t.ruler_bg);
            assert!(r >= 4.5, "флажки на линейке: {r:.2}:1");
            assert!(t.selection_fill.a() < 255, "заливка выделения прозрачна");
            let r = egui_mods_core::color::contrast_ratio(t.table.fg, t.source_line_bg);
            assert!(r >= 4.5, "текст таблицы на подсветке строки: {r:.2}:1");
            assert_ne!(t.source_line_bg, t.table.bg);
            assert_ne!(t.stack_inline, t.table.fg, "встроенные кадры отличимы");
            // Полировка (этап 4): ручки окна на полосе кадров, линии графиков и счётчиков (и
            // точка значения под курсором) видны на фонах дорожек.
            let r = egui_mods_core::color::contrast_ratio(t.minimap_handle, t.frame_bar_bg);
            assert!(r >= 3.0, "ручки окна на полосе кадров: {r:.2}:1");
            for (what, bg) in [("lane_bg", t.lane_bg), ("lane_bg_alt", t.lane_bg_alt)] {
                for (name, c) in [("plot_line", t.plot_line), ("counter_line", t.counter_line)] {
                    let r = egui_mods_core::color::contrast_ratio(c, bg);
                    assert!(r >= 3.0, "{name} на {what}: {r:.2}:1");
                }
            }
            // Пулы различимы между собой.
            for (i, a) in t.mem_pools.iter().enumerate() {
                for b in &t.mem_pools[i + 1..] {
                    assert_ne!(a, b, "цвета пулов совпали");
                }
            }
        });
    }

    #[cfg(all(feature = "dock", feature = "packs"))]
    #[test]
    fn dock_bridge_maps_chrome_and_nested_themes() {
        each_palette(|p| {
            let t = dock_theme(p);
            assert_eq!(t.bg, p.ground.to_color32());
            // Единый источник: тело панели = заливка активной вкладки.
            assert_eq!(t.content_bg, t.tabs.active_bg);
            // Скин контекстного меню — общий мост.
            assert_eq!(t.overlay, overlay_skin(p));
            assert_eq!(
                t.splitter,
                egui_theme::readable_on(p.hair, &[p.ground, p.surface, p.well], 3.0).to_color32()
            );
            let rest = egui_theme::Rgba8::rgb(t.splitter.r(), t.splitter.g(), t.splitter.b());
            for background in [p.ground, p.surface, p.well] {
                assert!(egui_theme::contrast_ratio(rest, background) >= 3.0);
            }
            assert_eq!(t.splitter_active, p.accent.to_color32());
            assert_eq!(t.drop_preview_fill, p.selection_fill());
            // Состояния различимы.
            assert_ne!(t.splitter, t.splitter_hover);
            assert_ne!(t.splitter_hover, t.splitter_active);
            assert_ne!(t.target_bg, t.target_hover_bg);
            // Схема на кнопке цели и текст пустого дока читаются (WCAG AA).
            assert!(egui_theme::contrast_ratio(p.ink_dim, p.surface) >= 4.5);
            assert!(egui_theme::contrast_ratio(p.ink_dim, p.ground) >= 4.5);
            // Вложенные темы — те же, что дают самостоятельные мосты.
            assert_eq!(t.tabs.accent, tab_theme(p).accent);
            assert_eq!(t.window.body_bg, window_theme(p).body_bg);
        });
    }

    /// Набор мостов — ровно то, что дают самостоятельные функции той же
    /// палитры: рассинхрона между виджетами нет.
    #[cfg(all(feature = "widgets", feature = "packs"))]
    #[test]
    fn widget_themes_bundle_matches_individual_bridges() {
        let dbg = |x: &dyn std::fmt::Debug| format!("{x:?}");
        each_palette(|p| {
            let w = WidgetThemes::from_palette(p);
            assert_eq!(dbg(&w.hex), dbg(&hex_theme(p)));
            assert_eq!(dbg(&w.listing), dbg(&listing_theme(p)));
            assert_eq!(dbg(&w.graph), dbg(&graph_theme(p)));
            assert_eq!(dbg(&w.table), dbg(&table_theme(p)));
            assert_eq!(w.tabs, tab_theme(p));
            assert_eq!(w.window, window_theme(p));
            assert_eq!(w.modal, modal_theme(p));
            assert_eq!(w.toast, toast_theme(p));
            assert_eq!(w.nav, nav_theme(p));
            assert_eq!(w.radial, radial_theme(p));
            assert_eq!(dbg(&w.prof), dbg(&prof_theme(p)));
            assert_eq!(dbg(&w.dock), dbg(&dock_theme(p)));
            // Все мосты — из одной палитры: акцент один и тот же.
            let accent = p.accent.to_color32();
            assert_eq!(w.hex.accent, accent);
            assert_eq!(w.tabs.accent, accent);
            assert_eq!(w.dock.splitter_active, accent);
        });
    }
}
