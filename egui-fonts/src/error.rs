//! Ошибки установки шрифтов.

use std::fmt;
use std::path::PathBuf;

/// Почему набор шрифтов не удалось установить. Ошибки возвращаются значением,
/// паник нет; при любой ошибке контекст не меняется (установка атомарна).
#[derive(Debug)]
#[non_exhaustive]
pub enum FontError {
    /// Запрошена возможность, не включённая cargo-фичей: встроенный шрифт с
    /// таким `id`, `system-fonts` или `icons`.
    NotCompiledIn {
        /// Имя фичи или `id` шрифта каталога.
        what: String,
    },
    /// Файл шрифта не прочитан.
    Io {
        /// Путь, который читали.
        path: PathBuf,
        /// Причина.
        source: std::io::Error,
    },
    /// Байты не разбираются как шрифт (`.ttf`/`.otf`, не коллекция).
    Parse {
        /// Откуда байты: путь файла или роль.
        origin: String,
        /// Сообщение разборщика.
        message: String,
    },
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotCompiledIn { what } => {
                write!(f, "`{what}` is not compiled in (enable the cargo feature)")
            }
            Self::Io { path, source } => write!(f, "cannot read font {}: {source}", path.display()),
            Self::Parse { origin, message } => write!(f, "invalid font data ({origin}): {message}"),
        }
    }
}

impl std::error::Error for FontError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
