//! Регрессии обычных attributes и ограниченного разбора незавершённого текста.
use code_editor::{Language, LineState, lang::tokenize_line, token::TokenKind};

#[test]
fn crlf_and_lf_keep_identical_yaml_markdown_ini_tokens_and_carry() {
    for (language, lines) in [
        (
            Language::Yaml,
            vec!["key: |", "", "  Привет", "", "  世界", "next: 2"],
        ),
        (Language::Yaml, vec!["key: |2", "", "  text", "", "next: 2"]),
        (
            Language::Markdown,
            vec!["```rust", "fn main() {}", "```", "---", "#", "plain"],
        ),
        (
            Language::Ini,
            vec!["path=first\\", " second", "enabled=true", "[section]"],
        ),
    ] {
        let mut lf_state = LineState::Code;
        let mut crlf_state = LineState::Code;
        for line in lines {
            let crlf_line = format!("{line}\r");
            let (lf, next_lf) = tokenize_line(line, &language, lf_state);
            let (crlf, next_crlf) = tokenize_line(&crlf_line, &language, crlf_state);
            valid_ranges(&crlf_line, &crlf);
            let ranges = |tokens: &[code_editor::token::Token]| {
                tokens
                    .iter()
                    .map(|t| (t.kind, t.start, t.len))
                    .collect::<Vec<_>>()
            };
            assert_eq!(ranges(&lf), ranges(&crlf), "{language:?}/{line:?}");
            assert_eq!(next_lf, next_crlf, "{language:?}/{line:?}");
            lf_state = next_lf;
            crlf_state = next_crlf;
        }
        assert_eq!(crlf_state, LineState::Code);
    }
}

fn valid_ranges(line: &str, tokens: &[code_editor::token::Token]) {
    let mut end = 0;
    for token in tokens {
        assert!(token.len > 0);
        assert!(token.start >= end);
        end = token.start.checked_add(token.len).unwrap();
        assert!(end <= line.len());
        assert!(line.is_char_boundary(token.start));
        assert!(line.is_char_boundary(end));
    }
}

#[test]
fn rust_attribute_delimiters_inside_literals_and_comments_do_not_leak_string_state() {
    for line in [
        r##"#[doc = "]"]"##,
        r##"#[doc = "[é]"]"##,
        r##"#[doc = r#"]"#]"##,
        r##"#[doc = br#"]"#]"##,
        r##"#[doc = cr#"]"#]"##,
        r##"#[example(']')]"##,
        r##"#[example(/* ] /* [ */ */ true)]"##,
    ] {
        let (tokens, state) = tokenize_line(line, &Language::Rust, LineState::Code);
        assert_eq!(state, LineState::Code, "{line}");
        valid_ranges(line, &tokens);
        assert_eq!(tokens.len(), 1, "{line}");
        assert_eq!(tokens[0].kind, TokenKind::Attribute);
        assert_eq!(tokens[0].len, line.len());
        let (next, state) = tokenize_line("pub fn main() {}", &Language::Rust, state);
        assert_eq!(state, LineState::Code);
        assert_eq!(next[0].kind, TokenKind::Keyword);
    }
}

