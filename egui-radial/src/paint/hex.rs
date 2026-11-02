//! Рисование сот (спека §9.2, R2, R10, R12, R14, R15): вид `HexOrbit` —
//! трек через центры клеток, соты, заглушки свободных позиций, карточка
//! хаба; вид `HexField` — соты и заглушки поля, обрезанные квадратом панели,
//! дальние клетки мельче и бледнее значком и подписью (фон и контур те же),
//! в классе `Hub` — кнопка-хаб.
//!
//! Подпись соты (R2) — в столбце «значок над подписью» по центру клетки;
//! ширина подписи — сколько позволяет шестигранник на высоте её чернил
//! (форма книзу сужается): чернила не ближе [`LABEL_PAD`] к контуру или к
//! полосе прогресса, лишнее — многоточием.
//!
//! Соты — плоские шестигранники «острием вверх» на 93 % клетки (зазор между
//! сотами одинаковый; попадание — вся клетка). Состояния — только цветом
//! внутри формы: наведение — `node_bg_hover` и `fg_hover`, выбор и
//! совпадение — контур `accent`, фокус — контур `focus_ring`; контур — 1 pt
//! внутри, внешний край растушёвки — край нарисованной соты. Заливок акцентом
//! и свечений нет.
//!
//! Заливки и контуры всех сот кадра — один `epaint::Mesh` через
//! переиспользуемый `epaint::tessellator::Path` (R15, спайк этапа 2 (д)):
//! выделений за кадр не больше от числа сот. Пунктир заглушек — отрезками
//! `Painter::line_segment` (тоже без выделений).
//!
//! Лупа поля (R3, R4, R15): картинка клетки — `placed(форма, центр + сдвиг
//! лупы + параллакс, S·0,93·приглушение·масштаб лупы)`; хит, раскладка,
//! регистрация и AccessKit её не видят. «Неподнятые» клетки (`g < 0,05`)
//! рисуются как без лупы: заглушки, один меш, лица; «поднятые» — каждая своим
//! мешем и своим лицом поверх, по возрастанию `g`, так что сота под
//! указателем лежит целиком поверх соседей (их значки и бейджи на неё не
//! лезут). Поднятая заглушка заслоняет то, что под ней, подложкой `bg`
//! (плотность растёт с `g`). Меши — из пула [`HexPaint`]: кадр egui отпускает
//! их до следующего прохода, и буферы переиспользуются без выделений.

use std::sync::Arc;

use egui::emath::GuiRounding as _;
use egui::emath::easing;
use egui::epaint::tessellator::Path;
use egui::epaint::{ColorMode, Mesh, PathShape, PathStroke};
use egui::{Color32, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, vec2};

use super::status::status_texts;
use super::text::{
    STEPPER_SIDE, badge, badge_half, font_size, icon_galley, icon_ink, icon_ink_galley,
    stepper_face, stepper_sign_size,
};
use super::{
    BUMP_AMP, DIM, Labels, NODE_DISABLED_BG, PaintInput, Scene, TEXT_BACK, TEXT_MORE, Timing,
    focus_outline, hold_of, mul, toggle_mark,
};
use crate::arrange::{
    HEX_DRAW, HEX_ORBIT_CELLS, HUB_HEX_K, HubKind, LENS_SECS, Lens, far, lens, parallax,
};
use crate::engine::Engine;
use crate::engine::frame::{Item, ItemKind, TargetKey};
use crate::engine::live::{self, Live, LiveKey, LiveMemory, LiveTimes};
use crate::geom::{Class, Shape};
use crate::model::{Badge, NodeData, NodeKind};
use crate::view::ViewKind;
use smallvec::SmallVec;

/// `cos 30°`: апофема шестигранника — `s · COS30`.
const COS30: f32 = 0.866_025_4;
/// `√3`: ширина шестигранника — `√3 · s`.
const SQRT_3: f32 = 1.732_050_8;
/// Толщина контура соты, pt (целиком внутри формы).
const STROKE: f32 = 1.0;
/// Подпись соты (R2, `lb2` макета): 10 pt при 480, не уже 8 pt; ширина —
/// до 0,85 клетки.
const LABEL_SIZE: f32 = 10.0;
const LABEL_MIN: f32 = 8.0;
const LABEL_W: f32 = 0.85;
/// Запас чернил подписи до внутреннего края контура (или полосы прогресса),
/// pt — по апофеме, то есть до ближайшей стороны шестигранника.
const LABEL_PAD: f32 = 1.5;
/// Зазор между чернилами значка и прописными подписи, pt при 480 (макет:
/// столбец «значок 20 + 2 + подпись 10» — между чернилами 2–3 pt).
const LABEL_GAP: f32 = 2.5;
/// Подпись короче стольких кеглей (две буквы и многоточие) не рисуется:
/// название есть в строке состояния (карточке хаба).
const LABEL_MIN_EMS: f32 = 2.2;
/// Попыток подобрать ширину подписи (обычно хватает одной-двух).
const LABEL_FIT_TRIES: usize = 6;
/// Прогресс — по контуру соты: полоса 2 pt, средняя линия — внутри формы на
/// контур (1 pt) + зазор 0,75 pt + полполосы: контур соты и фокуса (1 pt у
/// края) с прогрессом не сливаются и не перекрываются.
const PROGRESS_W: f32 = 2.0;
const PROGRESS_INSET: f32 = STROKE + PROGRESS_GAP + 0.5 * PROGRESS_W;
/// Зазор между контуром соты (фокуса) и полосой прогресса, pt.
const PROGRESS_GAP: f32 = 0.75;
/// Дорожка прогресса — слабый тон `line` (видна и при 0 %).
const PROGRESS_TRACK: f32 = 0.45;
/// Подписи — только у сот не меньше этой стороны, pt: в мелкой соте значок
/// и подпись не помещаются друг под другом (название есть в карточке).
const LABEL_MIN_SIDE: f32 = 26.0;
/// Отметка переключателя — ниже центра на долю стороны соты.
const TOGGLE_DY: f32 = 0.63;
/// Высота значка в столбце с подписью — доля размера значка (чернила
/// глифов Material — 0,75–0,85 кегля).
const ICON_INK: f32 = 0.75;
/// Зазор бейджа (с его кольцом-вырезом) до края клетки — середины зазора
/// между сотами, pt.
const BADGE_PAD: f32 = 0.5;
/// Наименьший зазор бейджа до чернил значка, pt.
const BADGE_ICON_GAP: f32 = 1.0;
/// Бейдж соты уменьшается ради значка не больше, чем до этой доли.
const BADGE_MIN_K: f32 = 0.7;
/// Бейдж под поднятой соседней сотой гаснет целиком, зайдя под неё на
/// столько, pt.
const BADGE_COVER_FADE: f32 = 3.0;
/// Пунктир заглушки: штрих 3 и промежуток 4 pt при 480.
const DASH: f32 = 3.0;
const GAP: f32 = 4.0;
/// «+» свободного слота: полудлина луча, pt при 480.
const PLUS_ARM: f32 = 6.5;
/// Заливка наведённого слота — доля `node_bg_hover`.
const SLOT_HOVER_FILL: f32 = 0.5;
/// Карточка хаба: название 12,5 pt и подсказка 10 pt при 480, ширина текста
/// до 84 pt, зазор между строками 2 pt (макет `.hubcard`).
const CARD_TITLE: f32 = 12.5;
const CARD_HINT: f32 = 10.0;
const CARD_W: f32 = 84.0;
const CARD_GAP: f32 = 2.0;
/// Карточка хаба: поля текста от вертикальных рёбер, pt при 480.
const CARD_PAD: f32 = 6.0;
/// Плюс свёрнутой карточки без значка: полудлина луча, pt при 480.
const CARD_PLUS: f32 = 9.0;
/// Значок свёрнутой карточки — доля её апофемы (20 pt при 480: карточка
/// 1,75·34 на 93 %).
const CARD_ICON_K: f32 = 20.0 / (HUB_HEX_K * 34.0 * HEX_DRAW * COS30);
/// Значок кнопки-хаба класса `Hub` — доля её апофемы (у кнопки шириной
/// 48 pt — кегль 20, как у значков сот при 480).
const HUB_BUTTON_ICON_K: f32 = 0.85;
/// Вершин и треугольников меша на соту (заливка, контур, растушёвка) — запас
/// для `Mesh::reserve_*`.
const MESH_VERTS: usize = 24;
const MESH_TRIS: usize = 42;

/// Поднятая лупой клетка — `g` не меньше: рисуется своим мешем поверх
/// неподнятых (R15). Меньше — масштаб `< 1,03`, соседей она не перекрывает.
const LIFT_G: f32 = 0.05;
/// Подпись «рядом» (R2): у клеток с `g` больше — как у наведённой.
const NEAR_G: f32 = 0.5;
/// Подложка поднятой заглушки набирает полную плотность к этой прибавке
/// `g` над [`LIFT_G`] (плавно, без скачка на пороге).
const MASK_RAMP: f32 = 0.25;
/// Метка заглушки в [`HexPaint::order`] (иначе — индекс места кадра).
const PH_BIT: u16 = 0x8000;
/// Меш неподнятых сот и меш карточки хаба в пуле; поднятые — за ними.
const MESH_FLAT: usize = 0;
const MESH_CARD: usize = 1;
const MESH_LIFTED: usize = 2;

