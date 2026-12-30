//! Однострочный текст: раскладка с многоточием, вертикальное центрирование
//! галлеи, шаг масштаба шрифта.
//!
//! # Два способа центрировать текст по вертикали
//!
//! У галлеи две «высоты», и центрировать можно по любой — выбор зависит от
//! того, **что** рисуется:
//!
//! - **по чернилам** ([`ink_center_y`], [`ink_centered`]) — центр
//!   `Galley::mesh_bounds`, то есть реально закрашенных пикселей глифов.
//!   Для одиночных глифов и иконок («×», «τ», «▸», material-иконки) и для
//!   ячеек, где важна оптическая середина (cap-only «27923», «Open» на
//!   кнопке, текст в pill-бейдже): строка шрифта держит место под
//!   надстрочные и выносные элементы, которых у таких надписей нет, и
//!   центр строки с их видимым центром не совпадает — надпись зрительно
//!   съезжает с середины ячейки;
//! - **по метрикам строки** ([`line_center_y`], [`line_centered`]) — центр
//!   `Galley::rect`, т. е. высоты строки шрифта. Для заголовков и подписей,
//!   которые стоят рядом и должны делить одну базовую линию: «Graph» и
//!   «Запросы» (с выносными элементами и без) по чернилам встали бы на
//!   разные базовые линии. `egui-window` перевёл на это заголовок окна
//!   после аудита.
//!
//! Правило: одиночный глиф / иконка / текст в замкнутой рамке — по
//! чернилам; строка текста, соседствующая с другими строками того же
//! шрифта, — по метрикам.
//!
//! # Кэш галлей
//!
//! `Painter::layout_job` / `layout_no_wrap` кэшируют галлеи по хэшу всей
//! `LayoutJob` — туда входят текст, шрифт, **цвет** секций и параметры
//! переноса (`TextWrapping`, включая `max_width`). Отсюда два следствия:
//!
//! - раскладывайте с `Color32::PLACEHOLDER` и отдавайте цвет при отрисовке
//!   (`Painter::galley(pos, g, color)` подставит его вместо плейсхолдера) —
//!   тогда смена цвета на hover не порождает новую раскладку;
//! - одна и та же `LayoutJob` для измерения и для отрисовки даёт одно
//!   попадание в кэш вместо двух раскладок. Ширина, которой нет в ключе,
//!   не бывает: другой `max_width` — другая запись кэша.

use egui::{
    Color32, Galley, Painter, Pos2,
    emath::GuiRounding as _,
    text::{LayoutJob, TextFormat, TextWrapping},
};

/// Однострочная `LayoutJob` с многоточием `…`, если текст не влезает в
/// `max_width`.
///
/// Обрезка — средствами egui (`TextWrapping { max_rows: 1, break_anywhere:
/// true, overflow_character: Some('…') }`): текст режется по любому
/// символу, последний видимый заменяется многоточием, у галлеи
/// выставляется `Galley::elided`. `break_on_newline = false` — перевод
/// строки не начинает новый ряд, вся строка остаётся в одном ряду; кому
/// нужно «обрыв на первом `\n`», выставляет `job.break_on_newline = true`
/// сам (тогда второй ряд не влезает в `max_rows = 1` и отсекается с
/// многоточием).
///
/// `max_width = f32::INFINITY` — раскладка без обрезки (измерение).
#[must_use]
pub fn elided_job(text: impl Into<String>, format: TextFormat, max_width: f32) -> LayoutJob {
    let mut job = LayoutJob::single_section(text.into(), format);
    job.wrap = TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    job.break_on_newline = false;
    job
}

/// Смещение центра **чернил** (закрашенных пикселей) от верха галлеи:
/// `mesh_bounds.center().y`.
///
/// У галлеи без видимых глифов (пустая строка, одни пробелы)
/// `mesh_bounds == Rect::NOTHING`, и его центр — `NaN`; тогда берётся
/// центр строки ([`line_center_y`]), чтобы позиция осталась конечной.
#[must_use]
pub fn ink_center_y(galley: &Galley) -> f32 {
    let mb = galley.mesh_bounds;
    if mb.is_positive() && mb.is_finite() {
        mb.center().y
    } else {
        line_center_y(galley)
    }
}

/// Смещение центра **строки** (метрики шрифта, `Galley::rect`) от верха
/// галлеи: `rect.center().y`. Одинаково для текстов с выносными
/// элементами и без — общая базовая линия.
#[must_use]
pub fn line_center_y(galley: &Galley) -> f32 {
    galley.rect.center().y
}

