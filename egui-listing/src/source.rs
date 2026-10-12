//! [`ListingSource`] — контракт между виджетом и базой дизассемблера.
//!
//! Обязательны четыре метода; остальные имеют совместимые дефолты, чтобы
//! минимальная реализация (`line_count`, `build_line`, `find_by_address`,
//! `version`) уже давала рабочий листинг. Каждый опциональный метод
//! добавляет данные для возможностей виджета (стрелки, xref-popup, sticky
//! header, прогресс, гаттер-метки, Ctrl+G по имени) либо ограничивает
//! существующую возможность, как разрешение редактировать комментарий.

use crate::builder::LineBuilder;
use crate::types::{Hint, JumpArrow, LineContext, LineId, LineMark, LineTag, VisibleLines, Xref};

/// Источник строк листинга.
///
/// Обычный рендер переиспользует окно строк и строит новые слоты по необходимости.
/// Sticky, геометрические probes, editor guard, xrefs и явные bulk операции
/// могут вызывать build_line вне окна. `find_by_address` — O(log n) ожидаемо
/// (`Vec<u64>` отсортированных адресов + `binary_search`), `version` —
/// O(1) и должен меняться при **любом** видимом изменении (см.
/// [`Self::version`]), а не только при сдвиге индексов строк.
///
/// После публикации новых данных/прогресса производитель вызывает
/// `egui::Context::request_repaint` того интерфейса, где показан источник.
/// Context можно клонировать для worker; уведомление идет после публикации,
/// а не вместо синхронизации данных. Для источника без уведомлений доступен
/// `ListingConfig::source_poll_interval`; дефолтный режим событийный.
pub trait ListingSource {
    /// Готовность обеих xref-секций, O(1), без их сборки. Pending не
    /// вызывает xrefs_to/from: потребитель получает управляемый запрос.
    /// Ready подтверждает и пустые секции; Legacy сохраняет прежний fallback.
    fn xrefs_availability(&self, _addr: u64) -> crate::xref_status::XrefAvailability {
        crate::xref_status::XrefAvailability::Legacy
    }
    /// Дешевый адрес строки для массовых маркеров. `None` — использовать
    /// build_line; `Some(None)` — строка достоверно не имеет адреса.
    /// Вызывается только в пределах замороженной версии/числа строк.
    fn mark_address(&self, _index: usize) -> Option<Option<u64>> {
        None
    }
    /// Построены ли строки `lines` настолько, что их адреса достоверны.
    /// Источник с отложенной сборкой чанков возвращает `false`, пока в
    /// диапазоне есть незавершённые чанки (их строки — заглушки без адреса).
    /// Дефолт `true`: источник целиком построен. Используется
    /// `ListingState::selected_address_ranges`; O(1) / O(чанков в диапазоне).
    fn lines_built(&self, _lines: std::ops::Range<usize>) -> bool {
        true
    }
    /// Размер строки в адресах (байты, которые она занимает), если источник
    /// его знает. Нужен `ListingState::selected_address_ranges` и
    /// `select_addresses` для конца диапазона: иначе он берётся по числу байт
    /// строки (`Line::bytes`, может быть меньше реального размера) и режется
    /// адресом следующей строки. `None` (дефолт) — размер неизвестен; `Some(0)`
    /// считается как 1.
    fn line_size(&self, _index: usize) -> Option<u64> {
        None
    }
    /// Общее число строк.
    fn line_count(&self) -> usize;

