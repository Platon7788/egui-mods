//! Семантический слой поверх листинга — интеграция headless-крейта
//! [`disasm_knowledge`] (фича `knowledge`).
//!
//! Что даёт:
//!
//! - **подсказки** ([`Knowledge::hint`]): описание мнемоники и её
//!   anti-RE «gotcha», роль регистра под ABI, расшифровка адресного
//!   операнда (`[rsp+28h]` → «shadow space»), направление и дельта
//!   перехода, сработавшие детекторы (идиома, граница функции, паттерн
//!   компилятора, anti-disasm);
//! - **inlay-теги** ([`Knowledge::tag`]): короткая подпись у правого края
//!   строки — «prologue», «PEB access», «⚠ opaque predicate»;
//! - **токенизатор операндов** ([`Knowledge::operands`]): из строки
//!   `"qword ptr [rsp+28h], rax"` — классифицированные токены для
//!   [`LineBuilder`], имена символов — через ваш резолвер;
//! - **раскраска по категории** ([`Knowledge::mnemonic_color`]) и
//!   **вид стрелки** ([`Knowledge::arrow_kind`]).
//!
//! Виджет применяет всё это сам, если задан `ListingConfig::knowledge`;
//! хуки источника (`line_tag`/`hint`) приоритетнее и дополняются.

use crate::builder::LineBuilder;
use crate::theme::ListingTheme;
use crate::types::{ArrowKind, Hint, LineContext, LineTag, SymbolId, TagKind, TokenClass};
use disasm_knowledge::mnemonic::Category;
use disasm_knowledge::{abi, antidisasm, boundary, branch, compiler, idiom, mnemonic, operand};
use egui::Color32;
use smol_str::SmolStr;

pub use disasm_knowledge::abi::Abi;
pub use disasm_knowledge::{HintVerbosity, Locale};

/// Настройки семантического слоя. Сравнимы (`PartialEq`): виджет по
/// смене настроек (язык, ABI, подробность) пересчитывает теги и
/// подсказки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Knowledge {
    pub locale: Locale,
    /// Подробность подсказок (теги всегда `Compact`).
    pub verbosity: HintVerbosity,
    /// ABI для ролей регистров и паттернов компилятора.
    pub abi: Abi,
    /// В подсказках показывать «gotcha» мнемоники (anti-RE предупреждения).
    pub gotchas: bool,
}

impl Default for Knowledge {
    fn default() -> Self {
        Self {
            locale: Locale::En,
            verbosity: HintVerbosity::Standard,
            abi: Abi::Win64,
            gotchas: true,
        }
    }
}

/// Результат резолвера идентификатора в [`Knowledge::operands`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// Функция/глобал — `symbol_ref`.
    Symbol { id: SymbolId, addr: Option<u64> },
    /// Метка базового блока — `label_ref`.
    Label { id: SymbolId, addr: u64 },
    /// Строковый литерал — `string_ref`.
    StringLit(u64),
    /// Просто адрес — `address_ref`.
    Address(u64),
    /// Неизвестно — обычный текст.
    Plain,
}

/// `(мнемоника, операнды)` строки как `String`-пара для детекторов.
fn instr(line: &crate::types::Line, buf: &mut String) -> (String, String) {
    line.operands_text(buf);
    (line.mnemonic_str().to_owned(), std::mem::take(buf))
}

