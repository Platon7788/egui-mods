//! Подписи виджета на языке приложения.

use smol_str::SmolStr;

use crate::{BulkFailure, BulkStage, CopyFormat};

/// Подписи листинга ([`crate::ListingConfig::labels`]): панели, меню, сообщения и
/// имена строк для экранного диктора. `{ключ}` в тексте заменяется значением.
///
/// Язык подсказок `knowledge` задаётся отдельно (`Knowledge::locale`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingLabels {
    /// Имя строки для экранного диктора: `{n}` — номер.
    pub row: SmolStr,
    /// `{address}` — адрес с `0x`.
    pub row_address: SmolStr,
    /// Состояния строки в её имени.
    pub row_cursor: SmolStr,
    pub row_selected: SmolStr,
    pub row_bookmarked: SmolStr,
    pub row_source_mark: SmolStr,
    /// Перед подписью маркера.
    pub row_mark: SmolStr,
    /// Перед текстом тега.
    pub row_tag: SmolStr,
    /// Перед текстом кода.
    pub row_code: SmolStr,
    /// Кнопка закрытия панелей и сообщений.
    pub close: SmolStr,
    /// Идёт копирование.
    pub bulk_copy: SmolStr,
    /// Собираются адреса выделения.
    pub bulk_gather: SmolStr,
    /// Ставятся маркеры.
    pub bulk_apply: SmolStr,
    /// Снимаются маркеры.
    pub bulk_remove: SmolStr,
    /// Кнопка отмены действия.
    pub bulk_cancel: SmolStr,
    /// Действие выполнено частично: `{n}` — сколько строк, `{reason}` — причина.
    pub bulk_partial: SmolStr,
    /// Причины отказа ([`BulkFailure`]).
    pub fail_cancelled: SmolStr,
    pub fail_replaced: SmolStr,
    pub fail_source_changed: SmolStr,
    pub fail_config_changed: SmolStr,
    pub fail_row_limit: SmolStr,
    pub fail_output_limit: SmolStr,
    pub fail_address_limit: SmolStr,
    pub fail_range_limit: SmolStr,
    pub fail_selection: SmolStr,
    /// Форматы копирования ([`CopyFormat`]).
    pub copy_line: SmolStr,
    pub copy_address: SmolStr,
    pub copy_bytes: SmolStr,
    pub copy_c_array: SmolStr,
    pub copy_code: SmolStr,
    pub copy_ida: SmolStr,
    pub copy_assembly: SmolStr,
    /// Заголовок панели и пункт меню.
    pub copy_as: SmolStr,
    /// Панель перехода (`Ctrl+G`).
    pub goto_title: SmolStr,
    pub goto_hint: SmolStr,
    /// Ошибки разбора; `{text}` — непонятная часть ввода.
    pub goto_err_empty: SmolStr,
    pub goto_err_offset: SmolStr,
    pub goto_err_unknown: SmolStr,
    pub goto_err_range: SmolStr,
    /// Панель ссылок (`X`).
    pub xrefs_loading: SmolStr,
    /// `{error}` — текст источника.
    pub xrefs_error: SmolStr,
    pub xrefs_stale: SmolStr,
    pub xrefs_refresh: SmolStr,
    /// `{n}` — сколько ссылок.
    pub xrefs_to: SmolStr,
    pub xrefs_from: SmolStr,
    pub xrefs_none_to: SmolStr,
    pub xrefs_none_from: SmolStr,
    pub xrefs_not_ready: SmolStr,
    pub xrefs_footer: SmolStr,
    /// Список закладок (`Ctrl+K`); `{n}` — сколько их.
    pub bookmarks_title: SmolStr,
    pub bookmarks_empty: SmolStr,
    pub bookmark_delete: SmolStr,
    /// Список маркеров (`Ctrl+M`); `{n}` — сколько их.
    pub marks_title: SmolStr,
    pub marks_empty: SmolStr,
    /// Панель маркера (`M`).
    pub mark_title: SmolStr,
    /// `{n}` — на сколько строк.
    pub mark_title_many: SmolStr,
    pub mark_original_color: SmolStr,
    pub mark_label_hint: SmolStr,
    pub mark_set: SmolStr,
    pub mark_remove: SmolStr,
    /// Контекстное меню.
    pub menu_show_xrefs: SmolStr,
    pub menu_follow: SmolStr,
    pub menu_copy: SmolStr,
    pub menu_rename: SmolStr,
    pub menu_xrefs: SmolStr,
    pub menu_comment: SmolStr,
    pub menu_mark: SmolStr,
    /// `{n}` — на сколько строк.
    pub menu_mark_many: SmolStr,
    pub menu_bookmark_add: SmolStr,
    pub menu_bookmark_remove: SmolStr,
    pub menu_goto: SmolStr,
    pub menu_bookmarks: SmolStr,
    pub menu_marks: SmolStr,
    pub menu_columns: SmolStr,
    pub column_address: SmolStr,
    pub column_bytes: SmolStr,
    /// Имена встроенных цветов [`crate::MARK_PALETTE`], в том же порядке. Своим
    /// цветам `ListingTheme::mark_palette` имя даёт сама палитра.
    pub mark_colors: [SmolStr; 6],
}

