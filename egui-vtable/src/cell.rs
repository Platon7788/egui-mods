//! Совместимые модели ячеек и ограниченных пользовательских операций.
use egui::Color32;
use std::ops::Range;

/// Геометрия отображаемого текста после padding, отступов, иконки и clip.
/// Не содержит канонические данные строки и не ограничивает copy/edit.
pub struct CellTextLayout<'a> {
    /// Доступная ширина текста: конечное неотрицательное число в points.
    pub available_width: f32,
    /// Тот же шрифт, который вызывающая сторона передаёт renderer.
    pub font: &'a egui::FontId,
    context: &'a egui::Context,
}

impl<'a> CellTextLayout<'a> {
    /// Общий конструктор таблицы и дерева. Сам не измеряет текст,
    /// не блокирует fonts и не создаёт временных буферов.
    #[doc(hidden)]
    pub fn new(ui: &'a egui::Ui, available_width: f32, font: &'a egui::FontId) -> Self {
        Self {
            available_width: egui_mods_core::sanitize::non_negative_or(available_width, 0.0),
            font,
            context: ui.ctx(),
        }
    }

    /// Измерить advance одного символа тем же нормализованным шрифтом,
    /// что используется при рисовании. Обращение к fonts происходит только
    /// при этом явном вызове; advance не равен ширине ink или shaping строки.
    pub fn glyph_width(&self, ch: char) -> f32 {
        let font = crate::layout::normalized_font(self.font);
        self.context.fonts_mut(|fonts| fonts.glyph_width(&font, ch))
    }
}

/// Колонки атомарного TSV. FirstVisible удобен для подписи одного узла
/// на строку; скрытые колонки никогда не копируются неявно.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CopyColumns {
    /// Все отображаемые колонки в текущем порядке.
    #[default]
    Visible,
    /// Только первая отображаемая колонка.
    FirstVisible,
    /// Явный набор колонок **в заданном порядке** (индексы `ColumnDef`),
    /// независимо от видимости и порядка на экране: хост сам решает, что
    /// считать «своим» форматом (например, «адрес ⇥ текст»). Текст берётся
    /// из канонического `cell`, как у остальных вариантов. Индексы
    /// `>= cols.len()` дают пустую ячейку без вызова `cell` (хост не получит
    /// неверный индекс); пустой набор не копирует ничего. `&'static` оставляет
    /// `CopyColumns` (и конфиги) `Copy`; динамический набор хост держит
    /// константой либо `Box::leak`-ит один раз.
    Set(&'static [usize]),
}

/// Что делать, когда TSV-копия не влезает в [`CopyLimits`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CopyOverflow {
    /// Отказ целиком: буфер обмена не меняется, событие `copy_rejected`.
    #[default]
    Refuse,
    /// В буфер идёт начало до первого превышения (по границе строки), а
    /// событие `copy_truncated` сообщает «скопировано N из M». Если не
    /// влезла уже первая строка, это обычный отказ `copy_rejected`.
    Truncate,
}

/// Копия оборвана по лимиту ([`CopyOverflow::Truncate`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopyTruncated {
    /// Сколько строк попало в буфер обмена.
    pub copied: usize,
    /// Сколько строк выделено (желаемое число строк). `None` — неизвестно:
    /// копию остановил лимит просмотра `max_scan_rows`, и честный подсчёт
    /// потребовал бы обойти весь вид. Подсчёт всегда укладывается в тот же
    /// бюджет просмотра, что и сама копия.
    pub total: Option<usize>,
    /// Какой лимит остановил копию.
    pub reason: CopyRejection,
}

/// Цвет диапазона байтов текста соответствующего cell/spans hook.
/// Границы обязаны совпадать с UTF-8; display ranges относятся к preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellTextSpan {
    pub range: Range<usize>,
    pub color: Option<Color32>,
}

