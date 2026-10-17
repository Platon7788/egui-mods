//! Вид «Память» (SPEC §5.6, §8.2): отчёт `prof_core::analysis::memory_report`
//! по окну или всей истории, с фильтром пула и потока.
//!
//! - **Сводка**: занятая память на конец и начало окна, пик окна и за всё
//!   время (ссылки — окно на момент пика), выделения, освобождения,
//!   перевыделения и байты, churn по кадрам (ссылка на худший кадр), рост
//!   без возврата, выборка и целостность учёта.
//! - **Разделы** (переключатель): зоны («дельта по зоне», `egui-vtable` с
//!   сортировкой; колсайт → «Найти зону», выделение на таймлайне, исходник),
//!   утечки (живые на конец окна или рост без возврата; группы по стеку или
//!   по зоне; стек с именами функций и `файл:строка` — символы
//!   `crate::ProfState::set_symbols`, без них `модуль+смещение` — с
//!   копированием и переходом в «Стек / Исходник»), кадры (churn:
//!   столбики выделений на кадр, кадры окна подсвечены, клик — окно на
//!   кадр), распределение размеров (по числу или байтам), пулы (двойной
//!   клик — фильтр пула), стеки (дерево стеков выделений `egui-vtree`
//!   сверху вниз или снизу вверх, все или живые; кадры — имена функций,
//!   без символов `модуль+смещение`; двойной клик — «Стек / Исходник»),
//!   выделения (виртуальная таблица отдельных выделений окна: время,
//!   поток, зона, пул, размер, адрес, стек, состояние и время жизни;
//!   фильтры «живые», мин. размер, пул и поток вида; переход к моменту на
//!   таймлайне и к стеку в дереве).
//!
//! Расчёт — в фоне на снимке истории ([`crate::jobs`], вид
//! `Kind::Memory`): смена области, пула, потока, набора кадров,
//! группировки или режима открытого раздела — сразу, новые данные — не
//! чаще `ProfConfig::analysis_refresh_ms`; отчёт досчитывается (поток
//! задач держит `MemoryReportCache`). Дерево стеков и список выделений
//! считаются только для открытого раздела. Список — индексы событий
//! снимка: таблица рисует `O(видимых строк)`, события не копируются.
//! Выделение строк — по устойчивым ключам (колсайт, группа утечек, пул,
//! путь стека, момент и адрес выделения): переживает пересчёт.

use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use egui::epaint::Mesh;
use egui::{
    Align2, Id, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2,
    vec2,
};
use egui_vtable::{
    Align, CellStyle, ColumnDef, Selection, TableConfig, TableRowCtx, TableState,
    virtual_table_with,
};
use egui_vtree::{NodeId, TreeArena, TreeConfig, TreeNodeCtx, TreeState, virtual_tree_with};
use prof_core::analysis::{
    ALLOC_LIVE, AllocList, AllocListQuery, AllocRow, CallsiteMemRow, DEFAULT_LEAK_FRAMES, FrameMem,
    LeakGroup, MemoryCacheStats, MemoryQuery, MemoryReport, PoolMemRow, StackMemRow, StackTree,
    StackTreeOptions,
};
use prof_core::{Capture, LocationId, MemEvent, SizeHistogram, TimeRange};

use crate::camera::{Anim, AxisCamera, Bins, ChartAxis, DragMode, chart_axis};
use crate::config::ProfConfig;
use crate::events::{ProfEvents, ProfView};
use crate::fmt::{write_bytes, write_bytes_signed, write_duration, write_timestamp};
use crate::insights_view::placeholder;
use crate::jobs::{Kind, MemoryJob, MemoryOut, Request};
use crate::nav;
use crate::state::{ProfState, take_mesh};
use crate::symbols::{Names, stack_lines_ui, stack_text};
use crate::theme::ProfTheme;
use crate::yscale::YScale;

/// Значок предупреждения (egui-icons): во встроенных шрифтах egui 0.37 нет «⚠».
const WARN: &str = egui_icons::icons::ICON_WARNING.codepoint;

/// Групп утечек в отчёте не больше (таблица виртуальная, но отчёт
/// копится в памяти вьюера).
const MAX_LEAK_GROUPS: usize = 10_000;

/// Раздел вида «Память».
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MemoryTab {
    /// Колсайты зон: выделения, освобождения, `net`, живые.
    #[default]
    Callsites,
    /// Утечки: живые на конец окна или рост без возврата.
    Leaks,
    /// Churn: выделения по кадрам.
    Frames,
    /// Распределение размеров выделений.
    Sizes,
    /// Пулы: занято, пики, выделения.
    Pools,
    /// Дерево стеков выделений (сверху вниз или снизу вверх).
    Stacks,
    /// Отдельные выделения окна.
    Allocations,
}

impl MemoryTab {
    /// Все разделы в порядке переключателя.
    pub const ALL: [Self; 7] = [
        Self::Callsites,
        Self::Leaks,
        Self::Stacks,
        Self::Allocations,
        Self::Frames,
        Self::Sizes,
        Self::Pools,
    ];

    fn title(self, theme: &ProfTheme) -> &str {
        match self {
            Self::Callsites => &theme.strings.mem_tab_callsites,
            Self::Leaks => &theme.strings.mem_tab_leaks,
            Self::Frames => &theme.strings.mem_tab_frames,
            Self::Sizes => &theme.strings.mem_tab_sizes,
            Self::Pools => &theme.strings.mem_tab_pools,
            Self::Stacks => &theme.strings.mem_tab_stacks,
            Self::Allocations => &theme.strings.mem_tab_allocs,
        }
    }
}

/// Ключ запроса: смена — новый расчёт.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Key {
    generation: u64,
    window: Option<TimeRange>,
    pool: Option<u32>,
    thread: Option<u32>,
    frame_set: Option<LocationId>,
    by_callsite: bool,
}

/// Устойчивый ключ группы утечек — тот же, по которому группирует анализ.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LeakKey {
    stack: u32,
    callsite: u32,
    pool: u32,
}

impl LeakKey {
    fn of(g: &LeakGroup, by_callsite: bool) -> Self {
        if g.stack != 0 && !by_callsite {
            Self {
                stack: g.stack,
                callsite: 0,
                pool: g.pool,
            }
        } else {
            Self {
                stack: 0,
                callsite: g.callsite.raw(),
                pool: g.pool,
            }
        }
    }

    fn row_key(self) -> u64 {
        let h = u64::from(self.stack) << 32 | u64::from(self.callsite);
        h ^ u64::from(self.pool).rotate_left(17)
    }
}

/// Столбец графика churn: кадры `[first, last]` (номера в отчёте) и
/// худший по числу выделений.
#[derive(Copy, Clone, Debug, Default)]
struct ChurnCol {
    first: u32,
    last: u32,
    worst: u32,
    max: u64,
}

/// Столбцы churn — камера оси в домене номеров кадров отчёта
/// ([`AxisCamera`]; колесо — масштаб к курсору, перетаскивание — сдвиг,
/// двойной клик — все кадры): столбец — `2^k` кадров по номеру, пересчёт
/// при новом отчёте, масштабе или сдвиге на столбец (`O(видимых кадров)`),
/// кадр рисует `O(столбцов)`. Шкала Y — по всем кадрам отчёта: сдвиг её
/// не меняет.
#[derive(Debug, Default)]
struct ChurnCache {
    /// Ключ столбцов: версия отчёта, кадров на столбец, первый столбец,
    /// число столбцов.
    key: Option<(u64, u64, i64, usize)>,
    cols: Vec<Option<ChurnCol>>,
    /// Устойчивая шкала Y по видимым столбцам и её верх на кадре.
    y_scale: YScale,
    y_max: f64,
    cam: AxisCamera,
    /// Пользователь масштабировал или сдвигал график (иначе — все кадры).
    manual: bool,
    mesh: Option<Arc<Mesh>>,
}

/// Кадр в `px` px при «все кадры»; наибольший — [`CHURN_MAX_BAR_PX`].
const CHURN_MAX_BAR_PX: f32 = 32.0;

/// Таблица раздела: строки (индексы в отчёте), состояние, колонки.
#[derive(Debug, Default)]
struct Table {
    rows: Vec<usize>,
    state: TableState,
    cols: Vec<ColumnDef>,
}

/// Состояние вида.
#[derive(Debug, Default)]
pub(crate) struct MemoryView {
    report: Option<Box<MemoryReport>>,
    took: Duration,
    /// Только окно (иначе вся история).
    pub(crate) window_only: bool,
    /// Фильтр пула (`None` — все).
    pub(crate) pool: Option<u32>,
    /// Фильтр потока (`None` — все).
    pub(crate) thread: Option<u32>,
    /// Открытый раздел.
    pub(crate) tab: MemoryTab,
    /// Утечки: рост без возврата (иначе живые на конец окна).
    pub(crate) leaks_growth: bool,
    /// Утечки группами по зоне (иначе по стеку).
    pub(crate) by_callsite: bool,
    /// Размеры: по байтам (иначе по числу).
    pub(crate) sizes_by_bytes: bool,
    requested: Option<Key>,
    requested_at: f64,
    version: u64,
    sites: Table,
    leaks: Table,
    /// Для какого списка (`version`, рост) собраны строки утечек.
    leaks_for: Option<(u64, bool)>,
    pools: Table,
    selected_site: Option<LocationId>,
    selected_leak: Option<LeakKey>,
    selected_pool: Option<u32>,
    /// Показать группу со стеком (переход из «Выводов»), когда отчёт
    /// будет готов.
    focus_stack: Option<u32>,
    churn: ChurnCache,
    /// Камера оси гистограммы размеров (корзины) и «пользователь её
    /// трогал».
    sizes_cam: AxisCamera,
    sizes_manual: bool,
    /// Устойчивая шкала Y гистограммы размеров (по видимым корзинам;
    /// заново при смене «штуки / байты») и её верх на кадре.
    sizes_scale: YScale,
    sizes_scale_bytes: bool,
    sizes_y_max: f64,
    /// Прямоугольники графиков churn и размеров последнего кадра (тесты).
    churn_rect: Option<Rect>,
    sizes_rect: Option<Rect>,
    /// Стеки: снизу вверх (иначе сверху вниз).
    pub(crate) stacks_bottom_up: bool,
    /// Стеки: только живые на конец окна.
    pub(crate) stacks_live: bool,
    /// Выделения: только живые на конец окна.
    pub(crate) allocs_live: bool,
    /// Выделения: размер не меньше, байт.
    pub(crate) allocs_min_size: u64,
    /// Дерево стеков последнего расчёта (с параметрами сборки).
    tree: Option<Box<(StackTreeOptions, StackTree)>>,
    tree_version: u64,
    stack_view: StackTreeView,
    /// Раскрыть и выделить стек в дереве, когда оно будет готово.
    focus_tree_stack: Option<u32>,
    /// Список выделений последнего расчёта.
    list: Option<Box<AllocListOut>>,
    list_version: u64,
    allocs: Table,
    /// Выбранное выделение: `(момент, адрес)`.
    selected_alloc: Option<(u64, u64)>,
    /// Что просили у последней задачи: дерево и `(живые, мин. размер)`
    /// списка.
    requested_extra: Extra,
    /// Счётчики досчёта отчёта (поток задач).
    cache: MemoryCacheStats,
}

/// Необязательные части расчёта — для открытого раздела.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Extra {
    tree: Option<StackTreeOptions>,
    list: Option<(bool, u64)>,
}

impl MemoryView {
    pub fn accept(&mut self, out: Box<MemoryOut>, took: Duration) {
        let MemoryOut {
            report,
            tree,
            list,
            cache,
        } = *out;
        self.sites.rows = (0..report.callsites.len()).collect();
        self.pools.rows = (0..report.pools.len()).collect();
        self.report = Some(Box::new(report));
        self.took = took;
        self.version += 1;
        self.leaks_for = None;
        self.cache = cache;
        self.tree = tree.map(Box::new);
        self.tree_version += 1;
        self.list = list.map(|(q, l, cap)| Box::new(AllocListOut::new(q, l, cap)));
        self.list_version += 1;
    }

    /// Параметры дерева стеков по режимам раздела.
    fn tree_options(&self) -> StackTreeOptions {
        StackTreeOptions {
            bottom_up: self.stacks_bottom_up,
            live_only: self.stacks_live,
        }
    }

    /// Что посчитать сверх отчёта: для открытого раздела.
    fn wanted_extra(&self) -> Extra {
        Extra {
            tree: (self.tab == MemoryTab::Stacks).then(|| self.tree_options()),
            list: (self.tab == MemoryTab::Allocations)
                .then_some((self.allocs_live, self.allocs_min_size)),
        }
    }

    pub fn stack_tree(&self) -> Option<&StackTree> {
        self.tree.as_deref().map(|(_, t)| t)
    }

    pub fn alloc_rows(&self) -> Option<usize> {
        self.list.as_deref().map(|l| l.rows.len())
    }

    pub fn cache_stats(&self) -> MemoryCacheStats {
        self.cache
    }

    /// Показать стек в дереве стеков (раздел «Стеки»).
    pub fn show_stack_in_tree(&mut self, stack: u32) {
        self.tab = MemoryTab::Stacks;
        self.focus_tree_stack = Some(stack);
    }

