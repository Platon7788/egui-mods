//! Tab control — реализация с трапециевидными вкладками (скос слева).
//!
//! Порядок за кадр ([`TabControl::show`]):
//! 1. санитизировать конфигурацию ([`Geo`]) и обновить данные вкладок:
//!    `badge()` зовётся один раз, ширина перемеряется только у вкладок с
//!    изменившейся подписью содержимого (или при смене конфигурации);
//!    анимации появления / закрытия;
//! 2. выделить strip и **один** `Response` на всю ленту;
//! 3. разложить pinned → regular (скролл, overlap, область-клип обычных),
//!    применить колесо / кнопки ‹ › / автоскролл drag / «прокрутить к
//!    вкладке» и плавный скролл;
//! 4. собрать hit-строки видимых вкладок;
//! 5. маршрутизировать клики / drag / ПКМ / СКМ через `top_hit_at` —
//!    точный hit-test по трапециям, активная сверху; живой drag;
//! 6. клавиатура, активация наведением, решение о превью;
//! 7. отрисовать в z-порядке (неактивные слева-направо, активная поверх,
//!    перетаскиваемая — поверх всех), полосу-акцент, разделители, кнопки;
//! 8. hover-виджеты вкладок (tooltip верхней, AccessKit), выпадашка;
//! 9. применить действия (reorder → activate → close) и модалку.
//!
//! Превью содержимого — в `preview_impl`.

mod preview_impl;
#[cfg(test)]
#[path = "t02_contracts.rs"]
mod t02_contracts;

use egui::{
    Color32, CornerRadius, EventFilter, Id, Key, Modifiers, PointerButton, Pos2, Rect, Role, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};

use egui_mods_core::sanitize::{clamp_or, finite_or, non_negative_or};
use egui_mods_core::text::ink_center_y;

use crate::geom::{
    PERIMETER_CAPACITY, clip_band_into, pinned_divider, point_in_trapezoid,
    trapezoid_perimeter_into, underline_bar_polys,
};
use crate::layout::{
    Geo, Parts, close_hit_rect, content_signature, content_width, natural_width, pinned_layout,
    pinned_width, tab_layout,
};
use crate::paint::{
    clip_with_feather, draw_close_glyph, draw_focus_ring, draw_icon_button, ensure_clockwise,
    fill_convex, galley_centered, lerp_color, lighten, plain_galley, readable_on, snap_px,
    snap_rect, title_galley,
};
use crate::response::TabResponse;
use crate::theme::TabTheme;
use crate::types::{
    AccentLine, Badge, CloseActivation, TabAction, TabControlConfig, TabFill, TabId, TabItem,
    TabMenuInfo, TabStatus,
};

use preview_impl::PreviewState;

/// Ширина зоны у краёв области вкладок, где drag включает автоскролл.
const AUTOSCROLL_EDGE: f32 = 28.0;
/// Максимальная скорость автоскролла при drag (px/с).
const AUTOSCROLL_SPEED: f32 = 600.0;
/// Скорость экспоненциального сглаживания скролла (1/с).
const SCROLL_SMOOTHING: f32 = 28.0;
/// Длительность плавного hover-фона и видимости крестика, с.
const HOVER_ANIM_SECS: f32 = 0.10;
/// Длительность «разъезда» соседей при перетаскивании, с.
const SLIDE_ANIM_SECS: f32 = 0.12;
/// Непрозрачность крестика на активной / наведённой вкладке.
const CLOSE_DIM_ALPHA: f32 = 0.7;
/// На сколько px полоса-акцент заходит под низ активной вкладки (прячет шов AA).
const BAR_TUCK: f32 = 1.0;

/// Полный tab control с внутренним состоянием.
pub struct TabControl<T: TabItem> {
    id_salt: String,
    entries: Vec<Entry<T>>,
    active: Option<TabId>,
    next_id: TabId,
    /// Конфигурация — можно менять между кадрами.
    pub config: TabControlConfig,
    /// Тема — можно менять между кадрами.
    pub theme: TabTheme,

    /// Порядок использования: `[0]` — самая недавняя. Содержит все вкладки.
    mru: Vec<TabId>,
    /// Позиция в `mru` во время Ctrl+Tab-цикла (пока Ctrl зажат).
    mru_cycle: Option<usize>,

    /// Подпись конфигурации, по которой измерены ширины.
    width_sig: u64,
    /// Immutable Arc-данные шрифтов и цепочки fallback. Не сравниваем
    /// байты TTF на каждом кадре: смена Arc или family инвалидирует ширины.
    font_definitions: Option<egui::FontDefinitions>,
    /// Вертикальный центр глифов эталона `"Xg"` шрифта заголовка — одна
    /// базовая линия для всех вкладок.
    title_dy: f32,

    /// Отображаемый скролл (плавно догоняет `scroll_target`).
    scroll: f32,
    scroll_target: f32,
    pending_scroll: Option<TabId>,
    /// Лента уже показывалась: новые вкладки анимируются, скролл плавный.
    shown_once: bool,

    drag: Option<Drag>,
    /// Счётчик перетаскиваний — часть id анимаций «разъезда», чтобы после
    /// drop смещения начинались с нуля, а не доезжали из старых значений.
    drag_gen: u64,

    /// Наведение для `hover_activate_secs`: вкладка и момент начала.
    hover_since: Option<(TabId, f64)>,

    /// Вкладка открытого контекстного меню
    /// ([`Self::show_with_context_menu`]).
    menu_tab: Option<TabId>,
    /// Якорь меню, открытого с клавиатуры (`None` — у курсора).
    menu_anchor: Option<Rect>,
    /// Место закреплённых, когда они не помещаются все (иначе `None`).
    pinned_clip: Option<Rect>,
    /// Id ленты последнего кадра (от `ui.make_persistent_id`).
    base_id: Id,
    /// Запрошен клавиатурный фокус ленте ([`Self::request_focus`]).
    focus_pending: bool,

    pv: PreviewState,

    // Переиспользуемые буферы
    hits: Vec<HitRow>,
    pts: Vec<Pos2>,
    pts_scratch: Vec<Pos2>,
    /// Буфер полосы-акцента (Top/Bottom): отдельный от `pts_scratch`, чтобы не
    /// выделять память каждый кадр.
    pts_band: Vec<Pos2>,
    /// Область обычных вкладок последнего кадра (клип отрисовки и хитов).
    region: Rect,

    /// Публично: последняя вкладка, кликнутая правой кнопкой.
    pub context_tab: Option<TabId>,
    /// Публично: `true` на кадре, где случился правый клик по вкладке —
    /// сигнал открыть своё контекстное меню (то же, что
    /// [`TabResponse::context_menu_requested`]).
    pub open_context_menu: bool,
}

struct Entry<T> {
    id: TabId,
    item: T,
    pinned_override: Option<bool>,
    f: FrameInfo,
}

/// Данные вкладки на текущий кадр + кэш измерений.
struct FrameInfo {
    /// Подпись содержимого, по которой измерены `width` / `parts`.
    sig: Option<u64>,
    pinned: bool,
    parts: Parts,
    title_w: f32,
    /// Естественная ширина (без анимации).
    width: f32,
    /// Бейдж кадра (один вызов `TabItem::badge`).
    badge: Option<Badge>,
    /// Pinned — абсолютный x; regular — смещение от начала ленты обычных
    /// вкладок без скролла.
    x: f32,
    /// Вкладка целиком видна в этом кадре.
    visible: bool,
    /// Фактор появления / закрытия `0..=1` (ширина и прозрачность).
    anim: f32,
    /// Добавлена после первого показа и ещё не зарегистрирована в
    /// анимации появления.
    opening: bool,
    /// Закрывается с анимацией; `Closed` придёт по её окончании.
    closing: bool,
}

impl Default for FrameInfo {
    fn default() -> Self {
        Self {
            sig: None,
            pinned: false,
            parts: Parts::default(),
            title_w: 0.0,
            width: 0.0,
            badge: None,
            x: 0.0,
            visible: false,
            anim: 1.0,
            opening: false,
            closing: false,
        }
    }
}

impl FrameInfo {
    /// Ширина с учётом анимации появления / закрытия.
    fn eff_width(&self) -> f32 {
        self.width * self.anim
    }
}

#[derive(Copy, Clone, Debug)]
struct HitRow {
    id: TabId,
    idx: usize,
    /// Bounding-rect трапеции (ширина — с учётом анимации); точный
    /// hit-test — `point_in_trapezoid`.
    rect: Rect,
    /// Hit-зона крестика (уже в пределах видимой области).
    close_rect: Option<Rect>,
    pinned: bool,
    /// Не участвует во вводе (закрывается).
    inert: bool,
    /// Смещение отрисовки (живой drag / «разъезд» соседей).
    dx: f32,
}

#[derive(Copy, Clone, Debug)]
struct Drag {
    id: TabId,
    origin_x: f32,
    /// Прокрутка ленты в момент захвата.
    scroll: f32,
    /// Порог [`TabControlConfig::drag_threshold`] пройден.
    active: bool,
}

/// Параметры отрисовки одной вкладки на кадр.
#[derive(Copy, Clone)]
struct TabVis {
    active: bool,
    /// Плавный hover `0..=1`.
    hover_t: f32,
    /// Курсор над вкладкой (для Dirty → крестик).
    hovered: bool,
    close_hovered: bool,
    /// Непрозрачность крестика `0..=1`.
    close_alpha: f32,
    /// Есть левый сосед того же рода — рисовать шов по левой диагонали.
    seam: bool,
}

/// Сводка состояния без требования `T: Debug`: вкладки — id и заголовки
/// в порядке хранения, плюс активная, MRU, стиль и флаги взаимодействия.
/// Внутренние кэши (ширины, hit-строки, анимации) не выводятся.
impl<T: TabItem> std::fmt::Debug for TabControl<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        struct Tabs<'a, T>(&'a [Entry<T>]);
        impl<T: TabItem> std::fmt::Debug for Tabs<'_, T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_map()
                    .entries(self.0.iter().map(|e| (e.id, e.item.title())))
                    .finish()
            }
        }
        f.debug_struct("TabControl")
            .field("id_salt", &self.id_salt)
            .field("tabs", &Tabs(&self.entries))
            .field("active", &self.active)
            .field("mru", &self.mru)
            .field("style", &self.config.style)
            .field("dragging", &self.drag.map(|d| d.id))
            .field("context_tab", &self.context_tab)
            .finish_non_exhaustive()
    }
}

impl<T: TabItem> TabControl<T> {
    #[must_use]
    pub fn new(id_salt: impl Into<String>) -> Self {
        Self::with_config(id_salt, TabControlConfig::default())
    }

    #[must_use]
    pub fn with_config(id_salt: impl Into<String>, config: TabControlConfig) -> Self {
        Self {
            id_salt: id_salt.into(),
            entries: Vec::with_capacity(8),
            active: None,
            next_id: 1,
            config,
            theme: TabTheme::default(),
            mru: Vec::with_capacity(8),
            mru_cycle: None,
            width_sig: 0,
            font_definitions: None,
            title_dy: 0.0,
            scroll: 0.0,
            scroll_target: 0.0,
            pending_scroll: None,
            shown_once: false,
            drag: None,
            drag_gen: 0,
            hover_since: None,
            menu_tab: None,
            menu_anchor: None,
            base_id: Id::NULL,
            focus_pending: false,
            pinned_clip: None,
            pv: PreviewState::default(),
            hits: Vec::with_capacity(16),
            pts: Vec::with_capacity(PERIMETER_CAPACITY),
            pts_scratch: Vec::with_capacity(PERIMETER_CAPACITY),
            pts_band: Vec::with_capacity(PERIMETER_CAPACITY),
            region: Rect::NOTHING,
            context_tab: None,
            open_context_menu: false,
        }
    }

    // ─── Данные ───────────────────────────────────────────────────────

