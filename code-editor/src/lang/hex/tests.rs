use crate::lang::Language;
use crate::lang::testutil::{lex, lex_doc};
use crate::token::TokenKind::{Attribute, Comment, HexFF, HexNull, HexPrintable, Operator};

fn hex(line: &str) -> Vec<(crate::token::TokenKind, &str)> {
    lex(&Language::Hex, line)
}

#[test]
fn byte_values() {
    assert_eq!(
        hex("00 41 FF"),
        [(HexNull, "00"), (HexPrintable, "41"), (HexFF, "FF")]
    );
}

#[test]
fn default_class_covers_control_and_high_bytes() {
    use crate::token::TokenKind::HexDefault;
    assert_eq!(
        hex("01 1f 7F 80 fe"),
        [
            (HexDefault, "01"),
            (HexDefault, "1f"),
            (HexDefault, "7F"),
            (HexDefault, "80"),
            (HexDefault, "fe")
        ]
    );
    assert_eq!(hex("20 7e"), [(HexPrintable, "20"), (HexPrintable, "7e")]);
}

#[test]
fn lone_nibble() {
    assert_eq!(hex("A "), [(Attribute, "A")]);
    assert_eq!(hex("A B"), [(Attribute, "A"), (Attribute, "B")]);
}

#[test]
fn bytes_without_separators_split_in_pairs() {
    assert_eq!(
        hex("DEADB"),
        [
            (crate::token::TokenKind::HexDefault, "DE"),
            (crate::token::TokenKind::HexDefault, "AD"),
            (Attribute, "B")
        ]
    );
}

#[test]
fn comment() {
    let tokens = hex("DE AD // header");
    assert_eq!(tokens.last(), Some(&(Comment, "// header")));
}

#[test]
fn invalid_chars_are_operators_and_whole_characters() {
    assert_eq!(hex("GG"), [(Operator, "G"), (Operator, "G")]);
    assert_eq!(hex("é"), [(Operator, "é")]);
}

#[test]
fn whitespace_is_not_a_token() {
    assert!(hex(" \t ").is_empty());
}

#[test]
fn state_never_carries_across_lines() {
    let doc = lex_doc(&Language::Hex, "/* not a comment\n41 // c\n\"open\n42");
    assert_eq!(doc[0].first().map(|t| t.0), Some(Operator));
    assert_eq!(doc[1], [(HexPrintable, "41"), (Comment, "// c")]);
    assert_eq!(doc[3], [(HexPrintable, "42")]);
}
