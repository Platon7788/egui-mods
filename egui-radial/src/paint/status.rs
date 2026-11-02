//! Строка состояния (спека §7.2, §7.4): название и живая часть внизу
//! квадрата; если её закрывают чипы нижнего узла или соты сдвинутого вниз
//! поля — вверху.

use std::fmt;

use egui::{Align2, Rect};

use super::text::{TEXT_NO_VALUE, text, text_fmt};
use super::{EDGE, Scene, TEXT_BACK, TEXT_FREE_SLOT, TEXT_MORE, mul};
use crate::arrange::HEX_DRAW;
use crate::engine::controls::ValueText;
use crate::engine::frame::{StatusLive, StatusTitle, status};
use crate::geom::{Class, Shape};
use crate::view::ViewKind;

const TEXT_PICK: &str = "Выберите пункт";
const TEXT_PICK_HINT: &str = "наведите или нажмите";
const TEXT_ON: &str = "Вкл";
const TEXT_OFF: &str = "Выкл";
const TEXT_NOTHING: &str = "Ничего не найдено";
/// Префикс числа совпадений на других страницах (циклический узел).
const TEXT_MATCHES_ELSEWHERE: &str = "совпадений на других страницах: ";

/// Полуширина полосы строки состояния для проверки столкновения с чипами
/// (pt при 480; типичная подпись, а не вся ширина квадрата).
const STATUS_HALF_W: f32 = 80.0;

/// Зазор гистерезиса строки состояния поля, pt при 480: вверху она
/// остаётся, пока соты не отойдут от нижней полосы на столько (без дрожи
/// туда-обратно, когда тяга ведёт поле у самой границы).
const STATUS_HYSTERESIS: f32 = 6.0;
/// √3: ширина шестигранника острием вверх — `√3·S`.
const SQRT_3: f32 = 1.732_050_8;

/// Полоса строки состояния: внизу (`top = false`) или вверху квадрата,
/// расширенная на `margin`.
fn status_band<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    small: f32,
    big: f32,
    top: bool,
    margin: f32,
) -> Rect {
    let (k, sq) = (sc.k, sc.inp.square);
    let h = big * 1.3 + small * 1.3 + 2.0 * k;
    let half = STATUS_HALF_W * k;
    let (y0, y1) = if top {
        let t = sq.top() + 12.0 * k;
        (t, t + h)
    } else {
        let b = sq.bottom() - 12.0 * k;
        (b - h, b)
    };
    Rect::from_min_max(
        egui::pos2(sc.center.x - half, y0),
        egui::pos2(sc.center.x + half, y1),
    )
    .expand(margin)
}

/// Чипы (итоговые формы) заходят в полосу строки состояния внизу квадрата.
fn status_hits_chips<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    chips: &[Shape],
    small: f32,
    big: f32,
) -> bool {
    if sc.frame.chips.is_empty() || !sc.inp.square.is_finite() {
        return false;
    }
    let band = status_band(sc, small, big, false, 0.0);
    chips.iter().any(|s| s.bounds().intersects(band))
}

/// Нарисованные соты поля (места и заглушки, 93 % клетки, без лупы)
/// заходят в полосу `band`.
fn cells_hit(slots: &[crate::arrange::Slot], cells: &[Shape], band: Rect) -> bool {
    let drawn = |s: &Shape| match *s {
        Shape::Hex { c, s } => {
            Rect::from_center_size(c, egui::vec2(SQRT_3 * s, 2.0 * s) * HEX_DRAW)
        }
        _ => s.bounds(),
    };
    slots
        .iter()
        .map(|sl| &sl.shape)
        .chain(cells)
        .any(|s| drawn(s).intersects(band))
}

/// Строка состояния поля сот — вверху (R7: поле сдвинуто вниз, соты легли
/// на нижнюю полосу, верхняя свободна). С гистерезисом: решение прошлого
/// кадра `top` держится, пока не станет очевидно другое.
fn field_status_top<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    cells: &[Shape],
    small: f32,
    big: f32,
    top: &mut bool,
) -> bool {
    if sc.inp.view != ViewKind::HexField || !sc.inp.square.is_finite() {
        *top = false;
        return false;
    }
    let hit =
        |up: bool, margin: f32| cells_hit(sc.slots, cells, status_band(sc, small, big, up, margin));
    let bottom_busy = hit(false, 0.0);
    let top_busy = hit(true, 0.0);
    *top = if *top {
        // Вверху: вниз — когда нижняя полоса свободна с запасом или верх
        // занят, а низ — нет.
        !(!hit(false, STATUS_HYSTERESIS * sc.k) || (top_busy && !bottom_busy))
    } else {
        bottom_busy && !top_busy
    };
    *top
}

