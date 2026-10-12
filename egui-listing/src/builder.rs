//! [`LineBuilder`] — способ заполнить [`Line`] с переиспользованием ёмкости
//! буферов. Короткий inline-текст не требует heap; длинный текст и рост
//! SmallVec могут выделять память.
//!
//! Виджет держит пул `Line`-скретчей, на запрашиваемый индекс делает
//! `LineBuilder::new(&mut scratch)` (это `clear()`, ёмкость `SmallVec`-ов
//! сохраняется) и отдаёт builder в `ListingSource::build_line`. Все методы
//! возвращают `&mut Self` — цепочка читается как строка листинга:
//!
//! ```
//! # use egui_listing::{Line, LineBuilder, LineKind, SymbolId};
//! let mut line = Line::default();
//! LineBuilder::new(&mut line)
//!     .kind(LineKind::Instruction)
//!     .segment(".text")
//!     .address(0x1400_0100_0)
//!     .bytes(&[0xE8, 0x17, 0x00, 0x00, 0x00])
//!     .mnemonic("call")
//!     .symbol_ref("sub_140001020", SymbolId(7), Some(0x1400_0102_0))
//!     .comment("init");
//! assert_eq!(line.operands.len(), 1);
//! ```

use crate::types::{EditableRole, Line, LineKind, LinkTarget, SymbolId, Token, TokenClass};
use smol_str::SmolStr;

/// Есть ли в тексте управляющие символы (`\n`, `\r`, `\t`, C0/C1).
#[inline]
fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

/// Текст для строки листинга: управляющие символы → пробел (по одному на
/// символ — позиции символов не сдвигаются). Строка листинга однострочна:
/// `\n` из имени символа или комментария давал бы галлею на две строки в
/// слоте высотой в одну, `\t` — непредсказуемую ширину. Без управляющих
/// символов — как `SmolStr::new` (≤ 23 байт — без аллокации).
fn clean(s: &str) -> SmolStr {
    if has_control(s) {
        s.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .into()
    } else {
        SmolStr::new(s)
    }
}

/// Как [`clean`], но для уже созданного токена (escape hatch `token()`).
fn clean_token(mut t: Token) -> Token {
    if has_control(&t.text) {
        t.text = clean(&t.text);
    }
    t
}

/// Заполнитель строки. Живёт ровно столько, сколько идёт `build_line`.
pub struct LineBuilder<'a> {
    line: &'a mut Line,
}

impl<'a> LineBuilder<'a> {
    /// Начать заполнение: строка очищается, ёмкость буферов сохраняется.
    pub fn new(line: &'a mut Line) -> Self {
        line.clear();
        Self { line }
    }

    /// Прямой доступ к строке — для редких случаев, когда нужно
    /// что-то, чего нет в builder-API.
    pub fn line_mut(&mut self) -> &mut Line {
        self.line
    }

    pub fn kind(&mut self, k: LineKind) -> &mut Self {
        self.line.kind = k;
        self
    }

    pub fn address(&mut self, a: u64) -> &mut Self {
        self.line.address = Some(a);
        self
    }

