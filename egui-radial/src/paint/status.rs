//! Строка состояния (спека §7.2, §7.4): название и живая часть внизу
//! квадрата; если её закрывают чипы нижнего узла или соты сдвинутого вниз
//! поля — вверху.

use std::fmt;

use egui::{Align2, Rect};
use egui_mods_core::text::Filled;

use super::text::{text, text_fmt};
use super::{EDGE, Scene, mul};
use crate::arrange::HEX_DRAW;
use crate::engine::frame::{Status, StatusLive, StatusTitle, status};
use crate::geom::{Class, Shape};
use crate::texts::{RadialTexts, Shown};
use crate::view::ViewKind;

/// Полуширина полосы строки состояния для проверки столкновения с чипами
/// (pt при 480; типичная подпись, а не вся ширина квадрата).
const STATUS_HALF_W: f32 = 80.0;

/// Зазор триггера Шмитта строки состояния поля (B3), pt при 480: вверх —
/// когда соты легли на нижнюю полосу, вниз — когда отошли от неё не меньше
/// чем на `max(1 px, 2·k)` (без дрожи у самой границы, но и без «залипания»
/// наверху на 6·k, как было).
const STATUS_CLEARANCE: f32 = 2.0;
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
    let clearance = (STATUS_CLEARANCE * sc.k).max(1.0 / sc.painter.pixels_per_point().max(0.1));
    let bands = Bands {
        bottom_busy: hit(false, 0.0),
        bottom_clear: !hit(false, clearance),
        top_busy: hit(true, 0.0),
        pan_rest: sc.inp.pan_rest,
    };
    *top = schmitt(*top, bands);
    *top
}

/// Что лежит на полосах строки состояния поля.
#[derive(Clone, Copy, Debug)]
struct Bands {
    /// Соты заходят в нижнюю полосу.
    bottom_busy: bool,
    /// Нижняя полоса свободна с зазором триггера.
    bottom_clear: bool,
    /// Соты заходят в верхнюю полосу.
    top_busy: bool,
    /// Сдвиг поля — ноль.
    pan_rest: bool,
}

/// Триггер Шмитта строки состояния поля (B3): `top` — решение прошлого
/// кадра. Внизу → вверх: нижняя полоса занята, верхняя свободна. Вверху →
/// вниз: нижняя свободна с зазором, или верх занят, а низ нет, или поле в
/// покое (сдвиг ноль) и низ не занят — память сбрасывается.
fn schmitt(top: bool, b: Bands) -> bool {
    if top {
        let down =
            b.bottom_clear || (b.top_busy && !b.bottom_busy) || (b.pan_rest && !b.bottom_busy);
        !down
    } else {
        b.bottom_busy && !b.top_busy
    }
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
pub(super) fn status_texts<'s, 'p: 's, 'r: 's, A>(
    sc: &Scene<'p, '_, 'r, '_, A>,
) -> (&'s str, LiveText<'s>) {
    let focus = sc
        .inp
        .hovered
        .or(sc.inp.focus)
        .and_then(|key| sc.frame.resolve_key(key));
    let s = status(sc.radial, sc.frame, focus);
    let t: &'p RadialTexts = sc.inp.texts;
    let title: &'s str = match s.title {
        StatusTitle::Label(l) => l,
        StatusTitle::More { .. } | StatusTitle::KidsMore { .. } => &t.more,
        StatusTitle::BackToStart { .. } => &t.back_to_start,
        StatusTitle::FreeSlot => &t.free_slot,
        StatusTitle::None => &t.pick,
    };
    let shortcut = s
        .shortcut
        .filter(|_| sc.inp.shortcut_hints)
        .map(|k| egui_mods_core::shortcut::format_shortcut(sc.painter.ctx(), &k));
    let live = LiveText {
        main: Live::of(&s, t),
        shortcut,
    };
    (title, live)
}

