//! Вид `Switcher` (этап 3): плоский список пунктов с полем фильтра.
//!
//! Устройство кадра:
//! 0. сочетание фокуса поля (`focus_shortcut`), затем сочетания клавиш
//!    пунктов (`common::shortcut`) — первыми;
//! 1. клавиши поля (только пока фокус в поле): Up/Down, Ctrl+Home/End,
//!    Enter, Esc забираются из ввода **до** `TextEdit` — иначе поле само
//!    сдвинуло бы текстовый курсор, а Enter снял бы с него фокус; Esc
//!    обрабатывается сразу (очистить запрос или снять фокус);
//! 2. поле (`TextEdit` без рамки egui, рамка и лупа — свои, `paint`);
//! 3. источник (`list::Source`) и результат фильтра — из кэша, если не
//!    сменились запрос, отпечаток `Nav` и показанные «Недавние»
//!    (`list::Cache`; блок «Недавние» — первые записи результата);
//! 4. курсор (`cursor`): при смене запроса — заново, иначе зажимается;
//!    затем клавиши кадра; Enter выбирает пункт под курсором;
//! 5. список — `ScrollArea::show_viewport`: раскладываются и рисуются
//!    только видимые строки; клик по строке выбирает пункт.
//!
//! Цена кадра: строки — только видимые, фильтр — из кэша, `Nav` обходится
//! один раз за рисуемый кадр (`O(пунктов)`; сочетания и выбор берут пункты
//! из того же источника).

mod cursor;
mod filter;
mod list;
mod paint;

use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Arc;

use egui::text_edit::TextEdit;
use egui::{
    Align, Align2, Context, Event, EventFilter, FocusDirection, FontId, Frame, Id, Key,
    KeyboardShortcut, Layout, Margin, Modifiers, Rect, RichText, Role, ScrollArea, Sense,
    TextStyle, Ui, UiBuilder, pos2, style::ScrollAnimation, vec2,
};
use egui_mods_core::sanitize::finite_or;
use egui_mods_core::shortcut::{consume_first, format_shortcut};

use crate::common::NavOutput;
use crate::model::{Nav, NavId};
use crate::state::NavState;
use crate::style::NavStyle;

use list::{Cache, Line, Source};
use paint::Look;

/// Подсказка пустого поля по умолчанию.
const PLACEHOLDER: &str = "Перейти…";
/// Сообщение пустого результата по умолчанию (`{}` — запрос).
const EMPTY_LABEL: &str = "Нет совпадений «{}»";
/// Строка подсказок по умолчанию: только буквы и ASCII (стрелок и тире
/// может не быть в шрифтах egui по умолчанию).
const HINT_LABEL: &str = "Up/Down: выбор   Enter: открыть   Esc: сброс";
/// Подпись сочетания фокуса в строке подсказок по умолчанию.
const FOCUS_HINT: &str = "поиск";
/// Заголовок блока «Недавние» по умолчанию.
const RECENT_LABEL: &str = "Недавние";
/// Размер блока «Недавние» по умолчанию.
const RECENT_LIMIT: usize = 5;
/// Сочетание фокуса поля по умолчанию: `Ctrl+K` (`Cmd+K` на macOS).
const FOCUS_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);

/// Память вида между кадрами (временные данные egui по id вида, не
/// `NavState`).
#[derive(Clone, Debug, Default)]
struct Mem {
    /// Текст поля фильтра.
    query: String,
    /// Курсор: индекс в результате фильтра.
    highlight: usize,
    /// Результат фильтра прошлого кадра (`Arc`: память egui клонирует `Mem`
    /// при чтении — кэш не копируется).
    cache: Option<Arc<Cache>>,
    /// Фокус был в поле в конце прошлого кадра.
    focused: bool,
    /// `NavState::selected` в конце прошлого кадра: его смена (в том числе
    /// приложением) ставит курсор заново.
    selected: Option<NavId>,
}

/// Отложенный запрос фокуса поля: ждёт кадра, где вид включён.
#[derive(Clone, Copy, Debug)]
struct FocusRequest {
    /// Заказан сочетанием, пока вид был выключен: отменяется, если фокус с
    /// тех пор ушёл в другой виджет. Заказ приложения
    /// ([`Switcher::request_focus`]) не отменяется.
    by_shortcut: bool,
    /// Фокус в момент заказа.
    focused: Option<Id>,
}

