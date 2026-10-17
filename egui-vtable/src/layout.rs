//! Расчёт ширин видимых колонок за кадр.
//!
//! Порядок применения политик: сначала фиксированные (`Fixed`), затем `Auto`
//! (по подписи заголовка) и `Chars`, остаток отдаётся `Stretch`
//! пропорционально весу. Пользовательские override-ширины из состояния
//! перекрывают всё, кроме нижней границы `col.min`.
//!
//! Общий для `egui-vtable` и `egui-vtree` — поэтому функции публичные, но
//! `#[doc(hidden)]`: это внутренняя кухня двух крейтов, не стабильный API.

use crate::api::{ColumnDef, Sizing, TableTheme};
use egui::{FontId, Ui};
use egui_mods_core::sanitize::finite_or;

/// Горизонтальный отступ содержимого ячейки от границ колонки.
pub const CELL_PAD_X: f32 = 6.0;
/// Место под стрелку сортировки в заголовке.
pub const SORT_ARROW_W: f32 = 12.0;
/// Предел индексируемого UI-state колонок: неверный индекс не должен
/// превращаться в гигантскую allocation. Setter возвращает отказ выше предела.
pub const MAX_COLUMN_STATE_SLOTS: usize = 65_536;

/// Высота строки из публичного `row_h`: `0`/отрицательная — 1 px, `NaN`/∞ —
/// 20 px. Без этого `body_h / row_h = inf/NaN`, `inf as usize =
/// usize::MAX` ломал навигацию, а `NaN` навсегда заражал прокрутку.
#[doc(hidden)]
#[must_use]
pub fn sanitize_row_h(row_h: f32) -> f32 {
    finite_or(row_h, 20.0).clamp(1.0, 4096.0)
}

/// Ширина `Auto`-колонки: подпись заголовка + двойной [`CELL_PAD_X`] +
/// место под стрелку сортировки.
///
/// Аллоцирует копию подписи на раскладку (`layout_no_wrap` берёт `String`);
/// сам galley egui кэширует между кадрами, так что это O(колонок) мелких
/// аллокаций за кадр, не O(ячеек).
pub(crate) fn auto_width(ui: &Ui, name: &str, font: &FontId) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        normalized_font(font),
        egui::Color32::WHITE, // цвет здесь не важен — измеряем только ширину
    );
    galley.rect.width() + CELL_PAD_X * 2.0 + SORT_ARROW_W
}

/// Ширина колонки под `n` символов моноширинного шрифта: измеряем `0`
/// (все цифры в mono одной ширины) + отступы + стрелка, если сортируемая.
pub(crate) fn chars_width(ui: &Ui, n: u16, font: &FontId, sortable: bool) -> f32 {
    let g =
        ui.painter()
            .layout_no_wrap("0".to_owned(), normalized_font(font), egui::Color32::WHITE);
    let arrow = if sortable { SORT_ARROW_W } else { 0.0 };
    g.rect.width() * f32::from(n) + CELL_PAD_X * 2.0 + arrow
}

/// Запись кэша ширин `Auto`/`Chars`: ключ — колонка, шрифт, текст, масштаб.
#[derive(Clone, Debug)]
struct WidthEntry {
    col: usize,
    chars: Option<u16>,
    sortable: bool,
    size_bits: u32,
    family: egui::FontFamily,
    text: String,
    ppp_bits: u32,
    width: f32,
}