/// Строка состояния внизу квадрата (название и живая часть); если её
/// закрывают чипы нижнего узла или соты сдвинутого поля (`cells` — заглушки
/// поля, `top` — решение прошлого кадра) — вверху квадрата.
pub(super) fn paint_status<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    chips: &[Shape],
    cells: &[Shape],
    top: &mut bool,
    expand: f32,
) {
    let (p, st, k, sq, tc) = (sc.painter, sc.st, sc.k, sc.inp.square, sc.tc);
    let (title, live) = status_texts(sc);
    let a = expand * sc.fade;
    let max_w = sq.width() - 2.0 * EDGE * k;
    let small = (12.0 * k).max(9.0);
    let big = (14.0 * k).max(10.0);
    let tiny = sc.inp.class == Class::Tiny;
    let (fg, dim) = (mul(st.fg, a), mul(st.fg_dim, a));
    let field_top = field_status_top(sc, cells, small, big, top);
    if status_hits_chips(sc, chips, small, big) || field_top {
        // Чипы нижнего узла или соты сдвинутого вниз поля легли на строку
        // состояния — она уходит наверх квадрата (сверху в этот момент
        // свободно: чипы — у одного узла, поле сдвинуто вниз).
        let top = sq.top() + 12.0 * k;
        let top = if top.is_finite() { top } else { 0.0 };
        let at = egui::pos2(sc.center.x, top);
        let r = text(tc, p, at, Align2::CENTER_TOP, title, big, None, fg, max_w);
        if !tiny {
            let y = if r.is_positive() {
                r.bottom() + 2.0 * k
            } else {
                top + big * 1.3 + 2.0 * k
            };
            let at = egui::pos2(sc.center.x, y);
            let args = format_args!("{live}");
            text_fmt(tc, p, at, Align2::CENTER_TOP, args, small, dim, max_w);
        }
        return;
    }
    let bottom = sq.bottom() - 12.0 * k;
    let bottom = if bottom.is_finite() { bottom } else { 0.0 };
    let base = egui::pos2(sc.center.x, bottom);
    let title_bottom = if tiny {
        bottom
    } else {
        let args = format_args!("{live}");
        let r = text_fmt(tc, p, base, Align2::CENTER_BOTTOM, args, small, dim, max_w);
        // Высота строки — по шрифту, даже если живой части нет.
        if r.is_positive() {
            r.top() - 2.0 * k
        } else {
            bottom - small * 1.3 - 2.0 * k
        }
    };
    let pos = egui::pos2(sc.center.x, title_bottom);
    text(
        tc,
        p,
        pos,
        Align2::CENTER_BOTTOM,
        title,
        big,
        None,
        fg,
        max_w,
    );
}

/// Название и живая часть строки состояния: цель под курсором или в фокусе,
/// затем выбранный и раскрытый узел (`frame::status`). Их же показывает
/// карточка хаба `HexOrbit`.
pub(super) fn status_texts<'r, A>(sc: &Scene<'_, '_, 'r, '_, A>) -> (&'r str, LiveText<'r>) {
    let focus = sc
        .inp
        .hovered
        .or(sc.inp.focus)
        .and_then(|key| sc.frame.resolve_key(key));
    let s = status(sc.radial, sc.frame, focus);
    let title = match s.title {
        StatusTitle::Label(l) => l,
        StatusTitle::More { .. } => TEXT_MORE,
        StatusTitle::BackToStart { .. } => TEXT_BACK,
        StatusTitle::FreeSlot => TEXT_FREE_SLOT,
        StatusTitle::None => TEXT_PICK,
    };
    (title, LiveText::of(&s.live, s.title, s.hint))
}

/// Живая часть строки состояния — для `Display` (в буфер кэша текстов, без
/// `String` на кадр).
#[derive(Clone, Copy, Debug)]
pub(super) enum LiveText<'s> {
    Str(&'s str),
    Value(ValueText),
    Percent(f32),
    Matches(usize),
}

impl<'s> LiveText<'s> {
    fn of(live: &StatusLive, title: StatusTitle<'_>, hint: Option<&'s str>) -> Self {
        match *live {
            StatusLive::NothingFound => Self::Str(TEXT_NOTHING),
            StatusLive::Toggle(on) => Self::Str(if on { TEXT_ON } else { TEXT_OFF }),
            StatusLive::Value {
                value: Some(v),
                step,
            } => Self::Value(ValueText { v, step }),
            StatusLive::Gauge(Some(v)) | StatusLive::Progress(v) => Self::Percent(v),
            StatusLive::Value { value: None, .. } | StatusLive::Gauge(None) => {
                Self::Str(TEXT_NO_VALUE)
            }
            StatusLive::None => match (hint, title) {
                (Some(h), _) => Self::Str(h),
                (None, StatusTitle::None) => Self::Str(TEXT_PICK_HINT),
                (None, StatusTitle::More { matches } | StatusTitle::BackToStart { matches })
                    if matches > 0 =>
                {
                    Self::Matches(matches)
                }
                _ => Self::Str(""),
            },
        }
    }
}

impl fmt::Display for LiveText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Str(s) => f.write_str(s),
            Self::Value(v) => v.fmt(f),
            Self::Percent(v) => write!(f, "{:.0} %", v * 100.0),
            Self::Matches(n) => write!(f, "{TEXT_MATCHES_ELSEWHERE}{n}"),
        }
    }
}
