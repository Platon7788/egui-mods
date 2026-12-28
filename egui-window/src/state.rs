//! Состояние окна между кадрами: публичный снимок [`WindowState`], рабочая
//! геометрия кадра и хранение в `ctx.data`.

use egui::{Context, Id, Pos2, Rect, Vec2};

use crate::VIEWPORT_MARGIN;
use crate::geom::{clamp_pos, fit_to_viewport, max_visible, maximized_rect};

/// Снимок состояния окна — для сохранения раскладки самим приложением
/// ([`crate::WindowPanel::state`] / [`crate::WindowPanel::set_state`]).
///
/// `pos`/`size` — `None`, пока окно ни разу не показывалось (закрытое с
/// первого кадра окно хранит только `was_closed`). Неконечные координаты и
/// неположительный размер при чтении считаются незаданными.
///
/// При фиче `serde` отсутствующие в данных поля берутся по умолчанию —
/// снимки старого формата читаются.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct WindowState {
    /// Левый верхний угол (запрошенный, без клампа под экран).
    pub pos: Option<Pos2>,
    /// Размер (запрошенный, без клампа под экран).
    pub size: Option<Vec2>,
    /// Свёрнуто до полосы title bar-а.
    pub collapsed: bool,
    /// Окно закрыто (`open == false`); при следующем открытии оно
    /// разворачивается, если включено [`crate::WindowPanel::open_expanded`].
    pub was_closed: bool,
    /// Развёрнуто во весь экран ([`crate::WindowPanel::maximizable`]).
    /// `pos`/`size` при этом хранят прежний прямоугольник — к нему окно
    /// вернётся по «восстановить».
    pub maximized: bool,
}

impl WindowState {
    /// Отбросить невалидную геометрию: неконечные координаты (например,
    /// из повреждённого persistent-storage) и неположительный размер.
    pub(crate) fn sanitized(mut self) -> Self {
        self.pos = self.pos.filter(|p| p.x.is_finite() && p.y.is_finite());
        self.size = self
            .size
            .filter(|&s| egui_mods_core::sanitize::is_positive_size(s));
        self
    }
}

/// Рабочее состояние кадра: все поля заданы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geom {
    pub pos: Pos2,
    pub size: Vec2,
    pub collapsed: bool,
    pub was_closed: bool,
    pub maximized: bool,
}

impl Geom {
    /// Сохранённое состояние, недостающее — из значений по умолчанию
    /// (позиция по умолчанию считается лениво — только если её нет).
    pub fn resolve(
        stored: Option<WindowState>,
        default_size: Vec2,
        default_pos: impl FnOnce() -> Pos2,
    ) -> Self {
        let s = stored.map(WindowState::sanitized).unwrap_or_default();
        Self {
            pos: s.pos.unwrap_or_else(default_pos),
            size: s.size.unwrap_or(default_size),
            collapsed: s.collapsed,
            was_closed: s.was_closed,
            maximized: s.maximized,
        }
    }

    /// Что рисовать в этом кадре: развёрнутое — во весь `bounds` (высота
    /// при `auto_height` остаётся по содержимому), иначе — запрошенное,
    /// ужатое под `bounds`.
    pub fn for_drawing(mut self, bounds: Rect, auto_height: bool) -> Self {
        if self.maximized {
            let r = maximized_rect(bounds);
            self.pos = r.min;
            self.size.x = r.width();
            self.size.y = if auto_height {
                self.size.y.min(max_visible(bounds).y)
            } else {
                r.height()
            };
        } else {
            self.size = fit_to_viewport(self.size, bounds);
            self.pos = clamp_pos(self.pos, self.size.x, bounds);
        }
        self
    }
}

impl From<Geom> for WindowState {
    fn from(g: Geom) -> Self {
        Self {
            pos: Some(g.pos),
            size: Some(g.size),
            collapsed: g.collapsed,
            was_closed: g.was_closed,
            maximized: g.maximized,
        }
    }
}

