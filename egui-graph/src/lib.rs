//! # egui-graph
//!
//! Универсальный движок графов для egui 0.37: слоистая раскладка
//! (Sugiyama: циклы → слои → dummy → barycenter → Brandes–Köpf) с
//! ортогональным роутингом рёбер по дорожкам, камера с плавным zoom к
//! курсору, выделение (клик / Ctrl / Shift / рамка), перетаскивание узлов,
//! клавиатурная навигация, миникарта, LOD по физическим пикселям шрифта и
//! кэш галлей по `(узел, px)`,
//! анимации перестроения/фокусировки, экспорт DOT и SVG.
//!
//! Первый потребитель — CFG в дизассемблере (узел = базовый блок, тело —
//! строки листинга), второй — редактор потоков задач (`LayoutKind::Manual`,
//! `Direction::LeftRight`). Крейт ничего не знает о дизассемблере: адаптер
//! `egui-listing` — под фичей `listing`.
//!
//! Данные у потребителя ([`Graph`]), состояние у виджета ([`GraphState`]),
//! события наружу ([`GraphEvents`]). Актуальное описание — README крейта.

pub mod body;
pub mod camera;
pub mod config;
pub mod events;
pub mod export;
mod gesture;
pub mod graph;
pub mod ids;
mod input;
mod job;
pub mod labels;
pub mod layout;
#[cfg(feature = "listing")]
pub mod listing;
mod render;
pub mod state;
pub mod theme;
pub mod view;
mod widget;

pub use body::{Body, FontKind, LineBuilder, LineMeta, LineRef, Span};
pub use camera::Camera;
pub use config::{
    BackgroundLayout, Corner, Direction, EdgeStyle, GraphConfig, GraphCopyLimits, GridStyle,
    InputConfig, InputPreset, LayoutConfig, LayoutKind, LodConfig, MinimapConfig, PulseConfig,
};
pub use events::{ContextTarget, CopyRejection, GraphEvents, Hint, HintKind, HintLine};
pub use export::{DotOptions, export_dot, export_svg};
pub use graph::{Edge, EdgeKind, Graph, Node, NodeBuilder, NodeKind};
pub use ids::{EdgeId, NodeId};
pub use input::copy_text;
pub use labels::GraphLabels;
pub use layout::{EdgePath, Layer, LayoutEdge, LayoutInput, LayoutResult, layout, round_corners};
pub use state::{GraphState, GraphStats};
pub use theme::GraphTheme;
pub use view::{GraphView, NoView};
pub use widget::{graph_view, graph_view_with};
