//! Демо `egui-listing`: синтетический дизассемблер на 100 000 строк.
//!
//! Что показывает: колонки/striping/sticky header, xref-стрелки, переходы
//! по двойному клику и Enter, историю (Esc / Alt+←→), Ctrl+G, `X`
//! (xrefs), `N` (rename — источник применяет), `;` (комментарий), закладки,
//! копирование в 7 форматах, Ctrl+wheel масштаб, streaming-режим
//! (добавление функций каждый кадр + прогресс), гаттер-метки (breakpoint
//! по кнопке/F2), маркеры `M` (цвет + подпись, на выделение),
//! drag-выделение диапазона строк и семантический слой `knowledge`:
//! подсказки по токенам (описание мнемоники, роль регистра, детекторы),
//! inlay-теги («prologue», «⚠ …»), раскраска мнемоник по категории,
//! токенизатор операндов.
//!
//! Запуск: `cargo run -p egui-listing --example listing-demo --features knowledge --release`

use eframe::egui;
use egui::{Color32, Id};
use egui_listing::knowledge::{HintVerbosity, Knowledge, Locale, Resolved};
use egui_listing::{
    AddrFormat, ArrowKind, Hint, JumpArrow, KeyMap, LineBuilder, LineContext, LineKind, LineMark,
    LinkTarget, ListingConfig, ListingSource, ListingState, ListingTheme, SymbolId, Token,
    TokenClass, Xref, XrefKind, listing,
};
use smol_str::SmolStr;
use std::collections::{HashMap, HashSet};

// ─── Синтетический дизассемблер ───────────────────────────────────────

const BASE: u64 = 0x1_4000_1000;
const REGS: [&str; 16] = [
    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];
const JCC: [&str; 6] = ["jz", "jnz", "jle", "jg", "jb", "jae"];
const AUTO_COMMENTS: [&str; 6] = [
    "loop counter",
    "save callee-saved",
    "frame setup",
    "check result",
    "argument #1 — pointer to the configuration block loaded at startup; see aConfigIni and the parser in sub_140001178 (long comment to exercise Shift+wheel horizontal scroll)",
    "restore stack",
];
const STRINGS: [&str; 6] = [
    "Hello, world!",
    "config.ini",
    "Ошибка открытия файла",
    "%s: %d\\n",
    "OK",
    "Access denied",
];

#[derive(Clone, Copy)]
enum K {
    Sep,
    Blank,
    Header,
    Label,
    /// `op`, регистры `a`/`b`, непосредственное `imm`, цель `target`
    /// (индекс строки для jmp/jcc, индекс функции для call, индекс строки
    /// для lea).
    Instr {
        op: u8,
        a: u8,
        b: u8,
        imm: u32,
        target: u32,
        size: u8,
        comment: u8,
    },
    Data {
        s: u8,
    },
    /// Инструкция с токеном другой гарнитуры (`Token::font_family`).
    FontMix,
    /// Строка псевдокода (`LineKind::Text`).
    Prose,
}

#[derive(Clone, Copy)]
struct L {
    addr: u64,
    kind: K,
}

struct FakeDisasm {
    lines: Vec<L>,
    /// Индексы строк-заголовков функций (возрастают).
    func_starts: Vec<u32>,
    /// Конец функции (эксклюзивно) — для стрелок.
    func_ends: Vec<u32>,
    xrefs: HashMap<u64, Vec<(u64, XrefKind)>>,
    names: HashMap<u64, String>,
    comments: HashMap<u64, String>,
    breakpoints: HashSet<u64>,
    version: u64,
    rng: u64,
    next_addr: u64,
    progress: Option<(u64, u64)>,
    /// Токенизатор операндов для строк, которые источник хранит текстом.
    kn: Knowledge,
}