impl Default for ListingLabels {
    fn default() -> Self {
        Self::russian()
    }
}

impl ListingLabels {
    fn build(ru: bool) -> Self {
        let t = |r, e| SmolStr::new_static(if ru { r } else { e });
        Self {
            row: t("Строка {n}", "Line {n}"),
            row_address: t("адрес {address}", "address {address}"),
            row_cursor: t("курсор", "cursor"),
            row_selected: t("выделено", "selected"),
            row_bookmarked: t("закладка", "bookmarked"),
            row_source_mark: t("метка источника", "source mark"),
            row_mark: t("маркер", "mark"),
            row_tag: t("тег", "tag"),
            row_code: t("код", "code"),
            close: t("Закрыть", "Close"),
            bulk_copy: t("Копирование", "Copying"),
            bulk_gather: t("Выбор адресов", "Collecting addresses"),
            bulk_apply: t("Маркеры", "Marks"),
            bulk_remove: t("Снятие маркеров", "Removing marks"),
            bulk_cancel: t("Отменить", "Cancel"),
            bulk_partial: t(
                "Изменена часть маркеров: {n}. {reason}",
                "Some marks were changed: {n}. {reason}",
            ),
            fail_cancelled: t("Действие отменено", "Action cancelled"),
            fail_replaced: t("Начато новое действие", "Another action was started"),
            fail_source_changed: t(
                "Данные изменились — повторите действие",
                "The data has changed — try again",
            ),
            fail_config_changed: t(
                "Настройки изменились — повторите действие",
                "The settings have changed — try again",
            ),
            fail_row_limit: t(
                "Слишком большой фрагмент текста или адресов",
                "The piece of text or addresses is too large",
            ),
            fail_output_limit: t(
                "Слишком большой результат копирования",
                "The copied text is too large",
            ),
            fail_address_limit: t("Слишком много адресов", "Too many addresses"),
            fail_range_limit: t(
                "Слишком много отдельных областей",
                "Too many separate ranges",
            ),
            fail_selection: t(
                "Выделение недоступно — выделите текст снова",
                "The selection is unavailable — select the text again",
            ),
            copy_line: t("Строку(и)", "Line(s)"),
            copy_address: t("Адрес", "Address"),
            copy_bytes: t("Байты", "Bytes"),
            copy_c_array: t("Байты как C-массив", "Bytes as a C array"),
            copy_code: t("Код (мнемоника + операнды)", "Code (mnemonic + operands)"),
            copy_ida: t("IDA-строку (tab-separated)", "IDA line (tab-separated)"),
            copy_assembly: t("Ассемблер без комментариев", "Assembly without comments"),
            copy_as: t("Копировать как", "Copy as"),
            goto_title: t("Перейти к адресу", "Go to address"),
            goto_hint: t("Enter — перейти, Esc — закрыть", "Enter: go, Esc: close"),
            goto_err_empty: t("введите адрес или имя", "enter an address or a name"),
            goto_err_offset: t(
                "не понимаю смещение «{text}»",
                "cannot read the offset “{text}”",
            ),
            goto_err_unknown: t(
                "неизвестное имя или адрес «{text}»",
                "unknown name or address “{text}”",
            ),
            goto_err_range: t("адрес вне диапазона", "the address is out of range"),
            xrefs_loading: t("Загрузка ссылок…", "Loading references…"),
            xrefs_error: t("Ошибка: {error}", "Error: {error}"),
            xrefs_stale: t(
                "Ссылки устарели — обновите список",
                "The references are out of date — refresh the list",
            ),
            xrefs_refresh: t("Обновить ссылки", "Refresh references"),
            xrefs_to: t("на адрес  ({n})", "to the address  ({n})"),
            xrefs_from: t("из строки  ({n})", "from the line  ({n})"),
            xrefs_none_to: t("никто не ссылается", "no references"),
            xrefs_none_from: t("строка никуда не ссылается", "the line refers to nothing"),
            xrefs_not_ready: t("результат пока недоступен", "no result yet"),
            xrefs_footer: t(
                "клик — перейти (панель остаётся), Esc / × — закрыть",
                "click: go (the panel stays), Esc / ×: close",
            ),
            bookmarks_title: t("Закладки  ({n})", "Bookmarks  ({n})"),
            bookmarks_empty: t(
                "нет закладок — Ctrl+B на строке",
                "no bookmarks — press Ctrl+B on a line",
            ),
            bookmark_delete: t("Удалить закладку", "Delete bookmark"),
            marks_title: t("Маркеры  ({n})", "Marks  ({n})"),
            marks_empty: t(
                "нет маркеров — M на строке или выделении",
                "no marks — press M on a line or a selection",
            ),
            mark_title: t("Маркер", "Mark"),
            mark_title_many: t("Маркер на {n} строк", "Mark on {n} lines"),
            mark_original_color: t(
                "Сохраненный цвет: сохранится при изменении подписи",
                "Saved color: it is kept when the label changes",
            ),
            mark_label_hint: t("подпись (необязательно)", "label (optional)"),
            mark_set: t("Поставить", "Set"),
            mark_remove: t("Снять", "Remove"),
            menu_show_xrefs: t("Показать xrefs", "Show xrefs"),
            menu_follow: t("Перейти", "Go to"),
            menu_copy: t("Копировать", "Copy"),
            menu_rename: t("Переименовать…  N", "Rename…  N"),
            menu_xrefs: t(
                "Xrefs: на адрес / из строки  X",
                "Xrefs: to the address / from the line  X",
            ),
            menu_comment: t("Комментарий…  ;", "Comment…  ;"),
            menu_mark: t("Маркер…  M", "Mark…  M"),
            menu_mark_many: t("Маркер на {n} строк…  M", "Mark {n} lines…  M"),
            menu_bookmark_add: t("Закладка  Ctrl+B", "Bookmark  Ctrl+B"),
            menu_bookmark_remove: t("Снять закладку  Ctrl+B", "Remove bookmark  Ctrl+B"),
            menu_goto: t("Перейти к адресу…  Ctrl+G", "Go to address…  Ctrl+G"),
            menu_bookmarks: t("Закладки…  Ctrl+K", "Bookmarks…  Ctrl+K"),
            menu_marks: t("Маркеры…  Ctrl+M", "Marks…  Ctrl+M"),
            menu_columns: t("Колонки", "Columns"),
            column_address: t("Адрес", "Address"),
            column_bytes: t("Байты", "Bytes"),
            mark_colors: [
                t("красный", "red"),
                t("оранжевый", "orange"),
                t("жёлтый", "yellow"),
                t("зелёный", "green"),
                t("синий", "blue"),
                t("фиолетовый", "purple"),
            ],
        }
    }