/// Сдвиг окна с `auto_height` под нижний край области. Прирост высоты
/// содержимого поднимает окно ровно на вылезшее за край (не больше самого
/// прироста — окно, которое пользователь увёл за край, остаётся там), а
/// убыль возвращает на ту же величину. `lift` — сколько окно поднято сейчас.
/// Возвращает новый верх; `top` — нарисованный.
pub(crate) fn follow_growth(
    lift: &mut f32,
    top: f32,
    before: f32,
    after: f32,
    bounds: Rect,
) -> Option<f32> {
    let grown = after - before;
    if grown > 0.0 {
        let overflow = top + after - (bounds.bottom() - VIEWPORT_MARGIN);
        let room = top - (bounds.top() + VIEWPORT_MARGIN);
        let up = grown.min(overflow).min(room);
        if up > 0.0 {
            *lift += up;
            return Some(top - up);
        }
    } else if grown < 0.0 && *lift > 0.0 {
        let down = lift.min(-grown);
        *lift -= down;
        return Some(top + down);
    }
    None
}

/// Ключ окна в текущем viewport: состояние, слой и служебные ключи у
/// каждого viewport свои.
pub(crate) fn scope(ctx: &Context, id: Id) -> Id {
    id.with(("viewport", ctx.viewport_id()))
}

/// Состояние лежит в `ctx.data` под id окна. С фичей `serde` — как
/// persisted (egui сохранит его на диск при своей `persistence`), без неё —
/// как temp: так крейт собирается и при `egui/persistence`, включённой
/// где-то ещё в дереве зависимостей (там persisted требует `Serialize`).
pub(crate) fn load(ctx: &Context, id: Id) -> Option<WindowState> {
    let id = scope(ctx, id);
    ctx.data_mut(|d| load_in(d, id))
}

#[cfg(test)]
thread_local! {
    /// Сколько раз писали состояние (тест «пишем только изменения»).
    pub(crate) static STORES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn store(ctx: &Context, id: Id, state: WindowState) {
    let id = scope(ctx, id);
    ctx.data_mut(|d| store_in(d, id, state));
}

/// Уже квалифицированный id; вызывающий владеет блокировкой данных.
pub(crate) fn load_in(d: &mut egui::util::IdTypeMap, id: Id) -> Option<WindowState> {
    #[cfg(feature = "serde")]
    {
        d.get_persisted::<WindowState>(id)
    }
    #[cfg(not(feature = "serde"))]
    {
        d.get_temp::<WindowState>(id)
    }
}

/// Запись под той же блокировкой, без повторного обращения к Context.
pub(crate) fn store_in(d: &mut egui::util::IdTypeMap, id: Id, state: WindowState) {
    #[cfg(test)]
    STORES.with(|c| c.set(c.get() + 1));
    #[cfg(feature = "serde")]
    d.insert_persisted(id, state);
    #[cfg(not(feature = "serde"))]
    d.insert_temp(id, state);
}

/// Был ли в конце прошлого кадра фокус в поле ввода.
///
/// Зачем: `Esc` снимает фокус ещё в `Memory::begin_pass` (TextEdit его не
/// перехватывает), поэтому к моменту `show` `text_edit_focused()` уже
/// `false`, и `Esc` «из поля поиска» закрывал бы всё окно. Запоминаем
/// признак в конце каждого `show` вместе с номером прохода.
#[derive(Clone, Copy, Default)]
struct FocusTrace {
    pass: u64,
    focused: bool,
    prev_pass: u64,
    prev_focused: bool,
}

fn focus_key(ctx: &Context) -> Id {
    Id::unique(("egui-window::focus-trace", ctx.viewport_id()))
}

pub(crate) fn note_text_focus(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr();
    let focused = ctx.text_edit_focused();
    let focus_key = focus_key(ctx);
    ctx.data_mut(|d| {
        let t = d.get_temp_mut_or_default::<FocusTrace>(focus_key);
        if t.pass != pass {
            t.prev_pass = t.pass;
            t.prev_focused = t.focused;
            t.pass = pass;
        }
        t.focused = focused;
    });
}

pub(crate) fn text_focused_last_pass(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let focus_key = focus_key(ctx);
    let t = ctx
        .data(|d| d.get_temp::<FocusTrace>(focus_key))
        .unwrap_or_default();
    if t.pass == pass {
        t.prev_focused && t.prev_pass + 1 == pass
    } else {
        t.focused && t.pass + 1 == pass
    }
}
