//! Общий стенд headless-тестов: `egui_test_rig` + конфиг виджета,
//! синтетические источники, геометрия ячеек.
use egui::{Event, Id, Modifiers, Pos2, Vec2};
use egui_hex::layout::{Geometry, Hit};
use egui_hex::{
    BytesPerRow, EditMode, HexConfig, HexEvents, HexRegions, HexSource, HexState, HexTheme,
    HexView, KeyMap, NoView, hex_view,
};
use egui_test_rig::{FrameOutput, ModifierSync};

/// Детерминированный генератор.
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
struct Lcg(u64);

#[allow(dead_code, reason = "используется через gen_bytes")]
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

/// Псевдослучайные байты с вкраплениями строк и нулей.
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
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
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
pub struct Virtual {
    pub len: u64,
    pub base: u64,
    pub holes: Vec<u64>,
    pub version: u64,
}

impl Virtual {
    #[allow(
        dead_code,
        reason = "общий модуль компилируется в каждый тестовый бинарь"
    )]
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
        let page_end = (page + 1).saturating_mul(1 << 12);
        let end = offset
            .saturating_add(out.len() as u64)
            .min(self.len)
            .min(page_end);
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

/// Стенд: конфиг виджета поверх общего `egui_test_rig::Rig` (часы 1/60 с,
/// без прогрева, `ModifiersChanged` из клавиш и кнопок мыши).
pub struct Rig {
    pub rig: egui_test_rig::Rig,
    pub cfg: HexConfig,
    pub theme: HexTheme,
    pub keymap: KeyMap,
    pub regions: HexRegions,
}

/// Кадр виджета: события `hex_view` + вывод egui (`Deref` на
/// [`FrameOutput`]: `shapes`, `commands()`, `platform_output.events`).
pub struct Frame {
    #[allow(dead_code, reason = "не все тестовые бинари читают события кадра")]
    pub ev: HexEvents,
    pub out: FrameOutput,
}

impl std::ops::Deref for Frame {
    type Target = FrameOutput;
    fn deref(&self) -> &FrameOutput {
        &self.out
    }
}

impl Frame {
    /// Тексты кадра с позициями галлей (в отличие от `FrameOutput::texts`,
    /// которое отдаёт только строки).
    #[allow(
        dead_code,
        reason = "общий модуль компилируется в каждый тестовый бинарь"
    )]
    pub fn text_positions(&self) -> Vec<(String, Pos2)> {
        self.out
            .text_hits()
            .into_iter()
            .map(|t| (t.text, t.pos))
            .collect()
    }
}

impl Rig {
    pub fn new(size: Vec2) -> Self {
        let mut cfg = HexConfig::default();
        cfg.edit = EditMode::Explicit;
        cfg.bytes_per_row = BytesPerRow::Fixed(16);
        cfg.smooth_scroll = false;
        cfg.flash_on_goto = false;
        cfg.auto_focus = false;
        Self {
            rig: egui_test_rig::Rig::new(size).sync_modifiers(ModifierSync::FromKeysAndPointer),
            cfg,
            theme: HexTheme::dark(),
            keymap: KeyMap::default(),
            regions: HexRegions::new(),
        }
    }

    #[allow(
        dead_code,
        reason = "общий модуль компилируется в каждый тестовый бинарь"
    )]
    pub fn ctx(&self) -> &egui::Context {
        self.rig.ctx()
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
        let mut ev = HexEvents::default();
        let mut extra = Some(extra);
        let out = self.rig.frame(events, |ui| {
            if let Some(e) = extra.take() {
                e(ui);
            }
            ev = self.show(ui, source, view, state);
        });
        Frame { ev, out }
    }

    /// Сам виджет с конфигом стенда.
    fn show(
        &self,
        ui: &mut egui::Ui,
        source: &dyn HexSource,
        view: &dyn HexView,
        state: &mut HexState,
    ) -> HexEvents {
        hex_view(
            ui,
            Id::unique("hex"),
            source,
            &self.regions,
            &self.cfg,
            &self.theme,
            &self.keymap,
            state,
            view,
        )
    }

    /// Несколько пустых кадров.
    pub fn idle(&self, source: &dyn HexSource, state: &mut HexState, n: usize) {
        for _ in 0..n {
            self.frame(source, state, vec![]);
        }
    }

    /// Клик по виджету для фокуса (по заголовку — курсор не трогаем; без
    /// заголовка — по нижней строке body).
    #[allow(
        dead_code,
        reason = "общий модуль компилируется в каждый тестовый бинарь"
    )]
    pub fn focus(&self, source: &dyn HexSource, state: &mut HexState) {
        let g = state.geometry().unwrap().clone();
        let p = g
            .header
            .map_or(Pos2::new(g.body.center().x, g.body.bottom() - 2.0), |h| {
                h.center()
            });
        self.frame(source, state, ev::click(p, Modifiers::NONE));
        self.idle(source, state, 30);
    }
}

/// Прокрутка, от которой нарисован прошлый кадр.
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
fn frame_scroll(state: &HexState) -> (u64, f32) {
    state.drawn_scroll()
}

/// Центр ячейки данных для смещения (по последней геометрии).
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
pub fn data_cell_center(state: &HexState, offset: u64) -> Pos2 {
    let g: &Geometry = state.geometry().unwrap();
    let (first, frac) = frame_scroll(state);
    let row = offset / g.bpr as u64;
    let cell = (offset % g.bpr as u64) as usize / g.unit_bytes;
    g.cell_rect(g.row_y(first, frac, row), cell).center()
}

/// Центр ячейки текста для смещения.
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
pub fn text_cell_center(state: &HexState, offset: u64) -> Pos2 {
    let g: &Geometry = state.geometry().unwrap();
    let (first, frac) = frame_scroll(state);
    let row = offset / g.bpr as u64;
    let i = (offset % g.bpr as u64) as usize;
    g.text_cell_rect(g.row_y(first, frac, row), i)
        .unwrap()
        .center()
}

/// Что под точкой (по последней геометрии).
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
pub fn hit_at(state: &HexState, len: u64, pos: Pos2) -> Hit {
    let g = state.geometry().unwrap();
    let (first, frac) = frame_scroll(state);
    g.hit(pos, first, frac, len)
}

pub use egui_test_rig::ev::{self, key, text};

#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
pub fn drag(rig: &Rig, src: &dyn HexSource, st: &mut HexState, from: Pos2, to: Pos2, m: Modifiers) {
    rig.rig.drag(from, to, 6, m, |ui| {
        let _ = rig.show(ui, src, &NoView, st);
    });
}

/// Двойной клик: два клика в одном кадре с паузой кадров до/после.
#[allow(
    dead_code,
    reason = "общий модуль компилируется в каждый тестовый бинарь"
)]
pub fn double_click(
    rig: &Rig,
    src: &dyn HexSource,
    st: &mut HexState,
    pos: Pos2,
    m: Modifiers,
) -> Frame {
    rig.idle(src, st, 60);
    rig.frame(src, st, ev::click(pos, m));
    rig.frame(src, st, ev::click(pos, m))
}
