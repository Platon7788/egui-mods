//! Строка состояния (спека §7.2, §7.4): название и живая часть внизу
//! квадрата; если её закрывают чипы нижнего узла — вверху.

use std::fmt;

use egui::{Align2, Rect};

use super::text::{TEXT_NO_VALUE, text, text_fmt};
use super::{EDGE, Scene, TEXT_BACK, TEXT_FREE_SLOT, TEXT_MORE, mul};
use crate::engine::controls::ValueText;
use crate::engine::frame::{StatusLive, StatusTitle, status};
use crate::geom::{Class, Shape};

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

/// Чипы (итоговые формы) заходят в полосу строки состояния внизу квадрата.
fn status_hits_chips<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    chips: &[Shape],
    small: f32,
    big: f32,
) -> bool {
    let (k, sq) = (sc.k, sc.inp.square);
    if sc.frame.chips.is_empty() || !sq.is_finite() {
        return false;
    }
    let bottom = sq.bottom() - 12.0 * k;
    let h = big * 1.3 + small * 1.3 + 2.0 * k;
    let half = STATUS_HALF_W * k;
    let band = Rect::from_min_max(
        egui::pos2(sc.center.x - half, bottom - h),
        egui::pos2(sc.center.x + half, bottom),
    );
    chips.iter().any(|s| s.bounds().intersects(band))
}

/// Строка состояния внизу квадрата (название и живая часть); если её
/// закрывают чипы нижнего узла — вверху квадрата.
pub(super) fn paint_status<A>(sc: &Scene<'_, '_, '_, '_, A>, chips: &[Shape], expand: f32) {
    let (p, st, k, sq, tc) = (sc.painter, sc.st, sc.k, sc.inp.square, sc.tc);
    let (title, live) = status_texts(sc);
    let a = expand * sc.fade;
    let max_w = sq.width() - 2.0 * EDGE * k;
    let small = (12.0 * k).max(9.0);
    let big = (14.0 * k).max(10.0);
    let tiny = sc.inp.class == Class::Tiny;
    let (fg, dim) = (mul(st.fg, a), mul(st.fg_dim, a));
    if status_hits_chips(sc, chips, small, big) {
        // Чипы нижнего узла легли на строку состояния — она уходит наверх
        // квадрата (сверху в этот момент свободно: чипы — у одного узла).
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
