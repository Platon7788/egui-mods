//! `Popup` — тонкая обёртка над `egui::Popup` в едином скине.

use egui::containers::menu::MenuConfig;
use egui::emath::TSTransform;
use egui::{
    Context, Id, InnerResponse, Key, LayerId, Modifiers, Order, PopupAnchor, PopupCloseBehavior,
    Pos2, RectAlign, Response, Ui, UiKind, UiStackInfo,
};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_mods_core::sanitize::{non_negative_or, positive_or};

use crate::header::header;

/// Почему панель закрылась в этом кадре.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CloseReason {
    /// Esc, адресованный этой панели (см. [`Popup::close_on_escape`]).
    Escape,
    /// Крестик заголовка (клик или Enter/Space с клавиатуры).
    CloseButton,
    /// Клик вне панели (только с [`Popup::dismiss_on_outside_click`]).
    ClickOutside,
    /// `ui.close()` из содержимого — в том числе выбор пункта вложенного
    /// подменю `ui.menu_button(..)` (цепочка меню egui закрывается целиком).
    Ui,
}

/// Результат [`Popup::show`].
#[derive(Debug)]
pub struct PopupOutput<R> {
    /// Результат содержимого.
    pub inner: R,
    /// Панель просит закрыться в этом кадре (`reason.is_some()`). Показ
    /// прекращает вызывающий — перестав звать `show` (или через
    /// [`Popup::open`]).
    pub closed: bool,
    /// Причина закрытия; `None` — панель остаётся.
    pub reason: Option<CloseReason>,
    /// Ответ области панели (`rect` — фактический прямоугольник).
    ///
    /// `response.should_close()` не смотрите: `egui::Popup` взводит его на
    /// **любой** Esc, а панель решает сама ([`Popup::close_on_escape`]) —
    /// верны только `closed` и `reason`.
    pub response: Response,
}

/// Всплывающая панель у якоря. Обёртка над `egui::Popup`: якорь, перебор
/// сторон, ширина и скин; рамка и цвета берутся из [`OverlaySkin`].
///
/// Закрытие по умолчанию — **только** Esc и крестик заголовка; клик снаружи
/// не закрывает (в отличие от `egui::Popup`, у которого по умолчанию
/// `CloseOnClick`). Клик снаружи включает
/// [`Popup::dismiss_on_outside_click`]. Состояние «открыто» хранит
/// вызывающий: не зовёт `show` — панели нет; либо отдаёт флаг в
/// [`Popup::open`], и панель сама сбрасывает его при закрытии.
///
/// Якорь по умолчанию — **точка открытия**: позиция указателя в первом
/// кадре показа, неподвижная, пока панель открыта (до крестика можно
/// добраться). См. [`Popup::anchor`].
///
/// Скин красит только `Ui` панели: `Style` контекста не меняется.
/// Ограничивается панель **экраном** (так делает `egui::Area`), а не
/// регионом — для панели в углу региона есть [`crate::Card`].
///
/// ```
/// use egui::{Id, Rect, pos2};
/// use egui_mods_core::overlay::OverlaySkin;
/// use egui_popup::{Popup, PopupAnchor};
///
/// # let mut open = true;
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let anchor = Rect::from_min_size(pos2(100.0, 40.0), egui::vec2(80.0, 20.0));
/// let _ = Popup::new(Id::unique("details"), &skin)
///     .anchor(PopupAnchor::ParentRect(anchor))
///     .title("Details")
///     .open(&mut open)
///     .show(ui.ctx(), |ui| ui.label("body"));
/// # });
/// ```
#[derive(Debug)]
#[must_use = "вызовите `.show(…)`"]
pub struct Popup<'a> {
    id: Id,
    skin: &'a OverlaySkin,
    metrics: OverlayMetrics,
    anchor: PopupAnchor,
    /// Слой, в координатах которого задан якорь (`for_response`); `None` —
    /// слой показа (`show_in`) или экран (`show`).
    anchor_layer: Option<LayerId>,
    anchor_widget: Option<Id>,
    align: Option<RectAlign>,
    alternatives: Option<&'a [RectAlign]>,
    close_behavior: PopupCloseBehavior,
    close_on_escape: bool,
    open: Option<&'a mut bool>,
    width: Option<f32>,
    gap: f32,
    title: Option<&'a str>,
    close_label: &'a str,
    close_hover: &'a str,
}

