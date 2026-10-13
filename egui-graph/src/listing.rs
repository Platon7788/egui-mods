//! Адаптер `egui-listing` (фича `listing`): строки листинга → тело узла с
//! теми же цветами/ключами подсветки и подсказки. Тема графа из палитры —
//! `egui_theme_kit::widgets::graph_theme`.

use egui_listing::{
    CodeText, Hint as ListingHint, HintKind as LHintKind, Line, ListingConfig, ListingTheme,
    compose_code, gap_color, token_color, token_underline,
};

use crate::body::{Body, FontKind, NO_DATA};
use crate::events::{Hint, HintKind};

impl Body {
    /// Добавить строку листинга: код-часть по `compose_code` (паддинг
    /// мнемоники/комментария из `cfg`, перенос комментариев в узлах не
    /// делается — длину режет `LayoutConfig::max_line_chars`).
    ///
    /// Цвета — **те же, что рисует листинг**: [`egui_listing::token_color`]
    /// (явный `Token::color`, цвет мнемоники из `knowledge`, `function` для
    /// имени в заголовке, `label` для метки блока, приглушение `Line::dim`),
    /// промежутки и разделитель — [`egui_listing::gap_color`]. Токен, который
    /// листинг подчёркивает ([`egui_listing::token_underline`] — имя функции
    /// в заголовке), в узле выделяется жирным. Ключи подсветки —
    /// `Token::highlight_key`. `data` строки — её адрес; строка без адреса
    /// (метка, разделитель, пустая) получает [`NO_DATA`], а не `0`.
    /// `scratch` переиспользуется между вызовами.
    pub fn push_listing_line(
        &mut self,
        line: &Line,
        theme: &ListingTheme,
        cfg: &ListingConfig,
        scratch: &mut CodeText,
    ) {
        compose_code(line, cfg, scratch);
        let gap = gap_color(line, theme);
        let mut lb = self.line(line.address.unwrap_or(NO_DATA));
        let text = scratch.text.as_str();
        let mut cursor = 0usize;
        for sp in scratch.spans.iter() {
            if sp.byte_start > cursor {
                lb.mono(&text[cursor..sp.byte_start], gap);
            }
            let piece = &text[sp.byte_start..sp.byte_end];
            let font = if token_underline(line, sp.token, theme).is_some() {
                FontKind::Bold
            } else {
                FontKind::Mono
            };
            lb.span(piece, token_color(line, sp.token, theme, cfg), font);
            if let Some(k) = scratch.token(line, sp.token).and_then(|t| t.highlight_key) {
                lb.key(k);
            }
            cursor = sp.byte_end;
        }
        if cursor < text.len() {
            lb.mono(&text[cursor..], gap);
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui_listing::{LineBuilder, LineKind, ListingConfig, ListingTheme, TokenClass, TokenRef};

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

    /// Все варианты `TokenRef` по имени. Без `_ =>`: новый вариант в
    /// egui-listing ломает сборку здесь, а не у потребителя моста.
    const fn token_ref_is_covered(t: TokenRef) -> bool {
        match t {
            TokenRef::Prefix | TokenRef::Mnemonic | TokenRef::Operand(_) | TokenRef::Comment => {
                true
            }
        }
    }

    #[test]
    fn listing_bridge_covers_every_token_ref() {
        let theme = ListingTheme::dark();
        let cfg = ListingConfig::default();
        let mut line = Line::default();
        {
            let mut b = LineBuilder::new(&mut line);
            b.address(0x401000)
                .prefix("rep")
                .mnemonic("movsb")
                .register("rdi")
                .punct(", ")
                .immediate("0x10")
                .comment("copy");
        }
        let mut scratch = CodeText::default();
        compose_code(&line, &cfg, &mut scratch);
        // Строка действительно порождает каждый вариант.
        let has = |f: fn(&TokenRef) -> bool| scratch.spans.iter().any(|s| f(&s.token));
        assert!(has(|t| matches!(t, TokenRef::Prefix)), "Prefix");
        assert!(has(|t| matches!(t, TokenRef::Mnemonic)), "Mnemonic");
        assert!(has(|t| matches!(t, TokenRef::Operand(_))), "Operand");
        assert!(has(|t| matches!(t, TokenRef::Comment)), "Comment");

        let mut body = Body::new();
        body.push_listing_line(&line, &theme, &cfg, &mut scratch);
        let l = body.line_ref(0).unwrap();
        // Каждый спан-токен листинга дошёл до тела узла ровно тем цветом,
        // которым его рисует сам листинг (`token_color`).
        for sp in scratch.spans.iter() {
            assert!(token_ref_is_covered(sp.token));
            assert!(
                scratch.token(&line, sp.token).is_some(),
                "{:?} без токена в строке",
                sp.token
            );
            let piece = &scratch.text[sp.byte_start..sp.byte_end];
            let got = l
                .spans
                .iter()
                .find(|s| body.span_text(s) == piece)
                .unwrap_or_else(|| panic!("спан {piece:?} ({:?})", sp.token));
            let want = token_color(&line, sp.token, &theme, &cfg);
            assert_eq!(got.color, want, "цвет {piece:?} ({:?})", sp.token);
        }
    }

    /// Цвета, которые листинг выбирает по виду строки, а не по классу
    /// токена, — те же и в узле; имя функции (подчёркнутое в листинге) —
    /// жирное; строка без адреса — `NO_DATA`, а не адрес 0.
    #[test]
    fn header_label_and_addressless_lines_match_listing() {
        let theme = ListingTheme::dark();
        let cfg = ListingConfig::default();
        let mut body = Body::new();
        let mut scratch = CodeText::default();

        let mut header = Line::default();
        LineBuilder::new(&mut header)
            .address(0x401000)
            .kind(LineKind::FunctionHeader)
            .label("sub_401000", egui_listing::SymbolId(1));
        body.push_listing_line(&header, &theme, &cfg, &mut scratch);
        let name = body
            .line_ref(0)
            .unwrap()
            .spans
            .iter()
            .find(|s| body.span_text(s) == "sub_401000")
            .copied()
            .expect("спан имени функции");
        assert_eq!(
            name.color, theme.function,
            "имя в заголовке — theme.function"
        );
        assert_eq!(
            name.font,
            FontKind::Bold,
            "подчёркнутое в листинге — жирное"
        );

        let mut sep = Line::default();
        LineBuilder::new(&mut sep).kind(LineKind::Separator);
        body.push_listing_line(&sep, &theme, &cfg, &mut scratch);
        let sep_ref = body.line_ref(1).unwrap();
        assert_eq!(sep_ref.meta.data, NO_DATA, "без адреса — не адрес 0");
        for s in sep_ref.spans {
            assert_eq!(s.color, gap_color(&sep, &theme), "разделитель — gap_color");
        }
    }

    /// `Line::dim` приглушает и токены, и промежутки — как в листинге.
    #[test]
    fn dimmed_line_is_dimmed_like_listing() {
        let theme = ListingTheme::dark();
        let cfg = ListingConfig::default();
        let mut line = Line::default();
        LineBuilder::new(&mut line)
            .address(0x10)
            .mnemonic("nop")
            .comment("x")
            .dim();
        let mut body = Body::new();
        let mut scratch = CodeText::default();
        body.push_listing_line(&line, &theme, &cfg, &mut scratch);
        let l = body.line_ref(0).unwrap();
        let mn = l.spans.iter().find(|s| body.span_text(s) == "nop").unwrap();
        assert_eq!(
            mn.color,
            token_color(&line, TokenRef::Mnemonic, &theme, &cfg)
        );
        assert_ne!(mn.color, theme.color_for(TokenClass::Mnemonic), "приглушён");
    }

    #[test]
    fn listing_hint_converts_kinds() {
        let mut lh = ListingHint::default();
        lh.push(LHintKind::Warning, "w");
        let h: Hint = (&lh).into();
        assert_eq!(h.lines[0].kind, HintKind::Warning);
    }
}
