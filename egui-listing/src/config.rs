//! Конфигурация виджета — всё, что относится к листингу целиком и не
//! меняется пользователем в рантайме (то, что меняется, живёт в
//! [`crate::ListingState`]: размер шрифта после Ctrl+wheel, скрытые
//! колонки).

use crate::types::AddrFormat;
pub use egui_mods_core::Selection;

/// Формат копирования в буфер обмена.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CopyFormat {
    /// Как на экране: `addr  bytes  code`.
    #[default]
    Line,
    /// Только адреса.
    Address,
    /// Только байты: `48 83 EC 28`.
    Bytes,
    /// Байты как C-массив: `0x48, 0x83, 0xEC, 0x28`.
    CArray,
    /// Мнемоника + операнды + комментарий (без адреса/байтов).
    Code,
    /// IDA-строка: `seg:addr\tbytes\tcode`.
    IdaLine,
    /// Чистая ассемблерная строка без комментария — для reassembly.
    Assembly,
}

impl CopyFormat {
    pub const ALL: [Self; 7] = [
        Self::Line,
        Self::Address,
        Self::Bytes,
        Self::CArray,
        Self::Code,
        Self::IdaLine,
        Self::Assembly,
    ];

    /// Подпись для меню «Copy as…».
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Line => "Строку(и)",
            Self::Address => "Адрес",
            Self::Bytes => "Байты",
            Self::CArray => "Байты как C-массив",
            Self::Code => "Код (мнемоника + операнды)",
            Self::IdaLine => "IDA-строку (tab-separated)",
            Self::Assembly => "Ассемблер без комментариев",
        }
    }
}

/// Конфигурация листинга.
#[derive(Clone, Debug)]
pub struct ListingConfig {
    /// Высота строки. `0.0` — авто: `font_size + 6`.
    pub row_h: f32,
    /// Базовый размер mono-шрифта. Пользовательский Ctrl+wheel хранится в
    /// state и имеет приоритет. Клампится в 9..=24; NaN/∞ — 13.
    pub font_size: f32,
    /// Число дорожек для xref-стрелок. Переполнение — в последнюю дорожку.
    pub arrow_lanes: usize,
    /// Ширина одной дорожки, px.
    pub arrow_lane_w: f32,
    pub addr_format: AddrFormat,
    /// Сколько байт показывать в колонке байтов; хвост — `+`.
    pub bytes_max: usize,
    /// Ширина колонки мнемоники в символах (паддинг пробелами).
    pub mnemonic_width: usize,
    /// Колонка (в символах от начала код-части), с которой начинается
    /// `; комментарий`. Если операнды длиннее — минимум 2 пробела.
    pub comment_column: usize,
    pub selection: Selection,
    pub keyboard_nav: bool,
    /// Разрешить редактирование комментария (`;`) и rename (`N`).
    pub editable: bool,
    pub copy_to_clipboard: bool,
    /// Формат по `Ctrl+C`.
    pub default_copy: CopyFormat,
    /// Догонять хвост при росте числа строк, если пользователь был на дне.
    pub auto_scroll_on_append: bool,
    /// Чередовать фон базовых блоков.
    pub block_striping: bool,
    /// Прилипающий заголовок функции сверху body.
    pub sticky_header: bool,
    /// Ctrl+wheel меняет размер шрифта (9..=24), Ctrl+0 сбрасывает.
    pub font_zoom: bool,
    /// Двойной клик по токену со ссылкой — переход.
    pub follow_on_double_click: bool,
    /// Глубина истории переходов.
    pub history_cap: usize,
    /// Рисовать `line_mark` источника в гаттере.
    pub show_gutter_marks: bool,
    /// Подсвечивать строку под курсором мыши.
    pub hover: bool,
    /// Забирать клавиатурный фокус при движении мыши над листингом, если
    /// фокус не у текстового поля — чтобы хоткеи работали сразу после
    /// запуска и после клика по кнопке/чекбоксу тулбара, без клика в
    /// листинг.
    pub auto_focus: bool,
    /// Рисовать встроенное контекстное меню по правому клику. `false` —
    /// только событие `ListingEvents::context`, меню — на стороне
    /// приложения.
    pub context_menu: bool,
    /// Горизонтальная прокрутка код-части (Shift+wheel, тонкая полоса
    /// внизу), когда строки шире окна.
    pub horizontal_scroll: bool,
    /// Прокрутка целыми строками: колесо накапливается дробно, рисуем по
    /// целой строке — текст на целых пикселях, без мыла (как IDA).
    pub snap_scroll: bool,
    /// Переносить длинные строки [`crate::LineKind::Comment`] по границе
    /// слов, чтобы одна баннерная строка не разворачивала весь виджет по
    /// горизонтали (типовой кейс — многоабзацный `; PE0064: scanned …`).
    /// Продолжение печатается под ведущим `;`. Инструкции и данные wrap
    /// не получают — там строки короткие, а стабильная одна-строка-на-адрес
    /// раскладка важнее.
    pub wrap_comments: bool,
    /// Рисовать inlay-теги строк (`ListingSource::line_tag` / `knowledge`).
    pub line_tags: bool,
    /// Показывать подсказки при задержке наведения (`ListingSource::hint`
    /// / `knowledge`).
    pub tooltips: bool,
    /// Задержка до подсказки, с.
    pub tooltip_delay: f32,
    /// Семантический слой `disasm-knowledge`: описания мнемоник, роли
    /// регистров, детекторы идиом/границ/anti-disasm/компилятора —
    /// в подсказках и inlay-тегах без участия источника.
    #[cfg(feature = "knowledge")]
    pub knowledge: Option<crate::knowledge::Knowledge>,
}

