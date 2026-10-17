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
            // Текст тега уходит и в AccessKit/API — ASCII «!», а не значок
            // (во встроенных шрифтах egui 0.37 нет «⚠»).
            return Some(LineTag {
                text: SmolStr::new(format!("! {}", x.description_for(self.locale, v))),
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
    /// Не-ASCII символы, включая combining marks, сохраняются в целом
    /// идентификаторе; Unicode-пробелы и ASCII-пунктуация разделяют его.
    /// Текст в одинарных/двойных кавычках — один String без резолвера;
    /// backslash экранирует следующий символ, удвоенная кавычка не закрывает
    /// строку. Незакрытая строка продолжается до конца ввода.
    /// Это консервативный bridge, а не полная грамматика ассемблера.
    /// Текст сохраняется, кроме замены control chars пробелами в LineBuilder.
    pub fn operands(
        &self,
        b: &mut LineBuilder<'_>,
        text: &str,
        mut resolve: impl FnMut(&str) -> Resolved,
    ) {
        let mut chars = text.char_indices().peekable();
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
        while let Some((start, c)) = chars.next() {
            if matches!(c, '\'' | '"') {
                let mut end = text.len();
                while let Some((index, inside)) = chars.next() {
                    if inside == '\\' {
                        chars.next();
                    } else if inside == c {
                        if chars.peek().is_some_and(|&(_, next)| next == c) {
                            chars.next();
                        } else {
                            end = index + inside.len_utf8();
                            break;
                        }
                    }
                }
                b.token(crate::types::Token::new(
                    &text[start..end],
                    TokenClass::String,
                ));
                continue;
            }
            let word = is_operand_word(c);
            while chars.peek().is_some_and(|&(_, next)| {
                !matches!(next, '\'' | '"') && is_operand_word(next) == word
            }) {
                chars.next();
            }
            let end = chars.peek().map_or(text.len(), |&(index, _)| index);
            if word {
                emit_word(b, &text[start..end]);
            } else {
                b.punct(&text[start..end]);
            }
        }
    }
}

/// Не пытаемся угадать Unicode-грамматику имён конкретного ассемблера:
/// неоднозначный не-ASCII run целиком получает resolver или остаётся Plain.
fn is_operand_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, '_' | '.' | '$' | '@' | '?')
        || (!c.is_ascii() && !c.is_whitespace())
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
    // Каталог поддерживаемых x86 имён; не расширяем его догадками по
    // prefix/suffix на APX, control или tile registers. Декорированное
    // имя и Unicode-цифры должны целиком дойти до resolver.
    if !w.is_ascii() {
        return false;
    }
    if abi::is_canonical_x86_register(w) {
        return true;
    }
    let l = w.to_ascii_lowercase();
    // Bare st сохраняет прежний x87 top-of-stack alias, а не правило
    // пустого цифрового suffix. ST(0) лексически остаётся st + пунктуация.
    matches!(l.as_str(), "cs" | "ds" | "es" | "fs" | "gs" | "ss" | "st")
        || ["xmm", "ymm", "zmm"]
            .iter()
            .any(|prefix| numbered_register(&l, prefix, 31))
        || ["mm", "st", "k"]
            .iter()
            .any(|prefix| numbered_register(&l, prefix, 7))
}