/// Память рисования сот экземпляра (R15): путь тесселятора, пул мешей,
/// порядок поднятых лупой, последний центр лупы (угасание — у него).
#[derive(Clone, Debug, Default)]
pub(crate) struct HexPaint {
    path: Path,
    /// Меши кадра. Кадр egui держит их только до тесселяции, к следующему
    /// проходу ссылка — снова одна: `Arc::get_mut` отдаёт буферы без
    /// выделений. Держит кто-то ещё (тест хранит вывод кадра, слой с
    /// преобразованием скопировал) — меш заменяется новым.
    meshes: Vec<Arc<Mesh>>,
    /// Поднятые лупой: `(g, место)`, место — индекс места кадра или
    /// [`PH_BIT`]` | `индекс заглушки; по возрастанию `g`.
    order: Vec<(f32, u16)>,
    /// Последний центр лупы: пока лупа гаснет, указатель уже не над полем.
    lens_at: Option<Pos2>,
    /// Сила лупы и параллакса (A3: локальные флаги, `ease-out`).
    lens: crate::anim::Flip,
    parallax: crate::anim::Flip,
}

/// Меш `i` пула, пустой и с прежней ёмкостью (см. [`HexPaint::meshes`]).
/// `Mesh::clear` в epaint 0.37 освобождает вершины — чистим поля сами.
fn pool_mesh(pool: &mut Vec<Arc<Mesh>>, i: usize) -> Option<&mut Mesh> {
    while pool.len() <= i {
        pool.push(Arc::new(Mesh::default()));
    }
    let slot = pool.get_mut(i)?;
    if Arc::get_mut(slot).is_none() {
        *slot = Arc::new(Mesh::default());
    }
    let m = Arc::get_mut(slot)?;
    m.indices.clear();
    m.vertices.clear();
    m.texture_id = egui::TextureId::default();
    Some(m)
}

/// Отдать меш `i` пула рисовальщику (непустой).
fn flush_mesh(painter: &Painter, pool: &[Arc<Mesh>], i: usize) {
    if let Some(m) = pool.get(i).filter(|m| !m.is_empty()) {
        painter.add(egui::Shape::Mesh(Arc::clone(m)));
    }
}

/// Лупа и параллакс поля кадра (R3, R4): центр `at` — указатель в
/// координатах слоя (угасая — последний), силы `0..=1`. Нулевые — картинка
/// как без них.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FieldLens {
    at: Pos2,
    lens: f32,
    parallax: f32,
    /// Центр поля (со сдвигом `pan`): параллакс — от него, а не от центра
    /// квадрата, поэтому на тяге (указатель и поле едут вместе) он не
    /// меняется.
    origin: Pos2,
    /// Дальше этого от `origin` (вершина крайней клетки) параллакс не растёт:
    /// пустой угол площади тяги сдвигает поле не сильнее крайней соты.
    reach: f32,
}

impl FieldLens {
    /// Ни лупы, ни параллакса.
    pub(crate) const NONE: Self = Self {
        at: Pos2::ZERO,
        lens: 0.0,
        parallax: 0.0,
        origin: Pos2::ZERO,
        reach: 0.0,
    };
}

/// Центр поля и досягаемость параллакса: центр — невидимый хаб центральной
/// клетки (он со сдвигом поля), в классе `Hub` — центр квадрата; досягаемость
/// — наибольшее расстояние вершины места или заглушки от центра.
fn field_extent(engine: &Engine, square_center: Pos2) -> (Pos2, f32) {
    let decor = engine.decor();
    let origin = if decor.kind == HubKind::FocusOnly {
        decor.hub.bounds().center()
    } else {
        square_center
    };
    let reach = engine
        .slots()
        .iter()
        .map(|sl| &sl.shape)
        .chain(engine.placeholders())
        .map(|s| match *s {
            Shape::Hex { c, s } => (c - origin).length() + s,
            _ => 0.0,
        })
        .filter(|r| r.is_finite())
        .fold(0.0, f32::max);
    (origin, reach)
}

/// Лупа поля кадра: сила `0 ↔ 1` за `LENS_SECS / скорость` (ease-out, как в
/// макете) у лупы и у параллакса; `lens(false)` — лупа 0 без анимации,
/// `parallax(false)` — параллакс 0; выключены оба — значения сбрасываются в 0
/// без кадров. На тяге поля (`pan_hold`) лупа гаснет (R6), а сила параллакса
/// держится, и его центр — указатель: поле идёт за рукой без рывков. Кадры
/// egui просит только пока сила меняется: неподвижный указатель над полем —
/// простой.
pub(crate) fn field_lens(
    ctx: &egui::Context,
    inp: &PaintInput<'_, '_>,
    hp: &mut HexPaint,
    engine: &Engine,
) -> FieldLens {
    let (now, sdt) = ctx.input(|i| (i.time, i.stable_dt));
    if !(inp.lens_on || inp.parallax_on) {
        // Выключены — ноль без хода и без вычислений.
        hp.lens.set(false, now);
        hp.parallax.set(false, now);
        hp.lens_at = None;
        return FieldLens::NONE;
    }
    let at_now = inp.lens.or(inp.pan_hold);
    if at_now.is_some() {
        hp.lens_at = at_now;
    }
    let secs = if inp.animate {
        LENS_SECS / inp.speed
    } else {
        0.0
    };
    let flip = |f: &mut crate::anim::Flip, on: bool| {
        let v = f.get(on, now, sdt, secs);
        if 0.0 < v && v < 1.0 {
            ctx.request_repaint();
        }
        crate::anim::eased(v, on, easing::cubic_out)
    };
    let s = flip(&mut hp.lens, inp.lens.is_some());
    let sp = flip(&mut hp.parallax, at_now.is_some());
    match hp.lens_at {
        Some(at) if s > 0.0 || sp > 0.0 => {
            let (origin, reach) = field_extent(engine, inp.square.center());
            FieldLens {
                at,
                lens: if inp.lens_on { s } else { 0.0 },
                parallax: if inp.parallax_on { sp } else { 0.0 },
                origin,
                reach,
            }
        }
        _ => FieldLens::NONE,
    }
}

/// Вершины шестигранника «острием вверх» с радиусом `s` (без выделений).
fn hex_pts(c: Pos2, s: f32) -> [Pos2; 6] {
    let h = s * COS30;
    [
        Pos2::new(c.x, c.y - s),
        Pos2::new(c.x + h, c.y - 0.5 * s),
        Pos2::new(c.x + h, c.y + 0.5 * s),
        Pos2::new(c.x, c.y + s),
        Pos2::new(c.x - h, c.y + 0.5 * s),
        Pos2::new(c.x - h, c.y - 0.5 * s),
    ]
}

/// Добавить в меш шестигранник `c, s` с заливкой `fill` и контуром `line`
/// 1 pt внутри. Вершины сдвинуты внутрь на полрастушёвки: внешний край
/// сглаживания — ровно край формы (за форму ничего не выходит).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn add_hex(
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    c: Pos2,
    s: f32,
    fill: Color32,
    line: Color32,
    width: f32,
) {
    let s = s - 0.5 * feather / COS30;
    if !(c.is_finite() && s.is_finite() && s > 1.0) {
        return;
    }
    path.clear();
    path.add_line_loop(&hex_pts(c, s));
    let stroke = PathStroke {
        width: width.min(s * 0.5),
        color: ColorMode::Solid(line),
        kind: StrokeKind::Inside,
    };
    path.fill_and_stroke(feather, fill, &stroke, mesh);
}

/// Центр и масштаб бейджа `b` соты со стороной клетки `s` (масштаб `u`):
/// у правого верхнего ребра, бейдж с кольцом-вырезом — внутри своей клетки
/// с зазором [`BADGE_PAD`] до её края (середины зазора между сотами), так
/// что на соседнюю соту он не заходит; длинное число не выходит и за правое
/// ребро. Задевает чернила значка `avoid` (ближе [`BADGE_ICON_GAP`]) —
/// уменьшается, но не меньше [`BADGE_MIN_K`]. Возвращает центр, масштаб и
/// «не задевает значок».
fn badge_in<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    c: Pos2,
    s: f32,
    b: Badge,
    u: f32,
    avoid: Option<Rect>,
) -> (Pos2, f32, bool) {
    // Нормаль правого верхнего ребра — −30°; опорная функция прямоугольника
    // бейджа вдоль неё.
    let n = vec2(COS30, -0.5);
    let a = s * COS30 - BADGE_PAD;
    let mut k = 1.0;
    loop {
        let half = badge_half(sc.tc, sc.painter, b, u * k);
        let support = half.x * COS30 + half.y * 0.5;
        let mut at = c + n * (a - support).max(0.0);
        at.x = at.x.min(c.x + a - half.x);
        // Бейдж — «пилюля»: отрезок по горизонтали с радиусом полувысоты.
        let clear = avoid.is_none_or(|r| {
            let seg = (half.x - half.y).max(0.0);
            let dx = (r.min.x - (at.x + seg))
                .max((at.x - seg) - r.max.x)
                .max(0.0);
            let dy = (r.min.y - at.y).max(at.y - r.max.y).max(0.0);
            dx.hypot(dy) - half.y >= BADGE_ICON_GAP
        });
        if clear || k <= BADGE_MIN_K {
            return (at, u * k, clear);
        }
        k = (k - 0.05_f32).max(BADGE_MIN_K);
    }
}

/// Бейдж соты: у правого верхнего ребра внутри клетки ([`badge_in`]). Число
/// или знак, не помещающиеся рядом со значком даже уменьшенными (мелкая
/// сота, «99+»), становятся точкой того же цвета — значок бейдж не
/// перекрывает никогда. Бейдж, уходящий под поднятую лупой соседнюю соту
/// (`above`), гаснет по глубине захода (за [`BADGE_COVER_FADE`]): обрезанного
/// края бейджа из-под соседа не видно.
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn cell_badge<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    c: Pos2,
    s: f32,
    b: Badge,
    u: f32,
    avoid: Option<Rect>,
    a: f32,
    above: &[(Pos2, f32)],
) {
    let (at, bu, clear) = badge_in(sc, c, s, b, u, avoid);
    let shown = |at: Pos2, b: Badge, bu: f32| {
        // Бейдж с кольцом-вырезом (2 pt).
        let half = badge_half(sc.tc, sc.painter, b, bu) + Vec2::splat(2.0 * bu);
        cover_fade(Rect::from_center_size(at, 2.0 * half), above)
    };
    if clear || matches!(b, Badge::Dot) {
        let a = a * shown(at, b, bu);
        if a > 0.0 {
            badge(sc.tc, sc.painter, at, 0.0, b, sc.st, bu, a);
        }
        return;
    }
    let st = sc.st;
    let color = match b {
        Badge::Critical => st.critical,
        _ => st.warn,
    };
    let (at, du, _) = badge_in(sc, c, s, Badge::Dot, u, avoid);
    let a = a * shown(at, Badge::Dot, du);
    if a <= 0.0 {
        return;
    }
    let ring = Stroke::new(2.0 * du, mul(st.node_bg.to_opaque(), a));
    sc.painter
        .circle(at, (4.5 * du).max(3.0), mul(color, a), ring);
}