impl FakeDisasm {
    fn new(functions: usize) -> Self {
        let mut s = Self {
            lines: Vec::new(),
            func_starts: Vec::new(),
            func_ends: Vec::new(),
            xrefs: HashMap::new(),
            names: HashMap::new(),
            comments: HashMap::new(),
            breakpoints: HashSet::new(),
            version: 1,
            rng: 0x9E37_79B9_7F4A_7C15,
            next_addr: BASE,
            progress: None,
            kn: Knowledge::default(),
        };
        // Строковые данные — в начале, чтобы `lea` могли на них ссылаться.
        for (i, _) in STRINGS.iter().enumerate() {
            s.lines.push(L {
                addr: s.next_addr,
                kind: K::Data { s: i as u8 },
            });
            s.next_addr += 16;
        }
        // Образцы токена другой гарнитуры и строки `LineKind::Text`.
        for kind in [K::FontMix, K::Prose] {
            s.lines.push(L {
                addr: s.next_addr,
                kind,
            });
            s.next_addr += 16;
        }
        s.lines.push(L {
            addr: s.next_addr,
            kind: K::Blank,
        });
        for _ in 0..functions {
            s.gen_function();
        }
        s
    }

    fn rand(&mut self) -> u64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn rnd(&mut self, n: u64) -> u64 {
        self.rand() % n
    }

    /// Сгенерировать одну функцию и добавить в конец.
    fn gen_function(&mut self) {
        let n_instr = 16 + self.rnd(90) as usize;
        // Пасс 1: инструкции и границы блоков.
        let mut ops: Vec<(u8, u8, u8, u32, u8)> = Vec::with_capacity(n_instr);
        let mut block_start = vec![false; n_instr];
        let mut next_block = 4 + self.rnd(10) as usize;
        for i in 0..n_instr {
            if i == next_block && i + 2 < n_instr {
                if let Some(b) = block_start.get_mut(i) {
                    *b = true;
                }
                next_block = i + 4 + self.rnd(10) as usize;
            }
            let op = if i == n_instr - 1 {
                14 // ret
            } else if i == 0 {
                3 // push rbp
            } else {
                // Без `ret` (14) внутри тела — только финальный.
                let r = self.rnd(15) as u8;
                if r == 14 { 15 } else { r }
            };
            let a = self.rnd(16) as u8;
            let b = self.rnd(16) as u8;
            let imm = self.rnd(0x100) as u32 * 8;
            let size = match op {
                3 | 4 | 14 | 15 => 1,
                5 | 7 => 3,
                10 | 11 => 5,
                12 => 6,
                13 => 7,
                2 => 4,
                _ => 1 + self.rnd(6) as u8,
            };
            ops.push((op, a, b, imm, size));
        }
        // Пасс 2: индексы строк. Заголовок + по одной метке на блок.
        let header_idx = self.lines.len() as u32;
        let mut line_of_instr = Vec::with_capacity(n_instr);
        let mut idx = header_idx + 1;
        for &bs in &block_start {
            if bs {
                idx += 1;
            }
            line_of_instr.push(idx);
            idx += 1;
        }
        let label_lines: Vec<u32> = block_start
            .iter()
            .enumerate()
            .filter(|&(_, &b)| b)
            .map(|(i, _)| line_of_instr[i] - 1)
            .collect();
        // Пасс 3: адреса и выкладка.
        let func_addr = self.next_addr;
        let func_idx = self.func_starts.len();
        self.func_starts.push(header_idx);
        self.lines.push(L {
            addr: func_addr,
            kind: K::Header,
        });
        let mut addr = func_addr;
        // Xref-ы на метки — после выкладки: forward-jump ссылается на
        // строку, которой ещё нет.
        let mut jump_xrefs: Vec<(u32, u64)> = Vec::new();
        for (i, &(op, a, b, imm, size)) in ops.iter().enumerate() {
            if block_start[i] {
                self.lines.push(L {
                    addr,
                    kind: K::Label,
                });
            }
            let target = match op {
                11 | 12 if !label_lines.is_empty() => {
                    let k = self.rnd(label_lines.len() as u64) as usize;
                    label_lines[k]
                }
                10 => {
                    // Вызов: чаще — ранние функции (реалистичные xref-скопления).
                    if func_idx == 0 {
                        0
                    } else {
                        self.rnd(func_idx as u64 + 1) as u32
                    }
                }
                13 => self.rnd(STRINGS.len() as u64) as u32,
                _ => 0,
            };
            let comment = if self.rnd(8) == 0 {
                1 + self.rnd(AUTO_COMMENTS.len() as u64) as u8
            } else {
                0
            };
            self.lines.push(L {
                addr,
                kind: K::Instr {
                    op,
                    a,
                    b,
                    imm,
                    target,
                    size,
                    comment,
                },
            });
            // Xrefs: call → функция, jmp/jcc → метка, lea → строка.
            match op {
                10 => {
                    let t = self.lines[self.func_starts[target as usize] as usize].addr;
                    self.xrefs
                        .entry(t)
                        .or_default()
                        .push((addr, XrefKind::Call));
                }
                11 | 12 if !label_lines.is_empty() => {
                    jump_xrefs.push((target, addr));
                }
                13 => {
                    let t = self.lines[target as usize].addr;
                    self.xrefs
                        .entry(t)
                        .or_default()
                        .push((addr, XrefKind::Offset));
                }
                _ => {}
            }
            addr += size as u64;
        }
        self.func_ends.push(self.lines.len() as u32);
        for (target, from) in jump_xrefs {
            let t = self.lines[target as usize].addr;
            self.xrefs
                .entry(t)
                .or_default()
                .push((from, XrefKind::Jump));
        }
        self.lines.push(L { addr, kind: K::Sep });
        self.lines.push(L {
            addr,
            kind: K::Blank,
        });
        self.next_addr = addr + 16;
        // Метки могли получить адрес после строки-цели: адрес метки = адрес
        // первой инструкции блока — уже так, т.к. push идёт до инструкции.
        self.version += 1;
    }

