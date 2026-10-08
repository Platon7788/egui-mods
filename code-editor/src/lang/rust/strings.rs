//! Языковая модель, перенесённая из Dear-imgui-custom-mod (MIT).
//! Происхождение и границы переноса: docs/IMPLEMENTATION.md.
use crate::lang::LineState;

#[inline]
pub(super) fn str_carry(raw: bool, hashes: u8) -> LineState {
    LineState::Str {
        quote: b'"',
        raw,
        hashes,
        triple: false,
    }
}

pub(super) fn scan_str_body(i: &mut usize, bytes: &[u8]) -> bool {
    let (end, closed) = crate::lang::scan_dq_string_body(bytes, *i);
    *i = end;
    closed
}

pub(super) fn scan_raw_str_body(i: &mut usize, bytes: &[u8], hashes: usize) -> bool {
    let (end, closed) = crate::lang::scan_raw_string_body(bytes, *i, hashes);
    *i = end;
    closed
}
