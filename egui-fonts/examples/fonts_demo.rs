//! Демо `egui-fonts`: образцы по ролям, письменностям, emoji, символам и
//! смешанным строкам; отчёт `InstallReport`; переключатели набора с повторным
//! `install`. Собирается с фичей `demo` (все шрифтовые фичи):
//! `cargo run -p egui-fonts --example fonts-demo --features demo`.
//!
//! Снимок изнутри приложения:
//! `FONTS_DEMO_SHOT=<png> FONTS_DEMO_SCENE=ui|mono|scripts|bidi|cjk|emoji|symbols|mixed|align|report`
//! (+ `FONTS_DEMO_EMOJI=off|mono|color|flags`, `FONTS_DEMO_HAN=sc|tc|jp|kr`,
//! `FONTS_DEMO_PPP=<масштаб>`). `FONTS_DEMO_TIMING=1` печатает кадры, где
//! `ui` занял больше 2 мс (разбор грани при первом символе).

use std::time::{Duration, Instant};

use egui::{Color32, FontFamily, FontId, RichText, TextStyle};
use egui_fonts::{
    Cjk, Emoji, FontSet, InstallReport, MonoFont, Script, Style, Symbols, UiFont, catalog,
    catalog_total_bytes, heading_family, mono_family, set_fonts, ui_family,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Ui,
    Mono,
    Scripts,
    Bidi,
    Cjk,
    Emoji,
    Symbols,
    Mixed,
    Align,
    Report,
}

impl Scene {
    const ALL: [Self; 10] = [
        Self::Ui,
        Self::Mono,
        Self::Scripts,
        Self::Bidi,
        Self::Cjk,
        Self::Emoji,
        Self::Symbols,
        Self::Mixed,
        Self::Align,
        Self::Report,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Ui => "ui",
            Self::Mono => "mono",
            Self::Scripts => "scripts",
            Self::Bidi => "bidi",
            Self::Cjk => "cjk",
            Self::Emoji => "emoji",
            Self::Symbols => "symbols",
            Self::Mixed => "mixed",
            Self::Align => "align",
            Self::Report => "report",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Ui => "UI",
            Self::Mono => "Mono",
            Self::Scripts => "Письменности",
            Self::Bidi => "Bidi",
            Self::Cjk => "CJK",
            Self::Emoji => "Emoji",
            Self::Symbols => "Символы",
            Self::Mixed => "Смешанные",
            Self::Align => "Вертикаль",
            Self::Report => "Отчёт",
        }
    }
}

/// Текст 19 px; подстрока `mark` (первое слово на RTL-письме) — зелёным.
fn marked(text: &str, mark: &str) -> egui::text::LayoutJob {
    let font = FontId::proportional(19.0);
    let plain = Color32::from_gray(225);
    let green = Color32::from_rgb(120, 220, 140);
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat::simple(font.clone(), color);
    match text.find(mark).filter(|_| !mark.is_empty()) {
        Some(at) => {
            let end = at + mark.len();
            job.append(&text[..at], 0.0, format(plain));
            job.append(&text[at..end], 0.0, format(green));
            job.append(&text[end..], 0.0, format(plain));
        }
        None => job.append(text, 0.0, format(plain)),
    }
    job
}

struct Shot {
    path: String,
    frame: u32,
    requested: bool,
}

