//! Источник байт шрифта.

use std::path::PathBuf;
use std::sync::Arc;

use crate::error::FontError;

/// Откуда берутся байты шрифта.
#[derive(Clone)]
#[non_exhaustive]
pub enum FontSource {
    /// Встроенный файл каталога по `id` (имя cargo-фичи, `"ui-inter"`).
    /// Типизированные методы [`FontSet`](crate::FontSet) подставляют `id`
    /// сами; строка нужна для конфигураций из файла. Нет фичи — `NotCompiledIn`.
    Embedded(&'static str),
    /// Файл на диске: читается синхронно в `install` и проверяется разбором.
    File(PathBuf),
    /// Байты приложения (копии не делаются).
    Bytes(Arc<[u8]>),
    /// Статические байты приложения, например `include_bytes!`.
    Static(&'static [u8]),
}

/// Байты не печатаются (мегабайты шрифта в журнале), только их размер.
impl std::fmt::Debug for FontSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Embedded(id) => f.debug_tuple("Embedded").field(id).finish(),
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Bytes(bytes) => write!(f, "Bytes({} bytes)", bytes.len()),
            Self::Static(bytes) => write!(f, "Static({} bytes)", bytes.len()),
        }
    }
}

impl PartialEq for FontSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Embedded(a), Self::Embedded(b)) => a == b,
            (Self::File(a), Self::File(b)) => a == b,
            (Self::Bytes(a), Self::Bytes(b)) => Arc::ptr_eq(a, b),
            (Self::Static(a), Self::Static(b)) => std::ptr::eq(*a, *b),
            _ => false,
        }
    }
}

impl Eq for FontSource {}

/// Байты `.ttf`/`.otf` годятся для egui: epaint разбирает шрифт при первом
/// использовании и паникует на мусоре, поэтому проверяем заранее. Мало
/// открыть таблицу заголовков (усечённый файл её открывает): нужны разбираемые
/// `head`, `hhea`, `maxp` и `cmap`.
pub(crate) fn validate(bytes: &[u8], origin: impl FnOnce() -> String) -> Result<(), FontError> {
    use skrifa::raw::TableProvider as _;
    let check = || -> Result<(), String> {
        let font = skrifa::FontRef::new(bytes).map_err(|e| e.to_string())?;
        font.head().map_err(|e| format!("head: {e}"))?;
        font.hhea().map_err(|e| format!("hhea: {e}"))?;
        font.maxp().map_err(|e| format!("maxp: {e}"))?;
        font.cmap().map_err(|e| format!("cmap: {e}"))?;
        Ok(())
    };
    check().map_err(|message| FontError::Parse {
        origin: origin(),
        message,
    })
}
