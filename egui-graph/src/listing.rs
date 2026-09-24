//! Адаптер `egui-listing` (фича `listing`): строки листинга → тело узла с
//! теми же цветами/ключами подсветки, подсказки и тема 1:1 с листингом.

use egui_listing::{
    CodeText, Hint as ListingHint, HintKind as LHintKind, Line, ListingConfig, ListingTheme,
    compose_code, gap_color, token_color, token_underline,
};

use egui_mods_core::color::with_alpha;

use crate::body::{Body, FontKind, NO_DATA};
use crate::events::{Hint, HintKind};
use crate::theme::GraphTheme;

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

impl GraphTheme {
    /// Тема графа из темы листинга — одна палитра с листингом рядом.
    ///
    /// - Поверхности: фон — `bg`; заливка узла — от `bg` чуть к `fg`
    ///   (тёмная тема) или к белому (светлая); шапка — `sticky_bg`; рамка —
    ///   `hair`; миникарта/оверлей — из `bg`, а не из синеватых умолчаний.
    /// - Акцент `accent`: выделение, рамка hover, свечение, рамка и заливка
    ///   marquee, кольцо фокуса, вьюпорт миникарты, блоки.
    /// - Рёбра: `arrow` / `arrow_conditional` («истина») / `arrow_loop`
    ///   (обратные); «ложь» — первый цвет палитры листинга (`label`,
    ///   `tag_boundary`, `keyword`, `accent`), заметно отличный от истины,
    ///   обратных, потока и фона.
    /// - Текст: `fg`, `fg_dim`, `function` (заголовок), `highlight`,
    ///   `hover`; предупреждение tooltip — `tag_warning`; шрифт —
    ///   `font_family`.
    ///
    /// Тёмная/светлая база — по относительной яркости `bg` (WCAG).
    #[must_use]
    pub fn from_listing(t: &ListingTheme) -> Self {
        let dark = is_dark(t.bg);
        let mut g = if dark { Self::dark() } else { Self::light() };
        let (a_glow, a_fill) = if dark { (90, 30) } else { (70, 25) };
        g.bg = t.bg;
        g.node_bg = if dark {
            mix(t.bg, t.fg, 0.03)
        } else {
            mix(t.bg, egui::Color32::WHITE, 0.7)
        };
        g.header_bg = t.sticky_bg;
        g.node_border = t.hair;
        g.node_border_hover = mix(t.hair, t.accent, 0.6);
        g.title = t.function;
        g.subtitle = t.fg_dim;
        g.text = t.fg;
        g.text_dim = t.fg_dim;
        g.line_hover = t.hover;
        g.highlight = t.highlight;
        g.selection = t.accent;
        g.selection_glow = with_alpha(t.accent, a_glow);
        g.marquee = t.accent;
        g.marquee_fill = with_alpha(t.accent, a_fill);
        g.focus_ring = with_alpha(t.accent, 120);
        g.block = t.accent;
        g.edge_flow = t.arrow;
        g.edge_true = t.arrow_conditional;
        g.edge_back = Some(t.arrow_loop);
        g.edge_false = false_branch_color(t, g.edge_false);
        g.edge_label = t.fg;
        let panel = if dark {
            mix(t.bg, egui::Color32::BLACK, 0.3)
        } else {
            mix(t.bg, egui::Color32::WHITE, 0.5)
        };
        g.minimap_bg = with_alpha(panel, if dark { 210 } else { 220 });
        g.minimap_border = with_alpha(t.fg_dim, if dark { 120 } else { 140 });
        g.minimap_view = t.accent;
        g.overlay_bg = with_alpha(panel, if dark { 200 } else { 220 });
        g.overlay_fg = t.fg;
        g.tooltip_warning = t.tag_warning;
        g.font_mono = t.font_family.clone();
        g
    }
}

/// Минимальное расстояние (sRGB, евклидово) «различимых» цветов рёбер.
const DISTINCT: f32 = 72.0;

fn rgb_distance(a: egui::Color32, b: egui::Color32) -> f32 {
    let [ar, ag, ab, _] = a.to_srgba_unmultiplied();
    let [br, bg, bb, _] = b.to_srgba_unmultiplied();
    let d = |x: u8, y: u8| f32::from(x) - f32::from(y);
    (d(ar, br).powi(2) + d(ag, bg).powi(2) + d(ab, bb).powi(2)).sqrt()
}