    /// Русские подписи (умолчание).
    #[must_use]
    pub fn russian() -> Self {
        Self::build(true)
    }

    /// Английские подписи.
    #[must_use]
    pub fn english() -> Self {
        Self::build(false)
    }

    /// Подпись формата в меню «Копировать как».
    #[must_use]
    pub fn copy_format(&self, format: CopyFormat) -> &str {
        match format {
            CopyFormat::Line => &self.copy_line,
            CopyFormat::Address => &self.copy_address,
            CopyFormat::Bytes => &self.copy_bytes,
            CopyFormat::CArray => &self.copy_c_array,
            CopyFormat::Code => &self.copy_code,
            CopyFormat::IdaLine => &self.copy_ida,
            CopyFormat::Assembly => &self.copy_assembly,
        }
    }

    /// Причина отказа массового действия.
    #[must_use]
    pub fn failure(&self, reason: BulkFailure) -> &str {
        match reason {
            BulkFailure::Cancelled => &self.fail_cancelled,
            BulkFailure::Replaced => &self.fail_replaced,
            BulkFailure::SourceChanged => &self.fail_source_changed,
            BulkFailure::ConfigChanged => &self.fail_config_changed,
            BulkFailure::RowLimit => &self.fail_row_limit,
            BulkFailure::OutputLimit => &self.fail_output_limit,
            BulkFailure::AddressLimit => &self.fail_address_limit,
            BulkFailure::RangeLimit => &self.fail_range_limit,
            BulkFailure::SelectionUnavailable => &self.fail_selection,
        }
    }

    /// Что сейчас делает массовое действие.
    #[must_use]
    pub fn stage(&self, stage: BulkStage) -> &str {
        match stage {
            BulkStage::Copy => &self.bulk_copy,
            BulkStage::Gather => &self.bulk_gather,
            BulkStage::Apply => &self.bulk_apply,
            BulkStage::Remove => &self.bulk_remove,
        }
    }

    /// Имя цвета палитры: у встроенного — перевод, у своего — имя из палитры.
    pub(crate) fn mark_color<'a>(&'a self, name: &'a str) -> &'a str {
        crate::MARK_PALETTE
            .iter()
            .position(|(builtin, _)| *builtin == name)
            .map_or(name, |i| self.mark_colors[i].as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Русские подписи совпадают с прежними именами форматов и цветов, а в
    /// английском наборе кириллицы нет.
    #[test]
    fn both_languages_are_complete() {
        let (ru, en) = (ListingLabels::default(), ListingLabels::english());
        for format in CopyFormat::ALL {
            assert_eq!(ru.copy_format(format), format.label());
        }
        for (name, _) in crate::MARK_PALETTE {
            assert_eq!(ru.mark_color(name), name);
            assert_ne!(en.mark_color(name), name);
        }
        assert_eq!(en.mark_color("свой"), "свой");
        let text = format!("{en:?}");
        assert!(
            !text.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c)),
            "{text}"
        );
    }
}
