//! Геометрия кадра: колонки, ячейки, `Auto` bpr, hit-test.
//!
//! Всё в пикселях экрана. Колонки слева направо:
//! `[гаттер] │ адрес │ данные │ [текст] │ [overview] │ [скроллбар]`.
//! Чистая арифметика вынесена в `columns` — тестируется без egui.

#![warn(missing_docs)]

use egui::{FontId, Painter, Pos2, Rect, Vec2};

use crate::config::{BytesPerRow, HexConfig, cell_chars};
use crate::events::Column;
use crate::theme::HexTheme;

/// Горизонтальный отступ от краёв и между колонками (в px).
pub const PAD: f32 = 6.0;
/// Ширина гаттера (закладки + энтропия).
pub const GUTTER_W: f32 = 10.0;
/// Ширина полосы прокрутки.
pub const SCROLLBAR_W: f32 = 10.0;
/// Нижняя граница размера шрифта (логические точки).
pub const FONT_MIN: f32 = 9.0;
/// Верхняя граница размера шрифта (логические точки).
pub const FONT_MAX: f32 = 24.0;

/// Результат hit-test.
#[derive(Copy, Clone, PartialEq, Debug)]
pub enum Hit {
    /// Ячейка данных/текста: смещение первого байта юнита.
    Cell {
        /// Смещение первого байта юнита ячейки.
        offset: u64,
        /// Колонка, в которой лежит ячейка.
        column: Column,
        /// Верхний нибл (левая половина ячейки).
        nibble_hi: bool,
        /// Курсор над самой ячейкой, а не в зазоре.
        exact: bool,
    },
    /// Адресная колонка/гаттер: смещение начала строки.
    Address(u64),
    /// Строка заголовка колонок.
    Header,
    /// Overview-полоса: доля высоты `0..=1`.
    Overview(f32),
    /// Полоса прокрутки.
    Scrollbar,
    /// Строка за концом данных или пустая зона.
    Empty,
}

/// Геометрия кадра — считается один раз и передаётся во все подсистемы.
#[derive(Clone, Debug)]
pub struct Geometry {
    /// Весь прямоугольник виджета.
    pub outer: Rect,
    /// Область строк (под заголовком, левее overview/скроллбара).
    pub body: Rect,
    /// Заголовок колонок; `None` при `header: false`.
    pub header: Option<Rect>,
    /// X левого края гаттера (закладки + энтропия).
    pub gutter_x: f32,
    /// Ширина гаттера; `0`, если гаттера нет.
    pub gutter_w: f32,
    /// X левого края колонки адреса.
    pub addr_x: f32,
    /// Ширина колонки адреса.
    pub addr_w: f32,
    /// X левого края колонки данных.
    pub data_x: f32,
    /// Ширина колонки данных.
    pub data_w: f32,
    /// `None` — текстовой колонки нет.
    pub text_x: Option<f32>,
    /// Ширина текстовой колонки; `0`, если её нет.
    pub text_w: f32,
    /// Полоса overview; `None` — выключена.
    pub overview: Option<Rect>,
    /// Полоса прокрутки; `None` — не нужна (всё помещается).
    pub scroll: Option<Rect>,
    /// Высота строки (логические точки).
    pub row_h: f32,
    /// Ширина одного моноширинного символа (логические точки).
    pub char_w: f32,
    /// Шрифт ячеек.
    pub font: FontId,
    /// Смещение центра галлеи от верха для общей базовой линии.
    pub text_dy: f32,
    /// Сколько строк помещается в `body` (дробное).
    pub rows_fitting: f32,
    /// Байт в строке.
    pub bpr: usize,
    /// Байт в юните (ячейке данных).
    pub unit_bytes: usize,
    /// Символов в ячейке данных (без разделителя).
    pub cell_chars: usize,
    /// Ячеек данных в строке.
    pub cells: usize,
    /// Ячеек данных в группе между пунктирными зазорами.
    pub group_cells: usize,
    /// Цифр в адресе.
    pub addr_digits: usize,
    /// Всего строк источника (с учётом сжатия дырок).
    pub total_rows: u64,
}

