//! Необязательные системные шрифты по требованию: egui 0.37 `FontProvider`
//! из `egui_system_font_provider` (fontique, fallback самой ОС — DirectWrite
//! на Windows). Основные, иконочные и именованные семейства не трогаются.

use std::sync::Arc;

pub use egui_system_font_provider::SystemFontProvider;

/// Подключает системные шрифты к `ctx`: для символа, которого нет ни в одном
/// установленном шрифте (CJK, арабский, деванагари, …), egui спросит ОС и
/// допишет найденный шрифт в конец цепочки нужного семейства.
///
/// Вызывать один раз на контекст, до или после своих шрифтов: провайдер
/// живёт отдельно от `FontDefinitions` и переживает полный
/// `Context::set_fonts`. Перечисление шрифтов ОС идёт в фоновом потоке
/// с момента вызова; первый запрос недостающего символа ждёт его конца.
/// Файлы отображаются в память, не копируются. Цветные emoji fontique
/// пока пропускает (epaint их не рисует).
pub fn install(ctx: &egui::Context) {
    install_provider(ctx, SystemFontProvider::new());
}

/// То же с готовым провайдером, например [`SystemFontProvider::with_locale`]
/// для выбора между шрифтами одного письма (упрощённый/традиционный Han).
pub fn install_provider(ctx: &egui::Context, provider: SystemFontProvider) {
    ctx.add_font_provider(Arc::new(provider));
}

#[cfg(test)]
#[path = "fonts_tests.rs"]
mod tests;