    fn func_of_line(&self, line: usize) -> Option<usize> {
        let i = self.func_starts.partition_point(|&s| s as usize <= line);
        let f = i.checked_sub(1)?;
        (line < self.func_ends[f] as usize).then_some(f)
    }

    fn func_name(&self, addr: u64) -> String {
        self.names
            .get(&addr)
            .cloned()
            .unwrap_or_else(|| format!("sub_{addr:X}"))
    }

    fn label_name(&self, addr: u64) -> String {
        self.names
            .get(&addr)
            .cloned()
            .unwrap_or_else(|| format!("loc_{addr:X}"))
    }

    fn string_name(&self, idx: usize) -> String {
        let addr = self.lines[idx].addr;
        self.names
            .get(&addr)
            .cloned()
            .unwrap_or_else(|| format!("aStr{idx}"))
    }
}

impl ListingSource for FakeDisasm {
    fn line_count(&self) -> usize {
        self.lines.len()
    }

    fn build_line(&self, i: usize, out: &mut LineBuilder<'_>) {
        let l = self.lines[i];
        match l.kind {
            K::Sep => {
                out.kind(LineKind::Separator);
            }
            K::Blank => {
                out.kind(LineKind::Blank);
            }
            K::FontMix => {
                out.kind(LineKind::Instruction)
                    .address(l.addr)
                    .segment(".text")
                    .mnemonic("mov")
                    .register("rax")
                    .punct(", ")
                    .token(
                        Token::new("proportional «имя»", TokenClass::Plain)
                            .with_font_family(egui::FontFamily::Proportional),
                    )
                    .punct(", ")
                    .immediate("1Fh")
                    .comment("токен другой гарнитуры сдвигает комментарий строки");
            }
            K::Prose => {
                out.kind(LineKind::Text)
                    .address(l.addr)
                    .segment(".text")
                    .keyword("if")
                    .punct(" (")
                    .plain("cfg")
                    .punct(" == ")
                    .immediate("NULL")
                    .punct(") ")
                    .keyword("return")
                    .punct(" ")
                    .immediate("-1")
                    .punct(";")
                    .comment("псевдокод: токены подряд, без колонки мнемоники");
            }
            K::Header => {
                out.kind(LineKind::FunctionHeader)
                    .address(l.addr)
                    .segment(".text")
                    .block_start()
                    .label(&self.func_name(l.addr), SymbolId(l.addr))
                    .keyword(" proc near");
                if let Some(c) = self.comments.get(&l.addr) {
                    if !c.is_empty() {
                        out.comment(c);
                    }
                } else if let Some(x) = self.xrefs.get(&l.addr) {
                    out.comment(&format!("CODE XREF: {} calls", x.len()));
                }
            }
            K::Label => {
                out.kind(LineKind::BlockLabel)
                    .address(l.addr)
                    .segment(".text")
                    .block_start()
                    .block_label(&self.label_name(l.addr), SymbolId(l.addr))
                    .punct(":");
            }
            K::Data { s } => {
                let text = STRINGS[s as usize];
                // IDA-порядок: `aStr0 db "…", 0` — имя первым, поэтому без
                // отдельной мнемоники (она встала бы в колонку 0).
                out.kind(LineKind::Data)
                    .address(l.addr)
                    .segment(".rdata")
                    .bytes(text.as_bytes())
                    .block_start()
                    .label(&self.string_name(i), SymbolId(l.addr))
                    .punct(" ")
                    .keyword("db ")
                    .string_ref(&format!("\"{text}\""), l.addr)
                    .punct(", ")
                    .immediate("0");
            }
            K::Instr {
                op,
                a,
                b,
                imm,
                target,
                size,
                comment,
            } => {
                out.kind(LineKind::Instruction)
                    .address(l.addr)
                    .segment(".text");
                // Байты — детерминированно от адреса.
                let mut bytes = [0u8; 8];
                let mut x = l.addr.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                for bt in bytes.iter_mut().take(size as usize) {
                    x ^= x >> 13;
                    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
                    *bt = (x >> 56) as u8;
                }
                out.bytes(&bytes[..size as usize]);
                let ra = REGS[a as usize];
                let rb = REGS[b as usize];
                match op {
                    0 => {
                        out.mnemonic("mov").register(ra).punct(", ").register(rb);
                    }
                    1 => {
                        out.mnemonic("mov")
                            .register(ra)
                            .punct(", ")
                            .immediate(&format!("{imm:X}h"));
                    }
                    2 => {
                        // Как если бы декодер отдал строку операндов: токены
                        // расставляет `Knowledge::operands`.
                        out.mnemonic("mov");
                        let text = format!("{ra}, qword ptr [{rb}+{:X}h]", imm % 0x80);
                        self.kn.operands(out, &text, |_| Resolved::Plain);
                    }
                    3 => {
                        out.mnemonic("push")
                            .register(if a == 0 { "rbp" } else { ra });
                    }
                    4 => {
                        out.mnemonic("pop").register(ra);
                    }
                    5 => {
                        out.mnemonic("xor").register(ra).punct(", ").register(ra);
                    }
                    6 => {
                        out.mnemonic("cmp")
                            .register(ra)
                            .punct(", ")
                            .immediate(&format!("{}", imm % 64));
                    }
                    7 => {
                        out.mnemonic("test").register(ra).punct(", ").register(rb);
                    }
                    8 => {
                        out.mnemonic("add")
                            .register(ra)
                            .punct(", ")
                            .immediate(&format!("{:X}h", imm % 0x100));
                    }
                    9 => {
                        out.mnemonic("sub")
                            .register(ra)
                            .punct(", ")
                            .immediate(&format!("{:X}h", imm % 0x100));
                    }
                    10 => {
                        let f = self.func_starts[target as usize] as usize;
                        let t = self.lines[f].addr;
                        out.mnemonic("call")
                            .symbol_ref(&self.func_name(t), SymbolId(t), Some(t));
                    }
                    11 | 12 => {
                        let t = self.lines[target as usize].addr;
                        let m = if op == 11 {
                            "jmp"
                        } else {
                            JCC[(imm as usize / 8) % JCC.len()]
                        };
                        out.mnemonic(m).keyword("short ").label_ref(
                            &self.label_name(t),
                            SymbolId(t),
                            t,
                        );
                    }
                    13 => {
                        let t = self.lines[target as usize].addr;
                        out.mnemonic("lea")
                            .register(ra)
                            .punct(", ")
                            .string_ref(&self.string_name(target as usize), t);
                    }
                    14 => {
                        out.mnemonic("ret");
                    }
                    _ => {
                        out.mnemonic("nop");
                    }
                }
                if let Some(c) = self.comments.get(&l.addr) {
                    if !c.is_empty() {
                        out.comment(c);
                    }
                } else if comment > 0 {
                    out.comment(AUTO_COMMENTS[(comment - 1) as usize]);
                }
            }
        }
    }

