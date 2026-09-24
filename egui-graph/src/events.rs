//! События кадра и подсказки.

use egui::Pos2;
use smallvec::SmallVec;

use crate::ids::NodeId;

/// Куда пришёл правый клик.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum ContextTarget {
    Node(NodeId),
    Canvas,
}

/// Что произошло за кадр. Индексы строк — в `Node::body`.
#[derive(Clone, Debug, Default)]
pub struct GraphEvents {
    pub clicked: Option<NodeId>,
    pub double_clicked: Option<NodeId>,
    /// Enter при фокусе (узел-якорь выделения).
    pub activated: Option<NodeId>,
    /// Клик по строке тела: `(узел, строка, data)`. `data ==`
    /// [`crate::body::NO_DATA`] — у строки нет полезной нагрузки (адреса).
    pub line_clicked: Option<(NodeId, usize, u64)>,
    pub hovered: Option<NodeId>,
    pub hovered_line: Option<(NodeId, usize, u64)>,
    /// ПКМ: цель и экранная позиция курсора.
    pub context: Option<(ContextTarget, Pos2)>,
    pub selection_changed: bool,
    /// Конец перетаскивания: новые позиции (графовые единицы, левый-верхний угол).
    pub node_moved: SmallVec<[(NodeId, Pos2); 4]>,
    /// Delete при непустом выделении.
    pub delete_requested: bool,
    /// Камера сдвинулась/изменила zoom.
    pub viewport_changed: bool,
    /// Раскладка пересчитана в этом кадре.
    pub layout_rebuilt: bool,
    /// Узлов нарисовано (после culling).
    pub shown: usize,
}

/// Вид строки подсказки.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum HintKind {
    Title,
    Text,
    Dim,
    Warning,
}

#[derive(Clone, Debug)]
pub struct HintLine {
    pub kind: HintKind,
    pub text: String,
}

/// Подсказка при наведении (заполняется `GraphView::hint`).
#[derive(Clone, Debug, Default)]
pub struct Hint {
    pub lines: Vec<HintLine>,
}

impl Hint {
    pub fn clear(&mut self) {
        self.lines.clear();
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    pub fn push(&mut self, kind: HintKind, text: impl Into<String>) -> &mut Self {
        self.lines.push(HintLine {
            kind,
            text: text.into(),
        });
        self
    }
    pub fn title(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Title, text)
    }
    pub fn text(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Text, text)
    }
    pub fn dim(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Dim, text)
    }
    pub fn warning(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(HintKind::Warning, text)
    }
}
