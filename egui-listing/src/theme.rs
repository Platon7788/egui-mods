//! Палитра листинга. Три пресета: `dark` (по умолчанию), `light`, `ida`.
//!
//! Цвета токенов подобраны по мотивам VS Code Dark+ (dark) и IDA (light /
//! ida): мнемоника — холодный синий, регистры — голубой, числа — зелёный,
//! символы — жёлтый/синий, строки — оранжевый/красный, комментарии —
//! приглушённый зелёный/серый.

use crate::types::TokenClass;
use egui::{Color32, FontFamily, FontId};
use egui_mods_core::overlay::OverlaySkin;

/// Единый акцент workspace (vtable/tabs/window).
pub const ACCENT: Color32 = Color32::from_rgb(88, 156, 240);

#[derive(Clone, Debug)]
pub struct ListingTheme {
    pub bg: Color32,
    pub fg: Color32,
    pub fg_dim: Color32,
    pub hair: Color32,
    pub accent: Color32,
    /// Имена и цвета шести слотов picker. Сохраненные Mark хранят реальный
    /// цвет: смена палитры сама по себе их не перекрашивает.
    pub mark_palette: [(&'static str, Color32); 6],
    /// Полупрозрачная заливка выделенных строк (поверх striping/hover).
    pub selection: Color32,
    pub hover: Color32,
    /// Строка курсора (клавиатурного).
    pub cursor_line: Color32,
    /// Чередующийся фон базовых блоков.
    pub block_alt: Color32,
    /// Фон под токенами symbol-highlight (hover).
    pub highlight: Color32,
    /// То же — «залипшая» подсветка (`Shift+H`).
    pub highlight_locked: Color32,
    /// Фон sticky header.
    pub sticky_bg: Color32,
    /// Фон char-selection внутри строки.
    pub char_selection: Color32,

    pub addr: Color32,
    pub bytes: Color32,
    pub mnemonic: Color32,
    pub register: Color32,
    pub immediate: Color32,
    pub address: Color32,
    pub symbol: Color32,
    pub string: Color32,
    pub keyword: Color32,
    /// Префикс инструкции (`rep`, `lock`).
    pub prefix: Color32,
    pub punct: Color32,
    pub comment: Color32,
    pub plain: Color32,
    /// Имя функции в заголовке + акцентная полоса.
    pub function: Color32,
    /// Метка базового блока `loc_XXXX:`.
    pub label: Color32,

    pub arrow: Color32,
    pub arrow_conditional: Color32,
    pub arrow_loop: Color32,
    pub arrow_active: Color32,
    pub bookmark: Color32,
    pub progress: Color32,
    /// Мнемоники передачи управления (`call`/`jmp`/`ret`/`jcc`) — при
    /// раскраске по категории (`knowledge`).
    pub mnemonic_flow: Color32,
    /// Inlay-теги: нейтральный / граница / предупреждение.
    pub tag: Color32,
    pub tag_boundary: Color32,
    pub tag_warning: Color32,

    /// Доля фона в цвете приглушённой строки (`Line::dim`): `0.0` — без
    /// изменений, `1.0` — сливается с фоном.
    pub dim_mix: f32,

    /// Скин оверлеев: панели xref/закладок/маркеров, goto, «копировать как»,
    /// плашка прогресса и контекстное меню (фон, текст, ошибки, крестик).
    /// Не зависит от `egui::Visuals` потребителя.
    pub overlay: OverlaySkin,

    /// Семейство шрифта — mono по определению листинга.
    pub font_family: FontFamily,
}

impl Default for ListingTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl ListingTheme {
    #[must_use]
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_gray(22),
            fg: Color32::from_gray(220),
            fg_dim: Color32::from_gray(140),
            hair: Color32::from_gray(46),
            accent: ACCENT,
            mark_palette: crate::types::MARK_PALETTE,
            selection: Color32::from_rgba_unmultiplied(88, 156, 240, 64),
            hover: Color32::from_white_alpha(7),
            cursor_line: Color32::from_white_alpha(22),
            block_alt: Color32::from_white_alpha(6),
            highlight: Color32::from_rgba_unmultiplied(255, 200, 60, 60),
            highlight_locked: Color32::from_rgba_unmultiplied(255, 150, 40, 96),
            sticky_bg: Color32::from_gray(34),
            char_selection: Color32::from_rgba_unmultiplied(88, 156, 240, 110),

            addr: Color32::from_gray(140),
            bytes: Color32::from_gray(115),
            mnemonic: Color32::from_rgb(86, 156, 214),
            register: Color32::from_rgb(156, 220, 254),
            immediate: Color32::from_rgb(181, 206, 168),
            address: Color32::from_rgb(220, 180, 120),
            symbol: Color32::from_rgb(220, 220, 170),
            string: Color32::from_rgb(206, 145, 120),
            keyword: Color32::from_rgb(197, 134, 192),
            prefix: Color32::from_rgb(197, 134, 192),
            punct: Color32::from_gray(190),
            comment: Color32::from_rgb(118, 168, 96),
            plain: Color32::from_gray(210),
            function: Color32::from_rgb(230, 215, 140),
            label: Color32::from_rgb(78, 201, 176),

            arrow: Color32::from_gray(140),
            arrow_conditional: Color32::from_rgb(210, 165, 80),
            arrow_loop: Color32::from_rgb(215, 105, 105),
            arrow_active: ACCENT,
            bookmark: Color32::from_rgb(230, 170, 40),
            progress: ACCENT,
            mnemonic_flow: Color32::from_rgb(226, 150, 90),
            tag: Color32::from_gray(120),
            tag_boundary: Color32::from_rgb(78, 160, 140),
            tag_warning: Color32::from_rgb(225, 110, 100),

            dim_mix: 0.5,
            overlay: OverlaySkin {
                bg: Color32::from_gray(34),
                border: Color32::from_gray(46),
                fg_dim: Color32::from_gray(140),
                field_bg: Color32::from_gray(22),
                hover_bg: Color32::from_gray(41),
                accent: ACCENT,
                ..OverlaySkin::dark()
            },
            font_family: FontFamily::Monospace,
        }
    }

