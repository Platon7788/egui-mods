//! Настраиваемые цвета редактора и синтаксиса.

use crate::token::TokenKind;
use egui::Color32;

/// Цвета классов токенов. Независимы от темы приложения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxColors {
    /// Обычный текст, идентификаторы и промежутки между токенами.
    pub plain: Color32,
    /// Ключевые слова.
    pub keyword: Color32,
    /// Типы и lifetime.
    pub type_name: Color32,
    /// Строковые и символьные литералы.
    pub string: Color32,
    /// Числа.
    pub number: Color32,
    /// Комментарии, в том числе документационные.
    pub comment: Color32,
    /// Атрибуты, ключи, заголовки и макросы.
    pub attribute: Color32,
    /// Операторы.
    pub operator: Color32,
    /// Пунктуация.
    pub punctuation: Color32,
}

impl SyntaxColors {
    /// Цвет класса токена.
    pub fn color(&self, kind: TokenKind) -> Color32 {
        match kind {
            TokenKind::Keyword => self.keyword,
            TokenKind::TypeName | TokenKind::Lifetime => self.type_name,
            TokenKind::String | TokenKind::CharLit | TokenKind::HexPrintable => self.string,
            TokenKind::Number => self.number,
            TokenKind::Comment | TokenKind::DocComment => self.comment,
            TokenKind::Attribute | TokenKind::MacroCall | TokenKind::HexFF => self.attribute,
            TokenKind::Operator | TokenKind::HexNull => self.operator,
            TokenKind::Punctuation => self.punctuation,
            TokenKind::Identifier
            | TokenKind::Whitespace
            | TokenKind::HexDefault => self.plain,
        }
    }
}

/// Все цвета и геометрия внешней рамки редактора.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorTheme {
    pub background: Color32,
    pub gutter_background: Color32,
    pub gutter_text: Color32,
    pub border: Color32,
    pub selection: Color32,
    pub cursor: Color32,
    pub current_line: Color32,
    pub search_match: Color32,
    pub error: Color32,
    pub warning: Color32,
    pub breakpoint: Color32,
    pub corner_radius: u8,
    pub syntax: SyntaxColors,
}

impl Default for EditorTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl EditorTheme {
    /// Тёмный пресет.
    pub fn dark() -> Self {
        Self {
            background: Color32::from_rgb(24, 27, 32),
            gutter_background: Color32::from_rgb(29, 33, 39),
            gutter_text: Color32::from_gray(145),
            border: Color32::from_gray(65),
            selection: Color32::from_rgb(42, 72, 110),
            cursor: Color32::from_gray(235),
            current_line: Color32::from_white_alpha(12),
            search_match: Color32::from_rgba_unmultiplied(220, 175, 60, 65),
            error: Color32::from_rgb(245, 105, 105),
            warning: Color32::from_rgb(225, 190, 85),
            breakpoint: Color32::from_rgb(240, 85, 85),
            corner_radius: 5,
            syntax: SyntaxColors {
                plain: Color32::from_rgb(220, 225, 232),
                keyword: Color32::from_rgb(198, 143, 225),
                type_name: Color32::from_rgb(110, 200, 210),
                string: Color32::from_rgb(165, 205, 145),
                number: Color32::from_rgb(225, 185, 120),
                comment: Color32::from_rgb(137, 155, 135),
                attribute: Color32::from_rgb(220, 205, 135),
                operator: Color32::from_rgb(235, 155, 125),
                punctuation: Color32::from_rgb(185, 193, 207),
            },
        }
    }

    /// Светлый пресет с цветами синтаксиса на светлом фоне.
    pub fn light() -> Self {
        Self {
            background: Color32::from_rgb(250, 251, 253),
            gutter_background: Color32::from_rgb(240, 242, 246),
            gutter_text: Color32::from_gray(100),
            border: Color32::from_gray(190),
            selection: Color32::from_rgb(185, 215, 245),
            cursor: Color32::from_gray(30),
            current_line: Color32::from_black_alpha(8),
            search_match: Color32::from_rgba_unmultiplied(200, 145, 20, 60),
            syntax: SyntaxColors {
                plain: Color32::from_rgb(35, 40, 50),
                keyword: Color32::from_rgb(115, 40, 145),
                type_name: Color32::from_rgb(0, 100, 120),
                string: Color32::from_rgb(45, 110, 40),
                number: Color32::from_rgb(140, 85, 20),
                comment: Color32::from_rgb(90, 110, 85),
                attribute: Color32::from_rgb(115, 90, 10),
                operator: Color32::from_rgb(150, 55, 30),
                punctuation: Color32::from_rgb(75, 80, 95),
            },
            ..Self::dark()
        }
    }
}