    /// Забыть результат, запрос и выделение (другой захват); область,
    /// фильтры и режимы остаются.
    /// Окно камеры графика churn `(start, span)` в номерах кадров отчёта
    /// и прямоугольник графика последнего кадра.
    pub fn churn_view(&self) -> ((f64, f64), Rect) {
        (
            (self.churn.cam.start, self.churn.cam.span),
            self.churn_rect.unwrap_or(Rect::NOTHING),
        )
    }

    /// Верх шкалы Y churn на последнем кадре.
    pub fn churn_scale(&self) -> f64 {
        self.churn.y_max
    }

    /// Верх шкалы Y гистограммы размеров на последнем кадре.
    pub fn sizes_scale(&self) -> f64 {
        self.sizes_y_max
    }

    /// Окно камеры гистограммы размеров `(start, span)` в корзинах и
    /// прямоугольник гистограммы последнего кадра.
    pub fn sizes_view(&self) -> ((f64, f64), Rect) {
        (
            (self.sizes_cam.start, self.sizes_cam.span),
            self.sizes_rect.unwrap_or(Rect::NOTHING),
        )
    }

    pub fn reset(&mut self) {
        self.report = None;
        self.took = Duration::ZERO;
        self.requested = None;
        self.version += 1;
        self.leaks_for = None;
        for t in [
            &mut self.sites,
            &mut self.leaks,
            &mut self.pools,
            &mut self.allocs,
        ] {
            t.rows.clear();
            t.state.clear_selection();
        }
        self.selected_site = None;
        self.selected_leak = None;
        self.selected_pool = None;
        self.focus_stack = None;
        self.churn.key = None;
        self.tree = None;
        self.tree_version += 1;
        self.stack_view.state.clear_selection();
        self.stack_view.selected = None;
        self.focus_tree_stack = None;
        self.list = None;
        self.list_version += 1;
        self.selected_alloc = None;
        self.requested_extra = Extra::default();
        self.cache = MemoryCacheStats::default();
    }

    pub fn report(&self) -> Option<&MemoryReport> {
        self.report.as_deref()
    }

    pub fn selected_site(&self) -> Option<LocationId> {
        self.selected_site
    }

    /// Стек выбранной группы утечек (0 — группа без стека).
    pub fn selected_leak_stack(&self) -> Option<u32> {
        let key = self.selected_leak?;
        let list = self.leak_list()?;
        list.iter()
            .find(|g| LeakKey::of(g, self.by_callsite) == key)
            .map(|g| g.stack)
    }

    /// Показать группу утечек со стеком `stack` (переход по
    /// `Evidence::Callstack`): раздел «Утечки», вся история, рост без
    /// возврата (правило `alloc.leak` — о нём), группы по стеку.
    pub fn focus_stack(&mut self, stack: u32) {
        self.tab = MemoryTab::Leaks;
        self.window_only = false;
        self.by_callsite = false;
        self.leaks_growth = true;
        self.focus_stack = Some(stack);
    }

    /// Список групп утечек текущего режима.
    fn leak_list(&self) -> Option<&[LeakGroup]> {
        leak_list(self.report.as_deref()?, self.leaks_growth)
    }

    fn sync_leak_rows(&mut self) {
        let want = (self.version, self.leaks_growth);
        if self.leaks_for == Some(want) {
            return;
        }
        self.leaks_for = Some(want);
        let n = self.leak_list().map_or(0, <[LeakGroup]>::len);
        self.leaks.rows = (0..n).collect();
    }

    /// Выделить группу со стеком из перехода, когда отчёт готов (если в
    /// росте без возврата её нет, а в живых на конец есть — переключить).
    fn apply_focus(&mut self) {
        let Some(stack) = self.focus_stack else {
            return;
        };
        let Some(r) = self.report.as_deref() else {
            return;
        };
        let in_growth = r
            .growth
            .as_ref()
            .and_then(|g| g.groups.iter().position(|x| x.stack == stack));
        let in_live = r.leaks.iter().position(|x| x.stack == stack);
        let (growth, pos, key) = match (in_growth, in_live) {
            (Some(i), _) => {
                let g = &r.growth.as_ref().expect("есть рост").groups[i];
                (true, i, LeakKey::of(g, false))
            }
            (None, Some(i)) => (false, i, LeakKey::of(&r.leaks[i], false)),
            (None, None) => {
                self.focus_stack = None;
                return;
            }
        };
        self.focus_stack = None;
        self.leaks_growth = growth;
        self.selected_leak = Some(key);
        self.sync_leak_rows();
        self.leaks.state.clear_selection();
        self.leaks.state.select(pos);
        self.leaks.state.scroll_to_row(pos);
    }
}

/// «N групп, X — показаны первые K» (полные итоги до усечения групп).
fn leak_totals_text(theme: &ProfTheme, r: &MemoryReport) -> String {
    let mut s = format!(
        "{} {}, {}",
        r.leak_groups_total,
        theme.strings.leak_groups,
        bytes(r.leak_bytes_total)
    );
    if r.leaks.len() < r.leak_groups_total {
        let _ = write!(s, " — {} {}", theme.strings.shown_first, r.leaks.len());
    }
    s
}

/// Группы утечек отчёта: рост без возврата или живые на конец окна.
fn leak_list(r: &MemoryReport, growth: bool) -> Option<&[LeakGroup]> {
    Some(if growth {
        r.growth.as_ref().map_or(&[][..], |g| &g.groups[..])
    } else {
        &r.leaks[..]
    })
}

// ── Подписи ────────────────────────────────────────────────────────────

/// Имя колсайта зоны (`NONE` — «вне зон»).
fn site_name<'a>(cap: &'a Capture, theme: &'a ProfTheme, id: LocationId) -> &'a str {
    if id.is_none() {
        return &theme.strings.outside_zones;
    }
    cap.location(id).map_or("?", |l| l.name.as_ref())
}

/// Имя пула (0 — общий пул кучи).
fn write_pool(out: &mut String, cap: &Capture, theme: &ProfTheme, pool: u32) {
    if pool == 0 {
        out.push_str(&theme.strings.heap);
    } else if let Some(l) = cap.location(LocationId::from_raw(pool)) {
        out.push_str(&l.name);
    } else {
        let _ = write!(out, "#{pool}");
    }
}

pub(crate) fn pool_label(cap: &Capture, theme: &ProfTheme, pool: u32) -> String {
    let mut s = String::new();
    write_pool(&mut s, cap, theme, pool);
    s
}

fn bytes(n: u64) -> String {
    crate::fmt::bytes(n)
}

fn stamp(cap: &Capture, t: u64) -> String {
    let mut s = String::new();
    write_timestamp(&mut s, t.saturating_sub(cap.start_ns()));
    s
}

// ── Таблица колсайтов ──────────────────────────────────────────────────

struct SiteCtx<'a> {
    cap: &'a Capture,
    theme: &'a ProfTheme,
    rows: &'a [CallsiteMemRow],
}

impl TableRowCtx<SiteCtx<'_>> for usize {
    fn cell(&self, ctx: &SiteCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(r) = ctx.rows.get(*self) else {
            return;
        };
        match col {
            0 => out.push_str(site_name(ctx.cap, ctx.theme, r.callsite)),
            1 => {
                let _ = write!(out, "{}", r.allocs);
            }
            2 => write_bytes(out, r.alloc_bytes),
            3 => {
                let _ = write!(out, "{}", r.frees);
            }
            4 => write_bytes(out, r.free_bytes),
            5 => write_bytes_signed(out, r.net()),
            6 => {
                let _ = write!(out, "{}", r.live);
            }
            7 => write_bytes(out, r.live_bytes),
            8 => {
                let _ = write!(out, "{}", r.max_allocs_per_frame);
            }
            _ => {}
        }
    }

    fn cell_style(&self, ctx: &SiteCtx<'_>, col: usize) -> Option<CellStyle> {
        let r = ctx.rows.get(*self)?;
        let fg = match col {
            5 => match r.net().cmp(&0) {
                Ordering::Greater => ctx.theme.mem_leak,
                Ordering::Less => ctx.theme.mem_free,
                Ordering::Equal => return None,
            },
            7 if r.live_bytes > 0 => ctx.theme.mem_leak,
            _ => return None,
        };
        Some(CellStyle {
            fg: Some(fg),
            bg: None,
        })
    }

    fn compare(&self, ctx: &SiteCtx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (ctx.rows.get(*self), ctx.rows.get(*other)) else {
            return Ordering::Equal;
        };
        match col {
            0 => site_name(ctx.cap, ctx.theme, a.callsite)
                .cmp(site_name(ctx.cap, ctx.theme, b.callsite)),
            1 => a.allocs.cmp(&b.allocs),
            2 => a.alloc_bytes.cmp(&b.alloc_bytes),
            3 => a.frees.cmp(&b.frees),
            4 => a.free_bytes.cmp(&b.free_bytes),
            5 => a.net().cmp(&b.net()),
            6 => a.live.cmp(&b.live),
            7 => a.live_bytes.cmp(&b.live_bytes),
            8 => a.max_allocs_per_frame.cmp(&b.max_allocs_per_frame),
            _ => Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &SiteCtx<'_>, needle: &str) -> bool {
        ctx.rows.get(*self).is_some_and(|r| {
            crate::fmt::contains_ci(site_name(ctx.cap, ctx.theme, r.callsite), needle)
        })
    }

    fn key(&self, ctx: &SiteCtx<'_>) -> Option<u64> {
        ctx.rows.get(*self).map(|r| u64::from(r.callsite.raw()))
    }

    fn hover_text(&self, ctx: &SiteCtx<'_>, col: usize) -> Option<String> {
        let r = ctx.rows.get(*self)?;
        if col != 0 {
            return None;
        }
        let l = ctx.cap.location(r.callsite)?;
        Some(format!(
            "{}\n{}:{}\n{} {} · {} {}",
            l.function,
            l.file,
            l.line,
            r.frames_with_allocs,
            ctx.theme.strings.mem_tab_frames.to_lowercase(),
            r.max_allocs_per_frame,
            ctx.theme.strings.col_per_frame_max.to_lowercase(),
        ))
    }
}

fn site_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(92.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_name.as_ref())
            .stretch(1.0)
            .min(140.0),
        num(&theme.strings.col_allocs),
        num(&theme.strings.col_alloc_bytes),
        num(&theme.strings.col_frees).fixed(124.0),
        num(&theme.strings.col_free_bytes).fixed(116.0),
        num(&theme.strings.col_net),
        num(&theme.strings.col_live).fixed(70.0),
        num(&theme.strings.col_live_bytes).fixed(108.0),
        num(&theme.strings.col_per_frame_max).fixed(100.0),
    ]
}

// ── Таблица утечек ─────────────────────────────────────────────────────

struct LeakCtx<'a> {
    cap: &'a Capture,
    names: &'a Names<'a>,
    theme: &'a ProfTheme,
    rows: &'a [LeakGroup],
    by_callsite: bool,
}

impl TableRowCtx<LeakCtx<'_>> for usize {
    fn cell(&self, ctx: &LeakCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(g) = ctx.rows.get(*self) else {
            return;
        };
        match col {
            0 => {
                // Группа по стеку — верхний кадр и глубина, иначе зона.
                let frames = (g.stack != 0 && !ctx.by_callsite)
                    .then(|| ctx.cap.mem().callstack(g.stack))
                    .flatten()
                    .map(|f| ctx.names.trim(f));
                match frames {
                    Some(f) if !f.is_empty() => {
                        ctx.names.write_label(out, f[0]);
                        if f.len() > 1 {
                            let _ = write!(out, " ‹ … ({})", f.len());
                        }
                    }
                    _ => out.push_str(site_name(ctx.cap, ctx.theme, g.callsite)),
                }
            }
            1 => out.push_str(site_name(ctx.cap, ctx.theme, g.callsite)),
            2 => write_pool(out, ctx.cap, ctx.theme, g.pool),
            3 => {
                let _ = write!(out, "{}", g.count);
            }
            4 => write_bytes(out, g.bytes),
            5 => write_timestamp(out, g.oldest_ns.saturating_sub(ctx.cap.start_ns())),
            6 => out.push_str(ctx.cap.lane(g.thread).map_or("?", |l| l.name())),
            _ => {}
        }
    }

    fn cell_style(&self, ctx: &LeakCtx<'_>, col: usize) -> Option<CellStyle> {
        (col == 4).then_some(CellStyle {
            fg: Some(ctx.theme.mem_leak),
            bg: None,
        })
    }

    fn compare(&self, ctx: &LeakCtx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (ctx.rows.get(*self), ctx.rows.get(*other)) else {
            return Ordering::Equal;
        };
        match col {
            0 => a.stack.cmp(&b.stack),
            1 => site_name(ctx.cap, ctx.theme, a.callsite)
                .cmp(site_name(ctx.cap, ctx.theme, b.callsite)),
            2 => a.pool.cmp(&b.pool),
            3 => a.count.cmp(&b.count),
            4 => a.bytes.cmp(&b.bytes),
            5 => a.oldest_ns.cmp(&b.oldest_ns),
            6 => a.thread.cmp(&b.thread),
            _ => Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &LeakCtx<'_>, needle: &str) -> bool {
        ctx.rows.get(*self).is_some_and(|g| {
            crate::fmt::contains_ci(site_name(ctx.cap, ctx.theme, g.callsite), needle)
        })
    }

    fn key(&self, ctx: &LeakCtx<'_>) -> Option<u64> {
        ctx.rows
            .get(*self)
            .map(|g| LeakKey::of(g, ctx.by_callsite).row_key())
    }
}