impl<'a> Popup<'a> {
    /// Панель с `id` и скином. `id` — **роль** панели («поиск», «детали
    /// узла»), а не содержимое: egui не освобождает слои, и `Id` из данных
    /// (адрес, номер строки) копил бы их без предела.
    ///
    /// Якорь по умолчанию — точка открытия ([`PopupAnchor::PointerFixed`]).
    pub fn new(id: Id, skin: &'a OverlaySkin) -> Self {
        Self {
            id,
            skin,
            metrics: OverlayMetrics::default(),
            anchor: PopupAnchor::PointerFixed,
            anchor_layer: None,
            anchor_widget: None,
            align: None,
            alternatives: None,
            close_behavior: PopupCloseBehavior::IgnoreClicks,
            close_on_escape: true,
            open: None,
            width: None,
            gap: 0.0,
            title: None,
            close_label: "Close",
            close_hover: "",
        }
    }

    /// Панель у виджета: якорь — прямоугольник `response` (в координатах
    /// его слоя, с учётом трансформации слоя), в дереве доступности панель —
    /// дочерняя виджету. `id` — `response.id` с солью `"egui-popup"`.
    pub fn for_response(response: &Response, skin: &'a OverlaySkin) -> Self {
        let mut popup = Self::new(response.id.with("egui-popup"), skin);
        popup.anchor = PopupAnchor::ParentRect(response.interact_rect);
        popup.anchor_layer = Some(response.layer_id);
        popup.anchor_widget = Some(response.id);
        popup
    }

    /// Размеры (рамка — `padding`). По умолчанию [`OverlayMetrics::default`].
    pub fn metrics(mut self, metrics: OverlayMetrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Якорь — в координатах слоя показа ([`Popup::show_in`]) или экрана
    /// ([`Popup::show`]):
    ///
    /// - `ParentRect`/`Position` — прямоугольник или точка;
    /// - `PointerFixed` (по умолчанию) — точка открытия: позиция указателя в
    ///   первом кадре показа (нет указателя — центр экрана), хранится в
    ///   памяти egui по `id` и сбрасывается при закрытии;
    /// - `Pointer` — панель **едет за указателем** каждый кадр, а без
    ///   указателя (курсор вне окна) её нет. Годится только для
    ///   неинтерактивного содержимого: до крестика не добраться.
    pub fn anchor(mut self, anchor: impl Into<PopupAnchor>) -> Self {
        self.anchor = anchor.into();
        self.anchor_layer = None;
        self
    }

    /// Виджет-владелец панели в дереве доступности (AccessKit).
    pub fn anchor_widget(mut self, widget: Id) -> Self {
        self.anchor_widget = Some(widget);
        self
    }

    /// Предпочтительная сторона относительно якоря.
    pub fn align(mut self, align: RectAlign) -> Self {
        self.align = Some(align);
        self
    }

    /// Запасные стороны, если предпочтительная не помещается на экране.
    pub fn align_alternatives(mut self, alternatives: &'a [RectAlign]) -> Self {
        self.alternatives = Some(alternatives);
        self
    }

    /// Зазор между якорем и панелью (конечное, не меньше нуля).
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = non_negative_or(gap, 0.0);
        self
    }

    /// Наружная ширина панели с рамкой. Без неё панель с заголовком — ширины
    /// [`OverlayMetrics::card_width`], без заголовка — по содержимому.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Заголовок с крестиком ([`header`]); без него содержимое — как есть.
    /// Заголовок же — имя панели для скринридера.
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Подпись крестика для скринридера и подсказка при наведении.
    /// По умолчанию `"Close"` и без подсказки.
    pub fn close_texts(mut self, label: &'a str, hover: &'a str) -> Self {
        self.close_label = label;
        self.close_hover = hover;
        self
    }

    /// Закрывать ли по клику вне панели. По умолчанию `false`. Клик, пока
    /// открыт чужой список egui (`ComboBox`, меню) — в том числе внутри
    /// панели, — закрывает только его.
    pub fn dismiss_on_outside_click(mut self, on: bool) -> Self {
        self.close_behavior = if on {
            PopupCloseBehavior::CloseOnClickOutside
        } else {
            PopupCloseBehavior::IgnoreClicks
        };
        self
    }