    /// Число вкладок (включая закрывающиеся с анимацией).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Активная вкладка.
    #[must_use]
    pub fn active(&self) -> Option<TabId> {
        self.active
    }
    /// Итератор по всем вкладкам в порядке хранения ([`Self::order`]).
    pub fn iter(&self) -> impl Iterator<Item = (TabId, &T)> {
        self.entries.iter().map(|e| (e.id, &e.item))
    }
    /// Итератор с мутабельным доступом к данным. Изменения заголовка,
    /// иконки, бейджа и флагов подхватываются на следующем кадре сами.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (TabId, &mut T)> {
        self.entries.iter_mut().map(|e| (e.id, &mut e.item))
    }
    /// Порядок хранения — только id, без аллокаций. Это порядок для
    /// сохранения / восстановления ([`Self::reorder_to`]); на экране
    /// прикреплённые идут первыми — см. [`Self::visual_order`].
    pub fn order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.entries.iter().map(|e| e.id)
    }
    /// Визуальный порядок: прикреплённые (в порядке хранения), затем
    /// обычные.
    pub fn visual_order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.visual_entries().map(|e| e.id)
    }
    /// Записи в визуальном порядке (прикреплённые слева) — без поиска по id.
    fn visual_entries(&self) -> impl Iterator<Item = &Entry<T>> + '_ {
        let pinned = self.entries.iter().filter(|e| entry_pinned(e));
        let regular = self.entries.iter().filter(|e| !entry_pinned(e));
        pinned.chain(regular)
    }
    /// Порядок последнего использования: первой — активная (или последняя
    /// активированная), дальше — по давности.
    pub fn mru_order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.mru.iter().copied()
    }
    /// Найти вкладку по id.
    #[must_use]
    pub fn get(&self, id: TabId) -> Option<&T> {
        self.entry(id).map(|e| &e.item)
    }
    /// Найти первую вкладку, для которой предикат вернул `true`.
    #[must_use]
    pub fn find_id(&self, mut pred: impl FnMut(&T) -> bool) -> Option<TabId> {
        self.entries.iter().find(|e| pred(&e.item)).map(|e| e.id)
    }
    /// Мутабельный доступ. Изменения подхватываются на следующем кадре.
    pub fn get_mut(&mut self, id: TabId) -> Option<&mut T> {
        self.entries
            .iter_mut()
            .find(|e| e.id == id)
            .map(|e| &mut e.item)
    }
    /// Добавить вкладку в конец. Новая становится активной, если это
    /// первая. После первого показа ленты появляется с анимацией
    /// ([`TabControlConfig::animate_open`]).
    pub fn add(&mut self, item: T) -> TabId {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let f = FrameInfo {
            opening: self.shown_once && self.config.animate_open,
            ..FrameInfo::default()
        };
        self.entries.push(Entry {
            id,
            item,
            pinned_override: None,
            f,
        });
        if self.active.is_none() {
            self.active = Some(id);
            self.mru.insert(0, id);
        } else {
            self.mru.push(id);
        }
        id
    }
    /// Удалить и вернуть. Тихая операция: событий не шлёт (и без
    /// анимации).
    ///
    /// Если удалена активная — активной становится преемник по
    /// [`TabControlConfig::close_activation`] (MRU или визуальный сосед);
    /// прочитайте [`Self::active`], если это важно. Сбрасывает связанные
    /// состояния: drag, ожидающее подтверждение закрытия, контекстное меню,
    /// превью.
    pub fn remove(&mut self, id: TabId) -> Option<T> {
        let pos = self.entries.iter().position(|e| e.id == id)?;
        let successor = if self.active == Some(id) {
            self.successor_of(id)
        } else {
            self.active
        };
        let entry = self.entries.remove(pos);
        self.mru.retain(|&m| m != id);
        self.mru_cycle = None;
        self.active = successor;
        if let Some(s) = successor {
            self.touch_mru(s);
        }
        if self.context_tab == Some(id) {
            self.context_tab = None;
            self.open_context_menu = false;
        }
        if self.menu_tab == Some(id) {
            self.menu_tab = None;
        }
        if self.drag.is_some_and(|d| d.id == id) {
            self.drag = None;
        }
        if self.pending_scroll == Some(id) {
            self.pending_scroll = None;
        }
        if self.hover_since.is_some_and(|(h, _)| h == id) {
            self.hover_since = None;
        }
        self.pv.forget(id);
        Some(entry.item)
    }
    /// Удалить все вкладки (тихо) и сбросить состояние ленты.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.active = None;
        self.mru.clear();
        self.mru_cycle = None;
        self.scroll = 0.0;
        self.scroll_target = 0.0;
        self.pending_scroll = None;
        self.drag = None;
        self.hover_since = None;
        self.menu_tab = None;
        self.context_tab = None;
        self.open_context_menu = false;
        self.pv.reset();
    }
    /// Забрать все данные в порядке хранения без вызовов методов `TabItem`.
    /// Лента остаётся пустой; конфигурация, тема и монотонные id сохраняются.
    pub fn take_all_items(&mut self) -> Vec<T> {
        let entries = std::mem::take(&mut self.entries);
        self.clear();
        self.hits.clear();
        self.region = Rect::NOTHING;
        self.focus_pending = false;
        entries.into_iter().map(|e| e.item).collect()
    }
    /// Задать активную вкладку (без события). Вкладка прокручивается в
    /// видимую область на ближайшем кадре.
    pub fn set_active(&mut self, id: TabId) {
        if self.entry(id).is_some() {
            self.active = Some(id);
            self.mru_cycle = None;
            self.touch_mru(id);
            self.pending_scroll = Some(id);
        }
    }
    /// Отдать ленте клавиатурный фокус на ближайшем кадре. В фокусе
    /// работают ←/→ (соседняя вкладка по кругу), Home/End
    /// (первая/последняя), Ctrl+Tab, Ctrl+PgUp/PgDn, Ctrl+W и др. —
    /// независимо от [`TabControlConfig::keyboard_shortcuts`]. Фокус также
    /// приходит по Tab. Клик мышью фокус не забирает — иначе соседний
    /// виджет с клавишами «под курсором» (например, таймлайн) терял бы их
    /// после каждого переключения вкладки.
    pub fn request_focus(&mut self) {
        self.focus_pending = true;
    }

    /// `Id` интерактивной области ленты, под которым она держит клавиатурный
    /// фокус (`ctx.memory(|m| m.has_focus(id))`). `None`, пока лента ни разу
    /// не показывалась. Контейнеры (док) по нему узнают, какая лента в
    /// фокусе, ещё до показа и назначают ей клавиши через
    /// [`Self::show_with_shortcut_owner`].
    #[must_use]
    pub fn strip_id(&self) -> Option<Id> {
        (self.base_id != Id::NULL).then(|| self.base_id.with("strip"))
    }

    /// Прокрутить ленту так, чтобы вкладка была видна целиком (плавно, на
    /// ближайших кадрах). Для прикреплённых — no-op.
    pub fn scroll_to(&mut self, id: TabId) {
        if self.entry(id).is_some() {
            self.pending_scroll = Some(id);
        }
    }
    /// Прервать drag-reorder без перестановки: вкладка возвращается на
    /// своё место, `Reordered` при отпускании не придёт. Нужно внешнему
    /// перетаскиванию (докинг), которое «забирает» вкладку, когда курсор
    /// ушёл с ленты. Повторный drag начнётся только новым нажатием.
    pub fn cancel_drag(&mut self) {
        if self.drag.take().is_some() {
            // Новое поколение — анимации «разъезда» соседей начнутся с нуля.
            self.drag_gen = self.drag_gen.wrapping_add(1);
        }
    }

    /// Вкладка, которую сейчас тянут мышью (drag начался на ней), — в том
    /// числе до порога [`TabControlConfig::drag_threshold`] и при движении
    /// только по вертикали, когда перестановка ещё не началась
    /// ([`TabResponse::dragging`] — только после порога). По этому
    /// признаку внешний код (докинг) «отрывает» вкладку от ленты. `None`
    /// при выключенном [`TabControlConfig::drag_reorder`].
    #[must_use]
    pub fn drag_source(&self) -> Option<TabId> {
        self.drag.map(|d| d.id)
    }

    /// Переместить вкладку на позицию `index` **визуального** порядка
    /// ([`Self::visual_order`]). Индекс зажимается в свою группу:
    /// прикреплённая — среди прикреплённых, обычная — среди обычных. После
    /// вызова порядок хранения совпадает с визуальным (прикреплённые —
    /// префиксом). `true`, если порядок изменился.
    pub fn move_tab(&mut self, id: TabId, index: usize) -> bool {
        let Some(pinned) = self.is_pinned(id) else {
            return false;
        };
        let n_pinned = self.entries.iter().filter(|e| entry_pinned(e)).count();
        let mut vis: Vec<TabId> = self.visual_order().filter(|&v| v != id).collect();
        let at = if pinned {
            index.min(n_pinned.saturating_sub(1))
        } else {
            index.clamp(n_pinned, vis.len())
        };
        vis.insert(at.min(vis.len()), id);
        self.reorder_to(&vis)
    }
    /// Восстановить порядок: перечисленные id встают первыми в заданном
    /// порядке, остальные сохраняют относительный порядок после них;
    /// неизвестные и повторные id игнорируются. `true`, если порядок
    /// изменился.
    pub fn reorder_to(&mut self, ids: &[TabId]) -> bool {
        let before_hash = self.order_hash();
        let mut placed = 0;
        for &id in ids {
            if let Some(pos) = self.entries[placed..].iter().position(|e| e.id == id) {
                let e = self.entries.remove(placed + pos);
                self.entries.insert(placed, e);
                placed += 1;
            }
        }
        before_hash != self.order_hash()
    }
    /// Закрепить / открепить вкладку, перекрыв [`TabItem::is_pinned`].
    /// Закреплённая встаёт в конец группы прикреплённых, откреплённая — в
    /// начало обычных. `false`, если такой вкладки нет.
    pub fn set_pinned(&mut self, id: TabId, pinned: bool) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        e.pinned_override = Some(pinned);
        if self.drag.is_some_and(|d| d.id == id) {
            self.drag = None;
        }
        // Граница групп в визуальном порядке — число прикреплённых (с
        // учётом уже изменённой вкладки).
        let n_pinned = self.entries.iter().filter(|e| entry_pinned(e)).count();
        let at = if pinned { n_pinned - 1 } else { n_pinned };
        self.move_tab(id, at);
        true
    }
    /// Эффективный признак «прикреплена» (с учётом [`Self::set_pinned`]).
    #[must_use]
    pub fn is_pinned(&self, id: TabId) -> Option<bool> {
        self.entry(id).map(entry_pinned)
    }
    /// Закрыть все закрываемые вкладки, кроме `id` (прикреплённые и
    /// незакрываемые остаются). Тихо, как [`Self::remove`]; `id`
    /// становится активной. Возвращает закрытые id.
    pub fn close_others(&mut self, id: TabId) -> Vec<TabId> {
        if self.entry(id).is_none() {
            return Vec::new();
        }
        let victims = self.others_closable(id);
        self.remove_all_keep(id, &victims);
        victims
    }
    /// Что удалит [`Self::close_others`] (id вкладок в порядке хранения),
    /// не удаляя: прикреплённые и незакрываемые не входят. Запрос для
    /// потребителя с `defer_close`: собрать список, подтвердить одним
    /// диалогом и закрыть самому. Неизвестный `id` — пустой список.
    #[must_use]
    pub fn others_closable(&self, id: TabId) -> Vec<TabId> {
        self.others_closable_iter(id).collect()
    }
    /// Что удалит [`Self::close_to_right`] (в визуальном порядке), не
    /// удаляя: прикреплённые и незакрываемые не входят.
    #[must_use]
    pub fn to_right_closable(&self, id: TabId) -> Vec<TabId> {
        self.to_right_closable_iter(id).collect()
    }
    /// Итератор жертв «закрыть другие» без аллокации; единственное место
    /// правила, общее для списка, счёта и [`TabMenuInfo`].
    fn others_closable_iter(&self, id: TabId) -> impl Iterator<Item = TabId> + '_ {
        let known = self.entry(id).is_some();
        self.entries
            .iter()
            .filter(move |e| known && e.id != id && self.ui_closable(e))
            .map(|e| e.id)
    }
    /// Итератор жертв «закрыть справа» без аллокации (см.
    /// [`Self::others_closable_iter`]). Неизвестный `id` — пусто. Линейно:
    /// идёт по записям, а не по id с поиском каждой.
    fn to_right_closable_iter(&self, id: TabId) -> impl Iterator<Item = TabId> + '_ {
        self.visual_entries()
            .skip_while(move |e| e.id != id)
            .skip(1)
            .filter(|e| self.ui_closable(e))
            .map(|e| e.id)
    }
    /// Снимок [`TabMenuInfo`] для вкладки `id` (тот же, что получает
    /// замыкание [`Self::show_with_context_menu`]); `None`, если вкладки нет.
    /// Без аллокаций.
    #[must_use]
    pub fn menu_info(&self, id: TabId) -> Option<TabMenuInfo> {
        let e = self.entry(id)?;
        Some(TabMenuInfo {
            id,
            index: self.visual_order().position(|v| v == id)?,
            closable: self.ui_closable(e),
            others_closable: self.others_closable_iter(id).count(),
            to_right_closable: self.to_right_closable_iter(id).count(),
        })
    }
    /// Закрыть закрываемые вкладки правее `id` в визуальном порядке. Тихо;
    /// если активная закрыта, активной становится `id`. Возвращает
    /// закрытые id.
    pub fn close_to_right(&mut self, id: TabId) -> Vec<TabId> {
        let victims = self.to_right_closable(id);
        self.remove_all_keep(id, &victims);
        victims
    }
    /// Перемерить все вкладки на следующем кадре. Обычно не нужно: смена
    /// содержимого, конфигурации, масштаба и шрифтов замечается сама.
    pub fn force_invalidate(&mut self) {
        for e in &mut self.entries {
            e.f.sig = None;
        }
        self.width_sig = 0;
    }

    // ─── Рендер ───────────────────────────────────────────────────────

    /// Отрисовать ленту и вернуть всё, что произошло за кадр.
    ///
    /// Содержимое вкладок (и превью) рисует
    /// [`Self::show_with_content`]; при ручной отрисовке тела превью
    /// подключается через [`Self::preview_ui`].
    pub fn show(&mut self, ui: &mut Ui) -> TabResponse {
        self.show_with_shortcut_owner(ui, true)
    }

    /// Показать ленту с явно назначенным владельцем клавиш.
    /// `false` запрещает клавиатурные действия этой ленты даже при её
    /// прежнем фокусе: контейнер может передать ввод другой группе.
    pub fn show_with_shortcut_owner(&mut self, ui: &mut Ui, owns_shortcuts: bool) -> TabResponse {
        // Значок выпадашки переполнения — из шрифта egui-icons.
        egui_icons::install(ui.ctx());
        let g = Geo::from_config(&self.config);
        let theme = self.theme.clone();
        let base_id = ui.make_persistent_id(&self.id_salt);
        self.base_id = base_id;
        let ctx = ui.ctx().clone();
        let now = ui.input(|i| i.time);
        let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
        // Внутри превью другой ленты — только отрисовка: без hover, превью,
        // drag и активации наведением.
        let in_preview = ui
            .stack()
            .iter()
            .any(|f| f.tags().contains(crate::preview::PREVIEW_TAG));
        let mut out = TabResponse::default();
        let prev_active = self.active;

        // Ctrl отпущен — Ctrl+Tab-цикл завершён: фиксируем MRU.
        if self.mru_cycle.is_some() && !ui.input(|i| i.modifiers.ctrl) {
            self.mru_cycle = None;
            if let Some(a) = self.active {
                self.touch_mru(a);
            }
        }

        // (1) Данные кадра, ширины и анимации появления / закрытия.
        self.refresh_frame(ui, &g);
        self.update_open_close(&ctx, base_id, &mut out);

        // (2) Лента.
        let strip_h = g.pad_top + g.tab_h + g.band_h();
        let total_regular = self.layout_regular(&g);
        let pinned_total: f32 = self
            .entries
            .iter()
            .filter(|e| e.f.pinned)
            .map(|e| e.f.eff_width())
            .sum();
        let avail_w = ui.available_size_before_wrap().x;
        // Горизонтальный layout без ограничения — берём естественную
        // ширину, а не «бесконечность».
        let want_w = non_negative_or(
            avail_w,
            pinned_total + total_regular + 2.0 * (g.tab_h + 4.0),
        );
        let (strip_rect, _) = ui.allocate_exact_size(Vec2::new(want_w, strip_h), Sense::hover());
        let strip = ui.interact(strip_rect, base_id.with("strip"), Sense::click_and_drag());
        ctx.accesskit_node_builder(strip.id, |n| {
            n.set_role(egui::accesskit::Role::TabList);
        });
        if std::mem::take(&mut self.focus_pending) && !in_preview {
            strip.request_focus();
        }
        // Лента в фокусе забирает ←/→ себе: иначе egui уведёт по ним фокус
        // к соседнему виджету (фильтр действует со следующего кадра).
        if strip.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    strip.id,
                    EventFilter {
                        horizontal_arrows: true,
                        ..EventFilter::default()
                    },
                );
            });
        }
        out.strip_rect = strip_rect;
        // Верх вкладок (ниже отступа `strip_padding_top`); область обычных
        // вкладок и клип остаются на всю высоту ленты.
        let top = strip_rect.top() + g.pad_top;
        let tabs_bottom = top + g.tab_h;
        let cy = top + g.tab_h * 0.5;

        // (3) Раскладка: pinned слева, кнопки справа, между ними — область
        // обычных вкладок.
        let mut x = strip_rect.left();
        for e in self.entries.iter_mut().filter(|e| e.f.pinned) {
            e.f.x = x;
            x += e.f.eff_width();
        }
        let btn_size = (g.tab_h - 4.0).max(8.0);
        let btn_w = btn_size + 4.0;
        let add_w = if self.config.show_add_button {
            btn_w
        } else {
            0.0
        };
        // Закреплённые не помещаются: им — место до кнопок, остальные — в меню
        // «▾»; активная закреплённая всегда на виду.
        let pinned_over = x > strip_rect.right() - add_w + 0.5;
        let pinned_right = if pinned_over {
            let menu_w = if self.config.overflow_dropdown {
                btn_w
            } else {
                0.0
            };
            let right = (strip_rect.right() - add_w - menu_w).max(strip_rect.left());
            let hidden = self
                .active
                .and_then(|id| self.entry(id))
                .filter(|e| e.f.pinned)
                .map_or(0.0, |e| (e.f.x + e.f.eff_width() - right).max(0.0));
            for e in self.entries.iter_mut().filter(|e| e.f.pinned) {
                e.f.x -= hidden;
            }
            right
        } else {
            x.min(strip_rect.right())
        };
        self.pinned_clip = pinned_over.then(|| {
            Rect::from_min_max(strip_rect.min, Pos2::new(pinned_right, strip_rect.bottom()))
        });
        let mut region_l = pinned_right;
        let mut region_r = strip_rect.right() - add_w;
        let overflow = total_regular > (region_r - region_l).max(0.0) + 0.5;
        let show_dropdown = (overflow || pinned_over) && self.config.overflow_dropdown;
        if show_dropdown {
            region_r -= btn_w;
        }
        let scroll_btns = overflow && !pinned_over && self.config.scroll_buttons;
        if scroll_btns {
            region_l += btn_w;
            region_r -= btn_w;
        }
        let region = Rect::from_min_max(
            Pos2::new(region_l.min(strip_rect.right()), strip_rect.top()),
            Pos2::new(region_r.max(region_l), strip_rect.bottom()),
        );
        // Лента стала уже: активная, которая была на виду, остаётся на виду.
        if region.width() < self.region.width() - 0.5
            && self.region.is_positive()
            && self.pending_scroll.is_none()
            && self.drag.is_none()
            && let Some(e) = self.active.and_then(|id| self.entry(id))
            && !e.f.pinned
            && e.f.x >= self.scroll_target - 0.5
            && e.f.x + e.f.width <= self.scroll_target + self.region.width() + 0.5
        {
            self.pending_scroll = self.active;
        }
        self.region = region;
        let max_scroll = (total_regular - region.width()).max(0.0);
        self.scroll = finite_or(self.scroll, 0.0);
        self.scroll_target = finite_or(self.scroll_target, self.scroll);

        let primary_release = ui.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some(*pos),
                _ => None,
            })
        });
        let drag_enabled = self.config.drag_reorder
            && !in_preview
            && ui.is_enabled()
            && ui.input(|input| input.raw.focused)
            && ctx.memory(|memory| memory.is_above_modal_layer(ui.layer_id()));
        // egui снимает owner при release любой кнопки. Продолжаем
        // только прежний owned Primary-жест, без захвата чужого owner.
        if self.drag.is_some()
            && drag_enabled
            && primary_release.is_none()
            && ctx.dragged_id().is_none()
            && ctx.drag_stopped_id() == Some(strip.id)
            && ui.input(|input| {
                input.pointer.primary_down()
                    && input.events.iter().any(|event| {
                        matches!(event,
                        egui::Event::PointerButton { button, pressed: false, .. }
                        if *button != PointerButton::Primary)
                    })
            })
        {
            ctx.set_dragged_id(strip.id);
        }
        let owns_drag = ctx.dragged_id() == Some(strip.id)
            || (ctx.dragged_id().is_none()
                && primary_release.is_some()
                && ctx.drag_stopped_id() == Some(strip.id));
        let alive = self.drag.is_none_or(|drag| {
            self.entry(drag.id)
                .is_some_and(|entry| !entry.f.pinned && !entry.f.closing)
        });
        if !drag_enabled || !alive || (self.drag.is_some() && !owns_drag) {
            if self.drag.is_some() && ctx.dragged_id() == Some(strip.id) {
                // Снимаем также potential owner, чтобы удерживаемая кнопка
                // не приняла отменённый жест заново на следующем кадре.
                ctx.stop_dragging();
            }
            self.cancel_drag();
        }

        // Колесо над лентой: съедаем дельту, только если реально
        // прокрутили, — иначе её получит родительский ScrollArea.
        if max_scroll > 0.0 && ui.rect_contains_pointer(strip_rect) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            let delta = if d.x.abs() > d.y.abs() { d.x } else { d.y };
            let new = (self.scroll_target - delta).clamp(0.0, max_scroll);
            if delta != 0.0 && (new - self.scroll_target).abs() > f32::EPSILON {
                self.scroll_target = new;
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            }
        }
        // Кнопки ‹ ›: удержание — непрерывная прокрутка, клик — на
        // полобласти.
        if scroll_btns {
            let speed = clamp_or(self.config.scroll_speed, 0.0, 20_000.0, 600.0);
            let cfg = &self.config;
            for (dir, x0, glyph, key, label) in [
                (
                    -1.0f32,
                    pinned_right,
                    "‹",
                    "scroll_left",
                    &cfg.scroll_left_label,
                ),
                (
                    1.0,
                    region.right(),
                    "›",
                    "scroll_right",
                    &cfg.scroll_right_label,
                ),
            ] {
                let r = Rect::from_min_size(Pos2::new(x0 + 2.0, top + 2.0), Vec2::splat(btn_size));
                let resp = ui.interact(r, base_id.with(key), Sense::click_and_drag());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
                if resp.clicked() {
                    self.scroll_target += dir * region.width() * 0.5;
                }
                if resp.is_pointer_button_down_on() {
                    let next = (self.scroll_target + dir * speed * dt).clamp(0.0, max_scroll);
                    if self.scroll_target != next {
                        self.scroll_target = next;
                        ctx.request_repaint();
                    }
                }
                let bg = if resp.hovered() {
                    theme.tab_bg_hover
                } else {
                    theme.tab_bg
                };
                draw_icon_button(ui.painter(), r, glyph, &g.title_font, bg, theme.text_muted);
                if resp.has_focus() {
                    draw_focus_ring(ui.painter(), r, theme.focus_ring);
                }
            }
        }
        // Автоскролл у краёв при перетаскивании.
        if let Some(d) = self.drag
            && d.active
            && primary_release.is_none()
            && ui.input(|input| input.pointer.primary_down())
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let left_t =
                ((region.left() + AUTOSCROLL_EDGE - p.x) / AUTOSCROLL_EDGE).clamp(0.0, 1.0);
            let right_t =
                ((p.x - (region.right() - AUTOSCROLL_EDGE)) / AUTOSCROLL_EDGE).clamp(0.0, 1.0);
            let v = (right_t - left_t) * AUTOSCROLL_SPEED * dt;
            if v != 0.0 && max_scroll > 0.0 {
                // Автоскролл без сглаживания — курсор ведёт напрямую.
                let next = (self.scroll_target + v).clamp(0.0, max_scroll);
                if self.scroll_target != next || self.scroll != next {
                    self.scroll_target = next;
                    self.scroll = next;
                    ctx.request_repaint();
                }
            }
        }
        // «Прокрутить к вкладке». Пока вкладка раскрывается, ленте ещё некуда
        // прокручиваться на полную ширину — просьба живёт до конца анимации.
        if let Some(id) = self.pending_scroll.take()
            && let Some(e) = self.entry(id)
            && !e.f.pinned
        {
            let opening = e.f.anim < 1.0 && !e.f.closing;
            let (x0, x1) = (e.f.x, e.f.x + e.f.width);
            if x0 < self.scroll_target || e.f.width > region.width() {
                self.scroll_target = x0;
            } else if x1 > self.scroll_target + region.width() {
                self.scroll_target = x1 - region.width();
            }
            if opening {
                self.pending_scroll = Some(id);
            }
        }
        self.scroll_target = self.scroll_target.clamp(0.0, max_scroll);
        // Плавный скролл: экспоненциальное сближение; первый кадр — сразу.
        if self.shown_once {
            let k = 1.0 - (-SCROLL_SMOOTHING * dt).exp();
            self.scroll += (self.scroll_target - self.scroll) * k;
            if (self.scroll_target - self.scroll).abs() < 0.5 {
                self.scroll = self.scroll_target;
            } else {
                ctx.request_repaint();
            }
        } else {
            self.scroll = self.scroll_target;
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);

        // (4) Hit-строки: pinned → regular, в порядке отрисовки.
        self.build_hits(&g, region, tabs_bottom, top, cy);

        // (5) Мышь.
        let hover_pos = if self.drag.is_some_and(|d| d.active) || in_preview {
            None
        } else {
            strip.hover_pos()
        };
        let hovered_hit = hover_pos.and_then(|p| self.top_hit_at(p, g.skew));
        let close_hovered =
            hovered_hit.filter(|&i| hover_pos.is_some_and(|p| self.close_hit(i, p)));
        out.hovered = hovered_hit.map(|i| self.hits[i].id);

        let mut want_activate: Option<TabId> = None;
        let mut want_close: [Option<TabId>; 2] = [None, None];
        let mut want_reorder: Option<(TabId, usize)> = None;
        let add_on_dbl = self.config.show_add_button || self.config.add_on_double_click;

        if strip.clicked()
            && let Some(p) = strip.interact_pointer_pos()
            && let Some(i) = self.top_hit_at(p, g.skew)
        {
            // Палец не наводится: крестик, которого не было видно, он нажать не
            // мог — такое касание выбирает вкладку.
            let seen = !self.config.close_on_hover_only
                || self.active == Some(self.hits[i].id)
                || !ui.input(|i| {
                    let touch = |e: &egui::Event| matches!(e, egui::Event::Touch { .. });
                    i.any_touches() || i.events.iter().any(touch)
                });
            if seen && self.close_hit(i, p) {
                want_close[0] = Some(self.hits[i].id);
            } else {
                want_activate = Some(self.hits[i].id);
            }
        }
        if strip.double_clicked()
            && let Some(p) = strip.interact_pointer_pos()
        {
            match self.top_hit_at(p, g.skew) {
                Some(i) if !self.close_hit(i, p) => {
                    out.push(TabAction::DoubleClicked(self.hits[i].id));
                }
                Some(_) => {}
                None => {
                    if add_on_dbl {
                        out.push(TabAction::AddRequested);
                    }
                }
            }
        }
        self.open_context_menu = false;
        if strip.secondary_clicked()
            && let Some(p) = strip.interact_pointer_pos()
            && let Some(i) = self.top_hit_at(p, g.skew)
        {
            let id = self.hits[i].id;
            self.context_tab = Some(id);
            self.open_context_menu = true;
            out.context_menu = Some(id);
        }
        if self.config.middle_click_close
            && strip.clicked_by(PointerButton::Middle)
            && let Some(p) = strip.interact_pointer_pos()
            && let Some(i) = self.top_hit_at(p, g.skew)
            && self.entries[self.hits[i].idx].f.parts.close
        {
            want_close[0] = Some(self.hits[i].id);
        }

        // Drag-reorder: один Response на ленту — drag продолжается, даже
        // если курсор ушёл за её пределы, и заканчивается отпусканием где
        // угодно. Вкладка едет за курсором, соседи плавно расступаются;
        // `Reordered` — один раз, при отпускании.
        if drag_enabled
            && alive
            && self.drag.is_none()
            && strip.drag_started_by(PointerButton::Primary)
            && ctx.dragged_id() == Some(strip.id)
            && let Some(o) = ui.input(|input| input.pointer.press_origin())
            && let Some(i) = self.top_hit_at(o, g.skew)
            && !self.hits[i].pinned
            && !self.close_hit(i, o)
        {
            self.drag_gen = self.drag_gen.wrapping_add(1);
            self.drag = Some(Drag {
                id: self.hits[i].id,
                origin_x: o.x,
                scroll: self.scroll,
                active: false,
            });
        }
        if let Some(mut drag) = self.drag {
            let released = primary_release.is_some();
            let position =
                primary_release.or_else(|| ui.input(|input| input.pointer.interact_pos()));
            if !released && (!ui.input(|input| input.pointer.primary_down()) || position.is_none())
            {
                if ctx.dragged_id() == Some(strip.id) {
                    ctx.stop_dragging();
                }
                self.cancel_drag();
            } else {
                if let Some(position) = position
                    && (position.x - drag.origin_x).abs() > g.drag_threshold
                {
                    drag.active = true;
                }
                if drag.active
                    && let Some(position) = position
                {
                    let slot = self.apply_live_drag(
                        &ctx,
                        base_id,
                        drag,
                        // Захват — в координатах содержимого: автоскролл не
                        // уводит вкладку от курсора.
                        position.x - drag.origin_x + self.scroll - drag.scroll,
                        region,
                        g.overlap,
                    );
                    if released {
                        want_reorder = Some((drag.id, slot));
                    }
                    // animate_* запрашивают кадры до затухания; новый input
                    // будит host сам. Неподвижный held drag не имеет таймера.
                }
                self.drag = (!released).then_some(drag);
                out.dragging = self.drag.filter(|drag| drag.active).map(|drag| drag.id);
            }
        }

        // (6) Клавиатура.
        let focused = !in_preview && strip.has_focus();
        out.focused = focused;
        let kb =
            focused || (!in_preview && self.config.keyboard_shortcuts && !ctx.text_edit_focused());
        if kb
            && owns_shortcuts
            && ui.is_enabled()
            && ui.input(|i| i.raw.focused)
            && ctx.memory(|m| m.is_above_modal_layer(ui.layer_id()))
        {
            // Shift+F10 / клавиша меню — меню активной вкладки у неё самой.
            if focused
                && out.context_menu.is_none()
                && let Some(id) = self.active
                && self.entry(id).is_some_and(|e| !e.f.closing)
                && ui.input_mut(|i| {
                    i.consume_key(Modifiers::SHIFT, Key::F10)
                        || i.consume_key(Modifiers::NONE, Key::Menu)
                })
            {
                // Вкладка прокручена за край — меню у начала ленты, а сама она
                // возвращается на вид.
                let rect = self
                    .hits
                    .iter()
                    .find(|h| h.id == id)
                    .map(|h| self.seen_rect(h))
                    .filter(|r| r.is_positive())
                    .unwrap_or(region);
                self.pending_scroll = Some(id);
                let to_global = ctx
                    .layer_transform_to_global(ui.layer_id())
                    .unwrap_or_default();
                out.context_menu = Some(id);
                out.menu_anchor = Some(to_global * rect);
                self.context_tab = Some(id);
                self.open_context_menu = true;
            }
            self.handle_keys(ui, focused, &mut out, &mut want_activate, &mut want_close);
        }

        // Активация долгим наведением.
        if let Some(secs) = self.config.hover_activate_secs.filter(|s| s.is_finite())
            && !in_preview
        {
            let target = out
                .hovered
                .filter(|&h| self.active != Some(h) && self.drag.is_none())
                .filter(|_| !ui.input(|i| i.pointer.any_down()));
            match (target, self.hover_since) {
                (Some(t), Some((h, since))) if h == t => {
                    let left = secs.max(0.0) - (now - since) as f32;
                    if left <= 0.0 {
                        want_activate = Some(t);
                        self.hover_since = None;
                    } else {
                        ctx.request_repaint_after_secs(left);
                    }
                }
                (Some(t), _) => {
                    self.hover_since = Some((t, now));
                    ctx.request_repaint_after_secs(secs.max(0.0));
                }
                (None, _) => self.hover_since = None,
            }
        }

        // Превью: какая вкладка и показывать ли (рисует `preview_ui`).
        self.decide_preview(ui, &strip, hovered_hit, in_preview, strip_rect, &mut out);

        // (7) Отрисовка.
        let vis_hover = if self.drag.is_some_and(|d| d.active) {
            None
        } else {
            hovered_hit
        };
        let pulsing = if g.segmented {
            self.paint_segmented(ui, &g, &theme, strip_rect, cy, vis_hover, out.focused)
        } else {
            self.paint(
                ui,
                &g,
                &theme,
                strip_rect,
                tabs_bottom,
                cy,
                vis_hover,
                close_hovered,
                pinned_right,
                out.focused,
            )
        };
        if pulsing {
            ctx.request_repaint_after_secs(1.0 / 30.0);
        }

        // Кнопки справа.
        let mut right_x = strip_rect.right();
        if self.config.show_add_button {
            let r = Rect::from_min_max(
                Pos2::new(right_x - btn_size - 4.0, top + 2.0),
                Pos2::new(right_x - 4.0, top + 2.0 + btn_size),
            );
            let resp = ui.interact(r, base_id.with("add"), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &self.config.add_label));
            let bg = if resp.hovered() {
                theme.tab_bg_hover
            } else {
                theme.tab_bg
            };
            draw_icon_button(ui.painter(), r, "+", &g.title_font, bg, theme.text_muted);
            if resp.has_focus() {
                draw_focus_ring(ui.painter(), r, theme.focus_ring);
            }
            if resp.clicked() {
                out.push(TabAction::AddRequested);
            }
            resp.on_hover_text(self.config.add_label.as_str());
            right_x -= btn_w;
        }
        if show_dropdown {
            let r = Rect::from_min_max(
                Pos2::new(right_x - btn_size - 4.0, top + 2.0),
                Pos2::new(right_x - 4.0, top + 2.0 + btn_size),
            );
            let scrolled_id = base_id.with("overflow_scrolled");
            let mut refocus = false;
            let resp = ui.interact(r, base_id.with("overflow"), Sense::click());
            resp.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, &self.config.overflow_label)
            });
            let bg = if resp.hovered() {
                theme.tab_bg_hover
            } else {
                theme.tab_bg
            };
            let icon_font = egui::FontId::new(g.title_font.size, egui_icons::Icon::family());
            draw_icon_button(
                ui.painter(),
                r,
                egui_icons::icons::ICON_ARROW_DROP_DOWN.codepoint,
                &icon_font,
                bg,
                theme.text_muted,
            );
            if resp.has_focus() {
                draw_focus_ring(ui.painter(), r, theme.focus_ring);
            }
            // Все вкладки в визуальном порядке; скрытые (целиком или
            // частично за краем) — курсивом.
            egui::Popup::menu(&resp)
                .align(egui::RectAlign::BOTTOM_END)
                .show(|ui| {
                    ui.set_min_width(180.0);
                    // Много вкладок: список не длиннее 60 % окна, дальше —
                    // вертикальная прокрутка (колесо, полоса, стрелки).
                    let max_h = (ctx.content_rect().height() * 0.6).max(120.0);
                    // К активной пункт прокручивается один раз при открытии,
                    // иначе колесо боролось бы с принудительной прокруткой.
                    let first = !ctx
                        .data(|d| d.get_temp::<bool>(scrolled_id))
                        .unwrap_or(false);
                    ctx.data_mut(|d| d.insert_temp(scrolled_id, true));
                    // Постоянная узкая полоса, а не плавающая: её видно сразу.
                    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .auto_shrink([true, true])
                        .show(ui, |ui| {
                            for e in self.visual_entries().filter(|e| !e.f.closing) {
                                let id = e.id;
                                let mut text = egui::RichText::new(e.item.title());
                                if !e.f.visible {
                                    text = text.italics();
                                }
                                let is_active = self.active == Some(id);
                                let item = ui.selectable_label(is_active, text);
                                if first && is_active {
                                    item.scroll_to_me(Some(egui::Align::Center));
                                }
                                if item.clicked() {
                                    want_activate = Some(id);
                                    // Выбор с клавиатуры возвращает фокус ленте.
                                    refocus = !ui.input(|i| i.pointer.any_released());
                                    ui.close();
                                }
                            }
                        });
                });
            self.focus_pending |= refocus;
            if !egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&resp)) {
                ctx.data_mut(|d| d.remove_temp::<bool>(scrolled_id));
                resp.on_hover_text(self.config.overflow_label.as_str());
            }
        }

        // (8) Hover-виджеты вкладок: tooltip верхней + AccessKit. Пока
        // видно превью, текстовая подсказка не показывается.
        let preview_on = out.preview.is_some();
        // «Нажатие» экранного диктора: у вкладок `Sense::hover()` (клики
        // ведёт лента), поэтому действие объявляем и разбираем сами.
        let ak_enabled =
            !in_preview && ui.is_enabled() && ctx.memory(|m| m.is_above_modal_layer(ui.layer_id()));
        let ak_click = |id: egui::Id| {
            use egui::accesskit::Action;
            if !ak_enabled {
                return false;
            }
            ctx.accesskit_node_builder(id, |n| n.add_action(Action::Click));
            ui.input(|i| i.has_accesskit_action_request(id, Action::Click))
        };
        for (i, h) in self.hits.iter().enumerate() {
            let e = &self.entries[h.idx];
            let r = self.seen_rect(h);
            if !r.is_positive() || h.inert {
                continue;
            }
            let resp = ui.interact(r, base_id.with(("tab", h.id)), Sense::hover());
            let is_active = self.active == Some(h.id);
            resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_active, e.item.title()));
            // Точная роль для экранных дикторов: вкладка + «выбрана».
            ctx.accesskit_node_builder(resp.id, |n| {
                n.set_role(egui::accesskit::Role::Tab);
                n.set_selected(is_active);
                n.set_size_of_set(self.entries.len());
                if let Some(at) = self.visual_entries().position(|e| e.id == h.id) {
                    n.set_position_in_set(at + 1);
                }
            });
            // Фокус держит лента, а текущей для диктора объявлена вкладка.
            if is_active {
                ctx.accesskit_node_builder(strip.id, |n| {
                    n.set_active_descendant(resp.id.accesskit_id());
                });
            }
            if ak_click(resp.id) {
                want_activate = Some(h.id);
            }
            if hovered_hit == Some(i)
                && !preview_on
                && let Some(tt) = e.item.tooltip()
            {
                resp.on_hover_text(tt);
            }
            if let Some(cr) = h.close_rect {
                let cresp = ui.interact(cr, base_id.with(("close", h.id)), Sense::hover());
                cresp.widget_info(|| {
                    WidgetInfo::labeled(Role::Button, true, &self.config.close_label)
                });
                if ak_click(cresp.id) {
                    want_close[0] = Some(h.id);
                }
            }
        }

        // (9) Применяем действия: reorder → activate → close.
        if let Some((id, k)) = want_reorder
            && self.move_regular_to_slot(id, k)
        {
            out.push(TabAction::Reordered(id));
        }
        if let Some(id) = want_activate {
            self.activate(id, &mut out);
        }
        for id in want_close.into_iter().flatten() {
            self.request_close(id, &mut out);
        }

        if self.active != prev_active {
            out.deactivated = prev_active;
        }
        if !out.actions().is_empty() {
            ctx.request_repaint();
        }
        self.shown_once = true;
        out
    }

    /// [`Self::show`] + встроенное контекстное меню вкладки.
    ///
    /// Меню открывается правым кликом по вкладке у курсора, а на ленте в
    /// фокусе — Shift+F10 или клавишей меню (активная вкладка, под ней):
    /// тогда фокус переходит на первый включённый пункт (дальше ↑ / ↓), а
    /// Esc возвращает его ленте;
    /// `add_contents(ui, info)` рисует пункты и возвращает значение
    /// (например, команду), которое отдаётся вторым элементом, пока меню
    /// открыто. Закрывается кликом по пункту / мимо, Esc или исчезновением
    /// вкладки. Мутировать `TabControl` внутри замыкания нельзя — верните
    /// команду и примените её после (например, [`Self::close_others`]).
    ///
    /// Замыканию передаётся `Copy`-снимок [`TabMenuInfo`] (id, позиция,
    /// сколько вкладок закроют «закрыть другие» / «закрыть справа»): он
    /// считается только пока меню открыто, без аллокаций, и позволяет
    /// выключить пункт при нуле.
    pub fn show_with_context_menu<R>(
        &mut self,
        ui: &mut Ui,
        add_contents: impl FnOnce(&mut Ui, TabMenuInfo) -> R,
    ) -> (TabResponse, Option<R>) {
        self.show_with_context_menu_and_owner(ui, true, add_contents)
    }

    /// [`Self::show_with_context_menu`] с явным владельцем клавиш — как
    /// [`Self::show_with_shortcut_owner`]: `false` запрещает клавиатурные
    /// действия этой ленты (контейнер передаёт ввод другой группе).
    pub fn show_with_context_menu_and_owner<R>(
        &mut self,
        ui: &mut Ui,
        owns_shortcuts: bool,
        add_contents: impl FnOnce(&mut Ui, TabMenuInfo) -> R,
    ) -> (TabResponse, Option<R>) {
        use egui::{Popup, PopupAnchor, PopupKind, SetOpenCommand};
        let resp = self.show_with_shortcut_owner(ui, owns_shortcuts);
        let popup_id = self.base_id.with("context_menu");
        if let Some(id) = resp.context_menu {
            self.menu_tab = Some(id);
            self.menu_anchor = resp.menu_anchor;
        }
        // Снимок считается только при открытом меню (иначе — выход выше).
        let Some(info) = self.menu_tab.and_then(|t| self.menu_info(t)) else {
            self.menu_tab = None;
            Popup::close_id(ui.ctx(), popup_id);
            return (resp, None);
        };
        let mut popup = Popup::new(
            popup_id,
            ui.ctx().clone(),
            self.menu_anchor
                .map_or(PopupAnchor::PointerFixed, PopupAnchor::ParentRect),
            ui.layer_id(),
        )
        .kind(PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .open_memory(resp.context_menu.map(|_| SetOpenCommand::Bool(true)));
        // Меню с клавиатуры: фокус — на первый пункт, по Esc — обратно.
        let owner = self.strip_id().filter(|_| self.menu_anchor.is_some());
        if let Some(owner) = owner {
            popup = crate::menu_focus::enter(popup, owner, resp.context_menu.is_some());
        }
        let shown = popup.show(|ui| add_contents(ui, info));
        if let Some(owner) = owner {
            crate::menu_focus::leave(ui.ctx(), popup_id, owner);
        }
        if shown.is_none() {
            self.menu_tab = None;
        }
        (resp, shown.map(|r| r.inner))
    }

    // ─── Кадр: данные и раскладка ─────────────────────────────────────

    /// Обновить данные кадра: pinned / бейдж / слоты и перемерить вкладки
    /// с изменившейся подписью (или все — при смене конфигурации).
    fn refresh_frame(&mut self, ui: &Ui, g: &Geo) {
        let painter = ui.painter();
        // Внешние факторы ширины: масштаб и метрики шрифта (эталонная
        // ширина `M` меняется при смене `FontDefinitions`).
        let probe_w = painter.fonts_mut(|f| f.glyph_width(&g.title_font, 'M'));
        let wsig = g.width_signature(&[
            ui.pixels_per_point().to_bits(),
            probe_w.to_bits(),
            u32::from(self.config.closable),
        ]);
        let fonts_changed = painter.fonts_mut(|fonts| {
            let definitions = fonts.definitions();
            let unchanged = self.font_definitions.as_ref().is_some_and(|previous| {
                previous.families == definitions.families
                    && previous.font_data.len() == definitions.font_data.len()
                    && previous
                        .font_data
                        .iter()
                        .zip(&definitions.font_data)
                        .all(|((ak, av), (bk, bv))| ak == bk && std::sync::Arc::ptr_eq(av, bv))
            });
            if !unchanged {
                self.font_definitions = Some(definitions.clone());
            }
            !unchanged
        });
        let force = fonts_changed || wsig != self.width_sig;
        if force {
            self.width_sig = wsig;
            self.title_dy = ink_center_y(&plain_galley(painter, "Xg", &g.title_font));
        }
        let closable = self.config.closable;
        for e in &mut self.entries {
            let item = &e.item;
            let pinned = e.pinned_override.unwrap_or_else(|| item.is_pinned());
            // Бейдж — один вызов за кадр; у pinned он не рисуется.
            let badge = if pinned { None } else { item.badge() };
            let status = item.status();
            let close = closable && !g.segmented && !pinned && item.is_closable();
            // Dirty с крестиком рисуется только в слоте крестика — второй
            // точки слева нет.
            let dot =
                g.show_dot && status != TabStatus::None && !(status == TabStatus::Dirty && close);
            let title = item.title();
            let icon = item.icon().filter(|s| !s.is_empty());
            // Глиф pinned: иконка или первая буква заголовка (срез, без
            // аллокации).
            let glyph = if pinned {
                icon.or_else(|| title.chars().next().map(|c| &title[..c.len_utf8()]))
            } else {
                icon
            };
            let sig = content_signature(
                title,
                glyph,
                badge.as_ref().map(|b| b.text.as_str()),
                dot,
                pinned,
                close,
            );
            if force || e.f.sig != Some(sig) {
                let icon_w = glyph.map(|s| plain_galley(painter, s, &g.title_font).size().x);
                let badge_w = badge
                    .as_ref()
                    .map(|b| plain_galley(painter, &b.text, &g.badge_font).size().x);
                let parts = Parts {
                    dot,
                    icon_w,
                    badge_w,
                    close,
                };
                if pinned {
                    e.f.title_w = 0.0;
                    e.f.width = pinned_width(g, &parts);
                } else {
                    let tw = title_galley(painter, title, &g.title_font, f32::INFINITY)
                        .size()
                        .x;
                    e.f.title_w = tw;
                    e.f.width = natural_width(g, &parts, tw);
                }
                e.f.parts = parts;
                e.f.sig = Some(sig);
            }
            e.f.pinned = pinned;
            e.f.badge = badge;
            e.f.visible = false;
        }
    }

    /// Анимации появления / закрытия: обновить `anim`; закрывающиеся,
    /// дошедшие до нуля, удалить с событиями.
    fn update_open_close(&mut self, ctx: &egui::Context, base_id: Id, out: &mut TabResponse) {
        let secs = |v: f32, d: f32| clamp_or(v, 0.0, 5.0, d);
        let open_secs = secs(self.config.open_anim_secs, 0.12);
        let close_secs = secs(self.config.close_anim_secs, 0.15);
        let mut finished: [Option<TabId>; 4] = [None; 4];
        let mut n_finished = 0;
        for e in &mut self.entries {
            let id = base_id.with(("open", e.id));
            if e.f.opening {
                // Регистрируем 0 — дальше значение поедет к 1.
                e.f.anim = ctx.animate_bool_with_time(id, false, 0.0);
                e.f.opening = false;
                ctx.request_repaint();
                continue;
            }
            let t = if e.f.closing {
                ctx.animate_bool_with_time(id, false, close_secs)
            } else {
                ctx.animate_bool_with_time(id, true, open_secs)
            };
            e.f.anim = t.clamp(0.0, 1.0);
            if e.f.closing && e.f.anim <= 1e-3 && n_finished < finished.len() {
                finished[n_finished] = Some(e.id);
                n_finished += 1;
            }
        }
        for id in finished.into_iter().flatten() {
            self.finish_close(id, out);
        }
    }

    /// Смещения обычных вкладок (без скролла); возвращает их общую ширину
    /// с учётом перекрытия.
    fn layout_regular(&mut self, g: &Geo) -> f32 {
        let mut off = 0.0;
        let mut total = 0.0;
        for e in self.entries.iter_mut().filter(|e| !e.f.pinned) {
            e.f.x = off;
            let w = e.f.eff_width();
            total = off + w;
            off += (w - g.overlap * e.f.anim).max(0.0);
        }
        total
    }

    fn build_hits(&mut self, g: &Geo, region: Rect, tabs_bottom: f32, top: f32, cy: f32) {
        self.hits.clear();
        let badge_h = badge_height(g);
        // Перетаскиваемая рисуется под курсором, даже если её место ушло за
        // край, а соседи съезжают на её ширину — их готовим заранее.
        let dragged = self.drag.filter(|d| d.active).map(|d| d.id);
        let reach = dragged
            .and_then(|id| self.entry(id))
            .map_or(0.0, |e| e.f.eff_width());
        for (idx, e) in self.entries.iter_mut().enumerate() {
            if !e.f.pinned {
                continue;
            }
            let (l, r) = (e.f.x, e.f.x + e.f.eff_width());
            e.f.visible = self
                .pinned_clip
                .is_none_or(|c| l >= c.left() - 0.5 && r <= c.right() + 0.5);
            if self
                .pinned_clip
                .is_some_and(|c| r <= c.left() || l >= c.right())
            {
                continue;
            }
            self.hits.push(HitRow {
                id: e.id,
                idx,
                rect: Rect::from_min_max(
                    Pos2::new(e.f.x, top),
                    Pos2::new(e.f.x + e.f.eff_width(), tabs_bottom),
                ),
                close_rect: None,
                pinned: true,
                inert: e.f.closing,
                dx: 0.0,
            });
        }
        for (idx, e) in self.entries.iter_mut().enumerate() {
            if e.f.pinned {
                continue;
            }
            let left = region.left() + e.f.x - self.scroll;
            let rect = Rect::from_min_max(
                Pos2::new(left, top),
                Pos2::new(left + e.f.eff_width(), tabs_bottom),
            );
            if dragged != Some(e.id)
                && (rect.right() + reach <= region.left() || rect.left() - reach >= region.right())
            {
                continue;
            }
            e.f.visible =
                rect.left() >= region.left() - 0.5 && rect.right() <= region.right() + 0.5;
            let close_rect = (e.f.anim >= 1.0)
                .then(|| tab_layout(g, left, cy, e.f.width, &e.f.parts, badge_h).close_c)
                .flatten()
                .filter(|&c| region.contains(c))
                .map(|c| close_hit_rect(g, c).intersect(region));
            self.hits.push(HitRow {
                id: e.id,
                idx,
                rect,
                close_rect,
                pinned: false,
                inert: e.f.closing,
                dx: 0.0,
            });
        }
    }

    /// Верхняя по z-порядку вкладка под точкой: сначала активная, затем
    /// обход в обратном порядке отрисовки. Обычные вкладки учитываются
    /// только внутри своей области (не под pinned и кнопками);
    /// закрывающиеся — никогда.
    fn top_hit_at(&self, p: Pos2, skew: f32) -> Option<usize> {
        let hit = |h: &HitRow| {
            let clip = if h.pinned {
                self.pinned_clip
            } else {
                Some(self.region)
            };
            !h.inert && clip.is_none_or(|c| c.contains(p)) && point_in_trapezoid(p, h.rect, skew)
        };
        if let Some(a) = self.active
            && let Some(i) = self.hits.iter().position(|h| h.id == a)
            && hit(&self.hits[i])
        {
            return Some(i);
        }
        self.hits.iter().rposition(hit)
    }

    /// Часть вкладки, не закрытая краем ленты и кнопками.
    fn seen_rect(&self, h: &HitRow) -> Rect {
        if h.pinned {
            self.pinned_clip.map_or(h.rect, |c| h.rect.intersect(c))
        } else {
            h.rect.intersect(self.region)
        }
    }

    fn close_hit(&self, i: usize, p: Pos2) -> bool {
        self.hits[i].close_rect.is_some_and(|r| r.contains(p))
    }

    /// Живой drag: смещение отрисовки перетаскиваемой (за курсором, в
    /// пределах области) и анимированный «разъезд» соседей. Возвращает
    /// слот вставки `k` — число прочих обычных вкладок левее центра
    /// перетаскиваемой.
    fn apply_live_drag(
        &mut self,
        ctx: &egui::Context,
        base_id: Id,
        d: Drag,
        raw_dx: f32,
        region: Rect,
        overlap: f32,
    ) -> usize {
        let Some(de) = self.entries.iter().find(|e| e.id == d.id) else {
            return 0;
        };
        let (w, base_left) = (de.f.eff_width(), region.left() + de.f.x - self.scroll);
        let min_dx = region.left() - base_left;
        let max_dx = (region.right() - w - base_left).max(min_dx);
        let dx = raw_dx.clamp(min_dx, max_dx);
        // Место — по курсору, а не по прижатому к краю рисунку: иначе в
        // переполненной ленте центр совпал бы с центром последней вкладки и
        // встать за ней было бы нельзя.
        let center = base_left + raw_dx + w * 0.5;
        let overlap = overlap.clamp(0.0, w * 0.5);
        let step = (w - overlap).max(0.0);

        // Слот `k`: сколько прочих обычных левее центра перетаскиваемой;
        // `rank0` — её исходный ранг среди обычных.
        let mut k = 0;
        let mut rank0 = 0;
        let mut before = true;
        for e in self.entries.iter().filter(|e| !e.f.pinned) {
            if e.id == d.id {
                before = false;
                continue;
            }
            rank0 += usize::from(before);
            let c = region.left() + e.f.x - self.scroll + e.f.eff_width() * 0.5;
            k += usize::from(c < center);
        }
        // Смещения: обычные hit-строки идут в порядке `entries`, поэтому
        // индекс среди прочих обычных считается одним проходом. Сдвиг
        // `([oi >= k] − [oi >= rank0]) · шаг` — соседи расступаются.
        let gen_ = self.drag_gen;
        let mut hit_i = 0;
        let mut oi = 0usize;
        for (idx, e) in self.entries.iter().enumerate() {
            if e.f.pinned || e.id == d.id {
                continue;
            }
            while hit_i < self.hits.len() && (self.hits[hit_i].pinned || self.hits[hit_i].idx < idx)
            {
                hit_i += 1;
            }
            if let Some(h) = self.hits.get_mut(hit_i).filter(|h| h.idx == idx) {
                let shift = f32::from(u8::from(oi >= k)) - f32::from(u8::from(oi >= rank0));
                h.dx = ctx.animate_value_with_time(
                    base_id.with(("slide", h.id, gen_)),
                    shift * step,
                    SLIDE_ANIM_SECS,
                );
            }
            oi += 1;
        }
        if let Some(h) = self.hits.iter_mut().find(|h| h.id == d.id) {
            h.dx = dx;
        }
        k
    }

    /// Поставить обычную вкладку `id` перед `k`-й из прочих обычных (или
    /// после последней). `true`, если визуальный порядок изменился.
    fn move_regular_to_slot(&mut self, id: TabId, k: usize) -> bool {
        let Some(from) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        if entry_pinned(&self.entries[from]) {
            return false;
        }
        let rank = self.entries[..from]
            .iter()
            .filter(|e| !entry_pinned(e))
            .count();
        if rank == k {
            return false;
        }
        let e = self.entries.remove(from);
        let mut seen = 0;
        let mut insert_at = self.entries.len();
        let mut last_regular_end = None;
        for (i, x) in self.entries.iter().enumerate() {
            if entry_pinned(x) {
                continue;
            }
            if seen == k {
                insert_at = i;
                break;
            }
            seen += 1;
            last_regular_end = Some(i + 1);
        }
        if seen < k || insert_at == self.entries.len() {
            insert_at = last_regular_end.unwrap_or(self.entries.len());
        }
        self.entries.insert(insert_at, e);
        true
    }

    // ─── Действия ─────────────────────────────────────────────────────

    /// Клавиатура. `focused` — фокус на самой ленте: только тогда
    /// работают ←/→ и Home/End (без модификаторов они нужны другим
    /// виджетам).
    fn handle_keys(
        &mut self,
        ui: &mut Ui,
        focused: bool,
        out: &mut TabResponse,
        want_activate: &mut Option<TabId>,
        want_close: &mut [Option<TabId>; 2],
    ) {
        const DIGITS: [Key; 9] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        let digit_shortcuts = self.config.digit_shortcuts;
        let (prev_mru, next_mru, prev_vis, next_vis, close, new_tab, digit) = ui.input_mut(|i| {
            // Сначала более специфичное сочетание: `consume_key` игнорирует
            // лишний Shift.
            let prev_mru = i.consume_key(ctrl_shift, Key::Tab);
            // Цифры и Ctrl+W/T — только с точными модификаторами: иначе лента
            // съедала бы Ctrl+Alt+цифра / Ctrl+Shift+цифра (слоты закладок).
            let digit = if digit_shortcuts {
                DIGITS.iter().position(|&k| {
                    egui_mods_core::input::consume_digit_exact(i, Modifiers::COMMAND, k)
                })
            } else {
                None
            };
            (
                prev_mru,
                i.consume_key(Modifiers::CTRL, Key::Tab),
                i.consume_key(Modifiers::CTRL, Key::PageUp),
                i.consume_key(Modifiers::CTRL, Key::PageDown),
                egui_mods_core::input::consume_key_exact(i, Modifiers::COMMAND, Key::W),
                egui_mods_core::input::consume_key_exact(i, Modifiers::COMMAND, Key::T),
                digit,
            )
        });
        if focused {
            let (left, right, home, end) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowLeft),
                    i.consume_key(Modifiers::NONE, Key::ArrowRight),
                    i.consume_key(Modifiers::NONE, Key::Home),
                    i.consume_key(Modifiers::NONE, Key::End),
                )
            });
            let target = if left || right {
                self.visual_step(if right { 1 } else { -1 })
            } else if home {
                self.visual_order().next()
            } else if end {
                self.visual_order().last()
            } else {
                None
            };
            if let Some(id) = target {
                *want_activate = Some(id);
            }
        }
        if next_mru || prev_mru {
            self.cycle_mru(if next_mru { 1 } else { -1 }, out);
        }
        if (prev_vis || next_vis)
            && let Some(id) = self.visual_step(if next_vis { 1 } else { -1 })
        {
            *want_activate = Some(id);
        }
        // Ctrl+1…8 — n-я по визуальному порядку, Ctrl+9 — последняя.
        if let Some(d) = digit {
            let target = if d == 8 {
                self.visual_order().last()
            } else {
                self.visual_order().nth(d)
            };
            if let Some(id) = target {
                *want_activate = Some(id);
            }
        }
        if close
            && let Some(a) = self.active
            && self.entry(a).is_some_and(|e| e.f.parts.close)
        {
            want_close[1] = Some(a);
        }
        if new_tab {
            out.push(TabAction::AddRequested);
        }
    }

    fn activate(&mut self, id: TabId, out: &mut TabResponse) {
        if self.entry(id).is_none_or(|e| e.f.closing) {
            return;
        }
        self.mru_cycle = None;
        self.touch_mru(id);
        self.pending_scroll = Some(id);
        if self.active != Some(id) {
            self.active = Some(id);
            out.push(TabAction::Activated(id));
        }
    }

    /// Запрос закрытия из UI: `defer_close` → событие, иначе — закрыть сразу
    /// (или с анимацией).
    fn request_close(&mut self, id: TabId, out: &mut TabResponse) {
        let Some(e) = self.entries.iter().find(|e| e.id == id) else {
            return;
        };
        if e.f.closing {
            return;
        }
        if self.config.defer_close {
            out.push(TabAction::CloseRequested(id));
        } else {
            self.close_now(id, out);
        }
    }

    /// Закрыть: с `animate_close` — запустить анимацию (события — по её
    /// окончании), иначе удалить сразу.
    fn close_now(&mut self, id: TabId, out: &mut TabResponse) {
        if self.config.animate_close {
            if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
                e.f.closing = true;
                if self.drag.is_some_and(|d| d.id == id) {
                    self.drag = None;
                }
            }
        } else {
            self.finish_close(id, out);
        }
    }

    /// Удалить и сообщить: `Closed`, а если закрыта активная — ещё и
    /// `Activated` преемника.
    fn finish_close(&mut self, id: TabId, out: &mut TabResponse) {
        let was_active = self.active == Some(id);
        if self.remove(id).is_some() {
            out.push(TabAction::Closed(id));
            if was_active && let Some(s) = self.active {
                self.pending_scroll = Some(s);
                out.push(TabAction::Activated(s));
            }
        }
    }

    /// Ctrl+Tab (`dir = 1`) / Ctrl+Shift+Tab (`-1`) по MRU. Пока Ctrl
    /// зажат, повторные нажатия идут глубже; MRU фиксируется отпусканием.
    fn cycle_mru(&mut self, dir: i32, out: &mut TabResponse) {
        let n = self.mru.len();
        if n < 2 {
            return;
        }
        let pos = match self.mru_cycle {
            Some(p) => {
                if dir > 0 {
                    (p + 1) % n
                } else {
                    (p + n - 1) % n
                }
            }
            None => {
                if dir > 0 {
                    1
                } else {
                    n - 1
                }
            }
        };
        self.mru_cycle = Some(pos);
        let id = self.mru[pos];
        self.pending_scroll = Some(id);
        if self.active != Some(id) {
            self.active = Some(id);
            out.push(TabAction::Activated(id));
        }
    }

    /// Соседняя по визуальному порядку (по кругу) от активной.
    fn visual_step(&self, dir: i32) -> Option<TabId> {
        let n = self.entries.len();
        if n == 0 {
            return None;
        }
        let cur = self
            .active
            .and_then(|a| self.visual_order().position(|v| v == a));
        let next = match cur {
            Some(i) if dir > 0 => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        };
        self.visual_order().nth(next)
    }

    // ─── Утилиты ──────────────────────────────────────────────────────

    fn entry(&self, id: TabId) -> Option<&Entry<T>> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn touch_mru(&mut self, id: TabId) {
        if let Some(p) = self.mru.iter().position(|&m| m == id) {
            self.mru[..=p].rotate_right(1);
        } else {
            self.mru.insert(0, id);
        }
    }

    /// Преемник активной `id` при её удалении.
    fn successor_of(&self, id: TabId) -> Option<TabId> {
        // Закрывающаяся соседка сейчас исчезнет сама: активировать её нельзя.
        let staying = |e: &&Entry<T>| e.id == id || !e.f.closing;
        let neighbor = || {
            let mut prev = None;
            let mut found = false;
            for v in self.visual_entries().filter(staying).map(|e| e.id) {
                if found {
                    return Some(v);
                }
                if v == id {
                    found = true;
                } else {
                    prev = Some(v);
                }
            }
            prev
        };
        match self.config.close_activation {
            CloseActivation::Mru => self
                .mru
                .iter()
                .copied()
                .find(|&m| m != id && self.entry(m).is_some_and(|e| !e.f.closing))
                .or_else(neighbor),
            CloseActivation::Neighbor => neighbor(),
        }
    }

    /// Можно ли закрыть из UI (крестик, СКМ, Ctrl+W, «закрыть другие»).
    fn ui_closable(&self, e: &Entry<T>) -> bool {
        self.config.closable && !entry_pinned(e) && e.item.is_closable()
    }

    /// Тихо удалить `victims`; если активная была среди них (или её не
    /// было) — активной становится `keep`.
    fn remove_all_keep(&mut self, keep: TabId, victims: &[TabId]) {
        let prev_active = self.active;
        for &v in victims {
            self.remove(v);
        }
        if prev_active.is_none_or(|a| victims.contains(&a)) {
            self.set_active(keep);
        }
    }

    fn order_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        for e in &self.entries {
            e.id.hash(&mut h);
        }
        h.finish()
    }

    // ─── Отрисовка ────────────────────────────────────────────────────

    /// Отрисовка [`crate::TabStyle::Segmented`]: сегменты встык в порядке
    /// хитов (z-порядок не нужен — перекрытия нет), разделители, общая
    /// рамка, кольцо фокуса вокруг активного, полоса-акцент (если включена)
    /// и разделитель по низу ленты. `true` — есть пульсирующие точки.
    fn paint_segmented(
        &mut self,
        ui: &Ui,
        g: &Geo,
        theme: &TabTheme,
        strip_rect: Rect,
        cy: f32,
        hovered_hit: Option<usize>,
        focused: bool,
    ) -> bool {
        let ctx = ui.ctx();
        let base_id = self.base_id;
        let painter = ui.painter_at(strip_rect);
        let region_painter = painter.with_clip_rect(self.region);
        painter.rect_filled(strip_rect, CornerRadius::ZERO, theme.strip_fill());
        let pc = TabPaint {
            g,
            theme,
            gradient: self.config.gradient,
            close_glyph: self.config.close_glyph,
            title_dy: self.title_dy,
            badge_h: badge_height(g),
            cy,
            time: ui.input(|i| i.time),
            pulse: self.config.pulse_status,
        };
        // Внешние углы скруглены только у крайних сегментов ленты.
        let first = self.visual_order().next();
        let last = self.visual_order().last();
        let r = g.top_r.min(g.tab_h * 0.5).round().clamp(0.0, 255.0) as u8;
        let corners = |left: bool, right: bool| CornerRadius {
            nw: if left { r } else { 0 },
            sw: if left { r } else { 0 },
            ne: if right { r } else { 0 },
            se: if right { r } else { 0 },
        };
        let border = Stroke::new(1.0, theme.segment_border);
        let mut pulsing = false;
        // Видимая часть группы и попали ли в неё крайние сегменты.
        let mut group: Option<Rect> = None;
        let (mut has_first, mut has_last) = (false, false);
        for i in 0..self.hits.len() {
            let h = self.hits[i];
            let e = &self.entries[h.idx];
            let is_active = self.active == Some(h.id);
            let hovered = hovered_hit == Some(i);
            let hover_t =
                ctx.animate_bool_with_time(base_id.with(("hover", h.id)), hovered, HOVER_ANIM_SECS);
            let rect = h.rect.translate(Vec2::new(h.dx, 0.0));
            let (is_first, is_last) = (first == Some(h.id), last == Some(h.id));
            let corner = corners(is_first, is_last);
            let fill = if is_active {
                let base = base_tab_color(e, theme);
                if hover_t > 0.0 {
                    lighten(base, 0.06 * hover_t)
                } else {
                    base
                }
            } else {
                crate::paint::lerp_color(theme.segment_bg, theme.segment_bg_hover, hover_t)
            };
            let mut p = if h.pinned {
                self.pinned_clip
                    .map_or_else(|| painter.clone(), |c| painter.with_clip_rect(c))
            } else {
                region_painter.clone()
            };
            if e.f.anim < 1.0 {
                p.multiply_opacity(e.f.anim);
            }
            p.rect_filled(rect, corner, fill);
            if !is_first {
                p.vline(p.round_to_pixel_center(rect.left()), rect.y_range(), border);
            }
            // Содержимое — в естественную ширину, по центру сегмента.
            let full = Rect::from_min_size(rect.min, Vec2::new(e.f.width, rect.height()));
            let slack = if e.f.pinned {
                0.0
            } else {
                (e.f.width - content_width(g, &e.f.parts, e.f.title_w)).max(0.0)
            };
            let vis = TabVis {
                active: is_active,
                hover_t,
                hovered,
                close_hovered: false,
                close_alpha: 0.0,
                seam: false,
            };
            pulsing |= draw_content(&p, &pc, e, full, vis, fill, slack);
            if is_active && focused {
                p.rect_stroke(
                    rect,
                    corner,
                    Stroke::new(1.0, theme.focus_ring),
                    StrokeKind::Inside,
                );
            }
            if is_active && g.underline && g.bar_h > 0.0 {
                let bar = Rect::from_min_max(
                    Pos2::new(rect.left(), rect.bottom()),
                    Pos2::new(rect.right(), rect.bottom() + g.bar_h),
                );
                p.rect_filled(bar, CornerRadius::ZERO, base_tab_color(e, theme));
            }
            let seen = if h.pinned {
                self.pinned_clip.map_or(rect, |c| rect.intersect(c))
            } else {
                rect.intersect(self.region)
            };
            if seen.is_positive() {
                group = Some(group.map_or(seen, |gr| gr.union(seen)));
                has_first |= is_first;
                has_last |= is_last;
            }
        }
        if let Some(gr) = group {
            painter.rect_stroke(gr, corners(has_first, has_last), border, StrokeKind::Inside);
        }
        painter.hline(
            strip_rect.x_range(),
            strip_rect.bottom() - 0.5,
            Stroke::new(1.0, theme.separator),
        );
        pulsing
    }

    /// Нарисовать вкладки, полосы и разделители. `true`, если на экране
    /// пульсирующие точки (нужна периодическая перерисовка).
    fn paint(
        &mut self,
        ui: &Ui,
        g: &Geo,
        theme: &TabTheme,
        strip_rect: Rect,
        tabs_bottom: f32,
        cy: f32,
        hovered_hit: Option<usize>,
        close_hovered: Option<usize>,
        pinned_right: f32,
        focused: bool,
    ) -> bool {
        let ctx = ui.ctx();
        let base_id = self.base_id;
        let painter = ui.painter_at(strip_rect);
        let region_painter = painter.with_clip_rect(self.region);
        let pinned_painter = self
            .pinned_clip
            .map_or_else(|| painter.clone(), |c| painter.with_clip_rect(c));
        // Область обычных вкладок + кромка AA: для целиком видимых вкладок.
        let ppp = ui.pixels_per_point();
        let region_fp = painter.with_clip_rect(clip_with_feather(self.region, g.feather, ppp));
        painter.rect_filled(strip_rect, CornerRadius::ZERO, theme.strip_fill());
        // Горизонталь активной вкладки (привязана к пикселям) — для разрыва
        // разделителя под ней.
        let mut active_x: Option<(f32, f32)> = None;

        let active_i = self
            .active
            .and_then(|a| self.hits.iter().position(|h| h.id == a));
        let drag_i = self
            .drag
            .filter(|d| d.active)
            .and_then(|d| self.hits.iter().position(|h| h.id == d.id));
        let badge_h = badge_height(g);
        let mut pts = std::mem::take(&mut self.pts);
        let mut scratch = std::mem::take(&mut self.pts_scratch);
        let mut band = std::mem::take(&mut self.pts_band);
        let pc = TabPaint {
            g,
            theme,
            gradient: self.config.gradient,
            close_glyph: self.config.close_glyph,
            title_dy: self.title_dy,
            badge_h,
            cy,
            time: ui.input(|i| i.time),
            pulse: self.config.pulse_status,
        };
        let mut pulsing = false;
        // z-порядок: неактивные слева-направо, активная, перетаскиваемая.
        let top1 = active_i.filter(|&a| Some(a) != drag_i);
        let order = (0..self.hits.len())
            .filter(|&i| Some(i) != top1 && Some(i) != drag_i)
            .chain(top1)
            .chain(drag_i);
        for i in order {
            let h = self.hits[i];
            let e = &self.entries[h.idx];
            let is_active = Some(i) == active_i;
            let hovered = hovered_hit == Some(i);
            let c_hov = close_hovered == Some(i);
            let hover_t =
                ctx.animate_bool_with_time(base_id.with(("hover", h.id)), hovered, HOVER_ANIM_SECS);
            let close_target = if !self.config.close_on_hover_only || c_hov {
                1.0
            } else if hovered || is_active {
                CLOSE_DIM_ALPHA
            } else {
                0.0
            };
            let close_alpha = ctx.animate_value_with_time(
                base_id.with(("close_a", h.id)),
                close_target,
                HOVER_ANIM_SECS,
            );
            // Отрисовка — в полную естественную ширину, обрезанная до
            // анимированной; прозрачность — фактор анимации.
            let tab_clip = Rect::from_min_max(
                Pos2::new(h.rect.left() + h.dx, strip_rect.top()),
                Pos2::new(h.rect.right() + h.dx, strip_rect.bottom()),
            );
            // Заливкам клип расширен на кромку AA (иначе правый край и конец
            // диагонали режутся жёстко). Во время анимации открытия/закрытия
            // — без расширения: иначе за анимированной шириной виден кусок
            // настоящей заливки. Обычные вкладки, целиком видимые или
            // сдвинутые перетаскиванием, клипуются областью, расширенной на
            // ту же кромку, — единообразно, без перескока клипа.
            let animating = e.f.anim < 1.0;
            let mut shape_clip = if animating {
                tab_clip
            } else {
                clip_with_feather(tab_clip, g.feather, ppp)
            };
            // Полоса Underline уходит влево по продолжению диагонали.
            if is_active && g.underline && !animating {
                shape_clip.min.x -= g.skew * g.bar_h / g.tab_h.max(1.0);
            }
            let shape_base = if h.pinned {
                &pinned_painter
            } else if !animating && (e.f.visible || h.dx != 0.0) {
                &region_fp
            } else {
                &region_painter
            };
            let content_base = if h.pinned {
                &pinned_painter
            } else {
                &region_painter
            };
            // `p` — заливки, `pt` — содержимое (клип строго по вкладке и
            // области: текст не вылезает).
            let mut p = shape_base.with_clip_rect(shape_clip);
            let mut pt = content_base.with_clip_rect(tab_clip);
            if animating {
                p.multiply_opacity(e.f.anim);
                pt.multiply_opacity(e.f.anim);
            }
            let full = Rect::from_min_size(
                Pos2::new(h.rect.left() + h.dx, h.rect.top()),
                Vec2::new(e.f.width, h.rect.height()),
            );
            // Без полосы-акцента активная дотягивается до низа ленты —
            // «перетекает» в контент поверх разделителя.
            let rect = if is_active && !g.underline {
                Rect::from_min_max(full.min, Pos2::new(full.max.x, strip_rect.bottom()))
            } else {
                full
            };
            // Форма рисуется по физическим пикселям (чёткие вертикали, AA
            // только на скосах); содержимое и раскладка — без привязки.
            let shape = snap_rect(rect, ppp);
            if is_active && !h.pinned {
                active_x = Some((shape.left(), shape.right().min(h.rect.right() + h.dx)));
            } else if is_active {
                active_x = Some((shape.left(), shape.right()));
            }
            let vis = TabVis {
                active: is_active,
                hover_t,
                hovered,
                close_hovered: c_hov,
                close_alpha,
                // Шов — только у вкладки с левым соседом того же рода (не у
                // первой в ленте и не сразу за разделителем pinned | regular).
                // Сосед — по месту на экране: при перетаскивании слева может
                // оказаться начало ленты или раздвинутое место.
                seam: Some(i) != drag_i
                    && self.hits[..i]
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(j, _)| Some(*j) != drag_i)
                        .is_some_and(|(_, l)| {
                            l.pinned == h.pinned
                                && h.rect.left() + h.dx <= l.rect.right() + l.dx + 0.5
                        }),
            };
            // Полоса-акцент под активной: реальная высота `accent_bar_h`,
            // продолжает трапецию (скос слева — на продолжении диагонали).
            // Рисуется ДО трапеции и заходит под её низ на `BAR_TUCK`:
            // AA-кромка низа вкладки смешивается с цветом полосы, а не с
            // фоном ленты. Тень активной не рисуется (см. `draw_tab`).
            if is_active && g.underline && g.bar_h > 0.0 {
                let color = base_tab_color(e, theme)
                    .gamma_multiply(theme.active_accent_alpha.clamp(0.0, 1.0));
                let (bar, tuck) = underline_bar_polys(
                    snap_rect(full, ppp),
                    g.skew,
                    snap_px(g.bar_h, ppp).max(1.0 / ppp),
                    BAR_TUCK,
                    g.bot_r,
                );
                for poly in [bar, tuck] {
                    fill_convex(
                        &p,
                        &poly,
                        &mut scratch,
                        full,
                        color,
                        crate::types::GradientStyle::Flat,
                        0.0,
                        g.feather,
                    );
                }
            }
            pulsing |= draw_tab(
                &p,
                &pt,
                &pc,
                e,
                rect,
                shape,
                vis,
                (&mut pts, &mut scratch, &mut band),
            );
            if is_active && focused {
                // Фокус ленты — рамка 1 px акцента по контуру активной
                // вкладки, на полпикселя вглубь (линия пути центрирована).
                trapezoid_perimeter_into(
                    &mut pts,
                    shape.shrink(0.5),
                    g.skew,
                    g.left_r,
                    g.top_r,
                    g.bot_r,
                );
                pt.add(Shape::closed_line(
                    pts.clone(),
                    Stroke::new(1.0, theme.focus_ring),
                ));
            }
            if Some(i) == drag_i {
                // Перетаскиваемая — с акцентным контуром.
                trapezoid_perimeter_into(
                    &mut pts,
                    snap_rect(full, ppp),
                    g.skew,
                    g.left_r,
                    g.top_r,
                    g.bot_r,
                );
                region_painter.add(Shape::closed_line(
                    pts.clone(),
                    Stroke::new(2.0, theme.accent),
                ));
            }
        }

        // Разделитель групп pinned | regular.
        let has_pinned = self.entries.iter().any(|e| e.f.pinned);
        let has_regular = self.entries.iter().any(|e| !e.f.pinned);
        if has_pinned && has_regular {
            // Только в зазоре между закреплёнными и первой обычной: линия
            // не ложится на заливку вкладок (раньше перечёркивала правый
            // край активной закреплённой).
            let first_left = self
                .hits
                .iter()
                .find(|h| !h.pinned)
                .map(|h| h.rect.left() + h.dx);
            if let Some((x, y0, y1)) = pinned_divider(
                pinned_right,
                self.region.left(),
                first_left,
                g.skew,
                strip_rect.top() + g.pad_top,
                tabs_bottom,
                4.0,
            ) {
                painter.vline(
                    x,
                    y0..=y1,
                    Stroke::new(1.0, theme.text_muted.gamma_multiply(0.5)),
                );
            }
        }

        // Разделитель по низу ленты; под активной — разрыв.
        let sep_y = strip_rect.bottom() - 0.5;
        let stroke = Stroke::new(1.0, theme.separator);
        // Разрыв — ровно по той же (привязанной к пикселям) форме активной.
        let gap = active_i.zip(active_x).map(|(i, (l, r))| {
            if self.hits[i].pinned {
                (l, r)
            } else {
                (l.max(self.region.left()), r.min(self.region.right()))
            }
        });
        match gap {
            Some((l, r)) if r > l => {
                if l > strip_rect.left() {
                    painter.hline(strip_rect.left()..=l, sep_y, stroke);
                }
                if r < strip_rect.right() {
                    painter.hline(r..=strip_rect.right(), sep_y, stroke);
                }
            }
            _ => {
                painter.hline(strip_rect.x_range(), sep_y, stroke);
            }
        }
        self.pts = pts;
        self.pts_scratch = scratch;
        self.pts_band = band;
        pulsing
    }
}

