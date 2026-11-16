//! Живая проверка `HostConfig::fonts` в настоящем окне хоста: «тофу», вертикаль
//! смешанных шрифтов, чёткость при `pixels_per_point` 1,0 / 1,5 / 2,0.
//!
//! Набор строится из каталога (`ALL` содержит только включённые фичи
//! `egui-fonts`), поэтому пример собирается при любом наборе фич; шрифты
//! включайте флагами сборки:
//!
//! ```text
//! cargo run -p egui-host --release --example fonts_live --features fonts,\
//! egui-fonts/ui-inter,egui-fonts/mono-jetbrains,egui-fonts/scripts-non-cjk,\
//! egui-fonts/cjk-all,egui-fonts/emoji-color-flags,egui-fonts/symbols-all
//! ```
//!
//! Переменные: `FONTS_LIVE_PPP=<масштаб>` (по умолчанию — масштаб монитора),
//! `FONTS_LIVE_SHOT=<png>` — сохранить окно и выйти. На stdout печатается
//! `FONTS_LIVE ppp=.. checked=.. tofu=..`: число проверенных символов и тех, для
//! которых ни одна грань семейства не нашлась (на экране — плашка «тофу»).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use egui::{Color32, FontFamily, FontId, RichText};
use egui_fonts::{Cjk, Emoji, FontSet, MonoFont, Script, Symbols, UiFont};
use egui_host::{Frame, Host, HostApp, HostConfig};

/// Образцы: (подпись, текст). Кадры меряют и рисуют одни и те же строки.
const SAMPLES: &[(&str, &str)] = &[
    (
        "Latin/Кириллица",
        "Hamburgefonstiv 0123456789 — Съешь ещё этих мягких булок",
    ),
    ("Иврит", "שלום עולם — דג סקרן שט בים"),
    ("Арабский", "مرحبا بالعالم — نص حكيم له سر قاطع"),
    ("Деванагари", "नमस्ते दुनिया"),
    ("Тайский", "สวัสดีชาวโลก"),
    ("CJK", "你好世界 漢字 · こんにちは · 안녕하세요"),
    ("Символы", "⌘ ∑ ∞ ≠ → ⚡ ★ ✓ ⠁"),
    ("Emoji", "😀 🚀 🎉 🇺🇦 👍🏽"),
];

struct App {
    shot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    saved: Arc<AtomicBool>,
    checked: usize,
    tofu: Vec<char>,
    reported: bool,
}

impl App {
    /// Проверка символов: нашлась ли для каждого грань в `Proportional`/`Monospace`.
    fn scan(ctx: &egui::Context) -> (usize, Vec<char>) {
        let mut checked = 0;
        let mut tofu = Vec::new();
        ctx.fonts_mut(|fonts| {
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                let id = FontId::new(16.0, family);
                for (_, text) in SAMPLES {
                    for c in text.chars().filter(|c| !c.is_whitespace()) {
                        // ZWJ, селекторы и модификаторы оттенка кожи — часть кластера.
                        if matches!(c, '\u{200D}' | '\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}') {
                            continue;
                        }
                        checked += 1;
                        if !fonts.has_glyph(&id, c) {
                            tofu.push(c);
                        }
                    }
                }
            }
        });
        (checked, tofu)
    }
}

impl HostApp for App {
    type Msg = ();