    /// Закрывать ли по Esc. По умолчанию `true`. Один Esc закрывает один
    /// слой: панель его **не** берёт (и не поглощает), если
    ///
    /// - открыт список egui на памяти (`ComboBox`, меню, контекстное меню) —
    ///   в панели или где-то ещё: Esc закрывает его;
    /// - над панелью модальный слой (`egui::Modal`, `egui-modal`);
    /// - над ней другая открытая панель `egui-popup`.
    ///
    /// Взятый Esc поглощается (`consume_key`): нижние слои его не видят.
    pub fn close_on_escape(mut self, on: bool) -> Self {
        self.close_on_escape = on;
        self
    }

    /// Флаг «открыто» у вызывающего: при `false` панели нет (`show` →
    /// `None`), при закрытии панель сама ставит `false`.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Показать панель поверх всего. Координаты якоря — **глобальные**
    /// (экрана). `None` — панель закрыта ([`Popup::open`]), якорь `Pointer`
    /// без указателя или якорь нефинитный (NaN/∞).
    ///
    /// Панель не привязана ни к какому слою приложения: подсказки виджетов
    /// под ней показываются как обычно. (`egui::Popup` регистрирует себя
    /// открытым на слое-родителе, и egui прячет все подсказки этого слоя —
    /// для постоянной панели на фоновом слое это погасило бы подсказки всего
    /// приложения.) Поведение меню — [`Popup::show_in`].
    #[must_use = "проверьте `PopupOutput::closed`"]
    pub fn show<R>(
        self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<PopupOutput<R>> {
        // Собственный слой-«родитель», на котором нет виджетов: отметка
        // открытой панели никому не мешает.
        let parent = LayerId::new(Order::Foreground, self.id.with("egui-popup.parent"));
        self.show_on(ctx, parent, None, content)
    }

    /// То же, но панель привязана к слою `ui`, как меню и `ComboBox` egui:
    /// пока она открыта, egui прячет подсказки виджетов этого слоя (чтобы
    /// подсказка фона не легла поверх панели). Якорь — в координатах слоя
    /// `ui` (трансформация слоя, например масштаб превью, учитывается). Для
    /// временной панели «по клику»; постоянной — [`Popup::show`].
    #[must_use = "проверьте `PopupOutput::closed`"]
    pub fn show_in<R>(self, ui: &Ui, content: impl FnOnce(&mut Ui) -> R) -> Option<PopupOutput<R>> {
        let layer = ui.layer_id();
        self.show_on(ui.ctx(), layer, Some(layer), content)
    }

    fn show_on<R>(
        self,
        ctx: &Context,
        layer: LayerId,
        coords: Option<LayerId>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<PopupOutput<R>> {
        let Self {
            id,
            skin,
            metrics,
            anchor,
            anchor_layer,
            anchor_widget,
            align,
            alternatives,
            close_behavior,
            close_on_escape,
            open,
            width,
            gap,
            title,
            close_label,
            close_hover,
        } = self;
        if open.as_deref() == Some(&false) {
            forget_anchor(ctx, id);
            return None;
        }
        let to_global = anchor_layer
            .or(coords)
            .and_then(|l| ctx.layer_transform_to_global(l))
            .unwrap_or(TSTransform::IDENTITY);
        let anchor = match anchor {
            PopupAnchor::ParentRect(r) => PopupAnchor::ParentRect(to_global * r),
            PopupAnchor::Position(p) => PopupAnchor::Position(to_global * p),
            PopupAnchor::Pointer => PopupAnchor::Pointer,
            // `egui::Popup` берёт точку из своей памяти попапов, которую
            // заполняет только `open_memory`; у панели она своя.
            PopupAnchor::PointerFixed => PopupAnchor::Position(fixed_anchor(ctx, id)),
        };
        // egui не принимает NaN-прямоугольники (`debug_assert!` в раскладке).
        let finite = match anchor {
            PopupAnchor::ParentRect(r) => r.is_finite(),
            PopupAnchor::Position(p) => p.is_finite(),
            PopupAnchor::Pointer | PopupAnchor::PointerFixed => true,
        };
        if !finite {
            return None;
        }

        let area_layer = LayerId::new(Order::Foreground, id);
        let pass = ctx.cumulative_pass_nr();
        let others_on_top = register_panel(ctx, area_layer, pass);
        let foreign_menu = foreign_menu_open(ctx, id, pass);
        let escape = close_on_escape
            && ctx.input(|i| i.key_pressed(Key::Escape))
            && !foreign_menu
            && ctx.memory(|m| m.is_above_modal_layer(area_layer))
            && !others_on_top(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));

        let m = metrics.sanitized();
        // Заголовок прижимает крестик к правому краю, поэтому у панели с
        // заголовком ширина обязана быть определённой: без явной —
        // `card_width`. Без заголовка и без `width` панель по содержимому.
        let outer_w = match (width, title) {
            (Some(w), _) => Some(positive_or(w, m.card_width)),
            (None, Some(_)) => Some(m.card_width),
            (None, None) => None,
        };
        let inner_w = outer_w.map(|w| m.content_width(w));
        let owned = *skin;
        // Вложенные меню (`ui.menu_button` внутри панели — подменю egui)
        // берут конфиг из `UiStackInfo` панели: закрытие кликом по пункту и
        // стиль меню скина (пункты без рамок), а не `IgnoreClicks` и `apply`
        // самой панели.
        let menus = MenuConfig::new()
            .close_behavior(PopupCloseBehavior::CloseOnClick)
            .style(move |s: &mut egui::Style| owned.apply_menu(s));
        let mut popup = egui::Popup::new(id, ctx.clone(), anchor, layer)
            .close_behavior(close_behavior)
            .gap(gap)
            .frame(skin.frame_with(&m))
            .style(move |s: &mut egui::Style| owned.apply(s))
            .info(
                UiStackInfo::new(UiKind::Popup).with_tag_value(MenuConfig::MENU_CONFIG_TAG, menus),
            );
        if let Some(a) = align {
            popup = popup.align(a);
        }
        if let Some(alts) = alternatives {
            popup = popup.align_alternatives(alts);
        }
        if let Some(w) = outer_w {
            popup = popup.width(w);
        }
        if let Some(w) = anchor_widget {
            popup = popup.anchor_widget(w);
        }
        if let Some(t) = title {
            popup = popup.accessible_name(t);
        }
        let shown = popup.show(|ui| {
            if let Some(w) = inner_w {
                ui.set_width(w);
            }
            let by_button = title.is_some_and(|t| header(ui, skin, t, close_label, close_hover));
            let inner = content(ui);
            (inner, by_button, ui.will_parent_close())
        });
        remember_menus(ctx, id, pass);
        let InnerResponse {
            inner: (inner, by_button, by_ui),
            response,
        } = shown?;
        // `egui::Popup` закрывает по клику снаружи (с флагом), по
        // `ui.close()` и по любому Esc. Причину восстанавливаем сами: Esc —
        // только адресованный панели (тогда он поглощён и egui его не
        // видел), клик снаружи — только без открытого чужого списка.
        let egui_closed = response.should_close();
        let raw_escape = !escape && ctx.input(|i| i.key_pressed(Key::Escape));
        let outside = egui_closed
            && close_behavior == PopupCloseBehavior::CloseOnClickOutside
            && !foreign_menu
            && (!raw_escape || response.clicked_elsewhere());
        let reason = if by_button {
            Some(CloseReason::CloseButton)
        } else if by_ui {
            Some(CloseReason::Ui)
        } else if escape {
            Some(CloseReason::Escape)
        } else if outside {
            Some(CloseReason::ClickOutside)
        } else {
            None
        };
        if reason.is_some() {
            forget_anchor(ctx, id);
            if let Some(open) = open {
                *open = false;
            }
        }
        Some(PopupOutput {
            inner,
            closed: reason.is_some(),
            reason,
            response,
        })
    }
}

/// Ключ точки открытия панели в памяти egui.
fn anchor_key(id: Id) -> Id {
    id.with("egui-popup.fixed-anchor")
}

/// Точка открытия: позиция указателя в первом кадре показа. Хранится
/// `(точка, проход)`; панель, не показанная прошлый проход, открывается
/// заново — в новой точке.
fn fixed_anchor(ctx: &Context, id: Id) -> Pos2 {
    let key = anchor_key(id);
    let pass = ctx.cumulative_pass_nr();
    let kept = ctx
        .data(|d| d.get_temp::<(Pos2, u64)>(key))
        .filter(|&(p, at)| at + 1 >= pass && p.is_finite())
        .map(|(p, _)| p);
    let pos = kept.unwrap_or_else(|| {
        ctx.pointer_hover_pos()
            .or_else(|| ctx.input(|i| i.pointer.latest_pos()))
            .filter(|p| p.is_finite())
            .unwrap_or_else(|| ctx.content_rect().center())
    });
    ctx.data_mut(|d| d.insert_temp(key, (pos, pass)));
    pos
}

fn forget_anchor(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove::<(Pos2, u64)>(anchor_key(id)));
}

