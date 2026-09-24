//! Экспорт: DOT (Graphviz) и SVG. Обе функции чистые — возвращают строку.

use std::fmt::Write as _;

use egui::{Color32, Rect};

use crate::body::FontKind;
use crate::config::{Direction, GraphConfig};
use crate::graph::Graph;
use crate::state::GraphState;
use crate::theme::GraphTheme;

/// Параметры DOT.
#[derive(Clone, Copy, Debug)]
pub struct DotOptions {
    /// Включать строки тела в label.
    pub body: bool,
    /// Писать `pos="x,y!"` из раскладки (нужен `state`).
    pub positions: bool,
    /// `rankdir` по `cfg.layout.direction`.
    pub rankdir_from_direction: bool,
}

impl Default for DotOptions {
    fn default() -> Self {
        Self {
            body: true,
            positions: true,
            rankdir_from_direction: true,
        }
    }
}

fn hex(c: Color32) -> String {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Экранирование строки DOT (в двойных кавычках); `\n` → `\l`.
fn escape_dot(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\l"),
            '\r' => {}
            c => out.push(c),
        }
    }
}

/// Экранирование текста/атрибута XML 1.0. `\t` `\n` `\r` — символьными
/// ссылками (в атрибуте литерал нормализовался бы в пробел, а `\r` в
/// тексте — в `\n`); прочие C0 и не-символы `U+FFFE`/`U+FFFF` в XML
/// недопустимы вовсе (документ не парсится) — заменяются на `U+FFFD`.
fn escape_xml(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\u{0}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
}

/// Экспорт в DOT. Узлы — `n<slot>`, цвета по теме, позиции из состояния.
pub fn export_dot<N>(
    graph: &Graph<N>,
    state: Option<&GraphState>,
    cfg: &GraphConfig,
    theme: &GraphTheme,
    opts: &DotOptions,
) -> String {
    let mut s = String::with_capacity(graph.node_count() * 160 + graph.edge_count() * 48);
    s.push_str("digraph G {\n");
    if graph.is_empty() {
        s.push_str("}\n");
        return s;
    }
    if opts.rankdir_from_direction {
        let dir = match cfg.layout.direction {
            Direction::TopDown => "TB",
            Direction::LeftRight => "LR",
        };
        let _ = writeln!(s, "  rankdir={dir};");
    }
    let _ = writeln!(
        s,
        "  bgcolor=\"{}\";\n  node [shape=box style=\"filled,rounded\" fontname=\"monospace\" fontsize=10 fontcolor=\"{}\" fillcolor=\"{}\"];\n  edge [fontname=\"monospace\" fontsize=9];",
        hex(theme.bg),
        hex(theme.text),
        hex(theme.node_bg)
    );
    let mut label = String::new();
    for (id, node) in graph.nodes() {
        label.clear();
        escape_dot(&node.title, &mut label);
        if let Some(sub) = &node.subtitle {
            label.push_str("  ");
            escape_dot(sub, &mut label);
        }
        label.push_str("\\l");
        if opts.body && !node.body.is_empty() {
            let mut body = String::new();
            node.body.plain_text(&mut body);
            escape_dot(&body, &mut label);
            label.push_str("\\l");
        }
        let color = node.color.unwrap_or(theme.node_color(node.kind));
        let _ = write!(
            s,
            "  n{} [label=\"{}\" color=\"{}\"",
            id.slot(),
            label,
            hex(color)
        );
        if opts.positions
            && let Some(st) = state
            && let Some(r) = st.position(id)
        {
            // Graphviz: y вверх, единицы — points (72/дюйм); 1 px ≈ 1 pt.
            let c = r.center();
            let _ = write!(s, " pos=\"{:.1},{:.1}!\"", c.x, -c.y);
        }
        s.push_str("];\n");
    }
    for (_, e) in graph.edges() {
        let color = e.color.unwrap_or(theme.edge_color(e.kind));
        let _ = write!(
            s,
            "  n{} -> n{} [color=\"{}\"",
            e.from.slot(),
            e.to.slot(),
            hex(color)
        );
        if let Some(l) = &e.label {
            let mut esc = String::new();
            escape_dot(l, &mut esc);
            let _ = write!(s, " label=\"{esc}\"");
        }
        s.push_str("];\n");
    }
    s.push_str("}\n");
    s
}