/// Точка на контуре шестигранника `c, s` на доле `u` периметра: от верхней
/// вершины по часовой стрелке (углы экрана: 0 — вправо, 90 — вниз). Рёбра
/// равны, так что доля периметра — доля рёбер. `u` зажата в `0..=1`, NaN —
/// 0.
pub(super) fn hex_perimeter_point(c: Pos2, s: f32, u: f32) -> Pos2 {
    let pts = hex_pts(c, s);
    let u = if u.is_nan() { 0.0 } else { u.clamp(0.0, 1.0) };
    let x = u * 6.0;
    let i = (x.floor() as usize).min(5);
    let f = x - i as f32;
    pts[i] + (pts[(i + 1) % 6] - pts[i]) * f
}

/// Ломаная дуги контура `0..u` (от верхней вершины по часовой) в `out`:
/// верхняя вершина, пройденные вершины, точка конца. Возвращает число точек
/// (не больше 7; при `u = 0` — 1). Без выделений.
fn hex_arc(c: Pos2, s: f32, u: f32, out: &mut [Pos2; 8]) -> usize {
    let pts = hex_pts(c, s);
    let u = if u.is_nan() { 0.0 } else { u.clamp(0.0, 1.0) };
    let x = u * 6.0;
    let whole = (x.floor() as usize).min(6);
    let mut n = 0;
    for i in 0..=whole {
        out[n] = pts[i % 6];
        n += 1;
    }
    if whole < 6 && x - whole as f32 > 1e-4 {
        out[n] = hex_perimeter_point(c, s, u);
        n += 1;
    }
    n
}

/// Прогресс `v` по контуру соты `c, sd` (нарисованная сторона) в меш:
/// дорожка `track` — замкнутый контур, заполнение `fill` — дуга от верхней
/// вершины по часовой, концы скруглены; 100 % — замкнутый контур без шва.
/// Средняя линия — на [`PROGRESS_INSET`] внутри края (по апофеме).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn add_progress(
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    c: Pos2,
    sd: f32,
    v: f32,
    track: Color32,
    fill: Color32,
) {
    let s = sd - PROGRESS_INSET / COS30;
    if !(c.is_finite() && s.is_finite() && s > PROGRESS_W) {
        return;
    }
    let stroke = |col: Color32| PathStroke {
        width: PROGRESS_W,
        color: ColorMode::Solid(col),
        kind: StrokeKind::Middle,
    };
    let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
    let full = v >= 1.0 - 1e-4;
    if track.a() > 0 && !(full && fill.a() == 255) {
        path.clear();
        path.add_line_loop(&hex_pts(c, s));
        path.stroke_closed(feather, &stroke(track), mesh);
    }
    if fill.a() == 0 || v <= 0.0 {
        return;
    }
    if full {
        path.clear();
        path.add_line_loop(&hex_pts(c, s));
        path.stroke_closed(feather, &stroke(fill), mesh);
        return;
    }
    let mut buf = [Pos2::ZERO; 8];
    let n = hex_arc(c, s, v, &mut buf);
    if n < 2 {
        return;
    }
    path.clear();
    path.add_open_points(&buf[..n]);
    path.stroke_open(feather, &stroke(fill), mesh);
    // Скруглённые концы. У полупрозрачного цвета круг поверх конца полосы
    // дал бы более плотное пятно — там концы остаются прямыми.
    if fill.a() == 255 {
        for p in [buf[0], buf[n - 1]] {
            path.clear();
            path.add_circle(p, 0.5 * PROGRESS_W);
            path.fill(feather, fill, mesh);
        }
    }
}

/// Пунктир по контуру шестигранника `c, s` (1 pt внутри): на каждом ребре
/// целое число периодов «штрих 3 + промежуток 4», штрихи центрованы на
/// вершинах — углы сплошные, без «каши» обрезков.
fn dashed_hex(painter: &Painter, c: Pos2, s: f32, k: f32, color: Color32) {
    let s = s - 0.5 / COS30;
    if !(c.is_finite() && s.is_finite() && s > 2.0) || color.a() == 0 {
        return;
    }
    let pts = hex_pts(c, s);
    let period = (DASH + GAP) * k.max(0.5);
    let n = (s / period).round().max(1.0);
    let step = s / n;
    let half = 0.5 * step * DASH / (DASH + GAP);
    let stroke = Stroke::new(STROKE, color);
    for i in 0..6 {
        let (a, b) = (pts[i], pts[(i + 1) % 6]);
        let dir = (b - a) / s;
        for j in 0..=(n as usize) {
            let mid = j as f32 * step;
            let (t0, t1) = ((mid - half).max(0.0), (mid + half).min(s));
            if t1 > t0 {
                painter.line_segment([a + dir * t0, a + dir * t1], stroke);
            }
        }
    }
}

/// Режим подписей с учётом класса размера (как у орбиты).
fn label_mode<A>(sc: &Scene<'_, '_, '_, '_, A>) -> Labels {
    match sc.inp.class {
        Class::Full => sc.inp.labels,
        Class::Compact if sc.inp.labels == Labels::Always => Labels::Auto,
        Class::Compact => sc.inp.labels,
        Class::Tiny | Class::Hub => Labels::None,
    }
}

/// Сота кадра: где и как рисовать.
#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Центр в анимированном положении.
    c: Pos2,
    /// Сторона клетки (с масштабом вылета).
    s: f32,
    /// Масштаб вылета.
    scale: f32,
    /// Прозрачность содержимого и контура (вылет, приглушение, выключение).
    alpha: f32,
    /// Прозрачность фона (без приглушения фильтром).
    bg_alpha: f32,
    /// Множитель непрозрачности значка и подписи — дальние клетки поля
    /// (R14); фон и контур его не берут.
    ink: f32,
    /// Сила лупы у клетки (`0` — не поднята).
    g: f32,
    on: bool,
    hot: bool,
    focused: bool,
}

/// Картинка клетки поля по её неподвижному центру `c` (со сдвигом поля).
#[derive(Clone, Copy, Debug)]
struct Pic {
    /// Сдвиг картинки: лупа от указателя и параллакс к нему.
    shift: Vec2,
    /// Масштаб картинки: приглушение дальних (R14), снятое лупой, и лупа.
    scale: f32,
    /// Непрозрачность значка и подписи (R14, снятая лупой).
    ink: f32,
    /// Сила лупы у клетки.
    g: f32,
}

/// Картинка клетки `c` (R3, R4, R14): приглушение дальних — по расстоянию
/// от центра квадрата, лупа его снимает (`Lens::lift`); у орбиты из сот —
/// клетка как есть.
fn field_pic<A>(sc: &Scene<'_, '_, '_, '_, A>, c: Pos2) -> Pic {
    field_pic_with(sc, c, true)
}

/// Как [`field_pic`]; `lensed = false` — без лупы (только параллакс и
/// приглушение): заглушка без слотов — «дыра» сетки поля, не содержимое; лупа
/// её не раздувает, и раздутые дыры не накладываются пунктирами друг на
/// друга (поднятые соты лежат поверх них).
fn field_pic_with<A>(sc: &Scene<'_, '_, '_, '_, A>, c: Pos2, lensed: bool) -> Pic {
    if sc.inp.view != ViewKind::HexField {
        return Pic {
            shift: Vec2::ZERO,
            scale: 1.0,
            ink: 1.0,
            g: 0.0,
        };
    }
    let fl = sc.lens;
    let l = if lensed && fl.lens > 0.0 {
        lens(c, fl.at, sc.k, fl.lens)
    } else {
        Lens::NONE
    };
    // Параллакс гаснет к указателю по профилю лупы `e^(−(d/σ)²)` — без
    // силы (сила — только размах): клетка под указателем почти не едет и
    // пока сила растёт или гаснет, и при выключенной лупе (`lens(false)`),
    // и у заглушки без слотов — цель не убегает (R4). При полной силе — ровно
    // `g` лупы.
    // Параллакс — от центра поля со сдвигом (на тяге не меняется) и не
    // дальше крайней клетки (пустой угол площади тяги не тащит поле).
    let par = if fl.parallax > 0.0 {
        let profile = lens(c, fl.at, sc.k, 1.0).g;
        let to = fl.at - fl.origin;
        let len = to.length();
        let eye = if len > fl.reach && len > 0.0 {
            fl.origin + to * (fl.reach / len)
        } else {
            fl.at
        };
        parallax(eye, fl.origin, profile, fl.parallax)
    } else {
        Vec2::ZERO
    };
    let (fs, ink) = l.lift(far((c - sc.center).length(), sc.k));
    Pic {
        shift: l.offset + par,
        scale: fs * l.scale,
        ink,
        g: l.g,
    }
}