/// Клавиша поля фильтра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldKey {
    Up,
    Down,
    First,
    Last,
    Enter,
    Esc,
}

/// Плоский список пунктов `Nav` с полем фильтра сверху. Рисуется в
/// переданном `Ui` (не владеет `Panel`), занимает всю его ширину и
/// доступную высоту.
///
/// **Список.** Пункты с действием из `Nav` (видимые; источник — тот же
/// обход, что у `Nav::flatten`). Без запроса — все в исходном порядке, а
/// названия групп и контейнеры — приглушёнными подписями (не выбираются, не
/// строки AccessKit). С запросом — только совпадения (подпись или путь
/// предков; без учёта регистра; все слова запроса — И), порядок
/// детерминирован: совпадение с начала подписи/слова, затем по позиции,
/// затем исходный порядок; рядом с подписью — путь предков приглушённым
/// цветом. Совпадение подсвечивается **цветом текста** `accent`, без
/// заливки. Выключенный пункт (или под выключенным предком) виден
/// приглушённым, не выбирается, курсор его пропускает.
///
/// **Выбор.** Клик по строке или Enter в поле ставит `NavState::selected` и
/// возвращает действие в `NavOutput::action`. Выбранный пункт — подложка и
/// метка 2 px; фильтр выбор не меняет.
///
/// **Клавиатура.** Поле — единственная точка остановки Tab; список —
/// один курсор поля (рамка 1 px внутри строки, видна только при фокусе в
/// поле). Пока фокус в поле: Up/Down — курсор (у края стоит), Ctrl+Home/End
/// — первый/последний доступный (без Ctrl Home/End остаются полю), Enter —
/// выбрать пункт под курсором (фокус и запрос остаются), Esc — очистить
/// запрос, второй Esc — снять фокус с поля. При смене запроса курсор встаёт
/// на первый доступный пункт; с пустым запросом — на выбранный.
///
/// **Сочетание фокуса** (`focus_shortcut`, по умолчанию `Ctrl+K`) ставит
/// фокус в поле откуда угодно; политика — общая `consume_first`: пока фокус
/// в другом текстовом поле, срабатывает то, что полю не нужно
/// (`Ctrl+K`, F-клавиши), а ввод — нет. Проверяется раньше сочетаний пунктов.
///
/// **Недавние** (`recent_limit`, по умолчанию 5; `0` — выключено): выбор
/// пункта кликом или Enter ставит его первым в `NavState::recent`. Пока
/// запрос пуст, над полным списком — блок с заголовком `recent_label` из
/// недавних пунктов, которые ещё есть в `Nav`, видимы и включены. Полный
/// список под блоком не меняется (пункт может быть в обоих); курсор ходит
/// по строкам блока как по обычным, выбор помечается только в полном
/// списке. С запросом блока нет.
///
/// **AccessKit.** Поле — `TextInput` с именем-подсказкой (`placeholder`) и
/// `active_descendant` на строке курсора; список — `ListBox`, строки —
/// `ListBoxOption` (`selected`, недоступность); сообщение пустого
/// результата — `Label`. Строки вне видимой части прокрутки в дереве нет.
///
/// **Простой.** Ноль запросов кадров, в том числе пока фокус в поле:
/// текстовый курсор поля рисуется ровно, без мигания (мигание egui будило
/// бы приложение каждые полсекунды).
///
/// **Цена.** Строки раскладываются только видимые, фильтр кэшируется,
/// `Nav` обходится один раз за рисуемый кадр — `O(пунктов)`.
#[derive(Clone, Debug)]
pub struct Switcher {
    id: Id,
    style: Option<NavStyle>,
    placeholder: String,
    empty_label: String,
    /// `None` — текст по умолчанию (с сочетанием фокуса, если оно задано).
    hint_label: Option<String>,
    recent_label: String,
    recent_limit: usize,
    focus_shortcut: Option<KeyboardShortcut>,
    shortcuts: bool,
    hint_bar: bool,
}

