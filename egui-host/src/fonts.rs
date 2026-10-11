//! Необязательные системные CJK fallback: загрузка отдельно от UI, без замены
//! основных шрифтов. Покрытие контрольной строки не означает всего Unicode.

use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use skrifa::{FontRef, MetadataProvider};
use std::{io::Read, path::Path};

/// Контрольные Han (традиционные/упрощённые), Kana и Hangul символы.
pub const CJK_PROBE: &str = "測試汉语日本語あいうアイウ한글한국";
const MAX_FILE_BYTES: usize = 24 * 1024 * 1024;
const MAX_RETAINED_BYTES: usize = 64 * 1024 * 1024;
const MAX_READ_BYTES: usize = 128 * 1024 * 1024;
const CANDIDATES: &[&str] = &[
    "msyh.ttc",
    "msjh.ttc",
    "YuGothR.ttc",
    "meiryo.ttc",
    "msgothic.ttc",
    "malgun.ttf",
    "gulim.ttc",
    "simsun.ttc",
];

/// Установленный regular face (индекс 0 для TTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedFont {
    pub file_name: String,
    pub bytes: usize,
    /// Символы контрольной строки, поддержанные этим face.
    pub covered: String,
}

/// Почему кандидат не был использован.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontIssue {
    pub file_name: String,
    pub reason: String,
}

/// Наблюдаемый результат; отсутствие font pack не вызывает panic или download.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FontFallbackReport {
    pub loaded: Vec<LoadedFont>,
    pub skipped: Vec<FontIssue>,
    pub missing: String,
    pub retained_bytes: usize,
}

/// Подготовленные байты; [`Self::load`] можно вызывать до создания окна.
/// Вызывать [`Self::install`] после настройки основных/icon fonts, один раз
/// для контекста. После полного `Context::set_fonts` набор нужно установить снова.
pub struct SystemFontFallbacks {
    fonts: Vec<(String, Vec<u8>)>,
    report: FontFallbackReport,
}

impl SystemFontFallbacks {
    /// Читает только известные файлы из `%WINDIR%/Fonts`.
    #[must_use]
    pub fn load() -> Self {
        match std::env::var_os("WINDIR").filter(|p| !p.is_empty()) {
            Some(root) => Self::load_from_directory(&Path::new(&root).join("Fonts")),
            None => Self {
                fonts: Vec::new(),
                report: FontFallbackReport {
                    missing: CJK_PROBE.into(),
                    skipped: vec![FontIssue {
                        file_name: "WINDIR".into(),
                        reason: "Каталог Windows не определён".into(),
                    }],
                    ..Default::default()
                },
            },
        }
    }

    /// Явный каталог для packaged fonts или изолированных проверок.
    /// Максимум 24 МиБ на файл, 64 МиБ retained и 128 МиБ чтения за вызов.
    #[must_use]
    pub fn load_from_directory(directory: &Path) -> Self {
        let mut result = Self {
            fonts: Vec::new(),
            report: FontFallbackReport {
                missing: CJK_PROBE.into(),
                ..Default::default()
            },
        };
        let mut read_bytes = 0;
        for &name in CANDIDATES {
            if result.report.missing.is_empty() {
                break;
            }
            let limit = MAX_FILE_BYTES
                .min(MAX_RETAINED_BYTES - result.report.retained_bytes)
                .min((MAX_READ_BYTES - read_bytes).saturating_sub(1));
            let outcome =
                read_bounded(&directory.join(name), limit, &mut read_bytes).and_then(|bytes| {
                    let covered = coverage(&bytes)?;
                    if !result.report.missing.chars().any(|c| covered.contains(c)) {
                        return Err(std::io::Error::other(
                            "Нет новых символов контрольной строки",
                        ));
                    }
                    result.report.missing.retain(|c| !covered.contains(c));
                    result.report.retained_bytes += bytes.len();
                    result.report.loaded.push(LoadedFont {
                        file_name: name.into(),
                        bytes: bytes.len(),
                        covered,
                    });
                    result
                        .fonts
                        .push((format!("egui-host-system:{name}"), bytes));
                    Ok(())
                });
            if let Err(error) = outcome {
                result.report.skipped.push(FontIssue {
                    file_name: name.into(),
                    reason: error.to_string(),
                });
            }
        }
        result
    }

    #[must_use]
    pub fn report(&self) -> &FontFallbackReport {
        &self.report
    }

    /// Передаёт байты egui без копии. Основные шрифты/иконки/настройки темы
    /// сохраняются. Fallback добавляется в конец двух текстовых семейств.
    pub fn install(self, ctx: &egui::Context) -> FontFallbackReport {
        for (name, bytes) in self.fonts {
            ctx.add_font(FontInsert::new(
                &name,
                egui::FontData::from_owned(bytes),
                [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
                    .into_iter()
                    .map(|family| InsertFontFamily {
                        family,
                        priority: FontPriority::Lowest,
                    })
                    .collect(),
            ));
        }
        self.report
    }
}

fn coverage(bytes: &[u8]) -> std::io::Result<String> {
    let face = FontRef::from_index(bytes, 0)
        .map_err(|e| std::io::Error::other(format!("Некорректный regular font face: {e}")))?;
    let map = face.charmap();
    let outlines = face.outline_glyphs();
    Ok(CJK_PROBE
        .chars()
        .filter(|&c| {
            map.map(c)
                .is_some_and(|g| g.to_u32() != 0 && outlines.get(g).is_some())
        })
        .collect())
}

fn read_bounded(path: &Path, limit: usize, read_bytes: &mut usize) -> std::io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > limit as u64 {
        return Err(std::io::Error::other(
            "Размер/тип файла вне бюджета шрифтов",
        ));
    }
    let mut bytes = Vec::new();
    let read = file.take(limit as u64 + 1).read_to_end(&mut bytes);
    *read_bytes += bytes.len();
    read?;
    if bytes.is_empty() || bytes.len() > limit {
        return Err(std::io::Error::other(
            "Размер шрифта изменился за пределы бюджета",
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "fonts_tests.rs"]
mod tests;
