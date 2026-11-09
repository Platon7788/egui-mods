//! Ввод указателя (спека §7.9, `docs/RADIAL-SPIKE.md`): узлы-виджеты,
//! фильтр точных форм, закрепление нажатия, поглощение нарисованного.
//!
//! - Каждая цель (места кольца, чипы, хаб, циклический узел) регистрируется
//!   **каждый кадр** отдельным виджетом
//!   `ui.interact(ограничивающий прямоугольник, Id, CLICK | DRAG)`: egui решает
//!   попадание по прямоугольникам прошлого прохода, и регистрация «только под
//!   курсором» теряет тап и быстрый клик (К4).
//! - Форма виджета — **показанная** (A1, `crate::present`): поза анимации
//!   раскрытия, вылета страницы и чипов того же вычислителя, что рисует
//!   кадр. Ещё не показанная цель (`p = 0`) регистрируется с пустым
//!   прямоугольником попадания — указатель её не видит и ввод не
//!   поглощается, а AccessKit и закреплённое нажатие её не теряют;
//!   полупрозрачная показанная — обычный виджет (поглощает).
//! - Чувство — `Sense::CLICK | Sense::DRAG` **без** `FOCUSABLE` (поправка П1):
//!   узлы не Tab-остановки и не включают `wants_keyboard_input`. Хаб при
//!   `Focus::Tab` — `Sense::click() | Sense::DRAG` (единственная остановка Tab).
//!   Невидимый хаб поля (`HubKind::FocusOnly`) — якорь фокуса
//!   `Sense::focusable_noninteractive()` с пустым прямоугольником попадания:
//!   указатель его не видит, Enter/Space в фокусе относятся к roving-цели
//!   явно (fake-click egui у такого чувства нет).
//! - Фильтр: клик засчитывается цели в точке нажатия по точным формам
//!   **изображения прошлого прохода** (`Engine::resolve_seen` — то, что
//!   пользователь видел, нажимая); угол ограничивающего квадрата круга
//!   (целей нет) поглощает нажатие без действия. Какой из наших виджетов egui назвал
//!   кликнутым, не важно (квадраты соседей могут перекрываться углами) —
//!   цель определяет только `resolve`.
//! - Закрепление: виджет, получивший нажатие, регистрируется до отпускания,
//!   даже если цель ушла со страницы или из раскладки (иначе egui теряет
//!   клик, interaction.rs:119–124). Отпускание на соседе egui кликом не
//!   считает (сдвиг больше `max_click_dist`) — это отмена.
//! - Поглощение: всё нарисованное непрозрачное (индикатор, выключенный узел,
//!   хаб) — включённый виджет; результат без действия просто игнорируется.
//!   Уходящие чипы (A2) и сворачивающиеся к хабу узлы, пока **видны**,
//!   поглощают ввод без действия (решение проекта «нарисованное
//!   поглощает»; цена — клик миру в первые ~0,2–0,5 с анимации
//!   проглатывается): виджеты-заглушки той же показанной формы, цель
//!   которых решает снимок (`Seen` — заглушка закрывает то, что под ней).
//!   Погасшие (`alpha = 0`) не регистрируются и не поглощают.
//!   `Ui::disable` не используется (П4): отключённость — только цвет и отказ
//!   движка от команды.
//! - Доступность: каждая цель описывается для AccessKit **тем же** виджетом
//!   (обратный вызов `describe` сразу после `interact`); чипы — в дочернем
//!   `Ui` с ролью `Group` и родителем-узлом (только при включённом AccessKit).
//! - Координаты (A8): указатель `InputState` экранный; места, чипы и хаб —
//!   в координатах слоя панели, строки списка класса `Tiny` — в координатах
//!   **своего** слоя (экранное меню). Экранная точка переводится обратным
//!   преобразованием каждого слоя отдельно (`p_слоя = T⁻¹·p`, спайк С8);
//!   `Response::interact_pointer_pos` уже в координатах слоя виджета —
//!   повторно не переводится. Недопустимое преобразование слоя (не конечный
//!   сдвиг по любой оси, нулевой, отрицательный или не конечный масштаб) —
//!   безопасный отказ: точки нет, ввод указателя панель не исполняет
//!   (`RadialOutput::bad_transform`).
//! - Тяга поля сот (`HexField::pan`, R5, спайк С1–С3, С7, С9): площадь
//!   `CLICK | DRAG` на квадрат поля — первой, ниже всех целей. Тяга
//!   начинается с площади, соты, циклического узла или свободного слота
//!   (не с хаба, чипа, строки списка), когда egui решил тягу (`dragged()`)
//!   **и** указатель ушёл от точки нажатия дальше
//!   `InputOptions::max_click_dist`: «тяга по времени» и уход из
//!   прямоугольника в пределах порога (egui тогда выдаёт ещё и клик) — не
//!   тяга. Решённая тяга снимает цель нажатия (клика egui уже не даст,
//!   удержание отменяет `engine::controls`) и наведение. Сдвиг — от точки
//!   нажатия (`total_drag_delta`). Цель нажатия ищется по изображению
//!   прошлого прохода (снимок показанного, спайк С7).

use egui::accesskit::{Action, Role};
use egui::emath::TSTransform;
use egui::{Context, Id, LayerId, PointerButton, Pos2, Rect, Sense, Ui, UiBuilder, Vec2};

use crate::arrange::HubKind;
use crate::geom::{Poly, Shape};

use super::Engine;
use super::command::Command;
use super::frame::{Target, TargetKey};

/// Строк списка, до которого регистрируются все строки (и за краем видимой
/// части — для AccessKit); длиннее — только видимые.
pub(crate) const LIST_A11Y_ALL: usize = 64;

/// Чувство узла, чипа, хаба без Tab и всего поглощающего (П1).
#[must_use]
pub(crate) fn node_sense() -> Sense {
    Sense::CLICK | Sense::DRAG
}

/// Чувство хаба: фокусируемый хаб (`Focus::Tab`, `Focus::Manual` в фокусе) —
/// единственная остановка Tab панели.
#[must_use]
pub(crate) fn hub_sense(focusable: bool) -> Sense {
    if focusable {
        Sense::click() | Sense::DRAG
    } else {
        node_sense()
    }
}

