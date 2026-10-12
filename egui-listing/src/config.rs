//! Конфигурация виджета — всё, что относится к листингу целиком и не
//! меняется пользователем в рантайме (то, что меняется, живёт в
//! [`crate::ListingState`]: размер шрифта после Ctrl+wheel, скрытые
//! колонки).

use crate::types::AddrFormat;
pub use egui_mods_core::Selection;
use egui_mods_core::sanitize::{clamp_or, positive_or};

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

    /// Формат берёт байты строки (пустой результат у источника без байтов).
    #[must_use]
    pub const fn needs_bytes(self) -> bool {
        matches!(self, Self::Bytes | Self::CArray | Self::IdaLine)
    }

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
///
/// Виджет и публичный кэш используют [`Self::normalized`] перед вычислениями;
/// числовые пределы и значения замены описаны там. Текст источника не усекается.
#[derive(Clone, Debug)]
pub struct ListingConfig {
    /// Высота строки. `0.0` — авто: `font_size + 6`.
    pub row_h: f32,
    /// Базовый размер mono-шрифта. Пользовательский Ctrl+wheel хранится в
    /// state и имеет приоритет. Клампится в 9..=24; NaN/∞ — 13.
    pub font_size: f32,
    /// Число дорожек для xref-стрелок. Переполнение — в последнюю дорожку.
    pub arrow_lanes: usize,
    /// Ширина одной дорожки в логических точках egui.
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
    /// Какие пункты показывать в меню «Копировать как» (`Ctrl+Shift+C` и
    /// контекстное меню); по умолчанию — все ([`CopyFormat::ALL`]). Сюда не
    /// входит `default_copy` (`Ctrl+C` работает независимо). Форматы с байтами
    /// ([`CopyFormat::needs_bytes`]) скрываются автоматически при
    /// `bytes_max == 0` — см. [`Self::menu_copy_formats`].
    pub copy_formats: &'static [CopyFormat],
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
    /// Бюджеты фоновых порций копирования и массовых маркеров.
    pub bulk_limits: crate::bulk::BulkLimits,
    /// Периодический опрос источника без собственного уведомления о новых
    /// данных. None — событийный режим; Some ограничивается 16 мс..=60 с.
    /// Работает и при пустом источнике/отсутствующем прогрессе анализа.
    pub source_poll_interval: Option<std::time::Duration>,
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
            copy_formats: &CopyFormat::ALL,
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
            bulk_limits: crate::bulk::BulkLimits::default(),
            source_poll_interval: None,
            #[cfg(feature = "knowledge")]
            knowledge: None,
        }
    }
}

impl ListingConfig {
    /// Максимальная ширина колонок мнемоники и комментария в символах.
    pub const MAX_COLUMN_CHARS: usize = 4096;
    /// Максимум байтов в экранной колонке; Bytes/CArray берут исходные байты.
    pub const MAX_VISIBLE_BYTES: usize = 256;
    /// Максимальное число дорожек, согласованное с упаковщиком стрелок.
    pub const MAX_ARROW_LANES: usize = 255;
    /// Максимальная ширина одной дорожки в логических точках egui.
    pub const MAX_ARROW_LANE_WIDTH: f32 = 256.0;
    /// Максимальная базовая высота строки в логических точках egui.
    pub const MAX_ROW_HEIGHT: f32 = 4096.0;
    /// Максимальная задержка подсказки в секундах: одни сутки.
    pub const MAX_TOOLTIP_DELAY: f32 = 86400.0;
    /// Максимальная глубина истории переходов.
    pub const MAX_HISTORY_CAP: usize = 16384;