fn leak_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(90.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_stack.as_ref())
            .stretch(1.0)
            .min(160.0)
            .mono(true),
        ColumnDef::new(theme.strings.col_name.as_ref()).fixed(130.0),
        ColumnDef::new(theme.strings.col_pool.as_ref()).fixed(90.0),
        num(&theme.strings.col_allocs),
        num(&theme.strings.col_bytes),
        num(&theme.strings.col_oldest).fixed(110.0),
        ColumnDef::new(theme.strings.col_thread.as_ref()).fixed(100.0),
    ]
}

// ── Таблица пулов ──────────────────────────────────────────────────────

struct PoolCtx<'a> {
    cap: &'a Capture,
    theme: &'a ProfTheme,
    rows: &'a [PoolMemRow],
}

impl TableRowCtx<PoolCtx<'_>> for usize {
    fn cell(&self, ctx: &PoolCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        let Some(p) = ctx.rows.get(*self) else {
            return;
        };
        match col {
            0 => write_pool(out, ctx.cap, ctx.theme, p.pool),
            1 => write_bytes(out, p.live_end),
            2 => write_bytes(out, p.live_start),
            3 => write_bytes(out, p.peak.map_or(0, |x| x.0)),
            4 => write_bytes(out, p.peak_all.map_or(0, |x| x.0)),
            5 => {
                let _ = write!(out, "{}", p.allocs);
            }
            6 => write_bytes(out, p.alloc_bytes),
            7 => {
                let _ = write!(out, "{}", p.frees);
            }
            8 => write_bytes(out, p.uncertain.1),
            _ => {}
        }
    }

    fn compare(&self, ctx: &PoolCtx<'_>, other: &Self, col: usize) -> Ordering {
        let (Some(a), Some(b)) = (ctx.rows.get(*self), ctx.rows.get(*other)) else {
            return Ordering::Equal;
        };
        match col {
            0 => a.pool.cmp(&b.pool),
            1 => a.live_end.cmp(&b.live_end),
            2 => a.live_start.cmp(&b.live_start),
            3 => a.peak.map(|x| x.0).cmp(&b.peak.map(|x| x.0)),
            4 => a.peak_all.map(|x| x.0).cmp(&b.peak_all.map(|x| x.0)),
            5 => a.allocs.cmp(&b.allocs),
            6 => a.alloc_bytes.cmp(&b.alloc_bytes),
            7 => a.frees.cmp(&b.frees),
            8 => a.uncertain.1.cmp(&b.uncertain.1),
            _ => Ordering::Equal,
        }
        .then(self.cmp(other))
    }

    fn matches(&self, ctx: &PoolCtx<'_>, needle: &str) -> bool {
        ctx.rows.get(*self).is_some_and(|p| {
            crate::fmt::contains_ci(&pool_label(ctx.cap, ctx.theme, p.pool), needle)
        })
    }

    fn key(&self, ctx: &PoolCtx<'_>) -> Option<u64> {
        ctx.rows.get(*self).map(|p| u64::from(p.pool))
    }
}

fn pool_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(92.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_pool.as_ref())
            .stretch(1.0)
            .min(120.0),
        num(&theme.strings.col_live_end),
        num(&theme.strings.mem_at_start),
        num(&theme.strings.col_peak),
        num(&theme.strings.mem_peak_all).fixed(120.0),
        num(&theme.strings.col_allocs),
        num(&theme.strings.col_alloc_bytes),
        num(&theme.strings.col_frees).fixed(124.0),
        num(&theme.strings.mem_uncertain).fixed(150.0),
    ]
}

// ── Переходы ───────────────────────────────────────────────────────────

/// Что сделать после отрисовки (вид держит `st.memory` на время рисования).
#[derive(Copy, Clone, Debug)]
enum Act {
    /// Окно на отрезок.
    Range(u64, u64),
    /// Окно на момент: кадр, в который он попал, иначе текущая ширина
    /// вокруг момента.
    Moment(u64),
    /// Окно на кадр (его окно из отчёта: номер в наборе у живой истории
    /// сдвигается удержанием, окно — нет).
    Frame(TimeRange),
    /// «Найти зону» по колсайту.
    Find(LocationId),
    /// Выделить колсайт (контуры на таймлайне).
    Select(LocationId),
    /// К исходнику колсайта.
    Source(LocationId),
    /// Фильтр пула.
    Pool(Option<u32>),
    /// Стек в дереве стеков.
    StackInTree(u32),
    /// Стек в «Стек / Исходник».
    OpenStack(u32),
}

fn apply(act: Act, cap: &Capture, cfg: &ProfConfig, st: &mut ProfState, ev: &mut ProfEvents) {
    match act {
        Act::Range(a, b) => nav::goto_range(st, cfg, ev, a, b),
        Act::Moment(t) => {
            if let Some(fs) = st.frames_of(cap)
                && let Some(i) = fs.index_at(t)
                && let Some(r) = fs.frame(i)
            {
                let n = fs.frame_number(i);
                st.frames.select(n, n);
                st.fit(r.start_ns, r.end_ns, 0.05, cfg);
            } else {
                let span = st.window_f64().1;
                let half = (span / 2.0).max(1.0) as u64;
                st.fit(t.saturating_sub(half), t.saturating_add(half), 0.0, cfg);
            }
            ev.window_changed = Some(st.window_target());
        }
        Act::Frame(r) => {
            if let Some(fs) = st.frames_of(cap)
                && let Some(i) = fs.index_at(r.start_ns)
            {
                let n = fs.frame_number(i);
                st.frames.select(n, n);
                ev.frame_selected = Some(n);
            }
            st.fit(r.start_ns, r.end_ns, 0.0, cfg);
            ev.window_changed = Some(st.window_target());
        }
        Act::Find(loc) => {
            if loc.is_none() {
                return;
            }
            st.pick_location(Some(loc), ev);
            st.find_by_selection();
            if st.view != ProfView::FindZone {
                st.set_view(ProfView::FindZone);
                ev.view_changed = Some(ProfView::FindZone);
            }
        }
        Act::Select(loc) => {
            if !loc.is_none() {
                nav::select_location(st, ev, loc);
            }
        }
        Act::Source(loc) => ev.go_to_source = crate::timeline::source_link(cap, loc),
        Act::Pool(p) => st.memory.pool = p,
        Act::StackInTree(stack) => st.memory.show_stack_in_tree(stack),
        Act::OpenStack(stack) => {
            nav::open_stack(st, ev, Some(crate::StackSubject::Stack(stack)), None);
        }
    }
}

// ── Вид ────────────────────────────────────────────────────────────────

pub(crate) fn show(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
    ev: &mut ProfEvents,
) {
    let now = st.now_time;
    st.debug.mem_list_cells = 0;
    let head_h = 26.0;
    let head = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + head_h));
    ui.painter().rect_filled(head, 0.0, theme.strip_bg);
    let busy = st.jobs.busy(Kind::Memory);
    let window = st.window();
    let status = crate::jobs::job_status(
        theme,
        busy,
        st.job_error(Kind::Memory),
        st.memory.report.is_some(),
    );
    ui.scope_builder(
        UiBuilder::new().max_rect(head.shrink2(vec2(6.0, 2.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                let v = &mut st.memory;
                ui.selectable_value(
                    &mut v.window_only,
                    true,
                    theme.strings.scope_window.as_ref(),
                );
                ui.selectable_value(
                    &mut v.window_only,
                    false,
                    theme.strings.scope_history.as_ref(),
                );
                ui.separator();
                pool_combo(ui, id.with("mem-pool"), cap, theme, &mut v.pool);
                crate::stats::thread_combo(ui, id.with("mem-thread"), cap, theme, &mut v.thread);
                ui.separator();
                if let Some((s, color)) = status {
                    ui.label(RichText::new(s).color(color));
                    return;
                }
                if v.report.is_some() {
                    let mut s = format!("{} ", theme.strings.took);
                    crate::fmt::write_duration(
                        &mut s,
                        u64::try_from(v.took.as_nanos()).unwrap_or(u64::MAX),
                    );
                    ui.label(RichText::new(s).color(theme.text_weak));
                }
            });
        },
    );
    let body = Rect::from_min_max(pos2(rect.left(), head.bottom()), rect.max);
    if cap.mem().is_empty() {
        placeholder(ui, body, theme, &theme.strings.no_memory);
        return;
    }

    // Запрос: смена параметров — сразу, новые данные — с троттлингом;
    // пока тянут окно — после отпускания.
    let dragging = ui.ctx().input(|i| i.pointer.any_down()) || st.cam.is_animating();
    let frame_set = st.frame_set;
    let follow = st.follow;
    let data_gen = st.data_gen(cap, st.memory.window_only);
    let v = &mut st.memory;
    let key = Key {
        generation: data_gen,
        window: v.window_only.then_some(window),
        pool: v.pool,
        thread: v.thread,
        frame_set,
        by_callsite: v.by_callsite,
    };
    // Открытый раздел просит дерево или список, которых ещё не просили
    // с этими режимами, — сразу.
    let extra = v.wanted_extra();
    let extra_missing = (extra.tree.is_some() && extra.tree != v.requested_extra.tree)
        || (extra.list.is_some() && extra.list != v.requested_extra.list);
    let changed = extra_missing
        || v.requested.is_none_or(|k| {
            k.window.is_some() != key.window.is_some()
                || k.pool != key.pool
                || k.thread != key.thread
                || k.frame_set != key.frame_set
                || k.by_callsite != key.by_callsite
                || (k.window != key.window && !follow && !dragging)
        });
    let stale = crate::jobs::throttle(
        ui.ctx(),
        cfg.analysis_refresh_ms,
        now,
        v.requested_at,
        v.requested != Some(key) && !busy && !dragging,
    );
    if changed || stale {
        v.requested = Some(key);
        v.requested_at = now;
        v.requested_extra = extra;
        let range = key.window.unwrap_or_else(|| cap.time_range());
        let query = MemoryQuery {
            range,
            frame_set: key.frame_set,
            pool: key.pool,
            thread: key.thread,
            leak_frames: DEFAULT_LEAK_FRAMES,
            max_leak_groups: MAX_LEAK_GROUPS,
            by_callsite: key.by_callsite,
        };
        let list = extra.list.map(|(live_only, min_size)| AllocListQuery {
            range,
            pool: key.pool,
            thread: key.thread,
            live_only,
            min_size,
        });
        let job = MemoryJob {
            query,
            tree: extra.tree,
            list,
        };
        st.submit_job(ui.ctx(), cap, Request::Memory(Box::new(job)));
    }
    let busy = st.jobs.busy(Kind::Memory);
    let failed = st.job_error(Kind::Memory).map(str::to_owned);
    if st.memory.report.is_none() {
        placeholder(
            ui,
            body,
            theme,
            &crate::jobs::pending_text(theme, failed.as_deref(), busy),
        );
        return;
    }
    st.memory.apply_focus();
    // Дерево или список ещё считаются (или расчёт упал).
    let pending = crate::jobs::pending_text(theme, failed.as_deref(), busy);
    let mut cells = 0usize;

    // Имена кадров (символы — из кэша или очереди).
    let symbols = st.symbols.clone();
    let names = Names::new(cap, symbols.as_deref()).show_internal(st.show_internal);
    // Сводка и переключатель разделов.
    let frames = st.frames_of(cap);
    let mut act: Option<Act> = None;
    let st_in_process = st.in_process;
    let top = ui
        .scope_builder(
            UiBuilder::new().max_rect(body.shrink2(vec2(6.0, 3.0))),
            |ui| {
                let v = &mut st.memory;
                let report = v.report.as_deref().expect("отчёт есть");
                summary_ui(ui, cap, theme, report, st_in_process, &mut act);
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    for tab in MemoryTab::ALL {
                        ui.selectable_value(&mut v.tab, tab, tab.title(theme));
                    }
                    ui.separator();
                    // Служебные кадры (аллокатор учёта, захват стека) —
                    // во всех стеках вида; мгновенно, без пересимволизации.
                    if ui
                        .checkbox(&mut st.show_internal, theme.strings.show_internal.as_ref())
                        .changed()
                    {
                        ui.ctx().request_repaint();
                    }
                });
            },
        )
        .response
        .rect;
    let content = Rect::from_min_max(pos2(body.left(), top.bottom() + 3.0), body.max);
    if content.height() >= 24.0 {
        let show_internal = st.show_internal;
        let anim = Anim {
            p: st.cam_params,
            dt: st.frame_dt,
        };
        let now_t = st.now_time;
        let v = &mut st.memory;
        match v.tab {
            MemoryTab::Callsites => {
                sites_ui(ui, id, content, cap, theme, &st.search_lower, v, &mut act)
            }
            MemoryTab::Leaks => leaks_ui(
                ui,
                id,
                content,
                &names,
                theme,
                &st.search_lower,
                v,
                &mut act,
            ),
            MemoryTab::Frames => {
                frames_ui(
                    ui, id, content, cfg, theme, v, window, frames, anim, now_t, &mut act,
                );
            }
            MemoryTab::Sizes => sizes_ui(ui, id, content, cfg, theme, v, anim, now_t),
            MemoryTab::Pools => {
                pools_ui(ui, id, content, cap, theme, &st.search_lower, v, &mut act)
            }
            MemoryTab::Stacks => stacks_ui(ui, id, content, &names, theme, v, &pending, &mut act),
            MemoryTab::Allocations => {
                cells = allocs_ui(
                    ui,
                    id,
                    content,
                    cap,
                    symbols.as_deref(),
                    show_internal,
                    theme,
                    v,
                    &pending,
                    &mut act,
                );
            }
        }
    }
    st.debug.mem_list_cells = cells;
    if let Some(a) = act {
        apply(a, cap, cfg, st, ev);
    }
}