impl Switcher {
    /// Переключатель; `id_salt` отличает виды друг от друга (запрос и
    /// курсор хранятся в памяти egui по нему).
    #[must_use]
    pub fn new(id_salt: impl Hash + Debug) -> Self {
        Self {
            id: Id::unique(("egui_nav_switcher", id_salt)),
            style: None,
            placeholder: PLACEHOLDER.to_owned(),
            empty_label: EMPTY_LABEL.to_owned(),
            hint_label: None,
            recent_label: RECENT_LABEL.to_owned(),
            recent_limit: RECENT_LIMIT,
            focus_shortcut: Some(FOCUS_SHORTCUT),
            shortcuts: true,
            hint_bar: false,
        }
    }

    /// Метрики и цвета; без вызова — `NavStyle::from_visuals` текущего
    /// `Ui`. Высота поля, строк и подписей — `row_height`, ось значков (и
    /// лупы) — `mini_width / 2`.
    #[must_use]
    pub fn style(mut self, style: NavStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Подсказка в пустом поле и его доступное имя (по умолчанию
    /// «Перейти…»).
    #[must_use]
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Сообщение, когда по запросу ничего не нашлось: первое `{}` заменяется
    /// запросом без крайних пробелов; без `{}` текст показывается как есть.
    /// По умолчанию «Нет совпадений «{}»».
    #[must_use]
    pub fn empty_label(mut self, text: impl Into<String>) -> Self {
        self.empty_label = text.into();
        self
    }

    /// Текст строки подсказок (`hint_bar`). По умолчанию «Up/Down: выбор
    /// Enter: открыть   Esc: сброс» и, если задано сочетание фокуса, «Ctrl+K:
    /// поиск» (сочетание — в записи `egui_mods_core::shortcut::format_shortcut`:
    /// знаки самим знаком, «Ctrl+,»). `{shortcut}` в своём тексте заменяется
    /// сочетанием фокуса (без него — пусто).
    #[must_use]
    pub fn hint_label(mut self, text: impl Into<String>) -> Self {
        self.hint_label = Some(text.into());
        self
    }

    /// Сколько недавно выбранных пунктов показывать блоком «Недавние» над
    /// списком (по умолчанию 5). `0` — возможность выключена: выбор не
    /// пишет в `NavState::recent`, блока нет.
    #[must_use]
    pub fn recent_limit(mut self, limit: usize) -> Self {
        self.recent_limit = limit;
        self
    }

    /// Заголовок блока «Недавние» (по умолчанию «Недавние»).
    #[must_use]
    pub fn recent_label(mut self, text: impl Into<String>) -> Self {
        self.recent_label = text.into();
        self
    }

    /// Сочетание, которое ставит фокус в поле (по умолчанию `Ctrl+K`,
    /// `Cmd+K` на macOS); `None` — без сочетания. Пока фокус в другом
    /// текстовом поле, срабатывает только то, что полю не нужно
    /// (`Ctrl+K`, F-клавиши; `consume_first`). Если вид в этом кадре выключен (egui меряет только
    /// что открытое окно), фокус ставится в ближайшем включённом кадре — если
    /// его не взял другой виджет.
    #[must_use]
    pub fn focus_shortcut(mut self, shortcut: Option<KeyboardShortcut>) -> Self {
        self.focus_shortcut = shortcut;
        self
    }

    /// Обрабатывать сочетания клавиш пунктов (`Item::shortcut`; по умолчанию
    /// включено) — как у `Sidebar::shortcuts`. Один вид на `Nav` держит
    /// сочетания: второму — `.shortcuts(false)`.
    #[must_use]
    pub fn shortcuts(mut self, on: bool) -> Self {
        self.shortcuts = on;
        self
    }

    /// Строка подсказок клавиш внизу вида (по умолчанию выключено); текст —
    /// `hint_label`.
    #[must_use]
    pub fn hint_bar(mut self, on: bool) -> Self {
        self.hint_bar = on;
        self
    }

    /// `Id` поля фильтра (`TextEdit`): узнать, в нём ли фокус, или отдать
    /// хозяину, который сам возвращает фокус (`egui_modal`).
    #[must_use]
    pub fn field_id(&self) -> Id {
        self.id.with("field")
    }

    /// Поставить фокус в поле. Заказ ждёт ближайшего кадра, где вид показан
    /// **включённым**: в кадре открытия окна или модальной карточки egui
    /// меряет содержимое выключенным и обычный `Memory::request_focus`
    /// пропадает. Можно вызывать и до первого `show`.
    pub fn request_focus(&self, ctx: &Context) {
        self.order_focus(ctx, false);
        ctx.request_repaint();
    }

    fn focus_request_id(&self) -> Id {
        self.id.with("focus-request")
    }

    fn order_focus(&self, ctx: &Context, by_shortcut: bool) {
        let request = FocusRequest {
            by_shortcut,
            focused: ctx.memory(|m| m.focused()),
        };
        ctx.data_mut(|d| d.insert_temp(self.focus_request_id(), request));
    }

    /// Исполнить отложенный запрос фокуса, если вид включён.
    fn apply_focus_request(&self, ui: &Ui) {
        if !ui.is_enabled() {
            return;
        }
        let (ctx, id) = (ui.ctx(), self.focus_request_id());
        let Some(request) = ctx.data(|d| d.get_temp::<FocusRequest>(id)) else {
            return;
        };
        ctx.data_mut(|d| d.remove::<FocusRequest>(id));
        let focused = ctx.memory(|m| m.focused());
        let moved = focused.is_some() && focused != request.focused;
        if !(request.by_shortcut && moved) {
            ctx.memory_mut(|m| m.request_focus(self.field_id()));
        }
    }

    /// Рисует вид в `ui` и применяет клик/клавиатуру к `state`.
    ///
    /// `NavOutput::width` — ширина, которую занял вид (вся доступная ширина
    /// `Ui`, без анимации; кадров не просит); `mode_changed` всегда `false`,
    /// `reorder` — `None`; `dismissed` — Esc при пустом запросе.
    pub fn show<A: Clone>(&self, ui: &mut Ui, nav: &Nav<A>, state: &mut NavState) -> NavOutput<A> {
        let st = self
            .style
            .unwrap_or_else(|| NavStyle::from_visuals(ui.visuals()))
            .normalized();
        let ctx = ui.ctx().clone();
        let mem_id = self.id.with("mem");
        let mut mem: Mem = ctx.data_mut(|d| d.get_temp(mem_id)).unwrap_or_default();
        let field_id = self.field_id();
        let before = state.selected().cloned();
        // Источник — единственный обход `Nav` за кадр.
        let src = Source::new(nav);

        // 0. Сочетание фокуса (раньше сочетаний пунктов: при совпадении
        // выигрывает оно), затем сочетания пунктов.
        if let Some(sc) = self.focus_shortcut
            && consume_first(&ctx, &[(sc, ())]).is_some()
        {
            self.order_focus(&ctx, true);
        }
        self.apply_focus_request(ui);
        let shortcut_action = if self.shortcuts {
            src.consume_shortcut(&ctx, state)
        } else {
            None
        };

        // 1. Клавиши поля — до `TextEdit`; Esc — сразу.
        let was_focused = ctx.memory(|m| m.has_focus(field_id));
        let keys = if was_focused {
            take_field_keys(&ctx)
        } else {
            Vec::new()
        };
        let mut dismissed = false;
        for k in &keys {
            if *k == FieldKey::Esc {
                if mem.query.is_empty() {
                    dismissed = true;
                    ctx.memory_mut(|m| m.surrender_focus(field_id));
                } else {
                    mem.query.clear();
                }
            }
        }

        // 2. Раскладка: поле, список, строка подсказок.
        let row_h = st.row_height;
        let w = finite_or(ui.available_width(), 0.0).max(0.0);
        let avail_h = ui.available_height();
        let h = if avail_h.is_finite() {
            avail_h.max(0.0)
        } else {
            // Поле, подписи групп, блок «Недавние» с заголовком — с запасом.
            let recent = state.recent().len().min(self.recent_limit);
            row_h * ((src.flat.len() + recent) as f32 + 3.0)
        };
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let clip = rect.intersect(ui.clip_rect());
        let painter = ui.painter().with_clip_rect(clip);
        painter.rect_filled(rect, 0.0, st.panel_fill());
        let field_rect = Rect::from_min_size(rect.min, vec2(w, row_h.min(h)));
        let hint_h = if self.hint_bar {
            row_h.min(h - field_rect.height())
        } else {
            0.0
        };
        let hint_rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - hint_h), rect.max);
        let list_rect = Rect::from_min_max(
            pos2(rect.left(), field_rect.bottom()),
            pos2(rect.right(), hint_rect.top()),
        );

        let body = TextStyle::Body.resolve(ui.style());
        let (small, badge_font) = crate::common::row::fonts(&body);
        self.field(ui, field_rect, clip, field_id, &st, &body, &mut mem.query);
        let focused = ctx.memory(|m| m.has_focus(field_id));

        // 3. Результат фильтра: из кэша, пока не сменились запрос, `Nav` и
        // показанные «Недавние».
        let fingerprint = src.fingerprint();
        let query_empty = mem.query.trim().is_empty();
        let recent_ids: &[NavId] = if query_empty {
            let r = state.recent();
            &r[..r.len().min(self.recent_limit)]
        } else {
            &[]
        };
        let query_changed = mem.cache.as_ref().is_none_or(|c| c.query != mem.query);
        // Блок «Недавние» сменился (выбор поднял пункт наверх, пункт
        // выключили): индексы курсора сдвинулись — его ставят заново.
        let mut recent_changed = false;
        if !mem
            .cache
            .as_ref()
            .is_some_and(|c| c.is_valid(&src, &mem.query, fingerprint, recent_ids))
        {
            let fresh = Cache::build(&src, &mem.query, fingerprint, recent_ids);
            recent_changed = mem.cache.as_ref().is_none_or(|c| c.recent != fresh.recent);
            mem.cache = Some(Arc::new(fresh));
        }
        let cache = Arc::clone(mem.cache.as_ref().expect("кэш только что построен"));
        let (matches, lines) = (&cache.matches, &cache.lines);
        let recent_n = cache.recent.len();

        // 4. Курсор и клавиши кадра.
        let flat = &src.flat;
        // Заново — при смене запроса; с пустым запросом ещё и при получении
        // фокуса полем и при смене выбора извне (приложение, сочетание):
        // курсор начинается на выбранном пункте. Иначе — зажать.
        let gained = focused && !mem.focused;
        let reanchor =
            query_empty && (gained || recent_changed || mem.selected.as_ref() != state.selected());
        mem.highlight = if query_changed || reanchor {
            cursor::initial(flat, matches, query_empty, state.selected(), recent_n)
        } else {
            cursor::clamp(flat, matches, mem.highlight)
        };
        let mut scroll = focused && (query_changed || reanchor);
        let mut action = None;
        for k in keys {
            let cur = mem.highlight;
            mem.highlight = match k {
                FieldKey::Up => cursor::step(flat, matches, cur, false),
                FieldKey::Down => cursor::step(flat, matches, cur, true),
                FieldKey::First => cursor::first(flat, matches).unwrap_or(cur),
                FieldKey::Last => cursor::last(flat, matches).unwrap_or(cur),
                FieldKey::Enter | FieldKey::Esc => cur,
            };
            scroll |= mem.highlight != cur;
            if k == FieldKey::Enter
                && let Some(m) = matches.get(mem.highlight)
                && cursor::selectable(flat, m)
            {
                action = self.pick(&src, state, m.index).or(action);
            }
        }

        // 5. Список. Выбор — после Enter этого кадра (клик применится после
        // рисования и покажется следующим кадром).
        let selected_now = state.selected().cloned();
        let look = Look {
            style: &st,
            base: self.id,
            font: body.clone(),
            small_font: small,
            badge_font,
            has_icons: src.items.iter().any(|i| i.icon.is_some()),
            selected: selected_now.as_ref(),
            show_path: !query_empty,
        };
        let mut list_ui = ui.new_child(
            UiBuilder::new()
                .id_salt(self.id.with("list"))
                .max_rect(list_rect)
                .layout(Layout::top_down(Align::Min))
                .accessibility_role(Role::ListBox),
        );
        list_ui.set_clip_rect(list_rect.intersect(clip));
        // Кольцо курсора — только на выбираемой строке: если доступных
        // пунктов нет, `cursor::initial` даёт 0, и рамка встала бы на
        // выключенный пункт.
        let highlight_line = (focused
            && matches
                .get(mem.highlight)
                .is_some_and(|m| cursor::selectable(flat, m)))
        .then(|| lines.iter().position(|l| *l == Line::Item(mem.highlight)))
        .flatten();
        let mut clicked = None;
        let mut active_row = None;
        ScrollArea::vertical()
            .id_salt(self.id.with("scroll"))
            .auto_shrink([false, false])
            .max_height(list_rect.height())
            .show_viewport(&mut list_ui, |ui, viewport| {
                ui.set_height(row_h * lines.len() as f32);
                let content = ui.max_rect();
                let line_rect = |i: usize| {
                    Rect::from_min_size(
                        pos2(content.left(), content.top() + row_h * i as f32),
                        vec2(content.width(), row_h),
                    )
                };
                if scroll && let Some(i) = highlight_line {
                    // Курсор клавиатуры — без анимации: строка видна сразу.
                    ui.scroll_to_rect_animation(line_rect(i), None, ScrollAnimation::none());
                }
                let first = finite_or((viewport.min.y / row_h).floor(), 0.0).max(0.0) as usize;
                let last = (finite_or((viewport.max.y / row_h).ceil(), 0.0).max(0.0) as usize)
                    .min(lines.len());
                for (i, line) in lines.iter().enumerate().take(last).skip(first) {
                    let r = line_rect(i);
                    match *line {
                        Line::Recent => {
                            paint::caption(ui.painter(), r, &self.recent_label, &look);
                        }
                        Line::Group(f) => {
                            let g = flat[f].path.first().copied().unwrap_or_default();
                            paint::caption(ui.painter(), r, g, &look);
                        }
                        Line::Container(f) => {
                            let label = flat[f].path.last().copied().unwrap_or_default();
                            paint::caption(ui.painter(), r, label, &look);
                        }
                        Line::Item(mi) => {
                            let m = &matches[mi];
                            let hl = Some(i) == highlight_line;
                            let resp = paint::item_row(
                                ui,
                                r,
                                &flat[m.index],
                                src.items[m.index],
                                &m.ranges,
                                hl,
                                mi < recent_n,
                                &look,
                            );
                            if hl {
                                active_row = Some(resp.id);
                            }
                            if resp.clicked() {
                                clicked = Some(mi);
                            }
                        }
                    }
                }
            });
        if !query_empty && matches.is_empty() {
            let text = self.empty_label.replacen("{}", mem.query.trim(), 1);
            let r = Rect::from_min_size(list_rect.min, vec2(w, row_h.min(list_rect.height())));
            paint::message(&list_ui, r, self.id.with("empty"), &text, &look);
        }
        if self.hint_bar && hint_h > 0.0 {
            paint::hint_bar(
                &painter.with_clip_rect(hint_rect.intersect(clip)),
                hint_rect,
                &self.hint_text(&ctx),
                &look,
            );
        }
        ctx.accesskit_node_builder(field_id, |n| {
            n.set_label(self.placeholder.clone());
            if let Some(r) = active_row {
                n.set_active_descendant(r.accesskit_id());
            }
        });

        // Клик: выбрать пункт; фокус, если был в поле, в нём и остаётся.
        if let Some(mi) = clicked
            && let Some(m) = matches.get(mi)
            && cursor::selectable(flat, m)
        {
            action = self.pick(&src, state, m.index).or(action);
            mem.highlight = mi;
            if was_focused {
                ctx.memory_mut(|m| m.request_focus(field_id));
            }
            ctx.request_repaint();
        }

        mem.focused = ctx.memory(|m| m.has_focus(field_id));
        mem.selected = state.selected().cloned();
        ctx.data_mut(|d| d.insert_temp(mem_id, mem));
        NavOutput {
            // Клик/Enter этого кадра идут после сочетания и важнее.
            action: action.or(shortcut_action),
            selected_changed: state.selected() != before.as_ref(),
            mode_changed: false,
            width: rect.width(),
            used_rect: rect,
            reorder: None,
            dismissed,
        }
    }

