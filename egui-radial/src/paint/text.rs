//! Тексты панели: кэш галлей по содержимому и шрифту, значки, бейджи, лицо
//! шага.
//!
//! Кэш (Task 18). Галлея egui сама кэшируется по `LayoutJob`, но чтобы её
//! спросить, нужен `LayoutJob` с владеющей строкой и вектором секций — два
//! выделения на каждый текст каждого кадра (значок, подпись, бейдж, значение
//! шага, строка состояния). [`TextCache`] хранит `Arc<Galley>` по хешу
//! (текст, шрифт, ширина обрезки): попадание — ни одного выделения; числа
//! форматируются в переиспользуемый буфер.
//!
//! Сброс. Галлея ссылается на места глифов в атласе шрифтов: egui чистит
//! атлас (заполнен больше чем на 80 %, смена `pixels_per_point`, шрифтов,
//! политики недостающих глифов) и вместе с ним свой кэш галлей. Признак
//! сброса — «зонд»: пустая галлея, которую кэш egui держит, пока её
//! спрашивают каждый кадр. Другой `Arc` — кэш egui сброшен (или панель
//! пропустила кадр) — сбрасываем и свой. Сам зонд не выделяет памяти:
//! пустой `LayoutJob` без секций.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, vec2};

use super::{ink, mul};
use crate::engine::controls::ValueText;
use crate::geom;
use crate::model::{Badge, Glyph};
use crate::style::RadialStyle;

/// Тексты не нужные столько кадров подряд выбрасываются.
const KEEP_PASSES: u64 = 120;
/// Предел записей: больше — кэш очищается целиком (враждебные данные).
const MAX_ENTRIES: usize = 2048;

/// Хешер для ключей, которые уже являются хешем (`u64` как есть).
#[derive(Clone, Copy, Debug, Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        // Ключи — только `u64` (`write_u64`); на всякий случай — FNV-1a.
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v;
    }
}

#[derive(Clone, Debug)]
struct Entry {
    galley: Arc<Galley>,
    /// Последний кадр рисования, где текст понадобился.
    used: u64,
}

/// Кэш галлей экземпляра (живёт в памяти рисования).
#[derive(Clone, Debug, Default)]
pub(crate) struct TextCache {
    map: HashMap<u64, Entry, BuildHasherDefault<KeyHasher>>,
    /// Зонд сброса кэша egui (см. модуль).
    probe: Option<Arc<Galley>>,
    /// Номер кадра рисования.
    pass: u64,
    /// Буфер форматирования чисел.
    buf: String,
}

impl TextCache {
    /// Начало кадра рисования: сверить зонд, сбросить кэш при сбросе egui.
    pub(crate) fn begin(&mut self, painter: &Painter) {
        let probe = painter.layout_job(LayoutJob::default());
        if !self.probe.as_ref().is_some_and(|p| Arc::ptr_eq(p, &probe)) {
            self.map.clear();
            self.probe = Some(probe);
        }
        self.pass = self.pass.wrapping_add(1);
        if self.pass.is_multiple_of(KEEP_PASSES) || self.map.len() > MAX_ENTRIES {
            let pass = self.pass;
            self.map
                .retain(|_, e| pass.wrapping_sub(e.used) < KEEP_PASSES);
            if self.map.len() > MAX_ENTRIES {
                self.map.clear();
            }
        }
    }

    /// Галлея однострочного текста `s` шрифтом `font`, обрезанная
    /// многоточием по `max_w` (не конечная — без обрезки). Цвет —
    /// заглушка: смена цвета (наведение, прозрачность) галлею не меняет.
    pub(crate) fn galley(
        &mut self,
        painter: &Painter,
        s: &str,
        font: &FontId,
        max_w: f32,
    ) -> Arc<Galley> {
        // egui сам округляет ширину переноса до целого — так же и ключ.
        let wrap = if max_w.is_finite() {
            max_w.max(1.0).round()
        } else {
            f32::INFINITY
        };
        let key = egui::epaint::util::hash((s, font, wrap.to_bits()));
        if let Some(e) = self.map.get_mut(&key)
            && e.galley.job.text == s
        {
            e.used = self.pass;
            return Arc::clone(&e.galley);
        }
        let mut job =
            LayoutJob::simple_singleline(s.to_owned(), font.clone(), Color32::PLACEHOLDER);
        if wrap.is_finite() {
            job.wrap = TextWrapping::truncate_at_width(wrap);
        }
        let galley = painter.layout_job(job);
        self.map.insert(
            key,
            Entry {
                galley: Arc::clone(&galley),
                used: self.pass,
            },
        );
        galley
    }