fn pool_combo(ui: &mut Ui, id: Id, cap: &Capture, theme: &ProfTheme, pool: &mut Option<u32>) {
    let current = pool.map_or_else(
        || theme.strings.all_pools.to_string(),
        |p| pool_label(cap, theme, p),
    );
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .show_ui(ui, |ui| {
            ui.selectable_value(pool, None, theme.strings.all_pools.as_ref());
            for p in cap.mem().pools() {
                ui.selectable_value(pool, Some(p.id()), pool_label(cap, theme, p.id()));
            }
        });
}

/// Потери, делающие запись памяти неполной: `(событий, блоков)`
/// потеряно; `None` — запись полная. Утечки и итоги при потерях неточны:
/// освобождение могло потеряться, а выделение — остаться «живым».
pub(crate) fn mem_loss(cap: &Capture, r: &MemoryReport) -> Option<(u64, u64)> {
    // Только потери, задевшие учёт памяти (кончившиеся не раньше его
    // первого события): потери зон до включения учёта утечкам не вредят.
    // Блоки — число всей истории (то же, что «пропуск в истории»).
    let s = &r.summary;
    (s.dropped_events > 0 || s.lost_blocks > 0).then(|| {
        (
            s.dropped_events,
            cap.integrity().lost_blocks.max(s.lost_blocks),
        )
    })
}

/// Текст предупреждения «запись неполная — N событий потеряно, утечки и
/// итоги неточны».
pub(crate) fn mem_loss_text(theme: &ProfTheme, (events, blocks): (u64, u64)) -> String {
    let mut t = format!("{WARN} {} {events}", theme.strings.mem_incomplete);
    if blocks > 0 {
        let _ = write!(t, " · {} {blocks}", theme.strings.mem_lost_blocks);
    }
    let _ = write!(t, " — {}", theme.strings.mem_incomplete_note);
    t
}

/// Потеряно блоков записи (бэклог приёма, транспорт): `None` — нет. Одно
/// число на панель: счётчик всей истории, а не только учёта памяти.
pub(crate) fn history_gap(cap: &Capture) -> Option<u64> {
    let lost = cap.integrity().lost_blocks;
    (lost > 0).then_some(lost)
}

/// Выделений без стека из-за полной таблицы стеков **этого** процесса:
/// счётчик процесса, поэтому только для истории этого процесса
/// (`in_process`); у файла, чужого процесса и внешнего снимка — 0.
pub(crate) fn stacks_dropped(in_process: bool) -> u64 {
    if in_process {
        prof_core::callstack::stats().dropped
    } else {
        0
    }
}

fn warn_label(ui: &mut Ui, theme: &ProfTheme, text: String, hint: &str) {
    ui.add(egui::Label::new(RichText::new(text).strong().color(theme.msg_warn)).extend())
        .on_hover_text(hint);
}

/// Предупреждение о пропуске в истории (сводка источника).
pub(crate) fn history_gap_ui(ui: &mut Ui, cap: &Capture, theme: &ProfTheme) {
    if let Some(lost) = history_gap(cap) {
        warn_label(
            ui,
            theme,
            format!("{WARN} {} {lost}", theme.strings.history_gap),
            theme.strings.history_gap_hint.as_ref(),
        );
    }
}

/// Предупреждения вида «Память»: пропуск в истории (если выше не показан
/// тем же числом в предупреждении о потерях памяти), прореженная память,
/// полная таблица стеков (для истории этого процесса) и «память с T».
fn memory_notes_ui(
    ui: &mut Ui,
    cap: &Capture,
    theme: &ProfTheme,
    r: &MemoryReport,
    loss_shown: bool,
    in_process: bool,
) {
    if !loss_shown {
        history_gap_ui(ui, cap, theme);
    }
    if r.summary.thinned_events > 0 {
        warn_label(
            ui,
            theme,
            format!(
                "{WARN} {} {}",
                theme.strings.mem_thinned, r.summary.thinned_events
            ),
            theme.strings.mem_thinned_hint.as_ref(),
        );
    }
    let dropped = stacks_dropped(in_process);
    if dropped > 0 {
        warn_label(
            ui,
            theme,
            format!("{WARN} {} {dropped}", theme.strings.mem_stacks_dropped),
            theme.strings.mem_stacks_dropped_hint.as_ref(),
        );
    }
    if let Some(from) = mem_starts_late(cap) {
        let mut t = String::new();
        crate::fmt::write_timestamp(&mut t, from.saturating_sub(cap.start_ns()));
        ui.label(RichText::new(format!("{} {t}", theme.strings.mem_since)).color(theme.text_weak));
    }
}

/// Момент первого события памяти, если он заметно позже начала истории
/// (память прорежена, учёт включён позже или события срезаны своим
/// пределом): память в виде неполна по времени.
pub(crate) fn mem_starts_late(cap: &Capture) -> Option<u64> {
    let first = cap.mem().events().first()?.time_ns;
    (first > cap.start_ns()).then_some(first)
}

/// Заметное предупреждение о неполной записи памяти (сводка, утечки).
fn mem_loss_ui(ui: &mut Ui, theme: &ProfTheme, loss: (u64, u64)) {
    ui.add(
        egui::Label::new(
            RichText::new(mem_loss_text(theme, loss))
                .strong()
                .color(theme.msg_warn),
        )
        .extend(),
    )
    .on_hover_text(theme.strings.mem_incomplete_hint.as_ref());
}

fn summary_ui(
    ui: &mut Ui,
    cap: &Capture,
    theme: &ProfTheme,
    r: &MemoryReport,
    in_process: bool,
    act: &mut Option<Act>,
) {
    let s = &r.summary;
    let weak = |t: String| RichText::new(t).color(theme.text_weak);
    let loss = mem_loss(cap, r);
    if let Some(loss) = loss {
        mem_loss_ui(ui, theme, loss);
    }
    memory_notes_ui(ui, cap, theme, r, loss.is_some(), in_process);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(
            RichText::new(format!("{}: {}", theme.strings.mem_live, bytes(s.live_end)))
                .strong()
                .color(theme.text),
        );
        ui.label(weak(format!(
            "{} {}",
            theme.strings.mem_at_start,
            bytes(s.live_start)
        )));
        if let Some((b, t)) = s.peak {
            let text = format!(
                "{} {} @ {}",
                theme.strings.mem_peak,
                bytes(b),
                stamp(cap, t)
            );
            if ui.link(RichText::new(text).color(theme.mem_peak)).clicked() {
                *act = Some(Act::Moment(t));
            }
        }
        if let Some((b, t)) = s.peak_all
            && s.peak_all != s.peak
        {
            let text = format!(
                "{} {} @ {}",
                theme.strings.mem_peak_all,
                bytes(b),
                stamp(cap, t)
            );
            if ui.link(RichText::new(text).color(theme.mem_peak)).clicked() {
                *act = Some(Act::Moment(t));
            }
        }
        if s.uncertain.0 > 0 {
            ui.label(weak(format!(
                "{} {} ({})",
                theme.strings.mem_uncertain,
                s.uncertain.0,
                bytes(s.uncertain.1)
            )));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(weak(format!(
            "{} {} · {} {} · {} {}",
            s.allocs,
            theme.strings.mem_allocs,
            s.frees,
            theme.strings.mem_frees,
            s.reallocs,
            theme.strings.mem_reallocs
        )));
        ui.label(weak(format!(
            "{} {} · {} {}",
            theme.strings.mem_allocated,
            bytes(s.alloc_bytes),
            theme.strings.mem_freed,
            bytes(s.free_bytes)
        )));
        let c = &r.churn;
        if c.frames > 0 {
            let text = format!(
                "{} {:.1} / p95 {} / max {}",
                theme.strings.mem_per_frame, c.mean_allocs, c.p95_allocs, c.max_allocs
            );
            match c.max_frame.and_then(|i| r.frames.get(i)) {
                Some(f) => {
                    if ui.link(RichText::new(text).color(theme.text)).clicked() {
                        *act = Some(Act::Frame(f.range));
                    }
                }
                None => {
                    ui.label(weak(text));
                }
            }
        }
        if let Some(g) = &r.growth
            && g.retained > 0
        {
            let text = format!(
                "{} +{} · {} {}/{}",
                theme.strings.growth,
                bytes(g.retained),
                theme.strings.growth_rising,
                g.rising_frames,
                g.frames
            );
            if ui.link(RichText::new(text).color(theme.mem_leak)).clicked() {
                *act = Some(Act::Range(g.range.start_ns, g.range.end_ns));
            }
        }
        if s.sampled {
            ui.label(weak(format!(
                "{} {}",
                theme.strings.mem_sampled,
                bytes(s.sample_bytes)
            )));
        }
        // Освобождения блоков, выделенных до начала учёта (инициализация
        // до `install`, пауза учёта), — не аномалия: нейтрально, мелко.
        // Надпись не рвётся посреди строки: целиком переносится на
        // следующую.
        if s.pre_start_frees > 0 {
            ui.add(
                egui::Label::new(
                    weak(format!(
                        "{} {}",
                        theme.strings.mem_pre_start_frees, s.pre_start_frees
                    ))
                    .small(),
                )
                .extend(),
            )
            .on_hover_text(theme.strings.mem_pre_start_frees_hint.as_ref());
        }
        // Аномалия: адрес уже встречался с начала учёта, а выделение
        // блока не записано.
        if s.unknown_frees > 0 {
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{} {}",
                        theme.strings.mem_unknown_frees, s.unknown_frees
                    ))
                    .color(theme.msg_warn),
                )
                .extend(),
            )
            .on_hover_text(theme.strings.mem_unknown_frees_hint.as_ref());
        }
        if s.missed_frees > 0 {
            ui.label(weak(format!(
                "{} {}",
                theme.strings.mem_missed_frees, s.missed_frees
            )));
        }
        if s.lost.0 > 0 {
            ui.label(
                RichText::new(format!(
                    "{} {} ({})",
                    theme.strings.mem_lost,
                    s.lost.0,
                    bytes(s.lost.1)
                ))
                .color(theme.mem_unknown),
            );
        }
        if s.lost_frees > 0 {
            ui.label(
                RichText::new(format!("{} {}", theme.strings.mem_lost_frees, s.lost_frees))
                    .color(theme.mem_unknown),
            );
        }
        if s.incomplete && loss.is_none() {
            ui.label(RichText::new(theme.strings.incomplete.as_ref()).color(theme.msg_warn));
        }
    });
}

/// Таблица сверху, панель выбранного снизу: прямоугольники.
fn split(rect: Rect, detail_h: f32) -> (Rect, Rect) {
    let h = detail_h.min(rect.height() * 0.6);
    let table = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - h));
    let detail = Rect::from_min_max(pos2(rect.left(), table.bottom()), rect.max);
    (table, detail)
}