/// Живая часть строки состояния — для `Display` (в буфер кэша текстов, без
/// `String` на кадр; строку выделяет только включённая подпись сочетания).
#[derive(Clone, Debug)]
pub(super) struct LiveText<'s> {
    main: Live<'s>,
    /// Сочетание узла (`shortcut_hints`).
    shortcut: Option<String>,
}

/// Содержание живой части.
#[derive(Clone, Copy, Debug)]
enum Live<'s> {
    Str(&'s str),
    Value(Shown<'s>),
    /// Шаблон и число совпадений.
    Matches(&'s str, usize),
    /// Страница детей (R-C4): шаблон, страница с единицы, всего.
    KidsPage(&'s str, usize, usize),
}

impl<'s> Live<'s> {
    fn of(s: &Status<'s>, t: &'s RadialTexts) -> Self {
        match s.live {
            StatusLive::NothingFound => Self::Str(&t.nothing_found),
            StatusLive::Toggle(on) => Self::Str(if on { &t.on } else { &t.off }),
            StatusLive::Value { value, step } => {
                Self::Value(Shown::step(s.value_text, value, step))
            }
            StatusLive::Gauge(v) => Self::Value(Shown::part(s.value_text, v, t)),
            StatusLive::Progress(v) => Self::Value(Shown::part(None, Some(v), t)),
            StatusLive::None => match (s.hint, s.title) {
                (_, StatusTitle::KidsMore { page, pages }) => {
                    Self::KidsPage(&t.kids_page, page + 1, pages)
                }
                (Some(h), _) => Self::Str(h),
                (None, StatusTitle::None) => Self::Str(&t.pick_hint),
                (None, StatusTitle::More { matches } | StatusTitle::BackToStart { matches })
                    if matches > 0 =>
                {
                    Self::Matches(&t.matches_elsewhere, matches)
                }
                _ => Self::Str(""),
            },
        }
    }
}

impl fmt::Display for LiveText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.main {
            Live::Str(s) => f.write_str(s)?,
            Live::Value(v) => v.fmt(f)?,
            Live::Matches(template, n) => Filled {
                template,
                args: &[("n", n)],
            }
            .fmt(f)?,
            Live::KidsPage(template, page, pages) => Filled {
                template,
                args: &[("page", page), ("pages", pages)],
            }
            .fmt(f)?,
        }
        if let Some(k) = &self.shortcut {
            if !matches!(self.main, Live::Str("")) {
                f.write_str(" · ")?;
            }
            f.write_str(k)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B3: триггер Шмитта строки состояния — вверх только при занятом низе и
    /// свободном верхе; вниз — при зазоре, при занятом верхе и свободном низе
    /// и при покое поля без столкновения; иначе держит прошлое решение.
    #[test]
    fn schmitt_table() {
        for bits in 0..32u32 {
            let b = |i: u32| bits & (1 << i) != 0;
            let top = b(0);
            let bands = Bands {
                bottom_busy: b(1),
                bottom_clear: b(2) && !b(1),
                top_busy: b(3),
                pan_rest: b(4),
            };
            let got = schmitt(top, bands);
            let want = if top {
                !(bands.bottom_clear
                    || (bands.top_busy && !bands.bottom_busy)
                    || (bands.pan_rest && !bands.bottom_busy))
            } else {
                bands.bottom_busy && !bands.top_busy
            };
            assert_eq!(got, want, "{top} {bands:?}");
            // Без столкновения в покое — всегда внизу.
            if bands.pan_rest && !bands.bottom_busy {
                assert!(!got, "{top} {bands:?}: сброс в покое");
            }
            // Между порогами (низ не занят, но и не свободен с зазором) —
            // держит прошлое решение, если поле сдвинуто и верх свободен.
            if !bands.bottom_busy && !bands.bottom_clear && !bands.pan_rest && !bands.top_busy {
                assert_eq!(got, top, "{bands:?}: держит");
            }
        }
    }
}