impl Geometry {
    /// Ширина ячейки данных с разделителем.
    #[inline]
    pub fn cell_px(&self) -> f32 {
        (self.cell_chars + 1) as f32 * self.char_w
    }

    /// Ширина группы ячеек с межгрупповым зазором.
    #[inline]
    pub fn group_px(&self) -> f32 {
        self.group_cells as f32 * self.cell_px() + self.char_w
    }

    /// X левого края ячейки данных `i`.
    #[inline]
    pub fn cell_x(&self, i: usize) -> f32 {
        self.data_x + i as f32 * self.cell_px() + (i / self.group_cells) as f32 * self.char_w
    }

    /// Ширина глифов ячейки данных (без разделителя).
    #[inline]
    pub fn cell_w(&self) -> f32 {
        self.cell_chars as f32 * self.char_w
    }

    /// X левого края ячейки текста `i` (байт `i` строки).
    #[inline]
    pub fn text_cell_x(&self, i: usize) -> Option<f32> {
        self.text_x.map(|x| x + i as f32 * self.char_w)
    }

    /// Y верхней грани строки `row` при прокрутке `(first, frac)`.
    #[inline]
    pub fn row_y(&self, first: u64, frac: f32, row: u64) -> f32 {
        // Разность — в целых: `f64` теряет единицы уже на 2⁵³.
        let rel = (i128::from(row) - i128::from(first)) as f32;
        self.body.top() + (rel - frac) * self.row_h
    }

    /// Строка под координатой `y` (без проверки на `total_rows`).
    #[inline]
    pub fn row_at_y(&self, first: u64, frac: f32, y: f32) -> Option<u64> {
        if y < self.body.top() || y >= self.body.bottom() {
            return None;
        }
        let rel = (y - self.body.top()) / self.row_h + frac;
        if rel < 0.0 {
            return None;
        }
        Some(first.saturating_add(rel.floor() as u64))
    }