fn table_config() -> TableConfig {
    TableConfig {
        selection: Selection::Single,
        ..TableConfig::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn sites_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    theme: &ProfTheme,
    search: &str,
    v: &mut MemoryView,
    act: &mut Option<Act>,
) {
    let report = v.report.as_deref().expect("отчёт есть");
    if report.callsites.is_empty() {
        placeholder(ui, rect, theme, &theme.strings.mem_empty_window);
        return;
    }
    let selected = v
        .selected_site
        .and_then(|s| report.callsites.iter().find(|r| r.callsite == s));
    let (table_rect, detail) = split(rect, if selected.is_some() { 30.0 } else { 0.0 });
    let t = &mut v.sites;
    if t.cols.len() != 9 || t.cols[0].name != theme.strings.col_name.as_ref() {
        t.cols = site_columns(theme);
    }
    t.state.set_filter(search);
    let ctx = SiteCtx {
        cap,
        theme,
        rows: &report.callsites,
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("mem-sites"),
                &t.rows,
                &ctx,
                v.version,
                &t.cols,
                &table_config(),
                &theme.table,
                &mut t.state,
            )
        })
        .inner;
    let pick = |i: usize| {
        t.rows
            .get(i)
            .and_then(|&r| report.callsites.get(r))
            .map(|r| r.callsite)
    };
    if let Some(site) = events.clicked.and_then(pick) {
        v.selected_site = Some(site);
    }
    if let Some(site) = events.activated.and_then(pick) {
        v.selected_site = Some(site);
        *act = Some(Act::Find(site));
    }
    if let Some(r) = selected {
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        ui.scope_builder(
            UiBuilder::new().max_rect(detail.shrink2(vec2(6.0, 3.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(site_name(cap, theme, r.callsite))
                            .strong()
                            .color(theme.text),
                    );
                    if r.callsite.is_none() {
                        return;
                    }
                    if ui.button(theme.strings.view_find.as_ref()).clicked() {
                        *act = Some(Act::Find(r.callsite));
                    }
                    if ui.button(theme.strings.select_location.as_ref()).clicked() {
                        *act = Some(Act::Select(r.callsite));
                    }
                    if ui.button(theme.strings.go_to_source.as_ref()).clicked() {
                        *act = Some(Act::Source(r.callsite));
                    }
                });
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn leaks_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    names: &Names<'_>,
    theme: &ProfTheme,
    search: &str,
    v: &mut MemoryView,
    act: &mut Option<Act>,
) {
    let cap = names.cap();
    // Неполная запись — прямо над утечками: они при потерях врут.
    let rect = match v.report.as_deref().and_then(|r| mem_loss(cap, r)) {
        Some(loss) => {
            let warn_h = 20.0;
            let warn = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + warn_h));
            ui.scope_builder(
                UiBuilder::new().max_rect(warn.shrink2(vec2(6.0, 1.0))),
                |ui| mem_loss_ui(ui, theme, loss),
            );
            Rect::from_min_max(pos2(rect.left(), warn.bottom()), rect.max)
        }
        None => rect,
    };
    // Режимы.
    let bar_h = 24.0;
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + bar_h));
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 1.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.selectable_value(
                    &mut v.leaks_growth,
                    false,
                    theme.strings.leaks_live.as_ref(),
                );
                ui.selectable_value(
                    &mut v.leaks_growth,
                    true,
                    theme.strings.leaks_growth.as_ref(),
                );
                ui.separator();
                ui.selectable_value(
                    &mut v.by_callsite,
                    false,
                    theme.strings.group_stack.as_ref(),
                );
                ui.selectable_value(
                    &mut v.by_callsite,
                    true,
                    theme.strings.group_callsite.as_ref(),
                );
                if !v.leaks_growth
                    && let Some(r) = v.report.as_deref()
                    && r.leak_groups_total > 0
                {
                    ui.separator();
                    ui.label(RichText::new(leak_totals_text(theme, r)).color(theme.mem_leak));
                }
                if v.leaks_growth
                    && let Some(g) = v.report.as_deref().and_then(|r| r.growth.as_ref())
                {
                    ui.separator();
                    let text = format!(
                        "+{} · {} {}/{}",
                        bytes(g.retained),
                        theme.strings.growth_rising,
                        g.rising_frames,
                        g.frames
                    );
                    if ui.link(RichText::new(text).color(theme.mem_leak)).clicked() {
                        *act = Some(Act::Range(g.range.start_ns, g.range.end_ns));
                    }
                }
            });
        },
    );
    let rect = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    v.sync_leak_rows();
    let by_callsite = v.by_callsite;
    let list = v
        .report
        .as_deref()
        .and_then(|r| leak_list(r, v.leaks_growth))
        .unwrap_or(&[]);
    // Группы, посчитанные другой группировкой (идёт пересчёт), не
    // показываем как текущие: ключ не совпал бы.
    if list.is_empty() {
        let empty = if v.leaks_growth {
            &theme.strings.no_growth
        } else {
            &theme.strings.no_leaks
        };
        placeholder(ui, rect, theme, empty);
        return;
    }
    let selected = v
        .selected_leak
        .and_then(|k| list.iter().find(|g| LeakKey::of(g, by_callsite) == k));
    let detail_h = if selected.is_some() {
        (rect.height() * 0.45).clamp(80.0, 260.0)
    } else {
        0.0
    };
    let (table_rect, detail) = split(rect, detail_h);
    let t = &mut v.leaks;
    if t.cols.len() != 7 || t.cols[0].name != theme.strings.col_stack.as_ref() {
        t.cols = leak_columns(theme);
    }
    t.state.set_filter(search);
    let ctx = LeakCtx {
        cap,
        names,
        theme,
        rows: list,
        by_callsite,
    };
    let version = v.version << 1 | u64::from(v.leaks_growth);
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("mem-leaks"),
                &t.rows,
                &ctx,
                version,
                &t.cols,
                &table_config(),
                &theme.table,
                &mut t.state,
            )
        })
        .inner;
    if let Some(i) = events.clicked.or(events.activated)
        && let Some(g) = t.rows.get(i).and_then(|&r| list.get(r))
    {
        v.selected_leak = Some(LeakKey::of(g, by_callsite));
    }
    if let Some(g) = selected {
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        ui.scope_builder(UiBuilder::new().max_rect(detail.shrink(6.0)), |ui| {
            leak_detail(ui, id, names, theme, g, act);
        });
    }
}

fn leak_detail(
    ui: &mut Ui,
    id: Id,
    names: &Names<'_>,
    theme: &ProfTheme,
    g: &LeakGroup,
    act: &mut Option<Act>,
) {
    let cap = names.cap();
    ScrollArea::vertical()
        .id_salt(id.with("mem-leak-detail"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut head = String::new();
                head.push_str(site_name(cap, theme, g.callsite));
                head.push_str(" · ");
                write_pool(&mut head, cap, theme, g.pool);
                let _ = write!(head, " · {} {} · ", g.count, theme.strings.mem_allocs);
                write_bytes(&mut head, g.bytes);
                ui.label(RichText::new(head).strong().color(theme.mem_leak));
                let link = format!("{} {}", theme.strings.goto_alloc, stamp(cap, g.oldest_ns));
                if ui.link(link).clicked() {
                    *act = Some(Act::Range(g.oldest_ns, g.newest_ns.max(g.oldest_ns + 1)));
                }
                if !g.callsite.is_none() && ui.button(theme.strings.view_find.as_ref()).clicked() {
                    *act = Some(Act::Find(g.callsite));
                }
            });
            stack_detail(ui, names, theme, g.stack, act);
        });
}

/// Стек в подробностях (утечка, выделение): кнопки «Копировать стек» и
/// «Стек / Исходник», строки кадров с именами (клик — «Стек / Исходник»).
fn stack_detail(
    ui: &mut Ui,
    names: &Names<'_>,
    theme: &ProfTheme,
    stack: u32,
    act: &mut Option<Act>,
) {
    if names.frames(stack).is_empty() {
        ui.label(RichText::new(theme.strings.no_stack.as_ref()).color(theme.text_weak));
        return;
    }
    ui.horizontal(|ui| {
        if ui.button(theme.strings.copy_stack.as_ref()).clicked() {
            ui.ctx().copy_text(stack_text(names, theme, stack));
        }
        if ui.button(theme.strings.open_stack.as_ref()).clicked() {
            *act = Some(Act::OpenStack(stack));
        }
    });
    if stack_lines_ui(ui, names, theme, stack, 64).is_some() {
        *act = Some(Act::OpenStack(stack));
    }
}

#[allow(clippy::too_many_arguments)]
fn pools_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    theme: &ProfTheme,
    search: &str,
    v: &mut MemoryView,
    act: &mut Option<Act>,
) {
    let report = v.report.as_deref().expect("отчёт есть");
    if report.pools.is_empty() {
        placeholder(ui, rect, theme, &theme.strings.mem_empty_window);
        return;
    }
    let selected = v
        .selected_pool
        .and_then(|p| report.pools.iter().find(|r| r.pool == p));
    let (table_rect, detail) = split(rect, if selected.is_some() { 30.0 } else { 0.0 });
    let t = &mut v.pools;
    if t.cols.len() != 9 || t.cols[0].name != theme.strings.col_pool.as_ref() {
        t.cols = pool_columns(theme);
    }
    t.state.set_filter(search);
    let ctx = PoolCtx {
        cap,
        theme,
        rows: &report.pools,
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("mem-pools"),
                &t.rows,
                &ctx,
                v.version,
                &t.cols,
                &table_config(),
                &theme.table,
                &mut t.state,
            )
        })
        .inner;
    let pick = |i: usize| {
        t.rows
            .get(i)
            .and_then(|&r| report.pools.get(r))
            .map(|p| p.pool)
    };
    if let Some(p) = events.clicked.and_then(pick) {
        v.selected_pool = Some(p);
    }
    if let Some(p) = events.activated.and_then(pick) {
        v.selected_pool = Some(p);
        *act = Some(Act::Pool(Some(p)));
    }
    if let Some(p) = selected {
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        ui.scope_builder(
            UiBuilder::new().max_rect(detail.shrink2(vec2(6.0, 3.0))),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(pool_label(cap, theme, p.pool))
                            .strong()
                            .color(theme.text),
                    );
                    if v.pool != Some(p.pool)
                        && ui.button(theme.strings.mem_only_pool.as_ref()).clicked()
                    {
                        *act = Some(Act::Pool(Some(p.pool)));
                    }
                    if v.pool.is_some() && ui.button(theme.strings.all_pools.as_ref()).clicked() {
                        *act = Some(Act::Pool(None));
                    }
                    if let Some((b, t)) = p.peak {
                        let text = format!(
                            "{} {} @ {}",
                            theme.strings.mem_peak,
                            bytes(b),
                            stamp(cap, t)
                        );
                        if ui.link(RichText::new(text).color(theme.mem_peak)).clicked() {
                            *act = Some(Act::Moment(t));
                        }
                    }
                });
            },
        );
    }
}

// ── Churn по кадрам ────────────────────────────────────────────────────

impl ChurnCache {
    fn rebuild(&mut self, frames: &[FrameMem], g: &Bins) {
        self.cols.clear();
        let n = frames.len() as u64;
        for s in 0..g.n_cols {
            let Some((a, b)) = g.items(g.c_first + s as i64, n) else {
                self.cols.push(None);
                continue;
            };
            let (first, last) = (a as usize, b as usize - 1);
            let (worst, f) = frames[first..=last]
                .iter()
                .enumerate()
                .max_by_key(|(i, f)| (f.allocs, std::cmp::Reverse(*i)))
                .expect("непустой столбец");
            self.cols.push(Some(ChurnCol {
                first: first as u32,
                last: last as u32,
                worst: (first + worst) as u32,
                max: f.allocs,
            }));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn frames_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    v: &mut MemoryView,
    window: TimeRange,
    set: Option<&prof_core::FrameSet>,
    anim: Anim,
    now: f64,
    act: &mut Option<Act>,
) {
    let report = v.report.as_deref().expect("отчёт есть");
    let frames = &report.frames;
    if frames.is_empty() {
        placeholder(ui, rect, theme, &theme.strings.mem_empty_window);
        return;
    }
    let chart = rect.shrink2(vec2(6.0, 4.0));
    let painter = ui.painter_at(rect);
    painter.rect_filled(chart, 0.0, theme.frame_bar_bg);
    let resp = ui.interact(chart, id.with("mem-churn"), Sense::click_and_drag());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Canvas,
            true,
            theme.strings.mem_tab_frames.as_ref(),
        )
    });
    v.churn_rect = Some(chart);
    let n = frames.len() as f64;
    // «Все кадры» — во всю ширину (как прежде).
    let auto_span = n.max(1.0);
    let cache = &mut v.churn;
    chart_axis(
        ui,
        &resp,
        chart,
        &mut cache.cam,
        &mut cache.manual,
        ChartAxis {
            bounds: (0.0, n),
            auto: (0.0, auto_span),
            min_span: f64::from(chart.width() / CHURN_MAX_BAR_PX).min(auto_span),
            drag: DragMode::Pan,
            zoom_speed: cfg.wheel_zoom_speed,
        },
        anim,
    );
    let g = Bins::new(&cache.cam, chart);
    let key = (v.version, g.fpc, g.c_first, g.n_cols);
    if cache.key != Some(key) {
        cache.key = Some(key);
        cache.rebuild(frames, &g);
    }
    // Устойчивая шкала по видимым столбцам: новый отчёт (раз в 2 с в живой
    // записи) и выброс вне экрана её не дёргают.
    let observed = cache
        .cols
        .iter()
        .flatten()
        .map(|c| c.max)
        .max()
        .unwrap_or(0);
    let hold = f64::from(cfg.axis_shrink_ms) / 1000.0;
    let (_, top_v) = if observed > 0 {
        cache.y_scale.update(0.0, observed as f64, now, hold)
    } else {
        cache.y_scale.current()
    };
    cache.y_max = top_v.max(1.0);
    let y_max = cache.y_max.ceil() as u64;
    let painter = painter.with_clip_rect(chart.intersect(painter.clip_rect()));
    let inner = chart.shrink2(vec2(0.0, 2.0));
    let y_of = |n: u64| -> f32 {
        let f = (n as f64 / y_max as f64).min(1.0) as f32;
        inner.bottom() - f * inner.height()
    };
    let col_w = g.col_w();
    let hover = resp
        .hover_pos()
        .filter(|p| chart.contains(*p) && !resp.dragged())
        .and_then(|p| usize::try_from(g.col_at(p.x) - g.c_first).ok())
        .filter(|&s| cache.cols.get(s).is_some_and(Option::is_some));
    let max_frame = report.churn.max_frame;
    let mut mesh_arc = cache.mesh.take().unwrap_or_default();
    {
        let mesh = take_mesh(&mut mesh_arc);
        let gap = if col_w >= 3.0 { 1.0 } else { 0.0 };
        for (c, col) in cache.cols.iter().enumerate() {
            let Some(col) = col else { continue };
            let xa = g.x(g.c_first + c as i64);
            let xb = (xa + col_w - gap).max(xa + 0.5);
            let (f, l) = (col.first as usize, col.last as usize);
            let (a, b) = (frames[f].range.start_ns, frames[l].range.end_ns);
            let color = if max_frame.is_some_and(|m| m >= f && m <= l) {
                theme.mem_peak
            } else if a < window.end_ns && b > window.start_ns {
                theme.frame_in_window
            } else {
                theme.mem_alloc
            };
            let top = y_of(col.max).min(inner.bottom() - 1.0);
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(xa, top), pos2(xb, inner.bottom())),
                color,
            );
        }
    }
    painter.add(Shape::mesh(Arc::clone(&mesh_arc)));
    cache.mesh = Some(mesh_arc);
    // Среднее — линией.
    let mean = report.churn.mean_allocs;
    if mean.is_finite() && mean > 0.0 {
        let y = inner.bottom() - (mean / y_max as f64).min(1.0) as f32 * inner.height();
        painter.hline(chart.x_range(), y, Stroke::new(1.0, theme.budget_line));
    }
    // Ось: верх шкалы — подпись справа вверху.
    painter.text(
        pos2(chart.right() - 4.0, chart.top() + 1.0),
        Align2::RIGHT_TOP,
        format!("{y_max} {}", theme.strings.mem_allocs),
        theme.font_small.clone(),
        theme.axis_text,
    );
    let Some(c) = hover else {
        return;
    };
    let Some(col) = cache.cols[c] else {
        return;
    };
    let xa = g.x(g.c_first + c as i64);
    painter.rect_stroke(
        Rect::from_min_max(pos2(xa, inner.top()), pos2(xa + col_w, inner.bottom())),
        0.0,
        Stroke::new(1.0, theme.hover_outline),
        StrokeKind::Inside,
    );
    let worst = frames[col.worst as usize];
    if resp.clicked() {
        *act = Some(Act::Frame(worst.range));
    }
    let number = set
        .and_then(|fs| {
            fs.index_at(worst.range.start_ns)
                .map(|i| fs.frame_number(i))
        })
        .unwrap_or(worst.index as u64);
    let _ = resp.on_hover_ui_at_pointer(|ui| {
        let mut s = format!(
            "{} #{number} · {} {} (",
            theme.strings.frame, worst.allocs, theme.strings.mem_allocs
        );
        write_bytes(&mut s, worst.alloc_bytes);
        let _ = write!(s, ") · {} {}", worst.frees, theme.strings.mem_frees);
        ui.label(RichText::new(s).strong());
        let mut s = format!("{} ", theme.strings.mem_live);
        write_bytes(&mut s, worst.live_min);
        s.push_str(" … ");
        write_bytes(&mut s, worst.live_max);
        ui.label(RichText::new(s).color(theme.text_weak));
        ui.label(RichText::new(theme.strings.click_frame.as_ref()).color(theme.text_weak));
    });
}