/// Эффективный признак «прикреплена».
fn entry_pinned<T: TabItem>(e: &Entry<T>) -> bool {
    e.pinned_override.unwrap_or_else(|| e.item.is_pinned())
}

/// Высота пилюли бейджа.
fn badge_height(g: &Geo) -> f32 {
    (g.badge_font.size + 5.0).min(g.tab_h - 4.0).max(1.0)
}

/// Базовый цвет вкладки: персональный `tab_color()` или акцент темы.
fn base_tab_color<T: TabItem>(e: &Entry<T>, theme: &TabTheme) -> Color32 {
    e.item.tab_color().unwrap_or(theme.accent)
}

/// Неизменные на кадр параметры отрисовки вкладки.
struct TabPaint<'a> {
    g: &'a Geo,
    theme: &'a TabTheme,
    gradient: crate::types::GradientStyle,
    close_glyph: crate::types::CloseGlyph,
    title_dy: f32,
    badge_h: f32,
    cy: f32,
    /// Время кадра (пульсация точек).
    time: f64,
    pulse: bool,
}

/// Альфа пульсации точки `Warning` / `Error`: 180…255 по `sin(3t)`.
fn pulse_alpha(time: f64) -> f32 {
    let s = (time * 3.0).sin() as f32;
    (180.0 + 75.0 * (0.5 + 0.5 * s)) / 255.0
}