    fn animation(&self) -> Option<Duration> {
        // Снимок: кадры идут, пока разбираются грани и устаивается атлас.
        self.shot.is_some().then_some(Duration::from_millis(30))
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.frames += 1;
        let ppp = ui.ctx().pixels_per_point();
        // Шрифты разбираются при первом символе: проверка — после нескольких кадров.
        if self.frames == 6 {
            (self.checked, self.tofu) = Self::scan(ui.ctx());
        }
        ui.label(
            RichText::new(format!(
                "egui-host + egui-fonts   pixels_per_point = {ppp}   \
                 символов {}, без глифа {}",
                self.checked,
                self.tofu.len()
            ))
            .small()
            .weak(),
        );
        ui.separator();
        for (label, text) in SAMPLES {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [130.0, 22.0],
                    egui::Label::new(RichText::new(*label).small().weak()),
                );
                ui.label(RichText::new(*text).size(18.0));
            });
        }
        ui.separator();
        // Вертикаль: заглавная H и образец письма на общей строке, красные линии —
        // верх и низ H основного шрифта (как сцена `align` демо egui-fonts).
        for (family, name) in [
            (FontFamily::Proportional, "Proportional"),
            (FontFamily::Monospace, "Monospace"),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [130.0, 30.0],
                    egui::Label::new(RichText::new(name).small().weak()),
                );
                let font = FontId::new(26.0, family);
                let text = "HxH שלום مرحبا 你好 ⌘ 😀 HxH";
                let response = ui.label(RichText::new(text).font(font.clone()));
                let top = ui
                    .painter()
                    .layout_no_wrap("H".to_owned(), font, Color32::WHITE);
                let rect = response.rect;
                // Верх H — по метрике строки без чернил: линии даём по высоте строки.
                let h = top.size().y;
                let y0 = rect.top() + (rect.height() - h) * 0.5;
                let line = egui::Stroke::new(1.0, Color32::from_rgb(220, 60, 60));
                ui.painter().hline(rect.x_range(), y0, line);
                ui.painter().hline(rect.x_range(), y0 + h, line);
            });
        }
        ui.separator();
        // Чёткость: мелкий текст разных размеров.
        ui.horizontal(|ui| {
            for size in [10.0, 11.0, 12.0, 13.0, 14.0, 16.0] {
                ui.label(RichText::new(format!("Rag {size}")).size(size));
                ui.label(RichText::new("שלום 你好").size(size));
                ui.add_space(8.0);
            }
        });

        if !self.reported && self.frames > 6 {
            self.reported = true;
            println!(
                "FONTS_LIVE ppp={ppp} checked={} tofu={} {:?}",
                self.checked,
                self.tofu.len(),
                self.tofu
            );
        }
        if let Some(path) = self.shot.clone() {
            // Кадры идут через `animation`, пока разбираются грани и устаивается атлас.
            if self.frames > 40 && !self.shot_requested {
                self.shot_requested = true;
                let saved = Arc::clone(&self.saved);
                ui.ctx().request_screenshot(move |image| {
                    let file = std::fs::File::create(&path).expect("png");
                    let mut enc = png::Encoder::new(
                        std::io::BufWriter::new(file),
                        image.width() as u32,
                        image.height() as u32,
                    );
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let mut w = enc.write_header().expect("png header");
                    w.write_image_data(image.as_raw()).expect("png data");
                    println!("FONTS_LIVE saved {}", path.display());
                    saved.store(true, Ordering::Relaxed);
                });
            }
            if self.saved.load(Ordering::Relaxed) {
                frame.exit();
            }
        }
    }
}

fn main() {
    // Набор из того, что скомпилировано: по одному UI и mono, письма, один CJK,
    // самый «полный» emoji, символы.
    let mut set = FontSet::new().scripts(Script::ALL.iter().copied());
    if let Some(f) = UiFont::ALL.first() {
        set = set.ui(*f);
    }
    if let Some(f) = MonoFont::ALL.first() {
        set = set.mono(*f);
    }
    for region in Cjk::ALL {
        set = set.cjk(*region);
    }
    if let Some(e) = Emoji::ALL.last() {
        set = set.emoji(*e);
    }
    set = set.symbols(Symbols::ALL.iter().copied());

    let ppp = std::env::var("FONTS_LIVE_PPP")
        .ok()
        .and_then(|v| v.parse::<f32>().ok());
    let shot = std::env::var("FONTS_LIVE_SHOT").ok().map(PathBuf::from);
    let config = HostConfig::new("egui-host fonts live")
        .size(egui::vec2(980.0, 520.0) * ppp.unwrap_or(1.0))
        .fonts(set);
    let host = Host::<()>::new().expect("Host::new");
    let result = host.run(config, move |cc| {
        if let Some(Ok(report)) = cc.fonts() {
            println!(
                "FONTS_LIVE installed={:?} embedded_bytes={} warnings={:?}",
                report.installed, report.embedded_bytes, report.warnings
            );
        }
        if let Some(ppp) = ppp {
            cc.egui_ctx.set_pixels_per_point(ppp);
        }
        cc.egui_ctx.all_styles_mut(|style| {
            style.visuals.override_text_color = Some(Color32::from_gray(225));
        });
        App {
            shot,
            frames: 0,
            shot_requested: false,
            saved: Arc::new(AtomicBool::new(false)),
            checked: 0,
            tofu: Vec::new(),
            reported: false,
        }
    });
    if result.is_err() {
        eprintln!("fonts_live: хост завершился с ошибкой");
        std::process::exit(1);
    }
}