// ── Размеры ────────────────────────────────────────────────────────────

fn sizes_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    v: &mut MemoryView,
    anim: Anim,
    now: f64,
) {
    let bar_h = 24.0;
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + bar_h));
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 1.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.selectable_value(
                    &mut v.sizes_by_bytes,
                    false,
                    theme.strings.by_count.as_ref(),
                );
                ui.selectable_value(&mut v.sizes_by_bytes, true, theme.strings.by_bytes.as_ref());
            });
        },
    );
    let report = v.report.as_deref().expect("отчёт есть");
    let h: &SizeHistogram = &report.sizes;
    let values = if v.sizes_by_bytes {
        &h.bytes
    } else {
        &h.counts
    };
    let (Some(lo), Some(hi)) = (
        values.iter().position(|&x| x > 0),
        values.iter().rposition(|&x| x > 0),
    ) else {
        placeholder(
            ui,
            Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max),
            theme,
            &theme.strings.mem_empty_window,
        );
        return;
    };
    let label_h = 16.0;
    let chart = Rect::from_min_max(
        pos2(rect.left() + 6.0, bar.bottom() + 4.0),
        pos2(rect.right() - 6.0, rect.bottom() - label_h - 4.0),
    );
    if chart.height() < 8.0 || chart.width() < 8.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(chart, 0.0, theme.frame_bar_bg);
    let n = hi - lo + 1;
    let resp = ui.interact(chart, id.with("mem-sizes"), Sense::click_and_drag());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Canvas,
            true,
            theme.strings.mem_tab_sizes.as_ref(),
        )
    });
    v.sizes_rect = Some(chart);
    // Камера оси корзин `[0, n)` (корзина `lo + i`): колесо, сдвиг,
    // двойной клик — все корзины.
    chart_axis(
        ui,
        &resp,
        chart,
        &mut v.sizes_cam,
        &mut v.sizes_manual,
        ChartAxis {
            bounds: (0.0, n as f64),
            auto: (0.0, n as f64),
            min_span: 2.0f64.min(n as f64),
            drag: DragMode::Pan,
            zoom_speed: cfg.wheel_zoom_speed,
        },
        anim,
    );
    let cam = &v.sizes_cam;
    let w = (f64::from(chart.width()) / cam.span.max(1e-9)) as f32;
    let x_of = |i: usize| chart.left() + ((i as f64 - cam.start) * f64::from(w)) as f32;
    let first = (cam.start.floor().max(0.0) as usize).min(n);
    let last = ((cam.start + cam.span).ceil().max(0.0) as usize).min(n);
    let painter = painter.with_clip_rect(
        Rect::from_min_max(chart.min, pos2(chart.right(), rect.bottom()))
            .intersect(painter.clip_rect()),
    );
    let hover = resp
        .hover_pos()
        .filter(|p| chart.contains(*p) && !resp.dragged())
        .map(|p| (cam.start + f64::from((p.x - chart.left()) / w)).floor())
        .filter(|&i| i >= 0.0)
        .map(|i| i as usize);
    // Устойчивая шкала по видимым корзинам (смена «штуки / байты» —
    // заново).
    if v.sizes_scale_bytes != v.sizes_by_bytes {
        v.sizes_scale_bytes = v.sizes_by_bytes;
        v.sizes_scale = YScale::default();
    }
    let observed = values[lo + first.min(n)..lo + last.min(n)]
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    let hold = f64::from(cfg.axis_shrink_ms) / 1000.0;
    let (_, top_v) = if observed > 0 {
        v.sizes_scale.update(0.0, observed as f64, now, hold)
    } else {
        v.sizes_scale.current()
    };
    v.sizes_y_max = top_v.max(1.0);
    let y_max = v.sizes_y_max.ceil() as u64;
    let axis_label = if v.sizes_by_bytes {
        bytes(y_max)
    } else {
        format!("{y_max} {}", theme.strings.mem_allocs)
    };
    painter.text(
        pos2(chart.right() - 4.0, chart.top() + 1.0),
        Align2::RIGHT_TOP,
        axis_label,
        theme.font_small.clone(),
        theme.axis_text,
    );
    let gap = if w >= 4.0 { 1.0 } else { 0.0 };
    // Подписи — не чаще, чем через ~64 px (шаг по номеру корзины: при
    // сдвиге подписи едут вместе с корзинами).
    let every = ((64.0 / w).ceil() as usize).max(1);
    for i in first..last {
        let b = lo + i;
        let xa = x_of(i);
        let f = (values[b] as f64 / y_max as f64).min(1.0) as f32;
        let top = chart.bottom() - f * chart.height();
        let color = if hover == Some(i) {
            theme.accent
        } else {
            theme.mem_alloc
        };
        if values[b] > 0 {
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(xa, top.min(chart.bottom() - 1.0)),
                    pos2(xa + w - gap, chart.bottom()),
                ),
                0.0,
                color,
            );
        }
        if i % every == 0 {
            let (lo_b, _) = SizeHistogram::bounds(b);
            painter.text(
                pos2(xa, chart.bottom() + 2.0),
                Align2::LEFT_TOP,
                bytes(lo_b),
                theme.font_small.clone(),
                theme.text_weak,
            );
        }
    }
    if let Some(i) = hover.filter(|&i| i < n) {
        let b = lo + i;
        let (a, z) = SizeHistogram::bounds(b);
        let _ = resp.on_hover_ui_at_pointer(|ui| {
            ui.label(RichText::new(format!("{} … {}", bytes(a), bytes(z))).strong());
            ui.label(format!(
                "{} {} · {}",
                h.counts[b],
                theme.strings.mem_allocs,
                bytes(h.bytes[b])
            ));
        });
    }
}

// ── Дерево стеков ──────────────────────────────────────────────────────

/// Сложить строки памяти стеков (слияние узлов после среза служебных).
fn add_mem(a: &mut StackMemRow, b: &StackMemRow) {
    a.allocs += b.allocs;
    a.alloc_bytes += b.alloc_bytes;
    a.frees += b.frees;
    a.free_bytes += b.free_bytes;
    a.live += b.live;
    a.live_bytes += b.live_bytes;
}

/// Строка дерева стеков (узел `StackTree`).
#[derive(Clone, Debug)]
pub(crate) struct StackRow {
    frame: u64,
    no_stack: bool,
    mem: StackMemRow,
    /// Стек-образец через узел (первый по порядку строк).
    stack: u32,
    self_bytes: u64,
    stacks: u32,
    /// Хэш пути от корня — ключ раскрытия, переживает пересборку.
    path: u64,
}

/// Арена дерева стеков вида: пересобирается при новом дереве.
#[derive(Default)]
pub(crate) struct StackTreeView {
    arena: TreeArena<StackRow>,
    /// Узел арены по номеру узла `StackTree`.
    ids: Vec<Option<NodeId>>,
    state: TreeState,
    cols: Vec<ColumnDef>,
    /// Версия дерева, по которой собрана арена, и режим служебных кадров
    /// (при срезе — и ключ имён: служебность узла известна по символу).
    built: Option<(u64, bool, (u64, u64))>,
    /// Пути, чьё раскрытие отличается от умолчания.
    toggled: HashSet<u64>,
    /// Выделенный путь (переживает пересборку).
    selected: Option<u64>,
}

impl std::fmt::Debug for StackTreeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StackTreeView")
            .field("nodes", &self.arena.len())
            .finish_non_exhaustive()
    }
}

/// Хэш пути: родитель + кадр.
fn mix_path(parent: u64, frame: u64, no_stack: bool) -> u64 {
    let mut h = parent ^ frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(no_stack);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^ (h >> 29)
}