    /// Копия с ограниченными числовыми параметрами для вычислений виджета.
    ///
    /// Шрифт ограничивается диапазоном 9..=24 (NaN/∞ → 13), высота строки —
    /// 0..=4096 (NaN/∞ → авто), ширина дорожки — 0..=256 (NaN/∞ → 5),
    /// задержка подсказки — 0..=86400 (NaN/∞ → 0.4). Число дорожек —
    /// 1..=255, история — 1..=16384, экранные байты — 0..=256,
    /// колонки мнемоники и комментария — 0..=4096, цифры сегментного
    /// адреса — 1..=16. Разрешенные нулевые значения сохраняются.
    /// Опциональный период опроса источника — 16 мс..=60 с.
    ///
    /// Остальные настройки сохраняются; исходный конфиг не меняется.
    /// Повторная нормализация дает тот же результат.
    #[must_use]
    pub fn normalized(&self) -> Self {
        let mut cfg = self.clone();
        cfg.font_size = clamp_or(cfg.font_size, 9.0, 24.0, 13.0);
        cfg.row_h = clamp_or(cfg.row_h, 0.0, Self::MAX_ROW_HEIGHT, 0.0);
        cfg.arrow_lanes = cfg.arrow_lanes.clamp(1, Self::MAX_ARROW_LANES);
        cfg.arrow_lane_w = clamp_or(cfg.arrow_lane_w, 0.0, Self::MAX_ARROW_LANE_WIDTH, 5.0);
        cfg.bytes_max = cfg.bytes_max.min(Self::MAX_VISIBLE_BYTES);
        cfg.mnemonic_width = cfg.mnemonic_width.min(Self::MAX_COLUMN_CHARS);
        cfg.comment_column = cfg.comment_column.min(Self::MAX_COLUMN_CHARS);
        cfg.tooltip_delay = clamp_or(cfg.tooltip_delay, 0.0, Self::MAX_TOOLTIP_DELAY, 0.4);
        cfg.bulk_limits = cfg.bulk_limits.normalized();
        cfg.source_poll_interval = cfg.source_poll_interval.map(|interval| {
            interval.clamp(
                std::time::Duration::from_millis(16),
                std::time::Duration::from_secs(60),
            )
        });
        cfg.history_cap = cfg.history_cap.clamp(1, Self::MAX_HISTORY_CAP);
        if let AddrFormat::SegOffset { hex_digits } = &mut cfg.addr_format {
            *hex_digits = (*hex_digits).clamp(1, 16);
        }
        cfg
    }

