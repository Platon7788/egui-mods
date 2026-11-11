//! Замер пропускной способности встроенных лексеров, МБ/с по языкам.
//!
//! Не входит в обязательный gate (`#[ignore]`), запуск:
//! `cargo test -p code-editor --release --test lexer_throughput -- --ignored --nocapture`
//!
//! Корпус каждого языка — типичные строки, повторённые до `TARGET_BYTES`;
//! отдельный проход — враждебные строки (длинные повторы разделителей).
//! Состояние переносится между строками, как это делает редактор.

use code_editor::{Language, LineState, lang::tokenize_line};
use std::{hint::black_box, time::Instant};

const TARGET_BYTES: usize = 8 << 20;
const ROUNDS: usize = 3;

fn corpus(language: &Language) -> &'static str {
    match language {
        Language::Rust => {
            "use std::collections::HashMap;\n\
             /// Doc comment with `code`.\n\
             #[derive(Debug, Clone)]\n\
             pub struct Point<'a> { x: f64, y: f64, name: &'a str }\n\
             impl<'a> Point<'a> {\n\
             \x20   pub fn new(x: f64, y: f64) -> Self { Self { x, y, name: \"p\\n\" } }\n\
             \x20   /* block /* nested */ comment */\n\
             \x20   fn len(&self) -> f64 { (self.x * self.x + self.y * self.y).sqrt() } // tail\n\
             \x20   let v: Vec<u8> = vec![0x1F, 0b1010, 1_000, 3.14e-2]; println!(\"{}\", r#\"raw\"#);\n\
             }\n"
        }
        Language::C => {
            "#include <stdio.h>\n#define MAX(a, b) ((a) > (b) ? (a) : (b)) \\\n  /* m */\n\
             // comment\nstatic int __fastcall f(_QWORD *a1, unsigned int n) {\n\
             \x20 char c = 'x'; const char *s = \"a\\n\";\n  if (n > 0x10) goto out;\n\
             \x20 a1[0] = g(n) << 2; /* block */\nout:\n  return 1.5e3 > n ? 0 : -1;\n}\n"
        }
        Language::Lua => {
            "-- comment\nlocal t = { a = 1, b = \"two\", [3] = 0xFF }\n\
             function f(x, ...) if x ~= nil and #t > 0 then return x .. 'ok' end end\n\
             --[[ long\ncomment ]] local s = [==[ long\nstring ]==]\n\
             for i = 1, 10 do print(i // 2, i << 1) end\n"
        }
        Language::Toml => {
            "# comment\n[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\
             [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n\
             a.b.c = 1_000\nwhen = 2024-01-01T07:32:00Z\nflag = true\n\
             text = \"\"\"\nmultiline\n\"\"\"\n"
        }
        Language::Ron => {
            "GameConfig(\n    width: 1920, // pixels\n    title: \"Hi\",\n\
             \x20   ratio: -1.5e3, items: [Some(1), None], c: 'x',\n    /* block */\n\
             \x20   raw: r#\"C:\\x\"#, flag: true,\n)\n"
        }
        Language::Rhai => {
            "// comment\nlet x = 42; const y = \"str\";\n\
             fn add(a, b) { return a + b * 2; }\n\
             let s = `template ${x + 1} end`;\n\
             /* block */ if x >= 10 && y != () { print(x); } else { x += 1; }\n"
        }
        Language::Json => {
            "{\n  \"name\": \"demo\", // comment\n  \"list\": [1, 2.5, -3e4, true, null],\n\
             \x20 /* block */ \"nested\": { 'k': 'v', key: 0x1F }\n}\n"
        }
        Language::Yaml => {
            "# comment\nkey: value\nlist:\n  - one\n  - \"two\"\n  - 3.14\n\
             map: {a: 1, b: [x, y]}\nblock: |\n  literal text\n  more text\n\
             anchor: &a true\nref: *a\n---\n"
        }
        Language::Xml => {
            "<?xml version=\"1.0\"?>\n<!-- comment -->\n<root attr=\"v\" id='1'>\n\
             \x20 <item name=\"a &amp; b\">text &lt; more</item>\n  <br/>\n\
             \x20 <![CDATA[ raw ]]>\n  <script>var x = 1 < 2;</script>\n</root>\n"
        }
        Language::Asm => {
            "; comment\nsection .text\nglobal _start\n_start:\n\
             \x20   mov rax, 0x3C\n    xor rdi, rdi ; exit code\n    lea rbx, [rsp+8]\n\
             \x20   call printf\n    db 'hello', 10, 0\n    syscall\n"
        }
        Language::Hex => {
            "00 41 42 43 FF 7E 80 20 // header\nDE AD BE EF 01 02 03 04\n\
             48 65 6C 6C 6F 20 57 6F 72 6C 64 21 0A 00 FF FF\n"
        }
        Language::Sql => {
            "-- comment\nSELECT id, name, COUNT(*) AS n FROM users u\n\
             LEFT JOIN orders o ON o.user_id = u.id\n\
             WHERE u.age >= 18 AND u.name LIKE 'it''s%' /* inline */\n\
             group by id order by n desc limit 10;\n\
             insert into t (a, b) values (1, 'x'), (2, \"y\");\n"
        }
        Language::Diff => {
            "diff --git a/x b/x\nindex e69de29..0000000 100644\n--- a/x\n+++ b/x\n\
             @@ -1,4 +1,6 @@ fn main()\n context line\n-removed line\n+added line\n"
        }
        Language::Ini => {
            "; comment\n[section]\nkey = value\nname: \"quoted\\n\" ; tail\n\
             path = C:\\dir\\ \\\n  continued\nenabled = true\nnum = 42\nvar = ${HOME}/bin\n"
        }
        Language::Dockerfile => {
            "# syntax=docker/dockerfile:1\nFROM rust:1.90 AS builder\nENV PATH=$HOME/bin\n\
             COPY --from=builder /app /app\nRUN apt-get update \\\n  && apt-get install -y curl\n\
             CMD [\"echo\", \"hi\"]\n"
        }
        Language::Markdown => {
            "# Heading\n\nSome *emphasis*, **strong**, `code`, a [link](http://x.y) and <b>.\n\
             - item one\n1. numbered\n> quote\n```rust\nfn main() {}\n```\n\
             | a | b |\n|---|---|\n| 1 | 2 |\n"
        }
        _ => "plain text line\nanother line of plain text\n",
    }
}