    /// Прямоугольник ячейки данных `i` в строке с верхом `y`.
    #[inline]
    pub fn cell_rect(&self, y: f32, i: usize) -> Rect {
        let x = self.cell_x(i);
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(self.cell_w(), self.row_h))
    }

    /// Прямоугольник ячейки текста `i`.
    #[inline]
    pub fn text_cell_rect(&self, y: f32, i: usize) -> Option<Rect> {
        self.text_cell_x(i)
            .map(|x| Rect::from_min_size(Pos2::new(x, y), Vec2::new(self.char_w, self.row_h)))
    }

    /// Индекс ячейки данных по X (с зажимом в `[0, cells)`), `exact` —
    /// курсор над глифами.
    pub fn data_cell_at_x(&self, x: f32) -> (usize, bool, bool) {
        let rel = x - self.data_x;
        if rel < 0.0 {
            return (0, false, true);
        }
        let g = (rel / self.group_px()).floor() as usize;
        let within = rel - g as f32 * self.group_px();
        let c = ((within / self.cell_px()).floor() as usize).min(self.group_cells - 1);
        let i = (g * self.group_cells + c).min(self.cells.saturating_sub(1));
        let in_cell = within - c as f32 * self.cell_px();
        let exact = in_cell < self.cell_w() && (g * self.group_cells + c) < self.cells;
        let nibble_hi = in_cell < self.cell_w() * 0.5;
        (i, exact, nibble_hi)
    }

    /// Правая граница зоны данных (включая зазор до текста).
    #[inline]
    pub fn data_right(&self) -> f32 {
        self.data_x + self.data_w
    }

    /// Hit-test позиции курсора.
    pub fn hit(&self, pos: Pos2, first: u64, frac: f32, len: u64) -> Hit {
        if !self.outer.contains(pos) {
            return Hit::Empty;
        }
        if let Some(ov) = self.overview
            && ov.contains(pos)
        {
            let t = ((pos.y - ov.top()) / ov.height().max(1.0)).clamp(0.0, 1.0);
            return Hit::Overview(t);
        }
        if let Some(sb) = self.scroll
            && sb.contains(pos)
        {
            return Hit::Scrollbar;
        }
        if let Some(h) = self.header
            && h.contains(pos)
        {
            return Hit::Header;
        }
        let Some(row) = self.row_at_y(first, frac, pos.y) else {
            return Hit::Empty;
        };
        if row >= self.total_rows {
            return Hit::Empty;
        }
        let row_off = row * self.bpr as u64;
        if row_off >= len {
            return Hit::Empty;
        }
        let x = pos.x;
        // Гаттер + адрес: до середины зазора перед данными.
        if self.addr_digits > 0 && x < self.data_x - self.char_w {
            return Hit::Address(row_off);
        }
        // Текст: от середины зазора перед текстом.
        if let Some(tx) = self.text_x
            && x >= tx - self.char_w
        {
            let rel = x - tx;
            let i = ((rel / self.char_w).floor().max(0.0) as usize).min(self.bpr - 1);
            let exact = (0.0..self.text_w).contains(&rel);
            let offset = row_off + i as u64;
            // Хвост частичной последней строки — зажим к последнему байту.
            let (offset, exact) = if offset >= len {
                (len - 1, false)
            } else {
                (offset, exact)
            };
            return Hit::Cell {
                offset,
                column: Column::Text,
                nibble_hi: true,
                exact,
            };
        }
        let (i, exact, nibble_hi) = self.data_cell_at_x(x);
        let offset = row_off + (i * self.unit_bytes) as u64;
        let (offset, exact) = if offset >= len {
            // Последний юнит строки может быть неполным — зажим к его началу.
            let last_unit = (len - 1 - row_off) / self.unit_bytes as u64 * self.unit_bytes as u64;
            (row_off + last_unit, false)
        } else {
            (offset, exact)
        };
        Hit::Cell {
            offset,
            column: Column::Data,
            nibble_hi,
            exact,
        }
    }
}

/// Ширина данных для `bpr` байт (px): ячейки + разделители + межгрупповые
/// зазоры.
fn data_width(
    bpr: usize,
    unit_bytes: usize,
    cell_chars: usize,
    group_cells: usize,
    cw: f32,
) -> f32 {
    let cells = bpr / unit_bytes;
    if cells == 0 {
        return 0.0;
    }
    let groups = cells.div_ceil(group_cells);
    (cells * cell_chars + (cells - 1) + (groups - 1)) as f32 * cw
}

/// Группа в ячейках: `group_bytes / unit_bytes`, минимум 1; 0 — без групп
/// (одна группа на всю строку).
fn group_cells_of(cfg: &HexConfig, cells_max: usize) -> usize {
    let ub = cfg.unit.bytes();
    if cfg.group_bytes == 0 {
        return cells_max.max(1);
    }
    (usize::from(cfg.group_bytes) / ub).max(1)
}

/// Максимальный `bpr`, кратный шагу, при котором данные (+ текст)
/// помещаются в `avail` px.
pub(crate) fn auto_bpr(avail: f32, cw: f32, cfg: &HexConfig) -> usize {
    let ub = cfg.unit.bytes();
    let step = if cfg.group_bytes == 0 {
        ub
    } else {
        // Кратно и юниту, и группе (группа кратна юниту — иначе юнит).
        let g = usize::from(cfg.group_bytes);
        if g % ub == 0 { g } else { ub }
    };
    let cc = cell_chars(cfg.radix, cfg.unit);
    let gc = group_cells_of(cfg, BytesPerRow::MAX / ub);
    let text_gap = if cfg.text_column { 2.0 * cw } else { 0.0 };
    let mut best = step;
    let mut bpr = step;
    while bpr <= BytesPerRow::MAX {
        let w = data_width(bpr, ub, cc, gc, cw)
            + text_gap
            + if cfg.text_column {
                bpr as f32 * cw
            } else {
                0.0
            };
        if w <= avail {
            best = bpr;
        } else {
            break;
        }
        bpr += step;
    }
    best.min(BytesPerRow::MAX)
}

