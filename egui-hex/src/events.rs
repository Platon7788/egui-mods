//! События кадра, цели контекстного меню, подсказки.

use std::ops::Range;

use egui::Pos2;

use crate::regions::RegionId;

/// Колонка виджета.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Column {
    #[default]
    Data,
    Text,
}

/// Куда пришёл правый клик.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum HexTarget {
    /// Байт (адрес) в колонке данных/текста и верхний регион в нём.
    Byte {
        addr: u64,
        region: Option<RegionId>,
    },
    /// Адресная колонка — адрес начала строки.
    Address(u64),
    /// Overview-полоса — адрес под курсором.
    Overview(u64),
    Header,
    /// Пустое место (за концом данных).
    Empty,
}

/// Что произошло за кадр. Адреса — абсолютные (`base + offset`).
#[derive(Clone, Debug, Default)]
pub struct HexEvents {
    /// Курсор переместился (новый адрес).
    pub cursor_moved: Option<u64>,
    pub selection_changed: bool,
    /// Оверлей патчей изменился (правка, откат, undo/redo, вставка).
    pub patches_changed: bool,
    /// Enter на байте.
    pub activated: Option<u64>,
    pub double_clicked: Option<(u64, Column)>,
    pub hovered: Option<u64>,
    /// ПКМ: цель и экранная позиция курсора.
    pub context: Option<(HexTarget, Pos2)>,
    /// Запрос перехода по указателю (Enter/клик на детектированном
    /// указателе, кнопка в инспекторе). Значение — целевой адрес.
    pub follow: Option<u64>,
    /// Goto на адрес вне источника — потребитель может перезакрепить окно.
    pub goto_out_of_range: Option<u64>,
    /// Совершён переход (goto/история/поиск/закладка) — на адрес.
    pub navigated: Option<u64>,
    /// Видимый диапазон строк изменился: новые адреса `[начало первой
    /// строки, конец последней)` — для обратной синхронизации (листинг
    /// следует за hex-видом).
    pub viewport_changed: Option<Range<u64>>,
    /// Задача поиска завершилась в этом кадре.
    pub search_finished: bool,
    /// Что-то скопировано в буфер.
    pub copied: bool,
    /// Копирование обрезано до `HexConfig::copy_limit` (в буфере — начало).
    pub copy_truncated: bool,
    /// Вставка отклонена целиком: больше `HexConfig::paste_limit` или
    /// содержит символ, непредставимый в кодировке текста.
    pub paste_rejected: bool,
    pub bookmarks_changed: bool,
    /// Строк нарисовано.
    pub shown_rows: usize,
}

/// События инспектора.
#[derive(Clone, Debug, Default)]
pub struct InspectorEvents {
    /// Переход по значению-указателю.
    pub follow: Option<u64>,
    pub copied: bool,
}

/// Вид строки подсказки.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum HintKind {
    Title,
    Text,
    Dim,
    Warning,
}

/// Одна строка подсказки.
#[derive(Clone, Debug)]
pub struct HintLine {
    pub kind: HintKind,
    pub text: String,
}

/// Подсказка при наведении (стандартные строки + `HexView::hint`).
#[derive(Clone, Debug, Default)]
pub struct Hint {
    pub lines: Vec<HintLine>,
}

impl Hint {
    pub fn clear(&mut self) {
        self.lines.clear();
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    pub fn push(&mut self, kind: HintKind, text: impl Into<String>) -> &mut Self {
        self.lines.push(HintLine {
            kind,
            text: text.into(),
        });
        self
    }
    pub fn title(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Title, text)
    }
    pub fn text(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Text, text)
    }
    pub fn dim(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Dim, text)
    }
    pub fn warning(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Warning, text)
    }
}
