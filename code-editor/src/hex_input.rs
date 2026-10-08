//! Форматирование локальной HEX-вставки. Удаления и чужие байты не чинятся:
//! любой существующий whitespace/nonhex остаётся границей токена.
use egui::text::{CCursor, CharIndex};

pub(crate) fn insert(text: &mut String, input: &str, cursor: &mut CCursor) -> bool {
    if input.is_empty()
        || !input.bytes().any(|b| b.is_ascii_hexdigit())
        || !input
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b.is_ascii_whitespace())
    {
        return false;
    }
    let byte = text
        .char_indices()
        .nth(cursor.index.0)
        .map_or(text.len(), |(b, _)| b);
    // Встроенный HexLang считает // комментарием; содержимое комментария не форматируем.
    if text[..byte]
        .rsplit('\n')
        .next()
        .is_some_and(|line| line.contains("//"))
    {
        return false;
    }
    let bytes = text.as_bytes();
    let mut start = byte;
    while start > 0 && bytes[start - 1].is_ascii_hexdigit() {
        start -= 1;
    }
    let mut end = byte;
    while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
        end += 1;
    }
    let left = byte - start;
    let mut raw = String::with_capacity((end - start).saturating_add(input.len()));
    raw.push_str(&text[start..byte]);
    raw.push_str(input);
    raw.push_str(&text[byte..end]);
    let following = bytes.get(end).copied();
    let (formatted, mapped) = format(&raw, left + input.len(), following);
    let base_char = text[..start].chars().count();
    text.replace_range(start..end, &formatted);
    cursor.index = CharIndex(base_char + mapped);
    cursor.prefer_next_row = true;
    true
}

fn format(raw: &str, caret: usize, following: Option<u8>) -> (String, usize) {
    let bytes = raw.as_bytes();
    let mut out = String::new();
    let mut count = 0;
    let mut mapped = 0;
    for (i, &b) in bytes.iter().enumerate() {
        out.push(char::from(b));
        if b.is_ascii_hexdigit() {
            count += 1;
            if count == 2 {
                count = 0;
                if bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                    || (i + 1 == bytes.len() && !matches!(following, Some(b' ' | b'\t')))
                {
                    out.push(' ');
                }
            }
        } else {
            count = 0;
        }
        if i + 1 == caret {
            mapped = out.len();
        }
    }
    // Готовый байт перед существующим разделителем: перейти за один separator,
    // а не вставлять ещё один. Manual repeated spaces при этом сохраняются.
    if caret == bytes.len()
        && count == 0
        && bytes.last().is_some_and(u8::is_ascii_hexdigit)
        && matches!(following, Some(b' ' | b'\t'))
    {
        mapped += 1;
    }
    (out, mapped)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nibble_order_manual_boundaries_and_caret_are_preserved() {
        for (old, at, input, expected, caret) in [
            ("", 0, "a", "a", 1),
            ("a", 1, "b", "ab ", 3),
            ("AB", 1, "C", "AC B", 3),
            ("AB CD", 1, "F", "AF B CD", 3),
            ("A CD", 1, "B", "AB CD", 3),
            ("AB  CD\r\nEF", 2, "12", "AB 12  CD\r\nEF", 6),
            ("世界 AB", 4, "c", "世界 Ac B", 6),
            ("", 0, "AB CD", "AB CD ", 6),
            ("A", 0, "B", "BA ", 1),
        ] {
            let mut text = old.to_owned();
            let mut cursor = CCursor::new(at);
            assert!(insert(&mut text, input, &mut cursor));
            assert_eq!(text, expected, "{old:?}/{input:?}/{at}");
            assert_eq!(cursor.index.0, caret);
        }
        for input in ["z", "é", "//", " ", ""] {
            let mut text = "AB".to_owned();
            let mut cursor = CCursor::new(1);
            assert!(!insert(&mut text, input, &mut cursor));
            assert_eq!(text, "AB");
            assert_eq!(cursor.index.0, 1);
        }
        let mut comment = "AB // ab".to_owned();
        let mut cursor = CCursor::new(comment.chars().count());
        assert!(!insert(&mut comment, "cd", &mut cursor));
    }
    #[test]
    fn deterministic_insertions_never_lose_or_reorder_nibbles_or_manual_whitespace() {
        for length in 0..200 {
            let old = "aB9".repeat(length);
            for at in [0, old.len() / 2, old.len()] {
                let mut text = old.clone();
                let mut cursor = CCursor::new(at);
                let mut oracle = old.clone();
                oracle.insert_str(at, "ef 01\t2");
                assert!(insert(&mut text, "ef 01\t2", &mut cursor));
                let stripped = |s: &str| s.chars().filter(|c| *c != ' ').collect::<String>();
                assert_eq!(stripped(&text), stripped(&oracle));
                assert!(cursor.index.0 <= text.chars().count());
                assert!(text.contains('\t'));
            }
        }
    }
}
