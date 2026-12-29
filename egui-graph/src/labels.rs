//! Подписи виджета на языке приложения.

use smol_str::SmolStr;

/// Подписи графа ([`crate::GraphConfig::labels`]); `{ключ}` в тексте заменяется
/// значением.
///
/// Надписи пустого холста — отдельные поля: [`crate::GraphConfig::empty_text`] и
/// [`crate::BackgroundLayout::text`]. Всё сразу по-английски —
/// [`crate::GraphConfig::english`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphLabels {
    /// Строка статистики: `{nodes}`, `{edges}`, `{zoom}` (проценты), `{shown}`.
    pub stats: SmolStr,
    /// Имя графа для экранного диктора: `{nodes}`, `{edges}`.
    pub a11y_graph: SmolStr,
    /// Текущий узел для экранного диктора: `{title}`, `{incoming}`, `{outgoing}`.
    pub a11y_node: SmolStr,
}

impl Default for GraphLabels {
    fn default() -> Self {
        Self::russian()
    }
}

impl GraphLabels {
    fn build(ru: bool) -> Self {
        let t = |r, e| SmolStr::new_static(if ru { r } else { e });
        Self {
            stats: t(
                "{nodes} узлов · {edges} рёбер · zoom {zoom}% · показано {shown}",
                "{nodes} nodes · {edges} edges · zoom {zoom}% · {shown} shown",
            ),
            a11y_graph: t(
                "Граф: {nodes} узлов, {edges} рёбер",
                "Graph: {nodes} nodes, {edges} edges",
            ),
            a11y_node: t(
                "{title}; входящих {incoming}, исходящих {outgoing}",
                "{title}; {incoming} incoming, {outgoing} outgoing",
            ),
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
}
