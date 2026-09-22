//! Адаптер `egui-listing` (фича `listing`): строки листинга → тело узла с
//! теми же цветами/ключами подсветки, подсказки и тема 1:1 с листингом.

use egui_listing::{
    CodeText, Hint as ListingHint, HintKind as LHintKind, Line, ListingConfig, ListingTheme,
    TokenRef, compose_code,
};

use crate::body::{Body, FontKind};
use crate::events::{Hint, HintKind};
use crate::theme::GraphTheme;

impl Body {
    /// Добавить строку листинга: код-часть по `compose_code` (паддинг
    /// мнемоники/комментария из `cfg`), цвета — `theme.color_for(class)`
    /// или явный `Token::color`, ключи подсветки — `Token::highlight_key`,
    /// `data` — адрес строки. `scratch` переиспользуется между вызовами.
    pub fn push_listing_line(
        &mut self,
        line: &Line,
        theme: &ListingTheme,
        cfg: &ListingConfig,
        scratch: &mut CodeText,
    ) {
        compose_code(line, cfg, scratch);
        let mut lb = self.line(line.address.unwrap_or(0));
        let text = scratch.text.as_str();
        let mut cursor = 0usize;
        for sp in scratch.spans.iter() {
            if sp.byte_start > cursor {
                lb.mono(&text[cursor..sp.byte_start], theme.punct);
            }
            let token = match sp.token {
                TokenRef::Prefix => line.prefix.as_ref(),
                TokenRef::Mnemonic => line.mnemonic.as_ref(),
                TokenRef::Operand(i) => line.operands.get(i),
                TokenRef::Comment => line.comment.as_ref(),
            };
            let piece = &text[sp.byte_start..sp.byte_end];
            match token {
                Some(t) => {
                    let color = t.color.unwrap_or_else(|| theme.color_for(t.class));
                    let font = if matches!(line.kind, egui_listing::LineKind::FunctionHeader)
                        && matches!(sp.token, TokenRef::Operand(_))
                    {
                        FontKind::Bold
                    } else {
                        FontKind::Mono
                    };
                    lb.span(piece, color, font);
                    if let Some(k) = t.highlight_key {
                        lb.key(k);
                    }
                }
                None => {
                    lb.mono(piece, theme.plain);
                }
            }
            cursor = sp.byte_end;
        }
        if cursor < text.len() {
            lb.mono(&text[cursor..], theme.punct);
        }
        if matches!(
            line.kind,
            egui_listing::LineKind::Blank | egui_listing::LineKind::Separator
        ) {
            lb.dim();
        }
    }
}

impl From<&ListingHint> for Hint {
    fn from(h: &ListingHint) -> Self {
        let mut out = Hint::default();
        for l in &h.lines {
            let kind = match l.kind {
                LHintKind::Title => HintKind::Title,
                LHintKind::Text => HintKind::Text,
                LHintKind::Dim => HintKind::Dim,
                LHintKind::Warning => HintKind::Warning,
            };
            out.push(kind, l.text.clone());
        }
        out
    }
}

impl GraphTheme {
    /// Тема графа из темы листинга: фон, текст, акцент, подсветка, шрифт.
    #[must_use]
    pub fn from_listing(t: &ListingTheme) -> Self {
        let mut g = if is_dark(t.bg) {
            Self::dark()
        } else {
            Self::light()
        };
        g.bg = t.bg;
        g.text = t.fg;
        g.text_dim = t.fg_dim;
        g.title = t.function;
        g.subtitle = t.fg_dim;
        g.node_border = t.hair;
        g.highlight = t.highlight;
        g.selection = t.accent;
        g.marquee = t.accent;
        g.minimap_view = t.accent;
        g.edge_flow = t.arrow;
        g.edge_true = t.arrow_conditional;
        g.edge_back = Some(t.arrow_loop);
        g.line_hover = t.hover;
        g.font_mono = t.font_family.clone();
        g
    }
}

fn is_dark(c: egui::Color32) -> bool {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    (u32::from(r) + u32::from(g) + u32::from(b)) < 3 * 128
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_listing::{LineBuilder, ListingConfig, ListingTheme};

    #[test]
    fn listing_line_becomes_colored_spans() {
        let theme = ListingTheme::dark();
        let cfg = ListingConfig::default();
        let mut line = Line::default();
        {
            let mut b = LineBuilder::new(&mut line);
            b.address(0x401000)
                .mnemonic("mov")
                .register("rax")
                .punct(", ")
                .register("rbx")
                .comment("hi");
        }
        let mut body = Body::new();
        let mut scratch = CodeText::default();
        body.push_listing_line(&line, &theme, &cfg, &mut scratch);
        let l = body.line_ref(0).unwrap();
        assert_eq!(l.meta.data, 0x401000);
        assert!(l.text.starts_with("mov"));
        assert!(l.text.contains("rax, rbx"));
        assert!(l.text.contains("; hi"));
        let reg = l
            .spans
            .iter()
            .find(|s| body.span_text(s) == "rax")
            .expect("спан регистра");
        assert_eq!(reg.color, theme.register);
        assert_ne!(reg.key, 0, "регистр получает ключ подсветки");
        let mn = l.spans.iter().find(|s| body.span_text(s) == "mov").unwrap();
        assert_eq!(mn.color, theme.mnemonic);
    }

    #[test]
    fn theme_from_listing_keeps_bg_and_accent() {
        let t = ListingTheme::dark();
        let g = GraphTheme::from_listing(&t);
        assert_eq!(g.bg, t.bg);
        assert_eq!(g.selection, t.accent);
        let mut lh = ListingHint::default();
        lh.push(LHintKind::Warning, "w");
        let h: Hint = (&lh).into();
        assert_eq!(h.lines[0].kind, HintKind::Warning);
    }
}