/// Чистый расчёт колонок. `need_bar` — резервировать скроллбар.
pub(crate) fn columns(
    outer: Rect,
    cfg: &HexConfig,
    font: FontId,
    char_w: f32,
    row_h: f32,
    text_dy: f32,
    len: u64,
    base: u64,
    overview_w: f32,
    need_bar: bool,
) -> Geometry {
    let cw = char_w.max(1.0);
    let row_h = row_h.max(1.0);
    let unit_bytes = cfg.unit.bytes();
    let cell_chars = cell_chars(cfg.radix, cfg.unit);
    let addr_digits = cfg.address_width.digits(base, len);
    let gutter_w = if cfg.gutter { GUTTER_W } else { 0.0 };
    let addr_w = addr_digits as f32 * cw;
    let bar_w = if need_bar { SCROLLBAR_W } else { 0.0 };

    let left = outer.left() + PAD;
    let right_limit = outer.right() - PAD - bar_w - overview_w;
    let addr_gap = if addr_digits > 0 { 2.0 * cw } else { 0.0 };
    let data_x = left + gutter_w + addr_w + addr_gap;
    let bpr = match cfg.bytes_per_row {
        BytesPerRow::Fixed(n) => BytesPerRow::normalize(usize::from(n), cfg.unit),
        BytesPerRow::Auto => {
            // Auto всегда резервирует скроллбар — иначе bpr «дышит» вместе с
            // появлением полосы.
            let avail = outer.right() - PAD - SCROLLBAR_W - overview_w - data_x;
            auto_bpr(avail.max(0.0), cw, cfg)
        }
    };
    let cells = bpr / unit_bytes;
    let group_cells = group_cells_of(cfg, cells).min(cells.max(1));
    let data_w = data_width(bpr, unit_bytes, cell_chars, group_cells, cw);
    let (text_x, text_w) = if cfg.text_column {
        let w = bpr as f32 * cw;
        // «Естественное» положение — сразу за данными; «прижатое» — у правого
        // края области строк с отступом в символ (как в HxD/010/IDA). Берём
        // правое, но не левее естественного: на узком окне колонки не налезут.
        let natural = data_x + data_w + 2.0 * cw;
        let x = match cfg.text_align {
            crate::config::TextAlign::Right => (right_limit - w - cw).max(natural),
            crate::config::TextAlign::Natural => natural,
        };
        (Some(x), w)
    } else {
        (None, 0.0)
    };

    let header_h = if cfg.header { row_h } else { 0.0 };
    let header = cfg.header.then(|| {
        Rect::from_min_max(
            outer.left_top(),
            Pos2::new(right_limit + PAD, outer.top() + header_h),
        )
    });
    let body = Rect::from_min_max(
        Pos2::new(outer.left(), outer.top() + header_h),
        Pos2::new(right_limit + PAD, outer.bottom()),
    );
    let overview = (overview_w > 0.0).then(|| {
        Rect::from_min_max(
            Pos2::new(right_limit + PAD, outer.top()),
            Pos2::new(right_limit + PAD + overview_w, outer.bottom()),
        )
    });
    let scroll = need_bar.then(|| {
        Rect::from_min_max(
            Pos2::new(outer.right() - SCROLLBAR_W, outer.top()),
            outer.right_bottom(),
        )
    });
    let total_rows = len.div_ceil(bpr as u64);
    Geometry {
        outer,
        body,
        header,
        gutter_x: left,
        gutter_w,
        addr_x: left + gutter_w,
        addr_w,
        data_x,
        data_w,
        text_x,
        text_w,
        overview,
        scroll,
        row_h,
        char_w: cw,
        font,
        text_dy,
        rows_fitting: (body.height() / row_h).max(0.0),
        bpr,
        unit_bytes,
        cell_chars,
        cells,
        group_cells,
        addr_digits,
        total_rows,
    }
}

