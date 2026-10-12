//! Раскраска код-части строки — единственный источник правды.
//!
//! Виджет красит галлею строки этими же функциями, поэтому мосты
//! (например, `egui-graph`: строки листинга в теле узла графа) получают
//! цвета 1:1 с листингом, не повторяя правила у себя:
//!
//! ```
//! # use egui_listing::{Line, LineBuilder, ListingConfig, ListingTheme, CodeText, compose_code};
//! # use egui_listing::{gap_color, token_color, token_underline};
//! let (theme, cfg) = (ListingTheme::dark(), ListingConfig::default());
//! let mut line = Line::default();
//! LineBuilder::new(&mut line).mnemonic("mov").register("rax");
//! let mut code = CodeText::default();
//! compose_code(&line, &cfg, &mut code);
//! let mut pos = 0;
//! for sp in &code.spans {
//!     let _gap = (&code.text[pos..sp.byte_start], gap_color(&line, &theme));
//!     let _tok = (
//!         &code.text[sp.byte_start..sp.byte_end],
//!         token_color(&line, sp.token, &theme, &cfg),
//!         token_underline(&line, sp.token, &theme),
//!     );
//!     pos = sp.byte_end;
//! }
//! ```
//!
//! Правила (по убыванию приоритета): явный [`crate::Token::color`] →
//! цвет мнемоники по категории (`knowledge`, `theme.mnemonic_flow`) →
//! имя в заголовке функции (`theme.function`) → имя в строке-метке блока
//! (`theme.label`) → цвет класса ([`ListingTheme::color_for`]). Текст вне
//! токенов (паддинг, разделитель `; ----`) — `theme.fg_dim`. Приглушённая
//! строка ([`Line::dim`]) смешивает итоговый цвет с фоном на
//! `theme.dim_mix`.

use crate::compose::TokenRef;
use crate::config::ListingConfig;
use crate::theme::ListingTheme;
use crate::types::{EditableRole, Line, LineKind, Token, TokenClass};
use egui::{Color32, Stroke};

/// Токен строки по ссылке из спана (`None` — такого токена нет).
fn token_of(line: &Line, r: TokenRef) -> Option<&Token> {
    match r {
        TokenRef::Prefix => line.prefix.as_ref(),
        TokenRef::Mnemonic => line.mnemonic.as_ref(),
        TokenRef::Operand(i) => line.operands.get(i),
        TokenRef::Comment => line.comment.as_ref(),
    }
}

/// Своя гарнитура токена ([`Token::font_family`]); `None` — основная.
pub(crate) fn token_family(line: &Line, r: TokenRef) -> Option<&egui::FontFamily> {
    token_of(line, r)?.font_family.as_ref()
}

/// Итоговый цвет токена `token` строки `line` — ровно тот, которым его
/// рисует листинг (с учётом `knowledge` из `cfg` и приглушения строки).
/// Ссылка на несуществующий токен — `theme.fg`.
#[must_use]
pub fn token_color(
    line: &Line,
    token: TokenRef,
    theme: &ListingTheme,
    cfg: &ListingConfig,
) -> Color32 {
    dim_color(base_color(line, token, theme, cfg), line, theme)
}

/// Цвет токена до приглушения строки.
fn base_color(line: &Line, r: TokenRef, theme: &ListingTheme, cfg: &ListingConfig) -> Color32 {
    let Some(tok) = token_of(line, r) else {
        return theme.fg;
    };
    if let Some(c) = tok.color {
        return c;
    }
    if r == TokenRef::Mnemonic
        && line.kind != LineKind::Text
        && let Some(c) = knowledge_mnemonic_color(cfg, theme, line)
    {
        return c;
    }
    match (line.kind, tok.class) {
        (LineKind::FunctionHeader, TokenClass::Symbol) => theme.function,
        (LineKind::BlockLabel, TokenClass::Symbol | TokenClass::Label) => theme.label,
        (_, c) => theme.color_for(c),
    }
}

/// Цвет текста строки вне токенов: паддинг между колонками, разделитель
/// [`LineKind::Separator`] (`; ----`). С приглушением строки.
#[must_use]
pub fn gap_color(line: &Line, theme: &ListingTheme) -> Color32 {
    dim_color(theme.fg_dim, line, theme)
}

/// Приглушить цвет, если строка приглушена ([`Line::dim`]): смешение с
/// `theme.bg` на долю `theme.dim_mix`. Иначе — цвет как есть. Так же
/// листинг приглушает колонки адреса и байтов.
#[must_use]
pub fn dim_color(color: Color32, line: &Line, theme: &ListingTheme) -> Color32 {
    if line.dim {
        dimmed(color, theme.bg, theme.dim_mix)
    } else {
        color
    }
}

/// Подчёркивание токена: имя функции в её заголовке (редактируемая метка
/// в [`LineKind::FunctionHeader`]) — линией `theme.function` толщиной
/// 1 px. `None` — без подчёркивания.
#[must_use]
pub fn token_underline(line: &Line, token: TokenRef, theme: &ListingTheme) -> Option<Stroke> {
    (line.kind == LineKind::FunctionHeader
        && token_of(line, token).is_some_and(|t| t.editable == EditableRole::Label))
    .then(|| Stroke::new(1.0, theme.function))
}

/// Цвет мнемоники по категории (`knowledge`), если слой включён.
fn knowledge_mnemonic_color(
    cfg: &ListingConfig,
    theme: &ListingTheme,
    line: &Line,
) -> Option<Color32> {
    #[cfg(feature = "knowledge")]
    {
        cfg.knowledge
            .as_ref()
            .and_then(|kn| kn.mnemonic_color(line.mnemonic_str(), theme))
    }
    #[cfg(not(feature = "knowledge"))]
    {
        let _ = (cfg, theme, line);
        None
    }
}