/// `Id` виджета цели внутри экземпляра `instance`. Узлы и чипы — по
/// [`crate::RadialId::egui_id`] (id уникальны на панель), циклический узел и
/// хаб — свои соли.
#[must_use]
pub(crate) fn widget_id(instance: Id, key: TargetKey) -> Id {
    match key {
        TargetKey::Node(id) | TargetKey::Chip(id) => id.egui_id(instance),
        TargetKey::Nav => instance.with("egui-radial.nav"),
        TargetKey::Hub => instance.with("egui-radial.hub"),
        TargetKey::Free(k) => instance.with(("egui-radial.free", k)),
        TargetKey::ChipMore => instance.with("egui-radial.kids-more"),
    }
}

/// `Id` площади тяги поля экземпляра `instance`.
#[must_use]
pub(crate) fn pan_area_id(instance: Id) -> Id {
    instance.with("egui-radial.pan")
}

/// Преобразование допустимо: сдвиг конечен по **обеим** осям, масштаб
/// конечен и положителен (`TSTransform::is_valid` egui 0.37 не смотрит
/// `translation.y`; отрицательный масштаб — зеркало, не поддерживается).
#[must_use]
pub(crate) fn valid_transform(t: TSTransform) -> bool {
    t.translation.x.is_finite()
        && t.translation.y.is_finite()
        && t.scaling.is_finite()
        && t.scaling > 0.0
}

/// Преобразование слоя `layer` в экран допустимо (или его нет).
#[must_use]
pub(crate) fn layer_ok(ctx: &Context, layer: LayerId) -> bool {
    ctx.layer_transform_to_global(layer)
        .is_none_or(valid_transform)
}

/// Экранная точка `p` в координатах слоя `layer`; `None` — преобразование
/// слоя недопустимо (безопасный отказ) или точка не конечна.
#[must_use]
pub(crate) fn to_layer(ctx: &Context, layer: LayerId, p: Pos2) -> Option<Pos2> {
    let p = match ctx.layer_transform_to_global(layer) {
        None => p,
        Some(t) if valid_transform(t) => t.inverse() * p,
        Some(_) => return None,
    };
    p.is_finite().then_some(p)
}

/// Указатель (`InputState::pointer::hover_pos`) в координатах слоя `ui`.
#[must_use]
pub(crate) fn layer_pointer(ui: &Ui) -> Option<Pos2> {
    let p = ui.input(|i| i.pointer.hover_pos())?;
    to_layer(ui.ctx(), ui.layer_id(), p)
}

/// Экранная точка в координатах обеих поверхностей: слоя панели `panel` и
/// слоя списка `list` (`None` у списка — списка нет, точка панели).
#[must_use]
pub(crate) fn surface_points(
    ctx: &Context,
    panel: LayerId,
    list: Option<LayerId>,
    g: Pos2,
) -> Option<(Pos2, Pos2)> {
    let p = to_layer(ctx, panel, g)?;
    let l = match list {
        Some(l) => to_layer(ctx, l, g)?,
        None => p,
    };
    Some((p, l))
}

/// Закреплённое нажатие: виджет, его прямоугольник и цель `resolve` в точке
/// нажатия (`None` — угол квадрата: поглощено без действия).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Press {
    widget: Id,
    rect: Rect,
    target: Option<TargetKey>,
    /// Точка нажатия в координатах слоя (половина шага).
    origin: Option<Pos2>,
    /// Точка нажатия на экране (сдвиг тяги в кадре отпускания: egui тогда
    /// уже забыл `press_origin`).
    origin_screen: Option<Pos2>,
    /// С этого нажатия можно тянуть поле (площадь, сота, циклический узел,
    /// свободный слот).
    pannable: bool,
    /// Тяга поля решена (R5): цели нет, наведения нет до отпускания.
    pub(crate) panning: bool,
}

/// Ввод экземпляра между кадрами.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct InputMemory {
    press: Option<Press>,
}

impl InputMemory {
    /// Нажатие закреплено и начато на хабе (перенос HUD).
    #[must_use]
    pub(crate) fn pressing_hub(&self) -> bool {
        self.press.is_some_and(|p| p.target == Some(TargetKey::Hub))
    }

    /// Цель закреплённого нажатия (`None` — нажатия нет или оно в углу
    /// квадрата): удержание `hold_to_confirm` начинается на ней.
    #[must_use]
    pub(crate) fn pressed_target(&self) -> Option<TargetKey> {
        self.press.and_then(|p| p.target)
    }

    /// Идёт нажатие, закреплённое за панелью (любая цель, в том числе угол
    /// квадрата).
    #[must_use]
    pub(crate) fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// Идёт решённая тяга поля (R5).
    #[must_use]
    pub(crate) fn panning(&self) -> bool {
        self.press.is_some_and(|p| p.panning)
    }
}

/// Что регистрировать в этом кадре.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InputOptions {
    /// Только хаб (свёрнутая панель или класс `Hub`).
    pub(crate) hub_only: bool,
    /// Панель включена (иначе всё поглощается без команд). Размещение
    /// учитывает и `Ui::is_enabled` родителя: в выключенном `Ui` egui не даёт
    /// виджетам кликов, и полагаться на их поглощение нельзя.
    pub(crate) enabled: bool,
    /// Хаб фокусируемый (остановка Tab), см. [`hub_sense`].
    pub(crate) hub_focusable: bool,
    /// Текущая цель roving-фокуса (`engine::keys`). Пока она есть и это не
    /// хаб, клик без указателя по хабу в фокусе (Enter/Space) — выбор этой
    /// цели, а не нажатие хаба. AccessKit `Click` по хабу — всегда хаб.
    pub(crate) roving: Option<TargetKey>,
    /// Нарисованная подложка (`Orbit::backdrop`): регистрируется первой, ниже
    /// всех целей, и поглощает нажатие без действия. Прямоугольник — описанный
    /// около диска квадрат (как у узлов: угол квадрата тоже поглощает).
    pub(crate) backdrop: Option<Rect>,
    /// Квадрат поля при `HexField::pan(true)` (∩ обрезка): площадь тяги —
    /// ниже всего, в том числе подложки.
    pub(crate) pan: Option<Rect>,
    /// Номер этого прохода (`Context::cumulative_pass_nr`): цели нажатия и
    /// наведения — по снимку изображения прошлого прохода.
    pub(crate) pass: u64,
    /// Слой списка детей класса `Tiny` (своя система координат, A8).
    pub(crate) list_layer: Option<LayerId>,
    /// Прокол углов (Ф1, `docs/RADIAL-SPIKE.md` «Этап 3»): слой над миром
    /// (HUD), где `Areas::set_state` хит-тест egui не фильтрует. Если под
    /// указателем по снимку ничего нет (ни цели, ни подложки, ни заглушки)
    /// и кнопки отпущены, виджеты, чей прямоугольник содержит указатель,
    /// регистрируются с пустым прямоугольником попадания — клик в угол
    /// прямоугольника уходит миру. Закреплённое нажатие не трогается.
    pub(crate) puncture: bool,
    /// Встроенная панель целиком вне обрезки, без AccessKit, без нажатия и
    /// фокуса (аудит A3): регистрируется только хаб — остановка Tab. Указатель
    /// до обрезанных виджетов не достаёт (egui пересекает их прямоугольник с
    /// обрезкой), дерева AccessKit нет — остальные цели ничего бы не дали.
    pub(crate) culled: bool,
}