    pub fn segment(&mut self, s: &str) -> &mut Self {
        self.line.segment = clean(s);
        self
    }

    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.line.bytes.clear();
        self.line.bytes.extend_from_slice(b);
        self
    }

    /// Пометить строку началом базового блока (striping).
    pub fn block_start(&mut self) -> &mut Self {
        self.line.block_start = true;
        self
    }

    pub fn mnemonic(&mut self, m: &str) -> &mut Self {
        self.line.mnemonic = Some(clean_token(Token::new(m, TokenClass::Mnemonic)));
        self
    }

    /// Префикс инструкции (`rep`, `lock`, `bnd`) — отдельным токеном перед
    /// мнемоникой. Пишется в колонке мнемоники через пробел, но в
    /// [`Line::mnemonic_str`] не входит: lookup-ы по мнемонике
    /// (`Knowledge::arrow_kind` и прочие) видят чистое `movsb`.
    pub fn prefix(&mut self, p: &str) -> &mut Self {
        self.line.prefix = Some(clean_token(Token::new(p, TokenClass::Prefix)));
        self
    }

    /// Приглушить строку целиком: код линейной развёртки vs код известной
    /// функции, чужой регион, «не уверены». Цвета токенов смешиваются с
    /// фоном на [`crate::ListingTheme::dim_mix`].
    pub fn dim(&mut self) -> &mut Self {
        self.line.dim = true;
        self
    }

    /// Пробел-разделитель между токенами.
    ///
    /// Билдер токены не разделяет — это сделано намеренно, чтобы источник
    /// управлял раскладкой посимвольно (`[rbp+8]` без пробелов,
    /// `mov rax, rbx` с пробелом после запятой). Вместо ведущего пробела
    /// внутри текста токена (`keyword(" proc near")`) — отдельный
    /// `space()`: тогда спан токена точно совпадает с его текстом и клик
    /// по слову не попадает в пробел.
    pub fn space(&mut self) -> &mut Self {
        self.token(Token::new(" ", TokenClass::Punct))
    }

    pub fn register(&mut self, r: &str) -> &mut Self {
        self.token(Token::new(r, TokenClass::Register))
    }

    pub fn immediate(&mut self, t: &str) -> &mut Self {
        self.token(Token::new(t, TokenClass::Immediate))
    }

    /// Адресный операнд с переходом по адресу.
    pub fn address_ref(&mut self, t: &str, addr: u64) -> &mut Self {
        self.token(Token::new(t, TokenClass::Address).with_link(LinkTarget::Address(addr)))
    }

    /// Ссылка на символ. Если адрес известен — переход по адресу (быстрее и
    /// надёжнее), иначе — по `SymbolId` через `resolve_symbol`. Символ
    /// переименовывается по `N` прямо с места ссылки.
    pub fn symbol_ref(&mut self, t: &str, sym: SymbolId, addr: Option<u64>) -> &mut Self {
        let link = addr.map_or(LinkTarget::Symbol(sym), LinkTarget::Address);
        self.token(
            Token::new(t, TokenClass::Symbol)
                .with_link(link)
                .with_symbol(sym)
                .with_editable(EditableRole::Label),
        )
    }

    /// Ссылка на метку базового блока (`loc_…`) — цель `jmp`/`jcc`.
    /// Отличается от [`Self::symbol_ref`] классом (цветом): переход внутри
    /// функции vs вызов.
    pub fn label_ref(&mut self, t: &str, sym: SymbolId, addr: u64) -> &mut Self {
        self.token(
            Token::new(t, TokenClass::Label)
                .with_link(LinkTarget::Address(addr))
                .with_symbol(sym)
                .with_editable(EditableRole::Label),
        )
    }

    /// Строковый литерал (`aHelloWorld`) — переход к данным.
    pub fn string_ref(&mut self, t: &str, addr: u64) -> &mut Self {
        self.token(Token::new(t, TokenClass::String).with_link(LinkTarget::StringLit(addr)))
    }

    /// Пунктуация: `, ` `[` `]` `+`. Пробелы вокруг — забота источника
    /// (см. [`Self::space`]), виджет токены не разделяет.
    pub fn punct(&mut self, s: &str) -> &mut Self {
        self.token(Token::new(s, TokenClass::Punct))
    }

    /// Ключевое слово: `short`, `qword ptr`, `proc near`.
    pub fn keyword(&mut self, s: &str) -> &mut Self {
        self.token(Token::new(s, TokenClass::Keyword))
    }

    pub fn plain(&mut self, s: &str) -> &mut Self {
        self.token(Token::new(s, TokenClass::Plain))
    }

    /// Имя функции/метки — редактируемый символ. Переход по нему — список
    /// xref-ов на адрес строки (мы уже на определении); ссылка
    /// проставляется в `Drop`, когда адрес строки точно известен.
    pub fn label(&mut self, name: &str, sym: SymbolId) -> &mut Self {
        self.token(
            Token::new(name, TokenClass::Symbol)
                .with_editable(EditableRole::Label)
                .with_symbol(sym),
        )
    }

    /// Имя метки базового блока в её собственной строке (`loc_…:`) —
    /// как [`Self::label`], но класса `Label`.
    pub fn block_label(&mut self, name: &str, sym: SymbolId) -> &mut Self {
        self.token(
            Token::new(name, TokenClass::Label)
                .with_editable(EditableRole::Label)
                .with_symbol(sym),
        )
    }

    /// Комментарий строки — редактируемый. Многострочный текст
    /// сворачивается в одну строку (переводы строки → пробелы); перенос
    /// длинного комментария — забота виджета (`wrap_comments`).
    pub fn comment(&mut self, s: &str) -> &mut Self {
        self.line.comment = Some(clean_token(
            Token::new(s, TokenClass::Comment).with_editable(EditableRole::Comment),
        ));
        self
    }

    /// Произвольный токен (escape hatch). Управляющие символы текста, как
    /// и во всех методах билдера, заменяются пробелами.
    pub fn token(&mut self, t: Token) -> &mut Self {
        self.line.operands.push(clean_token(t));
        self
    }

    /// Задать гарнитуру последнему добавленному токену (операнду, а если
    /// операндов ещё нет — мнемонике). Размер шрифта прежний, ширина глифов
    /// своя (сдвигает последующие токены строки); см. [`Token::font_family`].
    pub fn font_family_last(&mut self, family: egui::FontFamily) -> &mut Self {
        if let Some(t) = self.line.operands.last_mut() {
            t.font_family = Some(family);
        } else if let Some(m) = self.line.mnemonic.as_mut() {
            m.font_family = Some(family);
        }
        self
    }

    /// Задать цвет последнему добавленному токену (операнду, а если
    /// операндов ещё нет — мнемонике). Переопределяет цвет класса.
    pub fn color_last(&mut self, color: egui::Color32) -> &mut Self {
        if let Some(t) = self.line.operands.last_mut() {
            t.color = Some(color);
        } else if let Some(m) = self.line.mnemonic.as_mut() {
            m.color = Some(color);
        }
        self
    }
}

