//! Общий каркас кадра виртуального тела — для таблицы и дерева.
//!
//! И `virtual_table`, и `virtual_tree` рисуют один и тот же скелет: шапка
//! сверху, тело со строками, полоса прокрутки справа, внешняя рамка и сетка,
//! колесо/автопрокрутка/`scroll_to`, Ctrl+A и Ctrl+C. Отличаются только
//! источник строк (отображение `display -> source` против плоского вида
//! дерева), отрисовка ячеек и отступы/треугольники дерева. Здесь — всё
//! общее; виджеты вызывают эти функции в том же порядке, что и раньше
//! (порядок отрисовки и обращений к `ui` — часть контракта, его фиксируют
//! снимки кадра в `tests/frame_snapshot.rs` обоих крейтов).
//!
//! Модуль скрыт из документации: это внутренний слой пары
//! `egui-vtable` / `egui-vtree`, а не API для потребителей.

use crate::api::{ColumnDef, Selection, TableTheme};
use crate::column_state::ColumnState;
use crate::dnd::{self, DropHover, DropMark, RowDragPayload};
use crate::layout::{
    LayoutScratch, accumulate_xs_into, compute_widths_into, normalized_corner_radius,
    rounded_clip_rect, rounded_contains, wheel_leftover,
};
use crate::paint::{self, SCROLLBAR_W};
use egui::{Color32, CornerRadius, Id, Key, Painter, Pos2, Rect, Ui};
use egui_mods_core::{clipper::VisibleRange, visible_rows};

/// Геометрия кадра: прямоугольники шапки/тела/полосы прокрутки и пределы
/// прокрутки. Чистая функция от размера, числа строк и высоты строки.
#[derive(Copy, Clone, Debug)]
pub struct FrameGeom {
    /// Вся площадь виджета.
    pub outer: Rect,
    /// Нормализованный радиус скругления рамки.
    pub radius: f32,
    /// Санитизированная высота строки.
    pub row_h: f32,
    /// Число строк отображения.
    pub n: usize,
    pub header_rect: Rect,
    pub body_rect: Rect,
    pub scroll_rect: Rect,
    /// Ширина области без полосы прокрутки.
    pub inner_w: f32,
    /// Ширина полосы прокрутки (0 — полосы нет).
    pub bar_w: f32,
    pub body_h: f32,
    /// Сколько целых строк помещается в тело.
    pub rows_fitting: f32,
    pub max_scroll_row: f64,
}

impl FrameGeom {
    /// `header` — есть ли шапка; `n` — число строк отображения.
    #[must_use]
    pub fn new(outer: Rect, corner_radius: f32, header: bool, row_h: f32, n: usize) -> Self {
        let radius = normalized_corner_radius(outer, corner_radius);
        let header_h = if header { row_h.max(18.0) } else { 0.0 };
        let content_h = n as f32 * row_h;
        let body_h = (outer.height() - header_h).max(0.0);
        let need_bar = content_h > body_h + 0.5;
        let bar_w = if need_bar { SCROLLBAR_W } else { 0.0 };
        let inner_w = (outer.width() - bar_w).max(0.0);
        let header_rect = Rect::from_min_max(
            outer.left_top(),
            Pos2::new(outer.left() + inner_w, outer.top() + header_h),
        );
        let body_rect = Rect::from_min_max(
            Pos2::new(outer.left(), outer.top() + header_h),
            Pos2::new(outer.left() + inner_w, outer.bottom()),
        );
        let scroll_rect = Rect::from_min_max(
            Pos2::new(outer.left() + inner_w, outer.top() + header_h),
            outer.right_bottom(),
        );
        let rows_fitting = (body_h / row_h).floor().max(0.0);
        let max_scroll_row = (n as f64 - f64::from(rows_fitting)).max(0.0);
        Self {
            outer,
            radius,
            row_h,
            n,
            header_rect,
            body_rect,
            scroll_rect,
            inner_w,
            bar_w,
            body_h,
            rows_fitting,
            max_scroll_row,
        }
    }

    /// Закрасить фон виджета (с учётом скругления).
    pub fn paint_bg(&self, painter: &Painter, bg: Color32) {
        painter.rect_filled(self.outer, CornerRadius::same(self.radius as u8), bg);
    }

    /// Размер страницы для PgUp/PgDn (не меньше одной строки).
    #[must_use]
    pub fn page_rows(&self) -> usize {
        self.rows_fitting.max(1.0) as usize
    }

    /// Дно ли это: порог 0.5 строки, чтобы микро-дрожание не выключало
    /// follow-режим.
    #[must_use]
    pub fn at_bottom(&self, scroll_row: f64) -> bool {
        scroll_row >= self.max_scroll_row - 0.5
    }