    #[must_use]
    pub fn light() -> Self {
        Self {
            bg: Color32::from_gray(250),
            fg: Color32::from_gray(30),
            fg_dim: Color32::from_gray(110),
            hair: Color32::from_gray(222),
            accent: ACCENT,
            mark_palette: crate::types::MARK_PALETTE,
            selection: Color32::from_rgba_unmultiplied(88, 156, 240, 60),
            hover: Color32::from_black_alpha(7),
            cursor_line: Color32::from_black_alpha(14),
            block_alt: Color32::from_black_alpha(5),
            highlight: Color32::from_rgba_unmultiplied(255, 220, 0, 90),
            highlight_locked: Color32::from_rgba_unmultiplied(255, 170, 0, 120),
            sticky_bg: Color32::from_gray(240),
            char_selection: Color32::from_rgba_unmultiplied(88, 156, 240, 100),

            addr: Color32::from_gray(120),
            bytes: Color32::from_gray(140),
            mnemonic: Color32::from_rgb(0, 0, 180),
            register: Color32::from_rgb(0, 100, 140),
            immediate: Color32::from_rgb(0, 128, 0),
            address: Color32::from_rgb(140, 60, 0),
            symbol: Color32::from_rgb(20, 60, 200),
            string: Color32::from_rgb(160, 40, 40),
            keyword: Color32::from_rgb(120, 0, 120),
            prefix: Color32::from_rgb(120, 0, 120),
            punct: Color32::from_gray(60),
            comment: Color32::from_rgb(100, 120, 100),
            plain: Color32::from_gray(40),
            function: Color32::from_rgb(20, 60, 200),
            label: Color32::from_rgb(0, 110, 110),

            arrow: Color32::from_gray(100),
            arrow_conditional: Color32::from_rgb(180, 120, 20),
            arrow_loop: Color32::from_rgb(180, 60, 60),
            arrow_active: ACCENT,
            bookmark: Color32::from_rgb(210, 140, 0),
            progress: ACCENT,
            mnemonic_flow: Color32::from_rgb(180, 80, 20),
            tag: Color32::from_gray(140),
            tag_boundary: Color32::from_rgb(0, 120, 100),
            tag_warning: Color32::from_rgb(190, 50, 50),

            dim_mix: 0.5,
            overlay: OverlaySkin {
                bg: Color32::from_gray(240),
                border: Color32::from_gray(222),
                // Темнее `fg_dim` листинга (110 давал 4,47:1 на фоне 240), а
                // акцент — скина: `ACCENT` подписи под курсором на 232 — 2,4:1.
                fg_dim: Color32::from_gray(106),
                field_bg: Color32::from_gray(250),
                hover_bg: Color32::from_gray(232),
                ..OverlaySkin::light()
            },
            font_family: FontFamily::Monospace,
        }
    }