/// Состояние соты места `i` (`None` — ещё не вылетела или свободный слот).
/// Вылет — поза движка (`present::slot_pose`, A1): она же — хит-клетка
/// регистрации; лупа и параллакс поля поверх неё — только картинка (R4).
fn cell_of<A>(sc: &Scene<'_, '_, '_, '_, A>, i: usize, item: &Item) -> Option<Cell> {
    if matches!(item.kind, ItemKind::Free { .. }) {
        return None;
    }
    let pose = sc.poses.get(i).filter(|p| p.shown())?;
    let Shape::Hex { c: base, .. } = sc.slots.get(i)?.shape else {
        return None;
    };
    let Shape::Hex { c, s } = pose.shape else {
        return None;
    };
    let f = item.flags;
    let key = item.key();
    let on = matches!(item.kind, ItemKind::Nav { .. }) || f.enabled;
    let show = (pose.p * 2.2).min(1.0) * sc.fade;
    // Лупа и приглушение дальних — по неподвижному центру клетки.
    let pic = field_pic(sc, base);
    Some(Cell {
        c: c + pic.shift,
        s: s * pic.scale,
        scale: pose.scale * pic.scale,
        alpha: show * if f.dimmed { DIM } else { 1.0 },
        bg_alpha: show,
        ink: pic.ink,
        g: pic.g,
        on,
        hot: sc.inp.enabled && on && sc.inp.hovered == Some(key),
        focused: sc.inp.focus == Some(key),
    })
}

/// Орбита из сот: трек, заглушки, соты, подписи, карточка хаба. Чипы и
/// список детей рисует общий код (`paint`).
pub(super) fn paint_hexorbit<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    hp: &mut HexPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let hub_class = sc.inp.class == Class::Hub;
    if !hub_class && t.expand > 0.0 {
        paint_track(sc, engine, t);
        paint_cells(ctx, sc, engine, lm, hp, lt, t);
    }
    paint_hub_hex(ctx, sc, engine, lm, hp, lt, t);
}

/// Поле сот: заглушки и соты, обрезанные квадратом панели (R12); фокус
/// невидимого хаба — по roving-клетке (без неё — контур центральной
/// клетки); в классе `Hub` — кнопка-хаб 1,75·S. Строку состояния, чипы и
/// список детей рисует общий код (`paint`).
pub(super) fn paint_hexfield<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    hp: &mut HexPaint,
    lt: LiveTimes,
    t: Timing,
) {
    if sc.inp.class == Class::Hub {
        paint_hub_hex(ctx, sc, engine, lm, hp, lt, t);
        return;
    }
    if t.expand <= 0.0 {
        return;
    }
    let clip = engine.clip().map_or(sc.painter.clip_rect(), |c| {
        c.intersect(sc.painter.clip_rect())
    });
    let painter = sc.painter.with_clip_rect(clip);
    let fsc = Scene {
        painter: &painter,
        ..*sc
    };
    paint_cells(ctx, &fsc, engine, lm, hp, lt, t);
    // Панель в фокусе без roving-цели (на поле нет узлов): контур — по
    // картинке центральной клетки, где стоит невидимая остановка Tab.
    let decor = engine.decor();
    if sc.inp.focus == Some(TargetKey::Hub)
        && decor.kind == HubKind::FocusOnly
        && let Shape::Hex { c, s } = decor.hub
    {
        let col = mul(sc.st.focus_ring, sc.fade);
        let pic = field_pic(sc, c);
        let shape = Shape::Hex {
            c: c + pic.shift,
            s: s * HEX_DRAW * pic.scale,
        };
        focus_outline(&painter, shape, col);
    }
}

/// Шестигранный хаб: карточка `HexOrbit` или кнопка-хаб `HexField` в
/// классе `Hub` (невидимый хаб поля не рисуется).
fn paint_hub_hex<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    hp: &mut HexPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let hub_class = sc.inp.class == Class::Hub;
    let decor = engine.decor();
    let Shape::Hex { c, s } = decor.hub else {
        return;
    };
    if decor.kind == HubKind::FocusOnly {
        return;
    }
    let hub = sc.inp.hub;
    let hl = lm.see(ctx, LiveKey::Hub, hub.progress, hub.badge, lt);
    let e = if hub_class { 0.0 } else { t.expand };
    if sc.inp.expand.is_some() && !hub_class && t.expand < 1.0 {
        // Popup появляется и исчезает целиком: карточка — вместе с раскрытием.
        let mut p = sc.painter.clone();
        p.multiply_opacity(t.expand);
        paint_card(&Scene { painter: &p, ..*sc }, hp, c, s, e, hl);
    } else {
        paint_card(sc, hp, c, s, e, hl);
    }
}

/// Трек — замкнутая ломаная через центры 12 клеток, видимая только в
/// зазорах между занятыми сотами — «звенья» цепочки (внутри сот её нет, у
/// заглушек — тоже: пустой слот не перечёркнут и пунктир не путается со
/// звеньями). Прорисовка — длиной пути по доле кольца, как кольцо орбиты;
/// отрезки — `line_segment`, без выделений.
fn paint_track<A>(sc: &Scene<'_, '_, '_, '_, A>, engine: &Engine, t: Timing) {
    let (st, k) = (sc.st, sc.k);
    // Сторона клетки — из карточки хаба (1,75·S): места могут быть пусты.
    let Shape::Hex { s: hub_s, .. } = engine.decor().hub else {
        return;
    };
    let s = hub_s / HUB_HEX_K;
    let pt = |i: usize| {
        let (q, r) = HEX_ORBIT_CELLS[i % 12];
        sc.center + crate::geom::axial_to_px(i32::from(q), i32::from(r), s)
    };
    let total = 12.0 * t.ring.clamp(0.0, 1.0);
    let stroke = Stroke::new(1.2 * k.max(0.85), mul(st.fg_dim, 0.45 * sc.fade));
    if total <= 0.0 || stroke.color.a() == 0 || !(s.is_finite() && s > 0.0) {
        return;
    }
    // Занятые позиции страницы (узлы и циклический узел).
    let mut used = [false; 12];
    for it in &sc.frame.items {
        if !matches!(it.kind, ItemKind::Free { .. })
            && let Some(u) = used.get_mut(usize::from(it.pos))
        {
            *u = true;
        }
    }
    // Часть ребра вне нарисованных сот: апофема 0,93·S от каждого центра.
    let ad = s * HEX_DRAW * COS30;
    for i in 0..12 {
        let done = (total - i as f32).clamp(0.0, 1.0);
        if done <= 0.0 {
            break;
        }
        if !(used[i] && used[(i + 1) % 12]) {
            continue;
        }
        let (a, b) = (pt(i), pt(i + 1));
        let len = (b - a).length();
        if !(len.is_finite() && len > 2.0 * ad) {
            continue;
        }
        let dir = (b - a) / len;
        let (t0, t1) = (ad, ad + (len - 2.0 * ad) * done);
        sc.painter
            .line_segment([a + dir * t0, a + dir * t1], stroke);
    }
}

/// Заглушка незанятой позиции кадра: картинка и состояние.
#[derive(Clone, Copy, Debug)]
struct Ph {
    /// Центр картинки (лупа, параллакс).
    c: Pos2,
    /// Нарисованная сторона (93 % клетки, приглушение, лупа).
    sd: f32,
    /// Масштаб картинки (для «+»).
    scale: f32,
    /// Непрозрачность «+» (R14, снятая лупой).
    ink: f32,
    g: f32,
    /// Свободный слот — цель (`slots(true)`).
    target: bool,
    hot: bool,
    focused: bool,
}

/// Заглушка `shape` (неподвижная клетка позиции): свободный слот кадра на
/// ней (цель при `slots(true)`), состояние, картинка.
fn ph_of<A>(sc: &Scene<'_, '_, '_, '_, A>, shape: Shape) -> Option<Ph> {
    let Shape::Hex { c, s } = shape else {
        return None;
    };
    let key = sc
        .frame
        .items
        .iter()
        .zip(sc.slots)
        .find(|(it, sl)| {
            matches!(it.kind, ItemKind::Free { .. })
                && (sl.shape.bounds().center() - c).length_sq() < 0.25
        })
        .map(|(it, _)| it.key());
    let pic = field_pic_with(sc, c, key.is_some());
    Some(Ph {
        c: c + pic.shift,
        sd: s * HEX_DRAW * pic.scale,
        scale: pic.scale,
        ink: pic.ink,
        g: pic.g,
        target: key.is_some(),
        hot: key.is_some() && sc.inp.enabled && sc.inp.hovered == key,
        focused: key.is_some() && sc.inp.focus == key,
    })
}

/// Тело поднятой заглушки в меш: подложка `bg`, заслоняющая то, что под
/// ней (плотность растёт с `g` от нуля на пороге подъёма), и заливка
/// наведённого слота поверх (цвет внутри формы).
fn ph_body<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    ph: &Ph,
    a: f32,
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
) {
    let st = sc.st;
    let mask = ((ph.g - LIFT_G) / MASK_RAMP).clamp(0.0, 1.0);
    let inset = ph.sd - STROKE / COS30;
    if mask > 0.0 {
        let fill = mul(st.bg, mask * st.fill_opacity * a);
        add_hex(
            path,
            mesh,
            feather,
            ph.c,
            ph.sd,
            fill,
            Color32::TRANSPARENT,
            0.0,
        );
    }
    if ph.hot {
        let fill = mul(st.node_bg_hover, SLOT_HOVER_FILL * st.fill_opacity * a);
        add_hex(
            path,
            mesh,
            feather,
            ph.c,
            inset,
            fill,
            Color32::TRANSPARENT,
            0.0,
        );
    }
}

