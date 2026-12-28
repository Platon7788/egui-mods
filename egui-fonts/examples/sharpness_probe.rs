//! Сравнение подгонки глифов к пикселям без окна и видеокарты: текст
//! собирается из атласа epaint на процессоре и пишется в PNG (×4, без
//! сглаживания). `sharpness-probe <каталог вывода> <ui.ttf> <mono.ttf>`.

use std::sync::Arc;

use egui::epaint::text::{FontTweak, HintingTarget, SmoothHinting};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};

const TEXT: &str = "Копировать illumination 0x6CD0000 mov rax, [rbp-18h]";
const ZOOM: usize = 4;
const BG: [f32; 3] = [30.0, 32.0, 38.0];

struct Variant {
    name: &'static str,
    auto_hinter: bool,
    target: HintingTarget,
    bins: bool,
    hinted: bool,
}

const fn smooth(light: bool, linear: bool, symmetric: bool) -> HintingTarget {
    HintingTarget::Smooth(SmoothHinting {
        light,
        symmetric_rendering: symmetric,
        preserve_linear_metrics: linear,
    })
}

const fn v(name: &'static str, auto_hinter: bool, target: HintingTarget, bins: bool) -> Variant {
    Variant {
        name,
        auto_hinter,
        target,
        bins,
        hinted: true,
    }
}

const EGUI: HintingTarget = smooth(false, true, true);
const ACROSS: HintingTarget = smooth(false, false, true);

const VARIANTS: [Variant; 9] = [
    Variant {
        hinted: false,
        ..v("unhinted", false, EGUI, true)
    },
    v("egui", false, EGUI, true),
    v("egui, bins off", false, EGUI, false),
    v("asym", false, smooth(false, false, false), true),
    v("mono target", false, HintingTarget::Mono, true),
    v("auto linear", true, EGUI, true),
    v("auto across", true, ACROSS, true),
    v("auto across, bins off", true, ACROSS, false),
    v("auto mono, bins off", true, HintingTarget::Mono, false),
];

/// skrifa берёт автоподгонку, только если нет `prep` и `fpgm`, а
/// `maxp.maxSizeOfInstructions` равен нулю.
fn without_programs(mut bytes: Vec<u8>) -> Vec<u8> {
    let tables = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    let mut maxp = None;
    for record in bytes[12..].as_chunks_mut::<16>().0.iter_mut().take(tables) {
        match &record[..4] {
            b"prep" => record[..4].copy_from_slice(b"prex"),
            b"fpgm" => record[..4].copy_from_slice(b"fpgx"),
            b"maxp" => {
                maxp = Some(u32::from_be_bytes([
                    record[8], record[9], record[10], record[11],
                ]));
            }
            _ => {}
        }
    }
    if let Some(at) = maxp {
        bytes[at as usize + 26..][..2].fill(0);
    }
    bytes
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}

