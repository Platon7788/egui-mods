//! Необязательные системные шрифты по требованию: egui 0.37 `FontProvider`.
//!
//! Сначала спрашивается `egui_system_font_provider` (fontique, fallback ОС —
//! DirectWrite на Windows): он ищет шрифт по письму символа. Символы без
//! письма (`Common`: формы совместимости CJK U+FE30–FE4F, рамки, знаки) и
//! emoji он находит не всегда: у fontique для них только общие семейства, в
//! которые, например, Microsoft YaHei и Segoe UI Emoji не входят. На промах
//! перебираются [`FALLBACK_FAMILIES`] по cmap: подходит грань, у которой есть
//! глиф, который epaint умеет нарисовать (контур, COLR или растр). Основные,
//! иконочные и именованные семейства не трогаются.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use egui::epaint::text::{
    FallbackRequest, FontData, FontInsert, FontPriority, FontProvider, InsertFontFamily,
};
use fontique::{Collection, CollectionOptions, SourceCache, SourceCacheOptions};
use skrifa::MetadataProvider as _;

pub use egui_system_font_provider::SystemFontProvider;

/// Семейства, перебираемые по cmap после промаха fontique, по порядку: emoji
/// и символы, затем CJK (упрощённый, традиционный Han, японский, корейский),
/// затем остальные письма Windows. Отсутствующие в системе пропускаются.
pub const FALLBACK_FAMILIES: &[&str] = &[
    "Segoe UI Emoji",
    "Segoe UI Symbol",
    "Microsoft YaHei",
    "Microsoft JhengHei",
    "Yu Gothic",
    "Malgun Gothic",
    "SimSun",
    "Nirmala UI",
    "Ebrima",
    "Gadugi",
    "Segoe UI Historic",
    "Cambria Math",
];

/// Подключает системные шрифты к `ctx`: для символа, которого нет ни в одном
/// установленном шрифте (CJK, арабский, деванагари, emoji, формы совместимости
/// CJK, …), egui спросит ОС и допишет найденный шрифт в конец цепочки нужного
/// семейства.
///
/// Вызывать один раз на контекст, до или после своих шрифтов: провайдер
/// живёт отдельно от `FontDefinitions` и переживает полный
/// `Context::set_fonts`. Перечисление шрифтов ОС идёт в фоновых потоках с
/// момента вызова; первый запрос недостающего символа ждёт его конца. Файлы
/// отображаются в память, не копируются.
pub fn install(ctx: &egui::Context) {
    install_provider(ctx, SystemFontProvider::new());
}

/// То же с готовым провайдером, например [`SystemFontProvider::with_locale`]
/// для выбора между шрифтами одного письма (упрощённый/традиционный Han).
/// Перебор [`FALLBACK_FAMILIES`] добавляется поверх.
pub fn install_provider(ctx: &egui::Context, provider: SystemFontProvider) {
    ctx.add_font_provider(Arc::new(HostFontProvider::new(provider)));
}

/// `SystemFontProvider` плюс перебор [`FALLBACK_FAMILIES`] по cmap.
struct HostFontProvider {
    system: SystemFontProvider,
    fallback: Mutex<Fallback>,
}

enum Fallback {
    Loading(JoinHandle<Vec<Face>>),
    Ready(Vec<Face>),
}

/// Грань семейства из [`FALLBACK_FAMILIES`], отображённая в память.
struct Face {
    family: &'static str,
    blob: Arc<dyn AsRef<[u8]> + Send + Sync>,
    index: u32,
}

impl HostFontProvider {
    fn new(system: SystemFontProvider) -> Self {
        Self {
            system,
            fallback: Mutex::new(Fallback::Loading(std::thread::spawn(load_faces))),
        }
    }

    fn fallback_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let c = request.cluster.chars().next()?;
        let mut guard = self.fallback.lock().unwrap_or_else(|p| p.into_inner());
        if let Fallback::Loading(_) = &*guard {
            let Fallback::Loading(handle) =
                std::mem::replace(&mut *guard, Fallback::Ready(Vec::new()))
            else {
                unreachable!()
            };
            *guard = Fallback::Ready(handle.join().unwrap_or_default());
        }
        let Fallback::Ready(faces) = &*guard else {
            return None;
        };
        let face = faces.iter().find(|f| can_render(f, c))?;
        Some(FontInsert {
            name: format!("egui-host:{}:{}", face.family, face.index),
            data: FontData::from_blob(Arc::clone(&face.blob), face.index),
            families: vec![InsertFontFamily {
                family: request.family.clone(),
                priority: FontPriority::Lowest,
            }],
        })
    }
}

impl FontProvider for HostFontProvider {
    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        self.system
            .font_for(request)
            .or_else(|| self.fallback_for(request))
    }
}

/// Обычная грань каждого найденного семейства [`FALLBACK_FAMILIES`].
fn load_faces() -> Vec<Face> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let mut cache = SourceCache::new(SourceCacheOptions::default());
    FALLBACK_FAMILIES
        .iter()
        .filter_map(|&family| {
            let info = collection.family_by_name(family)?;
            let font = info.default_font()?;
            let (blob, _) = font.load(Some(&mut cache))?.into_raw_parts();
            Some(Face {
                family,
                blob,
                index: font.index(),
            })
        })
        .collect()
}

/// Есть ли у грани глиф для `c`, который epaint нарисует: контур, COLR или
/// растр (как в `egui_system_font_provider`).
fn can_render(face: &Face, c: char) -> bool {
    let Ok(font) = skrifa::FontRef::from_index((*face.blob).as_ref(), face.index) else {
        return false;
    };
    let Some(glyph) = font.charmap().map(c) else {
        return false;
    };
    if glyph == skrifa::GlyphId::NOTDEF {
        return false;
    }
    font.outline_glyphs().get(glyph).is_some()
        || font.color_glyphs().get(glyph).is_some()
        || font
            .bitmap_strikes()
            .glyph_for_size(skrifa::instance::Size::unscaled(), glyph)
            .is_some()
}

#[cfg(test)]
#[path = "fonts_tests.rs"]
mod tests;