/// Переиспользуемые за кадр буферы раскладки колонок и кэш ширин `Auto`/`Chars`.
///
/// Лежат в состоянии виджета: в установившемся режиме кадр не аллоцирует
/// ни три `Vec` (видимые колонки, ширины, X-границы), ни копию подписи
/// на раскладку. Кэш ширин привязан к колонке, шрифту (размер и семейство),
/// тексту, `pixels_per_point` и набору шрифтов контекста.
#[doc(hidden)]
#[derive(Clone, Debug, Default)]
pub struct LayoutScratch {
    pub vis_cols: Vec<usize>,
    pub widths: Vec<f32>,
    pub col_xs: Vec<f32>,
    cache: Vec<WidthEntry>,
    /// Зонд набора шрифтов: галлея из кэша egui. `set_fonts`/`add_font`
    /// очищают этот кэш, и новая `Arc` означает, что ширины меряются заново
    /// (адрес `FontDefinitions` у egui постоянен и смену не выдаёт).
    fonts_probe: Option<std::sync::Arc<egui::Galley>>,
    /// Сколько раз ширина реально измерялась раскладкой (для тестов).
    pub measured: usize,
}

impl LayoutScratch {
    #[allow(clippy::too_many_arguments)]
    fn cached(
        &mut self,
        ui: &Ui,
        col: usize,
        chars: Option<u16>,
        sortable: bool,
        text: &str,
        font: &FontId,
    ) -> f32 {
        let font = normalized_font(font);
        let ppp = ui.ctx().pixels_per_point().to_bits();
        let probe = ui.fonts_mut(|f| {
            f.layout_no_wrap("|".into(), FontId::default(), egui::Color32::PLACEHOLDER)
        });
        if self
            .fonts_probe
            .as_ref()
            .is_none_or(|old| !std::sync::Arc::ptr_eq(old, &probe))
        {
            self.cache.clear();
        }
        // Прежнюю `Arc` держим до сравнения: адрес не может переиспользоваться.
        self.fonts_probe = Some(probe);
        if let Some(e) = self.cache.iter().find(|e| {
            e.col == col
                && e.chars == chars
                && e.sortable == sortable
                && e.size_bits == font.size.to_bits()
                && e.family == font.family
                && e.ppp_bits == ppp
                && e.text == text
        }) {
            return e.width;
        }
        self.measured += 1;
        let width = match chars {
            Some(n) => chars_width(ui, n, &font, sortable),
            None => auto_width(ui, text, &font),
        };
        self.cache.retain(|e| !(e.col == col && e.chars == chars));
        self.cache.push(WidthEntry {
            col,
            chars,
            sortable,
            size_bits: font.size.to_bits(),
            family: font.family,
            text: text.to_owned(),
            ppp_bits: ppp,
            width,
        });
        width
    }
}

/// Как [`compute_widths`], но в буферы `scratch` и с кэшем ширин `Auto`/`Chars`:
/// читает `scratch.vis_cols`, пишет `scratch.widths`.
#[doc(hidden)]
pub fn compute_widths_into(
    scratch: &mut LayoutScratch,
    cols: &[ColumnDef],
    overrides: &[Option<f32>],
    avail_w: f32,
    theme: &TableTheme,
    ui: &Ui,
) {
    let vis_cols = std::mem::take(&mut scratch.vis_cols);
    let mut widths = std::mem::take(&mut scratch.widths);
    widths_core(
        &vis_cols,
        cols,
        overrides,
        avail_w,
        theme,
        &mut widths,
        &mut |col, c| {
            let font = if col.mono {
                &theme.font_mono
            } else {
                &theme.font_ui
            };
            match col.sizing {
                Sizing::Auto => Some(scratch.cached(ui, c, None, false, &col.name, font)),
                Sizing::Chars(n) => {
                    Some(scratch.cached(ui, c, Some(n), col.sortable, "", &theme.font_mono))
                }
                _ => None,
            }
        },
    );
    scratch.vis_cols = vis_cols;
    scratch.widths = widths;
}

