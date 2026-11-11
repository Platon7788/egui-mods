//! Содержимое подсказки как данные, его кэш и отрисовка в скине.

use egui::{Frame, Margin, RichText, Ui};
use egui_mods_core::overlay::OverlaySkin;

/// Вид строки подсказки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HintKind {
    /// Заголовок: жирный, цвет `skin.fg`.
    Title,
    /// Обычный текст: цвет `skin.fg`.
    Text,
    /// Приглушённая строка: цвет `skin.fg_dim`.
    Dim,
    /// Предупреждение: цвет `skin.warn`, перед текстом — префикс
    /// [`Hint::warning_prefix`].
    Warning,
    /// Сочетание клавиш «клавишей»: рамка `skin.border`, фон `skin.field_bg`,
    /// текст `skin.fg`; целиком внутри своего прямоугольника.
    Kbd,
}

/// Шрифт строк подсказки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HintFont {
    /// Пропорциональный у всех строк (кроме `Kbd`). По умолчанию.
    #[default]
    Proportional,
    /// Моноширинный только заголовок (`Title`): имя токена или узла, ниже —
    /// слова.
    MonoTitle,
    /// Моноширинные `Title` и `Text` (`Dim` и `Warning` меняют только цвет).
    Mono,
}

/// Строка подсказки. Собирают её методы [`Hint`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct HintLine {
    /// Вид строки.
    pub kind: HintKind,
    /// Текст строки (у `Warning` — уже с префиксом).
    pub text: String,
}

/// Содержимое подсказки: строки по порядку сверху вниз.
///
/// Это данные и переиспользуемый буфер: методы добавления берут `&mut self`
/// (как `std::process::Command`), поэтому подсказку можно собрать цепочкой
/// во временном значении, заполнить из колбэка (`fn hint(.., out: &mut
/// Hint)`) и держать в [`HintCache`]; [`Hint::clear`] очищает строки, не
/// трогая шрифт и префикс.
///
/// ```
/// use egui_hint::{Hint, HintKind};
///
/// let mut hint = Hint::new();
/// hint.title("Save").text("Writes the file").kbd("Ctrl+S");
/// assert_eq!(hint.lines().len(), 3);
/// hint.clear();
/// hint.push(HintKind::Dim, "offset 0x10");
/// assert_eq!(hint.lines[0].text, "offset 0x10");
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    /// Строки по порядку. Поле открыто для чтения и правки на месте; новые
    /// строки — через [`Hint::push`] и синонимы (префикс предупреждений).
    pub lines: Vec<HintLine>,
    font: HintFont,
    warning_prefix: String,
}

impl Hint {
    /// Пустая подсказка.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Очистить строки (буфер остаётся). Шрифт и префикс сохраняются.
    pub fn clear(&mut self) -> &mut Self {
        self.lines.clear();
        self
    }

    /// Добавить строку вида `kind`. Строке `Warning` префикс
    /// [`Hint::warning_prefix`] приписывается здесь, один раз при сборке, а
    /// не в каждом кадре показа.
    pub fn push(&mut self, kind: HintKind, text: impl Into<String>) -> &mut Self {
        let mut text = text.into();
        if kind == HintKind::Warning && !self.warning_prefix.is_empty() {
            text.insert(0, ' ');
            text.insert_str(0, &self.warning_prefix);
        }
        self.lines.push(HintLine { kind, text });
        self
    }