    fn find_by_address(&self, addr: u64) -> Option<usize> {
        let i = self.lines.partition_point(|l| l.addr < addr);
        // Предпочитаем строку с точным адресом (метка/заголовок — первая
        // из совпадающих), иначе — инструкцию, содержащую адрес.
        if i < self.lines.len() && self.lines[i].addr == addr {
            return Some(i);
        }
        let prev = i.checked_sub(1)?;
        matches!(self.lines[prev].kind, K::Instr { .. } | K::Data { .. }).then_some(prev)
    }

    fn version(&self) -> u64 {
        self.version
    }

    fn resolve_symbol(&self, name: &str) -> Option<u64> {
        if let Some((&a, _)) = self.names.iter().find(|(_, n)| n.as_str() == name) {
            return Some(a);
        }
        if let Some(h) = name
            .strip_prefix("sub_")
            .or_else(|| name.strip_prefix("loc_"))
        {
            return u64::from_str_radix(h, 16).ok();
        }
        if let Some(n) = name.strip_prefix("aStr") {
            let idx: usize = n.parse().ok()?;
            return self.lines.get(idx).map(|l| l.addr);
        }
        None
    }

    fn xrefs_to(&self, addr: u64, out: &mut Vec<Xref>) {
        if let Some(v) = self.xrefs.get(&addr) {
            for &(from, kind) in v {
                let label = match self
                    .find_by_address(from)
                    .and_then(|l| self.func_of_line(l))
                {
                    Some(f) => {
                        let fa = self.lines[self.func_starts[f] as usize].addr;
                        SmolStr::new(format!("{}+{:X}", self.func_name(fa), from - fa))
                    }
                    None => SmolStr::new(format!("{from:X}")),
                };
                out.push(Xref {
                    addr: from,
                    kind,
                    label,
                });
            }
        }
    }

