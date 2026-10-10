//! Кадр: измерение узлов, пересборка раскладки по версии, culling,
//! контекст отрисовки.

pub(crate) mod edges;
pub(crate) mod grid;
pub(crate) mod minimap;
pub(crate) mod nodes;
pub(crate) mod overlay;
pub(crate) mod pulse;

use std::collections::BTreeSet;
use std::hash::{BuildHasher, Hash, Hasher};

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Painter, Pos2, Rect, Vec2};
use emath::GuiRounding as _;

use crate::body::{Body, FontKind};
use crate::config::{Direction, GraphConfig, LayoutKind};
use crate::events::GraphEvents;
use crate::graph::Graph;
use crate::ids::NodeId;
use crate::layout::{Csr, LayoutEdge, LayoutInput, layout};
use crate::state::{GraphState, LayoutAnim, LayoutCache};
use crate::theme::GraphTheme;
use crate::view::GraphView;

/// Ширина полосы вида у левого края узла (графовые единицы): текст шапки
/// и тела начинается после неё и `node_padding.x`. Одна константа для
/// раскладки (ширина узла), отрисовки и hit-test — иначе на крайних zoom
/// текст уезжает относительно места, отведённого раскладкой, и курсор
/// попадает не в тот символ.
pub(crate) const KIND_STRIP: f32 = 3.0;

/// Запас ширины под faux-bold в раскладке (графовые единицы, = 1 px при
/// `pixels_per_point = 1`). Сама копия сдвигается ровно на один *физический*
/// пиксель (`1 / pixels_per_point`) при любом zoom и сдвиге камеры: дробный
/// сдвиг после привязки обеих копий к пикселям давал бы 0 или 1 px в
/// зависимости от pan — двойные штрихи на мелком тексте. Запас 1.0 покрывает
/// сдвиг при `zoom ≥ 1 / ppp`; ниже запаса не хватает (сдвиг в графовых
/// единицах больше), но
/// проверка «влезает в узел» при рисовании учитывает его точно. Настоящее жирное
/// начертание (`GraphTheme::font_bold`) всегда лучше faux-bold.
pub(crate) const FAUX_BOLD_DX: f32 = 1.0;

/// Отступ текста от левого края узла (графовые единицы).
pub(crate) fn text_inset(cfg: &GraphConfig) -> f32 {
    KIND_STRIP + cfg.node_padding.x
}

/// Экранная ширина *закраски* полосы вида: `KIND_STRIP × zoom`, но не
/// тоньше 1 px (видна издалека) и не толще 4 px. Чисто визуальная — на
/// отступ текста ([`text_inset`]) не влияет.
pub(crate) fn kind_strip_px(zoom: f32) -> f32 {
    (KIND_STRIP * zoom).clamp(1.0, 4.0)
}

/// Сколько символов строки видно при лимите `max_line_chars`: `None` —
/// строка целиком, `Some(k)` — первые `k` символов, за ними «…».
pub(crate) fn visible_chars(line_chars: u32, max: Option<usize>) -> Option<u32> {
    let max = u32::try_from(max?).unwrap_or(u32::MAX).max(1);
    (line_chars > max).then(|| max - 1)
}