struct App {
    scene: Scene,
    ui_font: UiFont,
    mono_font: MonoFont,
    han: Cjk,
    emoji: Option<Emoji>,
    scripts: bool,
    cjk: bool,
    /// Убрать шрифты egui по умолчанию (Ubuntu-Light, Hack, emoji-icon-font).
    no_egui_defaults: bool,
    symbols: Vec<(Symbols, bool)>,
    report: Result<InstallReport, String>,
    install_time: Duration,
    installs: u32,
    frame: u32,
    slow_frames: Vec<(u32, f32)>,
    timing: bool,
    shot: Option<Shot>,
    /// Текст редактируемого RTL-поля сцены Bidi.
    bidi_text: String,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let scene = std::env::var("FONTS_DEMO_SCENE")
            .ok()
            .and_then(|k| Scene::ALL.into_iter().find(|s| s.key() == k))
            .unwrap_or(Scene::Ui);
        let emoji = match std::env::var("FONTS_DEMO_EMOJI").as_deref() {
            Ok("off") => None,
            Ok("mono") => Some(Emoji::Mono),
            Ok("color") => Some(Emoji::Color),
            _ => Some(Emoji::ColorFlags),
        };
        let han = match std::env::var("FONTS_DEMO_HAN").as_deref() {
            Ok("tc") => Cjk::Tc,
            Ok("jp") => Cjk::Jp,
            Ok("kr") => Cjk::Kr,
            _ => Cjk::Sc,
        };
        if let Some(ppp) = std::env::var("FONTS_DEMO_PPP")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            ctx.set_pixels_per_point(ppp);
        }
        let mut app = Self {
            scene,
            ui_font: UiFont::Inter,
            mono_font: MonoFont::JetBrains,
            han,
            emoji,
            scripts: true,
            cjk: true,
            no_egui_defaults: std::env::var("FONTS_DEMO_NODEFAULTS").is_ok(),
            symbols: Symbols::ALL.iter().map(|s| (*s, true)).collect(),
            report: Err("не установлено".into()),
            install_time: Duration::ZERO,
            installs: 0,
            frame: 0,
            slow_frames: Vec::new(),
            timing: std::env::var("FONTS_DEMO_TIMING").is_ok(),
            bidi_text: "שלום עולם, זה שדה לעריכה.
مرحبا بالعالم — جرّب الكتابة هنا."
                .to_owned(),
            shot: std::env::var("FONTS_DEMO_SHOT").ok().map(|path| Shot {
                path,
                frame: 0,
                requested: false,
            }),
        };
        ctx.all_styles_mut(|style| {
            style.visuals.override_text_color = Some(Color32::from_gray(225));
        });
        app.apply(ctx);
        app
    }

    /// Набор по текущим переключателям.
    fn build_set(&self) -> FontSet {
        let mut set = FontSet::new().ui(self.ui_font).mono(self.mono_font);
        if self.scripts {
            set = set.scripts(Script::ALL.iter().copied());
        }
        if self.cjk {
            for region in Cjk::ALL {
                set = set.cjk(*region);
            }
            set = set.han(self.han);
        }
        if let Some(e) = self.emoji {
            set = set.emoji(e);
        }
        set.symbols(self.symbols.iter().filter(|(_, on)| *on).map(|(s, _)| *s))
    }

    /// `install` набора и привязка заголовка к `heading_family`.
    fn apply(&mut self, ctx: &egui::Context) {
        let t0 = Instant::now();
        let set = self.build_set();
        // Шрифты egui по умолчанию (Ubuntu-Light, Hack, emoji-icon-font) стоят в
        // определениях за нашими; без них — пустые определения. Замена
        // определений и установка — одним `set_fonts` (не парой
        // `Context::set_fonts` + `install`: в середине кадра egui применил бы
        // определения только со следующего прохода, и основной шрифт пропал бы).
        let definitions = if self.no_egui_defaults {
            egui::FontDefinitions::empty()
        } else {
            egui::FontDefinitions::default()
        };
        let result = set_fonts(ctx, &set, definitions);
        self.install_time = t0.elapsed();
        self.installs += 1;
        self.report = result.map_err(|e| e.to_string());
        if let Ok(report) = &self.report
            && report.families.contains(&heading_family())
        {
            ctx.all_styles_mut(|style| {
                style
                    .text_styles
                    .insert(TextStyle::Heading, FontId::new(24.0, heading_family()));
            });
        }
    }

    fn has_family(&self, family: &FontFamily) -> bool {
        self.report
            .as_ref()
            .is_ok_and(|r| r.families.contains(family))
    }

    fn shot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else {
            return;
        };
        shot.frame += 1;
        // Шрифты разбираются при первом символе: ждём несколько кадров.
        ctx.request_repaint();
        if shot.frame > 40 && ctx.input(|i| i.time) > 2.5 && !shot.requested {
            shot.requested = true;
            let (path, done) = (shot.path.clone(), ctx.clone());
            ctx.request_screenshot(move |img| {
                match write_png(&path, img.width(), img.height(), img.as_raw()) {
                    Ok(()) => eprintln!("screenshot saved: {path}"),
                    Err(e) => eprintln!("screenshot failed: {e}"),
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let before = (
            self.ui_font,
            self.mono_font,
            self.han,
            self.emoji,
            self.scripts,
            self.cjk,
            self.symbols.clone(),
            self.no_egui_defaults,
        );
        ui.horizontal_wrapped(|ui| {
            for scene in Scene::ALL {
                ui.selectable_value(&mut self.scene, scene, scene.title());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("UI:");
            for f in UiFont::ALL {
                ui.radio_value(&mut self.ui_font, *f, f.info().family);
            }
            ui.separator();
            ui.label("Mono:");
            for f in MonoFont::ALL {
                ui.radio_value(&mut self.mono_font, *f, f.info().family);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Han:");
            for f in Cjk::ALL {
                ui.radio_value(&mut self.han, *f, f.id().trim_prefix("cjk-"));
            }
            ui.separator();
            ui.label("Emoji:");
            ui.radio_value(&mut self.emoji, None, "нет");
            for e in Emoji::ALL {
                ui.radio_value(&mut self.emoji, Some(*e), e.id().trim_prefix("emoji-"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.scripts, "письменности");
            ui.checkbox(&mut self.cjk, "CJK");
            ui.checkbox(&mut self.no_egui_defaults, "без шрифтов egui");
            for (s, on) in &mut self.symbols {
                ui.checkbox(on, s.id());
            }
            if ui.button("install ещё раз").clicked() {
                let ctx = ui.ctx().clone();
                self.apply(&ctx);
            }
        });
        let after = (
            self.ui_font,
            self.mono_font,
            self.han,
            self.emoji,
            self.scripts,
            self.cjk,
            self.symbols.clone(),
            self.no_egui_defaults,
        );
        if before != after {
            let ctx = ui.ctx().clone();
            self.apply(&ctx);
        }
    }

    // --- Сцены --------------------------------------------------------------

    fn scene_ui(&self, ui: &mut egui::Ui) {
        ui.heading("Заголовок: heading_family() — Съешь ещё этих мягких булок");
        ui.add_space(6.0);
        let text = "The quick brown fox jumps over the lazy dog — Съешьте ещё этих мягких \
                    французских булок 0123456789 ffi fl";
        for style in [Style::Regular, Style::Medium, Style::Bold, Style::Italic] {
            let family = ui_family(style);
            ui.label(RichText::new(format!("{style:?}")).small().weak());
            if self.has_family(&family) {
                ui.label(RichText::new(text).family(family).size(17.0));
            } else {
                ui.label(RichText::new("у выбранного шрифта нет такого начертания").weak());
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Размеры (Regular)").small().weak());
        for size in [10.0, 12.0, 14.0, 18.0, 24.0, 32.0] {
            ui.label(
                RichText::new(format!("{size} px: Hamburgefonstiv Кириллица 1234567890"))
                    .size(size),
            );
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("Heading из жирного начертания, если heading() не задан")
                .small()
                .weak(),
        );
        ui.label(
            RichText::new("Heading 32 px — Привет, мир")
                .family(heading_family())
                .size(32.0),
        );
    }

    fn scene_mono(&self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Лигатуры (Fira Code / Cascadia / JetBrains Mono)")
                .small()
                .weak(),
        );
        ui.label(
            RichText::new("-> => != == === >= <= <|> |> :: ++ -- /* */ www <!-- -->")
                .monospace()
                .size(18.0),
        );
        ui.add_space(6.0);
        ui.label(RichText::new("Код и ровная сетка").small().weak());
        let code = "fn main() {\n    // Комментарий по-русски: привет, мир\n    let π = 3.14159;\n    \
                    let s = \"漢字かな한글 😀\";\n    println!(\"{s} {π}\");\n}";
        ui.label(RichText::new(code).monospace().size(15.0));
        ui.add_space(6.0);
        ui.label(
            RichText::new("Ширина клеток (должны выстроиться в столбец)")
                .small()
                .weak(),
        );
        for line in [
            "iiiiiiiiii",
            "MMMMMMMMMM",
            "0O0O0O0O0O",
            "1lI|1lI|1l",
            "Жжжжжжжжжж",
            "漢字漢字漢",
        ] {
            ui.label(RichText::new(line).monospace().size(15.0));
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Bold (mono_family(Bold))").small().weak());
        let bold = mono_family(Style::Bold);
        if self.has_family(&bold) {
            ui.label(
                RichText::new("Bold mono: let x = 42; Жирный")
                    .family(bold)
                    .size(16.0),
            );
        } else {
            ui.label(RichText::new("нет жирного начертания").weak());
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Псевдографика").small().weak());
        ui.label(
            RichText::new("┌──────┬──────┐\n│ ячей │ ячей │\n├──────┼──────┤\n└──────┴──────┘")
                .monospace()
                .size(15.0),
        );
    }

    fn sample(ui: &mut egui::Ui, label: &str, text: &str) {
        ui.horizontal(|ui| {
            ui.add_sized(
                [120.0, 20.0],
                egui::Label::new(RichText::new(label).small().weak()),
            );
            ui.label(RichText::new(text).size(19.0));
        });
    }

    fn scene_scripts(&self, ui: &mut egui::Ui) {
        // Честное предупреждение R3: порядок слов даёт слой `egui_fonts::bidi` (сцена Bidi).
        ui.label(
            RichText::new(
                "Внимание: egui 0.37 не умеет bidi (UAX #9). Буквы внутри одного RTL-слова идут \
                 справа налево (формы арабского верны), но слова фразы и смешанные RTL+LTR строки \
                 выстраиваются слева направо (у «שלום עולם» слева стоит «שלום»); перенос, курсор и \
                 выравнивание — как для LTR. Порядок слов для неизменяемого текста даёт \
                 `egui_fonts::bidi::visual` — сцена Bidi.",
            )
            .color(Color32::from_rgb(230, 170, 60)),
        );
        ui.add_space(6.0);
        for (label, text) in [
            (
                "Русский",
                "Съешь же ещё этих мягких французских булок, да выпей чаю",
            ),
            ("Греческий", "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία — Ελληνικά"),
            ("Иврит", "שלום עולם — דג סקרן שט בים"),
            ("Арабский", "مرحبا بالعالم — نص حكيم له سر قاطع"),
            ("Деванагари", "नमस्ते दुनिया — हिन्दी क्षत्रिय श्रद्धा"),
            ("Тайский", "สวัสดีชาวโลก ภาษาไทย ผู้ใหญ่"),
            ("Армянский", "Բարեւ աշխարհ — Հայերեն"),
            ("Грузинский", "გამარჯობა მსოფლიო — ქართული"),
            ("Бенгальский", "ওহে বিশ্ব — বাংলা ভাষা"),
            ("Тамильский", "வணக்கம் உலகம் — தமிழ்"),
            (
                "Hanzi/Kana/Hangul",
                "你好世界 · こんにちは世界 · 안녕하세요 세계",
            ),
        ] {
            Self::sample(ui, label, text);
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("Смешанный порядок (проверка R3)")
                .small()
                .weak(),
        );
        Self::sample(ui, "слова RTL", "abc שלום עולם def");
        Self::sample(ui, "слова RTL", "abc مرحبا بالعالم def");
    }

    /// Сцена Bidi: «до» (штатный epaint), строка `bidi::visual()` и слой `Galley`
    /// (`bidi::layout`: перенос по логическому тексту, затем перестановка строк).
    fn scene_bidi(&mut self, ui: &mut egui::Ui) {
        use egui_fonts::bidi::{BidiOptions, Direction, Outcome, base_direction, layout, visual};

        ui.label(
            RichText::new(
                "Слева — логическая строка, как её рисует egui 0.37 (слова слева направо); в \
                 середине — `bidi::visual(текст)` (строка переставлена до раскладки); справа — \
                 `bidi::layout` (раскладка логического текста, затем UAX #9 по строкам после \
                 переноса). Зелёное — первое слово на RTL-письме: в иврите и арабском оно справа.",
            )
            .color(Color32::from_rgb(230, 170, 60)),
        );
        ui.add_space(6.0);
        let cases: [(&str, &str); 9] = [
            ("Иврит", "שלום עולם טוב"),
            ("Арабский", "مرحبا بالعالم"),
            ("Иврит в LTR", "Title: שלום עולם (hello world) end"),
            ("Арабский в LTR", "abc مرحبا بالعالم def"),
            ("Числа", "שלום 123 עולם 4.5%"),
            ("Арабские цифры", "العدد ٣٤٥ من ١٢٠"),
            ("Скобки", "שלום (עולם) [טוב] {כן}"),
            ("Иврит+арабский", "שלום مرحبا עולם"),
            ("Два абзаца", "שלום עולם\nabc def"),
        ];
        let opts = BidiOptions::default();
        let col = 250.0;
        egui::Grid::new("bidi_cases")
            .num_columns(4)
            .spacing([18.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                for h in [
                    "",
                    "до (штатный epaint)",
                    "visual() — строка",
                    "layout() — Galley",
                ] {
                    ui.label(RichText::new(h).small().weak());
                }
                ui.end_row();
                for (label, text) in cases {
                    ui.label(RichText::new(label).small().weak());
                    // Первое RTL-слово логической строки — зелёным: в «после» оно справа.
                    let mark = text
                        .split_whitespace()
                        .find(|w| w.chars().any(|c| c >= '\u{590}'))
                        .map_or("", |w| w.trim_matches(|c: char| !c.is_alphanumeric()));
                    ui.label(marked(text, mark));
                    let shown = visual(text);
                    ui.label(marked(&shown, mark));
                    let mut job = marked(text, mark);
                    job.wrap.max_width = col;
                    let laid = layout(ui.ctx(), job, &opts);
                    ui.label(laid.galley);
                    if let Outcome::Refused(why) = laid.outcome {
                        ui.label(RichText::new(why.to_string()).small().weak());
                    }
                    ui.end_row();
                }
            });
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Перенос в узкой колонке (140 pt): `visual()` переставляет абзац до переноса — \
                 верхняя строка получает хвост; `layout()` переносит логический текст и затем \
                 переставляет каждую строку, RTL-абзац прижат вправо.",
            )
            .small()
            .weak(),
        );
        let long = [
            "שלום עולם טוב מאוד היום בבוקר אנחנו הולכים לים",
            "مرحبا بالعالم كيف حالك اليوم يا صديقي العزيز",
        ];
        egui::Grid::new("bidi_wrap")
            .num_columns(3)
            .spacing([18.0, 8.0])
            .show(ui, |ui| {
                for text in long {
                    // Готовые `Galley`: `Label` с `LayoutJob` подменил бы ширину переноса.
                    let wrapped = |s: &str| {
                        let mut job = marked(s, "");
                        job.wrap.max_width = 140.0;
                        job
                    };
                    let plain = ui.ctx().fonts_mut(|f| f.layout_job(wrapped(text)));
                    ui.label(plain);
                    let by_string = ui.ctx().fonts_mut(|f| f.layout_job(wrapped(&visual(text))));
                    ui.label(by_string);
                    ui.label(layout(ui.ctx(), wrapped(text), &opts).galley);
                    ui.end_row();
                }
            });
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Редактируемое RTL-поле: `TextEdit` + `bidi::layouter`. Буфер логический — \
                 ввод, Backspace, Home/End и курсор по логическому индексу; щелчок и \
                 перетаскивание мышью внутри RTL-слова ставят курсор на границу слова \
                 (ограничение egui).",
            )
            .small()
            .weak(),
        );
        let mut layouter =
            egui_fonts::bidi::layouter(opts, FontId::proportional(19.0), ui.visuals().text_color());
        ui.add(
            egui::TextEdit::multiline(&mut self.bidi_text)
                .desired_width(320.0)
                .desired_rows(3)
                .layouter(&mut layouter),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "Направление первого абзаца поля: {}",
                match base_direction(&self.bidi_text) {
                    Direction::Ltr => "LTR",
                    Direction::Rtl => "RTL",
                }
            ))
            .small()
            .weak(),
        );
    }

    fn scene_cjk(&self, ui: &mut egui::Ui) {
        ui.label("Общие ханьцзы берёт регион из переключателя Han; кана — всегда из jp, хангыль — из kr.");
        ui.add_space(6.0);
        for (label, text) in [
            ("SC (GB 2312)", "你好，世界 — 汉字简体 骨 直 令 刃 海"),
            ("TC (Big5 L1)", "你好，世界 — 漢字繁體 骨 直 令 刃 海"),
            (
                "JP (JIS X 0208)",
                "こんにちは世界 — 日本語カタカナ 骨 直 令 刃 海",
            ),
            ("KR (KS X 1001)", "안녕하세요 세계 — 한국어 한글 韓國"),
        ] {
            Self::sample(ui, label, text);
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("Размеры в пропорциональном шрифте")
                .small()
                .weak(),
        );
        for size in [12.0, 16.0, 24.0, 36.0] {
            ui.label(RichText::new(format!("Ab 你好 かな 한글 {size}")).size(size));
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("В моноширинном шрифте (CJK — две клетки)")
                .small()
                .weak(),
        );
        ui.label(
            RichText::new("abcd\n你好世界\nkana かな\nhangul 한글")
                .monospace()
                .size(17.0),
        );
    }

    fn scene_emoji(&self, ui: &mut egui::Ui) {
        let line = "😀 🙂 👍 🎉 🚀 ❤️ 🔥 🌈 🐱 ✅ ⚠️";
        let flags = "🇺🇦 🇯🇵 🇩🇪 🇺🇸 🏳️‍🌈 👨‍👩‍👧 👍🏽";
        ui.label(RichText::new("Цвет текста по умолчанию").small().weak());
        ui.label(RichText::new(line).size(30.0));
        ui.label(
            RichText::new("Красный цвет текста (цветной emoji не перекрашивается, моно — да)")
                .small()
                .weak(),
        );
        ui.label(
            RichText::new(line)
                .size(30.0)
                .color(Color32::from_rgb(220, 40, 40)),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new("Флаги и ZWJ-последовательности (нужен emoji-color-flags)")
                .small()
                .weak(),
        );
        ui.label(RichText::new(flags).size(30.0));
        ui.add_space(6.0);
        ui.label(
            RichText::new("В строке текста (14 / 20 / 28)")
                .small()
                .weak(),
        );
        for size in [14.0, 20.0, 28.0] {
            ui.label(RichText::new(format!("Hello 😀 мир 🚀 世界 {size}")).size(size));
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("Цифры и # * не должны подменяться emoji-шрифтом")
                .small()
                .weak(),
        );
        ui.label(RichText::new("0123456789 # * © ® ™").size(22.0));
    }

    fn scene_symbols(&self, ui: &mut egui::Ui) {
        for (label, text) in [
            ("Стрелки", "← ↑ → ↓ ↔ ↕ ⇐ ⇒ ⇔ ↩ ↪ ⟵ ⟶ ➜ ➤ ⮕"),
            ("Технические", "⌘ ⌥ ⇧ ⌃ ⌫ ⏎ ⎋ ⏻ ⌛ ⏵ ⏸ ⏹"),
            ("Геометрия", "■ □ ▲ ▶ ◆ ○ ● ★ ☆ ☑ ☒ ✓ ✗ ✔ ✘"),
            ("Symbols 2", "♔ ♕ ♞ ⠿ ⣿ ☯ ☮ 🂡 🀄 🬀 🭀"),
            ("Математика", "∑ ∫ ∂ √ ∞ ≈ ≠ ≤ ≥ ∀ ∃ ∈ ℝ ℕ ⊕ ⊗ ∇ 𝔸 𝒜"),
            ("Формула", "E = mc², ∫₀^∞ e^(−x²) dx = √π / 2, ∀ε>0 ∃δ"),
        ] {
            Self::sample(ui, label, text);
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("Nerd Font (Mono): powerline, ветка, папка, devicons, seti, md")
                .small()
                .weak(),
        );
        let nerd = "\u{e725} \u{e5fe} \u{e7a8} \u{e61e} \u{f4a5} \u{f0001} \u{f0224} \u{e0b0}";
        ui.label(RichText::new(nerd).size(24.0));
        ui.label(RichText::new(format!("main {nerd}")).monospace().size(18.0));
        ui.add_space(4.0);
        ui.label(
            RichText::new("(Font Awesome (U+F000..) и Codicons (U+EA60..) исключены из подмножества по лицензии — это нормально)")
                .small()
                .weak(),
        );
    }

    /// Строка с направляющими: линия — низ заглавной `H` (базовая линия) и её верх.
    fn guided(ui: &mut egui::Ui, text: &str, family: FontFamily, size: f32) {
        let font = FontId::new(size, family);
        let color = ui.visuals().text_color();
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font.clone(), color);
        let h = ui.painter().layout_no_wrap("H".to_owned(), font, color);
        let bounds = h.mesh_bounds;
        let (rect, _) =
            ui.allocate_exact_size(galley.size() + egui::vec2(8.0, 4.0), egui::Sense::hover());
        let origin = rect.min + egui::vec2(4.0, 2.0);
        let guide = egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 60, 60, 120));
        for y in [bounds.min.y, bounds.max.y] {
            ui.painter().hline(rect.x_range(), origin.y + y, guide);
        }
        ui.painter().galley(origin, galley, color);
    }

    fn scene_mixed(&self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Красные линии — верх и низ заглавной H первой грани: глифы других грань должны стоять на той же базовой линии")
                .small()
                .weak(),
        );
        let text = "HxH Latin Кириллица ΑΒΓ 漢字 かな 한글 😀 → ∑ שלום";
        for size in [14.0, 20.0, 32.0] {
            Self::guided(ui, text, FontFamily::Proportional, size);
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Моноширинное семейство").small().weak());
        let mono = "HxH Latin Кириллица 漢字 かな 한글 😀 → ∑ \u{e0b0} \u{e7a8}";
        for size in [14.0, 20.0, 32.0] {
            Self::guided(ui, mono, FontFamily::Monospace, size);
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Заголовочное семейство").small().weak());
        if self.has_family(&heading_family()) {
            Self::guided(ui, "HxH Заголовок 漢字 😀 → ∑", heading_family(), 28.0);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("Одна строка в кнопке и в поле ввода")
                .small()
                .weak(),
        );
        ui.horizontal(|ui| {
            let _ = ui.button("Кнопка: Save 保存 😀 →");
            ui.label("Метка рядом: Ab 你好 😀");
        });
    }

    /// По строке на группу шрифтов: «HxH» — эталон базовой линии первой грани,
    /// затем образец группы. Слева пропорциональное семейство, справа моно.
    fn scene_align(&self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Красные линии — верх и низ заглавной H: образец группы должен стоять на той же базовой линии")
                .small()
                .weak(),
        );
        let rows = [
            ("Latin/Cyr/Greek", "ΑΒΓ Привет gjpqy"),
            ("Hebrew", "שלום עולם"),
            ("Arabic", "مرحبا بالعالم"),
            ("Devanagari", "नमस्ते हिन्दी"),
            ("Thai", "สวัสดี ไทย"),
            ("Armenian", "Բարեւ Հայերեն"),
            ("Georgian", "გამარჯობა"),
            ("Bengali", "ওহে বিশ্ব"),
            ("Tamil", "வணக்கம்"),
            ("Han/Kana/Hangul", "你好 かな 한글"),
            ("Symbols", "← ⌘ ■ ★ ✓"),
            ("Symbols 2", "♔ ⠿ ☯"),
            ("Math", "∑ ∫ ℝ ∀"),
            ("Nerd", "\u{e0b0}\u{e0a0}\u{e7a8}\u{e5fe}"),
            ("Emoji", "😀🚀🎉"),
        ];
        ui.columns(2, |cols| {
            for (i, family) in [FontFamily::Proportional, FontFamily::Monospace]
                .into_iter()
                .enumerate()
            {
                let ui = &mut cols[i];
                for (label, sample) in rows {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [96.0, 18.0],
                            egui::Label::new(RichText::new(label).small().weak()),
                        );
                        Self::guided(ui, &format!("HxH {sample}"), family.clone(), 26.0);
                    });
                }
            }
        });
    }

    fn scene_report(&mut self, ui: &mut egui::Ui) {
        match &self.report {
            Err(e) => {
                ui.colored_label(Color32::LIGHT_RED, format!("ошибка install: {e}"));
            }
            Ok(r) => {
                ui.label(format!(
                    "встроено: {} байт ({:.2} МиБ); внешних: {} байт",
                    r.embedded_bytes,
                    r.embedded_bytes as f64 / 1_048_576.0,
                    r.external_bytes
                ));
                ui.label(format!(
                    "already_installed: {} · system_fallback: {} · icons: {} · install #{}: {:.2} мс",
                    r.already_installed,
                    r.system_fallback,
                    r.icons,
                    self.installs,
                    self.install_time.as_secs_f64() * 1000.0
                ));
                ui.label(format!("installed: {}", r.installed.join(", ")));
                ui.label(format!("families: {:?}", r.families));
                if r.warnings.is_empty() {
                    ui.label(RichText::new("предупреждений нет").weak());
                }
                for w in r.warnings.iter() {
                    ui.colored_label(Color32::from_rgb(230, 170, 60), format!("warning: {w}"));
                }
            }
        }
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let chain = ui.fonts(|f| f.definitions().families.get(&family).cloned());
            ui.label(format!("FontDefinitions[{family:?}]: {chain:?}"));
        }
        ui.separator();
        ui.label(format!(
            "каталог: {} записей, {:.2} МиБ в бинарнике (фича `demo`)",
            catalog().len(),
            catalog_total_bytes() as f64 / 1_048_576.0
        ));
        egui::Grid::new("catalog").striped(true).show(ui, |ui| {
            ui.label(RichText::new("id").strong());
            ui.label(RichText::new("семейство").strong());
            ui.label(RichText::new("вид").strong());
            ui.label(RichText::new("КиБ").strong());
            ui.label(RichText::new("файлов").strong());
            ui.end_row();
            for info in catalog() {
                ui.label(info.id);
                ui.label(info.family);
                ui.label(format!("{:?}", info.kind));
                ui.label(format!("{}", info.embedded_bytes / 1024));
                ui.label(format!("{}", info.files.len()));
                ui.end_row();
            }
        });
        ui.separator();
        ui.label(
            RichText::new("Кадры, где ui занял больше 2 мс (разбор грани при первом символе)")
                .small()
                .weak(),
        );
        if self.slow_frames.is_empty() {
            ui.label("нет");
        }
        for (frame, ms) in &self.slow_frames {
            ui.label(format!("кадр {frame}: {ms:.1} мс"));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let started = Instant::now();
        self.frame += 1;
        self.shot_tick(ui.ctx());
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.scene {
                Scene::Ui => self.scene_ui(ui),
                Scene::Mono => self.scene_mono(ui),
                Scene::Scripts => self.scene_scripts(ui),
                Scene::Bidi => self.scene_bidi(ui),
                Scene::Cjk => self.scene_cjk(ui),
                Scene::Emoji => self.scene_emoji(ui),
                Scene::Symbols => self.scene_symbols(ui),
                Scene::Mixed => self.scene_mixed(ui),
                Scene::Align => self.scene_align(ui),
                Scene::Report => self.scene_report(ui),
            });
        });
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        if ms > 2.0 && self.slow_frames.len() < 12 {
            self.slow_frames.push((self.frame, ms));
            if self.timing {
                eprintln!("frame {}: ui {ms:.1} ms", self.frame);
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 860.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-fonts demo",
        opts,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}

fn write_png(
    path: &str,
    w: usize,
    h: usize,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, u32::try_from(w)?, u32::try_from(h)?);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}