impl Drop for LineBuilder<'_> {
    /// Финализация: метки (`label()`) без ссылки получают `XrefList(addr)`
    /// строки — `address()` мог быть вызван и до, и после `label()`.
    fn drop(&mut self) {
        if let Some(addr) = self.line.address {
            for t in &mut self.line.operands {
                if t.editable == EditableRole::Label && t.link.is_none() {
                    t.link = Some(LinkTarget::XrefList(addr));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_instruction() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::Instruction)
            .address(0x1000)
            .segment(".text")
            .bytes(&[0x48, 0x83])
            .mnemonic("sub")
            .register("rsp")
            .punct(", ")
            .immediate("28h")
            .comment("stack");
        assert_eq!(l.mnemonic.as_ref().unwrap().text, "sub");
        assert_eq!(l.operands.len(), 3);
        assert_eq!(l.operands[0].class, TokenClass::Register);
        assert_eq!(l.operands[1].class, TokenClass::Punct);
        assert_eq!(l.operands[2].class, TokenClass::Immediate);
        assert_eq!(l.comment.as_ref().unwrap().editable, EditableRole::Comment);
        assert_eq!(l.address, Some(0x1000));
        assert_eq!(l.segment, ".text");
        assert_eq!(&l.bytes[..], &[0x48, 0x83]);
    }

    #[test]
    fn builder_clear_reuses() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .address(1)
            .mnemonic("nop")
            .register("rax")
            .comment("x");
        LineBuilder::new(&mut l).kind(LineKind::Blank);
        assert!(l.operands.is_empty());
        assert!(l.mnemonic.is_none());
        assert!(l.comment.is_none());
        assert_eq!(l.address, None);
        assert_eq!(l.kind, LineKind::Blank);
    }

    #[test]
    fn label_token_found_and_linked() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .kind(LineKind::FunctionHeader)
            .label("sub_1", SymbolId(1))
            .keyword(" proc near")
            .address(0x4000);
        let t = l.label_token().unwrap();
        assert_eq!(t.editable, EditableRole::Label);
        // Адрес задан после label() — Drop досинхронизировал ссылку.
        assert_eq!(t.link, Some(LinkTarget::XrefList(0x4000)));
    }

    #[test]
    fn space_is_a_separate_punct_token() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .label("sub_1", SymbolId(1))
            .space()
            .keyword("proc near");
        assert_eq!(l.operands.len(), 3);
        assert_eq!(l.operands[1].class, TokenClass::Punct);
        assert_eq!(l.operands[1].text, " ");
        // Спан ключевого слова совпадает с его текстом, без ведущего пробела.
        assert_eq!(l.operands[2].text, "proc near");
    }

    #[test]
    fn dim_flag_is_reset_by_clear() {
        let mut l = Line::default();
        LineBuilder::new(&mut l).mnemonic("nop").dim();
        assert!(l.dim);
        LineBuilder::new(&mut l).mnemonic("nop");
        assert!(!l.dim, "clear() сбрасывает приглушение");
    }

    #[test]
    fn builder_replaces_control_chars_with_spaces() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .segment(".te\nxt")
            .prefix("re\rp")
            .mnemonic("mo\tv")
            .symbol_ref("name\nwith\r\nbreaks", SymbolId(1), None)
            .token(Token::new("x\u{7}y", TokenClass::Plain))
            .comment("line1\nline2\tend");
        assert_eq!(l.segment, ".te xt");
        assert_eq!(l.prefix_str(), "re p");
        assert_eq!(l.mnemonic_str(), "mo v");
        assert_eq!(
            l.operands[0].text, "name with  breaks",
            "по пробелу на символ"
        );
        assert_eq!(l.operands[1].text, "x y");
        assert_eq!(l.comment.as_ref().unwrap().text, "line1 line2 end");
        // Чистый текст не трогается (и ≤ 23 байт остаётся inline).
        LineBuilder::new(&mut l).mnemonic("mov");
        assert_eq!(l.mnemonic_str(), "mov");
        assert!(!l.mnemonic.as_ref().unwrap().text.is_heap_allocated());
    }

    #[test]
    fn symbol_ref_prefers_address() {
        let mut l = Line::default();
        LineBuilder::new(&mut l)
            .symbol_ref("a", SymbolId(1), Some(0x10))
            .symbol_ref("b", SymbolId(2), None);
        assert_eq!(l.operands[0].link, Some(LinkTarget::Address(0x10)));
        assert_eq!(l.operands[1].link, Some(LinkTarget::Symbol(SymbolId(2))));
    }
}
