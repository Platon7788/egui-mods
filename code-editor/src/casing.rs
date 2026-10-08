//! Преобразование ввода без изменения загруженного документа.

/// Опциональный регистр новых символов. В смешанном кадре с Paste/IME
/// преобразование отключается целиком, чтобы сохранить происхождение данных.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UppercaseMode {
    #[default]
    Off,
    /// Unicode uppercase, включая расширение одного символа (ß → SS).
    All,
    /// Только a..f и только при `Language::Hex`.
    HexOnly,
}

pub(crate) fn convert(text: &str, hex_only: bool) -> String {
    if hex_only {
        text.chars()
            .map(|c| {
                if ('a'..='f').contains(&c) {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect()
    } else {
        text.to_uppercase()
    }
}
