//! Нормализация определений и точная маска поиска — только в range-worker.
//! Неизменные chunks строк переживают отмену append-only обновления; raw
//! определения удерживаются лишь до окончания нормализации текущей ревизии.

use prof_core::LocationSnapshot;
use std::sync::Arc;

pub(crate) const MAX_QUERY_BYTES: usize = 65_536;
const CHUNK: usize = 256;
const CHECK_BYTES: usize = 1024;

#[derive(Debug)]
pub(crate) struct Request {
    pub source: u64,
    pub revision: (u64, u64),
    pub locations: Option<LocationSnapshot>,
    pub query: Arc<str>,
}
#[derive(Debug)]
pub(crate) struct Result {
    pub source: u64,
    pub revision: (u64, u64),
    pub query: String,
    pub mask: Arc<Vec<bool>>,
}

#[derive(Debug, Default)]
struct Partial {
    value: String,
    phase: u8,
    offset: usize,
}

/// Единственный владелец нормализованного индекса — фоновый поток.
/// UI получает только маску; старые большие строковые chunks не Drop на UI.
#[derive(Debug, Default)]
pub(crate) struct Scratch {
    source: Option<u64>,
    revision: Option<(u64, u64)>,
    raw: Option<LocationSnapshot>,
    chunks: Vec<Vec<String>>,
    tail: Vec<String>,
    partial: Partial,
    len: usize,
    expected: usize,
}

impl Scratch {
    fn install(&mut self, request: &Request) -> std::result::Result<(), String> {
        if let Some(raw) = &request.locations {
            if raw.revision() != request.revision {
                return Err("definitions revision does not match snapshot".to_owned());
            }
            let same_prefix = self.source == Some(request.source)
                && self.revision.is_some_and(|old| raw.can_extend_from(old));
            if !same_prefix {
                // Все потенциально большие освобождения здесь на worker.
                *self = Self::default();
            }
            self.source = Some(request.source);
            self.revision = Some(request.revision);
            self.expected = raw.locations().len();
            self.raw = Some(raw.clone());
        }
        if self.source != Some(request.source) || self.revision != Some(request.revision) {
            return Err("normalized definitions are unavailable for this request".to_owned());
        }
        Ok(())
    }

    fn normalize(&mut self, current: &dyn Fn() -> bool) -> std::result::Result<(), String> {
        let Some(raw) = self.raw.as_ref() else {
            return if self.len == self.expected {
                Ok(())
            } else {
                Err("incomplete normalization needs definitions snapshot".to_owned())
            };
        };
        while self.len < raw.locations().len() {
            let location = &raw.locations()[self.len];
            while self.partial.phase < 2 {
                if !current() {
                    return Err("request superseded".to_owned());
                }
                let input = if self.partial.phase == 0 {
                    location.name.as_ref()
                } else {
                    location.category.as_ref()
                };
                let begin = self.partial.offset;
                for ch in input[begin..].chars() {
                    self.partial.value.extend(ch.to_lowercase());
                    self.partial.offset += ch.len_utf8();
                    if self.partial.offset - begin >= CHECK_BYTES {
                        break;
                    }
                }
                if self.partial.offset == input.len() {
                    self.partial.phase += 1;
                    self.partial.offset = 0;
                    if self.partial.phase == 1 && !location.category.is_empty() {
                        self.partial.value.push('\u{1}');
                    }
                }
            }
            self.tail.push(std::mem::take(&mut self.partial.value));
            self.partial = Partial::default();
            self.len += 1;
            if self.tail.len() == CHUNK {
                self.chunks.push(std::mem::take(&mut self.tail));
            }
        }
        // Accepted normalized index не сохраняет ни raw Strings, ни Capture.
        self.raw = None;
        Ok(())
    }

    pub(crate) fn run(
        &mut self,
        request: &Request,
        current: &dyn Fn() -> bool,
    ) -> std::result::Result<Result, String> {
        if request.query.len() > MAX_QUERY_BYTES {
            return Err(format!(
                "search query exceeds {MAX_QUERY_BYTES} UTF-8 bytes"
            ));
        }
        let mut query = String::new();
        let mut checked = 0;
        for ch in request.query.trim().chars() {
            query.extend(ch.to_lowercase());
            if query.len() > MAX_QUERY_BYTES {
                return Err(format!(
                    "normalized search query exceeds {MAX_QUERY_BYTES} UTF-8 bytes"
                ));
            }
            checked += ch.len_utf8();
            if checked >= CHECK_BYTES {
                checked = 0;
                if !current() {
                    return Err("request superseded".to_owned());
                }
            }
        }
        if query.is_empty() {
            // Явное очищение отменяет raw pin, оставляя уже готовый prefix.
            self.raw = None;
            return Ok(Result {
                source: request.source,
                revision: request.revision,
                query: String::new(),
                mask: Arc::new(Vec::new()),
            });
        }
        self.install(request)?;
        self.normalize(current)?;
        let prefix = prefix(query.as_bytes(), current)?;
        let mut mask = Vec::with_capacity(self.len);
        for value in self
            .chunks
            .iter()
            .flat_map(|chunk| chunk.iter())
            .chain(self.tail.iter())
        {
            if !current() {
                return Err("request superseded".to_owned());
            }
            mask.push(contains_cooperative(value, &query, &prefix, current)?);
        }
        Ok(Result {
            source: request.source,
            revision: request.revision,
            query,
            mask: Arc::new(mask),
        })
    }
}