    /// Заполнить строку `index`. `out` уже очищен.
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>);

    /// Индекс строки по адресу. Для адреса внутри инструкции — строка
    /// инструкции, содержащей его (или `None`, если так не умеем).
    fn find_by_address(&self, addr: u64) -> Option<usize>;

    /// Версия содержимого. Меняется при **любом** изменении, которое
    /// видно в листинге: вставка/удаление строк, переанализ, переименование
    /// символа, правка комментария, смена цвета токена, тега, подсказки,
    /// разрешений редактирования или связанных метаданных.
    ///
    /// Виджет кэширует построенные строки, галлеи, теги и подсказку между
    /// кадрами. Неизменное окно обычного рендера не вызывает build_line;
    /// probes и явные операции могут строить дополнительные строки.
    /// После bump None row_revision пересобирает окно, Some допускает
    /// строго проверенное переиспользование. Поэтому «забыл поднять версию»
    /// выглядит как «правка не появилась на экране».
    ///
    /// При смене версии виджет дополнительно переносит по адресам курсор,
    /// прокрутку и endpoints выделения. Редактор проверяет immutable origin,
    /// идентичность, старый текст и разрешения; конфликт возвращает draft
    /// через edit_interrupted, а не подтверждает правку. Сам version — O(1).
    fn version(&self) -> u64;

    /// Необязательная ревизия строки, O(1), без ее построения.
    /// Равные Some-значения на ОДНОМ И ТОМ ЖЕ индексе между любыми
    /// глобальными версиями гарантируют неизменность всей Line и связанных
    /// со строкой метаданных/разрешений. Любая изменившаяся зависимость должна
    /// менять ревизию; при вставке/удалении нельзя переносить ревизию чужой
    /// строки на прежний индекс. Пропущенные глобальные версии допустимы.
    /// Если line_id доступен, идентичность также должна совпадать.
    /// None отключает переиспользование строки между версиями: безопасный
    /// совместимый путь заново строит ее. Это opt-in контракт источника,
    /// а не обещание неизменяемого снимка; при дрейфе version кэш сбрасывается.
    fn row_revision(&self, _index: usize) -> Option<u64> {
        None
    }

    /// Необязательная стабильная идентичность строки, O(1), без построения.
    /// Идентификатор уникален в документе, сохраняется при вставках/перестановках
    /// и не переиспользуется для другой строки. Индекс строки не подходит.
    ///
    /// Дефолт `None` совместим с прежними источниками: редактор проверяет адрес,
    /// тип, символ, текст и разрешения, но не может отличить внешне одинаковую
    /// замену строки. При смене документа требуется `ListingState::reset_document`.
    fn line_id(&self, _index: usize) -> Option<LineId> {
        None
    }

    /// Адрес символа по имени — для `Ctrl+G` (`main`, `sub_140001000+0x30`)
    /// и для follow по `LinkTarget::Symbol`.
    fn resolve_symbol(&self, _name: &str) -> Option<u64> {
        None
    }

    /// Разрешить начало редактирования нового или существующего комментария
    /// строки `index`. Должен быть O(1), без построения строки.
    ///
    /// Совместимый дефолт `true` сохраняет прежнюю возможность комментариев;
    /// `false` ограничивает её для строки. Дополнительно проверяются адрес,
    /// `ListingConfig::editable` и роль существующего токена комментария.
    fn can_edit_comment(&self, _index: usize) -> bool {
        true
    }

    /// Перекрёстные ссылки **на** адрес (кто ссылается) — секция «to»
    /// popup-а `X`. `out` уже очищен.
    fn xrefs_to(&self, _addr: u64, _out: &mut Vec<Xref>) {}

    /// Ссылки **из** строки по адресу (куда она ведёт) — секция «from».
    /// В Legacy пустой результат дополняется ссылками токенов строки.
    /// Ready считает пустой результат authoritative, Pending не вызывает hook.
    fn xrefs_from(&self, _addr: u64, _out: &mut Vec<Xref>) {}

    /// Стрелки переходов, у которых хотя бы один конец попадает в
    /// `visible`. Концы за пределами диапазона допустимы — виджет обрежет
    /// стрелку по краю body. `out` уже очищен.
    ///
    /// Кроме индексов строк окно несёт диапазон адресов
    /// ([`VisibleLines::addresses`]): источник, хранящий переходы по
    /// адресу, отсекает лишнее по нему и маппит в индексы только то, что
    /// реально видно.
    fn line_arrows(&self, _visible: &VisibleLines, _out: &mut Vec<JumpArrow>) {}

    /// Индекс строки-заголовка функции, которой принадлежит `line`
    /// (`FunctionHeader`). Включает sticky header.
    fn function_header_line(&self, _line: usize) -> Option<usize> {
        None
    }

    /// Прогресс фонового анализа `(сделано, всего)` — виджет рисует тонкую
    /// полоску внизу. `None` — анализ не идёт. Само наличие прогресса не
    /// запускает repaint loop: изменение публикуется с уведомлением выше.
    fn analysis_progress(&self) -> Option<(u64, u64)> {
        None
    }

    /// Метка в гаттере строки (breakpoint, покрытие, что угодно).
    fn line_mark(&self, _index: usize) -> Option<LineMark> {
        None
    }

    /// Inlay-тег строки (приглушённая подпись у правого края): идиома,
    /// граница функции, предупреждение. С фичей `knowledge` виджет умеет
    /// считать теги сам (`ListingConfig::knowledge`); хук источника
    /// приоритетнее.
    fn line_tag(&self, _ctx: &LineContext<'_>) -> Option<LineTag> {
        None
    }

    /// Подсказка при задержке наведения на токен (`ctx.token`) или
    /// строку. Источник добавляет строки в `out` (уже очищен) и
    /// возвращает `true`. С фичей `knowledge` к строкам источника
    /// добавляются описание мнемоники, роль регистра, детекторы.
    fn hint(&self, _ctx: &LineContext<'_>, _out: &mut Hint) -> bool {
        false
    }
}

