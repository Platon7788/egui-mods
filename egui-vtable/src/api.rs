//! Публичный API виджета: трейт данных, описания колонок, конфиг, тема,
//! события. Отражает §4.1 плана `docs/PORTING-PLAN.md` — сигнатуры *ровно
//! эти*, потребитель (VectRE) на них рассчитывает.

use egui::{Color32, FontId, Pos2};

/// Одна строка в источнике данных.
///
/// Реализация *не хранит* готовый текст ячеек — виджет запрашивает содержимое
/// строки только для тех строк, что реально попадают в видимую область.
/// `out.clear(); write!(out, "…")` — простой способ отдать ячейку без
/// аллокаций на кадр.
pub trait TableRow {
    /// Записать текст ячейки `col` в буфер. Реализация обязана начать с
    /// `out.clear()` перед записью — виджет переиспользует буфер между
    /// вызовами, чтобы не аллоцировать на каждую ячейку.
    fn cell(&self, col: usize, out: &mut String);

    /// Стиль строки целиком (фон/цвет/жирность). `None` — тема без правок.
    fn row_style(&self) -> Option<RowStyle> {
        None
    }

    /// Стиль одной ячейки — приоритетнее [`RowStyle`].
    fn cell_style(&self, _col: usize) -> Option<CellStyle> {
        None
    }

    /// Тип содержимого ячейки. По умолчанию — обычный текст, чтобы старые
    /// реализации не ломались. Смотрите [`CellKind`].
    fn cell_kind(&self, _col: usize) -> CellKind {
        CellKind::Text
    }

    /// Разрешено ли инлайн-редактирование этой ячейки. Работает только для
    /// [`CellKind::Text`] **и** при `TableConfig::text_editable = true`.
    /// Двойной клик или F2 запускает `TextEdit`; Enter коммитит через
    /// [`TableEvents::cell_edit_committed`], Esc отменяет.
    fn cell_editable(&self, _col: usize) -> bool {
        false
    }

    /// Порядок для сортировки по колонке `col`. Виджет никогда не вызывает
    /// этот метод в горячем цикле — только при пересборке индекса на смену
    /// ключа сортировки.
    fn compare(&self, other: &Self, col: usize) -> std::cmp::Ordering;

    /// Совпадение с фильтром (регистронезависимо — забота реализации).
    /// Аналогично `compare`, зовётся только при пересборке индекса.
    fn matches(&self, needle: &str) -> bool;
}

/// Политика ширины колонки.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Sizing {
    /// Фиксированная ширина в пикселях.
    Fixed(f32),
    /// Растягивается пропорционально весу.
    Stretch(f32),
    /// «Столько, сколько нужно заголовку» + рабочий отступ; остаток —
    /// поверх `Stretch`.
    Auto,
}

/// Выравнивание содержимого ячейки.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Right,
    Center,
}

/// Описание колонки.
///
/// Тонкая структура — `TableConfig`/`TableTheme` держат всё, что относится к
/// таблице целиком, а сюда идут только per-column настройки.
#[derive(Clone, Debug)]
pub struct ColumnDef {
    /// Подпись в заголовке.
    pub name: String,
    /// Политика ширины.
    pub sizing: Sizing,
    /// Выравнивание содержимого.
    pub align: Align,
    /// Минимальная ширина при ресайзе (защита от «схлопывания в точку»).
    pub min: f32,
    /// Разрешена ли сортировка кликом по заголовку.
    pub sortable: bool,
    /// Использовать моноширинный шрифт из темы (числа, hex, адреса).
    pub mono: bool,
    /// Можно ли скрыть колонку через контекстное меню заголовка.
    pub hideable: bool,
}

