//! Демо скина оверлеев: подсказки (`egui-hint`), панель у якоря, карточки и
//! контекстное меню (`egui-popup`) в любой теме workspace. Выбор пака
//! пересчитывает `overlay_skin(&pack.palette)`. Цикл событийный: постоянных
//! `request_repaint` нет (кроме режима снимка).
//!
//! Снимок изнутри приложения:
//! `OVERLAY_DEMO_SHOT=<png> OVERLAY_DEMO_SCENE=hint[:0..5]|popup|cards|menu|all
//! OVERLAY_DEMO_PACK=<id>`. Сцена `hint:N` наводит настоящий указатель на
//! N-й виджет (0–4 кнопки, 5 — область `HintAt::pointer`), `menu` делает
//! настоящий правый клик по области меню.

use std::sync::Arc;

use egui::{Id, Pos2, Rect, RectAlign, Sense, vec2};
use egui_hint::{Hint, HintAt, HintCache, HintExt, HintFont, HintOptions, HintWhen, HoverDelay};
use egui_mods_core::overlay::{OverlayMetrics, OverlaySkin};
use egui_popup::{Card, CardStack, Popup, PopupCloseBehavior, context_menu, header, menu_below};
use egui_theme_kit::{ThemePack, widgets::overlay_skin};

/// Число целей подсказок: пять кнопок и область `HintAt`.
const TARGETS: usize = 6;
const CELLS: usize = 8;

struct Shot {
    path: String,
    scene: String,
    frame: u32,
    requested: bool,
}

struct App {
    pack: &'static ThemePack,
    skin: OverlaySkin,
    popup_open: bool,
    outside_click: bool,
    /// Состояние флажка и ползунка панели (живёт между кадрами).
    flag: bool,
    level: f32,
    choice: u8,
    cards_open: [bool; 3],
    cache: HintCache<usize>,
    cell_delay: HoverDelay<usize>,
    /// Прямоугольники целей прошлого кадра (для сцен снимка).
    targets: [Rect; TARGETS],
    menu_target: Rect,
    /// Последняя позиция указателя, посланная сценой снимка.
    injected: Option<Pos2>,
    status: String,
    shot: Option<Shot>,
}

impl App {
    fn new() -> Self {
        let pack = std::env::var("OVERLAY_DEMO_PACK")
            .ok()
            .and_then(|id| egui_theme_kit::by_id(&id))
            .unwrap_or_else(|| egui_theme_kit::packs()[0]);
        Self {
            pack,
            skin: overlay_skin(&pack.palette),
            popup_open: false,
            outside_click: false,
            flag: true,
            level: 0.4,
            choice: 0,
            cards_open: [false; 3],
            cache: HintCache::new(),
            cell_delay: HoverDelay::new(),
            targets: [Rect::NOTHING; TARGETS],
            menu_target: Rect::NOTHING,
            injected: None,
            status: String::new(),
            shot: std::env::var("OVERLAY_DEMO_SHOT").ok().map(|path| Shot {
                path,
                scene: std::env::var("OVERLAY_DEMO_SCENE").unwrap_or_else(|_| "all".into()),
                frame: 0,
                requested: false,
            }),
        }
    }

    fn set_pack(&mut self, ctx: &egui::Context, pack: &'static ThemePack) {
        self.pack = pack;
        pack.apply(ctx);
        self.skin = overlay_skin(&pack.palette);
        self.cache.clear();
        self.status = format!("пак: {}", pack.name);
    }

    /// Номер цели подсказки из сцены `hint:N`.
    fn hover_target(&self) -> Option<usize> {
        let scene = &self.shot.as_ref()?.scene;
        let rest = scene.strip_prefix("hint")?;
        Some(
            rest.strip_prefix(':')
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
        )
    }