/// Префикс `s` из `n` символов.
pub(crate) fn char_prefix(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// Только печатный ASCII: ширина моноширинного текста = символы × advance.
pub(crate) fn plain_ascii(s: &str) -> bool {
    s.bytes().all(|b| (0x20..0x7F).contains(&b))
}

/// Шрифт спана. `Bold` без `font_bold` — моноширинный (faux-bold рисуется
/// второй галлеей, см. `job_for_line`).
pub(crate) fn font_for(theme: &GraphTheme, kind: FontKind, size: f32) -> FontId {
    let size = egui_mods_core::sanitize::clamp_or(size, 0.001, 512.0, 12.0);
    match kind {
        FontKind::Mono => theme.mono(size),
        FontKind::Ui => theme.ui(size),
        FontKind::Bold => match &theme.font_bold {
            Some(f) => FontId::new(size, f.clone()),
            None => theme.mono(size),
        },
    }
}

/// Нужен ли строке с такими спанами faux-bold-оверлей.
pub(crate) fn needs_faux_bold(theme: &GraphTheme, spans: &[crate::body::Span]) -> bool {
    theme.font_bold.is_none() && spans.iter().any(|s| s.font == FontKind::Bold)
}

/// Однострочная раскладка текста (заголовок, подзаголовок, футер): `\n`
/// не переносит строку — ширина и отрисовка совпадают.
pub(crate) fn one_line_job(text: &str, font: FontId, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.break_on_newline = false;
    job.wrap.max_width = f32::INFINITY;
    job
}

/// Раскладка строки тела `line` — одна и та же для измерения (раскладка
/// узлов) и отрисовки: обрезка по `max_chars` с «…», шрифты спанов.
/// `bold_overlay` — вторая галлея faux-bold: тот же текст до последнего
/// `Bold`-спана, прочие спаны прозрачны (позиции глифов совпадают с
/// основной галлеей), рисуется со сдвигом [`FAUX_BOLD_DX`].
pub(crate) fn job_for_line(
    body: &Body,
    line: usize,
    theme: &GraphTheme,
    size: f32,
    max_chars: Option<usize>,
    bold_overlay: bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.break_on_newline = false;
    job.wrap.max_width = f32::INFINITY;
    let Some(l) = body.line_ref(line) else {
        return job;
    };
    let keep = visible_chars(l.meta.chars, max_chars);
    let last_bold = if bold_overlay {
        match l.spans.iter().rposition(|s| s.font == FontKind::Bold) {
            Some(k) => k,
            None => return job,
        }
    } else {
        usize::MAX
    };
    for (k, s) in l.spans.iter().enumerate() {
        if k > last_bold {
            break;
        }
        let mut text = body.span_text(s);
        if let Some(keep) = keep {
            if s.chars.0 >= keep {
                break;
            }
            if s.chars.1 > keep {
                text = char_prefix(text, (keep - s.chars.0) as usize);
            }
        }
        let color = if bold_overlay && s.font != FontKind::Bold {
            Color32::TRANSPARENT
        } else {
            s.color
        };
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font_for(theme, s.font, size),
                color,
                ..Default::default()
            },
        );
    }
    if keep.is_some() && !bold_overlay {
        job.append(
            "…",
            0.0,
            TextFormat {
                font_id: theme.mono(size),
                color: theme.text_dim,
                ..Default::default()
            },
        );
    }
    job
}

/// Контекст отрисовки кадра.
pub(crate) struct PaintCtx<'a> {
    pub painter: &'a Painter,
    pub canvas: Rect,
    pub zoom: f32,
    pub offset: Vec2,
    pub cfg: &'a GraphConfig,
    pub theme: &'a GraphTheme,
    /// Alpha рёбер во время анимации перестроения (0..1).
    pub edge_alpha: f32,
    /// Есть активный набор (hover/выбор) — остальное приглушается.
    pub any_active: bool,
    /// Камера анимируется — текст может временно браться из соседнего
    /// размера, а пересборка галлей идёт под бюджетом.
    pub camera_animating: bool,
    /// Отпечаток шрифтов/цветов, вшитых в галлеи (`text_fingerprint`).
    pub text_fp: u64,
    /// Физических пикселей на точку.
    pub ppp: f32,
}

impl PaintCtx<'_> {
    #[inline]
    pub(crate) fn to_screen(&self, p: Pos2) -> Pos2 {
        self.canvas.min + self.offset + p.to_vec2() * self.zoom
    }

    #[inline]
    pub(crate) fn rect_to_screen(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(r.min), self.to_screen(r.max))
    }
}

/// Истинный размер шрифта текста в физических пикселях при `zoom`
/// (без квантования): порог LOD и цель квантования.
#[inline]
pub(crate) fn text_px_true(font_size: f32, zoom: f32, ppp: f32) -> f32 {
    font_size * zoom * ppp
}

/// Шаг квантования размера: 1 px до 24, 2 px до 48, 4 px выше.
fn px_step(px: f32) -> f32 {
    if px <= 24.0 {
        1.0
    } else if px <= 48.0 {
        2.0
    } else {
        4.0
    }
}

/// Запас при квантовании вниз: `11.95 px` не должно проваливаться в 11 из-за
/// погрешности f32 (`12 × 0.9958…`).
const QUANT_BIAS: f32 = 0.1;

/// Квантованный размер шрифта (целые физические px, ≥ 1, ≤ `max_px`).
///
/// Квантование **вниз** (floor): текст не шире места, отведённого раскладкой,
/// поэтому все узлы при одном zoom получают один размер, а откат на меньший
/// (текст не влезает в узел) нужен лишь изредка. Число различных размеров
/// ограничено (≈ 24 + 12 + 12 при 96), атлас глифов не растёт при плавном
/// zoom. Выше `max_px` — `max_px`, крупный текст рисуется масштабом галлеи.
pub(crate) fn quantize_px(px_true: f32, max_px: f32) -> u16 {
    let max = max_px.clamp(1.0, f32::from(u16::MAX)).floor();
    let t = if px_true.is_finite() { px_true } else { 1.0 } + QUANT_BIAS;
    let q = if t < 25.0 {
        t.floor()
    } else if t < 49.0 {
        24.0 + ((t - 24.0) / 2.0).floor() * 2.0
    } else {
        48.0 + ((t - 48.0) / 4.0).floor() * 4.0
    };
    q.clamp(1.0, max) as u16
}