impl ColumnDef {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            sizing: Sizing::Auto,
            align: Align::Left,
            min: 40.0,
            sortable: true,
            mono: false,
            hideable: true,
        }
    }

    #[must_use]
    pub fn fixed(mut self, w: f32) -> Self {
        self.sizing = Sizing::Fixed(w);
        self
    }

    #[must_use]
    pub fn stretch(mut self, weight: f32) -> Self {
        self.sizing = Sizing::Stretch(weight);
        self
    }

    #[must_use]
    pub fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }

    #[must_use]
    pub fn min(mut self, m: f32) -> Self {
        self.min = m;
        self
    }

    #[must_use]
    pub fn mono(mut self, on: bool) -> Self {
        self.mono = on;
        self
    }

    #[must_use]
    pub fn sortable(mut self, on: bool) -> Self {
        self.sortable = on;
        self
    }

    #[must_use]
    pub fn hideable(mut self, on: bool) -> Self {
        self.hideable = on;
        self
    }
}

/// Стиль строки — перекрывает поля темы.
#[derive(Copy, Clone, Debug, Default)]
pub struct RowStyle {
    pub bg: Option<Color32>,
    pub fg: Option<Color32>,
    /// Приглушённый (weak) — часто нужен для «служебных» строк.
    pub weak: bool,
}

/// Стиль ячейки — приоритетнее [`RowStyle`].
#[derive(Copy, Clone, Debug, Default)]
pub struct CellStyle {
    pub bg: Option<Color32>,
    pub fg: Option<Color32>,
}

/// Режим выделения строк.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    None,
    Single,
    Multi,
}

/// Что рисовать из линий сетки.
#[derive(Copy, Clone, Debug)]
pub struct Borders {
    /// Внешняя рамка вокруг таблицы.
    pub outer: bool,
    /// Горизонтальная линия под каждой строкой.
    pub inner_h: bool,
    /// Вертикальные линии между колонками.
    pub inner_v: bool,
}

impl Default for Borders {
    fn default() -> Self {
        Self {
            outer: true,
            inner_h: true,
            inner_v: false,
        }
    }
}

/// Настройки таблицы целиком.
///
/// Все поля публичны — можно свободно перекраивать между кадрами. Ни одно
/// не «фиксирует» состояние на уровне widget'а: при смене флага таблица
/// перерисуется по-новому со следующего вызова.
#[derive(Copy, Clone, Debug)]
pub struct TableConfig {
    /// Высота одной строки в пикселях (единый шаг для клиппера).
    /// Рекомендация: 18-22, при шрифте 14 — 20.
    pub row_h: f32,
    /// Рисовать ли шапку с названиями колонок. `false` — колонки без заголовка,
    /// сортировка и меню скрытия недоступны.
    pub header: bool,
    /// Какие линии сетки рисовать (внешняя рамка, горизонтальные, вертикальные).
    pub borders: Borders,
    /// Чередовать ли фон строк для «зебры».
    pub row_bg: bool,
    /// Режим выделения — `None` / `Single` / `Multi`.
    pub selection: Selection,
    /// Можно ли ресайзить колонки перетаскиванием разделителя.
    pub resizable: bool,
    /// Мягкая подсветка строки под курсором.
    pub hover: bool,
    /// Разрешить клавиатурную навигацию (↑↓ Home End PgUp PgDn Enter).
    pub keyboard_nav: bool,
    /// Ctrl+C → выделенные строки в буфер как TSV.
    pub copy_to_clipboard: bool,
    /// Разрешить инлайн-редактирование текста в ячейках, где
    /// [`TableRow::cell_editable`] возвращает `true`. По умолчанию `false` —
    /// таблица «read-only».
    pub text_editable: bool,
    /// **Follow-newest** для стриминга: если пользователь на прошлом кадре
    /// был на последней видимой строке, при росте `rows.len()` scroll_row
    /// автоматически сдвинется на новое дно. Как только пользователь
    /// прокрутит вверх — follow-режим временно отключается. По умолчанию
    /// `false` (потребитель должен явно opt-in для лог-подобных таблиц).
    pub auto_scroll_on_append: bool,
}

impl Default for TableConfig {
    fn default() -> Self {
        Self {
            // 20 px — компактно, но с запасом под шрифт 14 без обрезки
            // descender'ов; хорошо совпадает с высотой checkbox/button (16-18).
            row_h: 20.0,
            header: true,
            borders: Borders::default(),
            row_bg: false,
            selection: Selection::Multi,
            resizable: true,
            hover: true,
            keyboard_nav: true,
            copy_to_clipboard: true,
            text_editable: false,
            auto_scroll_on_append: false,
        }
    }
}

