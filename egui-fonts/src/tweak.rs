//! Стартовые вертикальные поправки запасных шрифтов (Ruling R5).
//!
//! egui ставит глиф запасной грани по центру высоты строки основной, а не по
//! базовой линии. Сдвиг базовой линии в долях кегля посчитан по `hhea` файлов
//! для основных Inter (пропорциональный) и JetBrains Mono (моноширинный);
//! компенсация — `FontTweak::y_offset_factor = −сдвиг`. Это стартовые числа
//! (баланс базовых линий, не оптический центр): окончательные — по скриншотам
//! демо. `scale` не трогаем (1,0): он меняет и высоту строки; отношение высот
//! заглавных (иврит 1,02, деванагари 1,17, символы 2 — 0,77 и т. д.) — справка
//! для ручной подгонки, а не значение по умолчанию. Для TC/JP/KR взято число SC
//! (измерялся только он; метрики `hhea` у региональных Noto CJK общие).

use egui::epaint::text::FontTweak;

/// Поправка запасной грани для двух классов основного шрифта.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tweak {
    /// `y_offset_factor` под пропорциональное семейство (основа — Inter).
    pub y_ui: f32,
    /// `y_offset_factor` под моноширинное семейство (основа — JetBrains Mono).
    pub y_mono: f32,
    /// `scale` (по умолчанию 1,0).
    pub scale: f32,
}

impl Tweak {
    /// Без поправки.
    pub const NONE: Self = Self::new(0.0, 0.0);

    /// Поправки под пропорциональное и моноширинное семейство.
    #[must_use]
    pub const fn new(y_ui: f32, y_mono: f32) -> Self {
        Self {
            y_ui,
            y_mono,
            scale: 1.0,
        }
    }

    /// Готовый `FontTweak` для грани в моноширинном или обычном семействе.
    #[must_use]
    pub fn font_tweak(self, mono: bool) -> FontTweak {
        FontTweak {
            scale: self.scale,
            y_offset_factor: if mono { self.y_mono } else { self.y_ui },
            ..FontTweak::default()
        }
    }
}

/// Стартовая поправка встроенного шрифта по `id` каталога. Нет в таблице R5
/// (армянский, грузинский, бенгальский, тамильский не измерялись) — без поправки.
#[must_use]
pub fn start_for(id: &str) -> Tweak {
    match id {
        "script-hebrew" => Tweak::new(-0.024, -0.028),
        "script-arabic" => Tweak::new(0.046, 0.042),
        "script-devanagari" => Tweak::new(0.120, 0.116),
        "script-thai" => Tweak::new(0.058, 0.054),
        "cjk-sc" | "cjk-tc" | "cjk-jp" | "cjk-kr" => Tweak::new(-0.072, -0.076),
        "symbols" => Tweak::new(-0.091, -0.095),
        "symbols2" => Tweak::new(0.144, 0.141),
        "math" => Tweak::new(0.041, 0.037),
        "nerd" => Tweak::new(0.064, 0.060),
        "emoji-mono" | "emoji-color" | "emoji-color-flags" => Tweak::new(0.022, 0.018),
        _ => Tweak::NONE,
    }
}
