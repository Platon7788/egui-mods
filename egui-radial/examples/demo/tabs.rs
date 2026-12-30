//! Вкладка «Вкладки»: приложение с N документами-вкладками (до 200), в
//! каждой — колесо (popup) и HUD. Видна одна вкладка; места панелей —
//! постоянные `Id` ролей (`"tabs.wheel"`, `"tabs.hud"`), данные вкладки — её
//! `RadialState` и флаг открытия колеса, ключ вкладки — `session(doc.id)`.
//! Вкладки создаются и закрываются кнопками или «каруселью» (создание,
//! закрытие и переключение каждый кадр); строка сводки
//! (`egui_radial::stats`) показывает, что записей крейта и слоёв egui не
//! прибавляется. Флажок «антишаблон» даёт каждой вкладке свой `Id` — слоёв
//! становится всё больше (egui их не освобождает).
//!
//! Карусель — единственный режим демо, который сам просит кадры (пока
//! включена); выключенная — кадры только по вводу.

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use egui_radial::{
    Badge, Child, Glyph, Host, Hub, Node, Orbit, Pinning, Radial, RadialEvent, RadialState,
    RadialTexts, Size, Stats, Wheel,
};

/// Наибольшее число вкладок (ползунок).
pub const MAX_TABS: usize = 200;

/// Документ-вкладка: его данные (у приложения).
struct Doc {
    id: u64,
    wheel_open: bool,
    wheel_at: Pos2,
    wheel: RadialState,
    hud: RadialState,
    /// Последнее действие в этой вкладке.
    last: Option<u32>,
}

impl Doc {
    fn new(id: u64) -> Self {
        Self {
            id,
            wheel_open: false,
            wheel_at: Pos2::ZERO,
            wheel: RadialState::default(),
            hud: RadialState::default(),
            last: None,
        }
    }
}

/// Сцена вкладок.
pub struct TabsScene {
    docs: Vec<Doc>,
    active: usize,
    next_id: u64,
    /// Желаемое число вкладок (ползунок; карусель держит около него).
    target: usize,
    churn: bool,
    /// Антишаблон: свой `Id` у каждой вкладки (для сравнения слоёв).
    anti: bool,
    rng: u64,
    created: u64,
    closed: u64,
    switches: u64,
    /// Слоёв egui при первом показе сцены (база сравнения).
    layers_base: Option<usize>,
}

/// Модель колеса: восемь действий, у второго — три ребёнка.
fn wheel_model() -> Radial<'static, u32> {
    let names = [
        "Открыть",
        "Экспорт",
        "Копия",
        "Печать",
        "Найти",
        "Сравнить",
        "Заметка",
        "Закрыть",
    ];
    let mut r = Radial::new();
    for (i, n) in (0u32..).zip(names) {
        let mut node = Node::new(n, i).id(("tabs.w", i));
        if i == 1 {
            node = node
                .child(Child::new("PDF", 11).id("tabs.w.pdf"))
                .child(Child::new("PNG", 12).id("tabs.w.png"))
                .child(Child::new("CSV", 13).id("tabs.w.csv"));
        }
        r.push(node);
    }
    r
}

/// Модель HUD: четыре действия и контейнер.
fn hud_model() -> Radial<'static, u32> {
    Radial::new()
        .node(Node::new("Слой", 101).id("tabs.h.layer"))
        .node(Node::new("Сетка", 102).id("tabs.h.grid"))
        .node(
            Node::new("Вид", 103)
                .id("tabs.h.view")
                .child(Child::new("2D", 131).id("tabs.h.2d"))
                .child(Child::new("3D", 132).id("tabs.h.3d")),
        )
        .node(Node::new("Метка", 104).id("tabs.h.mark"))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

