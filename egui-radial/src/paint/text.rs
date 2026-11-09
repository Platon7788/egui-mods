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
        #[cfg(test)]
        MISSES.with(|m| m.set(m.get() + 1));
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
        #[cfg(test)]
        MISSES.with(|m| m.set(m.get() + 1));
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

#[cfg(test)]
thread_local! {
    /// Новые записи кэша галлей на этом потоке (тесты: приток за кадр).
    pub(crate) static MISSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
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
    badge_ringed(tc, painter, at, b, st, k, a, st.node_bg.to_opaque());
}

/// Бейдж с центром `at` и кольцом-вырезом 2·`k` цвета `ring_color` (у
/// скошенного чипа сот — цвет его заливки: бейдж лежит внутри формы).
pub(super) fn badge_ringed(
    tc: &TextCell,
    painter: &Painter,
    at: Pos2,
    b: Badge,
    st: &RadialStyle,
    k: f32,
    a: f32,
    ring_color: Color32,
) {
    let ring = Stroke::new(2.0 * k, mul(ring_color, a));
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
/// сота). Знаки — отрезками ([`sign_mark`]), значение — кеглем
/// [`stepper_value_size`] между знаками; между знаками не помещается —
/// знаков нет, значение во всю форму (длинное — с многоточием; полное — в
/// строке состояния).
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
    let side = rr * STEPPER_SIDE;
    let half = sign_half(u);
    let size = stepper_value_size(u);
    // Ширина значения целиком (кэш галлей).
    let font = FontId::proportional(size);
    let inf = f32::INFINITY;
    let w = match value {
        (Some(v), step) => {
            tc.borrow_mut()
                .galley_fmt(
                    painter,
                    format_args!("{}", ValueText { v, step }),
                    &font,
                    inf,
                )
                .size()
                .x
        }
        (None, _) => {
            tc.borrow_mut()
                .galley(painter, TEXT_NO_VALUE, &font, inf)
                .size()
                .x
        }
    };
    // Между внутренними концами знаков и зазор `2·u` с каждой стороны. Не
    // помещается — важнее значение: знаки не рисуются (половины формы
    // по-прежнему уменьшают/увеличивают, имя и значение — в строке
    // состояния), значение — во всю ширину формы, длинное — с многоточием.
    let between = 2.0 * (side - half - 2.0 * u.max(0.5));
    let with_signs = signs > 0.0 && w <= between;
    let max_w = if with_signs { between } else { 2.0 * rr * 0.85 };
    value_text(tc, painter, c, value, size, fg, max_w);
    if !with_signs {
        return;
    }
    let dim = dim.gamma_multiply(signs.min(1.0));
    sign_mark(painter, c - vec2(side, 0.0), u, false, dim);
    sign_mark(painter, c + vec2(side, 0.0), u, true, dim);
}

/// Знаки «−»/«+» шага — на такой доле радиуса формы от центра.
pub(super) const STEPPER_SIDE: f32 = 0.72;

/// Кегль значения шага при масштабе `u`: `max(10; 11·u)` pt (B3; полупункты)
/// — основное значение читается и у мелкой панели.
pub(super) fn stepper_value_size(u: f32) -> f32 {
    font_size((11.0 * u).max(10.0))
}

/// Полудлина знака «−»/«+» при масштабе `u`: `max(3; 4,5·u)` pt (B3).
pub(super) fn sign_half(u: f32) -> f32 {
    let u = if u.is_finite() { u } else { 1.0 };
    (4.5 * u).max(3.0)
}

