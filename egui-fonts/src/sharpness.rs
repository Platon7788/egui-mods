//! Подгонка глифов к пиксельной сетке: резкость против формы букв.

use std::borrow::Cow;

use egui::epaint::text::{FontTweak, HintingTarget};

/// Насколько жёстко прижимать буквы к пикселям, см.
/// [`FontSet::sharpness`](crate::FontSet::sharpness).
///
/// Это выбор, а не улучшение «даром»: чем резче штрихи, тем сильнее искажены
/// форма букв и промежутки. Сравнить варианты на своих шрифтах —
/// `cargo run -p egui-fonts --example sharpness-probe`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sharpness {
    /// Как в egui: инструкции самого шрифта, дробное положение глифов.
    #[default]
    Egui,
    /// Самые резкие штрихи: автоподгонка до целых пикселей по обеим осям, глиф
    /// ставится на целый пиксель. Штрихи тоньше, промежутки в пропорциональном
    /// тексте неровные; при дробном масштабе (125 %) толщина букв разных
    /// алфавитов может заметно разойтись.
    Crisp,
    /// Контуры без подгонки: точная форма букв, мягкие грани.
    Soft,
}

impl Sharpness {
    /// Часть имени шрифта в egui: `add_font` не замечает новых настроек у
    /// уже известного имени.
    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Egui => "",
            Self::Crisp => ":crisp",
            Self::Soft => ":soft",
        }
    }

    pub(crate) fn apply(self, tweak: FontTweak) -> FontTweak {
        match self {
            Self::Egui => tweak,
            Self::Crisp => FontTweak {
                hinting: Some(true),
                hinting_target: HintingTarget::Mono,
                subpixel_binning: Some(false),
                ..tweak
            },
            Self::Soft => FontTweak {
                hinting: Some(false),
                ..tweak
            },
        }
    }
}

/// Байты шрифта, для которых skrifa выберет автоподгонку.
///
/// Она берёт её, только если нет `prep` и `fpgm`, а
/// `maxp.maxSizeOfInstructions` равен нулю; инструкции большинства шрифтов
/// (ttfautohint) подгоняют лишь по вертикали. Таблицы переименованы, а не
/// вырезаны: смещения и порядок записей сохраняются. Нечего менять (CFF,
/// шрифт без инструкций, коллекция TTC) — те же байты.
pub(crate) fn for_auto_hinter(bytes: &[u8]) -> Cow<'_, [u8]> {
    patched(bytes).map_or(Cow::Borrowed(bytes), Cow::Owned)
}

fn patched(bytes: &[u8]) -> Option<Vec<u8>> {
    if !matches!(bytes.get(..4)?, [0, 1, 0, 0] | b"true") {
        return None;
    }
    let tables = usize::from(u16::from_be_bytes([*bytes.get(4)?, *bytes.get(5)?]));
    let mut out = Vec::new();
    for i in 0..tables {
        let at = 12 + i * 16;
        let record = bytes.get(at..at + 16)?;
        let edit: (usize, &[u8]) = match &record[..4] {
            b"prep" => (at, b"prex"),
            b"fpgm" => (at, b"fpgx"),
            b"maxp" => {
                let table = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
                let field = usize::try_from(table).ok()?.checked_add(26)?;
                // `maxp` версии 0.5 (CFF) короче и этого поля не имеет.
                let len = u32::from_be_bytes([record[12], record[13], record[14], record[15]]);
                if len < 28 || bytes.get(field..field.checked_add(2)?)? == [0, 0] {
                    continue;
                }
                (field, &[0, 0])
            }
            _ => continue,
        };
        if out.is_empty() {
            out = bytes.to_vec();
        }
        out[edit.0..edit.0 + edit.1.len()].copy_from_slice(edit.1);
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_font_reaches_the_auto_hinter() {
        for file in crate::catalog().iter().flat_map(|i| i.files) {
            let fitted = for_auto_hinter(file.data);
            assert_eq!(fitted.len(), file.data.len());
            let font = skrifa::FontRef::new(&fitted).unwrap();
            if skrifa::raw::TableProvider::glyf(&font).is_ok() {
                use skrifa::MetadataProvider as _;
                assert!(!font.outline_glyphs().prefer_interpreter());
            }
        }
    }

    #[test]
    fn broken_or_foreign_bytes_stay_as_they_are() {
        let truncated = [0, 1, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, b'p', b'r'];
        for bytes in [&b""[..], b"OTTO", b"ttcf\0\0\0\0", &truncated] {
            assert!(matches!(for_auto_hinter(bytes), Cow::Borrowed(b) if b == bytes));
        }
    }
}