/// Итог ввода кадра.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Interactions {
    /// Команды для `Engine::run` (в простое пуст и памяти не выделяет).
    pub(crate) cmds: Vec<Command>,
    /// Цель под указателем (по точной форме и `Response::hovered` egui —
    /// владение egui) и прямоугольник её виджета: подсветка, колесо шага
    /// (`wheel_step`, `engine::controls`), `RadialOutput::pointer_over`.
    pub(crate) hovered: Option<(TargetKey, Rect)>,
    /// Покрытие (A5): прямоугольник показанного под указателем — цели по
    /// снимку изображения прошлого прохода или подложки — **независимо** от
    /// `Response::hovered`. Источник `Areas::set_state` у HUD/popup: выводить
    /// его из наведения нельзя — наведение само зависит от прошлого
    /// состояния слоя и гаснет, пока держат нажатие на другом виджете.
    /// Покрытие — не разрешение действовать: действие требует ещё владения
    /// жестом egui (клик своего виджета) и принятия ключа моделью.
    pub(crate) covered: Option<Rect>,
    /// Идёт нажатие, начатое на нашем виджете (тяга с узла).
    pub(crate) pressing: bool,
    /// Указатель над нарисованной подложкой.
    pub(crate) over_backdrop: bool,
    /// Указатель над частью подложки вида или ленты ряда детей (R-C2).
    pub(crate) over_plate: bool,
    /// Указатель над подложкой списка детей класса `Tiny` (свой слой).
    pub(crate) over_list: bool,
    /// Указатель над видимой заглушкой (уходящий чип, сворачивающийся
    /// узел): нарисованное, поглощает без действия.
    pub(crate) over_ghost: bool,
    /// Нажатие этого кадра (любой кнопкой) досталось виджету панели — цели,
    /// подложке или закреплённому: панель его поглотила, миру оно не ушло.
    pub(crate) press_hit: bool,
    /// Клик основной кнопкой этого кадра: цель `resolve(точка нажатия)` и
    /// сама точка (шаг меняет значение по половине формы).
    pub(crate) pointer_click: Option<(TargetKey, Pos2)>,
    /// Цели, кликнутые через AccessKit `Click` (не хаб): узлы с удержанием
    /// требуют второго подтверждения (`engine::controls`). Пуст без AccessKit.
    pub(crate) ak_clicks: Vec<TargetKey>,
    /// Идёт тяга поля (R5): сдвиг от точки нажатия `pan_delta` (координаты
    /// слоя). В кадре отпускания — ещё раз, с итоговым сдвигом.
    pub(crate) panning: bool,
    /// Сдвиг указателя от точки нажатия при тяге (`total_drag_delta`).
    pub(crate) pan_delta: Vec2,
    /// Двойной клик по пустому месту площади тяги (поле — домой).
    pub(crate) pan_home: bool,
    /// Одиночный клик по пустому месту площади тяги.
    pub(crate) pan_clicked: bool,
    /// Указатель над площадью тяги (квадрат поля при `pan(true)`).
    pub(crate) over_pan: bool,
}

/// Виджет получил нажатие этого кадра (или клик, если нажатие и отпускание
/// пришли одним кадром).
fn got_press(r: &egui::Response) -> bool {
    r.is_pointer_button_down_on() || r.clicked() || r.secondary_clicked() || r.middle_clicked()
}

impl Interactions {
    /// Указатель над нарисованным панели или тяга, начатая на нём
    /// (`RadialOutput::pointer_over`).
    #[must_use]
    pub(crate) fn pointer_over(&self) -> bool {
        self.hovered.is_some()
            || self.pressing
            || self.over_backdrop
            || self.over_plate
            || self.over_list
            || self.over_ghost
            || self.over_pan
            || self.panning
    }

    /// Ключ цели под указателем.
    #[must_use]
    pub(crate) fn hovered_key(&self) -> Option<TargetKey> {
        self.hovered.map(|(k, _)| k)
    }
}

/// Состояние обхода целей кадра.
struct Pass {
    instance: Id,
    hover: Option<TargetKey>,
    /// egui наводит один из наших виджетов целей (самый верхний под
    /// указателем — наш).
    any_hovered: bool,
    /// Прямоугольник виджета цели `hover`, если она зарегистрирована.
    hover_rect: Option<Rect>,
    held: bool,
    pinned_seen: bool,
    /// egui ведёт тягу закреплённого виджета (`Response::dragged`).
    press_dragged: bool,
    /// Точка прокола (Ф1) в координатах слоя панели: виджеты этого слоя,
    /// чей прямоугольник её содержит, — без попадания.
    punct: Option<(LayerId, Pos2)>,
    out: Interactions,
}

impl Pass {
    /// Прямоугольник виджета слоя `layer` проколот (Ф1).
    fn punctured(&self, layer: LayerId, rect: Rect) -> bool {
        self.punct
            .is_some_and(|(l, p)| l == layer && rect.contains(p))
    }
}

/// Описание цели для AccessKit: `(Ui цели, Id виджета, ключ, прямоугольник)`.
/// Зовётся сразу после `interact` той же цели.
pub(crate) type Describe<'d> = dyn FnMut(&Ui, Id, TargetKey, Rect) + 'd;

