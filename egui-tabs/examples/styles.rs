//! Сравнение стилей вкладок `egui-tabs` в настоящем рендере egui.
//!
//! Три строки (умолчание «IDE + шов», `TabControlConfig::classic()`,
//! `TabControlConfig::compact()`), каждая — в тёмном
//! (слева) и светлом (справа) паках `egui-theme-kit`. Под лентой —
//! 40-px область цвета фона контента (`TabTheme::active_bg`), по ней видно,
//! как активная вкладка стыкуется с содержимым.
//!
//! Паки и активная вкладка переопределяются переменными `TABS_STYLES_PACKS`
//! и `TABS_STYLES_ACTIVE` (см. `main`).
//!
//! Пульсация точек и анимация появления выключены: кадр детерминирован,
//! в простое окно ничего не перерисовывает.

use eframe::egui::{self, Color32, CornerRadius, Frame, RichText, Sense, Vec2};
use egui_tabs::{Badge, TabControl, TabControlConfig, TabItem, TabStatus, TabTheme};

/// Образец вкладки (набор как в `demo.rs`).
struct Sample {
    name: &'static str,
    status: TabStatus,
    badge: Option<Badge>,
    pinned: bool,
    color: Option<[u8; 3]>,
}

impl Sample {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            status: TabStatus::None,
            badge: None,
            pinned: false,
            color: None,
        }
    }
}

impl TabItem for Sample {
    fn title(&self) -> &str {
        self.name
    }
    fn status(&self) -> TabStatus {
        self.status
    }
    fn badge(&self) -> Option<Badge> {
        self.badge.clone()
    }
    fn is_pinned(&self) -> bool {
        self.pinned
    }
    fn tab_color(&self) -> Option<[u8; 3]> {
        self.color
    }
}

fn samples() -> Vec<Sample> {
    vec![
        Sample {
            pinned: true,
            status: TabStatus::Active,
            ..Sample::new("sample.exe")
        },
        Sample {
            status: TabStatus::Warning,
            badge: Some(Badge::count(3, [230, 170, 40])),
            color: Some([32, 168, 232]),
            ..Sample::new("loader.dll")
        },
        Sample {
            status: TabStatus::Error,
            badge: Some(Badge::label("ERR", [220, 60, 70])),
            color: Some([232, 32, 128]),
            ..Sample::new("live_plot")
        },
        Sample {
            status: TabStatus::Dirty,
            color: Some([210, 30, 60]),
            ..Sample::new("notes.md")
        },
        Sample {
            badge: Some(Badge::styled(
                "PE",
                Color32::from_black_alpha(80),
                Color32::from_rgb(120, 220, 140),
            )),
            color: Some([40, 120, 90]),
            ..Sample::new("secret.key")
        },
        Sample::new("module_00.o"),
        Sample::new("module_01.o"),
    ]
}

/// Одна строка сравнения: подпись и конфиг. Шов и цвет точки «изменено»
/// мост темы подбирает сам по конфигу (`tab_theme_for`).
struct Variant {
    label: &'static str,
    cfg: TabControlConfig,
}

/// Лента + тема одного блока (пак).
struct Block {
    tabs: TabControl<Sample>,
    pack: &'static egui_theme_kit::ThemePack,
}

struct App {
    variants: Vec<Variant>,
    /// По `[строка][0 = тёмный, 1 = светлый]`.
    blocks: Vec<[Block; 2]>,
}

impl App {
    fn new(
        dark: &'static egui_theme_kit::ThemePack,
        light: &'static egui_theme_kit::ThemePack,
        active: usize,
    ) -> Self {
        let quiet = |cfg: TabControlConfig| TabControlConfig {
            // Детерминированный кадр: без пульсации и анимации появления.
            pulse_status: false,
            animate_open: false,
            ..cfg
        };
        let variants = vec![
            Variant {
                label: "Default (IDE + seam)",
                cfg: quiet(TabControlConfig::default()),
            },
            Variant {
                label: "Classic (TabControlConfig::classic)",
                cfg: quiet(TabControlConfig::classic()),
            },
            Variant {
                label: "Compact colored (TabControlConfig::compact)",
                cfg: quiet(TabControlConfig::compact()),
            },
        ];
        let blocks = variants
            .iter()
            .enumerate()
            .map(|(row, v)| {
                [(true, dark), (false, light)].map(|(is_dark, pack)| {
                    let mut tabs = TabControl::with_config(
                        format!("styles_{row}_{}", if is_dark { "d" } else { "l" }),
                        v.cfg.clone(),
                    );
                    let ids: Vec<_> = samples().into_iter().map(|s| tabs.add(s)).collect();
                    tabs.set_active(ids[active.min(ids.len() - 1)]);
                    tabs.theme = egui_theme_kit::widgets::tab_theme_for(&pack.palette, &v.cfg);
                    Block { tabs, pack }
                })
            })
            .collect();
        Self { variants, blocks }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (row, v) in self.variants.iter().enumerate() {
                ui.add_space(6.0);
                ui.label(RichText::new(v.label).strong());
                ui.add_space(2.0);
                ui.columns(2, |cols| {
                    for (col, ui) in cols.iter_mut().enumerate() {
                        show_block(ui, &mut self.blocks[row][col]);
                    }
                });
                ui.add_space(8.0);
                ui.separator();
            }
        });
    }
}

/// Блок: подпись пака, лента и 40-px область «контента» на его фоне.
fn show_block(ui: &mut egui::Ui, b: &mut Block) {
    let theme: TabTheme = b.tabs.theme.clone();
    ui.label(
        RichText::new(format!(
            "{} ({})",
            b.pack.name,
            if b.pack.palette.is_dark {
                "dark"
            } else {
                "light"
            }
        ))
        .small()
        .weak(),
    );
    Frame::new()
        .fill(theme.strip_bg)
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            b.tabs.show(ui);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, theme.active_bg);
            ui.painter().text(
                rect.left_center() + Vec2::new(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                "content",
                egui::FontId::proportional(12.0),
                theme.text_muted,
            );
        });
}

fn main() -> eframe::Result<()> {
    // Паки колонок: `TABS_STYLES_PACKS=<левый>,<правый>` (например
    // `night-rider,slate-rider`); по умолчанию — первый тёмный и первый
    // светлый. `TABS_STYLES_ACTIVE=<индекс>` — активная вкладка (по умолчанию
    // 1; 3 — вкладка с точкой «изменено» становится активной).
    let ids = std::env::var("TABS_STYLES_PACKS").unwrap_or_default();
    let mut ids = ids.split(',').filter_map(egui_theme_kit::by_id);
    let dark = ids
        .next()
        .or_else(egui_theme_kit::first_dark)
        .unwrap_or_else(egui_theme_kit::default_pack);
    let light = ids
        .next()
        .or_else(egui_theme_kit::first_light)
        .unwrap_or_else(egui_theme_kit::default_pack);
    let active = std::env::var("TABS_STYLES_ACTIVE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-tabs styles",
        opts,
        Box::new(move |cc| {
            // Окно в тёмной теме; светлые блоки красят свой фон сами.
            dark.apply(&cc.egui_ctx);
            Ok(Box::new(App::new(dark, light, active)))
        }),
    )
}
