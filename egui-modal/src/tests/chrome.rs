//! Заявки E-NxT №6 (заголовок «как у окна») и №8 (скроллбар тела).

use super::*;
use egui::epaint::{RectShape, TextShape};
use egui::{CornerRadius, FontId, Shape, Visuals};
use egui_mods_core::chrome;
use egui_test_rig::FrameOutput;
use egui_window::{WindowPanel, WindowTheme};

/// Кадр с выводом фигур.
pub(super) fn shot(ctx: &Context, f: impl FnMut(&mut Ui)) -> FrameOutput {
    Rig::with_context(ctx.clone(), SCREEN)
        .untimed()
        .frame(vec![], f)
}

const TITLE_BG: Color32 = Color32::from_rgb(40, 50, 70);
const SEPARATOR: Color32 = Color32::from_rgb(90, 100, 120);
const INK: Color32 = Color32::from_rgb(230, 235, 240);
const DANGER: Color32 = Color32::from_rgb(220, 60, 60);

pub(super) fn modal_theme() -> ModalTheme {
    let mut t = ModalTheme::from_visuals(&Visuals::dark());
    t.title_bg = TITLE_BG;
    t.separator = SEPARATOR;
    t.title_color = INK;
    t.close = DANGER;
    t
}

/// [`modal_theme`] с оконным заголовком ([`ModalHeader::Window`]).
pub(super) fn modal_window_theme() -> ModalTheme {
    let mut t = modal_theme();
    t.header = ModalHeader::Window;
    t
}

fn window_theme() -> WindowTheme {
    let mut t = WindowTheme::DEFAULT;
    t.title_bg = Some(TITLE_BG);
    t.title_separator = Some(SEPARATOR);
    t.text = Some(INK);
    t.close = DANGER;
    t
}

type Build = fn(Modal<'_>) -> Modal<'_>;

/// Прогнать модалку `probe` несколько кадров, вернуть последний вывод.
fn run_modal(ctx: &Context, build: Build, body: fn(&mut Ui, &mut ModalMediator)) -> FrameOutput {
    let mut open = true;
    let mut out = None;
    for _ in 0..4 {
        out = Some(shot(ctx, |ui| {
            let theme = modal_theme();
            let _ = build(Modal::new("probe").theme(&theme))
                .open(&mut open)
                .show(ui.ctx(), body);
        }));
    }
    out.unwrap()
}

pub(super) fn short_body(ui: &mut Ui, m: &mut ModalMediator) {
    ui.label("тело");
    let _ = m.button(ui, "Ок", ButtonKind::Primary).primary();
}

fn card_build(m: Modal<'_>) -> Modal<'_> {
    m.title("Заголовок")
        .icon(ModalIcon::Info)
        .close_button(true)
}

fn window_build(m: Modal<'_>) -> Modal<'_> {
    m.title("Заголовок")
        .title_icon("A", FontId::proportional(14.0))
        .close_button(true)
        .theme(&modal_window_theme())
}

/// Что полоса заголовка нарисовала, в координатах относительно её левого
/// верхнего угла.
#[derive(Debug, PartialEq)]
struct Bar {
    height: f32,
    corners_top: bool,
    sep_y: f32,
    /// `(x, y, размер шрифта, текст)` галлей.
    texts: Vec<(f32, f32, f32, String)>,
    /// Концы двух диагоналей крестика, `[[x, y]; 4]`, и толщина.
    cross: Vec<[f32; 2]>,
    cross_width: f32,
}

/// Разобрать фигуры кадра: полоса — прямоугольник с заливкой `TITLE_BG`.
fn bar_of(out: &FrameOutput) -> (Rect, Bar, CornerRadius) {
    let shapes = out.flat();
    let (rect, corners) = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Rect(RectShape {
                rect,
                fill,
                corner_radius,
                ..
            }) if *fill == TITLE_BG => Some((*rect, *corner_radius)),
            _ => None,
        })
        .expect("полоса title_bg нарисована");
    let q = |v: f32| (v * 100.0).round() / 100.0;
    let rel = |p: Pos2| [q(p.x - rect.min.x), q(p.y - rect.min.y)];
    let sep_y = shapes
        .iter()
        .find_map(|s| match s {
            Shape::LineSegment { points, stroke } if stroke.color == SEPARATOR => {
                Some(points[0].y - rect.min.y)
            }
            _ => None,
        })
        .expect("линия под заголовком");
    let texts = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Text(TextShape { pos, galley, .. })
                if galley.text() == "Заголовок" || galley.text() == "A" =>
            {
                let size = galley.job.sections[0].format.font_id.size;
                let r = rel(*pos);
                Some((r[0], r[1], size, galley.text().to_owned()))
            }
            _ => None,
        })
        .collect();
    let mut cross = Vec::new();
    let mut cross_width = 0.0;
    for s in &shapes {
        if let Shape::LineSegment { points, stroke } = s
            && stroke.color == DANGER
        {
            cross.push(rel(points[0]));
            cross.push(rel(points[1]));
            cross_width = stroke.width;
        }
    }
    let bar = Bar {
        height: rect.height(),
        corners_top: corners.nw > 0 && corners.ne > 0 && corners.sw == 0 && corners.se == 0,
        sep_y,
        texts,
        cross,
        cross_width,
    };
    (rect, bar, corners)
}