/// Левый верхний угол для отрисовки галлеи с центром в `center`:
/// по горизонтали — по ширине раскладки (`Galley::size`), по вертикали —
/// по чернилам ([`ink_center_y`]).
///
/// Угол привязан к сетке физических пикселей (`pixels_per_point`): глифы
/// галлеи уже стоят на пиксельной сетке относительно её угла, и дробный угол
/// сдвигал бы весь текст на долю пикселя — при 125 % и 150 % надпись
/// оказывалась на физический пиксель ниже или выше середины.
#[must_use]
pub fn ink_centered(center: Pos2, galley: &Galley, pixels_per_point: f32) -> Pos2 {
    Pos2::new(
        center.x - galley.size().x * 0.5,
        center.y - ink_center_y(galley),
    )
    .round_to_pixels(pixels_per_point)
}

/// Левый верхний угол для отрисовки галлеи с центром в `center`: весь
/// прямоугольник раскладки (`Galley::size`) по центру — вертикаль по
/// метрикам строки. Угол привязан к сетке физических пикселей, как у
/// [`ink_centered`].
#[must_use]
pub fn line_centered(center: Pos2, galley: &Galley, pixels_per_point: f32) -> Pos2 {
    (center - galley.size() * 0.5).round_to_pixels(pixels_per_point)
}

/// Левый верхний угол галлеи с центром в `center`, при котором по вертикали в
/// центре стоят **прописные буквы** её шрифта: центр чернил опорной «H» того же
/// шрифта (первая секция галлеи). Для подписей кнопок: оптическая середина не
/// зависит от выносных элементов конкретной подписи («Отмена» и «Применить»
/// делят одну базовую линию) и от метрик строки шрифта (у Inter и Ubuntu центр
/// строки и центр прописных расходятся по-разному). Угол привязан к сетке
/// физических пикселей, как у [`ink_centered`].
#[must_use]
pub fn caps_centered(painter: &Painter, center: Pos2, galley: &Galley) -> Pos2 {
    let font = galley
        .job
        .sections
        .first()
        .map(|s| s.format.font_id.clone())
        .unwrap_or_default();
    let reference = painter.layout_no_wrap("H".to_owned(), font, Color32::PLACEHOLDER);
    Pos2::new(
        center.x - galley.size().x * 0.5,
        center.y - ink_center_y(&reference),
    )
    .round_to_pixels(painter.pixels_per_point())
}

/// Новый размер шрифта после жеста масштаба (Ctrl+колесо, pinch):
/// `current × zoom_delta`, округлённый до 0.5 px и зажатый в `min..=max`.
///
/// `None` — масштаба не было (`zoom_delta ≈ 1`) или результат не число
/// (`NaN`/`∞` в `current` или `zoom_delta`); тогда размер не меняется.
/// Шаг 0.5 px — чтобы серия мелких дельт не копила дробный «дрейф» и
/// не плодила по галлее на каждый промежуточный размер.
///
/// # Panics
///
/// Как `f32::clamp`: если `min > max` или граница — `NaN`.
#[must_use]
pub fn zoomed_font_size(current: f32, zoom_delta: f32, min: f32, max: f32) -> Option<f32> {
    if !zoom_delta.is_finite() || (zoom_delta - 1.0).abs() <= f32::EPSILON {
        return None;
    }
    let next = ((current * zoom_delta) * 2.0).round() / 2.0;
    next.is_finite().then(|| next.clamp(min, max))
}

/// Подстановка `{ключ}` в шаблон подписи: порядок слов у языков разный, поэтому
/// место значения выбирает сам шаблон. Неизвестные ключи остаются как есть.
///
/// Каждый кадр — через [`Filled`]: он пишет в готовый буфер без `String`.
#[must_use]
pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(template.len() + 16);
    // Запись в `String` не отказывает.
    let _ = write!(out, "{}", Filled { template, args });
    out
}

/// Шаблон с подстановкой `{ключ}` для `Display` — как [`fill`], но без
/// выделения памяти: значения (`V`) пишутся прямо в приёмник.
///
/// ```
/// use egui_mods_core::text::Filled;
/// let t = Filled { template: "стр. {page} из {pages}", args: &[("page", 2), ("pages", 5)] };
/// assert_eq!(t.to_string(), "стр. 2 из 5");
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Filled<'a, V> {
    /// Шаблон с ключами `{ключ}`.
    pub template: &'a str,
    /// Значения ключей; подставленное значение заново не разбирается.
    pub args: &'a [(&'a str, V)],
}

impl<V: std::fmt::Display> std::fmt::Display for Filled<'_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut rest = self.template;
        while let Some(i) = rest.find('{') {
            f.write_str(&rest[..i])?;
            let tail = &rest[i..];
            let hit = tail.find('}').and_then(|j| {
                let key = &tail[1..j];
                self.args
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (j, v))
            });
            if let Some((j, v)) = hit {
                write!(f, "{v}")?;
                rest = &tail[j + 1..];
            } else {
                f.write_str("{")?;
                rest = &tail[1..];
            }
        }
        f.write_str(rest)
    }
}