    /// Состояние сцены снимка и сам снимок.
    fn shot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else {
            return;
        };
        shot.frame += 1;
        // Снимок ждёт задержку подсказки, поэтому в этом режиме кадры идут подряд.
        ctx.request_repaint();
        if shot.frame == 2 {
            let scene = shot.scene.clone();
            match scene.as_str() {
                "popup" => self.popup_open = true,
                "cards" => self.cards_open = [true; 3],
                "all" => {
                    self.popup_open = true;
                    self.cards_open = [true; 3];
                }
                _ => {}
            }
        }
        let Some(shot) = &mut self.shot else {
            return;
        };
        if shot.frame > 60 && ctx.input(|i| i.time) > 2.0 && !shot.requested {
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
            ui.label("пак:");
            let mut pick = None;
            egui::ComboBox::from_id_salt("pack")
                .selected_text(self.pack.name)
                .width(170.0)
                .show_ui(ui, |ui| {
                    for p in egui_theme_kit::packs() {
                        let mark = if p.palette.is_dark {
                            "тёмный"
                        } else {
                            "светлый"
                        };
                        if ui
                            .selectable_label(*p == self.pack, format!("{} ({mark})", p.name))
                            .clicked()
                        {
                            pick = Some(*p);
                        }
                    }
                });
            if let Some(p) = pick {
                self.set_pack(ui.ctx(), p);
            }
            ui.separator();
            ui.label(&self.status);
        });
    }

    fn hints_section(&mut self, ui: &mut egui::Ui) {
        let skin = self.skin;
        ui.heading("Подсказки (egui-hint)");
        let full = Hint::new()
            .warning_prefix("!")
            .title("Сохранить")
            .text("Записывает файл на диск")
            .dim("Сохранено 2 мин назад")
            .warning("Есть несохранённые изменения")
            .kbd("Ctrl+S")
            .take();
        let dim = Hint::new()
            .title("Заголовок")
            .dim("Приглушённая строка")
            .take();
        let warn = Hint::new()
            .warning("Действие необратимо")
            .text("Подтвердите в панели")
            .take();
        let kbd = Hint::new()
            .text("Сочетания")
            .kbd("Ctrl+Shift+P")
            .kbd("F5")
            .take();
        let mono = Hint::new()
            .font(HintFont::MonoTitle)
            .title("0x7FF6_1000")
            .text("моноширинный только заголовок")
            .dim("sub_7FF61000+0x14")
            .take();
        let sel = Hint::new()
            .title("Выделяемая подсказка")
            .text("Зайдите курсором в подсказку и выделите текст мышью или нажмите кнопку")
            .take();
        let plain = HintOptions::default();
        ui.horizontal_wrapped(|ui| {
            let items: [(&str, &Hint); 5] = [
                ("Title+Text+Dim+Warning+Kbd", &full),
                ("Dim", &dim),
                ("Warning", &warn),
                ("Kbd", &kbd),
                ("Моно", &mono),
            ];
            for (i, (label, hint)) in items.into_iter().enumerate() {
                // Подсказка цепочкой: ответ кнопки остаётся у вызывающего.
                let r = ui.button(label).hint_opts(&skin, &plain, hint);
                self.targets[i] = r.rect;
            }
            let status = &mut self.status;
            let _ = ui.button("interactive").hint_ui_opts(
                &skin,
                &HintOptions::new().interactive(true),
                |ui| {
                    sel.show(ui, &skin);
                    // Нажатие внутри интерактивной подсказки её не прячет.
                    if ui.button("Кнопка в подсказке").clicked() {
                        *status = "подсказка: нажата кнопка".into();
                    }
                },
            );
            // Выключенный виджет объясняет, почему он недоступен.
            let _ = ui
                .add_enabled(false, egui::Button::new("недоступно"))
                .hint_opts(
                    &skin,
                    &HintOptions::new().when(HintWhen::Disabled),
                    Hint::new().text("Сначала откройте файл"),
                );
        });
        ui.add_space(6.0);
        ui.label("Область HintAt::pointer + HintCache (ключ кэша — номер ячейки):");
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width().min(560.0), 44.0), Sense::hover());
        self.targets[5] = rect;
        let cell_w = rect.width() / CELLS as f32;
        let mut hovered = None;
        for i in 0..CELLS {
            let cell = Rect::from_min_size(
                rect.min + vec2(cell_w * i as f32, 0.0),
                vec2(cell_w - 2.0, rect.height()),
            );
            let hot = resp.hover_pos().is_some_and(|p| cell.contains(p));
            let fill = if hot { skin.hover_bg } else { skin.field_bg };
            ui.painter().rect_filled(cell, 3.0, fill);
            ui.painter().text(
                cell.center(),
                egui::Align2::CENTER_CENTER,
                format!("{i}"),
                egui::FontId::monospace(14.0),
                skin.fg,
            );
            if hot {
                hovered = Some(i);
            }
        }
        // Задержка по ячейке с «grace time» egui; `Id` подсказки — роль, а
        // не номер ячейки (слои egui не освобождаются).
        if self.cell_delay.update(ui.ctx(), hovered)
            && let Some(i) = hovered
        {
            let hint = self.cache.get_or_build(i, || {
                Hint::new()
                    .font(HintFont::Mono)
                    .title(format!("Ячейка {i}"))
                    .dim(format!("смещение 0x{:X}", i * 0x10))
                    .take()
            });
            HintAt::pointer(Id::unique("cell_hint")).show(ui.ctx(), ui.layer_id(), &skin, hint);
        }
    }

    fn popup_section(&mut self, ui: &mut egui::Ui) {
        ui.heading("Панель у якоря (egui_popup::Popup)");
        ui.horizontal(|ui| {
            let btn = ui.button("Параметры…");
            if btn.clicked() {
                self.popup_open = !self.popup_open;
            }
            ui.checkbox(&mut self.outside_click, "закрывать кликом снаружи");
            ui.label("Esc и крестик закрывают всегда.");
            let skin = self.skin;
            let (flag, level, choice) = (&mut self.flag, &mut self.level, &mut self.choice);
            // Флаг «открыто» — у панели: закрытие сбрасывает его само.
            let out = Popup::for_response(&btn, &skin)
                .align(RectAlign::BOTTOM_START)
                .gap(4.0)
                .title("Параметры")
                .close_texts("Закрыть", "Закрыть (Esc)")
                .dismiss_on_outside_click(self.outside_click)
                .open(&mut self.popup_open)
                .show(ui.ctx(), |ui| {
                    ui.label("Обычная строка текста панели");
                    ui.label(egui::RichText::new("Приглушённая строка").color(skin.fg_dim));
                    ui.checkbox(flag, "Флажок");
                    ui.add(egui::Slider::new(level, 0.0..=1.0));
                    // Esc при открытом списке закрывает только список.
                    egui::ComboBox::from_id_salt("params-combo")
                        .selected_text(format!("вариант {choice}"))
                        .show_ui(ui, |ui| {
                            for i in 0..3u8 {
                                ui.selectable_value(choice, i, format!("вариант {i}"));
                            }
                        });
                    // Подменю egui: пункты без рамок, выбор закрывает цепочку.
                    ui.menu_button("Ещё", |ui| {
                        let _ = ui.button("Пункт подменю");
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        let _ = ui.button("Применить");
                        let _ = ui.button("Сброс");
                    });
                });
            if let Some(reason) = out.and_then(|o| o.reason) {
                self.status = format!("панель закрыта: {reason:?}");
            }
        });
    }

    fn menu_section(&mut self, ui: &mut egui::Ui) {
        ui.heading("Меню (egui_popup::context_menu, menu_below)");
        let skin = self.skin;
        let chip = ui.button("Сортировка ▾");
        let status = &mut self.status;
        menu_below(&chip, PopupCloseBehavior::CloseOnClick, &skin, |ui| {
            for name in ["по имени", "по адресу"] {
                if ui.button(name).clicked() {
                    *status = format!("сортировка: {name}");
                }
            }
        });
        let (rect, resp) = ui.allocate_exact_size(vec2(360.0, 56.0), Sense::click());
        self.menu_target = rect;
        ui.painter().rect_filled(rect, 4.0, self.skin.field_bg);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "правый клик здесь",
            egui::FontId::proportional(14.0),
            self.skin.fg_dim,
        );
        let skin = self.skin;
        context_menu(&resp, &skin, |ui| {
            if ui.button("Копировать").clicked() {
                self.status = "меню: Копировать".into();
                ui.close();
            }
            if ui.button("Вставить").clicked() {
                self.status = "меню: Вставить".into();
                ui.close();
            }
            ui.separator();
            ui.add_enabled(false, egui::Button::new("Недоступно"));
            if ui.button("Закрыть").clicked() {
                ui.close();
            }
        });
    }

    fn cards(&mut self, ctx: &egui::Context, region: Rect) {
        let skin = self.skin;
        let mut stack = CardStack::new(region.top() + 8.0, OverlayMetrics::default());
        for (i, open) in self.cards_open.iter_mut().enumerate().take(3) {
            if !*open {
                continue;
            }
            let id = Id::unique("card").with(i);
            let mut close = false;
            // Третья — с длинным заголовком: он обрезается «…», крестик на месте.
            let title = if i == 2 {
                "Карточка 3 с очень длинным заголовком, который не помещается в ширину".to_owned()
            } else {
                format!("Карточка {}", i + 1)
            };
            stack.push(ctx, Card::new(id, &skin).region(region), |ui| {
                close = header(ui, &skin, &title, "Закрыть", "Закрыть");
                ui.label("Строка содержимого карточки");
                if i == 1 {
                    ui.label(egui::RichText::new("Приглушённая строка").color(skin.fg_dim));
                    let _ = ui.button("Действие");
                }
            });
            if close {
                *open = false;
            }
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Настоящие события указателя для снимка: наведение и правый клик.
        let Some(shot) = &self.shot else {
            return;
        };
        let frame = shot.frame;
        let mut pos: Option<Pos2> = None;
        if let Some(n) = self.hover_target() {
            if frame >= 5 && n < TARGETS && self.targets[n] != Rect::NOTHING {
                let r = self.targets[n];
                pos = Some(if n == 5 {
                    Pos2::new(r.min.x + r.width() * 0.3, r.center().y)
                } else {
                    r.center()
                });
            }
        } else if shot.scene == "menu" && frame >= 8 && self.menu_target != Rect::NOTHING {
            pos = Some(self.menu_target.center());
        }
        let Some(p) = pos else {
            return;
        };
        // Движение — один раз: каждое событие сбрасывает «неподвижность»,
        // а подсказка ждёт `tooltip_delay` без движения.
        if self.injected != Some(p) {
            self.injected = Some(p);
            raw.events.push(egui::Event::PointerMoved(p));
        }
        if shot.scene == "menu" && (frame == 10 || frame == 11) {
            raw.events.push(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Secondary,
                pressed: frame == 10,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shot_tick(ui.ctx());
        egui::Panel::top("tb").show(ui, |ui| self.toolbar(ui));
        let region = egui::CentralPanel::default()
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.hints_section(ui);
                    ui.add_space(14.0);
                    self.popup_section(ui);
                    ui.add_space(14.0);
                    ui.heading("Карточки (Card + CardStack)");
                    ui.horizontal(|ui| {
                        for (i, open) in self.cards_open.iter_mut().enumerate() {
                            ui.checkbox(open, format!("карточка {}", i + 1));
                        }
                    });
                    ui.add_space(14.0);
                    self.menu_section(ui);
                });
                ui.max_rect()
            })
            .inner;
        self.cards(ui.ctx(), region);
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1000.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-hint overlay demo",
        opts,
        Box::new(|cc| {
            install_system_fonts(&cc.egui_ctx);
            let app = App::new();
            app.pack.apply(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let sets: [(egui::FontFamily, &[(&str, &str)]); 2] = [
        (
            egui::FontFamily::Proportional,
            &[
                ("segoe_var", "C:/Windows/Fonts/SegoeUIVar.ttf"),
                ("segoe_ui", "C:/Windows/Fonts/segoeui.ttf"),
            ],
        ),
        (
            egui::FontFamily::Monospace,
            &[
                ("cascadia", "C:/Windows/Fonts/CascadiaMono.ttf"),
                ("consolas", "C:/Windows/Fonts/consola.ttf"),
            ],
        ),
    ];
    for (family, list) in sets {
        for (name, path) in list {
            if let Ok(data) = std::fs::read(path) {
                fonts.font_data.insert(
                    (*name).to_owned(),
                    Arc::new(egui::FontData::from_owned(data)),
                );
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, (*name).to_owned());
                break;
            }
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
    let (mut a, mut b) = (1u32, 0u32);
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
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