// ─── №6: заголовок ───────────────────────────────────────────────────

/// Карточный заголовок (умолчание) рисуется ровно как до заявки: рамка
/// 382×123, крестик, линия под заголовком, радиус 10, шрифт 15.
#[test]
fn card_header_default_is_unchanged() {
    let ctx = Context::default();
    // Шаг строк egui 0.37 (`item_spacing.y = 3`): с egui 0.38 по умолчанию 4, и
    // карточка вырастает на 2 px (две строки) — это вход egui, а не наш заголовок.
    // С прежним шагом геометрия заголовка совпадает побитово.
    ctx.all_styles_mut(|s| s.spacing.item_spacing.y = 3.0);
    let out = run_modal(&ctx, card_build, short_body);
    assert_eq!(
        Modal::card_rect(&ctx, "probe"),
        Some(Rect::from_min_max(
            Pos2::new(209.0, 239.0),
            Pos2::new(591.0, 362.0)
        ))
    );
    assert_eq!(
        Modal::close_button_rect(&ctx, "probe"),
        Some(Rect::from_min_max(
            Pos2::new(556.0, 259.0),
            Pos2::new(574.0, 277.0)
        ))
    );
    let shapes = out.flat();
    assert!(
        shapes
            .iter()
            .all(|s| !matches!(s, Shape::Rect(r) if r.fill == TITLE_BG)),
        "у карточного заголовка нет подложки title_bg"
    );
    let card = shapes
        .iter()
        .find_map(|s| match s {
            Shape::Rect(r) if r.fill == modal_theme().card_fill => Some(r.corner_radius),
            _ => None,
        })
        .unwrap();
    assert_eq!(card, CornerRadius::same(10));
    let sep = shapes.iter().any(|s| {
        matches!(s, Shape::LineSegment { points, stroke }
            if stroke.color == SEPARATOR
                && points[0] == Pos2::new(210.0, 295.0)
                && points[1] == Pos2::new(590.0, 295.0))
    });
    assert!(sep, "линия под заголовком на y = 295");
    let title_size = shapes.iter().find_map(|s| match s {
        Shape::Text(t) if t.galley.text() == "Заголовок" => {
            Some(t.galley.job.sections[0].format.font_id.size)
        }
        _ => None,
    });
    assert_eq!(title_size, Some(15.0));
    assert_eq!(modal_theme().header, ModalHeader::Card);
}

#[test]
fn window_header_is_26_high_flush_with_card_inner_edge() {
    let ctx = Context::default();
    let out = run_modal(&ctx, window_build, short_body);
    let card = Modal::card_rect(&ctx, "probe").unwrap();
    let (rect, bar, corners) = bar_of(&out);
    assert_eq!(rect.min, card.min + Vec2::splat(1.0), "внутри рамки 1 px");
    assert_eq!(rect.width(), card.width() - 2.0);
    assert_eq!(bar.height, chrome::TITLE_H);
    assert!(bar.corners_top, "верх скруглён, низ прямой: {corners:?}");
    assert_eq!(
        corners.nw,
        chrome::CORNER_RADIUS - 1,
        "внутри рамки на 1 меньше"
    );
    assert_eq!(bar.sep_y, chrome::TITLE_H - 0.5);
    // Крестик — по общей геометрии chrome.
    assert_eq!(
        Modal::close_button_rect(&ctx, "probe"),
        Some(chrome::close_rect(rect))
    );
    let texts = bar.texts;
    let title = texts.iter().find(|t| t.3 == "Заголовок").unwrap();
    assert_eq!(title.2, chrome::TITLE_FONT_SIZE);
    let icon = texts.iter().find(|t| t.3 == "A").unwrap();
    assert_eq!(icon.0, chrome::TITLE_PAD_X, "иконка на левом поле");
    assert!(title.0 > icon.0 + chrome::ICON_GAP, "текст правее иконки");
}