/// Нарисовать одну вкладку. `true` — нарисована пульсирующая точка.
fn draw_tab<T: TabItem>(
    painter: &egui::Painter,
    content: &egui::Painter,
    c: &TabPaint<'_>,
    e: &Entry<T>,
    rect: Rect,
    shape: Rect,
    v: TabVis,
    bufs: (&mut Vec<Pos2>, &mut Vec<Pos2>, &mut Vec<Pos2>),
) -> bool {
    // Контур, буфер AA-меша и буфер полосы-акцента: все переиспользуются.
    let (pts, scratch, band) = bufs;
    let (g, theme) = (c.g, c.theme);
    let base = base_tab_color(e, theme);
    let fill = if g.fill == TabFill::Surface {
        // Нейтральная поверхность; наведение — до половины пути к активной.
        // Активная — ровно `active_bg` без оттенка: иначе она не совпадёт с
        // фоном контента и стык станет виден.
        if v.active {
            theme.active_bg
        } else {
            let surface = lerp_color(theme.inactive_bg, theme.active_bg, v.hover_t * 0.5);
            match e.item.tab_color() {
                Some(c) => lerp_color(surface, c, theme.tint),
                None => surface,
            }
        }
    } else {
        theme.colored_fill(base, v.active, v.hover_t)
    };

    // Тень — сдвинутый на 2 px вниз силуэт той же формы. Под активной
    // вкладкой с полосой снизу или поверхностью её нет: она легла бы тёмным
    // швом между низом вкладки и контентом / полосой.
    let no_shadow = v.active && (g.underline || g.fill == TabFill::Surface);
    if theme.tab_shadow.a() > 0 && !no_shadow {
        trapezoid_perimeter_into(
            pts,
            shape.translate(Vec2::new(0.0, 2.0)),
            g.skew,
            g.left_r,
            g.top_r,
            g.bot_r,
        );
        fill_convex(
            painter,
            pts,
            scratch,
            shape,
            theme.tab_shadow,
            crate::types::GradientStyle::Flat,
            0.0,
            g.feather,
        );
    }
    trapezoid_perimeter_into(pts, shape, g.skew, g.left_r, g.top_r, g.bot_r);
    fill_convex(
        painter,
        pts,
        scratch,
        shape,
        fill,
        c.gradient,
        theme.gradient_lighten,
        g.feather,
    );
    // Линия-акцент внутри формы: срез контура по горизонтали.
    let line_alpha = if v.active {
        theme.active_accent_alpha.clamp(0.0, 1.0)
    } else {
        theme.inactive_accent_alpha.clamp(0.0, 1.0)
    };
    if line_alpha > 0.0 && g.bar_h > 0.0 && matches!(g.accent, AccentLine::Top | AccentLine::Bottom)
    {
        // Высота полосы — целое число физических px (кромка на пикселе).
        let bar = snap_px(g.bar_h, painter.pixels_per_point())
            .max(1.0 / painter.pixels_per_point().max(0.01));
        let (edge, above) = if g.accent == AccentLine::Top {
            (shape.top() + bar, true)
        } else {
            (shape.bottom() - bar, false)
        };
        clip_band_into(pts, band, edge, above);
        if !band.is_empty() {
            fill_convex(
                painter,
                band,
                scratch,
                shape,
                base.gamma_multiply(line_alpha),
                crate::types::GradientStyle::Flat,
                0.0,
                g.feather,
            );
        }
    }
    // Шов между перекрывающимися соседями: линия в 1 px по левой диагонали,
    // тем же AA-кольцом, что и заливки (четырёхугольник, а не штрих).
    if !v.active
        && v.seam
        && theme.seam.a() > 0
        && g.skew > 0.0
        && let (Some(&a), Some(&b)) = (pts.last(), pts.first())
        && (b - a).length() > 1e-3
    {
        let half = (b - a).rot90().normalized() * (0.5 / painter.pixels_per_point().max(0.01));
        let mut quad = [a + half, b + half, b - half, a - half];
        ensure_clockwise(&mut quad);
        fill_convex(
            painter,
            &quad,
            scratch,
            shape,
            theme.seam,
            crate::types::GradientStyle::Flat,
            0.0,
            // Линия в 1 px тоньше широкой кромки: штатное AA egui (1 px).
            1.0,
        );
    }
    draw_content(content, c, e, rect, v, fill, 0.0)
}