/// Ближайший меньший квантованный размер (≥ 1): запасной вариант, если
/// текст не влезает в ширину узла.
pub(crate) fn smaller_px(px: u16) -> u16 {
    let p = f32::from(px);
    let q = quantize_px(p - px_step(p), f32::from(u16::MAX));
    if q < px {
        q
    } else {
        px.saturating_sub(1).max(1)
    }
}

/// Размер шрифта в точках для галлеи из `px` физических пикселей: после
/// умножения на `ppp` в epaint снова ровно `px`.
#[inline]
pub(crate) fn px_to_pt(px: u16, ppp: f32) -> f32 {
    f32::from(px) / ppp
}

/// Кэш растянутых копий галлей (см. `Scratch::scaled`).
pub(crate) type ScaledCache = std::collections::HashMap<
    (usize, u32),
    (std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>),
    foldhash::fast::FixedState,
>;

/// Текстовая фигура: позиция привязана к физическим пикселям; при
/// `scale == 1` галлея рисуется без трансформации (родной размер глифов),
/// иначе берётся растянутая копия из `scaled` (крупный текст за
/// `max_text_px`, временная замена размера во время анимации). Копия
/// строится один раз на `(галлея, масштаб)`: `TextShape::transform`
/// глубоко копирует галлею, а делать это на каждый узел каждый кадр (даже
/// при панораме) расточительно.
pub(crate) fn text_shape(
    pos: Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    scale: f32,
    color: Color32,
    ppp: f32,
    scaled: &mut ScaledCache,
) -> egui::epaint::TextShape {
    let pos = pos.round_to_pixels(ppp);
    if (scale - 1.0).abs() <= 1e-4 {
        return egui::epaint::TextShape::new(pos, galley.clone(), color);
    }
    let key = (std::sync::Arc::as_ptr(galley) as usize, scale.to_bits());
    let g = scaled
        .entry(key)
        .or_insert_with(|| {
            let mut t =
                egui::epaint::TextShape::new(Pos2::ZERO, galley.clone(), Color32::PLACEHOLDER);
            t.transform(emath::TSTransform::from_scaling(scale));
            // Оригинал держим в значении: адрес в ключе не переиспользуется.
            (galley.clone(), t.galley)
        })
        .1
        .clone();
    egui::epaint::TextShape::new(pos, g, color)
}

/// Ключ конфигурации, влияющей на размеры/раскладку.
fn layout_key(cfg: &GraphConfig, theme: &GraphTheme, expanded_gen: u64) -> u64 {
    let mut h = foldhash::fast::FixedState::with_seed(0x6C61).build_hasher();
    cfg.font_size.to_bits().hash(&mut h);
    cfg.line_height().to_bits().hash(&mut h);
    cfg.node_padding.x.to_bits().hash(&mut h);
    cfg.node_padding.y.to_bits().hash(&mut h);
    let l = &cfg.layout;
    (l.kind as u8).hash(&mut h);
    (l.direction as u8).hash(&mut h);
    l.node_gap.to_bits().hash(&mut h);
    l.layer_gap.to_bits().hash(&mut h);
    l.track_gap.to_bits().hash(&mut h);
    l.channel_gap.to_bits().hash(&mut h);
    (l.edge_style as u8).hash(&mut h);
    l.edge_radius.to_bits().hash(&mut h);
    l.port_spacing.to_bits().hash(&mut h);
    l.crossing_sweeps.hash(&mut h);
    l.component_gap.to_bits().hash(&mut h);
    l.max_body_lines.hash(&mut h);
    l.max_line_chars.hash(&mut h);
    l.min_node_width.to_bits().hash(&mut h);
    theme.font_mono.hash(&mut h);
    theme.font_ui.hash(&mut h);
    theme.font_bold.hash(&mut h);
    expanded_gen.hash(&mut h);
    h.finish()
}

/// Отпечаток параметров, вшитых в галлеи (размер шрифта, семейства, цвета
/// заголовков): при смене — старые галлеи невалидны.
pub(crate) fn text_fingerprint(cfg: &GraphConfig, theme: &GraphTheme, ppp: f32) -> u64 {
    let mut h = foldhash::fast::FixedState::with_seed(0x7478).build_hasher();
    cfg.font_size.to_bits().hash(&mut h);
    ppp.to_bits().hash(&mut h);
    theme.font_mono.hash(&mut h);
    theme.font_ui.hash(&mut h);
    theme.font_bold.hash(&mut h);
    theme.title.to_array().hash(&mut h);
    theme.subtitle.to_array().hash(&mut h);
    // «…» обрезанных строк: цвет и сам лимит вшиты в галлеи тела.
    theme.text_dim.to_array().hash(&mut h);
    cfg.layout.max_line_chars.hash(&mut h);
    h.finish()
}

/// Размер полосы индекса рёбер по главной оси (графовые единицы).
const EDGE_BAND: f32 = 512.0;