/// Зарегистрировать цели последнего `Engine::run` и перевести ввод egui в
/// команды. Прямоугольники — ограничивающие формы раскладки этого кадра.
///
/// `list` — корневой `Ui` слоя списка детей класса `Tiny` (`place::list`),
/// когда список показан: его подложка и строки регистрируются в нём (тем же
/// проходом, цели те же `TargetKey::Chip`), иначе чипы — в `ui`.
pub(crate) fn register(
    ui: &mut Ui,
    mut list: Option<&mut Ui>,
    engine: &Engine,
    mem: &mut InputMemory,
    instance: Id,
    opts: &InputOptions,
    describe: &mut Describe<'_>,
) -> Interactions {
    let hover = ui
        .input(|i| i.pointer.hover_pos())
        .and_then(|g| resolve_global(ui, engine, opts, g));
    let shown = engine.presentation();
    let covered = cover(ui, engine, opts, hover);
    // Над подложкой списка (свой слой, его покрытие — сама подложка) и в
    // слое списка прокола нет.
    let over_card = engine.list().is_some_and(|l| {
        ui.input(|i| i.pointer.hover_pos())
            .and_then(|g| surface_points(ui.ctx(), ui.layer_id(), opts.list_layer, g))
            .is_some_and(|(_, lp)| l.card.contains(lp))
    });
    let punct = (opts.puncture
        && covered.is_none()
        && !over_card
        && mem.press.is_none()
        && !ui.input(|i| i.pointer.any_down()))
    .then(|| layer_pointer(ui))
    .flatten()
    .map(|p| (ui.layer_id(), p));
    let mut pass = Pass {
        punct,
        instance,
        hover,
        any_hovered: false,
        hover_rect: None,
        held: false,
        pinned_seen: false,
        press_dragged: false,
        out: Interactions::default(),
    };

    // Площадь тяги поля — самой первой (ниже подложки и целей).
    if let Some(rect) = opts.pan.filter(|r| r.is_positive()) {
        let id = pan_area_id(instance);
        let r = ui.interact(rect, id, node_sense());
        pass.out.over_pan = r.contains_pointer();
        pass.out.press_hit |= got_press(&r);
        pass.out.pan_home = r.double_clicked();
        pass.out.pan_clicked = r.clicked_by(PointerButton::Primary) && !pass.out.pan_home;
        let down = r.is_pointer_button_down_on() || r.dragged();
        pass.held |= down;
        if down && mem.press.is_none() {
            mem.press = Some(press_of(ui, id, rect, None, true));
        }
        if mem.press.is_some_and(|p| p.widget == id) {
            pass.pinned_seen = true;
            pass.press_dragged |= r.dragged();
        }
    }

    // Подложка — первой: виджеты, зарегистрированные позже, лежат выше.
    if let Some(rect) = opts.backdrop {
        let r = ui.interact(rect, instance.with("egui-radial.backdrop"), node_sense());
        pass.out.over_backdrop = r.hovered();
        pass.out.press_hit |= got_press(&r);
    }

    // Части подложки вида (R-C2) — первыми среди форм вида: всё, что выше,
    // их перекрывает; нажатие на них поглощается без действия.
    // Лента детей с полным контуром (ряд веера, ступень колеса) накрывает
    // подложку вида целиком: части подложки тогда не регистрируются дважды.
    let kids_shown = engine.list().is_none() && shown.chips.iter().any(crate::present::Pose::shown);
    let full_kid_plate = kids_shown && engine.child_deco().plate.is_some();
    let shown_plate = shown.backdrop && !opts.hub_only && !full_kid_plate;
    if shown_plate {
        for (i, part) in engine.backdrop().parts.iter().enumerate() {
            let id = instance.with(("egui-radial.plate", i));
            plate(ui, &mut pass, id, part);
        }
    }
    // Лента детей (ряд веера, ступень колеса под плитками, R-C2) — тоже
    // внизу, до хаба и мест: её части — клинья из хаба или центра колеса, и
    // их прямоугольники накрывают места; выше мест egui отдавал бы нажатие
    // на сектор ленте (верхний виджет под указателем), и нажатие не
    // закреплялось на цели (жест с сектора, клик по сектору под плитками).
    // У списка `Tiny` ленты нет.
    if kids_shown && !opts.hub_only {
        for (i, part) in engine.child_deco().plate_parts.iter().enumerate() {
            let id = instance.with(("egui-radial.kid-plate", i));
            plate(ui, &mut pass, id, part);
        }
    }

    // Сворачивающиеся к хабу узлы (только хаб — цель), пока видны, —
    // заглушки ниже хаба: нарисованное поглощает без действия (§7.9).
    if opts.hub_only {
        for (i, pose) in shown.slots.iter().enumerate() {
            if pose.shown() {
                let id = instance.with(("egui-radial.ghost.slot", i));
                ghost(ui, engine, mem, opts, &mut pass, id, pose.shape);
            }
        }
    }

    // Хаб — ниже мест. Невидимый хаб `HubKind::FocusOnly` (R9) — только
    // остановка Tab: без фокусируемости его нет вовсе; указатель его не
    // видит (ниже), клик мышью достаётся клетке или миру.
    let decor = engine.decor();
    if opts.culled {
        // Только остановка Tab (фокус клавиатуры доходит и до панели за
        // краем прокрутки); хаб без фокусируемости — ничего.
        if opts.hub_focusable {
            target(
                ui,
                engine,
                mem,
                opts,
                &mut pass,
                (TargetKey::Hub, decor.hub, !shown.hub),
                describe,
            );
        }
        return pass.out;
    }
    if decor.kind != HubKind::FocusOnly || opts.hub_focusable {
        // Невидимый хаб — якорь фокуса клавиатуры (A10): чувство
        // `focusable_noninteractive` (без клика и тяги — попадание egui его
        // не видит, fake-click Enter/Space не делает; Enter/Space разбирает
        // [`target`] сам). Пустой прямоугольник попадания (`clip ∩ rect` с
        // `Rect::NOTHING`) — чтобы он и не наводился: иначе над пустой
        // центральной позицией `hovered` якоря путал бы наведение. Интерес к
        // фокусу у egui от прямоугольника не зависит (`create_widget`);
        // AccessKit видит форму клетки (`rect`).
        let clip = ui.clip_rect();
        if decor.kind == HubKind::FocusOnly {
            ui.set_clip_rect(Rect::NOTHING);
        }
        // Хаб popup в первом кадре открытия ещё не показан (A1).
        let hidden = !shown.hub;
        target(
            ui,
            engine,
            mem,
            opts,
            &mut pass,
            (TargetKey::Hub, decor.hub, hidden),
            describe,
        );
        ui.set_clip_rect(clip);
    }
    if !opts.hub_only {
        let frame = engine.frame();
        for (i, pose) in shown.slots.iter().enumerate() {
            if let Some(key) = Target::Slot(i).key(frame) {
                let t = (key, pose.shape, !pose.shown());
                target(ui, engine, mem, opts, &mut pass, t, describe);
            }
        }
        // Чипы — вложенная группа под раскрытым узлом. Узел уже описан выше,
        // поэтому у группы верный родитель. Без AccessKit группа не нужна
        // (`accesskit_node_builder` тогда отвечает `None`) и не создаётся.
        let parent = frame
            .open
            .map(|id| widget_id(instance, TargetKey::Node(id)));
        if let (Some(lui), Some(l)) = (list.as_deref_mut(), engine.list()) {
            // Подложка списка — первой в его слое: поглощает нажатие между
            // строками и под ними; строки выше неё. Не показанная — без
            // попадания.
            let card = instance.with("egui-radial.list.card");
            let r = interact_shown(lui, l.card, card, node_sense(), shown.list_card);
            pass.out.over_list = r.hovered() || r.contains_pointer();
            pass.out.press_hit |= got_press(&r);
            for (j, pose) in shown.chips.iter().enumerate() {
                // Строки за краем видимой части не регистрируются (кроме
                // небольших списков: AccessKit видит все строки; строка за
                // краем не показана — без попадания).
                if !pose.shape.bounds().intersects(l.viewport) && shown.chips.len() > LIST_A11Y_ALL
                {
                    continue;
                }
                if let Some(key) = Target::Chip(j).key(frame) {
                    let t = (key, pose.shape, !pose.shown());
                    target(lui, engine, mem, opts, &mut pass, t, describe);
                }
            }
        }
        let in_list = list.is_some() && engine.list().is_some();
        let mut group = parent
            .filter(|_| !in_list)
            .filter(|_| !engine.chip_shapes().is_empty())
            .filter(|&p| ui.ctx().accesskit_node_builder(p, |_| ()).is_some())
            .map(|p| {
                ui.new_child(
                    UiBuilder::new()
                        .id_salt("egui-radial.chips")
                        .max_rect(ui.max_rect())
                        .accessibility_parent(p)
                        .accessibility_role(Role::Group),
                )
            });
        let cui: &mut Ui = match group.as_mut() {
            Some(g) => g,
            None => ui,
        };
        for (j, pose) in shown.chips.iter().enumerate() {
            if in_list {
                break;
            }
            if let Some(key) = Target::Chip(j).key(frame) {
                let t = (key, pose.shape, !pose.shown());
                target(cui, engine, mem, opts, &mut pass, t, describe);
            }
        }
    }

    // Уходящие чипы (A2), пока видны, — заглушки поверх всего (рисуются
    // поверх чипов): поглощают без действия.
    for &(id, _, pose) in &shown.exits {
        if pose.shown() {
            let gid = instance.with(("egui-radial.ghost", id));
            ghost(ui, engine, mem, opts, &mut pass, gid, pose.shape);
        }
    }

    // Закреплённый виджет, чьей цели в кадре нет: держим его до отпускания,
    // результат — без действия (ключа нет в свежем кадре).
    if let Some(p) = mem.press
        && !pass.pinned_seen
    {
        let r = ui.interact(p.rect, p.widget, node_sense());
        pass.held |= r.is_pointer_button_down_on() || r.dragged();
        pass.press_dragged |= r.dragged();
        pass.out.press_hit |= got_press(&r);
    }
    if opts.pan.is_some() {
        pan(ui, mem, &mut pass);
    }
    if !pass.held {
        mem.press = None;
    }
    // Углы ограничивающих прямоугольников: у сот прямоугольник соседа,
    // зарегистрированного позже, накрывает верхний и нижний углы клетки, и
    // egui наводит его виджет, хотя под указателем — другая наша цель. Раз
    // самый верхний виджет под указателем — наш, чужого слоя и виджета выше
    // нет: наведена цель `resolve`. Пока держат нажатие на нашем виджете —
    // как у egui, только он (соседи во время тяги не подсвечиваются).
    if pass.out.hovered.is_none()
        && pass.any_hovered
        && !pass.held
        && let (Some(key), Some(rect)) = (pass.hover, pass.hover_rect)
    {
        pass.out.hovered = Some((key, rect));
    }
    pass.out.pressing = mem.press.is_some();
    pass.out.covered = covered;
    if pass.out.panning {
        // Пассивный ввод на время тяги (R6, С9): тянущийся виджет egui
        // наводит — подсветку гасим.
        pass.out.hovered = None;
    }
    pass.out
}