    /// Выбрать пункт `src.flat[index]` (клик, Enter): доступный пункт с
    /// действием становится `selected`, и, если «Недавние» включены, — первым
    /// в `NavState::recent`.
    fn pick<A: Clone>(&self, src: &Source<'_, A>, state: &mut NavState, index: usize) -> Option<A> {
        let action = src.select(state, index)?;
        if self.recent_limit > 0 {
            state.push_recent(&src.flat[index].id, self.recent_limit);
        }
        Some(action)
    }

    /// Текст строки подсказок: заданный приложением или по умолчанию (с
    /// сочетанием фокуса, если оно есть).
    fn hint_text(&self, ctx: &Context) -> String {
        match (&self.hint_label, self.focus_shortcut) {
            (Some(text), sc) => {
                let sc = sc.map_or_else(String::new, |sc| format_shortcut(ctx, &sc));
                egui_mods_core::text::fill(text, &[("shortcut", &sc)])
            }
            (None, Some(sc)) => {
                format!("{HINT_LABEL}   {}: {FOCUS_HINT}", format_shortcut(ctx, &sc))
            }
            (None, None) => HINT_LABEL.to_owned(),
        }
    }

    /// Поле фильтра в `rect`: своя рамка и лупа, внутри — `TextEdit` без
    /// рамки egui, с подсказкой цвета `fg_dim`. Esc поле не отдаёт egui
    /// (фокус снимает сам вид), стрелки и Tab — как у обычного поля.
    ///
    /// Текстовый курсор не мигает: мигание egui (`text_cursor.blink`)
    /// будит приложение каждые полпериода, пока поле в фокусе
    /// (`paint_text_cursor` → `request_repaint_after_secs`), и поле с фокусом
    /// в простое не стоило бы ноль кадров. Ровный курсор кадров не просит.
    fn field(
        &self,
        ui: &mut Ui,
        rect: Rect,
        clip: Rect,
        id: Id,
        st: &NavStyle,
        font: &FontId,
        query: &mut String,
    ) {
        let focused = ui.ctx().memory(|m| m.has_focus(id));
        let painter = ui.painter().with_clip_rect(rect.intersect(clip));
        paint::field_frame(&painter, rect, focused, st);
        let g = crate::axis::row_geom(rect, 0, st, true);
        let right = rect.right() - crate::common::row::RIGHT_PAD;
        let text_rect = Rect::from_min_max(
            pos2(g.label_x, rect.top()),
            pos2(right.max(g.label_x), rect.bottom()),
        );
        let mut child = ui.new_child(UiBuilder::new().id_salt(id.with("ui")).max_rect(rect));
        child.set_clip_rect(rect.intersect(clip));
        child.style_mut().visuals.text_cursor.blink = false;
        child.put(
            text_rect,
            TextEdit::singleline(query)
                .id(id)
                .frame(Frame::NONE)
                .margin(Margin::ZERO)
                .font(font.clone())
                .text_color(st.fg_hover)
                .hint_text(RichText::new(self.placeholder.as_str()).color(st.fg_dim))
                .desired_width(text_rect.width())
                // Текст по центру высоты поля (по умолчанию он у верхней кромки).
                .min_size(text_rect.size())
                .align(Align2::LEFT_CENTER)
                .event_filter(EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                }),
        );
    }
}