#[test]
fn rust_attribute_open_literal_or_comment_keeps_its_state() {
    for (first, second) in [
        (r##"#[doc = "start"##, r##"end"] pub fn f() {}"##),
        (r##"#[doc = r#"start"##, r##"end"#] pub fn f() {}"##),
        ("#[example(/* start", "end */)] pub fn f() {}"),
    ] {
        let (_, state) = tokenize_line(first, &Language::Rust, LineState::Code);
        assert_ne!(state, LineState::Code);
        let (tokens, state) = tokenize_line(second, &Language::Rust, state);
        assert_eq!(state, LineState::Code);
        assert_eq!(tokens[0].kind, TokenKind::Attribute);
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
        valid_ranges(second, &tokens);
    }
}

#[test]
fn rust_multiline_attributes_keep_outer_depth_and_empty_lines() {
    let mut state = LineState::Code;
    for line in [
        "#[example(",
        "",
        " [1, 2], // ]",
        " /* nested /* ] */",
        " ] */ true",
        " )]",
    ] {
        let (tokens, next) = tokenize_line(line, &Language::Rust, state);
        valid_ranges(line, &tokens);
        assert!(tokens.iter().all(|t| t.kind == TokenKind::Attribute));
        state = next;
    }
    assert_eq!(state, LineState::Code);
    let (tokens, _) = tokenize_line("pub fn f() {}", &Language::Rust, state);
    assert_eq!(tokens[0].kind, TokenKind::Keyword);
}

#[test]
fn markdown_large_unclosed_delimiters_preserve_tokens() {
    for marker in ['[', '<'] {
        let line = marker.to_string().repeat(100_000);
        let (tokens, state) = tokenize_line(&line, &Language::Markdown, LineState::Code);
        assert_eq!(state, LineState::Code);
        assert_eq!(tokens.len(), 100_000);
        assert!(tokens.iter().all(|t| t.kind == TokenKind::Punctuation));
        valid_ranges(&line, &tokens);
    }
    let line = format!("{}>", "<".repeat(100_000));
    let (tokens, _) = tokenize_line(&line, &Language::Markdown, LineState::Code);
    assert_eq!(tokens.len(), 100_001);
    valid_ranges(&line, &tokens);
    // Различные длины code delimiter раньше повторно просматривали весь хвост.
    let line: String = (1..=700).map(|n| format!("{}é ", "`".repeat(n))).collect();
    let (tokens, state) = tokenize_line(&line, &Language::Markdown, LineState::Code);
    assert_eq!(state, LineState::Code);
    assert_eq!(
        tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Punctuation)
            .count(),
        700
    );
    valid_ranges(&line, &tokens);
}

#[test]
fn markdown_forward_scans_keep_separate_links_and_code_spans() {
    let line = "[é](one) [x](two) `<x>` ``a`b`` <https://example.com>";
    let (tokens, _) = tokenize_line(line, &Language::Markdown, LineState::Code);
    valid_ranges(line, &tokens);
    let strings: Vec<_> = tokens
        .iter()
        .filter(|t| t.kind == TokenKind::String)
        .map(|t| &line[t.start..t.start + t.len])
        .collect();
    assert_eq!(
        strings,
        ["one", "two", "`<x>`", "``a`b``", "<https://example.com>"]
    );
}

#[test]
fn toml_large_dotted_paths_share_lookahead_but_keep_key_classification() {
    for tail in [" = 1", " # comment"] {
        let line = format!("{}a{tail}", "a.".repeat(100_000));
        let (tokens, state) = tokenize_line(&line, &Language::Toml, LineState::Code);
        assert_eq!(state, LineState::Code);
        valid_ranges(&line, &tokens);
        let kind = if tail.starts_with(" =") {
            TokenKind::Attribute
        } else {
            TokenKind::Identifier
        };
        assert_eq!(tokens.iter().filter(|t| t.kind == kind).count(), 100_001);
    }
    let line = r#"a."b".c = "value""#;
    let (tokens, _) = tokenize_line(line, &Language::Toml, LineState::Code);
    assert_eq!(
        tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Attribute)
            .count(),
        3
    );
    assert_eq!(
        tokens
            .iter()
            .filter(|t| t.kind == TokenKind::String)
            .count(),
        1
    );
}

#[test]
fn rhai_unfinished_deep_templates_use_bounded_conservative_fallback() {
    let line = "`${".repeat(100_000);
    let (tokens, state) = tokenize_line(&line, &Language::Rhai, LineState::Code);
    valid_ranges(&line, &tokens);
    assert!(matches!(state, LineState::Str { quote: b'`', .. }));
    assert_eq!(tokens.last().unwrap().kind, TokenKind::String);
    assert_eq!(
        tokens.last().unwrap().start + tokens.last().unwrap().len,
        line.len()
    );
    assert!(
        tokens.len() < 200,
        "дальше лимита остаток становится одним token"
    );
}

#[test]
fn xml_cdata_preserves_multiline_text_and_resumes_markup() {
    let (_, mut state) = tokenize_line("<root><![CDATA[", &Language::Xml, LineState::Code);
    assert_eq!(state, LineState::XmlCdata);
    for line in ["", "<a>&amp;é</a>", "partial ]] delimiter"] {
        let (tokens, next) = tokenize_line(line, &Language::Xml, state);
        valid_ranges(line, &tokens);
        assert!(tokens.iter().all(|t| t.kind == TokenKind::String));
        assert_eq!(next, LineState::XmlCdata);
        state = next;
    }
    let line = "end ]]><b key=\"value\"/>";
    let (tokens, state) = tokenize_line(line, &Language::Xml, state);
    valid_ranges(line, &tokens);
    assert_eq!(state, LineState::Code);
    assert_eq!(tokens[0].kind, TokenKind::String);
    assert!(
        tokens
            .iter()
            .any(|t| t.kind == TokenKind::Keyword && &line[t.start..t.start + t.len] == "b")
    );
}