    fn line_arrows(&self, window: &egui_listing::VisibleLines, out: &mut Vec<JumpArrow>) {
        let visible = window.lines.clone();
        // Функции, пересекающие видимый диапазон.
        let first_f = self.func_of_line(visible.start).unwrap_or_else(|| {
            self.func_starts
                .partition_point(|&s| (s as usize) < visible.start)
        });
        for f in first_f..self.func_starts.len() {
            let (s, e) = (self.func_starts[f] as usize, self.func_ends[f] as usize);
            if s >= visible.end {
                break;
            }
            for (i, l) in self.lines[s..e].iter().enumerate() {
                if let K::Instr {
                    op: op @ (11 | 12),
                    target,
                    ..
                } = l.kind
                {
                    let from = s + i;
                    let to = target as usize;
                    if visible.contains(&from) || visible.contains(&to) {
                        let mn = if op == 11 { "jmp" } else { "jz" };
                        let kind: ArrowKind =
                            Knowledge::arrow_kind(mn, self.lines[from].addr, self.lines[to].addr);
                        out.push(JumpArrow {
                            from_line: from,
                            to_line: to,
                            kind,
                        });
                    }
                }
            }
        }
    }

    fn function_header_line(&self, line: usize) -> Option<usize> {
        self.func_of_line(line)
            .map(|f| self.func_starts[f] as usize)
    }

    fn analysis_progress(&self) -> Option<(u64, u64)> {
        self.progress
    }