impl StackTreeView {
    /// Собрать арену по дереву: по умолчанию раскрыты корни и «горячий
    /// путь» — старший ребёнок, если в нём не меньше половины веса.
    ///
    /// Служебные кадры спрятаны (`hide`, служебность кадра —
    /// `is_internal`, по символу: [`Names::is_internal`]) — срез при
    /// показе, по известным символам, без пересчёта дерева:
    /// - снизу вверх служебные — ведущие узлы от корня (аллокатор учёта,
    ///   `__rust_alloc`): узел пропускается, его дети встают на его место;
    ///   одинаковые пути, сошедшиеся после среза, сливаются (байты
    ///   складываются), дети пересортировываются по весу;
    /// - сверху вниз служебные — хвосты к листьям: узел, у которого он и все
    ///   потомки служебные, пропускается, его вес — «сам» родителя.
    ///
    /// Стек целиком из служебных кадров остаётся как есть.
    fn rebuild(&mut self, tree: &StackTree, hide: bool, is_internal: &dyn Fn(u64) -> bool) {
        self.arena.clear();
        self.ids.clear();
        self.ids.resize(tree.len(), None);
        let live = tree.options().live_only;
        let bottom_up = tree.options().bottom_up;
        let weight = |m: &StackMemRow| if live { m.live_bytes } else { m.alloc_bytes };
        let internal = |i: u32| {
            tree.node(i)
                .is_some_and(|n| !n.no_stack && is_internal(n.frame))
        };
        // Сверху вниз: срезаемые хвосты (узел и все потомки служебные).
        let mut tail = Vec::new();
        if hide && !bottom_up {
            tail.resize(tree.len(), false);
            // Потомки в `StackTree` идут после предков — обратный порядок
            // номеров — пост-порядок.
            for i in (0..tree.len()).rev() {
                let i = u32::try_from(i).unwrap_or(u32::MAX);
                tail[i as usize] = internal(i)
                    && tree
                        .children(i)
                        .iter()
                        .all(|&c| tail.get(c as usize).copied().unwrap_or(false));
            }
        }
        // Узел арены по пути (слияние путей после среза).
        let mut by_path: HashMap<u64, NodeId> = HashMap::new();
        let mut merged = false;
        // (узел, родитель в арене, путь родителя, раскрыт по умолчанию,
        // ведущий — ещё может срезаться снизу вверх)
        let mut stack: Vec<(u32, Option<NodeId>, u64, bool, bool)> = tree
            .roots()
            .iter()
            .rev()
            .map(|&r| (r, None, 0, true, true))
            .collect();
        let mut selected = None;
        while let Some((i, parent, parent_path, default_open, lead)) = stack.pop() {
            let Some(n) = tree.node(i) else { continue };
            let kids = tree.children(i);
            if hide && bottom_up && lead && !kids.is_empty() && internal(i) {
                for &c in kids.iter().rev() {
                    stack.push((c, parent, parent_path, default_open, true));
                }
                continue;
            }
            if hide
                && !bottom_up
                && tail.get(i as usize).copied().unwrap_or(false)
                && let Some(p) = parent
            {
                if let Some(pn) = self.arena.get_mut(p) {
                    pn.data_mut().self_bytes += weight(&n.mem);
                }
                continue;
            }
            let path = mix_path(parent_path, n.frame, n.no_stack);
            let self_bytes = if live {
                n.self_live_bytes
            } else {
                n.self_bytes
            };
            let id = if let Some(&id) = by_path.get(&path) {
                // Тот же путь после среза — слить.
                merged = true;
                if let Some(x) = self.arena.get_mut(id) {
                    let d = x.data_mut();
                    add_mem(&mut d.mem, &n.mem);
                    d.self_bytes += self_bytes;
                    d.stacks += n.stacks;
                }
                id
            } else {
                let row = StackRow {
                    frame: n.frame,
                    no_stack: n.no_stack,
                    mem: n.mem,
                    stack: n.stack,
                    self_bytes,
                    stacks: n.stacks,
                    path,
                };
                let id = match parent {
                    None => self.arena.add_root(row),
                    Some(p) => match self.arena.add_child(p, row) {
                        Some(id) => id,
                        None => continue,
                    },
                };
                by_path.insert(path, id);
                id
            };
            self.ids[i as usize] = Some(id);
            if self.selected == Some(path) {
                selected = Some(id);
            }
            if !kids.is_empty() {
                let open = default_open != self.toggled.contains(&path);
                let _ = self.arena.set_expandable(id, true);
                let _ = self.arena.set_expanded(id, open);
                let w = weight(&n.mem);
                for (k, &c) in kids.iter().enumerate().rev() {
                    let hot =
                        k == 0 && open && tree.node(c).is_some_and(|c| weight(&c.mem) * 2 >= w);
                    stack.push((c, Some(id), path, hot, false));
                }
            }
        }
        if merged {
            // Слитые узлы — снова по убыванию веса.
            let order = |a: &StackRow, b: &StackRow| weight(&b.mem).cmp(&weight(&a.mem));
            let mut parents: Vec<Option<NodeId>> = vec![None];
            parents.extend(by_path.values().copied().map(Some));
            for p in parents {
                let _ = self.arena.sort_children(p, order);
            }
        }
        match selected {
            Some(id) => self.state.select(id),
            None => self.state.clear_selection(),
        }
    }

    /// Раскрыть путь стека и выделить его лист.
    fn focus(&mut self, tree: &StackTree, cap: &Capture, stack: u32) -> bool {
        let mut path = tree.path_of(cap, stack);
        // Срезанные узлы (служебные кадры) в арене не показаны.
        path.retain(|&n| self.ids.get(n as usize).copied().flatten().is_some());
        let Some(&last) = path.last() else {
            return false;
        };
        for &n in &path[..path.len() - 1] {
            if let Some(id) = self.ids.get(n as usize).copied().flatten()
                && self.arena.get(id).is_some_and(|x| !x.expanded())
            {
                let _ = self.arena.set_expanded(id, true);
                if let Some(p) = self.arena.get(id).map(|x| x.data().path)
                    && !self.toggled.remove(&p)
                {
                    self.toggled.insert(p);
                }
            }
        }
        let Some(id) = self.ids.get(last as usize).copied().flatten() else {
            return false;
        };
        self.selected = self.arena.get(id).map(|x| x.data().path);
        self.state.select(id);
        self.state.scroll_to_node(id);
        true
    }
}

struct StackCtx<'a> {
    names: &'a Names<'a>,
    theme: &'a ProfTheme,
    total: u64,
    live: bool,
}

impl TreeNodeCtx<StackCtx<'_>> for StackRow {
    fn cell(&self, ctx: &StackCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        match col {
            0 => {
                if self.no_stack {
                    out.push_str(&ctx.theme.strings.no_stack_node);
                } else {
                    ctx.names.write_label(out, self.frame);
                }
            }
            1 => write_bytes(out, self.mem.alloc_bytes),
            2 => {
                let _ = write!(out, "{}", self.mem.allocs);
            }
            3 => write_bytes(out, self.mem.live_bytes),
            4 => write_bytes_signed(out, self.mem.net()),
            5 => write_bytes(out, self.self_bytes),
            6 => {
                let w = if ctx.live {
                    self.mem.live_bytes
                } else {
                    self.mem.alloc_bytes
                };
                let _ = write!(out, "{:.1}%", w as f64 / ctx.total.max(1) as f64 * 100.0);
            }
            _ => {}
        }
    }

    fn cell_style(&self, ctx: &StackCtx<'_>, col: usize) -> Option<CellStyle> {
        let fg = match col {
            0 if !self.no_stack && ctx.names.lookup(self.frame).frame().is_none() => {
                ctx.theme.stack_unresolved
            }
            3 if self.mem.live_bytes > 0 => ctx.theme.mem_live,
            4 => match self.mem.net().cmp(&0) {
                Ordering::Greater => ctx.theme.mem_leak,
                Ordering::Less => ctx.theme.mem_free,
                Ordering::Equal => return None,
            },
            _ => return None,
        };
        Some(CellStyle {
            fg: Some(fg),
            bg: None,
        })
    }

    fn compare(&self, _ctx: &StackCtx<'_>, other: &Self, col: usize) -> Ordering {
        match col {
            1 => self.mem.alloc_bytes.cmp(&other.mem.alloc_bytes),
            2 => self.mem.allocs.cmp(&other.mem.allocs),
            3 => self.mem.live_bytes.cmp(&other.mem.live_bytes),
            4 => self.mem.net().cmp(&other.mem.net()),
            5 => self.self_bytes.cmp(&other.self_bytes),
            6 => self.mem.alloc_bytes.cmp(&other.mem.alloc_bytes),
            _ => Ordering::Equal,
        }
    }

    fn hover_text(&self, ctx: &StackCtx<'_>, col: usize) -> Option<String> {
        (col == 0 && !self.no_stack).then(|| {
            let mut s = String::new();
            let sym = ctx.names.lookup(self.frame);
            if let Some(f) = sym.frame() {
                f.write_label(
                    &mut s,
                    prof_symbols::LabelStyle {
                        full_paths: true,
                        hide_internal: ctx.names.hides_internal(),
                        ..prof_symbols::LabelStyle::default()
                    },
                );
                s.push('\n');
            }
            ctx.names.write_module(&mut s, self.frame);
            let _ = write!(
                s,
                " · 0x{:X} · {} {}",
                self.frame,
                self.stacks,
                ctx.theme.strings.col_stack.to_lowercase()
            );
            if let Some(r) = crate::symbols::reason(ctx.theme, &sym) {
                s.push('\n');
                s.push_str(&r);
            }
            s.push('\n');
            s.push_str(&ctx.theme.strings.open_stack_hint);
            s
        })
    }
}

fn stack_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let num = |s: &str| ColumnDef::new(s).fixed(92.0).align(Align::Right).mono(true);
    vec![
        ColumnDef::new(theme.strings.col_frame.as_ref())
            .stretch(1.0)
            .min(180.0)
            .mono(true)
            .sortable(false),
        num(&theme.strings.col_alloc_bytes),
        num(&theme.strings.col_allocs),
        num(&theme.strings.col_live_bytes).fixed(108.0),
        num(&theme.strings.col_net),
        num(&theme.strings.col_self_bytes),
        num("%").fixed(64.0),
    ]
}

#[allow(clippy::too_many_arguments)]
fn stacks_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    names: &Names<'_>,
    theme: &ProfTheme,
    v: &mut MemoryView,
    pending: &str,
    act: &mut Option<Act>,
) {
    let cap = names.cap();
    let bar_h = 24.0;
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + bar_h));
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 1.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.selectable_value(
                    &mut v.stacks_bottom_up,
                    false,
                    theme.strings.top_down.as_ref(),
                );
                ui.selectable_value(
                    &mut v.stacks_bottom_up,
                    true,
                    theme.strings.bottom_up.as_ref(),
                );
                ui.separator();
                ui.selectable_value(&mut v.stacks_live, false, theme.strings.allocs_all.as_ref());
                ui.selectable_value(&mut v.stacks_live, true, theme.strings.allocs_live.as_ref());
                if let Some((_, t)) = v.tree.as_deref() {
                    ui.separator();
                    let total = t.total();
                    let text = format!(
                        "{} · {} {} · {} {}",
                        bytes(total.alloc_bytes),
                        total.allocs,
                        theme.strings.mem_allocs,
                        bytes(total.live_bytes),
                        theme.strings.col_live.to_lowercase(),
                    );
                    ui.label(RichText::new(text).color(theme.text_weak));
                }
            });
        },
    );
    let rect = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    let want = v.tree_options();
    let Some((opts, tree)) = v.tree.as_deref().filter(|(o, _)| *o == want) else {
        placeholder(ui, rect, theme, pending);
        return;
    };
    if tree.is_empty() {
        placeholder(ui, rect, theme, &theme.strings.no_stacks);
        return;
    }
    let live = opts.live_only;
    let tv = &mut v.stack_view;
    let hide = names.hides_internal();
    let key = (
        v.tree_version,
        hide,
        if hide { names.key() } else { (0, 0) },
    );
    if tv.built != Some(key) {
        tv.built = Some(key);
        tv.rebuild(tree, hide, &|a| names.is_internal(a));
    }
    if let Some(stack) = v.focus_tree_stack.take() {
        let _ = tv.focus(tree, cap, stack);
    }
    if tv.cols.len() != 7 || tv.cols[0].name != theme.strings.col_frame.as_ref() {
        tv.cols = stack_columns(theme);
    }
    let total = if live {
        tree.total().live_bytes
    } else {
        tree.total().alloc_bytes
    };
    let ctx = StackCtx {
        names,
        theme,
        total,
        live,
    };
    let tcfg = TreeConfig {
        selection: Selection::Single,
        ..TreeConfig::default()
    };
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            virtual_tree_with(
                ui,
                id.with("mem-stacks"),
                &mut tv.arena,
                &ctx,
                &tv.cols,
                &tcfg,
                &theme.table,
                &mut tv.state,
            )
        })
        .inner;
    if let Some(n) = events.toggled_expand
        && let Some(node) = tv.arena.get(n)
    {
        let path = node.data().path;
        if !tv.toggled.remove(&path) {
            tv.toggled.insert(path);
        }
    }
    if let Some(n) = events.clicked.or(events.activated)
        && let Some(node) = tv.arena.get(n)
    {
        tv.selected = Some(node.data().path);
    }
    // Двойной клик — стек-образец узла в «Стек / Исходник».
    if let Some(n) = events.double_clicked.or(events.activated)
        && let Some(node) = tv.arena.get(n)
        && !node.data().no_stack
    {
        *act = Some(Act::OpenStack(node.data().stack));
    }
}

// ── Список выделений ───────────────────────────────────────────────────

/// Строка списка выделений: индекс события снимка (см. `AllocList`).
#[derive(Copy, Clone, Debug)]
#[repr(transparent)]
pub(crate) struct ListRow(pub AllocRow);

/// Список выделений вида: запрос, строки и снимок, по которому они
/// записаны.
#[derive(Debug)]
pub(crate) struct AllocListOut {
    pub query: AllocListQuery,
    pub rows: Vec<ListRow>,
    pub cap: Capture,
}

impl AllocListOut {
    pub(crate) fn new(query: AllocListQuery, list: AllocList, cap: Capture) -> Self {
        Self {
            query,
            rows: list.rows.into_iter().map(ListRow).collect(),
            cap,
        }
    }
}

struct ListCtx<'a> {
    /// Снимок списка (события, стеки).
    cap: &'a Capture,
    /// Имена кадров по снимку списка.
    names: &'a Names<'a>,
    theme: &'a ProfTheme,
    /// Начало оси времени панели.
    origin: u64,
    /// Конец истории снимка (время жизни живых — «не меньше»).
    end_ns: u64,
    /// Ячеек отдано за кадр (проверка `O(видимых строк)`).
    cells: Cell<usize>,
}

impl ListCtx<'_> {
    fn event(&self, r: &ListRow) -> Option<&MemEvent> {
        self.cap.mem().events().get(r.0.event)
    }
}