#[test]
fn xml_multiline_tag_and_quoted_value_preserve_attribute_colours() {
    let (_, state) = tokenize_line("<node", &Language::Xml, LineState::Code);
    assert!(matches!(state, LineState::XmlTag { quote: 0, .. }));
    let (tokens, state) = tokenize_line(" key=\"é >", &Language::Xml, state);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::TypeName));
    assert!(matches!(state, LineState::XmlTag { quote: b'"', .. }));
    let (_, state) = tokenize_line("", &Language::Xml, state);
    let line = "&amp; end\">text <child/>";
    let (tokens, state) = tokenize_line(line, &Language::Xml, state);
    valid_ranges(line, &tokens);
    assert_eq!(state, LineState::Code);
    assert_eq!(tokens[0].kind, TokenKind::MacroCall);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
}

#[test]
fn html_multiline_script_tag_enters_raw_body_only_after_closing_angle() {
    let (_, state) = tokenize_line("<script", &Language::Xml, LineState::Code);
    assert!(matches!(state, LineState::XmlTag { raw: 1, .. }));
    let (_, state) = tokenize_line("type=", &Language::Xml, state);
    assert!(matches!(state, LineState::XmlTag { value: true, .. }));
    let (_, state) = tokenize_line("\"text/javascript\">", &Language::Xml, state);
    assert_eq!(state, LineState::HtmlRaw { is_style: false });
    let (tokens, state) = tokenize_line("if (a < b) {}", &Language::Xml, state);
    assert_eq!(tokens[0].kind, TokenKind::String);
    assert_eq!(state, LineState::HtmlRaw { is_style: false });
    let (_, state) = tokenize_line("</script>", &Language::Xml, state);
    assert_eq!(state, LineState::Code);
}

#[test]
fn html_script_raw_close_requires_exact_tag_name() {
    let state = LineState::HtmlRaw { is_style: false };
    let line = "text </script-other> more";
    let (tokens, next) = tokenize_line(line, &Language::Xml, state);
    assert_eq!(next, state);
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, TokenKind::String);
    let (_, state) = tokenize_line("</script", &Language::Xml, state);
    assert!(matches!(state, LineState::XmlTag { .. }));
    let (_, state) = tokenize_line(">", &Language::Xml, state);
    assert_eq!(state, LineState::Code);
}

#[test]
fn yaml_compact_mapping_block_indent_stops_before_sibling_key() {
    let (_, state) = tokenize_line("- text: |", &Language::Yaml, LineState::Code);
    assert_eq!(state, LineState::YamlBlockPending { minimum: 3 });
    let (_, state) = tokenize_line("    content", &Language::Yaml, state);
    assert_eq!(state, LineState::YamlBlock { indent: 4 });
    let (tokens, state) = tokenize_line("  next: 1", &Language::Yaml, state);
    assert_eq!(state, LineState::Code);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Attribute));
}

#[test]
fn yaml_explicit_indent_and_pending_blank_lines_keep_content_rules() {
    let (_, state) = tokenize_line("  text: |2-", &Language::Yaml, LineState::Code);
    assert_eq!(state, LineState::YamlBlock { indent: 4 });
    let (tokens, state) = tokenize_line("    # content", &Language::Yaml, state);
    assert_eq!(state, LineState::YamlBlock { indent: 4 });
    assert!(tokens.iter().any(|t| t.kind == TokenKind::String));
    let (_, pending) = tokenize_line("- - >", &Language::Yaml, LineState::Code);
    assert_eq!(pending, LineState::YamlBlockPending { minimum: 3 });
    let (_, blank) = tokenize_line("", &Language::Yaml, pending);
    assert_eq!(blank, pending);
    let (_, fixed) = tokenize_line("    text", &Language::Yaml, blank);
    assert_eq!(fixed, LineState::YamlBlock { indent: 4 });
}