/// Часть подложки или ленты (R-C2): виджет `CLICK | DRAG` на её
/// прямоугольнике без цели и без описания — поглощает нажатие; что под
/// точкой нажатия, решает снимок (угол прямоугольника над местом — место).
/// «Над подложкой» — по форме части (выше неё лежат виджеты мест, egui
/// наводит их, а не часть) и только если слой панели под указателем верхний.
fn plate(ui: &mut Ui, pass: &mut Pass, id: Id, part: &Poly) {
    let rect = part.bounds();
    if !rect.is_positive() {
        return;
    }
    let punct = pass.punctured(ui.layer_id(), rect);
    let r = interact_shown(ui, rect, id, node_sense(), !punct);
    pass.out.over_plate |=
        r.contains_pointer() && layer_pointer(ui).is_some_and(|p| part.contains(p));
    pass.out.press_hit |= got_press(&r);
}

/// Покрытие указателя (A5): форма показанной цели `hover` (без строк списка
/// — у списка свой слой и своё состояние) по снимку прошлого прохода, иначе
/// подложка, если указатель в её квадрате (она поглощает весь квадрат).
fn cover(ui: &Ui, engine: &Engine, opts: &InputOptions, hover: Option<TargetKey>) -> Option<Rect> {
    let target = hover
        .filter(|&k| !(engine.list().is_some() && matches!(k, TargetKey::Chip(_))))
        .and_then(|k| engine.seen_shape(opts.pass, k))
        .map(|s| s.bounds());
    target.or_else(|| {
        let p = layer_pointer(ui)?;
        engine
            .seen_absorber(opts.pass, p)
            .or_else(|| opts.backdrop.filter(|b| b.contains(p)))
    })
}