    /// Как [`Self::galley`], текст — из форматирования (в буфер кэша, без
    /// выделения после первого роста).
    pub(crate) fn galley_fmt(
        &mut self,
        painter: &Painter,
        args: std::fmt::Arguments<'_>,
        font: &FontId,
        max_w: f32,
    ) -> Arc<Galley> {
        let mut buf = std::mem::take(&mut self.buf);
        buf.clear();
        let _ = buf.write_fmt(args);
        let g = self.galley(painter, &buf, font, max_w);
        self.buf = buf;
        g
    }

    /// Галлея текста `s` в несколько строк: перенос по словам на ширину
    /// `max_w`, не больше `rows` строк (лишнее — многоточием), строки по
    /// центру (`Galley::rect` центрован на `x = 0`). Карточка хаба сот.
    pub(crate) fn galley_wrapped(
        &mut self,
        painter: &Painter,
        s: &str,
        font: &FontId,
        max_w: f32,
        rows: usize,
    ) -> Arc<Galley> {
        let wrap = if max_w.is_finite() {
            max_w.max(1.0).round()
        } else {
            f32::INFINITY
        };
        let rows = rows.max(1);
        let key = egui::epaint::util::hash(("wrapped", s, font, wrap.to_bits(), rows));
        if let Some(e) = self.map.get_mut(&key)
            && e.galley.job.text == s
        {
            e.used = self.pass;
            return Arc::clone(&e.galley);
        }
        let mut job = LayoutJob::single_section(
            s.to_owned(),
            egui::TextFormat::simple(font.clone(), Color32::PLACEHOLDER),
        );
        job.halign = egui::Align::Center;
        job.wrap = TextWrapping {
            max_width: wrap,
            max_rows: rows,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let galley = painter.layout_job(job);
        self.map.insert(
            key,
            Entry {
                galley: Arc::clone(&galley),
                used: self.pass,
            },
        );
        galley
    }

    /// Как [`Self::galley_wrapped`], текст — из форматирования.
    pub(crate) fn galley_fmt_wrapped(
        &mut self,
        painter: &Painter,
        args: std::fmt::Arguments<'_>,
        font: &FontId,
        max_w: f32,
        rows: usize,
    ) -> Arc<Galley> {
        let mut buf = std::mem::take(&mut self.buf);
        buf.clear();
        let _ = buf.write_fmt(args);
        let g = self.galley_wrapped(painter, &buf, font, max_w, rows);
        self.buf = buf;
        g
    }

    /// Записей в кэше (тесты).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}

/// Кэш текстов кадра: общий для слоёв рисования (`Scene` раздаётся по `&`).
pub(crate) type TextCell = std::cell::RefCell<TextCache>;

/// Размер шрифта, приведённый к полупунктам (не меньше 1 pt, мусор — 1 pt).
///
/// Каждый новый размер шрифта egui растеризует заново и хранит в атласе
/// глифов навсегда: непрерывный размер (анимация масштаба, «подпрыгивание»
/// бейджа) растил бы атлас без предела (нашёл стресс-тест `tests/stress.rs`).
/// Полупункты ограничивают набор размеров при любой анимации. Сверху —
/// [`MAX_FONT`]: глифы огромной панели (диаметр до 16384) заполняли бы атлас
/// за кадр, а egui чистит заполненный больше чем на 80 % атлас в начале
/// каждого прохода — растеризация заново каждый кадр.
pub(super) fn font_size(size: f32) -> f32 {
    let s = (size * 2.0).round() * 0.5;
    if s.is_finite() {
        s.clamp(1.0, MAX_FONT)
    } else {
        1.0
    }
}

/// Наибольший размер шрифта панели, pt.
const MAX_FONT: f32 = 96.0;

/// Шрифт текста: свой (размер — в полупунктах) или пропорциональный `size`.
fn font_of(size: f32, font: Option<&FontId>) -> FontId {
    font.cloned().map_or_else(
        || FontId::proportional(font_size(size)),
        |mut f| {
            f.size = font_size(f.size);
            f
        },
    )
}

/// Нарисовать галлею с якорем `align` в `pos` цветом `color`.
fn place(painter: &Painter, pos: Pos2, align: Align2, g: Arc<Galley>, color: Color32) -> Rect {
    let rect = align.anchor_size(pos, g.size());
    painter.galley(rect.min, g, color);
    rect
}

/// Однострочный текст `s` с якорем `align` в `pos`, обрезанный многоточием по
/// `max_w`. Галлея — из кэша [`TextCache`] (цвет-заглушка: смена цвета не
/// плодит галлей). Размер шрифта — в полупунктах ([`font_size`]).
#[expect(clippy::too_many_arguments, reason = "плоские параметры текста")]
pub(super) fn text(
    tc: &TextCell,
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    s: &str,
    size: f32,
    font: Option<&FontId>,
    color: Color32,
    max_w: f32,
) -> Rect {
    if s.is_empty() || color.a() == 0 {
        return Rect::NOTHING;
    }
    let font = font_of(size, font);
    let g = tc.borrow_mut().galley(painter, s, &font, max_w);
    place(painter, pos, align, g, color)
}

/// Как [`text`], текст — из форматирования (числа без `String` на кадр).
#[expect(clippy::too_many_arguments, reason = "плоские параметры текста")]
pub(super) fn text_fmt(
    tc: &TextCell,
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    args: std::fmt::Arguments<'_>,
    size: f32,
    color: Color32,
    max_w: f32,
) -> Rect {
    if color.a() == 0 {
        return Rect::NOTHING;
    }
    let font = font_of(size, None);
    let g = tc.borrow_mut().galley_fmt(painter, args, &font, max_w);
    if g.job.text.is_empty() {
        return Rect::NOTHING;
    }
    place(painter, pos, align, g, color)
}

/// Значок: глиф узла (размер не больше `icon_size`) или первая буква подписи.
pub(super) fn icon(
    tc: &TextCell,
    painter: &Painter,
    c: Pos2,
    glyph: Option<&Glyph<'_>>,
    label: &str,
    size: f32,
    color: Color32,
) {
    // Полшага pt: анимация масштаба не плодит галлеи на каждый кадр.
    let size = ((size * 2.0).round() * 0.5).max(1.0);
    let inf = f32::INFINITY;
    match glyph {
        Some(g) => {
            // Размер шрифта глифа — из приложения: мусор (NaN, ±∞, 0,
            // отрицательный) → размер значка, затем 1..=размер значка.
            let font = g.font.clone().map(|mut f| {
                f.size = egui_mods_core::sanitize::finite_or(f.size, size).clamp(1.0, size);
                f
            });
            text(
                tc,
                painter,
                c,
                Align2::CENTER_CENTER,
                &g.text,
                size,
                font.as_ref(),
                color,
                inf,
            );
        }
        None => {
            let mut buf = [0u8; 16];
            let first: &str = match label.chars().next() {
                Some(ch) => {
                    let mut up = ch.to_uppercase();
                    match (up.next(), up.next()) {
                        (Some(u), None) => u.encode_utf8(&mut buf),
                        _ => ch.encode_utf8(&mut buf),
                    }
                }
                None => "",
            };
            text(
                tc,
                painter,
                c,
                Align2::CENTER_CENTER,
                first,
                size,
                None,
                color,
                inf,
            );
        }
    }
}

/// Как [`icon`], но центр значка — по **чернилам** (`egui_mods_core::text`:
/// одиночный глиф в замкнутой форме — по закрашенным пикселям, угол галлеи —
/// на сетке физических пикселей). Соты рисуют значки так.
pub(super) fn icon_ink(
    tc: &TextCell,
    painter: &Painter,
    c: Pos2,
    glyph: Option<&Glyph<'_>>,
    label: &str,
    size: f32,
    color: Color32,
) {
    if color.a() == 0 || !c.is_finite() {
        return;
    }
    if let Some(g) = icon_galley(tc, painter, glyph, label, size) {
        icon_ink_galley(painter, c, g, color);
    }
}

/// Нарисовать готовую галлею значка ([`icon_galley`]) с центром чернил в
/// `c` (угол — на сетке физических пикселей).
pub(super) fn icon_ink_galley(painter: &Painter, c: Pos2, g: Arc<Galley>, color: Color32) {
    if color.a() == 0 || !c.is_finite() {
        return;
    }
    let pos = egui_mods_core::text::ink_centered(c, &g, painter.pixels_per_point());
    painter.galley(pos, g, color);
}

/// Галлея значка [`icon_ink`] из кэша: глиф узла (размер не больше `size`)
/// или первая буква подписи; `None` — значка нет (пустая подпись). Её
/// чернила (`Galley::mesh_bounds`) соты берут для столбца «значок над
/// подписью».
pub(super) fn icon_galley(
    tc: &TextCell,
    painter: &Painter,
    glyph: Option<&Glyph<'_>>,
    label: &str,
    size: f32,
) -> Option<Arc<Galley>> {
    let size = ((size * 2.0).round() * 0.5).max(1.0);
    let mut buf = [0u8; 16];
    let (s, font) = match glyph {
        Some(g) => {
            let font = g.font.clone().map(|mut f| {
                f.size = egui_mods_core::sanitize::finite_or(f.size, size).clamp(1.0, size);
                f
            });
            (&*g.text, font)
        }
        None => {
            let first: &str = match label.chars().next() {
                Some(ch) => {
                    let mut up = ch.to_uppercase();
                    match (up.next(), up.next()) {
                        (Some(u), None) => u.encode_utf8(&mut buf),
                        _ => ch.encode_utf8(&mut buf),
                    }
                }
                None => "",
            };
            (first, None)
        }
    };
    if s.is_empty() {
        return None;
    }
    let font = font_of(size, font.as_ref());
    Some(tc.borrow_mut().galley(painter, s, &font, f32::INFINITY))
}

/// Бейдж в правом верхнем углу круга `c, r`.
///
/// Бейдж сидит на краю круга: его часть вне круга лежит в ограничивающем
/// квадрате узла (виджет узла её поглощает без действия, как угол квадрата);
/// за квадрат выходит только полоса до ~1 pt сверху и длинное число справа —
/// там ввод проходит насквозь (тест `badge_is_absorbed_without_action`).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
pub(super) fn badge(
    tc: &TextCell,
    painter: &Painter,
    c: Pos2,
    r: f32,
    b: Badge,
    st: &RadialStyle,
    k: f32,
    a: f32,
) {
    let at = geom::polar(c.x, c.y, r, -45.0);
    let ring = Stroke::new(2.0 * k, mul(st.node_bg.to_opaque(), a));
    match b {
        Badge::Count(n) => {
            let h = (16.0 * k).max(12.0);
            let font = FontId::proportional(font_size((10.5 * k).max(8.0)));
            let inf = f32::INFINITY;
            let g = if n > 99 {
                tc.borrow_mut().galley(painter, "99+", &font, inf)
            } else {
                tc.borrow_mut()
                    .galley_fmt(painter, format_args!("{n}"), &font, inf)
            };
            let w = (g.size().x + 8.0 * k).max(h);
            let rect = Rect::from_center_size(at, vec2(w, h));
            painter.rect(rect, h * 0.5, mul(st.warn, a), ring, StrokeKind::Outside);
            place(
                painter,
                rect.center(),
                Align2::CENTER_CENTER,
                g,
                mul(ink(st.warn), a),
            );
        }
        Badge::Dot => {
            painter.circle(at, (4.5 * k).max(3.0), mul(st.accent, a), ring);
        }
        Badge::Warning | Badge::Critical => {
            let col = if b == Badge::Warning {
                st.warn
            } else {
                st.critical
            };
            let rr = (7.0 * k).max(5.0);
            painter.circle(at, rr, mul(col, a), ring);
            let inf = f32::INFINITY;
            text(
                tc,
                painter,
                at,
                Align2::CENTER_CENTER,
                "!",
                rr * 1.5,
                None,
                mul(ink(col), a),
                inf,
            );
        }
    }
}

/// Полуразмеры бейджа [`badge`] вместе с кольцом-вырезом цвета фона узла
/// (как его нарисует `badge` при том же `k`): соты кладут бейдж внутрь
/// формы впритык к ребру.
pub(super) fn badge_half(tc: &TextCell, painter: &Painter, b: Badge, k: f32) -> Vec2 {
    let ring = 2.0 * k;
    match b {
        Badge::Count(n) => {
            let h = (16.0 * k).max(12.0);
            let font = FontId::proportional(font_size((10.5 * k).max(8.0)));
            let inf = f32::INFINITY;
            let g = if n > 99 {
                tc.borrow_mut().galley(painter, "99+", &font, inf)
            } else {
                tc.borrow_mut()
                    .galley_fmt(painter, format_args!("{n}"), &font, inf)
            };
            let w = (g.size().x + 8.0 * k).max(h);
            vec2(0.5 * w + ring, 0.5 * h + ring)
        }
        Badge::Dot => Vec2::splat((4.5 * k).max(3.0) + ring),
        Badge::Warning | Badge::Critical => Vec2::splat((7.0 * k).max(5.0) + ring),
    }
}

/// Знаки половин шага.
pub(super) const TEXT_MINUS: &str = "−";
pub(super) const TEXT_PLUS: &str = "+";
/// Значения нет.
pub(super) const TEXT_NO_VALUE: &str = "—";

/// Значение шага (или «—») текстом в `pos`.
pub(super) fn value_text(
    tc: &TextCell,
    painter: &Painter,
    pos: Pos2,
    (value, step): (Option<f32>, f32),
    size: f32,
    color: Color32,
    max_w: f32,
) {
    value_text_at(
        tc,
        painter,
        pos,
        Align2::CENTER_CENTER,
        (value, step),
        size,
        color,
        max_w,
    );
}

/// Как [`value_text`], с якорем `align`; возвращает занятый прямоугольник.
#[expect(clippy::too_many_arguments, reason = "плоские параметры текста")]
pub(super) fn value_text_at(
    tc: &TextCell,
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    (value, step): (Option<f32>, f32),
    size: f32,
    color: Color32,
    max_w: f32,
) -> Rect {
    match value {
        Some(v) => {
            let args = format_args!("{}", ValueText { v, step });
            text_fmt(tc, painter, pos, align, args, size, color, max_w)
        }
        None => text(
            tc,
            painter,
            pos,
            align,
            TEXT_NO_VALUE,
            size,
            None,
            color,
            max_w,
        ),
    }
}

/// Бейдж внутри строки списка: правым краем в `right` (центр по высоте),
/// без кольца-обводки (он не сидит на краю формы). «Подпрыгивание» `bump`
/// растит его от центра, не сдвигая раскладку строки (подпись не меняет
/// ширину обрезки — новых галлей нет). Возвращает место бейджа без
/// подпрыгивания.
pub(super) fn badge_inline(
    tc: &TextCell,
    painter: &Painter,
    right: Pos2,
    b: Badge,
    st: &RadialStyle,
    bump: f32,
    a: f32,
) -> Rect {
    let inf = f32::INFINITY;
    let center = Align2::CENTER_CENTER;
    match b {
        Badge::Count(n) => {
            let galley = |size: f32| {
                let font = FontId::proportional(font_size(size));
                if n > 99 {
                    tc.borrow_mut().galley(painter, "99+", &font, inf)
                } else {
                    tc.borrow_mut()
                        .galley_fmt(painter, format_args!("{n}"), &font, inf)
                }
            };
            let (h, fs) = (16.0, 10.5);
            let g = galley(fs);
            let w = (g.size().x + 10.0).max(h);
            let slot = Align2::RIGHT_CENTER.anchor_size(right, vec2(w, h));
            let (rect, g) = if (bump - 1.0).abs() > 1e-3 {
                let rect = Rect::from_center_size(slot.center(), slot.size() * bump);
                (rect, galley(fs * bump))
            } else {
                (slot, g)
            };
            painter.rect_filled(rect, rect.height() * 0.5, mul(st.warn, a));
            place(painter, rect.center(), center, g, mul(ink(st.warn), a));
            slot
        }
        Badge::Dot => {
            let r = 3.5;
            let c = right - vec2(r, 0.0);
            painter.circle_filled(c, r * bump, mul(st.accent, a));
            Rect::from_center_size(c, Vec2::splat(2.0 * r))
        }
        Badge::Warning | Badge::Critical => {
            let col = if b == Badge::Warning {
                st.warn
            } else {
                st.critical
            };
            let r = 7.0;
            let c = right - vec2(r, 0.0);
            let rb = r * bump;
            painter.circle_filled(c, rb, mul(col, a));
            text(
                tc,
                painter,
                c,
                center,
                "!",
                rb * 1.5,
                None,
                mul(ink(col), a),
                inf,
            );
            Rect::from_center_size(c, Vec2::splat(2.0 * r))
        }
    }
}

/// Лицо шага в круге `c, rr`: значение по центру, «−» слева и «+» справа
/// (половины формы — уменьшить/увеличить). Неизвестное значение — «—».
/// `signs` — непрозрачность знаков (`0` — без них: их накрыла соседняя
/// сота).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
pub(super) fn stepper_face(
    tc: &TextCell,
    painter: &Painter,
    c: Pos2,
    rr: f32,
    value: (Option<f32>, f32),
    u: f32,
    (fg, dim): (Color32, Color32),
    signs: f32,
) {
    let size = stepper_sign_size(u);
    value_text(tc, painter, c, value, size, fg, rr * 1.1);
    let inf = f32::INFINITY;
    let side = rr * STEPPER_SIDE;
    if signs <= 0.0 {
        return;
    }
    for (dx, sign) in [(-side, TEXT_MINUS), (side, TEXT_PLUS)] {
        text(
            tc,
            painter,
            c + vec2(dx, 0.0),
            Align2::CENTER_CENTER,
            sign,
            size,
            None,
            dim.gamma_multiply(signs.min(1.0)),
            inf,
        );
    }
}

/// Знаки «−»/«+» шага — на такой доле радиуса формы от центра.
pub(super) const STEPPER_SIDE: f32 = 0.72;

/// Кегль значения и знаков шага при масштабе `u` (полупункты).
pub(super) fn stepper_sign_size(u: f32) -> f32 {
    ((11.0 * u).max(6.0) * 2.0).round() * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_test_rig::Rig;

    /// Повтор текста — та же галлея без выделения новой; смена
    /// `pixels_per_point` (egui сбрасывает свой кэш) сбрасывает и свой.
    #[test]
    fn cache_hits_same_text_and_resets_with_egui_cache() {
        let rig = Rig::new([200.0, 200.0]);
        let mut tc = TextCache::default();
        let font = FontId::proportional(12.0);
        let mut first = None;
        for _ in 0..3 {
            let _ = rig.frame(vec![], |ui| {
                let p = ui.painter();
                tc.begin(p);
                let g = tc.galley(p, "Обзор", &font, 80.0);
                let g2 = tc.galley_fmt(p, format_args!("{}", 42), &font, f32::INFINITY);
                assert_eq!(g2.job.text, "42");
                match &first {
                    None => first = Some(g),
                    Some(f) => assert!(Arc::ptr_eq(f, &g), "попадание — та же галлея"),
                }
            });
        }
        assert_eq!(tc.len(), 2);
        // Смена масштаба: egui сбрасывает атлас и свои галлеи — зонд другой.
        rig.ctx().set_pixels_per_point(2.0);
        let _ = rig.frame(vec![], |_| {});
        let _ = rig.frame(vec![], |ui| {
            let p = ui.painter();
            tc.begin(p);
            assert_eq!(tc.len(), 0, "кэш сброшен вместе с кэшем egui");
            let g = tc.galley(p, "Обзор", &font, 80.0);
            assert!(!Arc::ptr_eq(first.as_ref().expect("галлея"), &g));
        });
    }

    /// Мусорная ширина и пустой текст не паникуют.
    #[test]
    fn hostile_widths_do_not_panic() {
        let rig = Rig::new([200.0, 200.0]);
        let mut tc = TextCache::default();
        let font = FontId::proportional(12.0);
        let _ = rig.frame(vec![], |ui| {
            let p = ui.painter();
            tc.begin(p);
            for w in [f32::NAN, f32::INFINITY, -5.0, 0.0, 1e30] {
                let _ = tc.galley(p, "Обзор", &font, w);
                let _ = tc.galley(p, "", &font, w);
            }
        });
    }
}