/// Экспорт в SVG с позициями и маршрутами из состояния (нужен хотя бы один
/// кадр виджета). Пустой граф — пустой валидный документ.
pub fn export_svg<N>(
    graph: &Graph<N>,
    state: &GraphState,
    cfg: &GraphConfig,
    theme: &GraphTheme,
) -> String {
    let bounds = state.layout_bounds().unwrap_or(Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::Vec2::new(200.0, 100.0),
    ));
    let pad = 24.0;
    let vb = bounds.expand(pad);
    let mut s = String::with_capacity(graph.node_count() * 512 + graph.edge_count() * 128);
    let _ = writeln!(
        s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.0}\" height=\"{:.0}\" viewBox=\"{:.1} {:.1} {:.1} {:.1}\" style=\"background:{}\">\n",
        vb.width(),
        vb.height(),
        vb.min.x,
        vb.min.y,
        vb.width(),
        vb.height(),
        hex(theme.bg)
    );
    let _ = writeln!(
        s,
        "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{}\"/>",
        vb.min.x,
        vb.min.y,
        vb.width(),
        vb.height(),
        hex(theme.bg)
    );
    if graph.is_empty() {
        s.push_str("</svg>\n");
        return s;
    }
    let font = cfg.font_size;
    let line_h = cfg.line_height();
    let header_h = cfg.header_height();
    // Рёбра.
    let res = &state.layout.result;
    let _ = writeln!(s, "<g fill=\"none\" stroke-width=\"1.5\">");
    for path in &res.paths {
        let Some(edge) = graph.edge_by_slot(path.edge) else {
            continue;
        };
        let mut color = edge.color.unwrap_or(theme.edge_color(edge.kind));
        if path.reversed
            && !path.self_loop
            && edge.color.is_none()
            && let Some(b) = theme.edge_back
        {
            color = b;
        }
        let (points, arrow): (&[egui::Pos2], _) = match state.path_overrides.get(&path.edge) {
            Some(o) => (&o.points, o.arrow),
            None => (res.path_points(path), path.arrow),
        };
        if points.len() < 2 {
            continue;
        }
        s.push_str("<path d=\"");
        for (i, p) in points.iter().enumerate() {
            let _ = write!(
                s,
                "{}{:.1} {:.1}",
                if i == 0 { "M" } else { " L" },
                p.x,
                p.y
            );
        }
        let _ = writeln!(s, "\" stroke=\"{}\"/>", hex(color));
        // Стрелка.
        let tip = arrow.0;
        let dir = arrow.1.normalized();
        let perp = egui::Vec2::new(-dir.y, dir.x);
        let base = tip - dir * 8.0;
        let a = base + perp * 3.0;
        let b = base - perp * 3.0;
        let _ = writeln!(
            s,
            "<polygon points=\"{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}\" fill=\"{}\" stroke=\"none\"/>",
            tip.x,
            tip.y,
            a.x,
            a.y,
            b.x,
            b.y,
            hex(color)
        );
    }
    s.push_str("</g>\n");
    // Узлы.
    let mut esc = String::new();
    for (id, node) in graph.nodes() {
        let Some(r) = state.position(id) else {
            continue;
        };
        let kind = node.color.unwrap_or(theme.node_color(node.kind));
        let _ = writeln!(
            s,
            "<g><rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{}\" fill=\"{}\" stroke=\"{}\"/>",
            r.min.x,
            r.min.y,
            r.width(),
            r.height(),
            theme.node_radius,
            hex(theme.node_bg),
            hex(theme.node_border)
        );
        let _ = writeln!(
            s,
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{}\"/><rect x=\"{:.1}\" y=\"{:.1}\" width=\"3\" height=\"{:.1}\" fill=\"{}\"/>",
            r.min.x,
            r.min.y,
            r.width(),
            header_h,
            hex(theme.header_bg),
            r.min.x,
            r.min.y,
            header_h,
            hex(kind)
        );
        let text_x = r.min.x + crate::render::text_inset(cfg);
        esc.clear();
        escape_xml(&node.title, &mut esc);
        let _ = writeln!(
            s,
            "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"monospace\" font-size=\"{font}\" font-weight=\"bold\" fill=\"{}\">{esc}</text>",
            text_x,
            r.min.y + header_h * 0.5 + font * 0.35,
            hex(theme.title)
        );
        if let Some(sub) = &node.subtitle {
            esc.clear();
            escape_xml(sub, &mut esc);
            let _ = writeln!(
                s,
                "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\" font-family=\"monospace\" font-size=\"{font}\" fill=\"{}\">{esc}</text>",
                r.max.x - cfg.node_padding.x,
                r.min.y + header_h * 0.5 + font * 0.35,
                hex(theme.subtitle)
            );
        }
        let shown = state
            .layout
            .lines_shown
            .get(id.slot() as usize)
            .copied()
            .unwrap_or(node.body.line_count() as u32) as usize;
        for i in 0..shown.min(node.body.line_count()) {
            let Some(l) = node.body.line_ref(i) else {
                continue;
            };
            let y = r.min.y
                + header_h
                + cfg.node_padding.y
                + i as f32 * line_h
                + line_h * 0.5
                + font * 0.35;
            let _ = write!(
                s,
                "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"monospace\" font-size=\"{font}\" xml:space=\"preserve\"",
                text_x, y
            );
            // Приглушённая строка — та же непрозрачность, что в виджете.
            if l.meta.dim {
                s.push_str(" opacity=\"0.55\"");
            }
            s.push('>');
            // Обрезка длинной строки — как в виджете: ширина узла под неё.
            let keep = crate::render::visible_chars(l.meta.chars, cfg.layout.max_line_chars);
            for sp in l.spans {
                let mut text = node.body.span_text(sp);
                if let Some(k) = keep {
                    if sp.chars.0 >= k {
                        break;
                    }
                    if sp.chars.1 > k {
                        text = crate::render::char_prefix(text, (k - sp.chars.0) as usize);
                    }
                }
                esc.clear();
                escape_xml(text, &mut esc);
                let _ = write!(s, "<tspan fill=\"{}\"", hex(sp.color));
                match sp.font {
                    FontKind::Mono => {}
                    FontKind::Bold => s.push_str(" font-weight=\"bold\""),
                    FontKind::Ui => s.push_str(" font-family=\"sans-serif\""),
                }
                let _ = write!(s, ">{esc}</tspan>");
            }
            if keep.is_some() {
                let _ = write!(s, "<tspan fill=\"{}\">…</tspan>", hex(theme.text_dim));
            }
            s.push_str("</text>\n");
        }
        s.push_str("</g>\n");
    }
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::EdgeKind;

    #[test]
    fn dot_escapes_and_lists_edges() {
        let mut g: Graph<()> = Graph::new();
        let a = g.node_builder(()).title("say \"hi\"").finish();
        let b = g
            .node_builder(())
            .title("b")
            .body(|bd| {
                bd.line(0).mono("x\\y", Color32::WHITE);
            })
            .finish();
        g.connect(a, b, EdgeKind::True);
        let cfg = GraphConfig::default();
        let theme = GraphTheme::dark();
        let s = export_dot(&g, None, &cfg, &theme, &DotOptions::default());
        assert!(s.starts_with("digraph G {"));
        assert!(s.contains("n0 -> n1"));
        assert!(s.contains("say \\\"hi\\\""));
        assert!(s.contains("x\\\\y"));
        assert!(s.contains("rankdir=TB"));
        assert!(!s.contains("pos="), "без состояния позиций нет");
        let empty: Graph<()> = Graph::new();
        assert_eq!(
            export_dot(&empty, None, &cfg, &theme, &DotOptions::default()),
            "digraph G {\n}\n"
        );
    }

    #[test]
    fn escape_xml_output_is_valid_xml_text() {
        let mut out = String::new();
        escape_xml(
            "a<b>&\"c\"\t\n\r\u{0}\u{1F}\u{7F}\u{FFFE}\u{FFFF}é",
            &mut out,
        );
        assert_eq!(
            out,
            "a&lt;b&gt;&amp;&quot;c&quot;&#9;&#10;&#13;\u{FFFD}\u{FFFD}\u{7F}\u{FFFD}\u{FFFD}é"
        );
    }

    #[test]
    fn svg_empty_is_valid() {
        let g: Graph<()> = Graph::new();
        let st = GraphState::new();
        let s = export_svg(&g, &st, &GraphConfig::default(), &GraphTheme::dark());
        assert!(s.starts_with("<svg"));
        assert!(s.trim_end().ends_with("</svg>"));
    }
}
