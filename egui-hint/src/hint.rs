//! Содержимое подсказки как данные, его кэш и отрисовка в скине.

use egui::{Frame, Margin, RichText, Ui};
use egui_mods_core::overlay::OverlaySkin;

/// Вид строки подсказки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Строка подсказки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HintLine {
    /// Вид строки.
    pub kind: HintKind,
    /// Текст строки.
    pub text: String,
}

/// Содержимое подсказки: строки по порядку сверху вниз.
///
/// Это данные: их можно собрать заранее и держать в [`HintCache`].
///
/// ```
/// use egui_hint::Hint;
///
/// let hint = Hint::new().title("Save").text("Writes the file").kbd("Ctrl+S");
/// assert_eq!(hint.lines().len(), 3);
/// assert!(!hint.is_empty());
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    lines: Vec<HintLine>,
    monospace: bool,
    warning_prefix: String,
}

impl Hint {
    /// Пустая подсказка.
    pub fn new() -> Self {
        Self::default()
    }

    fn push(mut self, kind: HintKind, text: impl Into<String>) -> Self {
        self.lines.push(HintLine {
            kind,
            text: text.into(),
        });
        self
    }

    /// Добавить заголовок.
    #[must_use]
    pub fn title(self, text: impl Into<String>) -> Self {
        self.push(HintKind::Title, text)
    }

    /// Добавить обычную строку.
    #[must_use]
    pub fn text(self, text: impl Into<String>) -> Self {
        self.push(HintKind::Text, text)
    }

    /// Добавить приглушённую строку.
    #[must_use]
    pub fn dim(self, text: impl Into<String>) -> Self {
        self.push(HintKind::Dim, text)
    }

    /// Добавить предупреждение.
    #[must_use]
    pub fn warning(self, text: impl Into<String>) -> Self {
        self.push(HintKind::Warning, text)
    }

    /// Добавить сочетание клавиш.
    #[must_use]
    pub fn kbd(self, text: impl Into<String>) -> Self {
        self.push(HintKind::Kbd, text)
    }

    /// Моноширинный шрифт для `Title` и `Text` (`Dim` и `Warning` меняют
    /// только цвет; у `Kbd` шрифт всегда моноширинный). По умолчанию `false`.
    #[must_use]
    pub fn monospace(mut self, on: bool) -> Self {
        self.monospace = on;
        self
    }

    /// Префикс строк `Warning` (глиф значка, который передаёт вызывающий:
    /// крейт значков не тянет). Пустой — только цвет `skin.warn`.
    #[must_use]
    pub fn warning_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.warning_prefix = prefix.into();
        self
    }

    /// Нет ни одной строки: такую подсказку не показывают.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Строки по порядку.
    pub fn lines(&self) -> &[HintLine] {
        &self.lines
    }

    /// Рисует строки в `ui` цветами скина.
    pub fn show(&self, ui: &mut Ui, skin: &OverlaySkin) {
        for line in &self.lines {
            let text = &line.text;
            match line.kind {
                HintKind::Title => {
                    let mut t = RichText::new(text).strong().color(skin.fg);
                    if self.monospace {
                        t = t.monospace();
                    }
                    ui.label(t);
                }
                HintKind::Text => {
                    let mut t = RichText::new(text).color(skin.fg);
                    if self.monospace {
                        t = t.monospace();
                    }
                    ui.label(t);
                }
                HintKind::Dim => {
                    ui.label(RichText::new(text).color(skin.fg_dim));
                }
                HintKind::Warning => {
                    let s = if self.warning_prefix.is_empty() {
                        text.clone()
                    } else {
                        format!("{} {text}", self.warning_prefix)
                    };
                    ui.label(RichText::new(s).color(skin.warn));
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
///         Hint::new().text("seven")
///     });
/// }
/// assert_eq!(built, 1);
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
    pub fn new() -> Self {
        Self::default()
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
