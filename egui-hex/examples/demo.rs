//! Демо egui-hex: вкладки «Образ» (синтетический PE-подобный образ 4 МиБ с
//! секциями/функциями/строками/импортами как регионами и указателями) и
//! «Память» (виртуальный 1 ТиБ источник с дырками) и «Разреженный»
//! (несколько читаемых отрезков, дырки свёрнуты `collapse_holes`). Тулбар — все режимы,
//! справа — инспектор, снизу — статус. Снимок изнутри приложения:
//! `HEX_DEMO_SHOT=<png> HEX_DEMO_SCENE=image|memory|sparse|light|search|edit|pack:<id>`.

use std::collections::VecDeque;
use std::sync::Arc;

use egui::{Color32, Pos2};
use egui_hex::{
    BytesPerRow, BytesSource, CopyFormat, EditMode, Endian, HexConfig, HexRegions, HexSource,
    HexState, HexTarget, HexTheme, HexView, Hint, KeyMap, OverviewMode, Radix, Region, RegionKind,
    RegionStyle, SearchQuery, TextEncoding, Unit, hex_inspector, hex_view,
};
use egui_icons::icons::{ICON_FORMAT_ALIGN_LEFT, ICON_FORMAT_ALIGN_RIGHT};
use smol_str::SmolStr;

// ─── Синтетический образ ──────────────────────────────────────────────

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
}

const IMAGE_BASE: u64 = 0x1_4000_0000;
const IMAGE_LEN: usize = 4 << 20;

struct Image {
    source: BytesSource,
    regions: HexRegions,
    /// `адрес → имя` для указателей/goto.
    names: Vec<(u64, SmolStr)>,
}

