//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
#[cfg(test)]
mod tests;
mod tokenize;


pub struct IniLang;

builtin_syntax!(IniLang, "INI", indent = [], tokenize::tokenize);

