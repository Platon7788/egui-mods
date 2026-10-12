//! Преобразование ввода без изменения загруженного документа.

use std::borrow::Cow;

/// Опциональный регистр новых символов. В смешанном кадре с Paste/IME
/// преобразование отключается целиком, чтобы сохранить происхождение данных.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UppercaseMode {
    /// Ввод не преобразуется.
    #[default]
    Off,
    /// Unicode uppercase, включая расширение одного символа (ß → SS).
    All,
    /// Только a..f и только при `Language::Hex`.
    HexOnly,
}

/// Преобразует `text`; память выделяется только если что-то изменилось.
pub(crate) fn convert(text: &str, hex_only: bool) -> Cow<'_, str> {
    if hex_only {
        if !text.contains(|c| matches!(c, 'a'..='f')) {
            return Cow::Borrowed(text);
        }
        return Cow::Owned(
            text.chars()
                .map(|c| {
                    if matches!(c, 'a'..='f') {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    }
                })
                .collect(),
        );
    }
    let already_upper = text.chars().all(|c| {
        let mut upper = c.to_uppercase();
        upper.next() == Some(c) && upper.next().is_none()
    });
    if already_upper {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.to_uppercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_only_when_the_text_changes() {
        for (text, hex_only) in [
            ("", false),
            ("ABC 123 Ж", false),
            ("", true),
            ("XYZ ABCDEF 9", true),
        ] {
            assert!(
                matches!(convert(text, hex_only), Cow::Borrowed(_)),
                "{text:?}"
            );
        }
        assert_eq!(convert("ßя a", false), "SSЯ A");
        assert_eq!(convert("abcdefg ABCDEF xyz", true), "ABCDEFg ABCDEF xyz");
        assert!(matches!(convert("a", true), Cow::Owned(_)));
    }
}
