//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    TypeName,
    Lifetime,
    String,
    CharLit,
    Number,
    Comment,

    DocComment,
    Attribute,
    MacroCall,
    Operator,
    Punctuation,
    Identifier,
    Whitespace,
    UserCodeMarker,

    HexNull,

    HexFF,

    HexDefault,

    HexPrintable,
}

/// Диапазон в байтах текущей строки. `start` и `start + len` должны
/// быть UTF-8 границами, диапазоны — упорядоченными и неперекрывающимися.
/// Редактор проверяет их; неверные токены пропускаются с диагностикой.
#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,

    pub start: usize,

    pub len: usize,
}