fn build_image(seed: u64) -> Image {
    let mut rng = Lcg(seed);
    let mut bytes = vec![0u8; IMAGE_LEN];
    let mut regions = HexRegions::new();
    let mut names: Vec<(u64, SmolStr)> = Vec::new();

    // DOS/PE заголовок.
    bytes[0] = b'M';
    bytes[1] = b'Z';
    bytes[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    for (i, b) in bytes[0x84..0x200].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(7) ^ 0x5A;
    }
    regions.add(
        Region::new(
            IMAGE_BASE..IMAGE_BASE + 0x400,
            Color32::from_rgb(200, 160, 60),
            "headers",
        )
        .kind(RegionKind::Section)
        .layer(0),
    );
    regions.add(
        Region::new(
            IMAGE_BASE..IMAGE_BASE + 0x40,
            Color32::from_rgb(240, 200, 90),
            "IMAGE_DOS_HEADER",
        )
        .kind(RegionKind::Struct)
        .layer(1),
    );
    regions.add(
        Region::new(
            IMAGE_BASE + 0x3C..IMAGE_BASE + 0x40,
            Color32::from_rgb(120, 220, 240),
            "e_lfanew",
        )
        .kind(RegionKind::Field)
        .layer(2),
    );
    regions.add(
        Region::new(
            IMAGE_BASE + 0x80..IMAGE_BASE + 0x200,
            Color32::from_rgb(240, 200, 90),
            "IMAGE_NT_HEADERS",
        )
        .kind(RegionKind::Struct)
        .layer(1),
    );

    // Секции.
    let sections: [(&str, u64, u64, Color32); 4] = [
        (".text", 0x1000, 0x20_0000, Color32::from_rgb(88, 156, 240)),
        (
            ".rdata",
            0x20_1000,
            0x10_0000,
            Color32::from_rgb(120, 200, 140),
        ),
        (
            ".data",
            0x30_1000,
            0x08_0000,
            Color32::from_rgb(220, 140, 90),
        ),
        (
            ".idata",
            0x38_1000,
            0x01_0000,
            Color32::from_rgb(190, 140, 240),
        ),
    ];
    for (name, off, len, color) in sections {
        regions.add(
            Region::new(IMAGE_BASE + off..IMAGE_BASE + off + len, color, name)
                .kind(RegionKind::Section)
                .layer(0),
        );
        names.push((IMAGE_BASE + off, SmolStr::new(name)));
    }
    // .text: «код» — псевдослучайные байты с шаблонами прологов, функции.
    let text = 0x1000usize..0x20_1000;
    for b in &mut bytes[text.clone()] {
        *b = rng.next() as u8;
    }
    let mut off = text.start;
    let mut fi = 0;
    while off + 0x200 < text.end {
        let len = 0x40 + rng.below(0x300) as usize;
        let end = (off + len).min(text.end);
        // Пролог/эпилог x64.
        bytes[off..off + 4].copy_from_slice(&[0x48, 0x83, 0xEC, 0x28]);
        bytes[end - 5..end].copy_from_slice(&[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        if fi % 3 == 0 {
            let name = format!("sub_{:X}", IMAGE_BASE + off as u64);
            regions.add(
                Region::new(
                    IMAGE_BASE + off as u64..IMAGE_BASE + end as u64,
                    Color32::from_rgb(140, 190, 255),
                    name.clone(),
                )
                .kind(RegionKind::Function)
                .layer(1),
            );
            names.push((IMAGE_BASE + off as u64, SmolStr::new(name)));
        }
        off = end + rng.below(0x40) as usize;
        fi += 1;
    }
    // .rdata: строки ASCII/UTF-16, таблица указателей на функции.
    let rdata = 0x20_1000usize;
    let strs = [
        "Hello, hex world!",
        "kernel32.dll",
        "CreateFileW",
        "GetProcAddress",
        "C:\\Windows\\System32\\ntdll.dll",
        "The quick brown fox jumps over the lazy dog",
        "egui-hex: источник только для чтения, патчи — в оверлее",
    ];
    let mut p = rdata;
    for (i, s) in strs.iter().cycle().take(400).enumerate() {
        if i % 2 == 0 {
            let b = s.as_bytes();
            bytes[p..p + b.len()].copy_from_slice(b);
            if i < 14 {
                regions.add(
                    Region::new(
                        IMAGE_BASE + p as u64..IMAGE_BASE + (p + b.len()) as u64,
                        Color32::from_rgb(206, 145, 120),
                        *s,
                    )
                    .kind(RegionKind::String)
                    .layer(1),
                );
            }
            p += b.len() + 1 + rng.below(8) as usize;
        } else {
            for u in s.encode_utf16() {
                bytes[p..p + 2].copy_from_slice(&u.to_le_bytes());
                p += 2;
            }
            p += 2 + rng.below(6) as usize * 2;
        }
        p = (p + 3) & !3;
    }
    // Таблица указателей (выровнена по 8).
    let table = (p + 0xFF) & !0xFF;
    let fns: Vec<u64> = names
        .iter()
        .filter(|(_, n)| n.starts_with("sub_"))
        .map(|(a, _)| *a)
        .collect();
    for (i, a) in fns.iter().take(64).enumerate() {
        let o = table + i * 8;
        bytes[o..o + 8].copy_from_slice(&a.to_le_bytes());
    }
    regions.add(
        Region::new(
            IMAGE_BASE + table as u64..IMAGE_BASE + (table + 64 * 8) as u64,
            Color32::from_rgb(120, 200, 240),
            "vtable",
        )
        .kind(RegionKind::Data)
        .layer(1),
    );
    names.push((IMAGE_BASE + table as u64, SmolStr::new("vtable")));
    // .data: счётчики и мусор с нулями.
    let data = 0x30_1000usize;
    for i in 0..0x8000usize {
        let o = data + i * 16;
        bytes[o..o + 4].copy_from_slice(&(i as u32).to_le_bytes());
        bytes[o + 8..o + 16].copy_from_slice(&(0x1_0000_0000u64 + i as u64 * 0x10).to_le_bytes());
    }
    // .idata: имена импортов.
    let idata = 0x38_1000usize;
    let imports = ["kernel32.dll", "user32.dll", "advapi32.dll"];
    let mut q = idata;
    for dll in imports {
        let b = dll.as_bytes();
        bytes[q..q + b.len()].copy_from_slice(b);
        regions.add(
            Region::new(
                IMAGE_BASE + q as u64..IMAGE_BASE + (q + b.len()) as u64,
                Color32::from_rgb(230, 170, 240),
                dll,
            )
            .kind(RegionKind::Import)
            .layer(1),
        );
        q += 32;
    }
    Image {
        source: BytesSource::new(bytes, IMAGE_BASE),
        regions,
        names,
    }
}

// ─── Виртуальная память ───────────────────────────────────────────────

struct Memory {
    len: u64,
    base: u64,
    version: u64,
}

impl HexSource for Memory {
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
        // Дырка — каждая 5-я страница 64 КиБ.
        let page = offset >> 16;
        if page % 5 == 3 {
            return 0;
        }
        let page_end = (page + 1) << 16;
        let end = (offset + out.len() as u64).min(self.len).min(page_end);
        let n = (end - offset) as usize;
        for (i, b) in out[..n].iter_mut().enumerate() {
            let o = offset + i as u64;
            // Узор: адрес-зависимый «шум» + периодические строки.
            *b = if (o % 4096) < 24 {
                b"live memory page header  "[(o % 4096) as usize]
            } else {
                (o.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8
            };
        }
        n
    }
    fn version(&self) -> u64 {
        self.version
    }
}

// ─── Разреженный источник ─────────────────────────────────────────────

/// Читаемые отрезки `[начало, конец)` смещений разреженного источника;
/// между ними — дырки (как у снимка памяти процесса).
const SPARSE_SEGMENTS: [(u64, u64); 4] = [
    (0x0000, 0x0100),
    (0x1000, 0x10C0),
    (0x8000, 0x8080),
    (0x2_0000, 0x2_0120),
];

/// Источник из нескольких читаемых отрезков. Реализует `next_readable` и
/// `readable_end`, поэтому `collapse_holes` строит карту за один вызов на
/// отрезок и показывает дырки строками-разделителями.
struct Sparse;

impl HexSource for Sparse {
    fn len(&self) -> u64 {
        0x2_1000
    }
    fn base(&self) -> u64 {
        0x0040_0000
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        let Some(&(_, end)) = SPARSE_SEGMENTS
            .iter()
            .find(|&&(a, b)| (a..b).contains(&offset))
        else {
            return 0;
        };
        let n = out.len().min((end - offset) as usize);
        for (i, b) in out[..n].iter_mut().enumerate() {
            *b = ((offset + i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8;
        }
        n
    }
    fn next_readable(&self, offset: u64) -> Option<u64> {
        SPARSE_SEGMENTS
            .iter()
            .map(|&(a, _)| a)
            .find(|&a| a >= offset)
    }
    fn readable_end(&self, offset: u64) -> Option<u64> {
        SPARSE_SEGMENTS
            .iter()
            .find(|&&(a, b)| (a..b).contains(&offset))
            .map(|&(_, b)| b)
    }
}

// ─── Хуки ─────────────────────────────────────────────────────────────

struct View<'a> {
    names: &'a [(u64, SmolStr)],
}

impl HexView for View<'_> {
    fn hint(&self, addr: u64, _byte: Option<u8>, out: &mut Hint) -> bool {
        // Ближайшее имя не дальше 0x1000 — «внутри функции».
        let i = self.names.partition_point(|(a, _)| *a <= addr);
        if i > 0 {
            let (a, n) = &self.names[i - 1];
            if addr - a < 0x1000 && n.starts_with("sub_") {
                out.dim(format!("{n}+0x{:X}", addr - a));
                return true;
            }
        }
        false
    }
    fn resolve_pointer(&self, value: u64) -> Option<SmolStr> {
        self.names
            .binary_search_by_key(&value, |(a, _)| *a)
            .ok()
            .map(|i| self.names[i].1.clone())
    }
    fn resolve_symbol(&self, name: &str) -> Option<u64> {
        self.names.iter().find(|(_, n)| n == name).map(|(a, _)| *a)
    }
    fn format_address(&self, _addr: u64, _out: &mut String) -> bool {
        false
    }
}

// ─── Приложение ───────────────────────────────────────────────────────

#[derive(Copy, Clone, PartialEq, Eq)]
enum Tab {
    Image,
    Memory,
    /// Разреженный источник с режимом `collapse_holes`.
    Sparse,
}

struct Shot {
    path: String,
    scene: String,
    frame: u32,
    requested: bool,
}

/// Откуда берётся `HexTheme`: встроенные пресеты крейта или пак из `Theme/`.
#[derive(Copy, Clone, PartialEq, Eq)]
enum ThemeChoice {
    BuiltinDark,
    BuiltinLight,
    Pack(&'static egui_theme_kit::ThemePack),
}

impl ThemeChoice {
    fn name(self) -> &'static str {
        match self {
            Self::BuiltinDark => "Встроенная тёмная",
            Self::BuiltinLight => "Встроенная светлая",
            Self::Pack(p) => p.name,
        }
    }

    /// Тема виджета и общие `egui::Visuals` окна.
    fn apply(self, ctx: &egui::Context) -> HexTheme {
        match self {
            Self::BuiltinDark => {
                ctx.set_visuals(egui::Visuals::dark());
                HexTheme::dark()
            }
            Self::BuiltinLight => {
                ctx.set_visuals(egui::Visuals::light());
                HexTheme::light()
            }
            Self::Pack(p) => {
                p.apply(ctx);
                egui_theme_kit::widgets::hex_theme(&p.palette)
            }
        }
    }

    /// Два пресета крейта + все паки `Theme/`.
    fn all() -> Vec<Self> {
        let mut v = vec![Self::BuiltinDark, Self::BuiltinLight];
        v.extend(egui_theme_kit::packs().iter().map(|p| Self::Pack(p)));
        v
    }
}

struct App {
    tab: Tab,
    image: Image,
    memory: Memory,
    image_state: HexState,
    memory_state: HexState,
    sparse_state: HexState,
    cfg: HexConfig,
    theme: HexTheme,
    keymap: KeyMap,
    /// Выбранная тема: встроенные пресеты + паки из `Theme/`.
    theme_choice: ThemeChoice,
    show_inspector: bool,
    seed: u64,
    frame_times: VecDeque<f32>,
    status: String,
    context: Option<(HexTarget, Pos2)>,
    shot: Option<Shot>,
}

impl App {
    fn new() -> Self {
        let mut cfg = HexConfig::default();
        cfg.detect.entropy = true;
        cfg.overview = OverviewMode::Both;
        Self {
            tab: Tab::Image,
            image: build_image(7),
            memory: Memory {
                len: 1u64 << 40,
                base: 0x7FF6_0000_0000,
                version: 0,
            },
            image_state: HexState::new(),
            memory_state: HexState::new(),
            sparse_state: HexState::new(),
            cfg,
            theme: HexTheme::dark(),
            keymap: KeyMap::default(),
            theme_choice: ThemeChoice::BuiltinDark,
            show_inspector: true,
            seed: 7,
            frame_times: VecDeque::new(),
            status: String::new(),
            context: None,
            shot: std::env::var("HEX_DEMO_SHOT").ok().map(|path| Shot {
                path,
                scene: std::env::var("HEX_DEMO_SCENE").unwrap_or_else(|_| "image".into()),
                frame: 0,
                requested: false,
            }),
        }
    }

    fn shot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else {
            return;
        };
        shot.frame += 1;
        if shot.frame == 2 {
            match shot.scene.as_str() {
                "memory" => self.tab = Tab::Memory,
                // Выделение через дырку: контур обрывается у краёв отрезков.
                "sparse" => {
                    self.tab = Tab::Sparse;
                    self.sparse_state.select_offsets(0xE0..0x1030);
                }
                "light" => {
                    self.theme_choice = ThemeChoice::BuiltinLight;
                    self.theme = self.theme_choice.apply(ctx);
                }
                // Сцена под конкретный пак: `HEX_DEMO_SCENE=pack:day-rider`.
                other if other.starts_with("pack:") => {
                    if let Some(p) = egui_theme_kit::by_id(&other[5..]) {
                        self.theme_choice = ThemeChoice::Pack(p);
                        self.theme = self.theme_choice.apply(ctx);
                    }
                }
                "search" => {
                    self.image_state.find(
                        SearchQuery::Hex("48 83 EC 28".into()),
                        self.image.source.len(),
                        &self.cfg,
                    );
                    self.image_state.request_search(Some("48 83 EC 28"));
                }
                "edit" => {
                    self.cfg.edit = EditMode::Explicit;
                    self.image_state.goto_offset(0x20_1000);
                }
                _ => {}
            }
        }
        if shot.frame == 30 && shot.scene == "edit" {
            let src = &self.image.source;
            let now = ctx.input(|i| i.time);
            let _ = self
                .image_state
                .write_bytes(src, 0x20_1000, b"PATCHED!", now);
            self.image_state.select_offsets(0x20_1020..0x20_1035);
        }
        if shot.frame == 30 && shot.scene == "image" {
            self.image_state.goto_offset(0x20_1000 + 0x40);
        }
        if shot.frame > 60 && ctx.input(|i| i.time) > 1.5 && !shot.requested {
            shot.requested = true;
            let (path, done) = (shot.path.clone(), ctx.clone());
            ctx.request_screenshot(move |img| {
                let png = encode_png(img.width(), img.height(), img.as_raw());
                match std::fs::write(&path, png) {
                    Ok(()) => eprintln!("screenshot saved: {path}"),
                    Err(e) => eprintln!("screenshot failed: {e}"),
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Image, "Образ");
            ui.selectable_value(&mut self.tab, Tab::Memory, "Память (1 ТиБ)");
            ui.selectable_value(&mut self.tab, Tab::Sparse, "Разреженный");
            ui.separator();
            let mut bpr_auto = self.cfg.bytes_per_row == BytesPerRow::Auto;
            if ui.checkbox(&mut bpr_auto, "auto").changed() {
                self.cfg.bytes_per_row = if bpr_auto {
                    BytesPerRow::Auto
                } else {
                    BytesPerRow::Fixed(16)
                };
            }
            if !bpr_auto {
                for n in [8u16, 16, 24, 32, 64] {
                    ui.selectable_value(
                        &mut self.cfg.bytes_per_row,
                        BytesPerRow::Fixed(n),
                        n.to_string(),
                    );
                }
            }
            ui.separator();
            ui.label("группа");
            for gb in [0u8, 1, 2, 4, 8] {
                ui.selectable_value(
                    &mut self.cfg.group_bytes,
                    gb,
                    if gb == 0 {
                        "—".to_owned()
                    } else {
                        gb.to_string()
                    },
                );
            }
            ui.separator();
            for r in [Radix::Hex, Radix::Dec, Radix::Oct, Radix::Bin] {
                ui.selectable_value(&mut self.cfg.radix, r, r.label());
            }
            for u in [Unit::U8, Unit::U16, Unit::U32, Unit::U64] {
                ui.selectable_value(&mut self.cfg.unit, u, u.label());
            }
            ui.selectable_value(&mut self.cfg.endian, Endian::Little, "LE");
            ui.selectable_value(&mut self.cfg.endian, Endian::Big, "BE");
            ui.separator();
            egui::ComboBox::from_id_salt("enc")
                .selected_text(self.cfg.text_encoding.label())
                .show_ui(ui, |ui| {
                    for e in [
                        TextEncoding::Ascii,
                        TextEncoding::Latin1,
                        TextEncoding::Utf8,
                        TextEncoding::Utf16Le,
                    ] {
                        ui.selectable_value(&mut self.cfg.text_encoding, e, e.label());
                    }
                });
            ui.checkbox(&mut self.cfg.text_column, "текст");
            if self.cfg.text_column {
                ui.selectable_value(
                    &mut self.cfg.text_align,
                    egui_hex::TextAlign::Right,
                    ICON_FORMAT_ALIGN_RIGHT.rich_text(),
                )
                .on_hover_text("текст по правому краю");
                ui.selectable_value(
                    &mut self.cfg.text_align,
                    egui_hex::TextAlign::Natural,
                    ICON_FORMAT_ALIGN_LEFT.rich_text(),
                )
                .on_hover_text("текст по естественному направлению");
            }
            ui.checkbox(&mut self.cfg.uppercase, "ABC");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.cfg.categories, "категории");
            ui.checkbox(&mut self.cfg.dim_zeros, "тусклые 00");
            ui.label("регионы");
            for (s, l) in [
                (RegionStyle::Band, "полоса"),
                (RegionStyle::Ink, "текст"),
                (RegionStyle::Both, "оба"),
            ] {
                ui.selectable_value(&mut self.cfg.regions, s, l);
            }
            ui.separator();
            ui.checkbox(&mut self.cfg.detect.strings, "строки");
            ui.checkbox(&mut self.cfg.detect.utf16, "UTF-16");
            ui.checkbox(&mut self.cfg.detect.pointers, "указатели");
            ui.checkbox(&mut self.cfg.detect.entropy, "энтропия");
            ui.separator();
            ui.label("overview");
            for (m, l) in [
                (OverviewMode::Off, "—"),
                (OverviewMode::Regions, "регионы"),
                (OverviewMode::Entropy, "энтропия"),
                (OverviewMode::Both, "оба"),
            ] {
                ui.selectable_value(&mut self.cfg.overview, m, l);
            }
            ui.separator();
            ui.label("правка");
            for (m, l) in [
                (EditMode::ReadOnly, "нет"),
                (EditMode::Explicit, "F2"),
                (EditMode::Direct, "сразу"),
            ] {
                ui.selectable_value(&mut self.cfg.edit, m, l);
            }
            ui.separator();
            ui.checkbox(&mut self.cfg.group_dividers, "пунктир групп");
            ui.checkbox(&mut self.cfg.highlight_selection, "вхождения");
            ui.checkbox(&mut self.show_inspector, "инспектор");
        });
        // Тема и действия — отдельным рядом: в верхнем ряду место кончается,
        // и выпадающий список обрезался краем панели.
        ui.horizontal_wrapped(|ui| {
            ui.label("тема:");
            let mut pick: Option<ThemeChoice> = None;
            egui::ComboBox::from_id_salt("theme")
                .selected_text(self.theme_choice.name())
                .width(170.0)
                .show_ui(ui, |ui| {
                    for choice in ThemeChoice::all() {
                        if ui
                            .selectable_label(choice == self.theme_choice, choice.name())
                            .clicked()
                        {
                            pick = Some(choice);
                        }
                    }
                });
            if let Some(choice) = pick {
                self.theme_choice = choice;
                self.theme = choice.apply(ui.ctx());
                self.status = format!("тема: {}", choice.name());
            }
            ui.separator();
            let st = self.state_mut();
            if ui.button("Ctrl+G").clicked() {
                st.request_goto();
            }
            if ui.button("Ctrl+F").clicked() {
                st.request_search(None);
            }
            let can_undo = st.undo_stack().can_undo();
            let can_redo = st.undo_stack().can_redo();
            let patches = st.patches().len();
            let is_image = self.tab == Tab::Image;
            let st = self.state_mut();
            if ui
                .add_enabled(
                    can_undo,
                    egui::Button::new(egui_icons::icons::ICON_UNDO.rich_text()),
                )
                .clicked()
            {
                let _ = st;
                self.undo_active();
            }
            let st = self.state_mut();
            if ui
                .add_enabled(
                    can_redo,
                    egui::Button::new(egui_icons::icons::ICON_REDO.rich_text()),
                )
                .clicked()
            {
                let _ = st;
                self.redo_active();
            }
            if ui
                .add_enabled(
                    patches > 0,
                    egui::Button::new(format!("патчей: {patches} — применить")),
                )
                .clicked()
                && is_image
            {
                let p = self.image_state.take_patches();
                let mut bytes: Vec<u8> = self.image.source.bytes.to_vec();
                p.apply_to(&mut bytes, 0);
                self.image.source.replace(bytes);
                self.status = format!("применено {} байт патчей", p.len());
            }
            if ui.button("новый образ").clicked() {
                self.seed += 1;
                self.image = build_image(self.seed);
                self.image_state = HexState::new();
            }
        });
    }

    fn state_mut(&mut self) -> &mut HexState {
        match self.tab {
            Tab::Image => &mut self.image_state,
            Tab::Memory => &mut self.memory_state,
            Tab::Sparse => &mut self.sparse_state,
        }
    }

    fn undo_active(&mut self) {
        match self.tab {
            Tab::Image => {
                let _ = self.image_state.undo(&self.image.source);
            }
            Tab::Memory => {
                let _ = self.memory_state.undo(&self.memory);
            }
            Tab::Sparse => {
                let _ = self.sparse_state.undo(&Sparse);
            }
        }
    }

    fn redo_active(&mut self) {
        match self.tab {
            Tab::Image => {
                let _ = self.image_state.redo(&self.image.source);
            }
            Tab::Memory => {
                let _ = self.memory_state.redo(&self.memory);
            }
            Tab::Sparse => {
                let _ = self.sparse_state.redo(&Sparse);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint();
        self.shot_tick(ui.ctx());
        let dt = ui.input(|i| i.unstable_dt);
        self.frame_times.push_back(dt);
        while self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        let avg = self.frame_times.iter().sum::<f32>() / self.frame_times.len().max(1) as f32;
        let fps = if avg > 0.0 { 1.0 / avg } else { 0.0 };

        egui::Panel::top("tb").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("sb").show(ui, |ui| {
            ui.horizontal(|ui| {
                let (st, base) = match self.tab {
                    Tab::Image => (&self.image_state, self.image.source.base()),
                    Tab::Memory => (&self.memory_state, self.memory.base()),
                    Tab::Sparse => (&self.sparse_state, Sparse.base()),
                };
                let cur = base.wrapping_add(st.cursor_offset());
                let sel = st
                    .selection_offsets()
                    .map_or(String::new(), |r| format!(" · выделено {} байт", r.end - r.start));
                let srch = st.search();
                let search = if srch.query.is_some() {
                    format!(" · поиск: {} / {}", srch.current.map_or(0, |c| c + 1), srch.total)
                } else {
                    String::new()
                };
                ui.label(format!(
                    "{fps:.0} FPS · курсор 0x{cur:X}{sel} · патчей {}{search} · раскладок галлей {}",
                    st.patches().len(),
                    st.glyph_layouts()
                ));
                ui.separator();
                ui.label("F2 — правка · Tab — колонка · Ctrl+G/F · F3 · Alt+стрелки вверх / вниз — регионы · Ctrl+B/K — закладки · Ctrl+колесо — шрифт");
                ui.separator();
                ui.label(&self.status);
            });
        });
        if self.show_inspector {
            egui::Panel::right("insp")
                .default_size(340.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let ev = match self.tab {
                            Tab::Image => hex_inspector(
                                ui,
                                egui::Id::unique("insp_img"),
                                &self.image.source,
                                &self.cfg,
                                &self.theme,
                                &mut self.image_state,
                                &View {
                                    names: &self.image.names,
                                },
                            ),
                            Tab::Memory => hex_inspector(
                                ui,
                                egui::Id::unique("insp_mem"),
                                &self.memory,
                                &self.cfg,
                                &self.theme,
                                &mut self.memory_state,
                                &egui_hex::NoView,
                            ),
                            Tab::Sparse => hex_inspector(
                                ui,
                                egui::Id::unique("insp_sparse"),
                                &Sparse,
                                &self.cfg,
                                &self.theme,
                                &mut self.sparse_state,
                                &egui_hex::NoView,
                            ),
                        };
                        if let Some(a) = ev.follow {
                            let (st, base) = match self.tab {
                                Tab::Image => (&mut self.image_state, self.image.source.base()),
                                Tab::Memory => (&mut self.memory_state, self.memory.base()),
                                Tab::Sparse => (&mut self.sparse_state, Sparse.base()),
                            };
                            st.goto_offset(a.wrapping_sub(base));
                        }
                    });
                });
        }
        let events = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| match self.tab {
                Tab::Image => hex_view(
                    ui,
                    egui::Id::unique("hex_img"),
                    &self.image.source,
                    &self.image.regions,
                    &self.cfg,
                    &self.theme,
                    &self.keymap,
                    &mut self.image_state,
                    &View {
                        names: &self.image.names,
                    },
                ),
                Tab::Memory => hex_view(
                    ui,
                    egui::Id::unique("hex_mem"),
                    &self.memory,
                    &HexRegions::new(),
                    &self.cfg,
                    &self.theme,
                    &self.keymap,
                    &mut self.memory_state,
                    &egui_hex::NoView,
                ),
                Tab::Sparse => {
                    // Дырки между отрезками сворачиваются в строки-разделители.
                    let mut cfg = self.cfg.clone();
                    cfg.collapse_holes = true;
                    hex_view(
                        ui,
                        egui::Id::unique("hex_sparse"),
                        &Sparse,
                        &HexRegions::new(),
                        &cfg,
                        &self.theme,
                        &self.keymap,
                        &mut self.sparse_state,
                        &egui_hex::NoView,
                    )
                }
            })
            .inner;
        if let Some(a) = events.follow {
            let (st, base) = match self.tab {
                Tab::Image => (&mut self.image_state, self.image.source.base()),
                Tab::Memory => (&mut self.memory_state, self.memory.base()),
                Tab::Sparse => (&mut self.sparse_state, Sparse.base()),
            };
            st.goto_offset(a.wrapping_sub(base));
            self.status = format!("переход по указателю: 0x{a:X}");
        }
        if let Some(a) = events.goto_out_of_range {
            self.status = format!("адрес 0x{a:X} вне источника");
        }
        if events.copied {
            self.status = "скопировано".to_owned();
        }
        if let Some(c) = events.context {
            self.context = Some(c);
        }
        if let Some((target, pos)) = self.context {
            let mut close = false;
            egui::Area::new(egui::Id::unique("ctx_menu"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(200.0);
                        match target {
                            HexTarget::Byte { addr, region } => {
                                ui.label(format!("0x{addr:X}"));
                                if let Some(r) = region.and_then(|id| self.image.regions.get(id)) {
                                    ui.label(format!(
                                        "{}: {}",
                                        r.kind.label_in(&self.cfg.texts),
                                        r.label
                                    ));
                                }
                            }
                            HexTarget::Address(a) => {
                                ui.label(format!("строка 0x{a:X}"));
                            }
                            other => {
                                ui.label(format!("{other:?}"));
                            }
                        }
                        ui.separator();
                        for f in CopyFormat::ALL {
                            if ui
                                .button(format!("Копировать как {}", f.label_in(&self.cfg.texts)))
                                .clicked()
                            {
                                self.cfg.copy_format = f;
                                self.status =
                                    format!("формат копирования: {}", f.label_in(&self.cfg.texts));
                                close = true;
                            }
                        }
                        if ui.button("Закрыть").clicked() {
                            close = true;
                        }
                    });
                });
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let clicked_outside = ui.input(|i| i.pointer.any_pressed())
                && !ui
                    .ctx()
                    .memory(|m| m.area_rect(egui::Id::unique("ctx_menu")))
                    .is_some_and(|r| {
                        ui.input(|i| i.pointer.interact_pos())
                            .is_some_and(|p| r.contains(p))
                    });
            if close || esc || clicked_outside {
                self.context = None;
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1500.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-hex demo",
        opts,
        Box::new(|cc| {
            install_system_fonts(&cc.egui_ctx);
            egui_icons::install(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let prop: &[(&str, &str)] = &[
        ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
        ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
    ];
    let mono: &[(&str, &str)] = &[
        ("cascadia", "C:/Windows/Fonts/CascadiaMono.ttf"),
        ("consolas", "C:/Windows/Fonts/consola.ttf"),
    ];
    for (name, path) in prop {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                (*name).to_owned(),
                Arc::new(egui::FontData::from_owned(data)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, (*name).to_owned());
            break;
        }
    }
    for (name, path) in mono {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                (*name).to_owned(),
                Arc::new(egui::FontData::from_owned(data)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, (*name).to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

// ─── PNG без зависимостей ─────────────────────────────────────────────

fn encode_png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w * 4..(y + 1) * w * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        z.push(u8::from(i + 1 == chunks.len()));
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &z);
    png_chunk(&mut out, b"IEND", &[]);
    out
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = Vec::with_capacity(4 + data.len());
    body.extend_from_slice(kind);
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&egui_hex::inspector::crc32(&body).to_be_bytes());
}