/// Короткие обычные запросы используют SIMD str::contains в окнах с
/// перекрытием: точные совпадения через границу окна не теряются.
/// Длинный needle переключается на KMP без квадратичного overlap.
fn contains_cooperative(
    hay: &str,
    needle: &str,
    prefix: &[usize],
    current: &dyn Fn() -> bool,
) -> std::result::Result<bool, String> {
    if needle.len() > CHECK_BYTES {
        return contains(hay.as_bytes(), needle.as_bytes(), prefix, current);
    }
    if needle.is_empty() {
        return Ok(true);
    }
    let mut offset: usize = 0;
    while offset < hay.len() {
        if !current() {
            return Err("request superseded".to_owned());
        }
        let mut begin = offset.saturating_sub(needle.len() - 1);
        while !hay.is_char_boundary(begin) {
            begin -= 1;
        }
        let mut end = (offset + 4096).min(hay.len());
        while !hay.is_char_boundary(end) {
            end += 1;
        }
        if hay[begin..end].contains(needle) {
            return Ok(true);
        }
        offset = end;
    }
    Ok(false)
}

fn prefix(needle: &[u8], current: &dyn Fn() -> bool) -> std::result::Result<Vec<usize>, String> {
    let mut result = vec![0; needle.len()];
    let mut matched = 0;
    let mut fallback = 0_usize;
    for i in 1..needle.len() {
        if i.is_multiple_of(CHECK_BYTES) && !current() {
            return Err("request superseded".to_owned());
        }
        while matched > 0 && needle[i] != needle[matched] {
            matched = result[matched - 1];
            fallback += 1;
            if fallback.is_multiple_of(CHECK_BYTES) && !current() {
                return Err("request superseded".to_owned());
            }
        }
        if needle[i] == needle[matched] {
            matched += 1;
        }
        result[i] = matched;
    }
    Ok(result)
}