    /// Держаться ли конца дальше. egui растягивает щелчок колеса на кадры:
    /// первый сдвиг меньше порога [`Self::at_bottom`], и поток строк вернул бы
    /// вид обратно. Поэтому колесо вверх отпускает конец сразу (`released`),
    /// снова цепляет его только возврат в самый низ.
    #[must_use]
    pub fn follow_tail(&self, scroll_row: f64, wheel_up: bool, released: &mut bool) -> bool {
        if wheel_up {
            *released = true;
        }
        if scroll_row >= self.max_scroll_row - 1e-6 {
            *released = false;
        }
        !*released && self.at_bottom(scroll_row)
    }
}

/// Счёт «N из M» над виджетом хост берёт из `visible_len()` прошлого кадра:
/// число изменилось — ещё один кадр, чтобы счёт догнал (в покое — ничего).
pub fn note_drawn_len(ui: &Ui, drawn_len: &mut Option<usize>, len: usize) {
    if drawn_len.replace(len) != Some(len) {
        ui.ctx().request_repaint();
    }
}

/// Один зонд AccessKit на кадр (он берёт write-lock контекста).
#[must_use]
pub fn accesskit_probe(ui: &Ui, id: Id) -> bool {
    ui.ctx().accesskit_node_builder(id, |_| {}).is_some()
}

/// Видимые колонки и их ширины/позиции — в буферы `scratch` (они берутся
/// из состояния и возвращаются в конце кадра: без трёх `Vec` на кадр).
pub fn layout_columns(
    ui: &Ui,
    scratch: &mut LayoutScratch,
    cols: &[ColumnDef],
    columns: &ColumnState,
    g: &FrameGeom,
    theme: &TableTheme,
) {
    scratch.vis_cols.clear();
    scratch
        .vis_cols
        .extend((0..cols.len()).filter(|&c| !columns.is_hidden(c)));
    compute_widths_into(scratch, cols, columns.widths(), g.inner_w, theme, ui);
    accumulate_xs_into(g.outer.left(), &scratch.widths, &mut scratch.col_xs);
}

/// Параметры прокрутки кадра.
#[derive(Copy, Clone, Debug)]
pub struct ScrollParams {
    /// Follow-newest: на прошлом кадре были на дне и строк стало больше.
    pub follow: bool,
    /// Позиция строки (в отображении) для отложенного `scroll_to`.
    pub scroll_to: Option<usize>,
    /// Виджет — цель сброса: включает автопрокрутку у краёв.
    pub accept_drops: bool,
    /// Прокрутка целыми строками.
    pub snap: bool,
}

/// Окно тела на кадр.
#[derive(Copy, Clone, Debug)]
pub struct BodyWindow {
    /// Указатель внутри скруглённой рамки (колесо и фокус за её углом
    /// не реагируют).
    pub pointer_inside: bool,
    /// Целая верхняя строка.
    pub origin: usize,
    /// Доля строки в px: Y на экране считается от `origin` малыми f32.
    pub scroll_y: f32,
    /// Диапазон строк отображения, попадающих в тело.
    pub range: VisibleRange,
    /// Пользователь крутил колесо вверх в этом кадре.
    pub wheel_up: bool,
}