/// Закрепить нажатие этого кадра на виджете `widget`.
fn press_of(ui: &Ui, widget: Id, rect: Rect, target: Option<TargetKey>, pannable: bool) -> Press {
    let origin_screen = ui.input(|i| i.pointer.press_origin());
    let origin = origin_screen.and_then(|p| to_layer(ui.ctx(), ui.layer_id(), p));
    Press {
        widget,
        rect,
        target,
        origin,
        origin_screen,
        pannable,
        panning: false,
    }
}

/// Решение тяги поля (R5, С1–С3) и её сдвиг. Зовётся после регистрации,
/// до сброса отпущенного нажатия: в кадре отпускания решённая тяга отдаёт
/// итоговый сдвиг от сохранённой точки нажатия.
fn pan(ui: &Ui, mem: &mut InputMemory, pass: &mut Pass) {
    let Some(p) = mem.press.as_mut() else {
        return;
    };
    let (latest, max_click) = (
        ui.input(|i| i.pointer.latest_pos()),
        ui.ctx().options(|o| o.input_options.max_click_dist),
    );
    let moved = match (latest, p.origin_screen) {
        (Some(a), Some(b)) => a - b,
        _ => Vec2::ZERO,
    };
    if !p.panning && p.pannable && pass.held && pass.press_dragged && moved.length() > max_click {
        p.panning = true;
        p.target = None;
    }
    if p.panning {
        // Сдвиг в координатах слоя: точка под рукой сейчас минус точка
        // нажатия (обе — по преобразованию своего кадра: смена преобразования
        // посреди тяги держит под рукой ту же точку поля).
        let now = latest.and_then(|g| to_layer(ui.ctx(), ui.layer_id(), g));
        pass.out.panning = true;
        pass.out.pan_delta = match (now, p.origin) {
            (Some(a), Some(b)) => a - b,
            _ => Vec2::ZERO,
        };
    }
}

/// Виджет `id` на `rect`; не показанный (`shown = false`) — с пустым
/// прямоугольником попадания (обрезка `Rect::NOTHING` на время `interact`):
/// указатель его не видит и не наводит, а фокус, AccessKit и закреплённое
/// нажатие живут по `Id`.
fn interact_shown(ui: &mut Ui, rect: Rect, id: Id, sense: Sense, shown: bool) -> egui::Response {
    if shown {
        return ui.interact(rect, id, sense);
    }
    let clip = ui.clip_rect();
    ui.set_clip_rect(Rect::NOTHING);
    let r = ui.interact(rect, id, sense);
    ui.set_clip_rect(clip);
    r
}

/// Одна цель `(ключ, показанная форма, ещё не показана)`: регистрация,
/// закрепление нажатия, фильтр клика, описание для AccessKit.
fn target(
    ui: &mut Ui,
    engine: &Engine,
    mem: &mut InputMemory,
    opts: &InputOptions,
    pass: &mut Pass,
    (key, shape, hidden): (TargetKey, Shape, bool),
    describe: &mut Describe<'_>,
) {
    let id = widget_id(pass.instance, key);
    // Обрезка раскладки (R12): виджет — только на видимой части места;
    // целиком за краем — не регистрируется (хаб класса `Hub` и чипы не
    // обрезаются).
    let clip = match key {
        TargetKey::Chip(_) | TargetKey::ChipMore => None,
        TargetKey::Hub => engine
            .clip()
            .filter(|_| engine.decor().kind == HubKind::FocusOnly),
        _ => engine.clip(),
    };
    let rect = match clip {
        Some(c) => {
            let r = shape.bounds().intersect(c);
            match (r.is_positive(), key) {
                (true, _) => r,
                // Невидимый хаб — остановка Tab: остаётся и тогда, когда
                // центральная клетка ушла за край (мышью он не цель).
                (false, TargetKey::Hub) => Rect::from_center_size(c.center(), egui::Vec2::ZERO),
                (false, _) => return,
            }
        }
        None => shape.bounds(),
    };
    let focus_only = engine.decor().kind == HubKind::FocusOnly;
    let anchor = key == TargetKey::Hub && focus_only;
    let sense = if anchor {
        Sense::focusable_noninteractive()
    } else if key == TargetKey::Hub {
        hub_sense(opts.hub_focusable)
    } else {
        node_sense()
    };
    let hidden = hidden || pass.punctured(ui.layer_id(), rect);
    let r = interact_shown(ui, rect, id, sense, !hidden);
    describe(ui, id, key, rect);
    // `hovered`, а не `contains_pointer`: пока тянут другой виджет, соседи не
    // подсвечиваются.
    if r.hovered() && pass.hover == Some(key) {
        pass.out.hovered = Some((key, rect));
    }
    if pass.hover == Some(key) {
        pass.hover_rect = Some(rect);
    }
    let pannable = matches!(
        key,
        TargetKey::Node(_) | TargetKey::Nav | TargetKey::Free(_)
    );
    let clicked = pointer_part(ui, engine, mem, opts, pass, (id, rect, pannable), &r);

    let fired = if anchor {
        // Якорь фокуса: Enter/Space в фокусе — к roving-цели (как fake-click
        // egui у кнопки: по `key_pressed`, без поглощения — удержание
        // `engine::controls` начинается по тому же событию нажатия). Без
        // roving-цели и для AccessKit (`Click` у якоря нет) — ничего.
        let keyed = ui.memory(|m| m.has_focus(id))
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        opts.roving.filter(|&t| keyed && t != TargetKey::Hub)
    } else if let Some(t) = clicked {
        t
    } else if r.clicked() {
        // AccessKit `Click` или Enter/Space на хабе в фокусе — без точки.
        // Enter/Space при текущей roving-цели относится к ней, не к хабу.
        let accesskit = ui.input(|i| i.has_accesskit_action_request(id, Action::Click));
        match (key, opts.roving) {
            (TargetKey::Hub, Some(t)) if !accesskit => Some(t),
            _ => {
                if accesskit && key != TargetKey::Hub {
                    pass.out.ak_clicks.push(key);
                }
                Some(key)
            }
        }
    } else {
        None
    };
    fire(opts, pass, fired);
}

/// Команда цели `fired` (выключенная панель — без команд).
fn fire(opts: &InputOptions, pass: &mut Pass, fired: Option<TargetKey>) {
    if let Some(t) = fired
        && opts.enabled
    {
        pass.out.cmds.push(match t {
            TargetKey::Hub => Command::HubPress,
            t => Command::Activate(t),
        });
    }
}