/// Цвет ветви «ложь»: первый из палитры листинга, отличимый от «истины»,
/// обратных рёбер, потока и фона; иначе — `fallback` (умолчание базы).
fn false_branch_color(t: &ListingTheme, fallback: egui::Color32) -> egui::Color32 {
    let taken = [t.arrow_conditional, t.arrow_loop, t.arrow, t.bg];
    [t.label, t.tag_boundary, t.keyword, t.accent]
        .into_iter()
        .find(|&c| taken.iter().all(|&o| rgb_distance(c, o) >= DISTINCT))
        .unwrap_or(fallback)
}

/// Смесь `a → b` в доле `k` (sRGB, непрозрачная).
fn mix(a: egui::Color32, b: egui::Color32, k: f32) -> egui::Color32 {
    let [ar, ag, ab, _] = a.to_srgba_unmultiplied();
    let [br, bg, bb, _] = b.to_srgba_unmultiplied();
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
    egui::Color32::from_rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

/// Тёмный фон — по относительной яркости WCAG: ниже `0.179` белый текст
/// контрастнее чёрного (точка равного контраста; серый ≈ 118).
fn is_dark(c: egui::Color32) -> bool {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    let lin = egui::ecolor::linear_f32_from_gamma_u8;
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) < 0.179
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

    #[test]
    fn theme_from_listing_derives_surfaces_accent_and_distinct_false_edge() {
        for (name, t) in [
            ("dark", ListingTheme::dark()),
            ("light", ListingTheme::light()),
            ("ida", ListingTheme::ida()),
        ] {
            let g = GraphTheme::from_listing(&t);
            assert_eq!(g.bg, t.bg, "{name}");
            assert_eq!(g.header_bg, t.sticky_bg, "{name}: шапка — sticky_bg");
            assert_eq!(g.node_border, t.hair, "{name}");
            assert_eq!(g.tooltip_warning, t.tag_warning, "{name}");
            assert_eq!(g.edge_back, Some(t.arrow_loop), "{name}");
            // Заливка узла — между фоном и текстом/белым, не синеватый дефолт.
            let [br, ..] = t.bg.to_srgba_unmultiplied();
            let [nr, ng, nb, _] = g.node_bg.to_srgba_unmultiplied();
            assert!(nr == ng && ng == nb, "{name}: серая тема — серый узел");
            if is_dark(t.bg) {
                assert!(nr > br, "{name}: тёмная — узел светлее фона");
            } else {
                assert!(nr >= br, "{name}: светлая — узел не темнее фона");
            }
            // Акцент — во всех «выбранных» состояниях (сравнение в
            // премультиплицированном виде: обратный пересчёт округляет).
            for (what, c) in [
                ("selection_glow", g.selection_glow),
                ("marquee_fill", g.marquee_fill),
                ("focus_ring", g.focus_ring),
            ] {
                assert_eq!(c, with_alpha(t.accent, c.a()), "{name}: {what}");
            }
            assert_ne!(g.node_border_hover, g.node_border, "{name}");
            // «Ложь» отличима от «истины», обратных, потока и фона.
            for (what, other) in [
                ("true", g.edge_true),
                ("back", t.arrow_loop),
                ("flow", g.edge_flow),
                ("bg", g.bg),
            ] {
                let d = rgb_distance(g.edge_false, other);
                assert!(d >= DISTINCT, "{name}: false ~ {what} ({d})");
            }
        }
    }

    #[test]
    fn is_dark_uses_relative_luminance() {
        assert!(is_dark(egui::Color32::from_gray(22)));
        assert!(is_dark(egui::Color32::from_gray(110)));
        assert!(
            !is_dark(egui::Color32::from_gray(128)),
            "серый 128 — светлый"
        );
        assert!(!is_dark(egui::Color32::from_gray(250)));
        // Насыщенный зелёный ярок (чёрный текст контрастнее), хотя сумма
        // каналов мала; тёмно-синий — тёмный.
        assert!(!is_dark(egui::Color32::from_rgb(0, 170, 0)));
        assert!(is_dark(egui::Color32::from_rgb(30, 40, 140)));
    }
}