/// Знак «−» (`plus = false`) или «+» с центром `c` — отрезками, не глифом
/// (B3): размер не зависит от метрик шрифта. Полудлина [`sign_half`],
/// толщина `max(1/ppp; 1,25·u)`, округлённая до целых физических пикселей,
/// центр — на сетке пикселей: штрих чёткий при любом масштабе экрана. Без
/// выделений (`Shape::LineSegment`).
pub(super) fn sign_mark(painter: &Painter, c: Pos2, u: f32, plus: bool, color: Color32) {
    if color.a() == 0 || !c.is_finite() {
        return;
    }
    let ppp = painter.pixels_per_point().max(0.1);
    let u = if u.is_finite() { u.max(0.0) } else { 1.0 };
    let px = (1.25 * u * ppp).round().max(1.0);
    let w = px / ppp;
    let half = sign_half(u);
    // Нечётная толщина в пикселях — центр в середине пикселя, чётная — на
    // границе: края штриха на сетке.
    let snap = |v: f32| {
        if px as i32 % 2 == 1 {
            ((v * ppp).floor() + 0.5) / ppp
        } else {
            (v * ppp).round() / ppp
        }
    };
    let c = Pos2::new(snap(c.x), snap(c.y));
    let half = (half * ppp).round() / ppp;
    let s = Stroke::new(w, color);
    painter.line_segment([c - vec2(half, 0.0), c + vec2(half, 0.0)], s);
    if plus {
        painter.line_segment([c - vec2(0.0, half), c + vec2(0.0, half)], s);
    }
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

    /// B3: знаки шага — отрезки: полудлина `max(3; 4,5·u)`, толщина
    /// `max(1/ppp; 1,25·u)` до целых пикселей, «+» — два отрезка, центр на
    /// сетке пикселей; кегль значения не меньше 10.
    #[test]
    fn sign_marks_are_geometric() {
        for ppp in [1.0_f32, 1.25, 2.0] {
            for u in [1.0_f32, 0.46, 0.2, 2.0] {
                let rig = Rig::new([200.0, 200.0]);
                rig.ctx().set_pixels_per_point(ppp);
                let c = Pos2::new(100.3, 50.7);
                let _ = rig.frame(vec![], |_| {});
                let out = rig.frame(vec![], |ui| {
                    sign_mark(ui.painter(), c, u, false, Color32::RED);
                    sign_mark(ui.painter(), c + vec2(40.0, 0.0), u, true, Color32::RED);
                });
                let segs: Vec<([Pos2; 2], f32)> = out
                    .flat()
                    .into_iter()
                    .filter_map(|s| match s {
                        egui::Shape::LineSegment { points, stroke } => Some((points, stroke.width)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(segs.len(), 3, "ppp={ppp} u={u}: «−» и «+»");
                let half = (4.5 * u).max(3.0);
                let want_w = ((1.25 * u * ppp).round().max(1.0)) / ppp;
                for (p, w) in &segs {
                    let len = (p[1] - p[0]).length();
                    assert!((len - 2.0 * half).abs() <= 1.0 / ppp + 1e-3, "длина {len}");
                    assert!((w - want_w).abs() < 1e-4, "толщина {w}");
                    assert!(*w >= 1.0 / ppp - 1e-4);
                    let m = p[0] + (p[1] - p[0]) * 0.5;
                    assert!((m - c).length() < 1.0 || (m - c - vec2(40.0, 0.0)).length() < 1.0);
                }
            }
        }
        assert_eq!(stepper_value_size(0.2), 10.0);
        assert_eq!(stepper_value_size(1.0), 11.0);
        assert_eq!(stepper_value_size(2.0), 22.0);
        assert_eq!(sign_half(f32::NAN), 4.5);
    }

    /// Приток в кэш текстов, пока колесо раскрывается (C6): после первого
    /// кадра (все подписи впервые) кадр анимации добавляет не больше записей,
    /// чем секторов, а в покое — ни одной. Подпись, обрезанная по ширине
    /// формы, которая растёт с анимацией, иначе давала бы новую галлею на
    /// каждый кадр раскрытия.
    #[test]
    fn wheel_expand_does_not_churn_text_cache() {
        use crate::{Child, Node, Radial, RadialState, Size, Wheel};
        use egui::pos2;
        let names = [
            "Навигация",
            "Профайлер",
            "Инструменты",
            "Настройки",
            "Документы",
            "Сценарии",
            "Ресурсы",
            "Справка",
        ];
        let mut r: Radial<'static, u32> = Radial::new();
        for (i, n) in names.iter().enumerate() {
            let mut node = Node::new(*n, i as u32);
            if i == 2 {
                node = node
                    .child(Child::new("Дитя один", 20))
                    .child(Child::new("Дитя два", 21));
            }
            r.push(node);
        }
        let rig = egui_test_rig::Rig::new([1000.0, 640.0]).warmed_up();
        let mut st = RadialState::default();
        let mut per_frame = Vec::new();
        for f in 0..90 {
            MISSES.with(|m| m.set(0));
            let ptr = if f < 40 {
                pos2(40.0, 40.0)
            } else {
                pos2(500.0, 320.0 - 95.0)
            };
            let _ = rig.frame(vec![egui::Event::PointerMoved(ptr)], |ui| {
                let ctx = ui.ctx().clone();
                let _ = Wheel::new("churn").size(Size::Fixed(480.0)).show_popup(
                    &ctx,
                    pos2(500.0, 320.0),
                    true,
                    &r,
                    &mut st,
                );
            });
            per_frame.push(MISSES.with(std::cell::Cell::get));
        }
        eprintln!("новых записей кэша текстов по кадрам: {per_frame:?}");
        assert!(
            per_frame[1..].iter().all(|&n| n <= names.len() as u64),
            "кадр анимации добавляет больше записей, чем секторов: {per_frame:?}"
        );
        assert!(
            per_frame[30..40].iter().all(|&n| n == 0),
            "покой: {per_frame:?}"
        );
        assert!(
            per_frame[80..].iter().all(|&n| n == 0),
            "покой после наведения: {per_frame:?}"
        );
    }
}
