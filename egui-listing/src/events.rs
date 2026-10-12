//! События за кадр. Все индексы — строки источника, адреса — как есть.

use crate::compose::TokenRef;
use crate::config::CopyFormat;
use crate::state::EditContext;
use crate::types::{LinkTarget, Mark, SymbolId};
use egui::Pos2;
use smol_str::SmolStr;

/// Пользователь закоммитил комментарий.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentEdit {
    pub line: usize,
    pub address: Option<u64>,
    /// Новый текст (пустой — удалить комментарий).
    pub text: String,
}

/// Пользователь переименовал символ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolRename {
    pub symbol: SymbolId,
    /// Адрес строки, с которой запущен rename (не обязательно адрес
    /// определения — rename доступен и на ссылке).
    pub address: Option<u64>,
    pub old: SmolStr,
    pub new: String,
}

/// Причина завершения редактора без применения черновика.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EditInterruptionReason {
    TargetMissing,
    IdentityChanged,
    TextConflict,
    PermissionDenied,
    AmbiguousTarget,
    Offscreen,
    /// Версия источника изменилась после построения текущего кадра.
    DataChanged,
    /// Публичный черновик назначен вручную без исходной идентичности сессии.
    MissingOrigin,
}

/// Черновик, который приложение может сохранить или предложить пользователю.
#[derive(Clone, Debug)]
pub struct EditInterrupted {
    pub draft: EditContext,
    pub reason: EditInterruptionReason,
}

/// Пользователь поставил/изменил/снял маркер на строках.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkChange {
    /// Адреса затронутых строк (несколько — если было выделение).
    pub addresses: Vec<u64>,
    /// `None` — маркер снят.
    pub mark: Option<Mark>,
}

/// События одного кадра.
#[derive(Clone, Debug, Default)]
pub struct ListingEvents {
    /// Завершения массовых действий в порядке возникновения; не перезаписываются.
    pub bulk_completed: Vec<crate::bulk::BulkStatus>,
    /// Курсор переместился (клавиатура/клик/переход).
    pub cursor_moved: Option<usize>,
    pub selection_changed: bool,
    pub clicked: Option<usize>,
    pub double_clicked: Option<usize>,
    /// Переход завершён — новый адрес курсора.
    pub navigated: Option<u64>,
    /// Ссылку не удалось разрешить через источник.
    pub follow_failed: Option<LinkTarget>,
    pub comment_edited: Option<CommentEdit>,
    pub symbol_renamed: Option<SymbolRename>,
    /// Сессия завершена без изменения данных; полный пользовательский ввод сохранён.
    pub edit_interrupted: Option<EditInterrupted>,
    /// `(адрес, добавлена)`.
    pub bookmark_toggled: Option<(u64, bool)>,
    /// Порция поставленных/снятых маркеров — приложению для сохранения.
    /// Массовое действие может присылать несколько таких событий по кадрам;
    /// окончательный исход находится в `bulk_completed`.
    pub mark_changed: Option<MarkChange>,
    /// `Ctrl+F` — приложение открывает свой поиск.
    pub find_requested: bool,
    /// `F3`.
    pub find_next_requested: bool,
    /// `Shift+F3`.
    pub find_prev_requested: bool,
    /// Что-то скопировано в буфер обмена.
    pub copied: Option<CopyFormat>,
    /// Правый клик: строка + позиция. Контекстное меню виджет рисует сам;
    /// событие — для приложений, которым нужно своё.
    pub context: Option<(usize, Pos2)>,
    /// Приложение выбрало свой пункт встроенного контекстного меню
    /// (`listing_with_menu`): id, возвращённый замыканием, и описание места
    /// клика.
    pub context_action: Option<(u64, crate::state::ContextInfo)>,
    /// `X` / контекстное меню «xrefs» — адрес, для которого показан список.
    pub xrefs_shown: Option<u64>,
    /// Запросы managed xrefs: приложение сохраняет исходный token для ответа,
    /// публикует результат и будит egui. Idle не повторяет запросы.
    pub xrefs_requested: Vec<crate::xref_status::XrefRequestToken>,
    /// Токен под указателем мыши в этом кадре — для тултипов приложения
    /// (содержимое строки под `aStr…`, число xref-ов и т.п.). Сам токен —
    /// через `ListingState::visible_line(line)`.
    pub hovered_token: Option<(usize, TokenRef)>,
}