/// Лицо заглушки: пунктир `line`; со свободными слотами (`slots(true)`) —
/// ещё «+»; наведённый слот — цветом внутри формы (контур `fg_dim`, «+»
/// `fg_hover`, заливка `node_bg_hover × 0,5` — в теле); фокус — контур
/// внутри. Неподнятая наведённая заглушка (лупа выключена) заливается
/// здесь же, под пунктиром.
fn ph_face<A>(sc: &Scene<'_, '_, '_, '_, A>, ph: &Ph, a: f32, lifted: bool) {
    let (p, st, k) = (sc.painter, sc.st, sc.k);
    if ph.hot && !lifted {
        let fill = mul(st.node_bg_hover, SLOT_HOVER_FILL * st.fill_opacity * a);
        let inset = ph.sd - STROKE / COS30;
        if inset > 1.0 {
            p.add(PathShape::convex_polygon(
                hex_pts(ph.c, inset).to_vec(),
                fill,
                Stroke::NONE,
            ));
        }
    }
    let line = if ph.hot { st.fg_dim } else { st.line };
    dashed_hex(p, ph.c, ph.sd, k, mul(line, a));
    if ph.target {
        let col = if ph.hot {
            st.fg_hover
        } else {
            mul(st.fg_dim, 0.6)
        };
        let arm = PLUS_ARM * k * ph.scale;
        let s = Stroke::new((1.4 * k).max(1.0), mul(col, a * ph.ink));
        p.line_segment([ph.c - vec2(arm, 0.0), ph.c + vec2(arm, 0.0)], s);
        p.line_segment([ph.c - vec2(0.0, arm), ph.c + vec2(0.0, arm)], s);
    }
    if ph.focused {
        let shape = Shape::Hex { c: ph.c, s: ph.sd };
        focus_outline(p, shape, mul(st.focus_ring, a));
    }
}

/// Цвет контура соты: фокус, выбор или совпадение, наведение, покой.
fn cell_line<A>(sc: &Scene<'_, '_, '_, '_, A>, item: &Item, cell: &Cell) -> Color32 {
    let (st, f) = (sc.st, item.flags);
    let line = if cell.focused {
        st.focus_ring
    } else if f.selected || f.child_selected || (f.matched && !f.dimmed) {
        st.accent
    } else if cell.hot {
        st.fg_dim
    } else {
        st.line
    };
    mul(
        line,
        if cell.focused {
            cell.bg_alpha
        } else {
            cell.alpha
        },
    )
}

/// Тело соты в меш: заливка и контур 1 pt внутри, прогресс по контуру
/// (удержание заменяет его своим тоном).
#[expect(clippy::too_many_arguments, reason = "плоские параметры рисования")]
fn cell_body<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    item: &Item,
    cell: &Cell,
    live: Live,
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    with_progress: bool,
) {
    let st = sc.st;
    let bg = if cell.hot {
        st.node_bg_hover
    } else {
        st.node_bg
    };
    let bg = mul(
        bg,
        st.fill_opacity * cell.bg_alpha * if cell.on { 1.0 } else { NODE_DISABLED_BG },
    );
    let line = cell_line(sc, item, cell);
    let sd = cell.s * HEX_DRAW;
    add_hex(path, mesh, feather, cell.c, sd, bg, line, STROKE);
    if with_progress {
        cell_progress(sc, item, cell, live, path, mesh, feather);
    }
}

/// Прогресс и индикатор соты по контуру; удержание заменяет их на время
/// удержания (своим тоном).
fn cell_progress<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    item: &Item,
    cell: &Cell,
    live: Live,
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
) {
    let (st, a) = (sc.st, cell.alpha);
    let track = mul(st.line, PROGRESS_TRACK * a);
    let (v, fill) = match (hold_of(sc.inp, item.key()), live.ring) {
        (Some(h), _) => (h, mul(st.fg_hover, a)),
        (None, Some(v)) => (v, mul(st.accent, a)),
        (None, None) => return,
    };
    let sd = cell.s * HEX_DRAW;
    add_progress(path, mesh, feather, cell.c, sd, v, track, fill);
}

/// Заглушки, соты и их лица (R15). Неподнятые лупой: заглушки, затем
/// заливки, контуры и прогресс всех сот одним мешем, затем значки, бейджи и
/// подписи (бейдж на ребре — поверх контура прогресса). Поднятые (`g ≥
/// 0,05`, заглушки и соты вместе) — по возрастанию `g`, каждая своим мешем
/// и сразу своим лицом: выше поднятая лежит целиком поверх ниже лежащих, с
/// их значками и бейджами. У орбиты из сот лупы нет — всё неподнятое.
fn paint_cells<A>(
    ctx: &egui::Context,
    sc: &Scene<'_, '_, '_, '_, A>,
    engine: &Engine,
    lm: &mut LiveMemory,
    hp: &mut HexPaint,
    lt: LiveTimes,
    t: Timing,
) {
    let n = sc.frame.items.len().min(sc.slots.len());
    let feather = 1.0 / sc.painter.pixels_per_point().max(0.1);
    let ph_alpha = t.ring * sc.fade;
    // Соты и живые значения мест — на стеке (мест у сот не больше 37).
    let cells: SmallVec<[Option<Cell>; 40]> = sc
        .frame
        .items
        .iter()
        .enumerate()
        .take(n)
        .map(|(i, item)| cell_of(sc, i, item))
        .collect();
    let nodes = sc.radial.nodes_slice();
    let data_of = |item: &Item| match item.kind {
        ItemKind::Node { index } => nodes.get(index).map(|nd| nd.data()),
        ItemKind::Nav { .. } | ItemKind::Free { .. } => None,
    };
    let lives: SmallVec<[Option<Live>; 40]> = sc
        .frame
        .items
        .iter()
        .zip(&cells)
        .map(|(item, cell)| {
            cell.as_ref()?;
            Some(match data_of(item) {
                Some(d) => lm.see(
                    ctx,
                    LiveKey::Node(d.id()),
                    super::chip::ring_of(d),
                    d.badge(),
                    lt,
                ),
                None => Live {
                    ring: None,
                    bump: 0.0,
                },
            })
        })
        .collect();
    let has_ring = |i: usize, item: &Item| {
        lives
            .get(i)
            .copied()
            .flatten()
            .is_some_and(|l| l.ring.is_some())
            || hold_of(sc.inp, item.key()).is_some()
    };

    // Поднятые лупой — порядок по возрастанию `g` (без выделений: вектор
    // памяти рисования живёт между кадрами). Заглушка без слотов —
    // «дыра» поля: всегда ниже сот и в порядок не входит; свободный слот
    // (`slots(true)`) — плитка-цель, поднимается, как сота.
    hp.order.clear();
    for (i, cell) in cells.iter().enumerate() {
        if let Some(c) = cell.filter(|c| c.g >= LIFT_G)
            && let Ok(i) = u16::try_from(i)
        {
            hp.order.push((c.g, i));
        }
    }
    if ph_alpha > 0.0 {
        for (j, &shape) in engine.placeholders().iter().enumerate() {
            if let Some(ph) = ph_of(sc, shape).filter(|ph| ph.target && ph.g >= LIFT_G)
                && let Ok(j) = u16::try_from(j)
                && j < PH_BIT
            {
                hp.order.push((ph.g, PH_BIT | j));
            }
        }
    }
    hp.order
        .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let in_order = |target: bool, g: f32| target && g >= LIFT_G;
    // Слой места: 0 — неподнятые, `k + 1` — `k`-я поднятая.
    let mut rank: SmallVec<[usize; 40]> = SmallVec::from_elem(0, n);
    for (k, &(_, at)) in hp.order.iter().enumerate() {
        if let Some(r) = rank.get_mut(usize::from(at)) {
            *r = k + 1;
        }
    }
    // Что заслоняют поднятые в том же порядке — нарисованный шестигранник
    // с вырезом-зазором (`add_halo`): подписи, бейджи и знаки ниже лежащих
    // его обходят (`cover_depth`).
    let pics: SmallVec<[(Pos2, f32); 40]> = hp
        .order
        .iter()
        .filter_map(|&(_, at)| {
            let at = usize::from(at);
            if at & usize::from(PH_BIT) != 0 {
                let j = at & !usize::from(PH_BIT);
                let shape = *engine.placeholders().get(j)?;
                let ph = ph_of(sc, shape)?;
                Some((ph.c, ph.sd + halo_gap(shape) / COS30))
            } else {
                let cell = cells.get(at).copied().flatten()?;
                let gap = sc.slots.get(at).map_or(0.0, |sl| halo_gap(sl.shape));
                Some((cell.c, cell.s * HEX_DRAW + gap / COS30))
            }
        })
        .collect();

    // Неподнятые: заглушки, меш, лица.
    if ph_alpha > 0.0 {
        for &shape in engine.placeholders() {
            if let Some(ph) = ph_of(sc, shape).filter(|ph| !in_order(ph.target, ph.g)) {
                ph_face(sc, &ph, ph_alpha, false);
            }
        }
    }
    let flat = |c: &Cell| !in_order(true, c.g);
    if let Some(mesh) = pool_mesh(&mut hp.meshes, MESH_FLAT) {
        mesh.reserve_vertices(n * MESH_VERTS);
        mesh.reserve_triangles(n * MESH_TRIS);
        // Сначала все заливки и контуры, затем прогресс: бейдж на ребре
        // соседа ложится поверх, а полоса прогресса — поверх своего контура.
        for (item, cell) in sc.frame.items.iter().zip(&cells) {
            if let Some(cell) = cell.filter(flat) {
                let live = Live {
                    ring: None,
                    bump: 0.0,
                };
                cell_body(sc, item, &cell, live, &mut hp.path, mesh, feather, false);
            }
        }
        for (i, (item, cell)) in sc.frame.items.iter().zip(&cells).enumerate() {
            if let (Some(cell), Some(Some(live))) = (cell.filter(flat), lives.get(i)) {
                cell_progress(sc, item, &cell, *live, &mut hp.path, mesh, feather);
            }
        }
    }
    flush_mesh(sc.painter, &hp.meshes, MESH_FLAT);
    for (i, (item, cell)) in sc.frame.items.iter().zip(&cells).enumerate() {
        if let (Some(cell), Some(Some(live))) = (cell.filter(flat), lives.get(i)) {
            let face = Face {
                live: *live,
                ring: has_ring(i, item),
                above: &pics,
            };
            paint_cell_face(sc, item, &cell, data_of(item), &face);
        }
    }

    // Поднятые: по одной, тело и лицо.
    for k in 0..hp.order.len() {
        let Some(&(_, at)) = hp.order.get(k) else {
            break;
        };
        let slot = MESH_LIFTED + k;
        let at = usize::from(at);
        if at & usize::from(PH_BIT) != 0 {
            let j = at & !usize::from(PH_BIT);
            let Some(ph) = engine.placeholders().get(j).and_then(|&s| ph_of(sc, s)) else {
                continue;
            };
            if let Some(mesh) = pool_mesh(&mut hp.meshes, slot) {
                // Зазор до ниже лежащих сот — как у поднятой соты.
                let gap = engine.placeholders().get(j).map_or(0.0, |&s| halo_gap(s));
                let col = mul(sc.st.bg, sc.st.fill_opacity * ph_alpha);
                for (l, lower) in cells.iter().enumerate() {
                    let below = rank.get(l).is_some_and(|&r| r <= k);
                    if let Some(lc) = lower.filter(|_| below) {
                        let low = (lc.c, lc.s * HEX_DRAW);
                        add_halo(&mut hp.path, mesh, feather, (ph.c, ph.sd), low, gap, col);
                    }
                }
                ph_body(sc, &ph, ph_alpha, &mut hp.path, mesh, feather);
            }
            flush_mesh(sc.painter, &hp.meshes, slot);
            ph_face(sc, &ph, ph_alpha, true);
            continue;
        }
        let (Some(item), Some(Some(cell)), Some(Some(live))) =
            (sc.frame.items.get(at), cells.get(at), lives.get(at))
        else {
            continue;
        };
        if let Some(mesh) = pool_mesh(&mut hp.meshes, slot) {
            // Зазор до ниже лежащих сот — вырезом цвета подложки по их
            // картинке: край поднятой не сливается с их контуром в двойную
            // линию.
            let gap = sc.slots.get(at).map_or(0.0, |sl| halo_gap(sl.shape));
            let col = mul(sc.st.bg, sc.st.fill_opacity * cell.bg_alpha);
            let up = (cell.c, cell.s * HEX_DRAW);
            for (l, lower) in cells.iter().enumerate() {
                let below = rank.get(l).is_some_and(|&r| r <= k);
                if let Some(lc) = lower.filter(|_| below && l != at) {
                    let low = (lc.c, lc.s * HEX_DRAW);
                    add_halo(&mut hp.path, mesh, feather, up, low, gap, col);
                }
            }
            cell_body(sc, item, cell, *live, &mut hp.path, mesh, feather, true);
        }
        flush_mesh(sc.painter, &hp.meshes, slot);
        let face = Face {
            live: *live,
            ring: has_ring(at, item),
            above: pics.get(k + 1..).unwrap_or(&[]),
        };
        paint_cell_face(sc, item, cell, data_of(item), &face);
    }
}

