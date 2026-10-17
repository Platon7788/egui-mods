//! Константы `icons::ICON_*` из `assets/MaterialSymbolsRounded.codepoints`
//! (строки `имя кодовая_точка`, шестнадцатеричная). Генерация при сборке —
//! константы не расходятся с файлом шрифта и таблицей, которые лежат рядом.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let src = "assets/MaterialSymbolsRounded.codepoints";
    println!("cargo:rerun-if-changed={src}");
    let table = std::fs::read_to_string(src).expect("таблица кодов Material Symbols");
    let mut seen = HashSet::new();
    let mut out = String::new();
    for line in table.lines() {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(code), None) = (parts.next(), parts.next(), parts.next()) else {
            assert!(line.trim().is_empty(), "строка таблицы: {line:?}");
            continue;
        };
        let cp = u32::from_str_radix(code, 16).expect("шестнадцатеричная кодовая точка");
        assert!(
            char::from_u32(cp).is_some(),
            "кодовая точка {code} для {name}"
        );
        assert!(
            name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "имя {name:?}"
        );
        let name = name.to_ascii_uppercase();
        if seen.insert(name.clone()) {
            writeln!(
                out,
                "pub const ICON_{name}: crate::Icon = crate::Icon::new(\"\\u{{{code}}}\");"
            )
            .unwrap();
        }
    }
    let path = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icons.rs");
    std::fs::write(path, out).unwrap();
}