/// Высота строки по размеру шрифта.
#[inline]
pub(crate) fn row_height(font_size: f32) -> f32 {
    (font_size + 5.0).round()
}

/// Измерить шрифт и посчитать геометрию. `rows_override` — число дисплейных
/// строк при сжатии дырок: от него, а не от `len / bpr`, зависит, нужен ли
/// скроллбар.
pub(crate) fn compute_geometry(
    painter: &Painter,
    outer: Rect,
    cfg: &HexConfig,
    theme: &HexTheme,
    font_size: f32,
    len: u64,
    base: u64,
    rows_override: Option<u64>,
) -> Geometry {
    let font = FontId::new(font_size, theme.font_family.clone());
    let row_h = row_height(font_size);
    // Ширина символа и вертикальный сдвиг — по эталонной галлее: одна
    // базовая линия на все колонки.
    let probe = painter.layout_no_wrap("Xg".to_owned(), font.clone(), theme.fg);
    let char_w = (probe.rect.width() * 0.5).max(1.0);
    let text_dy = egui_mods_core::text::ink_center_y(&probe);
    let overview_w = if cfg.overview == crate::config::OverviewMode::Off {
        0.0
    } else {
        cfg.overview_width_px()
    };
    // Нужен ли скроллбар — по фиксированному bpr; для Auto считаем по
    // предварительной геометрии (bar зарезервирован всегда).
    let pre = columns(
        outer,
        cfg,
        font.clone(),
        char_w,
        row_h,
        text_dy,
        len,
        base,
        overview_w,
        true,
    );
    let rows = rows_override.unwrap_or(pre.total_rows);
    let need_bar = rows as f64 * f64::from(row_h) > f64::from(pre.body.height());
    if need_bar {
        pre
    } else {
        columns(
            outer, cfg, font, char_w, row_h, text_dy, len, base, overview_w, false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Radix, Unit};

    fn geo(cfg: &HexConfig, w: f32) -> Geometry {
        columns(
            Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(w, 300.0)),
            cfg,
            FontId::monospace(13.0),
            7.0,
            18.0,
            9.0,
            1 << 20,
            0x1000,
            28.0,
            true,
        )
    }

    #[test]
    fn hit_test_is_inverse_of_geometry() {
        let radices = [Radix::Hex, Radix::Dec, Radix::Oct, Radix::Bin];
        let units = [Unit::U8, Unit::U16, Unit::U32, Unit::U64];
        for &radix in &radices {
            for &unit in &units {
                for bpr in [1usize, 4, 8, 16, 24, 32, 64] {
                    for group in [0u8, 1, 2, 4, 8] {
                        if bpr < unit.bytes() {
                            continue;
                        }
                        let mut cfg = HexConfig::default();
                        cfg.radix = radix;
                        cfg.unit = unit;
                        cfg.group_bytes = group;
                        cfg.bytes_per_row = BytesPerRow::Fixed(bpr as u16);
                        let g = geo(&cfg, 40_000.0);
                        assert_eq!(g.bpr, BytesPerRow::normalize(bpr, unit));
                        let y = g.row_y(0, 0.0, 3);
                        for i in 0..g.cells {
                            let r = g.cell_rect(y, i);
                            let hit = g.hit(r.center(), 0, 0.0, 1 << 20);
                            let want = Hit::Cell {
                                offset: 3 * g.bpr as u64 + (i * g.unit_bytes) as u64,
                                column: Column::Data,
                                nibble_hi: false,
                                exact: true,
                            };
                            // Центр ячейки — нижний нибл (правая половина).
                            assert_eq!(
                                hit, want,
                                "radix {radix:?} unit {unit:?} bpr {bpr} group {group} cell {i}"
                            );
                            let left = Pos2::new(r.left() + 1.0, r.center().y);
                            assert!(matches!(
                                g.hit(left, 0, 0.0, 1 << 20),
                                Hit::Cell {
                                    nibble_hi: true,
                                    ..
                                }
                            ));
                        }
                        for i in 0..g.bpr {
                            let r = g.text_cell_rect(y, i).unwrap();
                            let hit = g.hit(r.center(), 0, 0.0, 1 << 20);
                            assert_eq!(
                                hit,
                                Hit::Cell {
                                    offset: 3 * g.bpr as u64 + i as u64,
                                    column: Column::Text,
                                    nibble_hi: true,
                                    exact: true,
                                }
                            );
                        }
                        // Ячейки не пересекаются и идут слева направо.
                        for i in 1..g.cells {
                            assert!(g.cell_x(i) >= g.cell_x(i - 1) + g.cell_w());
                        }
                        assert!(g.text_x.unwrap() >= g.data_right());
                    }
                }
            }
        }
    }

    #[test]
    fn gaps_snap_to_nearest_cell_but_not_exact() {
        let mut cfg = HexConfig::default();
        cfg.bytes_per_row = BytesPerRow::Fixed(16);
        let g = geo(&cfg, 2000.0);
        let y = g.row_y(0, 0.0, 0);
        // Зазор между ячейками 3 и 4 (граница группы) — к 3, не exact.
        let x = g.cell_x(3) + g.cell_w() + 0.5 * g.char_w;
        match g.hit(Pos2::new(x, y + 5.0), 0, 0.0, 1 << 20) {
            Hit::Cell { offset, exact, .. } => {
                assert_eq!(offset, 3);
                assert!(!exact);
            }
            other => panic!("{other:?}"),
        }
        // Далеко правее всех ячеек данных, но левее текста — последняя ячейка.
        let x = g.data_right() + 0.5 * g.char_w;
        assert!(matches!(
            g.hit(Pos2::new(x, y + 5.0), 0, 0.0, 1 << 20),
            Hit::Cell {
                offset: 15,
                column: Column::Data,
                ..
            }
        ));
        // Гаттер/адрес.
        assert_eq!(
            g.hit(Pos2::new(g.addr_x + 2.0, y + 5.0), 0, 0.0, 1 << 20),
            Hit::Address(0)
        );
        // Заголовок, overview, скроллбар.
        assert_eq!(
            g.hit(g.header.unwrap().center(), 0, 0.0, 1 << 20),
            Hit::Header
        );
        assert!(matches!(
            g.hit(g.overview.unwrap().center(), 0, 0.0, 1 << 20),
            Hit::Overview(_)
        ));
        assert_eq!(
            g.hit(g.scroll.unwrap().center(), 0, 0.0, 1 << 20),
            Hit::Scrollbar
        );
        // За концом данных: пустой источник — Empty; хвост частичной
        // строки — зажим к последнему байту/юниту, не exact.
        assert_eq!(g.hit(g.cell_rect(y, 0).center(), 0, 0.0, 0), Hit::Empty);
        assert_eq!(
            g.hit(g.cell_rect(y, 9).center(), 0, 0.0, 5),
            Hit::Cell {
                offset: 4,
                column: Column::Data,
                nibble_hi: false,
                exact: false
            }
        );
        assert_eq!(
            g.hit(g.text_cell_rect(y, 9).unwrap().center(), 0, 0.0, 5),
            Hit::Cell {
                offset: 4,
                column: Column::Text,
                nibble_hi: true,
                exact: false
            }
        );
        // Вне outer.
        assert_eq!(
            g.hit(Pos2::new(-100.0, -100.0), 0, 0.0, 1 << 20),
            Hit::Empty
        );
    }

    #[test]
    fn auto_bpr_is_multiple_of_group_and_fits() {
        let mut cfg = HexConfig::default();
        cfg.group_bytes = 4;
        for w in [200.0, 400.0, 800.0, 1600.0, 3200.0] {
            let g = geo(&cfg, w);
            assert_eq!(g.bpr % 4, 0, "w={w} bpr={}", g.bpr);
            assert!(g.bpr >= 4);
            let right = g.text_x.unwrap() + g.text_w;
            let limit = g.outer.right() - PAD - SCROLLBAR_W - 28.0;
            if g.bpr > 4 {
                assert!(right <= limit + 0.01, "w={w}: {right} > {limit}");
                // На шаг больше уже не влезает.
                let mut c2 = cfg.clone();
                c2.bytes_per_row = BytesPerRow::Fixed((g.bpr + 4) as u16);
                let g2 = geo(&c2, w);
                assert!(g2.text_x.unwrap() + g2.text_w > limit);
            }
        }
        // Без текстовой колонки влезает больше.
        let with = geo(&cfg, 800.0).bpr;
        cfg.text_column = false;
        assert!(geo(&cfg, 800.0).bpr > with);
        // Юнит u32 при group 0: шаг 4, группа — вся строка.
        cfg.group_bytes = 0;
        cfg.unit = Unit::U32;
        let g = geo(&cfg, 800.0);
        assert_eq!(g.bpr % 4, 0);
        assert_eq!(g.group_cells, g.cells);
        // Верхняя граница.
        cfg.unit = Unit::U8;
        assert_eq!(geo(&cfg, 100_000.0).bpr, BytesPerRow::MAX);
    }

    #[test]
    fn rows_and_scroll_math() {
        let mut cfg = HexConfig::default();
        cfg.bytes_per_row = BytesPerRow::Fixed(16);
        let g = geo(&cfg, 800.0);
        assert_eq!(g.total_rows, (1u64 << 20) / 16);
        let y0 = g.row_y(100, 0.25, 100);
        assert!((y0 - (g.body.top() - 0.25 * g.row_h)).abs() < 1e-3);
        assert_eq!(g.row_at_y(100, 0.25, g.body.top() + 1.0), Some(100));
        assert_eq!(
            g.row_at_y(100, 0.25, g.body.top() + 0.8 * g.row_h),
            Some(101)
        );
        assert_eq!(g.row_at_y(100, 0.0, g.body.top() - 1.0), None);
        // Огромные номера строк не теряют точности.
        let big = (1u64 << 60) + 7;
        assert!((g.row_y(big, 0.0, big + 2) - (g.body.top() + 2.0 * g.row_h)).abs() < 1e-3);
        assert_eq!(
            g.row_at_y(big, 0.0, g.body.top() + 2.5 * g.row_h),
            Some(big + 2)
        );
    }

    #[test]
    fn header_and_bar_toggle_layout() {
        let mut cfg = HexConfig::default();
        cfg.header = false;
        cfg.gutter = false;
        cfg.overview = crate::config::OverviewMode::Off;
        let g = columns(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 200.0)),
            &cfg,
            FontId::monospace(13.0),
            7.0,
            18.0,
            9.0,
            100,
            0,
            0.0,
            false,
        );
        assert!(g.header.is_none());
        assert!(g.scroll.is_none());
        assert!(g.overview.is_none());
        assert_eq!(g.gutter_w, 0.0);
        assert_eq!(g.body.top(), 0.0);
        assert_eq!(g.addr_x, PAD);
        assert_eq!(g.addr_digits, 8);
    }

    #[test]
    fn hidden_address_reclaims_width_and_preserves_byte_hit_testing() {
        let mut cfg = HexConfig::default();
        cfg.gutter = false;
        cfg.text_column = false;
        let visible = geo(&cfg, 400.0);
        cfg.address_width = crate::config::AddressWidth::Hidden;
        let hidden = geo(&cfg, 400.0);
        assert_eq!(hidden.addr_w, 0.0);
        assert_eq!(hidden.addr_digits, 0);
        assert_eq!(hidden.data_x, hidden.outer.left() + PAD);
        assert!(hidden.bpr > visible.bpr);
        for i in 0..hidden.bpr {
            assert_eq!(
                hidden.hit(
                    Pos2::new(hidden.cell_x(i) + 1.0, hidden.body.top() + 5.0),
                    0,
                    0.0,
                    1 << 20,
                ),
                Hit::Cell {
                    offset: i as u64,
                    column: Column::Data,
                    nibble_hi: true,
                    exact: true,
                }
            );
        }
    }
}