    /// Форматы, которые показывает меню «Копировать как»: [`Self::copy_formats`]
    /// без форматов с байтами, если колонка байтов выключена
    /// (`bytes_max == 0`). Порядок — как в `copy_formats`, дубликаты убираются.
    pub fn menu_copy_formats(&self) -> impl Iterator<Item = CopyFormat> + '_ {
        let no_bytes = self.bytes_max == 0;
        self.copy_formats
            .iter()
            .enumerate()
            .filter(move |&(i, f)| {
                !(no_bytes && f.needs_bytes()) && !self.copy_formats[..i].contains(f)
            })
            .map(|(_, &f)| f)
    }

    /// Эффективная высота строки для заданного размера шрифта. Явная
    /// `row_h` не может быть меньше `font_size + 2` — иначе строки
    /// наезжают друг на друга. Нечисловая/бесконечная `row_h` — как `0.0`
    /// (авто). Высота ограничена [`Self::MAX_ROW_HEIGHT`]; нечисловой,
    /// бесконечный или неположительный размер шрифта заменяется на 13.
    /// Слишком большой шрифт ограничивается так, чтобы авто-высота с
    /// отступом 6 оставалась в допустимом диапазоне.
    #[must_use]
    pub fn row_height(&self, font_size: f32) -> f32 {
        let font_size = positive_or(font_size, 13.0).min(Self::MAX_ROW_HEIGHT - 6.0);
        let row_h = clamp_or(self.row_h, 0.0, Self::MAX_ROW_HEIGHT, 0.0);
        if row_h > 0.0 {
            row_h.max((font_size + 2.0).round())
        } else {
            (font_size + 6.0).round()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_polling_is_optional_and_has_finite_scheduling_bounds() {
        use std::time::Duration;
        assert!(
            ListingConfig::default()
                .normalized()
                .source_poll_interval
                .is_none()
        );
        for (input, expected) in [
            (Duration::ZERO, Duration::from_millis(16)),
            (Duration::from_millis(250), Duration::from_millis(250)),
            (Duration::MAX, Duration::from_secs(60)),
        ] {
            let cfg = ListingConfig {
                source_poll_interval: Some(input),
                ..Default::default()
            };
            assert_eq!(cfg.normalized().source_poll_interval, Some(expected));
        }
    }

    #[test]
    fn normalization_preserves_normal_settings() {
        let default = ListingConfig::default();
        let custom = ListingConfig {
            row_h: 27.5,
            font_size: 18.5,
            arrow_lanes: 17,
            arrow_lane_w: 12.5,
            addr_format: AddrFormat::SegOffset { hex_digits: 8 },
            bytes_max: 31,
            mnemonic_width: 20,
            comment_column: 100,
            selection: Selection::None,
            keyboard_nav: false,
            editable: false,
            copy_to_clipboard: false,
            default_copy: CopyFormat::Assembly,
            copy_formats: &[CopyFormat::Code, CopyFormat::Line],
            auto_scroll_on_append: true,
            block_striping: false,
            sticky_header: false,
            font_zoom: false,
            follow_on_double_click: false,
            history_cap: 1000,
            show_gutter_marks: false,
            hover: false,
            auto_focus: false,
            context_menu: false,
            horizontal_scroll: false,
            snap_scroll: false,
            wrap_comments: true,
            line_tags: false,
            tooltips: false,
            tooltip_delay: 3.5,
            bulk_limits: crate::bulk::BulkLimits::default(),
            source_poll_interval: Some(std::time::Duration::from_millis(250)),
            #[cfg(feature = "knowledge")]
            knowledge: Some(crate::knowledge::Knowledge::default()),
        };
        for cfg in [default, custom] {
            // У конфига нет PartialEq; Debug включает все поля, в том числе knowledge.
            assert_eq!(format!("{cfg:?}"), format!("{:?}", cfg.normalized()));
        }
    }

    #[test]
    fn normalization_preserves_allowed_zeroes() {
        let cfg = ListingConfig {
            row_h: 0.0,
            arrow_lane_w: 0.0,
            arrow_lanes: 0,
            bytes_max: 0,
            mnemonic_width: 0,
            comment_column: 0,
            tooltip_delay: 0.0,
            history_cap: 0,
            addr_format: AddrFormat::SegOffset { hex_digits: 0 },
            ..Default::default()
        }
        .normalized();
        assert_eq!(cfg.row_h, 0.0);
        assert_eq!(cfg.arrow_lane_w, 0.0);
        assert_eq!(cfg.bytes_max, 0);
        assert_eq!(cfg.mnemonic_width, 0);
        assert_eq!(cfg.comment_column, 0);
        assert_eq!(cfg.tooltip_delay, 0.0);
        assert_eq!(cfg.arrow_lanes, 1);
        assert_eq!(cfg.history_cap, 1);
        assert_eq!(cfg.addr_format, AddrFormat::SegOffset { hex_digits: 1 });
    }

    #[test]
    fn normalization_bounds_hostile_numbers_and_is_idempotent() {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, f32::MAX] {
            let raw = ListingConfig {
                row_h: value,
                font_size: value,
                arrow_lanes: usize::MAX,
                arrow_lane_w: value,
                bytes_max: usize::MAX,
                mnemonic_width: usize::MAX,
                comment_column: usize::MAX,
                tooltip_delay: value,
                history_cap: usize::MAX,
                addr_format: AddrFormat::SegOffset {
                    hex_digits: u8::MAX,
                },
                ..Default::default()
            };
            let cfg = raw.normalized();
            assert_eq!(cfg.arrow_lanes, 255);
            assert_eq!(cfg.bytes_max, 256);
            assert_eq!(cfg.mnemonic_width, 4096);
            assert_eq!(cfg.comment_column, 4096);
            assert_eq!(cfg.history_cap, 16384);
            assert_eq!(cfg.addr_format, AddrFormat::SegOffset { hex_digits: 16 });
            assert_eq!(format!("{cfg:?}"), format!("{:?}", cfg.normalized()));
            if !value.is_finite() {
                assert_eq!(cfg.row_h, 0.0);
                assert_eq!(cfg.font_size, 13.0);
                assert_eq!(cfg.arrow_lane_w, 5.0);
                assert_eq!(cfg.tooltip_delay, 0.4);
            } else if value < 0.0 {
                assert_eq!(cfg.row_h, 0.0);
                assert_eq!(cfg.font_size, 9.0);
                assert_eq!(cfg.arrow_lane_w, 0.0);
                assert_eq!(cfg.tooltip_delay, 0.0);
            } else {
                assert_eq!(cfg.row_h, 4096.0);
                assert_eq!(cfg.font_size, 24.0);
                assert_eq!(cfg.arrow_lane_w, 256.0);
                assert_eq!(cfg.tooltip_delay, 86400.0);
            }
        }
    }

    #[test]
    fn row_height_handles_raw_font_and_height_inputs() {
        let auto = ListingConfig::default();
        for font in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
            assert_eq!(auto.row_height(font), 19.0);
        }
        assert_eq!(auto.row_height(30.0), 36.0);
        assert_eq!(auto.row_height(f32::MAX), 4096.0);
        for row_h in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.0,
            0.0,
            f32::MAX,
        ] {
            let cfg = ListingConfig {
                row_h,
                ..Default::default()
            };
            for font in [f32::NAN, f32::INFINITY, -1.0, 0.0, 13.0, f32::MAX] {
                let height = cfg.row_height(font);
                assert!(height.is_finite());
                assert!((1.0..=4096.0).contains(&height));
            }
            assert_eq!(
                cfg.row_height(13.0),
                if row_h == f32::MAX { 4096.0 } else { 19.0 }
            );
        }
    }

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