/// KMP по UTF-8 байтам эквивалентен str::contains, включая пересечения
/// Unicode границ. Контроль отмены не зависит от длины одного hay/needle.
fn contains(
    hay: &[u8],
    needle: &[u8],
    prefix: &[usize],
    current: &dyn Fn() -> bool,
) -> std::result::Result<bool, String> {
    if needle.is_empty() {
        return Ok(true);
    }
    let mut matched = 0;
    let mut fallback = 0_usize;
    for (i, &byte) in hay.iter().enumerate() {
        if i.is_multiple_of(CHECK_BYTES) && !current() {
            return Err("request superseded".to_owned());
        }
        while matched > 0 && byte != needle[matched] {
            matched = prefix[matched - 1];
            fallback += 1;
            if fallback.is_multiple_of(CHECK_BYTES) && !current() {
                return Err("request superseded".to_owned());
            }
        }
        if byte == needle[matched] {
            matched += 1;
        }
        if matched == needle.len() {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prof_core::{Capture, Location, format::BlockWriter};
    fn define(cap: &mut Capture, id: u32, name: &str, category: &str) {
        let mut writer = BlockWriter::new();
        writer.begin(Vec::new(), 0, 0, 0);
        let mut location = Location::new("", "", 0, "");
        location.name = name.to_owned().into();
        location.category = category.to_owned().into();
        writer.def_callsite(prof_core::LocationId::from_raw(id), &location);
        cap.ingest_block(&writer.finish());
    }
    #[test]
    fn streaming_contains_matches_exact_reference_and_cancels_hostile_hay() {
        for hay in ["", "ababababac", "İж🙂 абв\u{1}cpu", "αααβ"] {
            for needle in ["", "abac", "ж🙂", "\u{1}", "αβ", "missing"] {
                let p = prefix(needle.as_bytes(), &|| true).unwrap();
                assert_eq!(
                    contains(hay.as_bytes(), needle.as_bytes(), &p, &|| true).unwrap(),
                    hay.contains(needle)
                );
                assert_eq!(
                    contains_cooperative(hay, needle, &p, &|| true).unwrap(),
                    hay.contains(needle)
                );
            }
        }
        let calls = std::cell::Cell::new(0);
        let p = prefix(b"absent", &|| true).unwrap();
        let result = contains(&vec![b'a'; 1_000_000], b"absent", &p, &|| {
            calls.set(calls.get() + 1);
            calls.get() < 3
        });
        assert!(result.is_err());
        assert_eq!(calls.get(), 3);
    }
    #[test]
    fn clear_during_partial_normalization_requires_raw_before_same_revision_search() {
        let mut cap = Capture::new();
        for id in 1..=300 {
            define(&mut cap, id, &format!("Node {id}"), "CPU");
        }
        let mut scratch = Scratch::default();
        let request = Request {
            source: 1,
            revision: cap.locations_revision(),
            locations: Some(cap.locations_snapshot()),
            query: Arc::from("node"),
        };
        let checks = std::cell::Cell::new(0);
        assert!(
            scratch
                .run(&request, &|| {
                    checks.set(checks.get() + 1);
                    checks.get() < 550
                })
                .is_err()
        );
        assert!(scratch.len > 0 && scratch.len < 300);
        let cleared = Request {
            source: 1,
            revision: cap.locations_revision(),
            locations: None,
            query: Arc::from(""),
        };
        let empty = scratch.run(&cleared, &|| true).unwrap();
        assert!(empty.mask.is_empty());
        assert!(scratch.raw.is_none());
        let missing_raw = Request {
            query: Arc::from("node"),
            ..cleared
        };
        assert!(
            scratch
                .run(&missing_raw, &|| true)
                .unwrap_err()
                .contains("needs definitions")
        );
        let accepted = scratch.run(&request, &|| true).unwrap();
        assert_eq!(accepted.mask.len(), 300);
        assert!(accepted.mask.iter().all(|&value| value));
    }

    #[test]
    fn refusal_happens_before_normalization_and_unicode_expansion_is_explicit() {
        let mut cap = Capture::new();
        define(&mut cap, 1, "node", "CPU");
        let mut scratch = Scratch::default();
        let raw = Request {
            source: 1,
            revision: cap.locations_revision(),
            locations: Some(cap.locations_snapshot()),
            query: Arc::from("x".repeat(MAX_QUERY_BYTES + 1)),
        };
        assert!(
            scratch
                .run(&raw, &|| panic!("refusal must not start normalization"))
                .unwrap_err()
                .contains("exceeds")
        );
        assert_eq!(scratch.len, 0);
        let expanding = Request {
            query: Arc::from("İ".repeat(MAX_QUERY_BYTES / 2)),
            ..raw
        };
        assert!(
            scratch
                .run(&expanding, &|| true)
                .unwrap_err()
                .contains("normalized search query exceeds")
        );
        assert_eq!(
            scratch.len, 0,
            "expanded refusal precedes metadata preparation"
        );
        let whitespace = Request {
            query: Arc::from("   "),
            ..expanding
        };
        assert!(scratch.run(&whitespace, &|| true).unwrap().mask.is_empty());
        assert_eq!(scratch.len, 0);
        assert!(scratch.raw.is_none());
    }

    #[test]
    fn cancelled_append_normalization_keeps_prefix_and_replacement_discards_it() {
        let mut cap = Capture::new();
        for id in 1..=300 {
            define(&mut cap, id, &format!("Node {id}"), "CPU");
        }
        let mut scratch = Scratch::default();
        let first = Request {
            source: 1,
            revision: cap.locations_revision(),
            locations: Some(cap.locations_snapshot()),
            query: Arc::from("node"),
        };
        let calls = std::cell::Cell::new(0);
        assert!(
            scratch
                .run(&first, &|| {
                    calls.set(calls.get() + 1);
                    calls.get() < 550
                })
                .is_err()
        );
        assert!(scratch.len > 0 && scratch.len < 300);
        let preserved = scratch.chunks[0][0].as_ptr();
        let mut branch = cap.clone();
        define(&mut cap, 301, "last", "CPU");
        let next = Request {
            source: 1,
            revision: cap.locations_revision(),
            locations: Some(cap.locations_snapshot()),
            query: Arc::from("last"),
        };
        let result = scratch.run(&next, &|| true).unwrap();
        assert_eq!(preserved, scratch.chunks[0][0].as_ptr());
        assert_eq!(result.mask.iter().filter(|&&v| v).count(), 1);
        assert!(result.mask[300]);
        assert!(scratch.raw.is_none());
        define(&mut branch, 301, "fresh", "CPU");
        assert_eq!(
            branch.locations_revision(),
            cap.locations_revision(),
            "две независимые clone-ветки имеют одинаковый lineage revision"
        );
        let source = Request {
            source: 2,
            locations: Some(branch.locations_snapshot()),
            ..next
        };
        let result = scratch.run(&source, &|| true).unwrap();
        assert_eq!(
            result.mask.iter().filter(|&&value| value).count(),
            0,
            "source epoch не допускает чужой prefix"
        );
        assert_eq!(result.source, 2);
    }
}