/// Открытые панели `egui-popup`: прошлого прохода (`prev`) и текущего.
#[derive(Clone, Default)]
struct OpenPanels {
    pass: u64,
    prev: Vec<LayerId>,
    cur: Vec<LayerId>,
}

/// Отмечает панель открытой в этом проходе и возвращает проверку «над ней
/// другая панель прошлого прохода» (порядок слоёв egui). Проверка
/// выполняется только на Esc — в обычном кадре без аллокаций.
fn register_panel(ctx: &Context, layer: LayerId, pass: u64) -> impl FnOnce(&Context) -> bool {
    let key = Id::unique("egui-popup.open-panels");
    ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_default::<OpenPanels>(key);
        if st.pass != pass {
            let cur = std::mem::take(&mut st.cur);
            st.prev = if st.pass + 1 == pass { cur } else { Vec::new() };
            st.pass = pass;
        }
        if !st.cur.contains(&layer) {
            st.cur.push(layer);
        }
    });
    move |ctx: &Context| {
        let prev = ctx.data_mut(|d| d.get_temp_mut_or_default::<OpenPanels>(key).prev.clone());
        ctx.memory(|m| {
            let at = |l: LayerId| m.layer_ids().position(|x| x == l);
            // Панели ещё нет в порядке слоёв (только открылась) — она новая
            // и, значит, верхняя.
            let Some(mine) = at(layer) else {
                return false;
            };
            prev.iter()
                .filter(|&&l| l != layer)
                .any(|&l| at(l).is_some_and(|i| i > mine))
        })
    }
}