/// Как [`accumulate_xs`], но в `out` без новой аллокации.
#[doc(hidden)]
pub fn accumulate_xs_into(left_x: f32, widths: &[f32], out: &mut Vec<f32>) {
    out.clear();
    let start = finite_or(left_x, 0.0).clamp(-MAX_LAYOUT_EXTENT, MAX_LAYOUT_EXTENT);
    out.push(start);
    let mut acc = start;
    for &w in widths {
        acc = (f64::from(acc) + f64::from(dimension(w, 0.0)))
            .clamp(-f64::from(MAX_LAYOUT_EXTENT), f64::from(MAX_LAYOUT_EXTENT))
            as f32;
        out.push(acc);
    }
}

/// Итоговые ширины видимых колонок (`vis_cols` — номера в `cols`).
///
/// Приоритет: `overrides[col]` (ресайз пользователя) > `Fixed` > `Auto` /
/// `Chars` > `Stretch(weight)`; всё не уже `col.min`. `Stretch` делят
/// остаток `avail_w`. Сумма **может превышать** `avail_w`: фиксированные
/// ширины и минимумы не сжимаются, горизонтальной прокрутки нет — правые
/// колонки просто обрезаются клипом виджета.
#[doc(hidden)]
#[must_use]
pub fn compute_widths(
    vis_cols: &[usize],
    cols: &[ColumnDef],
    overrides: &[Option<f32>],
    avail_w: f32,
    theme: &TableTheme,
    ui: &Ui,
) -> Vec<f32> {
    let mut widths = Vec::new();
    widths_core(
        vis_cols,
        cols,
        overrides,
        avail_w,
        theme,
        &mut widths,
        &mut |col, _| {
            let font = if col.mono {
                &theme.font_mono
            } else {
                &theme.font_ui
            };
            match col.sizing {
                Sizing::Auto => Some(auto_width(ui, &col.name, font)),
                Sizing::Chars(n) => Some(chars_width(ui, n, &theme.font_mono, col.sortable)),
                _ => None,
            }
        },
    );
    widths
}

/// Общее ядро: `measure` даёт ширину `Auto`/`Chars`, для остальных — `None`.
fn widths_core(
    vis_cols: &[usize],
    cols: &[ColumnDef],
    overrides: &[Option<f32>],
    avail_w: f32,
    _theme: &TableTheme,
    widths: &mut Vec<f32>,
    measure: &mut dyn FnMut(&ColumnDef, usize) -> Option<f32>,
) {
    widths.clear();
    widths.resize(vis_cols.len(), 0.0_f32);
    let mut fixed_sum = 0.0_f32;
    let mut stretch_total_weight = 0.0_f64;
    let mut stretch_count = 0usize;

    // Проход 1 — Fixed / override / Auto / Chars.
    for (slot, &c) in vis_cols.iter().enumerate() {
        let col = &cols[c];
        let (min, max) = col.width_bounds();
        if let Some(w) = overrides.get(c).copied().flatten() {
            widths[slot] = dimension(w, 0.0).clamp(min, max);
            fixed_sum += widths[slot];
            continue;
        }
        let w = match col.sizing {
            Sizing::Fixed(w) => dimension(w, 0.0),
            Sizing::Auto | Sizing::Chars(_) => {
                let arrow = if matches!(col.sizing, Sizing::Auto) && !col.sortable {
                    SORT_ARROW_W
                } else {
                    0.0
                };
                let pad = dimension(col.padding_x, CELL_PAD_X);
                (measure(col, c).unwrap_or(0.0) + 2.0 * (pad - CELL_PAD_X) - arrow).max(0.0)
            }
            Sizing::Stretch(weight) => {
                stretch_total_weight += f64::from(finite_or(weight, 0.0).max(0.0));
                stretch_count += 1;
                continue;
            }
        };
        widths[slot] = dimension(w, 0.0).clamp(min, max);
        fixed_sum += widths[slot];
    }

    // Проход 2 — Stretch делят остаток (без override: те учтены выше).
    if stretch_count > 0 {
        let remain = (dimension(avail_w, 0.0) - fixed_sum).max(0.0);
        for (slot, &c) in vis_cols.iter().enumerate() {
            let col = &cols[c];
            let Sizing::Stretch(weight) = col.sizing else {
                continue;
            };
            if overrides.get(c).copied().flatten().is_some() {
                continue;
            }
            let share = if stretch_total_weight > 0.0 {
                (f64::from(remain)
                    * (f64::from(finite_or(weight, 0.0).max(0.0)) / stretch_total_weight))
                    as f32
            } else {
                // Stretch есть, но все веса нулевые — поровну.
                remain / stretch_count as f32
            };
            let (min, max) = col.width_bounds();
            widths[slot] = dimension(share, 0.0).clamp(min, max);
        }
    }
}