/// Обычный зазор между нарисованными сотами клетки `shape` (между краями
/// соседей: `2 · (1 − 0,93) · апофема`); не шестигранник — 0.
fn halo_gap(shape: Shape) -> f32 {
    match shape {
        Shape::Hex { s, .. } => 2.0 * (1.0 - HEX_DRAW) * s * COS30,
        _ => 0.0,
    }
}

/// Непрозрачность мелкого знака ниже лежащей соты (бейдж, «−»/«+» шага,
/// отметка переключателя), уходящего под поднятые `above`: гаснет по
/// глубине захода за [`BADGE_COVER_FADE`] — обрезанного края из-под соседа не
/// видно.
fn cover_fade(r: Rect, above: &[(Pos2, f32)]) -> f32 {
    (1.0 - cover_depth(r, above) / BADGE_COVER_FADE).clamp(0.0, 1.0)
}

/// Вырез-зазор поднятой соты `up` на ниже лежащей `low` (`(центр,
/// нарисованная сторона)`): полоса цвета `color` вдоль ребра `up`, обращённого
/// к `low`, шириной до обычного зазора между сотами `gap` — только по
/// картинке `low` (полоса обрезана её шестигранником, за неё не выходит).
/// Без неё ребро поднятой соты и контур соседа, сошедшиеся почти вплотную,
/// читаются двойной линией; с ней между ними — тот же зазор, что в покое.
/// Соседи дальше зазора — ничего. Без выделений.
fn add_halo(
    path: &mut Path,
    mesh: &mut Mesh,
    feather: f32,
    up: (Pos2, f32),
    low: (Pos2, f32),
    gap: f32,
    color: Color32,
) {
    let ((uc, us), (lc, ls)) = (up, low);
    let d = lc - uc;
    if color.a() == 0
        || !(gap > 0.0 && d.is_finite() && us.is_finite() && ls.is_finite())
        || d.length() > 2.0 * (us + ls)
    {
        return;
    }
    // Ребро `j` (вершины `j`, `j + 1` из `hex_pts`) — нормаль под углом
    // `−60° + 60°·j`; к соседу обращено ребро с наибольшей проекцией.
    let normal = |j: usize| {
        let a = (-60.0 + 60.0 * j as f32).to_radians();
        vec2(a.cos(), a.sin())
    };
    let Some(j) = (0..6).max_by(|&a, &b| d.dot(normal(a)).total_cmp(&d.dot(normal(b)))) else {
        return;
    };
    let (au, al) = (us * COS30, ls * COS30);
    let delta = d.dot(normal(j)) - au - al;
    if delta >= gap {
        return;
    }
    let (t0, t1) = (au + delta.max(0.0), au + gap);
    let (inner, outer) = (hex_pts(uc, t0 / COS30), hex_pts(uc, t1 / COS30));
    let mut poly = [Pos2::ZERO; 12];
    // Обход — как у `hex_pts` (по часовой на экране): растушёвка наружу.
    poly[..4].copy_from_slice(&[outer[j], outer[(j + 1) % 6], inner[(j + 1) % 6], inner[j]]);
    let mut n = 4;
    // Обрезка полуплоскостями шестигранника `low` (Сазерленд — Ходжмен).
    let mut buf = [Pos2::ZERO; 12];
    for e in 0..6 {
        let nn = normal(e);
        let inside = |p: Pos2| (p - lc).dot(nn) <= al;
        let mut m = 0;
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let (ia, ib) = (inside(a), inside(b));
            if ia {
                buf[m] = a;
                m += 1;
            }
            if ia != ib && m < buf.len() {
                let (da, db) = ((a - lc).dot(nn) - al, (b - lc).dot(nn) - al);
                buf[m] = a + (b - a) * (da / (da - db));
                m += 1;
            }
        }
        n = m.min(poly.len());
        poly[..n].copy_from_slice(&buf[..n]);
        if n < 3 {
            return;
        }
    }
    path.clear();
    path.add_line_loop(&poly[..n]);
    path.fill(feather, color, mesh);
}

/// Наибольшая полуширина строки с центром `cx` на высотах `rows`, при
/// которой она не заходит под шестигранники `above` (с запасом `pad`):
/// шестигранник, перекрывающий эти высоты сбоку, ограничивает её своим
/// ближним краем на этих высотах; накрывающий сам столбец `cx` — `None`
/// (строку не уложить). Ничего не мешает — бесконечность.
fn side_room(cx: f32, rows: egui::Rangef, above: &[(Pos2, f32)], pad: f32) -> Option<f32> {
    let mut room = f32::INFINITY;
    for &(c, s) in above {
        let a = s * COS30 + pad;
        // Ближайшая к центру шестигранника высота строки.
        let dy = (rows.min - c.y).max(c.y - rows.max).max(0.0);
        let hw = a.min(2.0 * (a - COS30 * dy));
        if hw <= 0.0 || hw.is_nan() {
            continue;
        }
        let (left, right) = (c.x - hw, c.x + hw);
        if (left..=right).contains(&cx) {
            return None;
        }
        room = room.min(if c.x > cx { left - cx } else { cx - right });
    }
    Some(room)
}

/// Насколько прямоугольник `r` заходит под шестигранники `above` — картинки
/// поднятых лупой, лежащие выше (`(центр, нарисованная сторона)`, острием
/// вверх): по каждой — наименьшее перекрытие проекций на оси разделения
/// (нормали рёбер 0°, 60°, 120° и вертикаль — точно для выпуклых фигур),
/// по всем — наибольшее; 0 — не заходит. Без выделений.
fn cover_depth(r: Rect, above: &[(Pos2, f32)]) -> f32 {
    if !r.is_finite() {
        return 0.0;
    }
    let (rc, h) = (r.center(), r.size() * 0.5);
    above
        .iter()
        .map(|&(c, s)| {
            let a = s * COS30;
            [
                (vec2(1.0, 0.0), a),
                (vec2(0.5, COS30), a),
                (vec2(-0.5, COS30), a),
                (vec2(0.0, 1.0), s),
            ]
            .iter()
            .map(|&(n, ext)| {
                let d = (rc - c).dot(n).abs();
                h.x * n.x.abs() + h.y * n.y.abs() + ext - d
            })
            .fold(f32::INFINITY, f32::min)
            .max(0.0)
        })
        .fold(0.0, f32::max)
}

/// Подпись соты, уложенная в форму: левый верхний угол галлеи и галлея.
struct FitLabel {
    pos: Pos2,
    galley: Arc<Galley>,
}