/// Смешать цвет с фоном на долю `mix` (`0.0` и `NaN` — без изменений):
/// общая утилита `egui_mods_core::color::mix_toward`.
pub(crate) use egui_mods_core::color::mix_toward as dimmed;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::LineBuilder;
    use crate::compose::{CodeText, compose_code};
    use crate::types::SymbolId;

    fn line(f: impl FnOnce(&mut LineBuilder<'_>)) -> Line {
        let mut l = Line::default();
        {
            let mut b = LineBuilder::new(&mut l);
            f(&mut b);
        }
        l
    }

    #[test]
    fn header_label_and_explicit_colors() {
        let t = ListingTheme::dark();
        let cfg = ListingConfig::default();
        let h = line(|b| {
            b.kind(LineKind::FunctionHeader)
                .address(0x10)
                .label("sub_10", SymbolId(1))
                .space()
                .keyword("proc near");
        });
        assert_eq!(token_color(&h, TokenRef::Operand(0), &t, &cfg), t.function);
        assert_eq!(token_color(&h, TokenRef::Operand(2), &t, &cfg), t.keyword);
        assert_eq!(
            token_underline(&h, TokenRef::Operand(0), &t),
            Some(Stroke::new(1.0, t.function))
        );
        assert_eq!(token_underline(&h, TokenRef::Operand(2), &t), None);

        let bl = line(|b| {
            b.kind(LineKind::BlockLabel)
                .block_label("loc_1", SymbolId(2));
        });
        assert_eq!(token_color(&bl, TokenRef::Operand(0), &t, &cfg), t.label);
        assert_eq!(token_underline(&bl, TokenRef::Operand(0), &t), None);

        let c = Color32::from_rgb(1, 2, 3);
        let ex = line(|b| {
            b.mnemonic("mov").register("rax").color_last(c);
        });
        assert_eq!(token_color(&ex, TokenRef::Operand(0), &t, &cfg), c);
        assert_eq!(token_color(&ex, TokenRef::Mnemonic, &t, &cfg), t.mnemonic);
        assert_eq!(token_color(&ex, TokenRef::Operand(9), &t, &cfg), t.fg);
    }

    #[test]
    fn dim_applies_to_tokens_and_gaps() {
        let t = ListingTheme::dark();
        let cfg = ListingConfig::default();
        let l = line(|b| {
            b.mnemonic("nop").dim();
        });
        let want = dimmed(t.mnemonic, t.bg, t.dim_mix);
        assert_ne!(want, t.mnemonic);
        assert_eq!(token_color(&l, TokenRef::Mnemonic, &t, &cfg), want);
        assert_eq!(gap_color(&l, &t), dimmed(t.fg_dim, t.bg, t.dim_mix));
        assert_eq!(dim_color(t.addr, &l, &t), dimmed(t.addr, t.bg, t.dim_mix));
        assert_eq!(dimmed(t.fg, t.bg, f32::NAN), t.fg, "NaN — без смешения");
    }

    #[test]
    fn widget_galley_uses_public_colors_section_by_section() {
        // Мост (egui-graph) обязан получить те же цвета, что галлея
        // листинга: секции `code_layout_job` сверяются с публичным API.
        let t = ListingTheme::light();
        let cfg = ListingConfig::default();
        for l in [
            line(|b| {
                b.address(1)
                    .prefix("rep")
                    .mnemonic("movsb")
                    .register("rdi")
                    .punct(", ")
                    .immediate("1")
                    .comment("c");
            }),
            line(|b| {
                b.kind(LineKind::FunctionHeader)
                    .address(2)
                    .label("f", SymbolId(3))
                    .space()
                    .keyword("proc")
                    .dim();
            }),
            line(|b| {
                b.kind(LineKind::Separator);
            }),
        ] {
            let mut code = CodeText::default();
            compose_code(&l, &cfg, &mut code);
            let job =
                crate::widget::code_layout_job(&code, &l, &t.font(12.0), &t, &cfg, 19.0, None);
            let mut want = Vec::new();
            let mut pos = 0;
            for sp in &code.spans {
                if sp.byte_start > pos {
                    want.push((gap_color(&l, &t), Stroke::NONE));
                }
                want.push((
                    token_color(&l, sp.token, &t, &cfg),
                    token_underline(&l, sp.token, &t).unwrap_or(Stroke::NONE),
                ));
                pos = sp.byte_end;
            }
            if pos < code.text.len() {
                want.push((gap_color(&l, &t), Stroke::NONE));
            }
            let got: Vec<_> = job
                .sections
                .iter()
                .map(|s| (s.format.color, s.format.underline))
                .collect();
            assert_eq!(got, want, "{:?}", code.text);
        }
    }

    #[cfg(feature = "knowledge")]
    #[test]
    fn knowledge_flow_mnemonic_color() {
        let t = ListingTheme::dark();
        let cfg = ListingConfig {
            knowledge: Some(crate::knowledge::Knowledge::default()),
            ..Default::default()
        };
        let l = line(|b| {
            b.mnemonic("call").register("rax");
        });
        assert_eq!(
            token_color(&l, TokenRef::Mnemonic, &t, &cfg),
            t.mnemonic_flow
        );
        let plain = ListingConfig::default();
        assert_eq!(token_color(&l, TokenRef::Mnemonic, &t, &plain), t.mnemonic);
    }
}