/// Содержимое вкладки поверх заливки `fill`: точка, иконка, заголовок,
/// бейдж, крестик. `slack` — лишняя ширина, на которую содержимое
/// смещается к центру (сегменты шире содержимого); у трапеций — 0.
/// `true` — нарисована пульсирующая точка.
fn draw_content<T: TabItem>(
    painter: &egui::Painter,
    c: &TabPaint<'_>,
    e: &Entry<T>,
    rect: Rect,
    v: TabVis,
    fill: Color32,
    slack: f32,
) -> bool {
    let (g, theme) = (c.g, c.theme);
    // Цвет текста: персональный, иначе тема с автоконтрастом.
    let text_color = if let Some(c) = e.item.text_color() {
        c
    } else {
        let pref = if v.active {
            theme.text
        } else {
            theme.text_muted
        };
        if theme.auto_contrast_text {
            readable_on(
                fill,
                pref,
                theme.min_text_contrast,
                theme.text_on_light,
                theme.text_on_dark,
            )
        } else {
            pref
        }
    };

    let f = &e.f;
    let (left, width) = (rect.left() + slack * 0.5, f.width - slack);
    let lay = if f.pinned {
        pinned_layout(g, left, c.cy, width, &f.parts)
    } else {
        tab_layout(g, left, c.cy, width, &f.parts, c.badge_h)
    };
    let status = e.item.status();
    let mut pulsing = false;

    // Точка-статус. Warning / Error пульсируют.
    if let Some(dc) = lay.dot_c {
        let mut dot_color = if let Some(c) = e.item.dot_color() {
            c
        } else {
            status_color(status, theme)
        };
        if c.pulse && matches!(status, TabStatus::Warning | TabStatus::Error) {
            dot_color = dot_color.gamma_multiply(pulse_alpha(c.time));
            pulsing = true;
        }
        painter.circle_filled(dc, g.dot * 0.5, dot_color);
    }

    // Иконка / глиф pinned — центр по `mesh_bounds`.
    if let (Some(ix), Some(iw)) = (lay.icon_x, f.parts.icon_w) {
        let title = e.item.title();
        let glyph = e.item.icon().filter(|s| !s.is_empty()).or_else(|| {
            f.pinned
                .then(|| title.chars().next().map(|ch| &title[..ch.len_utf8()]))
                .flatten()
        });
        if let Some(glyph) = glyph {
            let gal = plain_galley(painter, glyph, &g.title_font);
            galley_centered(
                painter,
                Pos2::new(ix + iw * 0.5, c.cy),
                gal,
                e.item.icon_color().unwrap_or(text_color),
            );
        }
    }

    if !f.pinned {
        // Заголовок: помещается — тот же job, что при измерении (кэш egui);
        // нет — однострочная раскладка с `…`.
        let title = e.item.title();
        if !title.is_empty() && lay.title_max >= 1.0 {
            let fits = f.title_w <= lay.title_max + 0.01;
            let max_w = if fits { f32::INFINITY } else { lay.title_max };
            let gal = title_galley(painter, title, &g.title_font, max_w);
            let pos = Pos2::new(lay.title_x, c.cy - c.title_dy);
            if fits {
                painter.galley(pos, gal, text_color);
            } else {
                let clip = Rect::from_min_max(
                    Pos2::new(lay.title_x, rect.top()),
                    Pos2::new(lay.title_x + lay.title_max, rect.bottom()),
                );
                painter.with_clip_rect(clip).galley(pos, gal, text_color);
            }
        }

        // Бейдж.
        if let (Some(pill), Some(b)) = (lay.badge, f.badge.as_ref()) {
            if b.fill != Color32::TRANSPARENT {
                let r = (pill.height() * 0.5).round().clamp(0.0, 255.0) as u8;
                painter.rect_filled(pill, CornerRadius::same(r), b.fill);
            }
            if !b.text.is_empty() {
                let gal = plain_galley(painter, &b.text, &g.badge_font);
                galley_centered(painter, pill.center(), gal, b.text_color);
            }
        }
    }

    // Слот крестика: всегда красный, hover по крестику — масштаб +20 %.
    // Dirty — точка, превращающаяся в крестик при наведении на вкладку.
    if let Some(cc) = lay.close_c {
        if status == TabStatus::Dirty && !v.hovered {
            painter.circle_filled(cc, g.close_size * 0.35, theme.dot_dirty);
        } else {
            let alpha = if status == TabStatus::Dirty {
                v.close_alpha.max(CLOSE_DIM_ALPHA)
            } else {
                v.close_alpha
            };
            if alpha > 0.01 {
                let size = g.close_size * if v.close_hovered { 1.2 } else { 1.0 };
                let color = if alpha >= 0.999 {
                    theme.close
                } else {
                    theme.close.gamma_multiply(alpha)
                };
                draw_close_glyph(painter, cc, size, c.close_glyph, color);
            }
        }
    }
    pulsing
}

fn status_color(s: TabStatus, theme: &TabTheme) -> Color32 {
    match s {
        TabStatus::Active => theme.dot_active,
        TabStatus::Inactive => theme.dot_inactive,
        TabStatus::Warning => theme.dot_warning,
        TabStatus::Error => theme.dot_error,
        TabStatus::Dirty => theme.dot_dirty,
        TabStatus::None => Color32::TRANSPARENT,
    }
}