/// Кумулятивные X-координаты левого края каждой колонки, начиная с
/// `left_x`. Возвращает `widths.len() + 1` точек — последняя это правая
/// граница последней колонки.
#[doc(hidden)]
#[must_use]
pub fn accumulate_xs(left_x: f32, widths: &[f32]) -> Vec<f32> {
    let mut xs = Vec::with_capacity(widths.len() + 1);
    xs.push(finite_or(left_x, 0.0).clamp(-MAX_LAYOUT_EXTENT, MAX_LAYOUT_EXTENT));
    let mut acc = finite_or(left_x, 0.0).clamp(-MAX_LAYOUT_EXTENT, MAX_LAYOUT_EXTENT);
    for &w in widths {
        acc = (f64::from(acc) + f64::from(dimension(w, 0.0)))
            .clamp(-f64::from(MAX_LAYOUT_EXTENT), f64::from(MAX_LAYOUT_EXTENT))
            as f32;
        xs.push(acc);
    }
    xs
}

/// Верхняя граница локальной геометрии: при 2^20 f32 ещё различает 1/8 px.
/// Это защитный предел неверных config чисел, не размер виртуального источника.
pub const MAX_LAYOUT_EXTENT: f32 = 1_048_576.0;
/// Конечный локальный размер; обычные положительные значения сохраняются.
pub fn dimension(value: f32, fallback: f32) -> f32 {
    finite_or(value, fallback).clamp(0.0, MAX_LAYOUT_EXTENT)
}
/// Размер шрифта ограничен для защиты atlas/layout; family сохраняется.
pub fn normalized_font(font: &FontId) -> FontId {
    FontId::new(
        finite_or(font.size, 13.0).clamp(1.0, 512.0),
        font.family.clone(),
    )
}
/// Радиус совпадает с целочисленной геометрией CornerRadius egui.
pub fn normalized_corner_radius(outer: egui::Rect, value: f32) -> f32 {
    finite_or(value, 0.0)
        .clamp(
            0.0,
            outer.width().max(0.0).min(outer.height().max(0.0)) * 0.5,
        )
        .min(255.0)
        .floor()
}
/// Точное попадание в rounded outer frame, включая границу.
pub fn rounded_contains(outer: egui::Rect, radius: f32, p: egui::Pos2) -> bool {
    if !outer.contains(p) {
        return false;
    }
    let r = normalized_corner_radius(outer, radius);
    if r == 0.0 {
        return true;
    }
    let center = egui::Pos2::new(
        p.x.clamp(outer.left() + r, outer.right() - r),
        p.y.clamp(outer.top() + r, outer.bottom() - r),
    );
    p.distance_sq(center) <= r * r
}
/// Вписанный прямоугольник отдельной горизонтальной полосы. Не применять
/// ко всему body: на крайних полосах намеренно консервативно отсекает текст.
pub fn rounded_clip_rect(segment: egui::Rect, outer: egui::Rect, radius: f32) -> egui::Rect {
    let mut clip = segment.intersect(outer);
    let r = normalized_corner_radius(outer, radius);
    if r == 0.0 || (clip.width() <= 0.0 || clip.height() < 0.0) {
        return clip;
    }
    let distance = (clip.top() - outer.top())
        .min(outer.bottom() - clip.bottom())
        .max(0.0);
    if distance < r {
        let dy = r - distance;
        let inset = r - (r * r - dy * dy).max(0.0).sqrt();
        clip.min.x = clip.min.x.max(outer.left() + inset);
        clip.max.x = clip.max.x.min(outer.right() - inset);
    }
    clip
}