impl TableRowCtx<ListCtx<'_>> for ListRow {
    fn cell(&self, ctx: &ListCtx<'_>, col: usize, out: &mut String) {
        out.clear();
        ctx.cells.set(ctx.cells.get() + 1);
        let Some(e) = ctx.event(self) else {
            return;
        };
        match col {
            0 => write_timestamp(out, e.time_ns.saturating_sub(ctx.origin)),
            1 => out.push_str(ctx.cap.lane(e.thread).map_or("?", |l| l.name())),
            2 => out.push_str(site_name(ctx.cap, ctx.theme, e.callsite)),
            3 => write_pool(out, ctx.cap, ctx.theme, e.pool),
            4 => write_bytes(out, e.size),
            5 => {
                let _ = write!(out, "0x{:X}", e.ptr);
            }
            6 => match ctx.names.frames(e.stack).first() {
                Some(&a) => ctx.names.write_label(out, a),
                None => out.push('—'),
            },
            7 => out.push_str(if self.0.unknown_fate {
                &ctx.theme.strings.alloc_unknown
            } else if self.0.freed_ns == ALLOC_LIVE {
                &ctx.theme.strings.alloc_live
            } else {
                &ctx.theme.strings.alloc_freed
            }),
            8 => {
                if self.0.freed_ns == ALLOC_LIVE {
                    out.push('≥');
                    write_duration(out, ctx.end_ns.saturating_sub(e.time_ns));
                } else {
                    write_duration(out, self.0.freed_ns.saturating_sub(e.time_ns));
                }
            }
            _ => {}
        }
    }

    fn cell_style(&self, ctx: &ListCtx<'_>, col: usize) -> Option<CellStyle> {
        let fg = match col {
            7 | 8 if self.0.unknown_fate => ctx.theme.mem_unknown,
            7 | 8 if self.0.freed_ns == ALLOC_LIVE => ctx.theme.mem_live,
            _ => return None,
        };
        Some(CellStyle {
            fg: Some(fg),
            bg: None,
        })
    }

    fn compare(&self, _ctx: &ListCtx<'_>, other: &Self, _col: usize) -> Ordering {
        self.0.event.cmp(&other.0.event)
    }

    fn matches(&self, _ctx: &ListCtx<'_>, _needle: &str) -> bool {
        true
    }

    fn key(&self, ctx: &ListCtx<'_>) -> Option<u64> {
        ctx.event(self).map(|e| alloc_key(e.time_ns, e.ptr))
    }
}

/// Устойчивый ключ выделения (переживает пересчёт и удержание).
fn alloc_key(time_ns: u64, ptr: u64) -> u64 {
    time_ns ^ ptr.rotate_left(29)
}

fn alloc_columns(theme: &ProfTheme) -> Vec<ColumnDef> {
    let col = |s: &str| ColumnDef::new(s).sortable(false);
    vec![
        col(&theme.strings.col_time).fixed(96.0).mono(true),
        col(&theme.strings.col_thread).fixed(96.0),
        col(&theme.strings.col_name).fixed(120.0),
        col(&theme.strings.col_pool).fixed(80.0),
        col(&theme.strings.col_size)
            .fixed(84.0)
            .align(Align::Right)
            .mono(true),
        col(&theme.strings.col_address).fixed(120.0).mono(true),
        col(&theme.strings.col_stack)
            .stretch(1.0)
            .min(140.0)
            .mono(true),
        col(&theme.strings.col_state).fixed(96.0),
        col(&theme.strings.col_lifetime)
            .fixed(92.0)
            .align(Align::Right)
            .mono(true),
    ]
}

#[allow(clippy::too_many_arguments)]
fn allocs_ui(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    cap: &Capture,
    symbols: Option<&crate::symbols::ProfSymbols>,
    show_internal: bool,
    theme: &ProfTheme,
    v: &mut MemoryView,
    pending: &str,
    act: &mut Option<Act>,
) -> usize {
    let bar_h = 24.0;
    let bar = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + bar_h));
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(6.0, 1.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.selectable_value(&mut v.allocs_live, false, theme.strings.allocs_all.as_ref());
                ui.selectable_value(&mut v.allocs_live, true, theme.strings.allocs_live.as_ref());
                ui.separator();
                ui.label(RichText::new(theme.strings.min_size.as_ref()).color(theme.text_weak));
                ui.add(
                    egui::DragValue::new(&mut v.allocs_min_size)
                        .range(0..=u64::MAX / 2)
                        .speed(16.0),
                );
                if let Some(l) = v.list.as_deref() {
                    ui.separator();
                    ui.label(
                        RichText::new(format!("{} {}", l.rows.len(), theme.strings.mem_allocs))
                            .color(theme.text_weak),
                    );
                }
            });
        },
    );
    let rect = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
    let want = (v.allocs_live, v.allocs_min_size);
    let Some(list) = v
        .list
        .as_deref()
        .filter(|l| (l.query.live_only, l.query.min_size) == want)
    else {
        placeholder(ui, rect, theme, pending);
        return 0;
    };
    if list.rows.is_empty() {
        placeholder(ui, rect, theme, &theme.strings.no_allocs);
        return 0;
    }
    let names = Names::new(&list.cap, symbols).show_internal(show_internal);
    let ctx = ListCtx {
        cap: &list.cap,
        names: &names,
        theme,
        origin: cap.start_ns(),
        end_ns: list.cap.end_ns(),
        cells: Cell::new(0),
    };
    // Выбранное выделение — по ключу (момент, адрес) в снимке списка.
    let selected = v.selected_alloc.and_then(|(t, ptr)| {
        let ev = list.cap.mem().events();
        let i = list.rows.partition_point(|r| {
            ev.get(r.0.event)
                .is_some_and(|e| (e.time_ns, e.ptr) < (t, ptr))
        });
        list.rows
            .get(i)
            .and_then(|r| ev.get(r.0.event).map(|e| (*r, *e)))
            .filter(|(_, e)| (e.time_ns, e.ptr) == (t, ptr))
    });
    let detail_h = if selected.is_some() {
        (rect.height() * 0.4).clamp(70.0, 220.0)
    } else {
        0.0
    };
    let (table_rect, detail) = split(rect, detail_h);
    let t = &mut v.allocs;
    if t.cols.len() != 9 || t.cols[0].name != theme.strings.col_time.as_ref() {
        t.cols = alloc_columns(theme);
    }
    let events = ui
        .scope_builder(UiBuilder::new().max_rect(table_rect), |ui| {
            virtual_table_with(
                ui,
                id.with("mem-allocs"),
                &list.rows,
                &ctx,
                v.list_version,
                &t.cols,
                &table_config(),
                &theme.table,
                &mut t.state,
            )
        })
        .inner;
    let ev = list.cap.mem().events();
    let pick = |i: usize| {
        list.rows
            .get(i)
            .and_then(|r| ev.get(r.0.event))
            .map(|e| (e.time_ns, e.ptr))
    };
    if let Some(k) = events.clicked.and_then(pick) {
        v.selected_alloc = Some(k);
    }
    if let Some(k) = events.activated.and_then(pick) {
        v.selected_alloc = Some(k);
        *act = Some(Act::Moment(k.0));
    }
    if let Some((row, e)) = selected {
        ui.painter().rect_filled(detail, 0.0, theme.strip_bg);
        ui.scope_builder(UiBuilder::new().max_rect(detail.shrink(6.0)), |ui| {
            alloc_detail(ui, id, &names, cap.start_ns(), theme, row.0, &e, act);
        });
    }
    ctx.cells.get()
}

#[allow(clippy::too_many_arguments)]
fn alloc_detail(
    ui: &mut Ui,
    id: Id,
    names: &Names<'_>,
    origin: u64,
    theme: &ProfTheme,
    row: AllocRow,
    e: &MemEvent,
    act: &mut Option<Act>,
) {
    let cap = names.cap();
    ScrollArea::vertical()
        .id_salt(id.with("mem-alloc-detail"))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut head = String::new();
                write_bytes(&mut head, e.size);
                let _ = write!(head, " @ 0x{:X} · ", e.ptr);
                head.push_str(site_name(cap, theme, e.callsite));
                head.push_str(" · ");
                write_pool(&mut head, cap, theme, e.pool);
                head.push_str(" · ");
                write_timestamp(&mut head, e.time_ns.saturating_sub(origin));
                if row.freed_ns != ALLOC_LIVE {
                    let _ = write!(
                        head,
                        " {} {} ",
                        egui_icons::icons::ICON_ARROW_FORWARD.codepoint,
                        theme.strings.alloc_freed
                    );
                    write_timestamp(&mut head, row.freed_ns.saturating_sub(origin));
                }
                ui.label(RichText::new(head).strong().color(theme.text));
                if ui.button(theme.strings.goto_moment.as_ref()).clicked() {
                    *act = Some(Act::Moment(e.time_ns));
                }
                if row.freed_ns != ALLOC_LIVE
                    && ui.link(theme.strings.alloc_freed.as_ref()).clicked()
                {
                    *act = Some(Act::Moment(row.freed_ns));
                }
                if e.stack != 0 && ui.button(theme.strings.stack_in_tree.as_ref()).clicked() {
                    *act = Some(Act::StackInTree(e.stack));
                }
            });
            stack_detail(ui, names, theme, e.stack, act);
        });
}

#[cfg(test)]
mod tests {
    use prof_core::analysis::synth::{SynthConfig, synth_capture};
    use prof_core::analysis::{MemoryQuery, memory_report};

    use super::*;

    /// Адреса синтетических стеков (`prof_core::analysis::synth`): место
    /// выделения у стеков 0 и 1 разное, дальше — общий путь.
    const BASE: u64 = 0x7FF6_0000_0000;
    const SITE_A: u64 = BASE + 0x1_2340;
    const SITE_B: u64 = BASE + 0x4_0200;
    const SHARED: u64 = BASE + 0x2_0010;

    fn tree(bottom_up: bool) -> StackTree {
        let cap = synth_capture(&SynthConfig {
            frames: 30,
            memory: true,
            ..SynthConfig::default()
        });
        let report = memory_report(&cap, &MemoryQuery::new(cap.time_range()));
        StackTree::build(
            &cap,
            &report.stacks,
            StackTreeOptions {
                bottom_up,
                live_only: false,
            },
        )
    }

    fn roots(tv: &StackTreeView) -> Vec<(u64, u64)> {
        tv.arena
            .roots()
            .iter()
            .filter_map(|&r| tv.arena.get(r))
            .map(|n| (n.data().frame, n.data().mem.alloc_bytes))
            .collect()
    }

    /// Снизу вверх служебные места выделения срезаются, их вызывающие
    /// встают корнями и сливаются по пути (байты складываются); без среза —
    /// дерево как есть.
    #[test]
    fn bottom_up_internal_roots_are_cut_and_merged() {
        let t = tree(true);
        let internal = |a: u64| a == SITE_A || a == SITE_B;
        let mut tv = StackTreeView::default();
        tv.rebuild(&t, false, &internal);
        let raw = roots(&tv);
        assert!(raw.iter().any(|r| r.0 == SITE_A) && raw.iter().any(|r| r.0 == SITE_B));
        let bytes = |f: u64| raw.iter().find(|r| r.0 == f).map_or(0, |r| r.1);
        let (a, b) = (bytes(SITE_A), bytes(SITE_B));

        tv.rebuild(&t, true, &internal);
        let cut = roots(&tv);
        assert!(
            !cut.iter().any(|r| r.0 == SITE_A || r.0 == SITE_B),
            "служебные корни срезаны: {cut:x?}"
        );
        let merged: Vec<_> = cut.iter().filter(|r| r.0 == SHARED).collect();
        assert_eq!(merged.len(), 1, "один путь — один узел: {cut:x?}");
        assert_eq!(merged[0].1, a + b, "байты слиты");
        // Итог не меняется: корни в сумме — всё дерево.
        let sum = |v: &[(u64, u64)]| v.iter().map(|r| r.1).sum::<u64>();
        assert_eq!(sum(&cut), sum(&raw));
        // Корни — по убыванию веса.
        assert!(cut.windows(2).all(|w| w[0].1 >= w[1].1), "{cut:x?}");
    }

    /// Сверху вниз служебные — листья: срезанный хвост — «своё» родителя.
    #[test]
    fn top_down_internal_leaves_fold_into_parent_self() {
        let t = tree(false);
        let internal = |a: u64| a == SITE_A || a == SITE_B;
        let mut tv = StackTreeView::default();
        tv.rebuild(&t, true, &internal);
        let mut seen_shared = false;
        let mut stack: Vec<NodeId> = tv.arena.roots().to_vec();
        while let Some(id) = stack.pop() {
            let n = tv.arena.get(id).expect("узел");
            assert!(n.data().frame != SITE_A && n.data().frame != SITE_B);
            if n.data().frame == SHARED {
                seen_shared = true;
                assert_eq!(
                    n.data().self_bytes,
                    n.data().mem.alloc_bytes,
                    "срезанные листья — «своё» родителя"
                );
            }
            stack.extend_from_slice(n.children());
        }
        assert!(seen_shared);
    }
}

#[cfg(test)]
mod process_counter_tests {
    use super::*;

    /// Счётчик таблицы стеков — процесса: у чужой истории (файл, другой
    /// процесс, внешний снимок) его нет.
    #[test]
    fn stack_table_counter_applies_only_to_the_local_history() {
        assert_eq!(stacks_dropped(false), 0);
        assert_eq!(stacks_dropped(true), prof_core::callstack::stats().dropped);
    }
}