    fn hint(&self, ctx: &LineContext<'_>, out: &mut Hint) -> bool {
        let Some(t) = ctx.token else {
            return false;
        };
        match (t.class, t.link) {
            (TokenClass::String, Some(LinkTarget::StringLit(a))) => {
                if let Some(i) = self.find_by_address(a)
                    && let K::Data { s } = self.lines[i].kind
                {
                    out.title(format!("\"{}\"", STRINGS[s as usize]));
                    out.dim(format!("строка @ 0x{a:X}"));
                    return true;
                }
                false
            }
            (TokenClass::Symbol, Some(LinkTarget::Address(a))) => {
                out.title(self.func_name(a));
                out.dim(format!(
                    "{} xref(s)  ·  0x{a:X}",
                    self.xrefs.get(&a).map_or(0, Vec::len)
                ));
                true
            }
            _ => false,
        }
    }

    fn line_mark(&self, i: usize) -> Option<LineMark> {
        let l = self.lines.get(i)?;
        (matches!(l.kind, K::Instr { .. }) && self.breakpoints.contains(&l.addr)).then_some(
            LineMark {
                color: Color32::from_rgb(220, 90, 90),
                glyph: None,
            },
        )
    }
}

// ─── Приложение ───────────────────────────────────────────────────────

/// Выбранная тема — пак из `Theme/` через `egui-theme-kit`. Замена
/// внутренним `dark()/light()/ida()`: workspace-темы применяются и к
/// хрому окна, и к листингу.
///
/// `ida()`-раскраска токенов осталась в крейте (`ListingTheme::ida()`) —
/// это цвета для контрастного бело-серого окна; в паках она смысла не
/// имеет, поэтому в UI-переключателе демо её нет.
#[derive(Copy, Clone, PartialEq, Eq)]
struct ThemeChoice {
    pack: &'static egui_theme_kit::ThemePack,
}

impl ThemeChoice {
    fn name(self) -> &'static str {
        self.pack.name
    }

    /// Применить пак к `ctx` (визуалы окна) и построить тему листинга.
    fn apply(self, ctx: &egui::Context) -> ListingTheme {
        self.pack.apply(ctx);
        egui_theme_kit::widgets::listing_theme(&self.pack.palette)
    }

    /// Все доступные варианты — набор паков из kit.
    fn all() -> Vec<Self> {
        egui_theme_kit::packs()
            .iter()
            .map(|pack| Self { pack: *pack })
            .collect()
    }

    fn default_choice() -> Self {
        Self {
            pack: egui_theme_kit::default_pack(),
        }
    }
}

struct App {
    src: FakeDisasm,
    cfg: ListingConfig,
    theme: ListingTheme,
    theme_choice: ThemeChoice,
    /// Пак нужно применить к `ctx` при следующем `ui()` (`ctx` в
    /// `App::new` ещё не доступен).
    theme_pending: bool,
    keymap: KeyMap,
    state: ListingState,
    streaming: bool,
    stream_target: usize,
    last_event: String,
    frame_times: std::collections::VecDeque<f32>,
}

