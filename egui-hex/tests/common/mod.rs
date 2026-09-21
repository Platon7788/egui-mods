//! Общий стенд headless-тестов: контекст egui, кадры с событиями и часами,
//! синтетические источники.
#![allow(dead_code)]

use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Shape, Vec2};
use egui_hex::layout::{Geometry, Hit};
use egui_hex::{
    BytesPerRow, HexConfig, HexEvents, HexRegions, HexSource, HexState, HexTheme, HexView, KeyMap,
    NoView, hex_view,
};

/// Детерминированный генератор.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

/// Псевдослучайные байты с вкраплениями строк и нулей.
pub fn gen_bytes(n: usize, seed: u64) -> Vec<u8> {
    let mut rng = Lcg(seed);
    let mut v: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
    let mut i = 64;
    while i + 32 < n {
        v[i..i + 16].fill(0);
        let s = b"Hello, hex world";
        v[i + 16..i + 32].copy_from_slice(s);
        i += 512;
    }
    v
}

/// Виртуальный источник: `len` байт, значение = младший байт смещения,
/// дырки на страницах `hole_pages` (по 4 КиБ).
pub struct Virtual {
    pub len: u64,
    pub base: u64,
    pub holes: Vec<u64>,
    pub version: u64,
}

impl Virtual {
    pub fn new(len: u64, base: u64) -> Self {
        Self {
            len,
            base,
            holes: Vec::new(),
            version: 0,
        }
    }
}

impl HexSource for Virtual {
    fn len(&self) -> u64 {
        self.len
    }
    fn base(&self) -> u64 {
        self.base
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        if offset >= self.len {
            return 0;
        }
        let page = offset >> 12;
        if self.holes.contains(&page) {
            return 0;
        }
        let page_end = (page + 1) << 12;
        let end = (offset + out.len() as u64).min(self.len).min(page_end);
        let n = (end - offset) as usize;
        for (i, b) in out[..n].iter_mut().enumerate() {
            *b = (offset + i as u64) as u8;
        }
        n
    }
    fn version(&self) -> u64 {
        self.version
    }
}

/// Стенд.
pub struct Rig {
    pub ctx: egui::Context,
    pub size: Vec2,
    pub cfg: HexConfig,
    pub theme: HexTheme,
    pub keymap: KeyMap,
    pub regions: HexRegions,
    pub time: std::cell::Cell<f64>,
}

pub struct Frame {
    pub ev: HexEvents,
    pub shapes: Vec<egui::epaint::ClippedShape>,
    pub cmds: Vec<egui::OutputCommand>,
}

impl Frame {
    pub fn flat(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        for cs in &self.shapes {
            flatten(&cs.shape, &mut out);
        }
        out
    }
    pub fn texts(&self) -> Vec<(String, Pos2)> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos)),
                _ => None,
            })
            .collect()
    }
    pub fn text_strings(&self) -> Vec<String> {
        self.texts().into_iter().map(|(t, _)| t).collect()
    }
    pub fn rects(&self) -> Vec<egui::epaint::RectShape> {
        self.flat()
            .into_iter()
            .filter_map(|s| match s {
                Shape::Rect(r) => Some(r),
                _ => None,
            })
            .collect()
    }
    pub fn copied(&self) -> Option<String> {
        self.cmds.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
    }
}

fn flatten(shape: &Shape, out: &mut Vec<Shape>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
        s => out.push(s.clone()),
    }
}

impl Rig {
    pub fn new(size: Vec2) -> Self {
        let mut cfg = HexConfig::default();
        cfg.bytes_per_row = BytesPerRow::Fixed(16);
        cfg.smooth_scroll = false;
        cfg.flash_on_goto = false;
        cfg.auto_focus = false;
        Self {
            ctx: egui::Context::default(),
            size,
            cfg,
            theme: HexTheme::dark(),
            keymap: KeyMap::default(),
            regions: HexRegions::new(),
            time: std::cell::Cell::new(0.0),
        }
    }

    pub fn frame(&self, source: &dyn HexSource, state: &mut HexState, events: Vec<Event>) -> Frame {
        self.frame_with(source, &NoView, state, events)
    }

    pub fn frame_with(
        &self,
        source: &dyn HexSource,
        view: &dyn HexView,
        state: &mut HexState,
        events: Vec<Event>,
    ) -> Frame {
        self.frame_extra(source, view, state, events, |_| {})
    }