/// Указатель у зарегистрированного виджета `(id, rect, с него тянут поле)`:
/// поглощение, закрепление нажатия, клик основной кнопкой. Цель нажатия —
/// по снимку показанного в точке нажатия (не по тому, какой из наших
/// виджетов egui назвал кликнутым). `Some(цель)` — клик основной кнопкой
/// (цель `None` — поглощён без действия).
fn pointer_part(
    ui: &Ui,
    engine: &Engine,
    mem: &mut InputMemory,
    opts: &InputOptions,
    pass: &mut Pass,
    (id, rect, pannable): (Id, Rect, bool),
    r: &egui::Response,
) -> Option<Option<TargetKey>> {
    pass.out.press_hit |= got_press(r);
    if mem.press.is_some_and(|p| p.widget == id) {
        pass.pinned_seen = true;
    }
    pass.any_hovered |= r.hovered();
    let down = r.is_pointer_button_down_on() || r.dragged();
    pass.held |= down;
    if down && mem.press.is_none() {
        let mut press = press_of(ui, id, rect, None, pannable);
        press.target = press
            .origin_screen
            .and_then(|g| resolve_global(ui, engine, opts, g));
        mem.press = Some(press);
        // Закреплённый этим кадром виджет уже зарегистрирован: повторно (в
        // корне панели) его не регистрировать — у строки списка другой слой.
        pass.pinned_seen = true;
    }
    if mem.press.is_some_and(|p| p.widget == id) {
        pass.press_dragged |= r.dragged();
    }
    if !r.clicked_by(PointerButton::Primary) {
        return None;
    }
    // Нажатие и отпускание в одном кадре (тап): нажатие не успели
    // закрепить — берём точку клика (она в пределах `max_click_dist`).
    let (t, at) = match mem.press.take() {
        Some(p) => (p.target, p.origin),
        None => {
            // `interact_pointer_pos` уже в координатах слоя виджета
            // (половина шага); цель — по экранной точке.
            let at = r.interact_pointer_pos();
            let g = ui.input(|i| i.pointer.interact_pos());
            (g.and_then(|g| resolve_global(ui, engine, opts, g)), at)
        }
    };
    if let (Some(t), Some(at)) = (t, at) {
        pass.out.pointer_click = Some((t, at));
    }
    Some(t)
}

/// Заглушка видимого нецелевого (уходящий чип, сворачивающийся узел, §7.9):
/// виджет показанной формы `shape` без описания AccessKit. Нажатие на ней
/// поглощается; цель (если под точкой нажатия по снимку всё-таки цель —
/// например, угол ограничивающего прямоугольника над соседом) — как у
/// любого нашего виджета.
fn ghost(
    ui: &mut Ui,
    engine: &Engine,
    mem: &mut InputMemory,
    opts: &InputOptions,
    pass: &mut Pass,
    id: Id,
    shape: Shape,
) {
    let mut rect = shape.bounds();
    if let Some(c) = engine
        .clip()
        .filter(|_| !matches!(shape, Shape::Pill { .. } | Shape::Chamfer { .. }))
    {
        rect = rect.intersect(c);
    }
    if !rect.is_positive() {
        return;
    }
    let punct = pass.punctured(ui.layer_id(), rect);
    let r = interact_shown(ui, rect, id, node_sense(), !punct);
    pass.out.over_ghost |= r.hovered();
    let clicked = pointer_part(ui, engine, mem, opts, pass, (id, rect, false), &r);
    fire(opts, pass, clicked.flatten());
}

/// Цель в экранной точке `g` по точным формам изображения прошлого прохода
/// (A1, спайк С7) с учётом «только хаб»: места и хаб — в координатах слоя
/// панели (`ui`), строки списка — своего слоя (A8).
fn resolve_global(ui: &Ui, engine: &Engine, opts: &InputOptions, g: Pos2) -> Option<TargetKey> {
    // Слой корня панели: у строк списка `ui` — слой списка, не панели.
    let panel = engine.panel_layer().unwrap_or(ui.layer_id());
    let (p, l) = surface_points(ui.ctx(), panel, opts.list_layer, g)?;
    engine
        .resolve_seen(opts.pass, p, l)
        .filter(|&k| !opts.hub_only || k == TargetKey::Hub)
}

#[cfg(test)]
mod tests {
    use egui::{Key, Modifiers, Pos2, Vec2, Visuals, pos2, vec2};
    use egui_test_rig::{Rig, ev};

    use super::*;
    use crate::arrange::{Arrangement, HexRing, OrbitArrangement, Params, scaled_style};
    use crate::engine::frame::FrameInput;
    use crate::model::{Node, Radial, RadialId};
    use crate::present::Timing;
    use crate::state::RadialState;
    use crate::style::RadialStyle;

    const C: Pos2 = Pos2::new(300.0, 300.0);