/// Ключ «был ли открыт список egui на памяти в конце прошлого показа».
fn menus_key(id: Id) -> Id {
    id.with("egui-popup.menus")
}

/// Открыт ли чужой список egui на памяти (`ComboBox`, меню): сейчас или в
/// конце прошлого показа панели. Второе нужно, когда список, нарисованный
/// раньше панели, уже закрылся этим же Esc/кликом.
fn foreign_menu_open(ctx: &Context, id: Id, pass: u64) -> bool {
    egui::Popup::is_any_open(ctx)
        || ctx
            .data(|d| d.get_temp::<(u64, bool)>(menus_key(id)))
            .is_some_and(|(at, open)| open && at + 1 >= pass)
}

fn remember_menus(ctx: &Context, id: Id, pass: u64) {
    let open = egui::Popup::is_any_open(ctx);
    ctx.data_mut(|d| d.insert_temp(menus_key(id), (pass, open)));
}

/// Контекстное меню по правому клику на `response` в скине: обёртка над
/// `egui::Popup::context_menu` (открытие, закрытие кликом и позиция у
/// указателя — как в egui), стиль меню egui плюс скин на `Ui` меню.
///
/// ```
/// use egui_mods_core::overlay::OverlaySkin;
///
/// # egui::__run_test_ui(|ui| {
/// let skin = OverlaySkin::dark();
/// let r = ui.label("right click me");
/// egui_popup::context_menu(&r, &skin, |ui| {
///     if ui.button("Copy").clicked() {
///         ui.close();
///     }
/// });
/// # });
/// ```
pub fn context_menu<R>(
    response: &Response,
    skin: &OverlaySkin,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<InnerResponse<R>> {
    use crate::SkinPopupExt as _;
    egui::Popup::context_menu(response)
        .skin_menu(skin)
        .show(content)
}