/// Текст футера «… +N строк».
pub(crate) fn footer_text(hidden: usize, out: &mut String) {
    use std::fmt::Write;
    out.clear();
    let _ = write!(out, "… +{hidden}");
}

/// Замеры узлов — вход раскладки и производные тел.
struct Measured {
    sizes: Vec<Vec2>,
    alive: Vec<bool>,
    manual_pos: Vec<Option<Pos2>>,
    /// CSR ширин *показанных* строк по слоту.
    line_w_start: Vec<u32>,
    line_w: Vec<f32>,
    lines_shown: Vec<u32>,
    truncated: Vec<bool>,
}

/// Ширина однострочного текста шрифтом `font`: печатный ASCII моноширинным
/// — `символы × adv`, иначе галлеей (CJK/emoji/fallback-глифы шире `adv`).
fn text_width(painter: &Painter, text: &str, font: &FontId, mono: bool, adv: f32) -> f32 {
    if mono && plain_ascii(text) {
        text.len() as f32 * adv
    } else {
        painter
            .layout_job(one_line_job(text, font.clone(), Color32::WHITE))
            .rect
            .width()
    }
}

/// Ширина строки тела `i` — той же раскладкой, что рисуется
/// (`job_for_line`), с быстрым путём для моноширинного печатного ASCII.
/// Галлеи — из кэша `Fonts` и только при пересборке раскладки, не в кадре.
fn line_width(
    painter: &Painter,
    body: &Body,
    i: usize,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    adv: f32,
) -> f32 {
    let Some(l) = body.line_ref(i) else {
        return 0.0;
    };
    let max = cfg.layout.max_line_chars;
    let faux = theme.font_bold.is_none();
    let fast = visible_chars(l.meta.chars, max).is_none()
        && plain_ascii(l.text)
        && l.spans
            .iter()
            .all(|s| s.font == FontKind::Mono || (faux && s.font == FontKind::Bold));
    let w = if fast {
        l.meta.chars as f32 * adv
    } else {
        painter
            .layout_job(job_for_line(body, i, theme, cfg.font_size, max, false))
            .rect
            .width()
    };
    if needs_faux_bold(theme, l.spans) {
        w + FAUX_BOLD_DX
    } else {
        w
    }
}

/// Измерить все узлы графа (размеры по слоту, ширины строк, лимиты тела).
fn measure<N>(
    painter: &Painter,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    expanded: &BTreeSet<NodeId>,
) -> Measured {
    let n_slots = graph.node_slots();
    let pad = cfg.node_padding;
    let header_h = cfg.header_height();
    let line_h = cfg.line_height();
    let mono = theme.mono(cfg.font_size);
    let title_font = font_for(theme, FontKind::Bold, cfg.font_size);
    let faux = theme.font_bold.is_none();
    let adv = painter
        .layout_no_wrap("0".to_owned(), mono.clone(), Color32::WHITE)
        .rect
        .width()
        .max(1.0);
    let inset = text_inset(cfg);

    let mut m = Measured {
        sizes: vec![Vec2::ZERO; n_slots],
        alive: vec![false; n_slots],
        manual_pos: vec![None; n_slots],
        line_w_start: vec![0u32; n_slots + 1],
        line_w: Vec::new(),
        lines_shown: vec![0u32; n_slots],
        truncated: vec![false; n_slots],
    };
    let mut fmt = String::new();

    for slot in 0..n_slots as u32 {
        m.line_w_start[slot as usize] = m.line_w.len() as u32;
        let Some(node) = graph.node_by_slot(slot) else {
            continue;
        };
        let id = graph.node_id_of_slot(slot).expect("живой слот");
        m.alive[slot as usize] = true;
        m.manual_pos[slot as usize] = node.pos;
        // Жирное семейство — не моноширинное по определению: меряем галлеей.
        let title_w = text_width(painter, &node.title, &title_font, faux, adv)
            + if faux { FAUX_BOLD_DX } else { 0.0 };
        let sub_w = node
            .subtitle
            .as_ref()
            .map_or(0.0, |s| text_width(painter, s, &mono, true, adv) + 12.0);
        let hw = title_w + sub_w;
        let total = node.body.line_count();
        let shown = match cfg.layout.max_body_lines {
            Some(max) if total > max && !expanded.contains(&id) => max,
            _ => total,
        };
        m.lines_shown[slot as usize] = shown as u32;
        m.truncated[slot as usize] = shown < total;
        let mut body_w = 0.0f32;
        // Скрытые строки не меряются: раскрытие меняет `expanded_gen` →
        // ключ раскладки → полный перемер.
        for i in 0..shown {
            let w = line_width(painter, &node.body, i, cfg, theme, adv);
            m.line_w.push(w);
            body_w = body_w.max(w);
        }
        if shown < total {
            footer_text(total - shown, &mut fmt);
            body_w = body_w.max(text_width(painter, &fmt, &mono, true, adv));
        }
        let mut w = (hw + inset + pad.x)
            .max(body_w + inset + pad.x)
            .max(cfg.layout.min_node_width);
        let mut h = header_h;
        if total > 0 {
            h += pad.y * 2.0 + shown as f32 * line_h;
            if shown < total {
                h += line_h;
            }
        }
        if let Some(hint) = view.node_size_hint(node) {
            w = w.max(egui_mods_core::sanitize::clamp_or(hint.x, 0.0, 1e9, 0.0));
            h = h.max(egui_mods_core::sanitize::clamp_or(hint.y, 0.0, 1e9, 0.0));
        }
        m.sizes[slot as usize] = Vec2::new(w.ceil(), h.ceil());
    }
    m.line_w_start[n_slots] = m.line_w.len() as u32;
    m
}