#[test]
fn yaml_deep_indent_is_not_truncated() {
    let (_, state) = tokenize_line("text: |", &Language::Yaml, LineState::Code);
    let line = format!("{}é", " ".repeat(65_536));
    let (_, state) = tokenize_line(&line, &Language::Yaml, state);
    assert_eq!(state, LineState::YamlBlockWide { indent: 65_536 });
    let (tokens, state) = tokenize_line(&line, &Language::Yaml, state);
    valid_ranges(&line, &tokens);
    assert_eq!(state, LineState::YamlBlockWide { indent: 65_536 });
    assert_eq!(tokens[1].kind, TokenKind::String);
}

#[test]
fn rhai_multiline_interpolation_keeps_nested_comments_and_expressions() {
    let (_, state) = tokenize_line("let s = `value ${ /*", &Language::Rhai, LineState::Code);
    assert!(matches!(
        state,
        LineState::RhaiTemplate {
            depth: 1,
            comment_depth: 1,
            ..
        }
    ));
    let (tokens, state) = tokenize_line("nested /* } */ comment */ 1", &Language::Rhai, state);
    assert_eq!(tokens[0].kind, TokenKind::Comment);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Number));
    let (tokens, state) = tokenize_line("}`; let x = 2;", &Language::Rhai, state);
    assert_eq!(state, LineState::Code);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
}

#[test]
fn rhai_nested_multiline_templates_return_to_the_outer_expression() {
    let (_, state) = tokenize_line(
        "let s = `outer ${ `inner ${",
        &Language::Rhai,
        LineState::Code,
    );
    let (tokens, state) = tokenize_line("{ let x = 42; x }", &Language::Rhai, state);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
    assert!(matches!(state, LineState::RhaiTemplate { depth: 1, .. }));
    let line = "} end` + 1 } done`; let x = 2;";
    let (tokens, state) = tokenize_line(line, &Language::Rhai, state);
    valid_ranges(line, &tokens);
    assert_eq!(state, LineState::Code);
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Operator));
    assert!(tokens.iter().any(|t| t.kind == TokenKind::Keyword));
}

#[test]
fn rhai_doubled_backtick_does_not_open_interpolation_as_code() {
    let line = "let s = `a `` let b`";
    let (tokens, state) = tokenize_line(line, &Language::Rhai, LineState::Code);
    assert_eq!(state, LineState::Code);
    assert_eq!(
        tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Keyword)
            .count(),
        1
    );
    assert_eq!(tokens.last().unwrap().kind, TokenKind::String);
}

#[test]
fn dockerfile_hash_inside_instruction_arguments_is_not_a_comment() {
    for line in [
        "ENV URL=https://example.test/#fragment",
        "RUN echo 'quoted#value' # shell text",
    ] {
        let (tokens, state) = tokenize_line(line, &Language::Dockerfile, LineState::Code);
        valid_ranges(line, &tokens);
        assert_eq!(state, LineState::Code);
        assert!(tokens.iter().all(|t| t.kind != TokenKind::Comment));
    }
    let (tokens, _) = tokenize_line("  # actual comment", &Language::Dockerfile, LineState::Code);
    assert_eq!(tokens.last().unwrap().kind, TokenKind::Comment);
}

#[test]
fn public_quote_states_accept_every_byte_without_splitting_utf8() {
    for quote in u8::MIN..=u8::MAX {
        for line in ["", "éx", "😀x", "é\"x", "😀'x", "\u{40000}next"] {
            for (language, state) in [
                (
                    Language::Xml,
                    LineState::XmlTag {
                        quote,
                        value: false,
                        raw: 0,
                    },
                ),
                (
                    Language::Xml,
                    LineState::XmlTag {
                        quote,
                        value: true,
                        raw: 1,
                    },
                ),
                (
                    Language::Lua,
                    LineState::LuaShort {
                        quote,
                        skip_ws: false,
                    },
                ),
                (
                    Language::Lua,
                    LineState::LuaShort {
                        quote,
                        skip_ws: true,
                    },
                ),
            ] {
                let (tokens, _) = tokenize_line(line, &language, state);
                valid_ranges(line, &tokens);
            }
            // Остальные builtin lexers также получают произвольный public Str.
            for language in Language::builtins() {
                for raw in [false, true] {
                    for triple in [false, true] {
                        let state = LineState::Str {
                            quote,
                            raw,
                            hashes: 0,
                            triple,
                        };
                        let (tokens, _) = tokenize_line(line, language, state);
                        valid_ranges(line, &tokens);
                    }
                }
            }
        }
    }
}