impl Knowledge {
    /// Подсказка по контексту. Возвращает `true`, если что-то добавлено.
    pub fn hint(&self, ctx: &LineContext<'_>, out: &mut Hint) -> bool {
        let before = out.lines.len();
        let mut buf = String::new();
        let (mn, ops) = instr(ctx.line, &mut buf);
        let prev = ctx.prev.map(|l| instr(l, &mut buf));
        let next = ctx.next.map(|l| instr(l, &mut buf));
        let prev_r = prev.as_ref().map(|(m, o)| (m.as_str(), o.as_str()));
        let next_r = next.as_ref().map(|(m, o)| (m.as_str(), o.as_str()));
        let cur_r = (mn.as_str(), ops.as_str());

        // Мнемоника: описание + категория.
        let info = mnemonic::lookup(&mn);
        if !mn.is_empty() {
            match info {
                Some(i) => {
                    out.title(format!(
                        "{mn}  ·  {}",
                        category_name(i.category, self.locale)
                    ));
                    out.text(i.description_for(self.locale, self.verbosity));
                }
                None => {
                    out.title(mn.clone());
                }
            }
        }

        // Токен под курсором: регистр / непосредственное / память.
        if let Some(t) = ctx.token {
            match t.class {
                TokenClass::Register => {
                    let role = abi::role(&t.text, self.abi);
                    if role != abi::RegisterRole::GeneralPurpose
                        && let Some(d) = abi::role_description(role, &t.text, self.locale)
                    {
                        out.dim(d);
                    }
                }
                TokenClass::Immediate => {
                    if let operand::OperandKind::Immediate { value, .. } = operand::parse(&t.text) {
                        out.dim(format!("= {value}  (0x{:X})", value.unsigned_abs()));
                    }
                }
                _ => {}
            }
            // Адресный операнд, содержащий токен.
            if let Some(op) = operand_containing(&ops, &t.text)
                && let operand::OperandKind::Memory(mem) = operand::parse(op)
            {
                out.dim(operand::explain_memory(&mem, self.abi, self.locale));
            }
            // Переход: направление и дельта.
            if let (Some(addr), Some(crate::types::LinkTarget::Address(target))) =
                (ctx.line.address, t.link)
                && is_flow(&mn)
            {
                out.dim(
                    branch::classify(addr, target).description_for(self.locale, self.verbosity),
                );
            }
        }

        // Детекторы по окну prev/cur/next.
        if let Some(x) = antidisasm::detect(&antidisasm::AntiDisasmContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
        }) {
            out.warning(x.description_for(self.locale, self.verbosity));
        }
        if let Some(x) = compiler::detect(&compiler::CompilerContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
            abi: self.abi,
        }) {
            out.text(x.description_for(self.locale, self.verbosity));
        }
        if let Some(x) = boundary::detect(&boundary::BoundaryContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
        }) {
            out.text(x.description_for(self.locale, self.verbosity));
        }
        if let Some(x) = idiom::detect(&idiom::InstructionContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
        }) {
            out.text(x.description_for(self.locale, self.verbosity));
        }
        if self.gotchas
            && let Some(i) = info
            && let Some(g) = i.gotcha_for(self.locale, self.verbosity)
        {
            out.warning(g);
        }
        out.lines.len() > before
    }

    /// Inlay-тег строки: самое важное из детекторов, коротко
    /// (`Compact`). Приоритет: anti-disasm → компилятор → граница → идиома.
    #[must_use]
    pub fn tag(&self, ctx: &LineContext<'_>) -> Option<LineTag> {
        ctx.line.mnemonic.as_ref()?;
        let mut buf = String::new();
        let (mn, ops) = instr(ctx.line, &mut buf);
        let prev = ctx.prev.map(|l| instr(l, &mut buf));
        let next = ctx.next.map(|l| instr(l, &mut buf));
        let prev_r = prev.as_ref().map(|(m, o)| (m.as_str(), o.as_str()));
        let next_r = next.as_ref().map(|(m, o)| (m.as_str(), o.as_str()));
        let cur_r = (mn.as_str(), ops.as_str());
        let v = HintVerbosity::Compact;
        if let Some(x) = antidisasm::detect(&antidisasm::AntiDisasmContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
        }) {
            return Some(LineTag {
                text: SmolStr::new(format!("⚠ {}", x.description_for(self.locale, v))),
                kind: TagKind::Warning,
            });
        }
        if let Some(x) = compiler::detect(&compiler::CompilerContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
            abi: self.abi,
        }) {
            return Some(LineTag {
                text: SmolStr::new(x.description_for(self.locale, v)),
                kind: TagKind::Info,
            });
        }
        if let Some(x) = boundary::detect(&boundary::BoundaryContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
        }) {
            return Some(LineTag {
                text: SmolStr::new(x.description_for(self.locale, v)),
                kind: TagKind::Boundary,
            });
        }
        if let Some(x) = idiom::detect(&idiom::InstructionContext {
            prev: prev_r,
            current: cur_r,
            next: next_r,
        }) {
            return Some(LineTag {
                text: SmolStr::new(x.description_for(self.locale, v)),
                kind: TagKind::Info,
            });
        }
        None
    }

    /// Цвет мнемоники по категории: передача управления —
    /// `theme.mnemonic_flow`, остальное — `None` (цвет класса).
    #[must_use]
    pub fn mnemonic_color(&self, mnemonic: &str, theme: &ListingTheme) -> Option<Color32> {
        match mnemonic::lookup(mnemonic).map(|i| i.category) {
            Some(Category::ControlFlow) => Some(theme.mnemonic_flow),
            _ => None,
        }
    }

    /// Вид стрелки по мнемонике и направлению.
    #[must_use]
    pub fn arrow_kind(mnemonic: &str, from: u64, to: u64) -> ArrowKind {
        if to <= from {
            return ArrowKind::Loop;
        }
        if mnemonic.eq_ignore_ascii_case("jmp") {
            ArrowKind::Direct
        } else {
            ArrowKind::Conditional
        }
    }

    /// Разобрать строку операндов в токены `LineBuilder`. Регистры,
    /// числа, ключевые слова (`qword ptr`, `short`) и пунктуация
    /// классифицируются лексически; прочие идентификаторы — через
    /// `resolve` (символ / метка / строка / адрес / просто текст).
    pub fn operands(
        &self,
        b: &mut LineBuilder<'_>,
        text: &str,
        mut resolve: impl FnMut(&str) -> Resolved,
    ) {
        let mut chars = text.char_indices().peekable();
        let mut run_start: Option<usize> = None;
        let mut punct_start: Option<usize> = None;
        let flush_punct = |b: &mut LineBuilder<'_>, s: &str| {
            if !s.is_empty() {
                b.punct(s);
            }
        };
        let mut emit_word = |b: &mut LineBuilder<'_>, w: &str| {
            if is_register(w) {
                b.register(w);
            } else if is_number(w) {
                b.immediate(w);
            } else if is_keyword(w) {
                b.keyword(w);
            } else {
                match resolve(w) {
                    Resolved::Symbol { id, addr } => {
                        b.symbol_ref(w, id, addr);
                    }
                    Resolved::Label { id, addr } => {
                        b.label_ref(w, id, addr);
                    }
                    Resolved::StringLit(a) => {
                        b.string_ref(w, a);
                    }
                    Resolved::Address(a) => {
                        b.address_ref(w, a);
                    }
                    Resolved::Plain => {
                        b.plain(w);
                    }
                }
            }
        };
        while let Some((i, c)) = chars.next() {
            let is_word = c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '@' | '?');
            if is_word {
                if let Some(ps) = punct_start.take() {
                    flush_punct(b, &text[ps..i]);
                }
                if run_start.is_none() {
                    run_start = Some(i);
                }
                // Последний символ строки — закрыть слово.
                if chars.peek().is_none() {
                    emit_word(b, &text[run_start.take().unwrap_or(i)..]);
                }
            } else {
                if let Some(rs) = run_start.take() {
                    emit_word(b, &text[rs..i]);
                }
                if punct_start.is_none() {
                    punct_start = Some(i);
                }
                if chars.peek().is_none() {
                    flush_punct(b, &text[punct_start.take().unwrap_or(i)..]);
                }
            }
        }
    }
}