/// Значение статичной шкалы. Некорректные числа отличаются от Unknown.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum MeterValue {
    Fraction(f64),
    Range { value: f64, min: f64, max: f64 },
    Unknown,
}
/// Нормализованное состояние шкалы.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum MeterState {
    Fraction(f64),
    Unknown,
    Invalid,
}
impl MeterValue {
    /// Нормализация до вычитания предотвращает overflow конечных f64 endpoints.
    #[must_use]
    pub fn normalized(self) -> MeterState {
        match self {
            Self::Unknown => MeterState::Unknown,
            Self::Fraction(x) if x.is_finite() => MeterState::Fraction(x.clamp(0.0, 1.0)),
            Self::Range { value, min, max }
                if value.is_finite() && min.is_finite() && max.is_finite() && min < max =>
            {
                let value = value.clamp(min, max);
                // Разность endpoints одного знака конечна; прямое вычитание
                // сохраняет точность даже для соседних больших значений.
                let ratio = if min >= 0.0 || max <= 0.0 {
                    (value - min) / (max - min)
                } else {
                    // При пересечении нуля разность может переполниться.
                    let scale = min.abs().max(max.abs());
                    ((value / scale) - (min / scale)) / ((max / scale) - (min / scale))
                };
                if ratio.is_finite() {
                    MeterState::Fraction(ratio.clamp(0.0, 1.0))
                } else {
                    MeterState::Invalid
                }
            }
            _ => MeterState::Invalid,
        }
    }
}
/// Явные цвета шкалы; без override используются цвета темы/ячейки.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MeterColors {
    pub fill: Color32,
    pub track: Color32,
    pub filled_text: Color32,
    pub unfilled_text: Color32,
}

/// Причина прекращения автоматического commit. Явная отмена пользователем не является interruption.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CellEditInterruptionReason {
    IdentityChanged,
    SourceChanged,
    PermissionChanged,
    MissingCell,
    AmbiguousIdentity,
    ExplicitReset,
}
/// Сохранённое намерение редактирования: потребитель решает, куда восстановить draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditInterrupted<I> {
    pub row: I,
    pub col: usize,
    pub key: Option<u64>,
    pub original: String,
    pub draft: String,
    pub reason: CellEditInterruptionReason,
}
/// Ограничения синхронного атомарного TSV copy. Ноль запрещает соответствующий ресурс.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopyLimits {
    pub max_rows: usize,
    pub max_bytes: usize,
    pub max_cells: usize,
    pub max_scan_rows: usize,
}
impl Default for CopyLimits {
    fn default() -> Self {
        Self {
            max_rows: 100_000,
            max_bytes: 8 * 1024 * 1024,
            max_cells: 1_000_000,
            max_scan_rows: 1_000_000,
        }
    }
}
/// Исчерпанный ресурс copy.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CopyLimitKind {
    Rows,
    Bytes,
    Cells,
    ScanRows,
}
/// Отказ до публикации частичного результата.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopyRejection {
    pub reason: CopyLimitKind,
    pub limit: usize,
    pub required_at_least: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_large_endpoints_preserve_exact_quarter() {
        let min = 1e308_f64;
        // Независимый oracle: четыре последовательных ULP, value на первом.
        let value = f64::from_bits(min.to_bits() + 1);
        let max = f64::from_bits(min.to_bits() + 4);
        for (value, min, max) in [(value, min, max), (-value, -max, -min)] {
            assert_eq!(
                MeterValue::Range { value, min, max }.normalized(),
                MeterState::Fraction(if min > 0.0 { 0.25 } else { 0.75 })
            );
        }
    }
    #[test]
    fn meter_bounds_and_unknown_are_distinct() {
        assert_eq!(
            MeterValue::Range {
                value: 0.0,
                min: -f64::MAX,
                max: f64::MAX
            }
            .normalized(),
            MeterState::Fraction(0.5)
        );
        assert_eq!(
            MeterValue::Range {
                value: f64::MAX,
                min: 0.0,
                max: 1.0
            }
            .normalized(),
            MeterState::Fraction(1.0)
        );
        assert_eq!(
            MeterValue::Fraction(-1.0).normalized(),
            MeterState::Fraction(0.0)
        );
        assert_eq!(MeterValue::Unknown.normalized(), MeterState::Unknown);
        for v in [
            MeterValue::Fraction(f64::NAN),
            MeterValue::Range {
                value: 0.0,
                min: 1.0,
                max: 1.0,
            },
            MeterValue::Range {
                value: f64::INFINITY,
                min: 0.0,
                max: 1.0,
            },
        ] {
            assert_eq!(v.normalized(), MeterState::Invalid);
        }
    }
}