/// Follow, `scroll_to`, колесо, автопрокрутка при перетаскивании и выбор
/// окна строк. Меняет только `scroll_row`.
pub fn scroll_frame(
    ui: &mut Ui,
    g: &FrameGeom,
    scroll_row: &mut f64,
    p: ScrollParams,
) -> BodyWindow {
    let (row_h, n, max_scroll_row) = (g.row_h, g.n, g.max_scroll_row);
    // Follow задаёт исходную позицию нового окна; ручной scroll_to/колесо
    // ниже имеют приоритет. Навигация и scrollbar также применяются позже.
    if p.follow {
        *scroll_row = max_scroll_row;
    }
    if let Some(pos) = p.scroll_to {
        let rows_fitting = (g.body_h / row_h).floor().max(1.0);
        // Целая строка — иначе текст на дробных пикселях мылится.
        *scroll_row = (pos as f64 - f64::from((rows_fitting / 2.0).floor())).max(0.0);
    }

    // Колесо и фокус не реагируют на угол за скруглением рамки.
    let mut wheel_up = false;
    let pointer_inside = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|pos| rounded_contains(g.outer, g.radius, pos));
    if pointer_inside && ui.rect_contains_pointer(g.body_rect) {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.0 {
            // Как вложенный `ScrollArea`: берём из дельты ровно сколько
            // удалось прокрутить, остаток у края уходит родителю.
            let before = scroll_row.clamp(0.0, max_scroll_row);
            let after = (*scroll_row - f64::from(dy / row_h)).clamp(0.0, max_scroll_row);
            *scroll_row = after;
            wheel_up = after < before;
            if before != after {
                let rest = wheel_leftover(dy, before, after, max_scroll_row, row_h);
                egui_mods_core::scroll::leave_wheel_y(ui, rest);
            }
        }
    }
    *scroll_row = scroll_row.clamp(0.0, max_scroll_row);
    // Автопрокрутка у краёв тела во время перетаскивания над целью.
    if p.accept_drops && pointer_inside {
        dnd::autoscroll(ui, g.body_rect, row_h, scroll_row, max_scroll_row);
    }

    // Snap: колесо накапливается дробно в `scroll_row`, рисуем по целой
    // строке — строки на целых пикселях, текст не мылится (IDA-подобно).
    let draw_row = if p.snap {
        scroll_row.round()
    } else {
        *scroll_row
    };
    // Целая верхняя строка `origin` + доля строки в px: Y на экране
    // считается от `origin` малыми f32, а не `i * row_h` всего вида — у f32
    // на миллионах строк шаг значения доходит до десятков px, и строки
    // съезжали и слипались (VECTRE-FEEDBACK 2026-09-24, egui-listing).
    let origin = draw_row.floor() as usize;
    let scroll_y = ((draw_row - origin as f64) * f64::from(row_h)) as f32;
    let range = {
        let r = visible_rows(scroll_y, g.body_h, row_h, n.saturating_sub(origin));
        VisibleRange {
            first: origin + r.first,
            last: origin + r.last,
        }
    };
    BodyWindow {
        pointer_inside,
        wheel_up,
        origin,
        scroll_y,
        range,
    }
}

/// Клик по виджету забирает фокус на `id` (угол за скруглением не в счёт).
#[must_use]
pub fn claim_focus(ui: &Ui, id: Id, g: &FrameGeom, pointer_inside: bool) -> bool {
    paint::claim_focus(
        ui,
        id,
        if pointer_inside {
            g.outer
        } else {
            Rect::NOTHING
        },
    )
}

/// Шапка: колонки, сортировка по клику, ресайз, контекстное меню скрытия.
///
/// При включённом AccessKit шапка получает собственный child-`Ui` с
/// `salt` в id (для таблицы и дерева он исторически разный — id узлов
/// AccessKit не меняется); иначе пропускается один auto-ID, чтобы не
/// сдвигать ID последующих виджетов хоста. Результат клика/ресайза сразу
/// применяется к `sort`/`columns`.
pub fn draw_header(
    ui: &mut Ui,
    id: Id,
    salt: &'static str,
    painter: &Painter,
    g: &FrameGeom,
    scratch: &LayoutScratch,
    cols: &[ColumnDef],
    resizable: bool,
    menu_title_fallback: &'static str,
    columns: &mut ColumnState,
    sort: &mut Option<(usize, bool)>,
    sort_changed: &mut bool,
    columns_changed: &mut bool,
    theme: &TableTheme,
    accessibility: bool,
) {
    let header_clip = rounded_clip_rect(g.header_rect, g.outer, g.radius).intersect(ui.clip_rect());
    let mut header_ui = if accessibility {
        Some(
            ui.new_child(
                egui::UiBuilder::new()
                    .scope_id(id.with(salt))
                    .max_rect(g.header_rect),
            ),
        )
    } else {
        // new_child расходует auto-ID даже с явным id; сохраняем ID хоста.
        ui.skip_ahead_auto_ids(1);
        None
    };
    let current_sort = *sort;
    let (menu_title, hidden) = columns.menu_parts(menu_title_fallback);
    let h = paint::with_clip_rect(header_ui.as_mut().unwrap_or(ui), header_clip, |ui| {
        paint::draw_header_rounded(
            ui,
            id,
            painter,
            g.header_rect,
            &scratch.vis_cols,
            &scratch.widths,
            &scratch.col_xs,
            cols,
            resizable,
            menu_title,
            theme,
            current_sort,
            hidden,
            g.outer,
            g.radius,
        )
    });
    if let Some(c) = h.sort_clicked {
        *sort = Some(paint::next_sort(*sort, c));
        *sort_changed = true;
    }
    if let Some((c, w)) = h.resized {
        columns.resize_by_user(c, w);
    }
    // Ширина — одним событием в конце жеста, а не на каждом кадре drag.
    let held = ui.input(|i| i.pointer.primary_down());
    *columns_changed |= h.hidden_changed | columns.take_finished_resize(held);
}