/// Тема — то, что таблица не изобретает сама, а получает от потребителя.
#[derive(Clone, Debug)]
pub struct TableTheme {
    pub bg: Color32,
    pub fg: Color32,
    /// Приглушённый цвет текста (заголовки, «weak» строки).
    pub fg_dim: Color32,
    /// Цвет линий сетки — обычно очень тонкий (альфа ~40).
    pub hair: Color32,
    /// Заливка выделенной строки.
    pub selection: Color32,
    /// Заливка hover-строки.
    pub hover: Color32,
    /// Фон полосы заголовка.
    pub header_bg: Color32,
    /// Акцентный цвет (стрелки сортировки, drag-handle).
    pub accent: Color32,
    pub font_mono: FontId,
    pub font_ui: FontId,
}

impl Default for TableTheme {
    fn default() -> Self {
        // Тёмная тема, приемлемая «сама по себе»: потребитель обычно
        // передаст свой набор цветов и шрифтов, но demo/тесты должны
        // выглядеть аккуратно с ходу.
        Self {
            bg: Color32::from_gray(24),
            // Чистый белый — максимальная читаемость. Потребитель может
            // переопределить любую ячейку через `RowStyle::fg` / `CellStyle::fg`.
            fg: Color32::WHITE,
            fg_dim: Color32::from_gray(170),
            hair: Color32::from_black_alpha(60),
            // Голубоватый с ~30 % альфы — сквозь него видно фон и линии.
            selection: Color32::from_rgba_unmultiplied(88, 156, 240, 76),
            // Не чёрный, а голубой — фокус, а не «затемнение».
            hover: Color32::from_rgba_unmultiplied(88, 156, 240, 38),
            header_bg: Color32::from_gray(36),
            accent: Color32::from_rgb(120, 170, 255),
            font_mono: FontId::monospace(12.0),
            font_ui: FontId::proportional(13.0),
        }
    }
}

/// Событие «за кадр». Индексы — *в исходном порядке* массива `rows`, не в
/// отсортированном/отфильтрованном.
///
/// `Copy` не реализуем: `cell_edit_committed` содержит `String`. Клонирование
/// дешёвое, потому что большинство полей пустые в любом кадре.
#[derive(Clone, Debug, Default)]
pub struct TableEvents {
    /// Одиночный клик по строке (номер в `rows`).
    pub clicked: Option<usize>,
    /// Двойной клик.
    pub double_clicked: Option<usize>,
    /// Enter при фокусе на таблице.
    pub activated: Option<usize>,
    /// Правый клик — строка + позиция для контекстного меню.
    pub context: Option<(usize, Pos2)>,
    /// В этом кадре сменился ключ сортировки.
    pub sort_changed: bool,
    /// В этом кадре сменился состав выделения.
    pub selection_changed: bool,
    /// Клик по интерактивной ячейке (Button/Checkbox) — `(source_row, col)`.
    pub cell_clicked: Option<(usize, usize)>,
    /// Клик по чекбоксу — `(source_row, col)`. Потребитель сам обновляет
    /// свой bool в модели данных: виджет состояние не хранит.
    pub checkbox_toggled: Option<(usize, usize)>,
    /// Пользователь закоммитил редактирование ячейки Enter'ом.
    /// `(source_row, col, new_value)`. Потребитель применяет к своей модели.
    pub cell_edit_committed: Option<(usize, usize, String)>,
}

/// Тип содержимого ячейки. Виджет диспатчит рендер по этому значению.
///
/// - `Text` — плоский текст, как сейчас.
/// - `Icon` — единичный глиф (emoji/символ) без обрезки; всегда влезает.
/// - `Checkbox(bool)` — виджет рисует чекбокс, клик → `checkbox_toggled`.
/// - `Button` — виджет рисует «пилюлю» с текстом из `cell()`, клик →
///   `cell_clicked`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum CellKind {
    #[default]
    Text,
    Icon,
    Checkbox(bool),
    Button,
}