    /// Добавить заголовок.
    pub fn title(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Title, text)
    }

    /// Добавить обычную строку.
    pub fn text(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Text, text)
    }

    /// Добавить приглушённую строку.
    pub fn dim(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Dim, text)
    }

    /// Добавить предупреждение.
    pub fn warning(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Warning, text)
    }

    /// Добавить сочетание клавиш.
    pub fn kbd(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Kbd, text)
    }

    /// Шрифт строк. По умолчанию [`HintFont::Proportional`].
    pub fn font(&mut self, font: HintFont) -> &mut Self {
        self.font = font;
        self
    }

    /// Префикс строк `Warning`, добавляемых **после** вызова (глиф значка,
    /// который передаёт вызывающий: крейт значков не тянет), через пробел.
    /// Пустой — только цвет `skin.warn`.
    pub fn warning_prefix(&mut self, prefix: impl Into<String>) -> &mut Self {
        self.warning_prefix = prefix.into();
        self
    }

    /// Забрать подсказку по значению, оставив на месте пустую (как
    /// `Option::take`): конец цепочки во временном значении, когда нужна
    /// своя `Hint` — `let hint = Hint::new().title("Save").kbd("Ctrl+S").take();`.
    #[must_use]
    pub fn take(&mut self) -> Hint {
        std::mem::take(self)
    }

    /// Нет ни одной строки: такую подсказку не показывают.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Строки по порядку.
    pub fn lines(&self) -> &[HintLine] {
        &self.lines
    }

    /// Рисует строки в `ui` цветами скина.
    pub fn show(&self, ui: &mut Ui, skin: &OverlaySkin) {
        let mono_title = self.font != HintFont::Proportional;
        let mono_text = self.font == HintFont::Mono;
        for line in &self.lines {
            let text = line.text.as_str();
            match line.kind {
                HintKind::Title => {
                    let mut t = RichText::new(text).strong().color(skin.fg);
                    if mono_title {
                        t = t.monospace();
                    }
                    ui.label(t);
                }
                HintKind::Text => {
                    let mut t = RichText::new(text).color(skin.fg);
                    if mono_text {
                        t = t.monospace();
                    }
                    ui.label(t);
                }
                HintKind::Dim => {
                    ui.label(RichText::new(text).color(skin.fg_dim));
                }
                HintKind::Warning => {
                    ui.label(RichText::new(text).color(skin.warn));
                }
                HintKind::Kbd => {
                    // `Frame` рисует обводку внутрь своего rect.
                    Frame::new()
                        .fill(skin.field_bg)
                        .stroke(egui::Stroke::new(1.0, skin.border))
                        .corner_radius(3)
                        .inner_margin(Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(text).monospace().color(skin.fg));
                        });
                }
            }
        }
    }
}

/// Кэш содержимого по ключу. Владелец — вызывающий (поле его состояния):
/// подсказка пересобирается только при смене ключа, а не каждый кадр
/// наведения.
///
/// ```
/// use egui_hint::{Hint, HintCache};
///
/// let mut cache = HintCache::<u32>::new();
/// let mut built = 0;
/// for _ in 0..3 {
///     cache.get_or_build(7, || {
///         built += 1;
///         let mut h = Hint::new();
///         h.text("seven");
///         h
///     });
/// }
/// assert_eq!(built, 1);
/// assert!(cache.get(&7).is_some() && cache.get(&8).is_none());
/// ```
#[derive(Clone, Debug)]
pub struct HintCache<K: PartialEq> {
    slot: Option<(K, Hint)>,
}

impl<K: PartialEq> Default for HintCache<K> {
    fn default() -> Self {
        Self { slot: None }
    }
}

impl<K: PartialEq> HintCache<K> {
    /// Пустой кэш.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Подсказка для `key`, если она в кэше.
    pub fn get(&self, key: &K) -> Option<&Hint> {
        self.slot.as_ref().filter(|(k, _)| k == key).map(|(_, h)| h)
    }

    /// Положить подсказку для `key` (прежняя вытесняется).
    pub fn insert(&mut self, key: K, hint: Hint) -> &Hint {
        &self.slot.insert((key, hint)).1
    }

    /// Подсказка для `key`; `build` вызывается, только если кэш пуст или
    /// ключ другой.
    pub fn get_or_build(&mut self, key: K, build: impl FnOnce() -> Hint) -> &Hint {
        if self.slot.as_ref().is_some_and(|(k, _)| *k != key) {
            self.slot = None;
        }
        &self.slot.get_or_insert_with(|| (key, build())).1
    }

    /// Сбросить кэш: следующий `get_or_build` соберёт заново.
    pub fn clear(&mut self) {
        self.slot = None;
    }
}