/// Масштаб шрифта жестом, не зависящий от частоты кадров.
///
/// egui раздаёт один щелчок колеса на несколько кадров. [`zoomed_font_size`],
/// вызванная с уже округлённым размером, теряет дельты мельче половины шага: на
/// 240 Гц щелчок не менял ничего. Здесь копится точный размер, а наружу выходит
/// округлённый до 0.5 px. Хранить рядом с размером шрифта.
#[derive(Clone, Copy, Debug, Default)]
pub struct FontZoom {
    /// Точный размер и показанный, которому он соответствует.
    exact: Option<(f32, f32)>,
}

impl FontZoom {
    /// Применяет `zoom_delta` к `current` — размеру, показанному сейчас. Если
    /// его изменили в обход жеста, счёт начинается от него.
    ///
    /// `None` — показанный размер не меняется.
    ///
    /// # Panics
    ///
    /// Как `f32::clamp`: если `min > max` или граница — `NaN`.
    pub fn apply(&mut self, current: f32, zoom_delta: f32, min: f32, max: f32) -> Option<f32> {
        if !zoom_delta.is_finite()
            || !current.is_finite()
            || (zoom_delta - 1.0).abs() <= f32::EPSILON
        {
            return None;
        }
        let base = match self.exact {
            Some((exact, shown)) if shown == current => exact,
            _ => current,
        };
        let exact = base * zoom_delta;
        if !exact.is_finite() {
            return None;
        }
        let exact = exact.clamp(min, max);
        let shown = ((exact * 2.0).round() / 2.0).clamp(min, max);
        self.exact = Some((exact, shown));
        (shown != current).then_some(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, FontId};
    use std::sync::Arc;

    /// Разложить `job` в свежем контексте (шрифты по умолчанию).
    fn galley(job: LayoutJob) -> Arc<Galley> {
        let ctx = egui::Context::default();
        let mut out = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            out = Some(ui.painter().layout_job(job.clone()));
        })
        .drop_without_applying_deltas();
        out.expect("кадр отработал")
    }

    fn fmt() -> TextFormat {
        TextFormat::simple(FontId::proportional(14.0), Color32::PLACEHOLDER)
    }

    #[test]
    fn fill_substitutes_once_and_keeps_unknown_keys() {
        assert_eq!(fill("{b} of {a}", &[("a", "1"), ("b", "{a}")]), "{a} of 1");
        assert_eq!(fill("{x} {a", &[("a", "1")]), "{x} {a");
        assert_eq!(fill("узлов: {n}", &[("n", "3")]), "узлов: 3");
    }

    /// Один и тот же жест, разбитый на 1, 6 и 24 кадра, даёт один размер.
    #[test]
    fn font_zoom_does_not_depend_on_the_frame_rate() {
        for total in [1.22f32, 1.0 / 1.22] {
            let sizes = [1, 6, 24, 240].map(|frames| {
                let mut z = FontZoom::default();
                let mut size = 13.0;
                for _ in 0..frames {
                    let step = total.powf(1.0 / frames as f32);
                    size = z.apply(size, step, 6.0, 40.0).unwrap_or(size);
                }
                size
            });
            assert!(sizes.iter().all(|s| *s == sizes[0]), "{sizes:?}");
            assert_ne!(sizes[0], 13.0);
        }
        // Размер, заданный в обход жеста, — новая точка отсчёта.
        let mut z = FontZoom::default();
        z.apply(13.0, 1.01, 6.0, 40.0);
        assert_eq!(z.apply(20.0, 1.5, 6.0, 40.0), Some(30.0));
        assert_eq!(z.apply(30.0, 100.0, 6.0, 40.0), Some(40.0));
        assert_eq!(z.apply(40.0, f32::NAN, 6.0, 40.0), None);
    }

    #[test]
    fn elided_job_fits_or_elides_in_one_row() {
        let full = galley(elided_job("короткий", fmt(), f32::INFINITY));
        assert!(!full.elided);
        assert_eq!(full.rows.len(), 1);

        let g = galley(elided_job("очень длинный заголовок вкладки", fmt(), 40.0));
        assert!(g.elided, "не влезло — многоточие");
        assert_eq!(g.rows.len(), 1);
        let last = g.rows[0].row.glyphs.last().map(|gl| gl.chr);
        assert_eq!(last, Some('…'), "последний глиф — многоточие");
        assert!(g.size().x <= 40.0 + 0.5, "{}", g.size().x);
    }

    #[test]
    fn elided_job_keeps_newline_in_one_row_unless_asked() {
        let g = galley(elided_job("a\nb", fmt(), f32::INFINITY));
        assert_eq!(g.rows.len(), 1, "перевод строки — не разрыв");
        assert!(!g.elided);

        let mut job = elided_job("a\nb", fmt(), f32::INFINITY);
        job.break_on_newline = true;
        let g = galley(job);
        assert_eq!(g.rows.len(), 1);
        assert!(g.elided, "второй ряд отсечён многоточием");
    }

    #[test]
    fn ink_center_follows_glyphs_line_center_follows_font() {
        let one = |t: &str| {
            galley(LayoutJob::simple_singleline(
                t.into(),
                FontId::proportional(20.0),
                Color32::WHITE,
            ))
        };
        // Без выносных элементов и с ними: строка шрифта одна и та же,
        // чернила — нет.
        let (caps, desc) = (one("OPEN"), one("gyp"));
        assert_eq!(line_center_y(&caps), line_center_y(&desc));
        assert!(
            ink_center_y(&desc) > ink_center_y(&caps),
            "у «gyp» чернила ниже: {} vs {}",
            ink_center_y(&desc),
            ink_center_y(&caps)
        );
        assert_eq!(ink_center_y(&caps), caps.mesh_bounds.center().y);

        let empty = one("");
        assert!(empty.mesh_bounds.center().y.is_nan(), "предпосылка теста");
        assert_eq!(ink_center_y(&empty), line_center_y(&empty));
        assert!(ink_centered(Pos2::new(10.0, 10.0), &empty, 1.0).is_finite());
    }

    #[test]
    fn caps_centered_shares_a_baseline_and_centers_capitals() {
        let ctx = egui::Context::default();
        for ppp in [1.0, 1.25, 1.5] {
            ctx.set_pixels_per_point(ppp);
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = ui.painter();
                let font = FontId::proportional(13.0);
                let layout =
                    |t: &str| painter.layout_no_wrap(t.to_owned(), font.clone(), Color32::WHITE);
                let (plain, low, caps) = (layout("OK"), layout("Apply gyp"), layout("H"));
                let c = Pos2::new(100.3, 50.2);
                let a = caps_centered(painter, c, &plain);
                let b = caps_centered(painter, c, &low);
                assert_eq!(a.y, b.y, "одна базовая линия @{ppp}");
                let on_grid = |v: f32| ((v * ppp).round() - v * ppp).abs() < 1e-3;
                assert!(
                    on_grid(a.x) && on_grid(a.y),
                    "угол на пикселе @{ppp}: {a:?}"
                );
                let ink = caps_centered(painter, c, &caps).y + ink_center_y(&caps);
                assert!(
                    (ink - c.y).abs() <= 0.5 / ppp + 1e-4,
                    "прописные по центру @{ppp}"
                );
            })
            .drop_without_applying_deltas();
        }
    }

    #[test]
    fn centered_positions() {
        let g = galley(LayoutJob::simple_singleline(
            "Xg".into(),
            FontId::monospace(16.0),
            Color32::WHITE,
        ));
        let c = Pos2::new(100.0, 50.0);
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let half = 0.5 / ppp + 1e-4;
            let on_grid = |v: f32| ((v * ppp).round() - v * ppp).abs() < 1e-3;
            let p = line_centered(c, &g, ppp);
            assert!(
                on_grid(p.x) && on_grid(p.y),
                "угол на пикселе @{ppp}: {p:?}"
            );
            assert!((p.x + g.size().x * 0.5 - c.x).abs() <= half);
            assert!((p.y + g.size().y * 0.5 - c.y).abs() <= half);
            let q = ink_centered(c, &g, ppp);
            assert_eq!(q.x, p.x, "горизонталь — одна и та же");
            assert!(on_grid(q.y), "угол на пикселе @{ppp}: {q:?}");
            assert!((q.y + ink_center_y(&g) - c.y).abs() <= half);
        }
    }

    #[test]
    fn zoom_step_rounds_to_half_pixel_and_clamps() {
        assert_eq!(zoomed_font_size(13.0, 1.0, 6.0, 40.0), None);
        assert_eq!(zoomed_font_size(13.0, f32::NAN, 6.0, 40.0), None);
        assert_eq!(zoomed_font_size(f32::NAN, 1.1, 6.0, 40.0), None);
        assert_eq!(zoomed_font_size(13.0, 1.1, 6.0, 40.0), Some(14.5));
        assert_eq!(zoomed_font_size(13.0, 100.0, 6.0, 40.0), Some(40.0));
        assert_eq!(zoomed_font_size(13.0, 0.01, 6.0, 40.0), Some(6.0));
    }
}