impl App {
    fn new() -> Self {
        // ≈ 100k строк: ~1500 функций × ~65 строк.
        let src = FakeDisasm::new(1500);
        let mut state = ListingState::new();
        state.scroll_to_line(8);
        // Предустановленные маркеры/закладка — чтобы было видно сразу.
        let first_fn = src.lines[src.func_starts[0] as usize].addr;
        state.marks.set(
            first_fn,
            egui_listing::Mark {
                color: egui_listing::MARK_PALETTE[3].1,
                label: SmolStr::new("entry"),
            },
        );
        for k in 6..9 {
            let a = src.lines[src.func_starts[0] as usize + k].addr;
            state.marks.set(
                a,
                egui_listing::Mark {
                    color: egui_listing::MARK_PALETTE[1].1,
                    label: SmolStr::new(if k == 6 { "hot loop" } else { "" }),
                },
            );
        }
        let bm = src.lines[src.func_starts[1] as usize].addr;
        state.bookmarks.toggle(bm, "second function");
        Self {
            src,
            cfg: ListingConfig {
                addr_format: AddrFormat::Compact,
                editable: true,
                knowledge: Some(Knowledge {
                    locale: Locale::Ru,
                    verbosity: HintVerbosity::Standard,
                    ..Knowledge::default()
                }),
                ..Default::default()
            },
            theme: egui_theme_kit::widgets::listing_theme(&egui_theme_kit::default_pack().palette),
            theme_choice: ThemeChoice::default_choice(),
            theme_pending: true,
            keymap: KeyMap::default(),
            state,
            streaming: false,
            stream_target: 0,
            last_event: String::new(),
            frame_times: std::collections::VecDeque::with_capacity(120),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Первый кадр: пак ещё не применён к `ctx` (в `App::new` его нет).
        if self.theme_pending {
            self.theme = self.theme_choice.apply(ui.ctx());
            self.theme_pending = false;
        }
        let dt = ui.input(|i| i.unstable_dt);
        self.frame_times.push_back(dt);
        while self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        let avg = self.frame_times.iter().sum::<f32>() / self.frame_times.len().max(1) as f32;
        let fps = if avg > 0.0 { 1.0 / avg } else { 0.0 };

        // Streaming: одна функция за кадр, пока не достигнута цель.
        if self.streaming {
            // Данные создаются здесь, на UI-потоке: следующая порция
            // требует ровно следующего кадра, неподвижный пример — нет.
            ui.ctx().request_repaint();
            if self.src.func_starts.len() < self.stream_target {
                self.src.gen_function();
                self.src.progress =
                    Some((self.src.func_starts.len() as u64, self.stream_target as u64));
            } else {
                self.streaming = false;
                self.src.progress = None;
            }
        }

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    if fps > 55.0 {
                        Color32::LIGHT_GREEN
                    } else if fps > 30.0 {
                        Color32::YELLOW
                    } else {
                        Color32::LIGHT_RED
                    },
                    format!("{fps:.0} FPS"),
                );
                ui.separator();
                ui.label(format!(
                    "строк: {}  функций: {}",
                    self.src.line_count(),
                    self.src.func_starts.len()
                ));
                ui.separator();
                if let Some(a) = self.state.cursor_address() {
                    ui.monospace(format!("0x{a:X}"));
                }
                ui.separator();
                let mut pick: Option<ThemeChoice> = None;
                egui::ComboBox::from_id_salt("theme")
                    .selected_text(self.theme_choice.name())
                    .show_ui(ui, |ui| {
                        for choice in ThemeChoice::all() {
                            if ui
                                .selectable_label(self.theme_choice == choice, choice.name())
                                .clicked()
                            {
                                pick = Some(choice);
                            }
                        }
                    });
                if let Some(c) = pick {
                    self.theme_choice = c;
                    self.theme = c.apply(ui.ctx());
                }
                egui::ComboBox::from_id_salt("addr")
                    .selected_text(match self.cfg.addr_format {
                        AddrFormat::Compact => "0x…",
                        AddrFormat::SegOffset { hex_digits: 16 } => ".text:…16",
                        AddrFormat::SegOffset { hex_digits: 8 } => ".text:…8",
                        AddrFormat::SegOffset { .. } => ".text:…",
                        AddrFormat::Suffix => "…h",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.cfg.addr_format, AddrFormat::Compact, "0x…");
                        ui.selectable_value(
                            &mut self.cfg.addr_format,
                            AddrFormat::seg_offset(),
                            ".text:… (16 hex)",
                        );
                        ui.selectable_value(
                            &mut self.cfg.addr_format,
                            AddrFormat::seg_offset_bits(32),
                            ".text:… (8 hex)",
                        );
                        ui.selectable_value(&mut self.cfg.addr_format, AddrFormat::Suffix, "…h");
                    });
                let mut show_addr = !self.state.hide_addr;
                if ui.checkbox(&mut show_addr, "адрес").changed() {
                    self.state.hide_addr = !show_addr;
                }
                let mut show_bytes = !self.state.hide_bytes;
                if ui.checkbox(&mut show_bytes, "байты").changed() {
                    self.state.hide_bytes = !show_bytes;
                }
                ui.checkbox(&mut self.cfg.block_striping, "striping");
                ui.checkbox(&mut self.cfg.sticky_header, "sticky");
                ui.checkbox(&mut self.cfg.wrap_comments, "wrap ;");
                ui.separator();
                let mut kn_on = self.cfg.knowledge.is_some();
                if ui.checkbox(&mut kn_on, "knowledge").changed() {
                    self.cfg.knowledge = kn_on.then(|| Knowledge {
                        locale: Locale::Ru,
                        ..Knowledge::default()
                    });
                }
                if let Some(kn) = self.cfg.knowledge.as_mut() {
                    let mut ru = kn.locale == Locale::Ru;
                    if ui.checkbox(&mut ru, "RU").changed() {
                        kn.locale = if ru { Locale::Ru } else { Locale::En };
                    }
                    egui::ComboBox::from_id_salt("verb")
                        .selected_text(format!("{:?}", kn.verbosity))
                        .show_ui(ui, |ui| {
                            for v in [
                                HintVerbosity::Compact,
                                HintVerbosity::Standard,
                                HintVerbosity::Educational,
                            ] {
                                ui.selectable_value(&mut kn.verbosity, v, format!("{v:?}"));
                            }
                        });
                }
                ui.checkbox(&mut self.cfg.line_tags, "теги");
                ui.checkbox(&mut self.cfg.tooltips, "подсказки");
                ui.separator();
                if ui.button("Goto… (Ctrl+G)").clicked() {
                    self.state.open_goto();
                }
                if ui.button("Breakpoint (F2)").clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::F2))
                {
                    if let Some(a) = self.state.cursor_address() {
                        if !self.src.breakpoints.remove(&a) {
                            self.src.breakpoints.insert(a);
                        }
                    }
                }
                ui.separator();
                if ui
                    .checkbox(&mut self.streaming, "streaming +1 функция/кадр")
                    .changed()
                    && self.streaming
                {
                    self.stream_target = self.src.func_starts.len() + 600;
                    ui.ctx().request_repaint();
                }
                ui.checkbox(&mut self.cfg.auto_scroll_on_append, "follow tail");
            });
            if !self.last_event.is_empty() {
                ui.colored_label(Color32::GOLD, &self.last_event);
            }
        });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let ev = listing(
                    ui,
                    Id::unique("listing"),
                    &self.src,
                    &self.cfg,
                    &self.theme,
                    &self.keymap,
                    &mut self.state,
                );
                if let Some(c) = ev.comment_edited {
                    if let Some(a) = c.address {
                        self.src.comments.insert(a, c.text.clone());
                    }
                    self.last_event = format!("comment @ {:?}: {:?}", c.address, c.text);
                }
                if let Some(r) = ev.symbol_renamed {
                    self.src.names.insert(r.symbol.0, r.new.clone());
                    self.last_event = format!("rename {} to {}", r.old, r.new);
                }
                if let Some(a) = ev.navigated {
                    self.last_event = format!("navigated to 0x{a:X}");
                }
                if let Some(t) = ev.follow_failed {
                    self.last_event = format!("follow failed: {t:?}");
                }
                if let Some(f) = ev.copied {
                    self.last_event = format!("copied as {f:?}");
                }
                for c in ev.bookmark_changes {
                    self.last_event = match c.entry {
                        Some(e) => format!("bookmark 0x{:X}, slot {:?}", c.addr, e.slot),
                        None => format!("bookmark 0x{:X} removed", c.addr),
                    };
                }
                if let Some(m) = ev.mark_changed {
                    self.last_event = match m.mark {
                        Some(mk) => format!(
                            "mark {} строк: «{}» {:?}",
                            m.addresses.len(),
                            mk.label,
                            mk.color
                        ),
                        None => format!("mark снят с {} строк", m.addresses.len()),
                    };
                }
                if ev.find_requested {
                    self.last_event = "find requested (Ctrl+F) — панель поиска приложения".into();
                }
            });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui-listing demo",
        opts,
        Box::new(|cc| {
            install_system_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

fn install_system_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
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