/// Отключить в `cfg` всё, что требует готового (подготовленного) вида:
/// правку, клавиатуру, копирование, drag-источник, drop-цель и выделение.
/// Общий перечень флагов — чтобы таблица и дерево не расходились.
pub fn guard_unprepared(
    text_editable: &mut bool,
    keyboard_nav: &mut bool,
    copy_to_clipboard: &mut bool,
    drag_rows: &mut bool,
    accept_drops: &mut bool,
    selection: &mut Selection,
) {
    *text_editable = false;
    *keyboard_nav = false;
    *copy_to_clipboard = false;
    *drag_rows = false;
    *accept_drops = false;
    *selection = Selection::None;
}

/// Подсказка «сюда нельзя» над шапкой при перетаскивании: `true`, если
/// payload сейчас над шапкой (событие `drop_hovering = Some(false)`).
/// `label` формирует подпись у указателя из `drag_label` строки/узла.
pub fn header_drop_denied<R, I>(
    ui: &Ui,
    id: Id,
    theme: &TableTheme,
    g: &FrameGeom,
    label: impl FnOnce(&RowDragPayload, DropHover<'_, R, I>) -> Option<String>,
) -> bool {
    dnd::header_drop_zone(ui, id, theme, g.header_rect, g.outer, g.radius, |payload| {
        label(
            payload,
            DropHover {
                row: None,
                position: None,
                allowed: false,
            },
        )
    })
}

/// Сетка + внешняя рамка + подсветка цели сброса — поверх строк. Сетка
/// знает `scroll_y`: иначе горизонтальные линии стоят статично, а строки
/// уплывают на дробные пиксели.
pub fn paint_chrome(
    painter: &Painter,
    g: &FrameGeom,
    col_xs: &[f32],
    borders: &crate::api::Borders,
    header: bool,
    theme: &TableTheme,
    scroll_y: f32,
    mark: Option<DropMark>,
) {
    paint::draw_grid_rounded(
        painter,
        g.body_rect,
        col_xs,
        borders,
        theme.hair,
        g.row_h,
        scroll_y,
        g.outer,
        g.radius,
    );
    paint::draw_frame_rounded(
        painter,
        g.outer,
        header.then_some(g.header_rect.bottom()),
        borders,
        theme.hair,
        g.radius,
    );
    // Подсветка цели сброса — поверх строк и сетки.
    if let Some(mark) = mark {
        let mark_rect = match mark {
            DropMark::Target { rect, .. } | DropMark::Denied(rect) => rect,
        };
        let clip = rounded_clip_rect(mark_rect.intersect(g.body_rect), g.outer, g.radius);
        dnd::paint_drop_mark(
            &painter.with_clip_rect(clip),
            mark,
            theme.drop_target,
            theme.drop_denied,
        );
    }
}

/// Полоса прокрутки (если нужна) по правой кромке.
pub fn paint_scrollbar(
    ui: &mut Ui,
    id: Id,
    painter: &Painter,
    g: &FrameGeom,
    theme: &TableTheme,
    scroll_row: &mut f64,
) {
    if g.bar_w > 0.0 {
        paint::draw_scrollbar_rounded(
            ui,
            id,
            painter,
            g.scroll_rect,
            g.n,
            g.rows_fitting,
            theme,
            scroll_row,
            g.max_scroll_row,
            g.outer,
            g.radius,
        );
    }
}

/// Горячие клавиши Ctrl+A / Ctrl+C доступны только у сфокусированного
/// виджета без открытого редактора и независимо от `keyboard_nav`.
#[must_use]
pub fn shortcuts_armed(ui: &Ui, id: Id, has_focus: bool, editing: bool) -> bool {
    has_focus && !editing && ui.memory(|m| m.has_focus(id))
}

/// Нажато ли «выделить всё» (Ctrl/Cmd+A при `Selection::Multi`).
#[must_use]
pub fn select_all_pressed(ui: &Ui, selection: Selection) -> bool {
    let command = ui.input(|i| !i.modifiers.alt && (i.modifiers.command || i.modifiers.ctrl));
    selection == Selection::Multi && command && ui.input(|i| i.key_pressed(Key::A))
}

/// Запрошено ли копирование (потребляет запрос): включено, есть выделение.
#[must_use]
pub fn copy_pressed(ui: &Ui, enabled: bool, has_selection: bool) -> bool {
    enabled && has_selection && egui_mods_core::input::take_copy_request(ui)
}