    fn radial() -> Radial<'static, u32> {
        Radial::new()
            .node(Node::new("a", 1).id("a"))
            .node(Node::new("b", 2).id("b"))
            .node(Node::new("c", 3).id("c"))
            .node(Node::new("d", 4).id("d"))
    }

    /// Кадр: движок по свежему кадру + регистрация с `roving_index`.
    fn run(
        ui: &mut Ui,
        engine: &mut Engine,
        mem: &mut InputMemory,
        roving: Option<TargetKey>,
    ) -> Interactions {
        run_on(ui, &OrbitArrangement, engine, mem, roving, true)
    }

    /// То же на раскладке `arr` с заданной фокусируемостью хаба.
    fn run_on(
        ui: &mut Ui,
        arr: &dyn Arrangement,
        engine: &mut Engine,
        mem: &mut InputMemory,
        roving: Option<TargetKey>,
        hub_focusable: bool,
    ) -> Interactions {
        let style = scaled_style(&RadialStyle::from_visuals(&Visuals::dark()), 480.0);
        let square = Rect::from_center_size(C, Vec2::splat(480.0));
        let params = Params {
            center: C,
            diameter: 480.0,
            style: &style,
            collapsed: false,
            chip_bounds: square,
            list_bounds: square,
            pan: Vec2::ZERO,
            positions: &[],
            hub_class: false,
            chip_width: None,
            scale: 1.0,
            quadrant: crate::arrange::Quadrant::default(),
            children: crate::arrange::ChildrenStyle::default(),
            plate: true,
            wheel: crate::arrange::wheel::WheelGeom::default(),
            count: 0,
        };
        let (r, mut st, mut events) = (radial(), RadialState::default(), Vec::new());
        let fin = FrameInput::new(8, "");
        let _ = engine.run(arr, &params, &r, &mut st, &fin, &[], &mut events);
        let pass = ui.ctx().cumulative_pass_nr();
        let opts = InputOptions {
            hub_only: false,
            enabled: true,
            hub_focusable,
            roving,
            backdrop: None,
            pan: None,
            pass,
            list_layer: None,
            puncture: false,
            culled: false,
        };
        // Без рисования: позы у цели, снимок «нарисованного» — после.
        engine.present(&Timing::settled(), square, false);
        let io = register(ui, None, engine, mem, inst(), &opts, &mut |_, _, _, _| {});
        engine.seal(pass);
        io
    }

    /// Невидимый хаб (R9): без фокусируемости не регистрируется; Enter на нём
    /// в фокусе — к roving-цели, без неё — ничего (не `HubPress`).
    #[test]
    fn focus_only_hub_registers_when_focusable_and_forwards_enter() {
        let hub_id = widget_id(inst(), TargetKey::Hub);
        let fo = HexRing::focus_only();
        // Нефокусируемый — виджета хаба нет.
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let (mut engine, mut mem) = (Engine::default(), InputMemory::default());
        for _ in 0..2 {
            let _ = rig.frame(vec![], |ui| {
                let _ = run_on(ui, &fo, &mut engine, &mut mem, None, false);
            });
        }
        assert!(rig.ctx().read_response(hub_id).is_none());

        let b = TargetKey::Node(RadialId::new("b"));
        for (roving, want) in [(None, vec![]), (Some(b), vec![Command::Activate(b)])] {
            let rig = Rig::new([600.0, 600.0]).warmed_up();
            let (mut engine, mut mem) = (Engine::default(), InputMemory::default());
            let _ = rig.frame(vec![], |ui| {
                let _ = run_on(ui, &fo, &mut engine, &mut mem, roving, true);
                ui.memory_mut(|m| m.request_focus(hub_id));
            });
            assert!(rig.ctx().read_response(hub_id).is_some());
            // Якорь фокуса указателя не видит вовсе: ни попадания, ни
            // наведения над своей формой (A10, пустой прямоугольник попадания).
            let at = engine.decor().hub.bounds().center();
            let _ = rig.frame(vec![egui::Event::PointerMoved(at)], |ui| {
                let _ = run_on(ui, &fo, &mut engine, &mut mem, roving, true);
            });
            let r = rig.ctx().read_response(hub_id).expect("якорь");
            assert!(!r.contains_pointer() && !r.hovered(), "{r:?}");
            assert_eq!(r.sense, Sense::focusable_noninteractive());
            let mut got = Interactions::default();
            let _ = rig.frame(ev::key(Key::Enter, Modifiers::NONE), |ui| {
                got = run_on(ui, &fo, &mut engine, &mut mem, roving, true);
            });
            assert_eq!(got.cmds, want, "roving {roving:?}");
        }
    }

    fn inst() -> Id {
        Id::unique("egui-radial.input-tests")
    }

    /// Проверка преобразования — обе оси сдвига, конечный положительный
    /// масштаб (`TSTransform::is_valid` egui 0.37 `translation.y` не смотрит).
    #[test]
    fn valid_transform_checks_both_axes() {
        let ok = TSTransform::new(vec2(3.0, -4.0), 1.5);
        assert!(valid_transform(ok));
        for bad in [
            TSTransform::new(vec2(f32::NAN, 0.0), 1.0),
            TSTransform::new(vec2(0.0, f32::NAN), 1.0),
            TSTransform::new(vec2(0.0, f32::INFINITY), 1.0),
            TSTransform::new(vec2(f32::NEG_INFINITY, 0.0), 1.0),
            TSTransform::new(Vec2::ZERO, 0.0),
            TSTransform::new(Vec2::ZERO, -2.0),
            TSTransform::new(Vec2::ZERO, f32::NAN),
            TSTransform::new(Vec2::ZERO, f32::INFINITY),
        ] {
            assert!(!valid_transform(bad), "{bad:?}");
        }
        assert!(
            TSTransform::new(vec2(0.0, f32::NAN), 1.0).is_valid(),
            "egui 0.37 is_valid не видит NaN по y — проверка своя"
        );
    }

    /// Enter на хабе в фокусе: без roving-узла — нажатие хаба, с ним — выбор
    /// этого узла.
    #[test]
    fn enter_on_focused_hub_goes_to_roving_node_when_present() {
        for (roving, want) in [
            (None, Command::HubPress),
            (Some(TargetKey::Hub), Command::HubPress),
            (
                Some(TargetKey::Node(RadialId::new("b"))),
                Command::Activate(TargetKey::Node(RadialId::new("b"))),
            ),
        ] {
            let rig = Rig::new([600.0, 600.0]).warmed_up();
            let (mut engine, mut mem) = (Engine::default(), InputMemory::default());
            let hub_id = widget_id(inst(), TargetKey::Hub);
            let _ = rig.frame(vec![], |ui| {
                let _ = run(ui, &mut engine, &mut mem, roving);
                ui.memory_mut(|m| m.request_focus(hub_id));
            });
            let mut got = Interactions::default();
            let _ = rig.frame(ev::key(Key::Enter, Modifiers::NONE), |ui| {
                got = run(ui, &mut engine, &mut mem, roving);
            });
            assert_eq!(got.cmds, [want], "roving {roving:?}");
        }
    }

    /// Наведённая цель отдаётся с прямоугольником своего виджета.
    #[test]
    fn hovered_target_comes_with_widget_rect() {
        let rig = Rig::new([600.0, 600.0]).warmed_up();
        let (mut engine, mut mem) = (Engine::default(), InputMemory::default());
        let top = pos2(300.0, 300.0 - 124.0);
        let _ = rig.frame(vec![], |ui| {
            let _ = run(ui, &mut engine, &mut mem, None);
        });
        let mut got = Interactions::default();
        let _ = rig.frame(vec![egui::Event::PointerMoved(top)], |ui| {
            got = run(ui, &mut engine, &mut mem, None);
        });
        let rect = Rect::from_center_size(top, vec2(50.0, 50.0));
        assert_eq!(
            got.hovered,
            Some((TargetKey::Node(RadialId::new("a")), rect))
        );
        assert!(got.pointer_over());
    }
}