/// Столбец «значок над подписью» (R2, макет `lb2`). Чернила значка высотой
/// `icon_h`, зазор [`LABEL_GAP`] и прописные подписи стоят по центру клетки;
/// подпись — по строке (у всех сот одна базовая линия на высоте прописных).
/// Ширина — сколько позволяет шестигранник на высоте чернил подписи: каждый
/// угол чернил не ближе [`LABEL_PAD`] к внутреннему краю того, что
/// нарисовано у края (`ring` — полоса прогресса, иначе контур 1 pt); лишнее
/// — многоточием. Чернила не заходят и под поднятые лупой соседние соты
/// `above` (с тем же запасом): подпись ниже лежащей соты сужается до видимой
/// части и не бывает обрезана соседом. Возвращает центр значка и подпись; не
/// помещаются и две буквы — `None` (значок тогда по центру, название — в
/// строке состояния).
fn fit_label<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    cell: &Cell,
    text: &str,
    icon_h: f32,
    ring: bool,
    above: &[(Pos2, f32)],
) -> Option<(Pos2, FitLabel)> {
    let (p, c) = (sc.painter, cell.c);
    let u = sc.k * cell.scale;
    let size = font_size((LABEL_SIZE * u).max(LABEL_MIN));
    let font = FontId::proportional(size);
    // Прописные шрифта: чернила «H» от верха строки (кэш, без выделений).
    let caps = sc
        .tc
        .borrow_mut()
        .galley(p, "H", &font, f32::INFINITY)
        .mesh_bounds;
    if text.is_empty() || !caps.is_positive() || !c.is_finite() {
        return None;
    }
    let gap = LABEL_GAP * u;
    let total = icon_h + gap + caps.height();
    let top = c.y - 0.5 * total;
    let icon = Pos2::new(c.x, top + 0.5 * icon_h);
    let row_top = top + icon_h + gap - caps.min.y;
    // Внутренняя апофема: от края формы — контур или полоса прогресса и
    // запас.
    let edge = if ring {
        PROGRESS_INSET + 0.5 * PROGRESS_W
    } else {
        STROKE
    };
    let a = cell.s * HEX_DRAW * COS30 - edge - LABEL_PAD;
    // Полуширина шестигранника (острием вверх) на высоте `y` от центра:
    // вертикальные стороны `|x| ≤ a`, наклонные `½|x| + cos30·|y| ≤ a`.
    let half = |y: f32| a.min(2.0 * (a - COS30 * y.abs()));
    let ppp = p.pixels_per_point();
    let min_w = LABEL_MIN_EMS * size;
    let mut w = (LABEL_W * SQRT_3 * cell.s).min(2.0 * a);
    for _ in 0..LABEL_FIT_TRIES {
        if !(w.is_finite() && w >= min_w) {
            return None;
        }
        let g = sc.tc.borrow_mut().galley(p, text, &font, w);
        let pos = Pos2::new(c.x - 0.5 * g.size().x, row_top).round_to_pixels(ppp);
        let ink = g.mesh_bounds.translate(pos.to_vec2());
        if !ink.is_positive() {
            return None;
        }
        let y = (ink.min.y - c.y).abs().max((ink.max.y - c.y).abs());
        let x = (ink.min.x - c.x).abs().max((ink.max.x - c.x).abs());
        // Поднятые соседи сбоку сужают подпись; сосед поперёк столбца — её нет.
        let room = side_room(c.x, ink.y_range(), above, LABEL_PAD)?;
        let over = (x - half(y)).max(x - room);
        if over <= 0.0 {
            return Some((icon, FitLabel { pos, galley: g }));
        }
        // Уже на перебор и полпикселя на округление угла — от ширины самой
        // строки (она бывает уже ширины переноса: сужение до неё ничего не
        // меняет).
        w = (w.min(2.0 * x) - 2.0 * over - 0.5).min(w - 1.0);
    }
    None
}

/// Подпись места: узел — его подпись, циклический — «Ещё» / «К началу».
fn label_text<'d, A>(item: &Item, data: Option<&'d NodeData<'_, A>>) -> &'d str {
    match (item.kind, data) {
        (ItemKind::Nav { back_to_start, .. }, _) => {
            if back_to_start {
                TEXT_BACK
            } else {
                TEXT_MORE
            }
        }
        (_, Some(d)) => d.label(),
        _ => "",
    }
}

/// Что нужно лицу соты сверх её самой.
struct Face<'o> {
    /// Живые значения (подпрыгивание бейджа).
    live: Live,
    /// Прогресс (удержание) нарисован по контуру: подпись держится от него.
    ring: bool,
    /// Картинки поднятых лупой сот, лежащие выше (подпись и бейдж под них
    /// не заходят).
    above: &'o [(Pos2, f32)],
}

/// Содержимое соты: значок (или лицо шага, точки «Ещё»), отметка
/// переключателя, бейдж, подпись (прогресс — по контуру, в меше сот).
fn paint_cell_face<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    item: &Item,
    cell: &Cell,
    data: Option<&NodeData<'_, A>>,
    face: &Face<'_>,
) {
    let (live, ring, above) = (face.live, face.ring, face.above);
    let (p, st, k, a, f) = (sc.painter, sc.st, sc.k, cell.alpha, item.flags);
    let sd = cell.s * HEX_DRAW;
    let u = k * cell.scale;
    let marked = f.selected || f.child_selected;
    let fg = if !cell.on {
        st.fg_disabled
    } else if marked || f.checked == Some(true) {
        st.accent
    } else if cell.hot {
        st.fg_hover
    } else {
        st.fg
    };
    // Значок и подпись дальних клеток поля бледнее (R14).
    let fg = mul(fg, a * cell.ink);

    // Подпись (R2): внутри клетки под значком; значок тогда выше центра. У
    // поля подпись показывает и лупа — клетки «рядом» (`g > 0,5`).
    let frame = sc.frame;
    let reason =
        cell.hot || cell.focused || marked || cell.g > NEAR_G || (frame.filter_active && f.matched);
    let show_label = !frame.collapsed
        && !f.open
        && cell.s >= LABEL_MIN_SIDE
        && match label_mode(sc) {
            Labels::Always => frame.open.is_none() || reason,
            Labels::Auto => reason,
            Labels::None => false,
        };
    // Значок узла — галлея (у точек «Ещё», стрелки «К началу» и лица шага
    // её нет).
    let glyph = match (item.kind, data) {
        (ItemKind::Node { .. }, Some(d)) if !matches!(d.kind(), NodeKind::Stepper { .. }) => {
            icon_galley(sc.tc, p, d.glyph(), d.label(), st.icon_size * cell.scale)
        }
        _ => None,
    };
    // Высота значка в столбце — номинальная (доля размера значка), не
    // чернила конкретного глифа: подписи всех сот одного масштаба стоят на
    // одной базовой линии; сам значок — по центру своих чернил.
    let icon_h = ICON_INK * st.icon_size * cell.scale;
    let fit = show_label
        .then(|| fit_label(sc, cell, label_text(item, data), icon_h, ring, above))
        .flatten();
    let ic = fit.as_ref().map_or(cell.c, |(ic, _)| *ic);
    // Чернила значка на месте — бейдж их обходит.
    let icon_rect = glyph.as_ref().and_then(|g| {
        let pos = egui_mods_core::text::ink_centered(ic, g, p.pixels_per_point());
        let r = g.mesh_bounds.translate(pos.to_vec2());
        r.is_positive().then_some(r)
    });

    match item.kind {
        ItemKind::Nav {
            back_to_start,
            matches_elsewhere,
            ..
        } => {
            if back_to_start {
                let s = Stroke::new(1.6 * u.max(0.7), fg);
                let tip = ic + vec2(-4.0 * u, 0.0);
                p.line_segment([ic + vec2(2.0 * u, -5.0 * u), tip], s);
                p.line_segment([tip, ic + vec2(2.0 * u, 5.0 * u)], s);
            } else {
                for dx in [-6.0, 0.0, 6.0] {
                    p.circle_filled(ic + vec2(dx * u, 0.0), 1.8 * u, fg);
                }
            }
            if matches_elsewhere > 0 {
                let count = u32::try_from(matches_elsewhere).unwrap_or(u32::MAX);
                let b = Badge::Count(count);
                cell_badge(sc, cell.c, cell.s, b, u, icon_rect, a, above);
            }
        }
        ItemKind::Free { .. } => {}
        ItemKind::Node { .. } => {
            let Some(d) = data else {
                return;
            };
            match (d.kind(), glyph) {
                (&NodeKind::Stepper { value, step, .. }, _) => {
                    let dim = mul(st.fg_dim, a * cell.ink);
                    let rr = sd * COS30;
                    // Знаки у краёв: под поднятой соседней сотой гаснут — оба
                    // сразу (один «−» читался бы знаком числа).
                    let sign = |dx: f32| {
                        let size = Vec2::splat(stepper_sign_size(u) * 1.2);
                        cover_fade(Rect::from_center_size(ic + vec2(dx, 0.0), size), above)
                    };
                    let signs = sign(-STEPPER_SIDE * rr).min(sign(STEPPER_SIDE * rr));
                    let colors = (fg, dim);
                    stepper_face(sc.tc, p, ic, rr, (value, step), u, colors, signs);
                }
                (_, Some(g)) => icon_ink_galley(p, ic, g, fg),
                (_, None) => {}
            }
            if let NodeKind::Toggle { on } = *d.kind() {
                let at = cell.c + vec2(0.0, TOGGLE_DY * sd);
                let r = (3.0 * u).max(1.5);
                let seen = cover_fade(
                    Rect::from_center_size(at, Vec2::splat(2.0 * r + 2.0)),
                    above,
                );
                if seen > 0.0 {
                    toggle_mark(p, at, r, on, st, a * cell.ink * seen);
                }
            }
            if let Some(b) = d.badge() {
                let u = u * live::bump_scale(live.bump, BUMP_AMP);
                cell_badge(sc, cell.c, cell.s, b, u, icon_rect, a, above);
            }
        }
    }

    if let Some((_, l)) = fit {
        let col = mul(if cell.on { st.fg } else { st.fg_disabled }, a * cell.ink);
        p.galley(l.pos, l.galley, col);
    }
}