fn numbered_register(word: &str, prefix: &str, max: u8) -> bool {
    let Some(suffix) = word.strip_prefix(prefix) else {
        return false;
    };
    // Проверка канонического decimal spelling исключает пустой suffix,
    // leading zero, знак и произвольно длинное число без переполнения.
    !suffix.is_empty()
        && (suffix.len() == 1 || !suffix.starts_with('0'))
        && suffix.bytes().all(|b| b.is_ascii_digit())
        && suffix.parse::<u8>().is_ok_and(|index| index <= max)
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

    fn tokenize(text: &str) -> (Line, Vec<String>) {
        let mut line = Line::default();
        let mut resolved = Vec::new();
        Knowledge::default().operands(&mut LineBuilder::new(&mut line), text, |word| {
            resolved.push(word.to_owned());
            Resolved::Plain
        });
        (line, resolved)
    }

    fn operand_text(line: &Line) -> String {
        line.operands
            .iter()
            .map(|token| token.text.as_str())
            .collect()
    }

    #[test]
    fn unicode_decorated_identifiers_reach_resolver_whole() {
        let text = "имя, café cafe\u{301} rax\u{301} .?函数@$ _名\u{200d}字 😀name $eax";
        let (line, calls) = tokenize(text);
        assert_eq!(
            calls,
            [
                "имя",
                "café",
                "cafe\u{301}",
                "rax\u{301}",
                ".?函数@$",
                "_名\u{200d}字",
                "😀name",
                "$eax"
            ]
        );
        assert_eq!(operand_text(&line), text);
        assert!(
            line.operands
                .iter()
                .all(|token| token.class != TokenClass::Register)
        );
    }

    #[test]
    fn quoted_tokens_have_no_resolution_or_register_semantics() {
        for (text, quoted, remaining) in [
            (
                "\"rax, symbol [xmm0]\" name",
                "\"rax, symbol [xmm0]\"",
                Some("name"),
            ),
            ("'a''rax' name", "'a''rax'", Some("name")),
            ("\"a\\\"rax\\\\b\" name", "\"a\\\"rax\\\\b\"", Some("name")),
            ("\"a\"\"rax\" name", "\"a\"\"rax\"", Some("name")),
            ("'' name", "''", Some("name")),
            ("\"rax, symbol", "\"rax, symbol", None),
            ("'rax\\'symbol", "'rax\\'symbol", None),
            ("\"rax\\", "\"rax\\", None),
        ] {
            let (line, calls) = tokenize(text);
            assert_eq!(operand_text(&line), text);
            assert_eq!(calls, remaining.into_iter().collect::<Vec<_>>());
            let token = &line.operands[0];
            assert_eq!(token.text, quoted);
            assert_eq!(token.class, TokenClass::String);
            assert!(token.link.is_none() && token.symbol.is_none());
        }
    }

    #[test]
    fn conservative_lexer_preserves_builder_control_sanitization() {
        let text = "имя\t+\n\"rax\r name\"\u{7} [r8]\u{85}é";
        let (line, _) = tokenize(text);
        let sanitized: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        assert_eq!(operand_text(&line), sanitized);
    }

    #[test]
    fn generated_utf8_atoms_match_independent_text_and_resolution_oracle() {
        // Ожидания заданы атомами до запуска lexer, а не повторением
        // его state machine. Разделитель не позволяет словам сливаться.
        let atoms = [
            ("имя", Some("имя")),
            ("e\u{301}", Some("e\u{301}")),
            ("rax\u{301}", Some("rax\u{301}")),
            ("😀名", Some("😀名")),
            (".?函数@$", Some(".?函数@$")),
            ("xmm999", Some("xmm999")),
            ("$eax", Some("$eax")),
            ("r15", None),
            ("MM7", None),
            ("0x2A", None),
            ("qword", None),
            ("'rax name'", None),
            ("'a''xmm999'", None),
            ("\"é\\\"rax\"", None),
        ];
        let mut seed = 0x21AC_FE75_u64;
        for count in 0..160 {
            let mut text = String::new();
            let mut expected = Vec::new();
            for _ in 0..count {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let (atom, call) = atoms[(seed % atoms.len() as u64) as usize];
                text.push_str(atom);
                text.push_str(", \u{2003}[]+");
                if let Some(call) = call {
                    expected.push(call);
                }
            }
            let (line, calls) = tokenize(&text);
            assert_eq!(operand_text(&line), text);
            assert_eq!(calls, expected);
        }
    }

    #[test]
    fn supported_register_catalog_is_exact_case_insensitive_and_bounded() {
        let mut names: Vec<String> = [
            "rax", "eax", "ax", "al", "ah", "rbx", "ebx", "bx", "bl", "bh", "rcx", "ecx", "cx",
            "cl", "ch", "rdx", "edx", "dx", "dl", "dh", "rsi", "esi", "si", "sil", "rdi", "edi",
            "di", "dil", "rbp", "ebp", "bp", "bpl", "rsp", "esp", "sp", "spl", "rip", "eip", "cs",
            "ds", "es", "fs", "gs", "ss", "st",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        for index in 8..=15 {
            for suffix in ["", "d", "w", "b"] {
                names.push(format!("r{index}{suffix}"));
            }
        }
        for prefix in ["xmm", "ymm", "zmm"] {
            for index in 0..=31 {
                names.push(format!("{prefix}{index}"));
            }
        }
        for prefix in ["mm", "st", "k"] {
            for index in 0..=7 {
                names.push(format!("{prefix}{index}"));
            }
        }
        for name in &names {
            assert!(is_register(name), "{name}");
            assert!(is_register(&name.to_ascii_uppercase()), "uppercase {name}");
        }
        let text = names.join(", ");
        let (line, calls) = tokenize(&text);
        assert!(calls.is_empty());
        assert_eq!(operand_text(&line), text);
        assert_eq!(
            line.operands
                .iter()
                .filter(|token| token.class == TokenClass::Register)
                .count(),
            names.len()
        );

        let invalid = [
            "xmm",
            "ymm",
            "zmm",
            "mm",
            "k",
            "xmm32",
            "ymm32",
            "zmm32",
            "mm8",
            "st8",
            "k8",
            "xmm999",
            "st999",
            "k999",
            "xmm00",
            "ymm01",
            "zmm031",
            "mm00",
            "st01",
            "k07",
            "r16",
            "r16d",
            "r31",
            "cr0",
            "dr7",
            "tmm0",
            "xmm１",
            "k١",
            "rax\u{301}",
            "xmm1.0",
            "xmm1@",
            "$rax",
            "_xmm0",
            "?mm0",
        ];
        for name in invalid {
            assert!(!is_register(name), "{name}");
        }
        let text = invalid.join(" ");
        let (line, calls) = tokenize(&text);
        assert_eq!(calls, invalid);
        assert_eq!(operand_text(&line), text);
        assert!(
            line.operands
                .iter()
                .all(|token| token.class != TokenClass::Register)
        );
        for name in [
            "xmm-1",
            "xmm+1",
            "xmm 1",
            "st(8)",
            "st(0)",
            "xmm256",
            "xmm18446744073709551616",
        ] {
            assert!(!is_register(name), "unsupported spelling {name}");
        }
    }

    #[test]
    fn arbitrary_utf8_reconstructs_sanitized_input_even_with_unclosed_quotes() {
        let alphabet = [
            'a', 'r', '0', '?', '$', '@', '.', '_', '\'', '"', '\\', '[', ']', '+', '-', ',', ' ',
            '\t', '\n', '\u{7}', '\u{85}', '\u{2003}', '\u{301}', '\u{200d}', 'я', 'é', '名', '😀',
        ];
        let mut seed = 0x75AC_F01E_u64;
        for count in 0..180 {
            let mut text = String::new();
            for _ in 0..count {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                if seed & 3 == 0 {
                    if let Some(c) = char::from_u32((seed % 0x11_0000) as u32) {
                        text.push(c);
                    }
                } else {
                    text.push(alphabet[(seed % alphabet.len() as u64) as usize]);
                }
            }
            let expected: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let (line, calls) = tokenize(&text);
            assert_eq!(operand_text(&line), expected, "input={text:?}");
            assert!(calls.iter().all(|word| !word.contains(['\'', '"'])));
        }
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
        assert!(t.text.starts_with('!'));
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