fn hostile(language: &Language) -> String {
    let unit = match language {
        Language::Xml => "<a b=\"&",
        Language::Markdown => "*_`[<!",
        Language::Rust | Language::Ron | Language::Rhai => "/*\"'#r#\"",
        Language::Lua => "--[==[ ]==] [=[",
        Language::Toml | Language::Json => "[\"'\\\"",
        _ => "\"'`/*-- ",
    };
    unit.repeat(50_000 / unit.len())
}

fn run(language: &Language, text: &str) -> f64 {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut best = f64::MAX;
    for _ in 0..ROUNDS {
        let start = Instant::now();
        let mut state = LineState::Code;
        let mut tokens = 0usize;
        for line in &lines {
            let (t, next) = tokenize_line(line, language, state);
            tokens += black_box(t.len());
            state = next;
        }
        black_box((tokens, state));
        best = best.min(start.elapsed().as_secs_f64());
    }
    text.len() as f64 / (1 << 20) as f64 / best
}

#[test]
#[ignore = "замер: запускать вручную в release"]
fn throughput_per_language() {
    println!("{:<12} {:>10} {:>10}", "language", "MB/s", "hostile");
    for language in Language::builtins() {
        let sample = corpus(language);
        let text = sample.repeat(TARGET_BYTES / sample.len());
        let normal = run(language, &text);
        let bad = hostile(language);
        let hostile_speed = run(language, &bad);
        println!(
            "{:<12} {normal:>10.1} {hostile_speed:>10.1}",
            language.name()
        );
    }
}