impl Default for ListingConfig {
    fn default() -> Self {
        Self {
            row_h: 0.0,
            font_size: 13.0,
            arrow_lanes: 4,
            arrow_lane_w: 5.0,
            addr_format: AddrFormat::Compact,
            bytes_max: 8,
            mnemonic_width: 8,
            comment_column: 40,
            selection: Selection::Multi,
            keyboard_nav: true,
            editable: true,
            copy_to_clipboard: true,
            default_copy: CopyFormat::Line,
            auto_scroll_on_append: false,
            block_striping: true,
            sticky_header: true,
            font_zoom: true,
            follow_on_double_click: true,
            history_cap: 100,
            show_gutter_marks: true,
            hover: true,
            auto_focus: true,
            context_menu: true,
            horizontal_scroll: true,
            snap_scroll: true,
            wrap_comments: false,
            line_tags: true,
            tooltips: true,
            tooltip_delay: 0.4,
            #[cfg(feature = "knowledge")]
            knowledge: None,
        }
    }
}

impl ListingConfig {
    /// Эффективная высота строки для заданного размера шрифта. Явная
    /// `row_h` не может быть меньше `font_size + 2` — иначе строки
    /// наезжают друг на друга. Нечисловая/бесконечная `row_h` — как `0.0`
    /// (авто).
    #[must_use]
    pub fn row_height(&self, font_size: f32) -> f32 {
        if self.row_h.is_finite() && self.row_h > 0.0 {
            self.row_h.max((font_size + 2.0).round())
        } else {
            (font_size + 6.0).round()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_default_sane() {
        let c = ListingConfig::default();
        assert!(c.mnemonic_width >= 4);
        assert!(c.comment_column > c.mnemonic_width);
        assert!(c.arrow_lanes >= 1);
        assert_eq!(c.row_height(13.0), 19.0);
        assert_eq!(
            ListingConfig {
                row_h: 22.0,
                ..Default::default()
            }
            .row_height(13.0),
            22.0
        );
        assert_eq!(
            ListingConfig {
                row_h: 8.0,
                ..Default::default()
            }
            .row_height(13.0),
            15.0,
            "row_h меньше шрифта клампится"
        );
        for bad in [f32::NAN, f32::INFINITY] {
            assert_eq!(
                ListingConfig {
                    row_h: bad,
                    ..Default::default()
                }
                .row_height(13.0),
                19.0,
                "row_h = {bad} — авто"
            );
        }
    }

    #[test]
    fn copy_format_labels_unique() {
        let mut seen = std::collections::HashSet::new();
        for f in CopyFormat::ALL {
            assert!(seen.insert(f.label()), "дубликат подписи {f:?}");
        }
    }
}