impl TabsScene {
    /// Сцена с `RADIAL_DEMO_TABS_N` вкладками (по умолчанию 12),
    /// `RADIAL_DEMO_TABS_CHURN=1` — карусель, `RADIAL_DEMO_TABS_OPEN=1` —
    /// колесо открыто у каждой третьей вкладки, `RADIAL_DEMO_TABS_ANTI=1` —
    /// антишаблон.
    pub fn new() -> Self {
        let n = env("RADIAL_DEMO_TABS_N")
            .and_then(|v| v.parse().ok())
            .unwrap_or(12usize)
            .clamp(1, MAX_TABS);
        let open = env("RADIAL_DEMO_TABS_OPEN").as_deref() == Some("1");
        let mut s = Self {
            docs: Vec::new(),
            active: 0,
            next_id: 0,
            target: n,
            churn: env("RADIAL_DEMO_TABS_CHURN").as_deref() == Some("1"),
            anti: env("RADIAL_DEMO_TABS_ANTI").as_deref() == Some("1"),
            rng: 0x9E37_79B9_7F4A_7C15,
            created: 0,
            closed: 0,
            switches: 0,
            layers_base: None,
        };
        for k in 0..n {
            s.create();
            if open && k % 3 == 0 {
                s.docs[k].wheel_open = true;
            }
        }
        s
    }

    fn rand(&mut self, n: usize) -> usize {
        // xorshift64*: детерминированно и без зависимостей.
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }

    fn create(&mut self) {
        self.next_id += 1;
        self.created += 1;
        self.docs.push(Doc::new(self.next_id));
    }

    fn close(&mut self, k: usize) {
        if self.docs.len() <= 1 || k >= self.docs.len() {
            return;
        }
        let _ = self.docs.remove(k);
        self.closed += 1;
        if self.active >= self.docs.len() || k < self.active {
            self.active = self.active.saturating_sub(1);
            self.switches += 1;
        } else if k == self.active {
            self.switches += 1;
        }
    }

    fn switch_to(&mut self, k: usize) {
        if k != self.active && k < self.docs.len() {
            self.active = k;
            self.switches += 1;
        }
    }

    /// Шаг карусели: вкладки создаются и закрываются около желаемого
    /// числа, видимая меняется каждый кадр; у некоторых колесо открыто.
    fn churn_step(&mut self, body: Rect) {
        let n = self.docs.len();
        if n < self.target || (n == self.target && self.rand(2) == 0) {
            self.create();
        }
        if self.docs.len() > self.target.max(1) {
            let k = self.rand(self.docs.len());
            self.close(k);
        }
        let k = self.rand(self.docs.len());
        self.switch_to(k);
        if self.rand(5) == 0 {
            let at = body.center();
            let d = &mut self.docs[self.active];
            d.wheel_open = !d.wheel_open;
            d.wheel_at = at;
        }
    }