/// Операнд верхнего уровня (по запятым вне скобок), содержащий `needle`.
fn operand_containing<'a>(ops: &'a str, needle: &str) -> Option<&'a str> {
    let mut depth = 0i32;
    let mut start = 0usize;
    let mut parts: smallvec::SmallVec<[&str; 4]> = smallvec::SmallVec::new();
    for (i, c) in ops.char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&ops[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&ops[start..]);
    parts
        .into_iter()
        .map(str::trim)
        .find(|p| p.contains('[') && p.contains(needle))
}

fn is_flow(mn: &str) -> bool {
    let m = mn.to_ascii_lowercase();
    m.starts_with('j') || m == "call" || m.starts_with("loop")
}

fn is_register(w: &str) -> bool {
    if abi::is_canonical_x86_register(w) {
        return true;
    }
    let l = w.to_ascii_lowercase();
    matches!(l.as_str(), "cs" | "ds" | "es" | "fs" | "gs" | "ss")
        || ((l.starts_with("xmm") || l.starts_with("ymm") || l.starts_with("zmm"))
            && l[3..].chars().all(|c| c.is_ascii_digit()))
        || (l.starts_with("st") && l.len() <= 4 && l[2..].chars().all(|c| c.is_ascii_digit()))
        || (l.starts_with('k') && l.len() == 2 && l[1..].chars().all(|c| c.is_ascii_digit()))
}