fn render(ui: &[u8], mono: &[u8], variant: &Variant, ppp: f32) -> Canvas {
    let ctx = egui::Context::default();
    let mut defs = FontDefinitions::default();
    for (name, bytes, family) in [
        ("probe-ui", ui, FontFamily::Proportional),
        ("probe-mono", mono, FontFamily::Monospace),
    ] {
        let bytes = if variant.auto_hinter {
            without_programs(bytes.to_vec())
        } else {
            bytes.to_vec()
        };
        let data = FontData::from_owned(bytes).tweak(FontTweak {
            hinting: Some(variant.hinted),
            hinting_target: variant.target,
            subpixel_binning: Some(variant.bins),
            ..FontTweak::default()
        });
        defs.font_data.insert(name.into(), Arc::new(data));
        defs.families
            .entry(family)
            .or_default()
            .insert(0, name.into());
    }
    ctx.set_fonts(defs);
    ctx.set_pixels_per_point(ppp);
    for _ in 0..2 {
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
    }
    let (w, h) = ((340.0 * ppp) as usize, (76.0 * ppp) as usize);
    let mut canvas = Canvas {
        w,
        h,
        px: vec![BG; w * h],
    };
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        assert_eq!(ui.pixels_per_point(), ppp);
        let mut y = (2.0 * ppp).round();
        let mut placed = Vec::new();
        for font in [
            FontId::proportional(11.0),
            FontId::proportional(13.0),
            FontId::monospace(12.0),
            FontId::monospace(13.0),
        ] {
            let galley = ui
                .painter()
                .layout_no_wrap(TEXT.into(), font, Color32::from_gray(220));
            placed.push((y, Arc::clone(&galley)));
            y += (galley.size().y * ppp).round() + 1.0;
        }
        let atlas = ui.fonts(|f| f.image());
        for (y, galley) in placed {
            for row in &galley.rows {
                for q in row.visuals.mesh.vertices.as_chunks::<4>().0 {
                    let (min, max) = (q[0], q[3]);
                    let x0 = ((row.pos.x + min.pos.x) * ppp).round() as i64 + 3;
                    let y0 = ((row.pos.y + min.pos.y) * ppp).round() as i64 + y as i64;
                    let (u0, v0) = (min.uv.x as usize, min.uv.y as usize);
                    for ty in 0..(max.uv.y - min.uv.y) as usize {
                        for tx in 0..(max.uv.x - min.uv.x) as usize {
                            let (px, py) = (x0 + tx as i64, y0 + ty as i64);
                            if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                                continue;
                            }
                            let cover = f32::from(
                                atlas.pixels()[(v0 + ty) * atlas.resolution()[0] + u0 + tx].a(),
                            ) / 255.0;
                            for c in &mut canvas.px[py as usize * w + px as usize] {
                                *c = *c * (1.0 - cover) + 220.0 * cover;
                            }
                        }
                    }
                }
            }
        }
    });
    out.textures_delta.clear();
    canvas
}

/// Доля чернил в почти полных пикселях (покрытие ≥ 0,85): чем больше, тем
/// меньше полутонов.
fn solid(c: &Canvas) -> f32 {
    let cover = c.px.iter().map(|p| (p[0] - BG[0]) / (220.0 - BG[0]));
    let ink: f32 = cover.clone().sum();
    cover.filter(|&a| a >= 0.85).sum::<f32>() / ink
}

/// Доля горизонтального контраста: 1 — все вертикальные грани без полутонов.
fn sharpness(c: &Canvas) -> f32 {
    let (mut sum, mut squares) = (0.0, 0.0);
    for row in c.px.chunks_exact(c.w) {
        for p in row.array_windows::<2>() {
            let d = (p[1][0] - p[0][0]).abs() / (220.0 - BG[0]);
            sum += d;
            squares += d * d;
        }
    }
    squares / sum
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, ui, mono] = args.as_slice() else {
        return Err("sharpness-probe <каталог вывода> <ui.ttf> <mono.ttf>".into());
    };
    let (ui, mono) = (std::fs::read(ui)?, std::fs::read(mono)?);
    for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
        let shots: Vec<Canvas> = VARIANTS
            .iter()
            .map(|v| render(&ui, &mono, v, ppp))
            .collect();
        for (variant, shot) in VARIANTS.iter().zip(&shots) {
            println!(
                "ppp {ppp:<4} {:<24} edges {:.3} solid {:.3}",
                variant.name,
                sharpness(shot),
                solid(shot)
            );
        }
        let (w, h) = (shots[0].w * ZOOM, shots[0].h * ZOOM);
        let mut rgb = Vec::with_capacity(w * h * shots.len() * 3);
        for shot in &shots {
            for y in 0..h {
                for x in 0..w {
                    let line = y == 0;
                    let p = shot.px[y / ZOOM * shot.w + x / ZOOM];
                    rgb.extend(p.map(|c| if line { 200 } else { c.round() as u8 }));
                }
            }
        }
        let path = std::path::Path::new(dir).join(format!("sharpness-{ppp}.png"));
        let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
        let mut enc = png::Encoder::new(file, u32::try_from(w)?, u32::try_from(h * shots.len())?);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&rgb)?;
    }
    Ok(())
}