    /// Кадр сцены.
    pub fn ui(&mut self, ui: &mut Ui, texts: &RadialTexts) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ вкладка").clicked() && self.docs.len() < MAX_TABS {
                self.create();
                self.switch_to(self.docs.len() - 1);
                self.target = self.target.max(self.docs.len());
            }
            if ui
                .add_enabled(self.docs.len() > 1, egui::Button::new("× закрыть текущую"))
                .clicked()
            {
                self.close(self.active);
                self.target = self.target.min(self.docs.len());
            }
            let mut target = self.target;
            if ui
                .add(egui::Slider::new(&mut target, 1..=MAX_TABS).text("вкладок"))
                .changed()
            {
                self.target = target;
                while self.docs.len() < self.target {
                    self.create();
                }
                while self.docs.len() > self.target {
                    self.close(self.docs.len() - 1);
                }
            }
            ui.checkbox(&mut self.churn, "Карусель")
                .on_hover_text("Каждый кадр: создать/закрыть вкладку и переключиться");
            ui.checkbox(&mut self.anti, "Антишаблон: свой Id у вкладки")
                .on_hover_text("Слоёв egui становится всё больше: egui их не освобождает");
        });
        let s = egui_radial::stats(&ctx);
        let base = *self.layers_base.get_or_insert(s.egui_layers);
        ui.label(stats_line(&s, base, self));
        // Полоса вкладок (прокрутка — при 200 вкладках).
        let mut pick = None;
        egui::ScrollArea::horizontal()
            .id_salt("tabs.strip")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (k, d) in self.docs.iter().enumerate() {
                        let mark = if d.wheel_open { " *" } else { "" };
                        let r =
                            ui.selectable_label(k == self.active, format!("Док {}{mark}", d.id));
                        if r.clicked() {
                            pick = Some(k);
                        }
                    }
                });
            });
        if let Some(k) = pick {
            self.switch_to(k);
        }
        let body = ui.available_rect_before_wrap();
        if self.churn {
            self.churn_step(body);
            ctx.request_repaint();
        }
        let world = ui.allocate_rect(body, Sense::click());
        let p = ui.painter();
        p.rect(
            body,
            6.0,
            ui.visuals().extreme_bg_color,
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            StrokeKind::Inside,
        );
        let anti = self.anti;
        let d = &mut self.docs[self.active];
        // Правый клик по документу — колесо этой вкладки у указателя.
        if world.secondary_clicked()
            && let Some(at) = world.interact_pointer_pos()
        {
            d.wheel_open = true;
            d.wheel_at = at;
        }
        p.text(
            body.left_top() + egui::vec2(14.0, 12.0),
            Align2::LEFT_TOP,
            format!(
                "Документ №{} · выбрано в HUD: {} · последнее действие: {} · правый клик — колесо",
                d.id,
                d.hud.selected.map_or("—".into(), |v| format!("{v:x}")),
                d.last.map_or("—".into(), |v| v.to_string()),
            ),
            FontId::proportional(14.0),
            ui.visuals().text_color(),
        );
        // Места панелей: постоянные `Id` ролей и ключ вкладки — или, в
        // антишаблоне, свои `Id` у каждой вкладки.
        let (hud_id, wheel_salt) = if anti {
            (
                Id::NULL.with(("tabs.hud", d.id)),
                Id::NULL.with(("tabs.wheel", d.id)),
            )
        } else {
            (Id::NULL.with("tabs.hud"), Id::NULL.with("tabs.wheel"))
        };
        let badge = u32::try_from(d.id % 1000).unwrap_or(0);
        let mut hud = Orbit::new("tabs.hud")
            .texts(texts)
            .size(Size::Fixed(260.0))
            .host(Host::Rect(body.shrink(8.0)))
            .align(Align2::RIGHT_BOTTOM)
            .movable(true)
            .pinning(Pinning::snap())
            .hub(Hub::new().glyph(Glyph::new("Д")).badge(Badge::count(badge)));
        let mut wheel = Wheel::new(wheel_salt).texts(texts);
        if !anti {
            hud = hud.session(d.id);
            wheel = wheel.session(d.id);
        }
        let out = hud.show_hud(&ctx, hud_id, &hud_model(), &mut d.hud);
        note(&mut d.last, &out.events);
        let at = if d.wheel_at == Pos2::ZERO {
            body.center()
        } else {
            d.wheel_at
        };
        let out = wheel.show_popup(&ctx, at, d.wheel_open, &wheel_model(), &mut d.wheel);
        if out.events.iter().any(|e| matches!(e, RadialEvent::Closed)) {
            d.wheel_open = false;
        }
        note(&mut d.last, &out.events);
        ui.painter().text(
            body.left_bottom() + egui::vec2(14.0, -12.0),
            Align2::LEFT_BOTTOM,
            "Места панелей — постоянные Id ролей; ключ вкладки — session(doc.id); \
             данные — RadialState вкладки.",
            FontId::proportional(12.0),
            Color32::GRAY,
        );
    }
}

/// Последнее действие вкладки.
fn note(last: &mut Option<u32>, events: &[RadialEvent<u32>]) {
    for e in events {
        if let RadialEvent::Action(a) = e {
            *last = Some(*a);
        }
    }
}

/// Строка сводки: вкладки, записи крейта, слои egui.
fn stats_line(s: &Stats, base: usize, t: &TabsScene) -> RichText {
    let grown = s.egui_layers.saturating_sub(base);
    let text = format!(
        "Вкладок: {} (создано {}, закрыто {}, переключений {}) · egui-radial: экземпляров {}, \
         HUD {}, popup {} · слоёв egui: {} (+{grown} от первого показа)",
        t.docs.len(),
        t.created,
        t.closed,
        t.switches,
        s.instances,
        s.huds,
        s.popups,
        s.egui_layers,
    );
    let t = RichText::new(text).monospace();
    if grown > 4 {
        t.color(Color32::from_rgb(230, 120, 80))
    } else {
        t
    }
}