/// Вертикальная вписанная полоса для scrollbar и вертикальной сетки.
pub fn rounded_vertical_clip_rect(
    segment: egui::Rect,
    outer: egui::Rect,
    radius: f32,
) -> egui::Rect {
    let swap = |r: egui::Rect| {
        egui::Rect::from_min_max(egui::pos2(r.min.y, r.min.x), egui::pos2(r.max.y, r.max.x))
    };
    swap(rounded_clip_rect(swap(segment), swap(outer), radius))
}

#[cfg(test)]
mod scratch_tests {
    use super::*;
    use crate::TableState;
    use crate::api::TableRow;
    use crate::{TableConfig, virtual_table};
    use egui::Id;

    struct R;
    impl TableRow for R {
        fn cell(&self, _c: usize, out: &mut String) {
            out.clear();
            out.push('x');
        }
        fn compare(&self, _o: &Self, _c: usize) -> std::cmp::Ordering {
            std::cmp::Ordering::Equal
        }
        fn matches(&self, _n: &str) -> bool {
            true
        }
    }

    #[test]
    fn column_buffers_are_reused_and_auto_chars_widths_are_measured_once() {
        // P10: три Vec и копия подписи на Auto/Chars колонку — каждый кадр.
        let rig = egui_test_rig::Rig::new([400.0, 200.0]).warmed_up();
        let rows = vec![R, R, R];
        let mut cols = vec![
            ColumnDef::new("Автоширина"),
            ColumnDef::new("n").chars(6).sortable(true),
            ColumnDef::new("rest").stretch(1.0),
        ];
        let mut theme = TableTheme::default();
        let cfg = TableConfig::default();
        let mut state = TableState::new();
        let frame = |cols: &[ColumnDef], theme: &TableTheme, state: &mut TableState| {
            rig.frame(vec![], |ui| {
                virtual_table(ui, Id::unique("sc"), &rows, 0, cols, &cfg, theme, state);
            });
        };
        frame(&cols, &theme, &mut state);
        assert_eq!(state.layout_scratch.measured, 2, "Auto + Chars");
        let ptr = state.layout_scratch.widths.as_ptr();
        let cap = state.layout_scratch.col_xs.capacity();
        for _ in 0..5 {
            frame(&cols, &theme, &mut state);
        }
        assert_eq!(state.layout_scratch.measured, 2, "без повторных измерений");
        assert_eq!(state.layout_scratch.widths.as_ptr(), ptr, "буфер тот же");
        assert_eq!(state.layout_scratch.col_xs.capacity(), cap);
        // Смена подписи или шрифта — одно новое измерение на колонку.
        cols[0].name = "Другая подпись".into();
        frame(&cols, &theme, &mut state);
        assert_eq!(state.layout_scratch.measured, 3);
        theme.font_mono = egui::FontId::monospace(16.0);
        frame(&cols, &theme, &mut state);
        assert_eq!(state.layout_scratch.measured, 4, "Chars по mono-шрифту");
        let w = state.layout_scratch.widths.clone();
        assert!(w[0] > 40.0 && w[1] > 40.0, "{w:?}");
        // Смена набора шрифтов контекста (скин, догрузка UI-шрифта): ширины
        // меряются заново, а не берутся из кэша прежних метрик.
        let mut fonts = egui::FontDefinitions::default();
        let first = fonts.families[&egui::FontFamily::Proportional][0].clone();
        let data = fonts.font_data[&first].clone();
        fonts.font_data.insert("copy".into(), data);
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(0, "copy".into());
        rig.ctx().set_fonts(fonts);
        frame(&cols, &theme, &mut state);
        frame(&cols, &theme, &mut state);
        assert_eq!(
            state.layout_scratch.measured, 6,
            "смена шрифтов — переизмерение"
        );
    }
}