/// Забрать из ввода кадра клавиши поля: Up/Down, Enter, Esc без
/// модификаторов, Ctrl+Home/End. Остальное (в том числе Home/End без Ctrl,
/// Left/Right, Tab) остаётся полю и egui.
fn take_field_keys(ctx: &Context) -> Vec<FieldKey> {
    let mut keys = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            let k = match key {
                Key::ArrowUp if modifiers.is_none() => FieldKey::Up,
                Key::ArrowDown if modifiers.is_none() => FieldKey::Down,
                Key::Enter if modifiers.is_none() => FieldKey::Enter,
                Key::Escape if modifiers.is_none() => FieldKey::Esc,
                Key::Home if modifiers.command_only() => FieldKey::First,
                Key::End if modifiers.command_only() => FieldKey::Last,
                _ => return true,
            };
            keys.push(k);
            false
        });
    });
    if keys
        .iter()
        .any(|k| matches!(k, FieldKey::Up | FieldKey::Down))
    {
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_hint_text_keeps_the_focus_shortcut() {
        let ctx = Context::default();
        let s = Switcher::new("x").hint_label("Enter: open   {shortcut}: search");
        assert_eq!(s.hint_text(&ctx), "Enter: open   Ctrl+K: search");
        let plain = Switcher::new("x").hint_label("Enter: open");
        assert_eq!(plain.hint_text(&ctx), "Enter: open");
    }

    #[test]
    fn defaults() {
        let s = Switcher::new("x");
        assert_eq!(s.placeholder, PLACEHOLDER);
        assert_eq!(s.empty_label, EMPTY_LABEL);
        assert!(s.shortcuts);
        assert!(!s.hint_bar);
        assert_eq!(s.hint_label, None);
        assert_eq!(s.recent_label, RECENT_LABEL);
        assert_eq!(s.recent_limit, 5);
        assert_eq!(
            s.focus_shortcut,
            Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::K))
        );
    }
}