    /// Кадр с дополнительным содержимым до виджета (например, чтобы
    /// заполнить атлас глифов).
    pub fn frame_extra(
        &self,
        source: &dyn HexSource,
        view: &dyn HexView,
        state: &mut HexState,
        events: Vec<Event>,
        extra: impl FnOnce(&mut egui::Ui),
    ) -> Frame {
        let modifiers = events
            .iter()
            .find_map(|e| match e {
                Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => {
                    Some(*modifiers)
                }
                _ => None,
            })
            .unwrap_or_default();
        let mut all = vec![Event::ModifiersChanged(modifiers)];
        all.extend(events);
        self.time.set(self.time.get() + 1.0 / 60.0);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events: all,
            time: Some(self.time.get()),
            ..Default::default()
        };
        let mut ev = HexEvents::default();
        let mut extra = Some(extra);
        let mut out = self.ctx.run_ui(input, |ui| {
            if let Some(e) = extra.take() {
                e(ui);
            }
            ev = hex_view(
                ui,
                Id::new("hex"),
                source,
                &self.regions,
                &self.cfg,
                &self.theme,
                &self.keymap,
                state,
                view,
            );
        });
        let cmds = std::mem::take(&mut out.platform_output.commands);
        let shapes = std::mem::take(&mut out.shapes);
        out.drop_without_applying_deltas();
        Frame { ev, shapes, cmds }
    }

    /// Несколько пустых кадров.
    pub fn idle(&self, source: &dyn HexSource, state: &mut HexState, n: usize) {
        for _ in 0..n {
            self.frame(source, state, vec![]);
        }
    }

    /// Клик по виджету для фокуса (по заголовку — курсор не трогаем; без
    /// заголовка — по нижней строке body).
    pub fn focus(&self, source: &dyn HexSource, state: &mut HexState) {
        let g = state.geometry().unwrap().clone();
        let p = g
            .header
            .map_or(Pos2::new(g.body.center().x, g.body.bottom() - 2.0), |h| {
                h.center()
            });
        self.frame(source, state, click_at(p, Modifiers::NONE));
        self.idle(source, state, 30);
    }
}

/// Прокрутка кадра как её видит виджет (с учётом `snap_scroll`).
fn frame_scroll(state: &HexState, snap: bool) -> (u64, f32) {
    let r = if snap {
        state.scroll_row().round().max(0.0)
    } else {
        state.scroll_row()
    };
    let first = r.floor().max(0.0) as u64;
    ((first), (r - first as f64) as f32)
}

/// Центр ячейки данных для смещения (по последней геометрии).
pub fn data_cell_center(state: &HexState, offset: u64) -> Pos2 {
    let g: &Geometry = state.geometry().unwrap();
    let (first, frac) = frame_scroll(state, true);
    let row = offset / g.bpr as u64;
    let cell = (offset % g.bpr as u64) as usize / g.unit_bytes;
    g.cell_rect(g.row_y(first, frac, row), cell).center()
}

/// Центр ячейки текста для смещения.
pub fn text_cell_center(state: &HexState, offset: u64) -> Pos2 {
    let g: &Geometry = state.geometry().unwrap();
    let (first, frac) = frame_scroll(state, true);
    let row = offset / g.bpr as u64;
    let i = (offset % g.bpr as u64) as usize;
    g.text_cell_rect(g.row_y(first, frac, row), i)
        .unwrap()
        .center()
}

/// Что под точкой (по последней геометрии).
pub fn hit_at(state: &HexState, len: u64, pos: Pos2) -> Hit {
    let g = state.geometry().unwrap();
    let (first, frac) = frame_scroll(state, true);
    g.hit(pos, first, frac, len)
}

pub fn click_at(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: m,
        },
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: m,
        },
    ]
}

pub fn right_click_at(pos: Pos2) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

pub fn press(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: m,
        },
    ]
}

pub fn release(pos: Pos2, m: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: m,
        },
    ]
}

pub fn key(k: Key, m: Modifiers) -> Vec<Event> {
    vec![
        Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: m,
        },
        Event::Key {
            key: k,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: m,
        },
    ]
}

pub fn text(s: &str) -> Vec<Event> {
    vec![Event::Text(s.to_owned())]
}

pub fn drag(rig: &Rig, src: &dyn HexSource, st: &mut HexState, from: Pos2, to: Pos2, m: Modifiers) {
    rig.frame(src, st, press(from, m));
    let steps = 6;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let p = from + (to - from) * t;
        rig.frame(
            src,
            st,
            vec![Event::ModifiersChanged(m), Event::PointerMoved(p)],
        );
    }
    rig.frame(src, st, release(to, m));
}

/// Двойной клик: два клика в одном кадре с паузой кадров до/после.
pub fn double_click(
    rig: &Rig,
    src: &dyn HexSource,
    st: &mut HexState,
    pos: Pos2,
    m: Modifiers,
) -> Frame {
    rig.idle(src, st, 60);
    rig.frame(src, st, click_at(pos, m));
    rig.frame(src, st, click_at(pos, m))
}