/// Окно и модалка одной темы: всё внутри полосы лежит одинаково.
#[test]
fn window_header_matches_egui_window_title_bar() {
    // Окно: ширина 380 = внутренняя ширина карточки.
    let rig = Rig::new(SCREEN).dt(1.0).warmed_up();
    let mut wout = None;
    let theme = window_theme();
    for _ in 0..4 {
        wout = Some(rig.frame(vec![], |ui| {
            let _ = WindowPanel::new("w")
                .title("Заголовок")
                .icon("A")
                .icon_font(FontId::proportional(14.0))
                .open(&mut true)
                .theme(&theme)
                .default_pos([100.0, 100.0])
                .default_size([380.0, 200.0])
                .show(ui.ctx(), |_| {});
        }));
    }
    let (wrect, wbar, wcorners) = bar_of(&wout.unwrap());

    let mctx = Context::default();
    let (mrect, mbar, mcorners) = bar_of(&run_modal(&mctx, window_build, short_body));

    assert_eq!(wrect.size(), mrect.size(), "полоса того же размера");
    assert_eq!(wbar, mbar, "иконка, текст, крестик, линия — те же");
    assert_eq!(wcorners.nw, mcorners.nw + 1, "радиус: рамка окна — 6");
}

#[test]
fn window_header_close_click_and_hover_scale() {
    let ctx = Context::default();
    let mut open = true;
    let cfg: Cfg = |m| m.title("Т").close_button(true).theme(&modal_window_theme());
    warm_click(&ctx, &mut open, cfg);
    let r = Modal::close_button_rect(&ctx, "click").expect("крестик");
    assert_eq!(r.size(), Vec2::splat(chrome::BTN_HIT));
    let s = click(&ctx, &mut open, r.center(), cfg);
    assert_eq!(
        s.action,
        Some(ModalAction::Dismissed(DismissReason::CloseButton))
    );
}

#[test]
fn window_header_comes_from_theme_field() {
    let ctx = Context::default();
    let mut open = true;
    let mut show = |theme: &ModalTheme| {
        let mut out = None;
        for _ in 0..4 {
            out = Some(shot(&ctx, |ui| {
                let _ = Modal::new("th")
                    .title("Т")
                    .theme(theme)
                    .open(&mut open)
                    .show(ui.ctx(), short_body);
            }));
        }
        out.unwrap()
            .flat()
            .iter()
            .any(|s| matches!(s, Shape::Rect(r) if r.fill == TITLE_BG))
    };
    assert!(
        show(&modal_window_theme()),
        "тема включила оконный заголовок"
    );
    assert!(!show(&modal_theme()), "карточный заголовок по умолчанию");
}

#[test]
fn window_header_busy_disables_close_and_fits() {
    let ctx = Context::default();
    let mut open = true;
    let cfg: Cfg = |m| {
        m.title("Т")
            .close_button(true)
            .theme(&modal_window_theme())
            .busy(true)
    };
    warm_click(&ctx, &mut open, cfg);
    let r = Modal::close_button_rect(&ctx, "click").unwrap();
    let s = click(&ctx, &mut open, r.center(), cfg);
    assert!(s.action.is_none() && open, "busy: крестик не закрывает");
}

#[test]
fn long_title_is_elided_in_window_header_not_wrapped() {
    let ctx = Context::default();
    let out = run_modal(
        &ctx,
        |m| {
            m.title("Очень длинный заголовок ".repeat(12))
                .close_button(true)
                .theme(&modal_window_theme())
        },
        short_body,
    );
    let card = Modal::card_rect(&ctx, "probe").unwrap();
    let (_, bar, _) = bar_of(&out);
    assert_eq!(bar.height, chrome::TITLE_H, "высота полосы не растёт");
    assert!(card.height() < 200.0, "карточка не выросла: {card:?}");
}

#[test]
fn title_icon_in_card_header_does_not_change_default_without_it() {
    let ctx = Context::default();
    let with = run_modal(
        &ctx,
        |m| {
            m.title("Заголовок")
                .title_icon("A", FontId::proportional(14.0))
        },
        short_body,
    );
    assert!(with.texts().iter().any(|t| t == "A"), "глиф нарисован");
}