/// Карточка хаба — шестигранник 1,75·S на 93 %: развёрнута — название и
/// подсказка (живая часть) строки состояния; свёрнута и в классе `Hub` —
/// значок `Hub` (или плюс). Бейдж и полоса статуса `Hub` — всегда; фокус —
/// контур 1 pt внутри.
fn paint_card<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    hp: &mut HexPaint,
    c: Pos2,
    s: f32,
    expand: f32,
    live: Live,
) {
    let (p, st, k, fade) = (sc.painter, sc.st, sc.k, sc.fade);
    let hub = sc.inp.hub;
    let sd = s * HEX_DRAW;
    let hot = sc.inp.enabled && sc.inp.hovered == Some(TargetKey::Hub);
    let focused = sc.inp.focus == Some(TargetKey::Hub);
    let bg = mul(
        if hot { st.node_bg_hover } else { st.node_bg },
        st.fill_opacity * fade,
    );
    let line = mul(if focused { st.focus_ring } else { st.line }, fade);
    let feather = 1.0 / p.pixels_per_point().max(0.1);
    if let Some(mesh) = pool_mesh(&mut hp.meshes, MESH_CARD) {
        add_hex(&mut hp.path, mesh, feather, c, sd, bg, line, STROKE);
        if let Some(v) = live.ring {
            let track = mul(st.line, PROGRESS_TRACK * fade);
            let fill = mul(st.accent, fade);
            add_progress(&mut hp.path, mesh, feather, c, sd, v, track, fill);
        }
    }
    flush_mesh(p, &hp.meshes, MESH_CARD);

    let e = easing::cubic_out(expand);
    let fg = mul(if hot { st.fg_hover } else { st.fg }, fade);
    // Свёрнута — значок (или плюс); развёрнута — тексты; посередине — смена.
    // Тексты — в классах `Full` (название и подсказка) и `Compact` (только
    // название); в `Tiny` и `Hub` карточка мала — значок.
    let class = sc.inp.class;
    let with_texts = matches!(class, Class::Full | Class::Compact);
    let (face, texts) = if with_texts {
        ((1.0 - 2.0 * e).max(0.0), (2.0 * e - 1.0).max(0.0))
    } else {
        (1.0, 0.0)
    };
    if face > 0.0 {
        // Значок (плюс) — в той же доле карточки, что при 480 (20 pt):
        // карточка, зажатая снизу целью попадания (класс `Hub`), не
        // остаётся с крошечным значком.
        // Кнопка-хаб класса `Hub` — сама по себе кнопка: значок крупнее.
        let ik = if class == Class::Hub {
            HUB_BUTTON_ICON_K
        } else {
            CARD_ICON_K
        };
        let want = ik * sd * COS30 / st.icon_size;
        let grow = if want.is_finite() { want.max(1.0) } else { 1.0 };
        match &hub.glyph {
            Some(g) => {
                let size = st.icon_size * grow;
                icon_ink(sc.tc, p, c, Some(g), "", size, mul(fg, face));
            }
            None => {
                let arm = CARD_PLUS * k * grow;
                let s = Stroke::new((1.6 * k).max(1.0), mul(fg, face));
                p.line_segment([c - vec2(arm, 0.0), c + vec2(arm, 0.0)], s);
                p.line_segment([c - vec2(0.0, arm), c + vec2(0.0, arm)], s);
            }
        }
    }
    if texts > 0.0 {
        let colors = (mul(st.fg, fade * texts), mul(st.fg_dim, fade * texts));
        paint_card_texts(sc, c, sd, class == Class::Full, colors);
    }
    if let Some(b) = hub.badge {
        // Карточка не стоит впритык к сотам (зазор до кольца — больше
        // бейджа): бейдж — на середине правого верхнего ребра, внутри он
        // лёг бы на название.
        let u = k * live::bump_scale(live.bump, BUMP_AMP);
        let at = c + vec2(0.5 * sd * COS30, -0.75 * sd);
        badge(sc.tc, p, at, 0.0, b, st, u, fade);
    }
}

/// Название и живая часть строки состояния по центру карточки `c` со
/// стороной `sd` (макет `.hubcard`): перенос по словам на 84 pt (не шире
/// карточки), название и подсказка — до двух строк каждая (лишнее —
/// многоточием); без `hint` — только название. Строки по центру, вертикаль —
/// по метрикам строк.
fn paint_card_texts<A>(
    sc: &Scene<'_, '_, '_, '_, A>,
    c: Pos2,
    sd: f32,
    hint: bool,
    (fg, dim): (Color32, Color32),
) {
    let (p, k, tc) = (sc.painter, sc.k, sc.tc);
    let (title, live) = status_texts(sc);
    let max_w = (2.0 * sd * COS30 - 2.0 * CARD_PAD * k).min(CARD_W * k);
    if !(max_w.is_finite() && max_w > 1.0) {
        return;
    }
    let tf = FontId::proportional(font_size((CARD_TITLE * k).max(9.0)));
    let hf = FontId::proportional(font_size((CARD_HINT * k).max(LABEL_MIN)));
    let tg = tc.borrow_mut().galley_wrapped(p, title, &tf, max_w, 2);
    let hg = hint.then(|| {
        tc.borrow_mut()
            .galley_fmt_wrapped(p, format_args!("{live}"), &hf, max_w, 2)
    });
    let hg = hg.filter(|g| !g.job.text.is_empty());
    let gap = CARD_GAP * k;
    let th = tg.rect.height();
    let h = th + hg.as_ref().map_or(0.0, |g| gap + g.rect.height());
    let top = c.y - 0.5 * h;
    if !(top.is_finite() && c.x.is_finite()) {
        return;
    }
    // Строки центрованы на x = 0 галлеи (`halign = Center`).
    let at = |g: &egui::Galley, y: f32| Pos2::new(c.x - g.rect.center().x, y - g.rect.min.y);
    p.galley(at(&tg, top), tg.clone(), fg);
    if let Some(hg) = hg {
        p.galley(at(&hg, top + th + gap), hg.clone(), dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Апофема-расстояние точки `p` до края шестигранника `c, s` (внутри —
    /// положительное): минимум по шести полуплоскостям.
    fn inset_of(c: Pos2, s: f32, p: Pos2) -> f32 {
        let a = s * COS30;
        (0..6)
            .map(|i| {
                let ang = (-60.0 + 60.0 * i as f32).to_radians();
                let n = vec2(ang.cos(), ang.sin());
                a - (p - c).dot(n)
            })
            .fold(f32::INFINITY, f32::min)
    }

    /// Точка по длине вдоль контура совпадает с оракулом-перебором (шаг по
    /// рёбрам с накоплением длины); контур замкнут; путь монотонен.
    #[test]
    fn perimeter_point_matches_walk_oracle() {
        let (c, s) = (Pos2::new(40.0, 50.0), 30.0);
        let pts = hex_pts(c, s);
        let per = 6.0 * s;
        for k in 0..=600 {
            let u = k as f32 / 600.0;
            // Оракул: пройти `u · периметр` по рёбрам.
            let mut left = u * per;
            let mut want = pts[0];
            for i in 0..6 {
                let (a, b) = (pts[i], pts[(i + 1) % 6]);
                let len = (b - a).length();
                if left <= len {
                    want = a + (b - a) * (left / len);
                    break;
                }
                left -= len;
                want = b;
            }
            let got = hex_perimeter_point(c, s, u);
            assert!((got - want).length() < 1e-3, "u={u}: {got:?} vs {want:?}");
            assert!(inset_of(c, s, got).abs() < 1e-3, "на контуре");
        }
        // Замыкание: 0 и 1 — верхняя вершина; старт — по часовой (вправо).
        assert!((hex_perimeter_point(c, s, 0.0) - pts[0]).length() < 1e-4);
        assert!((hex_perimeter_point(c, s, 1.0) - pts[0]).length() < 1e-3);
        assert!(hex_perimeter_point(c, s, 0.05).x > c.x, "по часовой");
        // Мусор не паникует и даёт точку контура.
        for u in [f32::NAN, -1.0, 2.0, f32::INFINITY] {
            assert!(hex_perimeter_point(c, s, u).is_finite());
        }
    }

    /// Длина ломаной дуги — ровно доля периметра и монотонна по `u`.
    #[test]
    fn arc_length_is_fraction_and_monotonic() {
        let (c, s) = (Pos2::new(0.0, 0.0), 20.0);
        let mut prev = -1.0;
        for k in 0..=240 {
            let u = k as f32 / 240.0;
            let mut buf = [Pos2::ZERO; 8];
            let n = hex_arc(c, s, u, &mut buf);
            assert!((1..=7).contains(&n));
            let len: f32 = buf[..n].windows(2).map(|w| (w[1] - w[0]).length()).sum();
            assert!((len - u * 6.0 * s).abs() < 1e-2, "u={u}: {len}");
            assert!(len >= prev - 1e-4, "монотонно");
            prev = len;
        }
    }

    /// Вершины меша прогресса — внутри формы и не ближе к краю, чем контур
    /// 1 pt (фокус и прогресс не перекрываются): 0, 35, 62, 100 %.
    #[test]
    fn progress_mesh_inside_and_clear_of_contour() {
        let (c, sd) = (Pos2::new(100.0, 100.0), 31.6);
        let col = Color32::from_rgb(10, 120, 250);
        for v in [0.0, 0.35, 0.62, 1.0] {
            let (mut path, mut mesh) = (Path::default(), Mesh::default());
            add_progress(&mut path, &mut mesh, 1.0, c, sd, v, Color32::GRAY, col);
            assert!(!mesh.is_empty(), "v={v}: хотя бы дорожка");
            for vert in &mesh.vertices {
                let d = inset_of(c, sd, vert.pos);
                // Край полосы с растушёвкой: средняя линия 2,75 − 1 − 0,5.
                assert!(
                    d >= STROKE - 1e-3,
                    "v={v}: вершина {:?} у края ({d})",
                    vert.pos
                );
            }
            let filled = mesh.vertices.iter().any(|x| x.color == col);
            assert_eq!(filled, v > 0.0, "v={v}");
        }
    }
}
