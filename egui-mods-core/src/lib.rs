//! # egui-mods-core
//!
//! Общий фундамент для крейтов `egui-vtable`, `egui-vtree`, `egui-hex`,
//! `egui-listing` и др.
//!
//! Здесь живёт только то, что реально повторяется у нескольких потребителей:
//!
//! - [`clipper`] — расчёт видимого диапазона строк по единому шагу;
//! - [`selection`] — модель выделения строк (None / Single / Multi с якорем),
//!   интервальное хранение;
//! - [`ring`] — кольцевой буфер фиксированной ёмкости для стриминга
//!   (O(1) `push` без аллокаций);
//! - [`retention`] — буфер с batch-вытеснением по политике и
//!   [`EvictionReport`] для пере-map'а UI-индексов;
//! - [`history`] — навигационная история «назад / вперёд» (обобщённая по
//!   якорю; по умолчанию — адрес);
//! - [`bookmarks`] — закладки по адресам со слотами 0–9;
//! - [`tsv`] — TSV-экспорт для буфера обмена, в том числе ограниченный
//!   атомарный ([`tsv::BoundedTsv`]) для таблиц и деревьев;
//! - [`nav`] — клавиатурная навигация по списку строк (клавиша → позиция,
//!   докрутка, кэш позиции курсора);
//! - [`mod@pointer`] — первое отпускание кнопки мыши в кадре (общее правило
//!   жестов, drag-and-drop и ресайза);
//! - [`mask`] — внешние маски строк (`Arc<[bool]>`), сравнение по указателю;
//! - [`glyphs`] — контроль пересоздания атласа глифов для кэшей галлей;
//! - [`input`] — semantic Copy после ownership gates и фильтр keyboard fake-click кнопок;
//! - [`color`] — WCAG-яркость, контраст, выбор читаемых чернил и смешение
//!   цветов;
//! - [`text`] — однострочная раскладка с многоточием, вертикальное
//!   центрирование галлеи (по чернилам и по метрикам строки), шаг
//!   масштаба шрифта;
//! - [`sanitize`] — санитизация чисел из публичных полей (`NaN`, `±∞`,
//!   отрицательные);
//! - [`filter_bar`] — поле фильтра таблиц и деревьев (лупа, «N из M», очистка);
//! - [`fmt`] — hex-запись байтов для колонок и буфера обмена;
//! - [`chrome`] — метрики и рисование заголовка окна (общие для
//!   `egui-window` и `egui-modal`);
//! - [`paint`] — мелкие общие примитивы отрисовки (крестик «закрыть»).
//!
//! Каждый элемент вынесен сюда после того, как оказался нужен как минимум
//! в двух крейтах — «выделять по мере повторения, не раньше».
//!
//! Зависимости — только `egui` (и `smol_str` для закладок); сам крейт не
//! зависит ни от одного крейта workspace, поэтому граф зависимостей
//! остаётся ациклическим.
//!
//! `unsafe` запрещён по умолчанию; обоснованные локальные исключения — по `AGENTS.md`.

#![deny(unsafe_code)]

pub mod bookmarks;
pub mod chrome;
pub mod clipper;
pub mod color;
pub mod filter_bar;
pub mod fmt;
pub mod glyphs;
pub mod history;
pub mod input;
pub mod mask;
pub mod nav;
pub mod paint;
pub mod pointer;
pub mod retention;
pub mod ring;
pub mod sanitize;
pub mod selection;
pub mod text;
pub mod tsv;

pub use bookmarks::{BookmarkEntry, Bookmarks};
pub use clipper::visible_rows;
pub use glyphs::atlas_probe;
pub use history::{Anchor, NavigationHistory};
pub use retention::{
    BucketedFifo, Custom, EvictionPolicy, EvictionReport, FifoOldest, RetentionBuffer,
};
pub use ring::{MAX_RING_CAPACITY, RingBuffer};
pub use selection::{MultiSelection, Selection};