/// Пересобрать раскладку, если версия графа/конфигурация изменились.
///
/// Правка только тел (`Graph::node_body_mut` → `content_version`) —
/// перемер узлов; совпали все размеры — раскладка (чистая функция
/// размеров, рёбер, входа и конфигурации) не пересчитывается, обновляются
/// только производные тел. Иначе — полная пересборка.
pub(crate) fn ensure_layout<N>(
    painter: &Painter,
    graph: &Graph<N>,
    view: &dyn GraphView<N>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    state: &mut GraphState,
    events: &mut GraphEvents,
) {
    let key = layout_key(cfg, theme, state.expanded_gen);
    let same_layout = !state.invalidated
        && state.layout.version == Some(graph.version())
        && state.layout.instance == graph.instance_id()
        && state.layout.key == key;
    if same_layout && state.layout.content == graph.content_version() {
        return;
    }
    let t0 = std::time::Instant::now();
    let Measured {
        sizes,
        alive,
        mut manual_pos,
        line_w_start,
        line_w,
        lines_shown,
        truncated,
    } = measure(painter, graph, view, cfg, theme, &state.expanded);
    if same_layout && cfg.layout.kind == LayoutKind::Manual {
        // Content-only remeasurement меняет размер, но не владельца позиции.
        // Новая structural/layout cohort использует только свежий Node::pos.
        for (slot, pos) in manual_pos.iter_mut().enumerate() {
            if alive[slot]
                && let Some(rect) = state.rects.get(slot)
                && *rect != Rect::NOTHING
                && rect.is_finite()
            {
                *pos = Some(rect.min);
            }
        }
    }
    if same_layout && sizes == state.layout.sizes {
        let lc = &mut state.layout;
        lc.content = graph.content_version();
        lc.line_w_start = line_w_start;
        lc.line_w = line_w;
        lc.lines_shown = lines_shown;
        lc.truncated = truncated;
        return;
    }
    state.invalidated = false;

    let n_slots = graph.node_slots();
    let e_slots = graph.edge_slots();

    let mut edges: Vec<LayoutEdge> = Vec::with_capacity(graph.edge_count());
    let mut edge_ends = vec![(u32::MAX, u32::MAX); e_slots];
    for (eid, e) in graph.edges() {
        if !graph.contains(e.from) || !graph.contains(e.to) {
            continue;
        }
        edges.push(LayoutEdge {
            id: eid.slot(),
            from: e.from.slot(),
            to: e.to.slot(),
            from_port: e.from_port,
            to_port: e.to_port,
            order: e.kind.order(),
        });
        edge_ends[eid.slot() as usize] = (e.from.slot(), e.to.slot());
    }

    let result = layout(&LayoutInput {
        sizes: &sizes,
        alive: &alive,
        edges: &edges,
        entry: graph.entry().map(|e| e.slot()),
        cfg: &cfg.layout,
        manual_pos: &manual_pos,
    });

    // Анимация перестроения: откуда едут выжившие узлы.
    if cfg.animate_layout && state.had_layout && cfg.anim_duration > 0.0 {
        let mut from = vec![Rect::NOTHING; n_slots];
        for slot in 0..n_slots as u32 {
            if alive[slot as usize] {
                let old = state.drawn_rect(slot);
                if old != Rect::NOTHING && old.is_finite() {
                    from[slot as usize] = old;
                }
            }
        }
        // Есть ли реально движущиеся узлы.
        let moving = from
            .iter()
            .zip(&result.rects)
            .any(|(a, b)| *a != Rect::NOTHING && (a.min - b.min).length() > 0.5);
        state.anim = moving.then_some(LayoutAnim {
            from,
            t: 0.0,
            dur: cfg.anim_duration,
        });
    } else {
        state.anim = None;
    }

    state.rects.clone_from(&result.rects);
    state.path_overrides.clear();

    let out_edges = Csr::build(n_slots, edges.iter().map(|e| (e.from, e.id)));
    let in_edges = Csr::build(n_slots, edges.iter().map(|e| (e.to, e.id)));
    let mut path_of_edge = vec![u32::MAX; e_slots];
    for (i, p) in result.paths.iter().enumerate() {
        if let Some(slot) = path_of_edge.get_mut(p.edge as usize) {
            *slot = i as u32;
        }
    }

    let generations: Vec<u32> = (0..n_slots as u32)
        .map(|s| graph.node_id_of_slot(s).map_or(0, |id| id.generation()))
        .collect();
    // Индекс маршрутов по полосам главной оси.
    let main = |r: &Rect| -> (f32, f32) {
        match cfg.layout.direction {
            Direction::TopDown => (r.min.y, r.max.y),
            Direction::LeftRight => (r.min.x, r.max.x),
        }
    };
    let band_origin = if result.bounds == Rect::NOTHING {
        0.0
    } else {
        main(&result.bounds).0
    };
    let band_of = |v: f32| -> u32 { ((v - band_origin) / EDGE_BAND).floor().max(0.0) as u32 };
    let n_bands = if result.bounds == Rect::NOTHING {
        0
    } else {
        (band_of(main(&result.bounds).1) as usize).saturating_add(1)
    };
    let mut memberships = Some(0_usize);
    if n_bands <= 65_536 {
        for path in &result.paths {
            if path.bbox == Rect::NOTHING {
                continue;
            }
            let (lo, hi) = main(&path.bbox);
            let lo = band_of(lo) as usize;
            let hi = (band_of(hi) as usize).min(n_bands.saturating_sub(1));
            let count = hi.checked_sub(lo).map_or(0, |n| n + 1);
            memberships = memberships
                .and_then(|n| n.checked_add(count))
                .filter(|n| *n <= 1_048_576);
            if memberships.is_none() {
                break;
            }
        }
    } else {
        memberships = None;
    }
    let mut band_pairs: Vec<(u32, u32)> = Vec::new();
    if let Some(count) = memberships {
        band_pairs.reserve(count);
        for (i, p) in result.paths.iter().enumerate() {
            if p.bbox == Rect::NOTHING {
                continue;
            }
            let (lo, hi) = main(&p.bbox);
            for b in band_of(lo)..=band_of(hi).min(n_bands.saturating_sub(1) as u32) {
                band_pairs.push((b, i as u32));
            }
        }
    }
    state.stats.edge_index_fallback = memberships.is_none();
    let edge_bands = if memberships.is_some() {
        Csr::build(n_bands, band_pairs.iter().copied())
    } else {
        Csr::default()
    };
    events.layout_budget_exceeded = result.budget_fallback;
    state.nodes_moved = false;
    state.scratch.edge_stamp.clear();
    state.scratch.edge_stamp.resize(result.paths.len(), 0);
    state.scratch.label_galleys.clear();
    state.scratch.scaled.clear();

    // Чистка состояния от мёртвых id.
    state.selection.retain(|id| graph.contains(*id));
    state.expanded.retain(|id| graph.contains(*id));
    if state.anchor.is_some_and(|a| !graph.contains(a)) {
        state.anchor = state.selection.iter().next_back().copied();
    }
    if state.hovered.is_some_and(|h| !graph.contains(h)) {
        state.hovered = None;
        state.hovered_line = None;
    }
    state.scratch.related_nodes.clear();
    state.scratch.related_nodes.resize(n_slots, false);
    state.scratch.related_edges.clear();
    state
        .scratch
        .related_edges
        .resize(result.paths.len(), false);
    state.scratch.marked_nodes.clear();
    state.scratch.marked_edges.clear();

    state.layout = LayoutCache {
        version: Some(graph.version()),
        content: graph.content_version(),
        instance: graph.instance_id(),
        generations,
        key,
        result,
        out_edges,
        in_edges,
        edge_ends,
        path_of_edge,
        sizes,
        line_w_start,
        line_w,
        lines_shown,
        truncated,
        minimap_dirty: true,
        edge_bands,
        band_origin,
        band_size: EDGE_BAND,
    };
    state.stats.layouts += 1;
    state.stats.last_layout_ms = t0.elapsed().as_secs_f32() * 1000.0;
    events.layout_rebuilt = true;
    if !state.had_layout || cfg.fit_on_change || !state.camera.touched {
        state.pending_fit = true;
    }
    state.had_layout = true;
}

