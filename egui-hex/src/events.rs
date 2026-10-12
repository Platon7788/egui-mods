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

/// Неподтверждённый верхний нибл и точное происхождение байта.
/// Потребитель может сохранить draft и восстановить его после собственной
/// проверки версии/цели; виджет никогда не переносит его на новый источник.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexEditDraft {
    pub offset: u64,
    pub source_len: u64,
    pub source_base: u64,
    pub source_version: u64,
    pub high_nibble: u8,
    /// Второй введённый нибл, если чтение сорвалось при подтверждении байта.
    pub low_nibble: Option<u8>,
    pub read_status: DraftReadStatus,
    /// Байтовое значение до начала ввода с учётом committed patches.
    /// `None` — в источнике дырка без патча.
    pub previous_byte: Option<u8>,
}

/// Достоверность чтения, связанного с draft; `None` previous_byte при
/// `Stable` означает дырку, при `Raced` — неизвестное значение из-за публикации.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftReadStatus {
    Stable,
    Raced,
}

/// Причина прерывания неподтверждённой правки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditInterruptReason {
    SourceChanged,
    PermissionRevoked,
    TargetChanged,
}

/// Потерявшая валидность правка передаётся владельцу, а не применяется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptedEdit {
    pub draft: HexEditDraft,
    pub reason: EditInterruptReason,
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
    /// Прерванные drafts (смена источника/прав или цели). Обработайте и
    /// сохраните их в приложении: записи отдаются один раз в этом кадре.
    /// Пустой вектор не аллоцирует; очередь между кадрами не накапливается.
    pub interrupted_edits: Vec<InterruptedEdit>,
    /// Курсор переместился (новый адрес).
    pub cursor_moved: Option<u64>,
    pub selection_changed: bool,
    /// Оверлей патчей изменился (правка, откат, undo/redo, вставка).
    pub patches_changed: bool,
    /// Enter на байте.
    pub activated: Option<u64>,
    /// Первичный клик мышью по байту: абсолютный адрес и колонка. Клавиатурные
    /// перемещения курсора его не выставляют (в отличие от `cursor_moved`).
    pub clicked: Option<(u64, Column)>,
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
    /// В скопированном выделении были недоступные байты (дырки источника):
    /// форматы hex-текста записали их как `??`.
    pub copy_had_holes: bool,
    /// Копирование отклонено: формат не умеет «неизвестный байт», а в
    /// выделении есть дырки (см. [`crate::CopyRejection`]).
    pub copy_rejected: Option<crate::CopyRejection>,
    /// Режим `collapse_holes` отключился: источник нарезан слишком мелко
    /// или отвечает на `next_readable`/`readable_end` бессмыслицей — виджет
    /// показывает обычную сетку. Приходит один раз на набор регионов
    /// (`holes_version`).
    pub collapse_incomplete: bool,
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