impl<S: ListingSource + ?Sized> ListingSource for &S {
    fn xrefs_availability(&self, addr: u64) -> crate::xref_status::XrefAvailability {
        (**self).xrefs_availability(addr)
    }
    fn row_revision(&self, index: usize) -> Option<u64> {
        (**self).row_revision(index)
    }
    fn mark_address(&self, index: usize) -> Option<Option<u64>> {
        (**self).mark_address(index)
    }
    fn lines_built(&self, lines: std::ops::Range<usize>) -> bool {
        (**self).lines_built(lines)
    }
    fn line_size(&self, index: usize) -> Option<u64> {
        (**self).line_size(index)
    }
    fn line_count(&self) -> usize {
        (**self).line_count()
    }
    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        (**self).build_line(index, out);
    }
    fn find_by_address(&self, addr: u64) -> Option<usize> {
        (**self).find_by_address(addr)
    }
    fn version(&self) -> u64 {
        (**self).version()
    }
    fn line_id(&self, index: usize) -> Option<LineId> {
        (**self).line_id(index)
    }
    fn resolve_symbol(&self, name: &str) -> Option<u64> {
        (**self).resolve_symbol(name)
    }
    fn can_edit_comment(&self, index: usize) -> bool {
        (**self).can_edit_comment(index)
    }
    fn xrefs_to(&self, addr: u64, out: &mut Vec<Xref>) {
        (**self).xrefs_to(addr, out);
    }
    fn xrefs_from(&self, addr: u64, out: &mut Vec<Xref>) {
        (**self).xrefs_from(addr, out);
    }
    fn line_arrows(&self, visible: &VisibleLines, out: &mut Vec<JumpArrow>) {
        (**self).line_arrows(visible, out);
    }
    fn function_header_line(&self, line: usize) -> Option<usize> {
        (**self).function_header_line(line)
    }
    fn analysis_progress(&self) -> Option<(u64, u64)> {
        (**self).analysis_progress()
    }
    fn line_mark(&self, index: usize) -> Option<LineMark> {
        (**self).line_mark(index)
    }
    fn line_tag(&self, ctx: &LineContext<'_>) -> Option<LineTag> {
        (**self).line_tag(ctx)
    }
    fn hint(&self, ctx: &LineContext<'_>, out: &mut Hint) -> bool {
        (**self).hint(ctx, out)
    }
}

#[cfg(test)]
mod xref_availability_tests {
    use super::*;

    struct Source;
    impl ListingSource for Source {
        fn version(&self) -> u64 {
            0
        }
        fn line_count(&self) -> usize {
            0
        }
        fn find_by_address(&self, _: u64) -> Option<usize> {
            None
        }
        fn build_line(&self, _: usize, _: &mut LineBuilder<'_>) {}
        fn xrefs_availability(&self, addr: u64) -> crate::XrefAvailability {
            if addr == 1 {
                crate::XrefAvailability::Pending
            } else {
                crate::XrefAvailability::Ready
            }
        }
    }
    #[test]
    fn availability_forwards_through_source_references() {
        let source = Source;
        let reference = &source;
        assert_eq!(
            <&Source as ListingSource>::xrefs_availability(&reference, 1),
            crate::XrefAvailability::Pending
        );
        assert_eq!(
            <&Source as ListingSource>::xrefs_availability(&reference, 2),
            crate::XrefAvailability::Ready
        );
        assert_eq!(
            crate::XrefAvailability::default(),
            crate::XrefAvailability::Legacy
        );
    }
}