#[cfg(test)]
mod editor_scratch_tests {
    use crate::api::TableRow;
    use crate::{ColumnDef, TableConfig, TableState, TableTheme, virtual_table};
    use egui::Id;

    struct R;
    impl TableRow for R {
        fn cell(&self, _c: usize, out: &mut String) {
            out.clear();
            out.push_str("value that needs a heap buffer");
        }
        fn cell_editable(&self, _c: usize) -> bool {
            true
        }
        fn compare(&self, _o: &Self, _c: usize) -> std::cmp::Ordering {
            std::cmp::Ordering::Equal
        }
        fn matches(&self, _n: &str) -> bool {
            true
        }
    }

    #[test]
    fn editor_check_reuses_one_buffer_across_frames() {
        // P10: `String::new()` на каждый кадр открытой правки.
        let rig = egui_test_rig::Rig::new([400.0, 200.0]).warmed_up();
        let rows = vec![R, R];
        let cols = vec![ColumnDef::new("a").fixed(200.0)];
        let (theme, cfg) = (
            TableTheme::default(),
            TableConfig {
                text_editable: true,
                ..Default::default()
            },
        );
        let mut state = TableState::new();
        assert!(state.start_editing(0, 0, "value that needs a heap buffer".into()));
        let frame = |state: &mut TableState| {
            rig.frame(vec![], |ui| {
                virtual_table(ui, Id::unique("es"), &rows, 0, &cols, &cfg, &theme, state);
            });
        };
        frame(&mut state);
        frame(&mut state);
        let ptr = state.edit_scratch.as_ptr();
        assert!(state.edit_scratch.capacity() > 0);
        for _ in 0..5 {
            frame(&mut state);
        }
        assert!(state.is_editing());
        assert_eq!(state.edit_scratch.as_ptr(), ptr, "буфер тот же");
    }
}

/// Остаток колёсной дельты для родителя после прокрутки списка из `before` в
/// `after` (в строках, диапазон `0..=max`). Внутри диапазона список забирает
/// дельту целиком — как вложенный `ScrollArea` egui: иначе ошибка округления
/// (~1e-6) «прокручивала» родителя и снимала у него `stick_to_bottom`. Остаток —
/// только когда список упёрся в край.
#[doc(hidden)]
#[must_use]
pub fn wheel_leftover(dy: f32, before: f64, after: f64, max: f64, row_h: f32) -> f32 {
    if after > 0.0 && after < max {
        return 0.0;
    }
    let used = ((before - after) * f64::from(row_h)) as f32;
    let rest = dy - used;
    // Шум округления f32↔f64 — не прокрутка.
    if rest.abs() < 1e-3 { 0.0 } else { rest }
}

#[cfg(test)]
mod wheel_tests {
    use super::wheel_leftover;

    #[test]
    fn inside_the_range_the_list_takes_the_whole_delta() {
        // Ревью L1: 0.1 строки прокрутки давали остаток ~1e-6 родителю.
        assert_eq!(wheel_leftover(-3.3, 10.0, 10.15, 100.0, 22.0), 0.0);
        assert_eq!(wheel_leftover(7.0, 10.0, 9.6818181, 100.0, 22.0), 0.0);
    }

    #[test]
    fn at_an_edge_the_unscrolled_rest_goes_to_the_parent() {
        // Вниз на 100 px, а до конца было 2 строки по 20 px: 60 px родителю.
        assert_eq!(wheel_leftover(-100.0, 98.0, 100.0, 100.0, 20.0), -60.0);
        // Уже у верха: всё родителю.
        assert_eq!(wheel_leftover(30.0, 0.0, 0.0, 100.0, 20.0), 30.0);
    }
}