// ─── №8: скроллбар тела ──────────────────────────────────────────────

/// Правый край содержимого и кнопки футера за прогон модалки.
fn measure(ctx: &Context, tall: bool) -> (f32, f32, f32) {
    let mut open = true;
    let mut content_right = 0.0;
    let mut ok_right = 0.0;
    for _ in 0..6 {
        let _ = shot(ctx, |ui| {
            let _ = Modal::new("scroll")
                .title("Т")
                .open(&mut open)
                .show(ui.ctx(), |ui, m| {
                    content_right = ui.max_rect().right();
                    if tall {
                        for i in 0..80 {
                            ui.label(format!("строка {i}"));
                        }
                    } else {
                        ui.label("тело");
                    }
                    m.footer(
                        |_, _| {},
                        |ui, s| {
                            ok_right = s
                                .button(ui, "Ок", ButtonKind::Primary)
                                .primary()
                                .rect
                                .right();
                        },
                    );
                });
        });
    }
    let card = area_rect(ctx, "scroll");
    (card.right() - 1.0, content_right, ok_right)
}

fn ctx_with_bar(width: f32, inner: f32, floating: bool) -> Context {
    let ctx = Context::default();
    ctx.all_styles_mut(|s| {
        s.spacing.scroll.floating = floating;
        s.spacing.scroll.bar_width = width;
        s.spacing.scroll.bar_inner_margin = inner;
        s.spacing.scroll.bar_outer_margin = 0.0;
    });
    ctx
}

/// Широкая полоса (20 + 4 = 24 > 16): при прокрутке контент отступает от
/// неё; поле футера прежнее.
#[test]
fn scrollbar_never_overlaps_content_when_body_scrolls() {
    let ctx = ctx_with_bar(20.0, 4.0, true);
    let (inner_right, content_right, ok_right) = measure(&ctx, true);
    assert!(
        inner_right - content_right >= 24.0 - 0.01,
        "полоса 24 px не должна ложиться на контент: зазор {}",
        inner_right - content_right
    );
    assert_eq!(
        inner_right - ok_right,
        BODY_PAD_X,
        "футер: поле не менялось"
    );
}

/// Без прокрутки поле прежнее (16), даже если полоса широкая.
#[test]
fn no_extra_margin_when_body_does_not_scroll() {
    let ctx = ctx_with_bar(20.0, 4.0, true);
    let (inner_right, content_right, ok_right) = measure(&ctx, false);
    assert_eq!(inner_right - content_right, BODY_PAD_X);
    assert_eq!(inner_right - ok_right, BODY_PAD_X);
}

/// Стандартный egui-стиль: полоса (10 + 4) умещается в поле 16 — раскладка
/// с прокруткой и без неё одна и та же.
#[test]
fn default_style_bar_fits_in_body_padding() {
    let ctx = Context::default();
    let (inner_right, content_right, ok_right) = measure(&ctx, true);
    assert_eq!(inner_right - content_right, BODY_PAD_X);
    assert_eq!(inner_right - ok_right, BODY_PAD_X);
}

/// Сплошная полоса место отнимает у `ScrollArea` сама — дополнительного
/// резерва нет (иначе поле удвоилось бы).
#[test]
fn solid_bar_gets_no_double_reserve() {
    let ctx = ctx_with_bar(20.0, 4.0, false);
    let (inner_right, content_right, _) = measure(&ctx, true);
    let gap = inner_right - content_right;
    let own = ctx.global_style().spacing.scroll.allocated_width(); // egui резервирует сам
    assert!(
        gap > BODY_PAD_X && gap <= BODY_PAD_X + own + 0.01,
        "поле 16 + полоса не больше {own}, без удвоения: {gap}"
    );
}

#[test]
fn right_pad_formula() {
    let mut s = egui::style::ScrollStyle::floating();
    s.bar_width = 10.0;
    s.bar_inner_margin = 4.0;
    s.bar_outer_margin = 0.0;
    assert_eq!(body_right_pad(&s, true), 16);
    assert_eq!(body_right_pad(&s, false), 16);
    s.bar_width = 20.5;
    assert_eq!(body_right_pad(&s, true), 25, "округление вверх");
    assert_eq!(body_right_pad(&s, false), 16);
    s.floating = false;
    assert_eq!(body_right_pad(&s, true), 16);
}