fn is_number(w: &str) -> bool {
    let l = w.to_ascii_lowercase();
    if let Some(h) = l.strip_prefix("0x") {
        return !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit());
    }
    if let Some(h) = l.strip_suffix('h') {
        return !h.is_empty()
            && h.chars().all(|c| c.is_ascii_hexdigit())
            && h.starts_with(|c: char| c.is_ascii_digit());
    }
    !l.is_empty() && l.chars().all(|c| c.is_ascii_digit())
}

fn is_keyword(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "byte"
            | "word"
            | "dword"
            | "qword"
            | "tbyte"
            | "xmmword"
            | "ymmword"
            | "zmmword"
            | "ptr"
            | "short"
            | "near"
            | "far"
            | "offset"
    )
}

fn category_name(c: Category, locale: Locale) -> &'static str {
    match (c, locale) {
        (Category::DataMove, Locale::En) => "data move",
        (Category::DataMove, Locale::Ru) => "пересылка",
        (Category::Arithmetic, Locale::En) => "arithmetic",
        (Category::Arithmetic, Locale::Ru) => "арифметика",
        (Category::Logic, Locale::En) => "logic",
        (Category::Logic, Locale::Ru) => "логика",
        (Category::Compare, Locale::En) => "compare",
        (Category::Compare, Locale::Ru) => "сравнение",
        (Category::BitOp, Locale::En) => "bit op",
        (Category::BitOp, Locale::Ru) => "битовая",
        (Category::ControlFlow, Locale::En) => "control flow",
        (Category::ControlFlow, Locale::Ru) => "передача управления",
        (Category::Stack, Locale::En) => "stack",
        (Category::Stack, Locale::Ru) => "стек",
        (Category::String, Locale::En) => "string op",
        (Category::String, Locale::Ru) => "строковая",
        (Category::System, Locale::En) => "system",
        (Category::System, Locale::Ru) => "системная",
        (Category::ConditionalMove, Locale::En) => "conditional move",
        (Category::ConditionalMove, Locale::Ru) => "условная пересылка",
        (Category::Misc, Locale::En) => "misc",
        (Category::Misc, Locale::Ru) => "прочее",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Line, LineKind};

    fn line(mn: &str, ops: &[(&str, TokenClass)]) -> Line {
        let mut l = Line::default();
        let mut b = LineBuilder::new(&mut l);
        b.address(0x1000).mnemonic(mn);
        for (t, c) in ops {
            b.token(crate::types::Token::new(t, *c));
        }
        drop(b);
        l
    }

    #[test]
    fn operands_tokenizer_classifies() {
        let mut l = Line::default();
        let kn = Knowledge::default();
        {
            let mut b = LineBuilder::new(&mut l);
            b.mnemonic("mov");
            kn.operands(&mut b, "qword ptr [rsp+28h], rax", |w| {
                assert!(w != "rsp", "регистр не должен доходить до резолвера");
                Resolved::Plain
            });
        }
        let classes: Vec<TokenClass> = l.operands.iter().map(|t| t.class).collect();
        assert_eq!(
            classes,
            vec![
                TokenClass::Keyword,   // qword
                TokenClass::Punct,     // " "
                TokenClass::Keyword,   // ptr
                TokenClass::Punct,     // " ["
                TokenClass::Register,  // rsp
                TokenClass::Punct,     // +
                TokenClass::Immediate, // 28h
                TokenClass::Punct,     // "], "
                TokenClass::Register,  // rax
            ]
        );
        let mut s = String::new();
        l.operands_text(&mut s);
        assert_eq!(s, "qword ptr [rsp+28h], rax", "текст восстанавливается 1:1");
    }

    #[test]
    fn operands_resolver_gets_symbols() {
        let mut l = Line::default();
        let kn = Knowledge::default();
        {
            let mut b = LineBuilder::new(&mut l);
            b.mnemonic("call");
            kn.operands(&mut b, "sub_140001000", |w| {
                assert_eq!(w, "sub_140001000");
                Resolved::Symbol {
                    id: SymbolId(7),
                    addr: Some(0x1_4000_1000),
                }
            });
        }
        assert_eq!(l.operands[0].class, TokenClass::Symbol);
        assert_eq!(l.operands[0].symbol, Some(SymbolId(7)));
        assert_eq!(
            l.operands[0].link,
            Some(crate::types::LinkTarget::Address(0x1_4000_1000))
        );
    }

    #[test]
    fn hint_has_mnemonic_and_register_role() {
        let kn = Knowledge::default();
        let l = line(
            "mov",
            &[
                ("rcx", TokenClass::Register),
                (", ", TokenClass::Punct),
                ("rax", TokenClass::Register),
            ],
        );
        let ctx = LineContext {
            index: 0,
            prev: None,
            line: &l,
            next: None,
            token: Some(&l.operands[0]),
        };
        let mut h = Hint::default();
        assert!(kn.hint(&ctx, &mut h));
        assert!(matches!(h.lines[0].kind, crate::types::HintKind::Title));
        assert!(h.lines[0].text.starts_with("mov"));
        assert!(
            h.lines.iter().any(|l| l.text.contains("argument #1")),
            "роль rcx под Win64: {:?}",
            h.lines
        );
    }

    #[test]
    fn tag_detects_prologue_and_antidisasm() {
        let kn = Knowledge::default();
        let push = line("push", &[("rbp", TokenClass::Register)]);
        let mov = line(
            "mov",
            &[
                ("rbp", TokenClass::Register),
                (", ", TokenClass::Punct),
                ("rsp", TokenClass::Register),
            ],
        );
        let ctx = LineContext {
            index: 1,
            prev: Some(&push),
            line: &mov,
            next: None,
            token: None,
        };
        let t = kn.tag(&ctx).expect("пролог распознан");
        assert!(matches!(t.kind, TagKind::Boundary | TagKind::Info), "{t:?}");

        let push_imm = line("push", &[("0x401000", TokenClass::Immediate)]);
        let ret = line("ret", &[]);
        let ctx = LineContext {
            index: 2,
            prev: None,
            line: &push_imm,
            next: Some(&ret),
            token: None,
        };
        let t = kn.tag(&ctx).expect("push imm; ret — anti-disasm");
        assert_eq!(t.kind, TagKind::Warning);
        assert!(t.text.starts_with('⚠'));
    }

    #[test]
    fn flow_color_and_arrow_kind() {
        let kn = Knowledge::default();
        let theme = ListingTheme::dark();
        assert_eq!(kn.mnemonic_color("call", &theme), Some(theme.mnemonic_flow));
        assert_eq!(kn.mnemonic_color("mov", &theme), None);
        assert_eq!(Knowledge::arrow_kind("jmp", 10, 20), ArrowKind::Direct);
        assert_eq!(Knowledge::arrow_kind("jz", 10, 20), ArrowKind::Conditional);
        assert_eq!(Knowledge::arrow_kind("jnz", 20, 10), ArrowKind::Loop);
        let _ = LineKind::Instruction;
    }
}
