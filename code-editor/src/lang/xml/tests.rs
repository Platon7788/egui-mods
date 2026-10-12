use crate::lang::state::RawElement;
use crate::lang::testutil::{lex, lex_doc, lex_from, of_kind};
use crate::lang::{Language, State};
use crate::token::TokenKind::{
    self, Attribute, Comment, Keyword, MacroCall, Operator, Punctuation, String, TypeName,
};

fn xml(line: &str) -> Vec<(TokenKind, &str)> {
    lex(&Language::Xml, line)
}

fn state_after(line: &str, state: State) -> State {
    lex_from(&Language::Xml, line, state).1
}

#[test]
fn tag_with_attributes() {
    let toks = xml(r#"<div class="main">"#);
    assert_eq!(of_kind(&toks, Keyword), ["div"]);
    assert_eq!(of_kind(&toks, TypeName), ["class"]);
    assert_eq!(of_kind(&toks, String), [r#""main""#]);
    assert_eq!(of_kind(&toks, Operator), ["="]);
    assert_eq!(of_kind(&toks, Punctuation), ["<", ">"]);
}

#[test]
fn self_closing_and_closing_tags() {
    let toks = xml("<br/>");
    assert_eq!(of_kind(&toks, Keyword), ["br"]);
    assert_eq!(of_kind(&toks, Punctuation), ["<", "/>"]);
    let toks = xml("</div>");
    assert_eq!(of_kind(&toks, Punctuation), ["</", ">"]);
    assert_eq!(of_kind(&toks, Keyword), ["div"]);
}

#[test]
fn comments() {
    assert_eq!(
        xml("<!-- full comment -->"),
        [(Comment, "<!-- full comment -->")]
    );
    assert_eq!(
        state_after("<!-- start", State::Code),
        State::BlockComment(1)
    );
    let (toks, done) = lex_from(&Language::Xml, "end --> text", State::BlockComment(1));
    assert_eq!(done, State::Code);
    assert_eq!(toks[0], (Comment, "end -->"));
}

#[test]
fn entities_and_mixed_content() {
    assert_eq!(xml("&amp;"), [(MacroCall, "&amp;")]);
    let toks = xml("Hello &amp; <b>world</b>");
    assert_eq!(of_kind(&toks, MacroCall), ["&amp;"]);
    assert_eq!(of_kind(&toks, Keyword), ["b", "b"]);
    assert!(of_kind(&toks, TokenKind::Identifier).is_empty());
}

#[test]
fn cdata() {
    assert_eq!(
        xml("<![CDATA[some data]]>"),
        [(String, "<![CDATA[some data]]>")]
    );
    assert!(xml("你好<![CDATA[x]]>").contains(&(String, "<![CDATA[x]]>")));
    let _ = xml("<![CDA");
    let _ = xml("<![CDATA");
    assert_eq!(state_after("<![CDATA[open", State::Code), State::XmlCdata);
}

#[test]
fn processing_instruction_single_line() {
    assert_eq!(xml(r#"<?xml version="1.0"?>"#)[0].0, Attribute);
    assert_eq!(
        state_after(r#"<?xml version="1.0"?>"#, State::Code),
        State::Code
    );
}

#[test]
fn processing_instruction_carries_across_lines() {
    // Раньше результат scan_until игнорировался: вторая строка PI теряла цвет.
    let lines = lex_doc(
        &Language::Xml,
        "<?xml-stylesheet\n  href=\"a.css\"\n?><root/>",
    );
    assert_eq!(lines[0], [(Attribute, "<?xml-stylesheet")]);
    assert_eq!(lines[1], [(Attribute, "  href=\"a.css\"")][..]);
    assert_eq!(lines[2][0], (Attribute, "?>"));
    assert_eq!(of_kind(&lines[2], Keyword), ["root"]);
    assert_eq!(state_after("<?php", State::Code), State::XmlPi);
}

#[test]
fn doctype_with_internal_subset_carries_across_lines() {
    let doc = "<!DOCTYPE note [\n  <!ENTITY a \"b\">\n  <!ELEMENT c (d)>\n]>\n<note/>";
    let lines = lex_doc(&Language::Xml, doc);
    assert_eq!(lines[0], [(Attribute, "<!DOCTYPE note [")]);
    assert_eq!(lines[1], [(Attribute, "  <!ENTITY a \"b\">")][..]);
    assert_eq!(lines[2], [(Attribute, "  <!ELEMENT c (d)>")][..]);
    assert_eq!(lines[3], [(Attribute, "]>")]);
    assert_eq!(of_kind(&lines[4], Keyword), ["note"]);
    assert_eq!(
        state_after("<!DOCTYPE note [", State::Code),
        State::XmlDoctype { depth: 1 }
    );
    assert_eq!(state_after("<!DOCTYPE html>", State::Code), State::Code);
}

#[test]
fn truncated_markup_does_not_panic() {
    for line in [
        "<div class=\"unclosed",
        "<!-- unclosed comment",
        "<",
        "</",
        "<!",
        "<?",
        "&",
    ] {
        let _ = xml(line);
    }
}

#[test]
fn script_and_style_open_raw_text() {
    let (toks, state) = lex_from(&Language::Xml, "<script>", State::Code);
    assert_eq!(state, State::XmlRaw { style: false });
    assert_eq!(of_kind(&toks, Keyword), ["script"]);
    assert_eq!(
        state_after("<style>", State::Code),
        State::XmlRaw { style: true }
    );
    assert_eq!(
        state_after(r#"<script type="text/javascript">"#, State::Code),
        State::XmlRaw { style: false }
    );
    assert_eq!(state_after("<script/>", State::Code), State::Code);
}

#[test]
fn raw_body_is_one_string_until_the_matching_close() {
    let entry = State::XmlRaw { style: false };
    let (toks, state) = lex_from(&Language::Xml, "  if (a < b) return;", entry);
    assert_eq!(state, entry);
    assert_eq!(toks, [(String, "  if (a < b) return;")]);
    let (toks, state) = lex_from(&Language::Xml, "var x = 1;</script>", entry);
    assert_eq!(state, State::Code);
    assert_eq!(toks[0], (String, "var x = 1;"));
    assert_eq!(of_kind(&toks, Punctuation), ["</", ">"]);
    assert_eq!(of_kind(&toks, Keyword), ["script"]);
    assert_eq!(
        state_after(
            "body { color: red; }</STYLE>",
            State::XmlRaw { style: true }
        ),
        State::Code
    );
    let style = State::XmlRaw { style: true };
    assert_eq!(state_after("a < b </script> c", style), style);
    let (toks, state) = lex_from(&Language::Xml, "<script>a<b;</script>", State::Code);
    assert_eq!(state, State::Code);
    assert!(toks.contains(&(String, "a<b;")));
}

#[test]
fn unquoted_attribute_values_are_strings() {
    let toks = xml("<input type=text>");
    assert_eq!(of_kind(&toks, TypeName), ["type"]);
    assert_eq!(of_kind(&toks, String), ["text"]);
    assert_eq!(of_kind(&xml("<input type = text >"), String), ["text"]);
    let toks = xml("<input type=text/>");
    assert_eq!(of_kind(&toks, String), ["text"]);
    assert_eq!(of_kind(&toks, Punctuation), ["<", "/>"]);
}

#[test]
fn entities_inside_quoted_values() {
    let toks = xml(r#"<a href="a&amp;b">"#);
    assert_eq!(of_kind(&toks, MacroCall), ["&amp;"]);
    assert_eq!(of_kind(&xml(r#"<a href="ab">"#), String), [r#""ab""#]);
}

#[test]
fn multiline_tag_and_quoted_value_keep_attribute_colours() {
    let (_, state) = lex_from(&Language::Xml, "<node", State::Code);
    assert_eq!(
        state,
        State::XmlTag {
            quote: 0,
            value: false,
            raw: RawElement::None
        }
    );
    let (toks, state) = lex_from(&Language::Xml, " key=\"é >", state);
    assert_eq!(of_kind(&toks, TypeName), ["key"]);
    assert!(matches!(state, State::XmlTag { quote: b'"', .. }));
    let (toks, state) = lex_from(&Language::Xml, "&amp; end\">text <child/>", state);
    assert_eq!(state, State::Code);
    assert_eq!(toks[0].0, MacroCall);
    assert_eq!(of_kind(&toks, Keyword), ["child"]);
}

#[test]
fn html_multiline_script_tag_enters_raw_body_only_after_the_closing_angle() {
    let (_, state) = lex_from(&Language::Xml, "<script", State::Code);
    assert!(matches!(
        state,
        State::XmlTag {
            raw: RawElement::Script,
            ..
        }
    ));
    let (_, state) = lex_from(&Language::Xml, "type=", state);
    assert!(matches!(state, State::XmlTag { value: true, .. }));
    let (_, state) = lex_from(&Language::Xml, "\"text/javascript\">", state);
    assert_eq!(state, State::XmlRaw { style: false });
    let (toks, state) = lex_from(&Language::Xml, "if (a < b) {}", state);
    assert_eq!(toks[0].0, String);
    let (_, state) = lex_from(&Language::Xml, "</script>", state);
    assert_eq!(state, State::Code);
}

#[test]
fn raw_close_requires_the_exact_tag_name() {
    let state = State::XmlRaw { style: false };
    let (toks, next) = lex_from(&Language::Xml, "text </script-other> more", state);
    assert_eq!(next, state);
    assert_eq!(toks.len(), 1);
    let (_, state) = lex_from(&Language::Xml, "</script", state);
    assert!(matches!(state, State::XmlTag { .. }));
    assert_eq!(state_after(">", state), State::Code);
}

#[test]
fn cdata_preserves_multiline_text_and_resumes_markup() {
    let lines = lex_doc(
        &Language::Xml,
        "<root><![CDATA[\n\n<a>&amp;é</a>\npartial ]] delimiter\nend ]]><b key=\"value\"/>",
    );
    for line in &lines[1..4] {
        assert!(line.iter().all(|t| t.0 == String));
    }
    assert_eq!(lines[4][0], (String, "end ]]>"));
    assert_eq!(of_kind(&lines[4], Keyword), ["b"]);
}

#[test]
fn invalid_public_quote_states_are_ignored() {
    for quote in [0xC3, b'`', 1] {
        let state = State::XmlTag {
            quote,
            value: false,
            raw: RawElement::None,
        };
        let (toks, _) = lex_from(&Language::Xml, "é attr=1 >", state);
        assert!(!toks.is_empty());
    }
}
