//! Хуки потребителя: подсказки, форматирование адреса, разрешение
//! указателей и имён.

use std::ops::Range;

use smol_str::SmolStr;

use crate::events::Hint;

/// Необязательные хуки. Все методы имеют умолчания; [`NoView`] — «ничего
/// не переопределяю».
pub trait HexView {
    /// Дополнить подсказку по байту (`byte == None` — дырка). Стандартные
    /// строки (адрес, значение, категория, регионы, детект) виджет добавляет
    /// сам до вызова. Вернуть `true`, если что-то записано.
    fn hint(&self, _addr: u64, _byte: Option<u8>, _out: &mut Hint) -> bool {
        false
    }

    /// Текст адресной колонки вместо hex-адреса (`module+off`, имя).
    /// `true` — записано. Вызывается на каждую видимую строку в кадре —
    /// должно быть дёшево (бинарный поиск, не линейный).
    fn format_address(&self, _addr: u64, _out: &mut String) -> bool {
        false
    }

    /// Имя цели указателя (инспектор, подсказка детекта).
    fn resolve_pointer(&self, _value: u64) -> Option<SmolStr> {
        None
    }

    /// Похоже ли значение на указатель — для детекта. По умолчанию —
    /// попадает в диапазон адресов источника.
    fn is_pointer_candidate(&self, value: u64, source_range: Range<u64>) -> bool {
        source_range.contains(&value)
    }

    /// Имя → адрес для goto (`main`, `kernel32.CreateFileW`).
    fn resolve_symbol(&self, _name: &str) -> Option<u64> {
        None
    }

    /// Версия ответов хуков: растёт, когда меняются имена, кандидаты в
    /// указатели или подсказки (переименование, новый анализ). Виджет
    /// кэширует детект и подсказку по ней; `0` (умолчание) — хуки
    /// неизменны.
    fn version(&self) -> u64 {
        0
    }

    /// База образа для строки «RVA → VA» инспектора. `None` (умолчание) —
    /// `HexSource::base()`; для источника-среза (одна секция образа)
    /// верните базу всего образа, иначе VA будет посчитан от начала среза.
    fn rva_base(&self) -> Option<u64> {
        None
    }
}

/// Реализация по умолчанию — ни одного хука.
#[derive(Copy, Clone, Debug, Default)]
pub struct NoView;

impl HexView for NoView {}