    /// Классическая палитра IDA на белом.
    #[must_use]
    pub fn ida() -> Self {
        Self {
            bg: Color32::WHITE,
            addr: Color32::from_gray(128),
            bytes: Color32::from_gray(128),
            mnemonic: Color32::from_rgb(0, 0, 128),
            register: Color32::from_rgb(0, 0, 0),
            immediate: Color32::from_rgb(0, 128, 0),
            address: Color32::from_rgb(128, 0, 0),
            symbol: Color32::from_rgb(0, 0, 255),
            string: Color32::from_rgb(0, 128, 128),
            keyword: Color32::from_rgb(128, 0, 128),
            prefix: Color32::from_rgb(128, 0, 128),
            punct: Color32::BLACK,
            comment: Color32::from_gray(128),
            plain: Color32::BLACK,
            function: Color32::from_rgb(0, 0, 255),
            label: Color32::from_rgb(0, 128, 128),
            cursor_line: Color32::from_rgba_unmultiplied(255, 255, 160, 120),
            ..Self::light()
        }
    }

    /// Цвет по классу токена.
    #[must_use]
    pub fn color_for(&self, class: TokenClass) -> Color32 {
        match class {
            TokenClass::Mnemonic => self.mnemonic,
            TokenClass::Register => self.register,
            TokenClass::Immediate => self.immediate,
            TokenClass::Address => self.address,
            TokenClass::Symbol => self.symbol,
            TokenClass::Label => self.label,
            TokenClass::String => self.string,
            TokenClass::Keyword => self.keyword,
            TokenClass::Prefix => self.prefix,
            TokenClass::Punct => self.punct,
            TokenClass::Comment => self.comment,
            TokenClass::Plain => self.plain,
        }
    }

    /// Шрифт листинга заданного размера.
    #[must_use]
    pub fn font(&self, size: f32) -> FontId {
        FontId::new(size, self.font_family.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [TokenClass; 12] = [
        TokenClass::Prefix,
        TokenClass::Mnemonic,
        TokenClass::Register,
        TokenClass::Immediate,
        TokenClass::Address,
        TokenClass::Symbol,
        TokenClass::Label,
        TokenClass::String,
        TokenClass::Keyword,
        TokenClass::Punct,
        TokenClass::Comment,
        TokenClass::Plain,
    ];

    #[test]
    fn theme_color_for_all_classes_nontransparent() {
        for t in [
            ListingTheme::dark(),
            ListingTheme::light(),
            ListingTheme::ida(),
        ] {
            for c in CLASSES {
                assert_eq!(t.color_for(c).a(), 255, "{c:?} прозрачный");
            }
        }
    }

    #[test]
    fn overlays_are_translucent() {
        let t = ListingTheme::dark();
        for c in [
            t.selection,
            t.hover,
            t.cursor_line,
            t.block_alt,
            t.highlight,
        ] {
            assert!(c.a() < 255, "оверлей должен быть полупрозрачным");
        }
    }
}
