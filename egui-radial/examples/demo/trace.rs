//! Покадровый журнал для приёмки в реальном окне (Task 19):
//! `RADIAL_DEMO_TRACE=<файл>`. Без переменной ничего не делает.
//!
//! Строка на кадр: номер прохода, указатель, `pointer_over` обоих HUD,
//! верхний слой под указателем (`ctx.layer_id_at`: `B` — HUD автобоя, `Q` —
//! быстрых действий, `O` — другой слой egui, `-` — нет) до панелей (как видит
//! мир, обрабатывающий ввод раньше `show_hud`) и после них — это то, на чём
//! стоят `is_pointer_over_egui()`/`egui_wants_pointer_input()` для мира не в
//! egui (здесь радар сам — egui, поэтому они всегда истинны),
//! `egui_wants_keyboard_input()`, наличие фокуса, счётчики мира и события
//! панелей кадра. Скрипт приёмки читает файл и проверяет сценарии.

use std::io::Write as _;

use egui::{Context, LayerId};

pub struct Trace {
    file: std::fs::File,
    /// Верхний слой под указателем в начале кадра (до `show_hud`).
    pre: char,
    /// Слои HUD (известны с первого показа).
    pub layers: [Option<LayerId>; 2],
    /// `pointer_over` HUD автобоя и быстрых действий.
    pub over: [bool; 2],
    /// События панелей кадра.
    pub events: Vec<String>,
    /// Состояние вида сот кадра (вкладки «Орбита из сот», «Сотовое поле»,
    /// HUD и док из сот): сдвиг поля, `pointer_over`, прямоугольник, класс.
    pub hex: String,
}

impl Trace {
    pub fn from_env() -> Option<Self> {
        let path = std::env::var("RADIAL_DEMO_TRACE").ok()?;
        let file = std::fs::File::create(path).ok()?;
        Some(Self {
            file,
            pre: '-',
            layers: [None; 2],
            over: [false; 2],
            events: Vec::new(),
            hex: String::new(),
        })
    }

    pub fn begin(&mut self, ctx: &Context) {
        self.pre = self.top(ctx);
        self.over = [false; 2];
        self.events.clear();
        self.hex.clear();
    }

    /// Верхний слой под указателем.
    fn top(&self, ctx: &Context) -> char {
        match ctx.pointer_latest_pos().and_then(|p| ctx.layer_id_at(p)) {
            None => '-',
            Some(l) if Some(l) == self.layers[0] => 'B',
            Some(l) if Some(l) == self.layers[1] => 'Q',
            Some(_) => 'O',
        }
    }

    /// `world` — клики, тяги, колесо, WASD мира.
    pub fn end(&mut self, ctx: &Context, world: [u32; 4]) {
        let pos = ctx
            .pointer_latest_pos()
            .map_or_else(|| "-".to_owned(), |p| format!("{:.0},{:.0}", p.x, p.y));
        let line = format!(
            "pass={} t={:.3} pos={pos} over={},{} pre={} post={} wants_ptr={} wants_kb={} focus={} focused_win={} world={},{},{},{} hex=[{}] ev=[{}]\n",
            ctx.cumulative_pass_nr(),
            ctx.input(|i| i.time),
            u8::from(self.over[0]),
            u8::from(self.over[1]),
            self.pre,
            self.top(ctx),
            u8::from(ctx.egui_wants_pointer_input()),
            u8::from(ctx.egui_wants_keyboard_input()),
            u8::from(ctx.memory(|m| m.focused().is_some())),
            u8::from(ctx.input(|i| i.focused)),
            world[0],
            world[1],
            world[2],
            world[3],
            self.hex,
            self.events.join("; "),
        );
        let _ = self.file.write_all(line.as_bytes());
    }
}