/// Видимый набор узлов/рёбер (индексы: слоты узлов, индексы маршрутов).
pub(crate) fn collect_visible(state: &mut GraphState, cfg: &GraphConfig, canvas: Rect) {
    let vis = state.camera.visible_graph_rect(canvas);
    // Считаем «камера двигается» до деструктуризации `state` (см. `linear` ниже).
    let camera_moving = state.camera.is_animating() || state.pan_velocity != egui::Vec2::ZERO;
    let GraphState {
        layout,
        scratch,
        rects,
        anim,
        path_overrides,
        nodes_moved,
        galleys,
        ..
    } = state;
    let res = &layout.result;
    scratch.visible_nodes.clear();
    scratch.visible_edges.clear();
    // Линейный проход по всем рёбрам, если:
    // 1. идёт анимация раскладки (`anim`) или узлы двигали;
    // 2. layout не слоистый / нет слоёв (band-индекс не строится);
    // 3. камера **активно** двигается — pan-инерция после MMB-drag или
    //    ease-out после zoom-by. Band-индекс по главной оси рассчитан
    //    относительно `bounds` раскладки; во время быстрых pan/zoom
    //    рёбра, у которых `bbox` заходит за границы `bounds` (петли,
    //    внешние каналы обратных рёбер), на пограничных кадрах могли
    //    проваливаться в чужую полосу. Линейный проход в момент
    //    интеракции их удерживает — цена: O(paths) по bbox-intersect
    //    вместо O(видимых полос), заметно только на графах в десятки
    //    тысяч рёбер, а «дырок» на экране больше нет.
    let linear = anim.is_some()
        || *nodes_moved
        || !path_overrides.is_empty()
        || cfg.layout.kind != LayoutKind::Layered
        || res.layers.is_empty()
        || camera_moving;
    let anim: &Option<LayoutAnim> = anim;
    let drawn = |slot: u32| -> Rect {
        let r = rects.get(slot as usize).copied().unwrap_or(Rect::NOTHING);
        if let Some(a) = anim
            && let Some(from) = a.from.get(slot as usize)
            && *from != Rect::NOTHING
            && r != Rect::NOTHING
        {
            let e = crate::camera::ease_out_cubic(a.t);
            return Rect::from_min_size(from.min + (r.min - from.min) * e, r.size());
        }
        r
    };
    if linear {
        for &slot in &res.order {
            let r = drawn(slot);
            if r != Rect::NOTHING && r.intersects(vis) {
                scratch.visible_nodes.push(slot);
            }
        }
    } else {
        let (lo, hi) = match cfg.layout.direction {
            Direction::TopDown => (vis.min.y, vis.max.y),
            Direction::LeftRight => (vis.min.x, vis.max.x),
        };
        // Первый слой, чей hi >= lo.
        let start = res.layers.partition_point(|l| l.hi < lo);
        for layer in &res.layers[start..] {
            if layer.lo > hi {
                break;
            }
            for &slot in &res.order[layer.nodes.0 as usize..layer.nodes.1 as usize] {
                let r = rects[slot as usize];
                if r.intersects(vis) {
                    scratch.visible_nodes.push(slot);
                }
            }
        }
    }
    // Рёбра: при перетаскиваниях/анимации — линейно; иначе по полосам
    // главной оси с дедупликацией штампом кадра.
    if linear || layout.edge_bands.start.len() < 2 {
        for (i, p) in res.paths.iter().enumerate() {
            let bbox = path_overrides.get(&p.edge).map_or(p.bbox, |o| o.bbox);
            if bbox.intersects(vis) {
                scratch.visible_edges.push(i as u32);
            }
        }
    } else {
        let stamp = galleys.frame;
        let (lo, hi) = match cfg.layout.direction {
            Direction::TopDown => (vis.min.y, vis.max.y),
            Direction::LeftRight => (vis.min.x, vis.max.x),
        };
        let n_bands = layout.edge_bands.start.len() - 1;
        let band = |v: f32| -> usize {
            (((v - layout.band_origin) / layout.band_size)
                .floor()
                .max(0.0) as usize)
                .min(n_bands.saturating_sub(1))
        };
        if scratch.edge_stamp.len() != res.paths.len() {
            scratch.edge_stamp.clear();
            scratch.edge_stamp.resize(res.paths.len(), 0);
        }
        for b in band(lo)..=band(hi) {
            for &pi in layout.edge_bands.of(b as u32) {
                let st = &mut scratch.edge_stamp[pi as usize];
                if *st == stamp {
                    continue;
                }
                *st = stamp;
                if res.paths[pi as usize].bbox.intersects(vis) {
                    scratch.visible_edges.push(pi);
                }
            }
        }
    }
    state.stats.nodes_visible = state.scratch.visible_nodes.len();
    state.stats.edges_visible = state.scratch.visible_edges.len();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Квантование: целые px, шаги 1/2/4, потолок `max`, монотонность;
    /// `px / ppp * ppp` возвращает то же целое (размер шрифта в epaint).
    #[test]
    fn quantize_px_integer_steps_and_cap() {
        for ppp in [1.0f32, 1.25, 1.5, 2.0] {
            let mut prev = 0u16;
            for zoom in [0.35f32, 0.73, 1.0, 1.37, 2.5, 4.0, 9.0] {
                let t = text_px_true(12.0, zoom, ppp);
                let q = quantize_px(t, 96.0);
                assert!((1..=96).contains(&q), "zoom {zoom} ppp {ppp}: {q}");
                assert!(q >= prev, "монотонность");
                prev = q;
                let pt = px_to_pt(q, ppp);
                assert!(
                    (pt * ppp - f32::from(q)).abs() < 1e-3,
                    "размер {pt} pt * {ppp} не равен {q} px"
                );
                // Квантование вниз: не больше истинного (с запасом 0,1) и не
                // дальше шага своего диапазона.
                let step = if t < 25.0 {
                    1.0
                } else if t < 49.0 {
                    2.0
                } else {
                    4.0
                };
                if q < 96 {
                    let q = f32::from(q);
                    assert!(q <= t + 0.1 + 1e-4 && t - q < step + 0.1, "{t} -> {q}");
                }
                if q > 24 {
                    assert_eq!(q % 2, 0, "выше 24 px шаг не меньше 2");
                }
                if q > 48 && q < 96 {
                    assert_eq!(q % 4, 0, "выше 48 px шаг 4");
                }
            }
        }
        assert_eq!(quantize_px(0.2, 96.0), 1, "не меньше 1 px");
        assert_eq!(quantize_px(f32::NAN, 96.0), 1);
        assert_eq!(quantize_px(500.0, 96.0), 96, "потолок max_text_px");
        assert_eq!(quantize_px(500.0, 100.0), 100, "потолок вне сетки допустим");
        // Различных размеров на всём диапазоне zoom — ограниченное число.
        let mut set = std::collections::BTreeSet::new();
        for i in 0..=2000 {
            set.insert(quantize_px(12.0 * (0.05 + i as f32 * 0.003), 96.0));
        }
        assert!(set.len() <= 24 + 12 + 12, "размеров: {}", set.len());
    }

    #[test]
    fn smaller_px_steps_down_one_quantum() {
        assert_eq!(smaller_px(1), 1);
        assert_eq!(smaller_px(16), 15);
        assert_eq!(smaller_px(24), 23);
        assert_eq!(smaller_px(26), 24);
        assert_eq!(smaller_px(48), 46);
        assert_eq!(smaller_px(52), 48);
        assert_eq!(smaller_px(96), 92);
        for px in 1..=200u16 {
            assert!(smaller_px(px) < px || px == 1);
        }
    }

    #[test]
    fn visible_chars_limits_and_reserves_ellipsis() {
        assert_eq!(visible_chars(10, None), None);
        assert_eq!(visible_chars(10, Some(10)), None, "ровно лимит — целиком");
        assert_eq!(visible_chars(11, Some(10)), Some(9), "9 символов + «…»");
        assert_eq!(visible_chars(5, Some(0)), Some(0), "0 — как 1: только «…»");
        assert_eq!(char_prefix("жёлтый", 3), "жёл");
        assert_eq!(char_prefix("ab", 5), "ab");
        assert!(plain_ascii("mov rax, [rsp+28h]"));
        assert!(!plain_ascii("…") && !plain_ascii("a\tb"));
    }

    #[test]
    fn line_job_truncates_and_overlay_keeps_glyph_positions() {
        let theme = GraphTheme::dark();
        let mut b = Body::new();
        b.line(0)
            .mono("0123", Color32::RED)
            .bold("4567", Color32::GREEN)
            .mono("89ab", Color32::BLUE);
        let full = job_for_line(&b, 0, &theme, 12.0, None, false);
        assert_eq!(full.text, "0123456789ab");
        // Обрезка посреди жирного спана: 5 символов + «…».
        let cut = job_for_line(&b, 0, &theme, 12.0, Some(6), false);
        assert_eq!(cut.text, "01234…");
        // Оверлей: текст до конца последнего жирного спана, прочее прозрачно
        // — те же символы с теми же шрифтами, позиции глифов совпадают.
        let over = job_for_line(&b, 0, &theme, 12.0, None, true);
        assert_eq!(over.text, "01234567");
        let colors: Vec<Color32> = over.sections.iter().map(|s| s.format.color).collect();
        assert_eq!(colors, vec![Color32::TRANSPARENT, Color32::GREEN]);
        let over_cut = job_for_line(&b, 0, &theme, 12.0, Some(6), true);
        assert_eq!(over_cut.text, "01234", "без «…», в пределах видимого");
        // Строки без жирного оверлея не имеют.
        b.line(1).mono("plain", Color32::WHITE);
        assert!(
            job_for_line(&b, 1, &theme, 12.0, None, true)
                .text
                .is_empty()
        );
        assert!(
            job_for_line(&b, 9, &theme, 12.0, None, false)
                .text
                .is_empty()
        );
    }
}
