//! Сериализация закладок (возможность `serde`).
//!
//! [`Bookmarks`] живёт в `egui-mods-core` и сам `serde` не реализует,
//! поэтому здесь — модуль для `#[serde(with = "egui_hex::serde_bookmarks")]`
//! и плоская запись [`BookmarkRecord`]:
//!
//! ```ignore
//! #[derive(serde::Serialize, serde::Deserialize)]
//! struct Project {
//!     #[serde(with = "egui_hex::serde_bookmarks")]
//!     bookmarks: egui_hex::Bookmarks,
//!     patches: egui_hex::Patches,
//!     config: egui_hex::HexConfig,
//! }
//! ```

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use smol_str::SmolStr;

use egui_mods_core::bookmarks::Bookmarks;

/// Одна закладка в сериализованном виде.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookmarkRecord {
    pub addr: u64,
    #[serde(default)]
    pub slot: Option<u8>,
    #[serde(default)]
    pub label: SmolStr,
}

/// Закладки → записи (по возрастанию адреса).
#[must_use]
pub fn to_records(b: &Bookmarks) -> Vec<BookmarkRecord> {
    b.iter()
        .map(|(addr, e)| BookmarkRecord {
            addr,
            slot: e.slot,
            label: e.label.clone(),
        })
        .collect()
}

/// Записи → закладки. Повтор слота переносит его на более позднюю запись
/// (как [`Bookmarks::set_slot`]).
#[must_use]
pub fn from_records(records: impl IntoIterator<Item = BookmarkRecord>) -> Bookmarks {
    let mut b = Bookmarks::new();
    for r in records {
        match r.slot {
            Some(slot) => b.set_slot(slot, r.addr, &r.label),
            None => {
                if !b.contains(r.addr) {
                    b.toggle(r.addr, &r.label);
                }
            }
        }
    }
    b
}

/// Для `#[serde(with)]`.
pub fn serialize<S: Serializer>(b: &Bookmarks, s: S) -> Result<S::Ok, S::Error> {
    to_records(b).serialize(s)
}

/// Для `#[serde(with)]`.
pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Bookmarks, D::Error> {
    Vec::<BookmarkRecord>::deserialize(d).map(from_records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Project {
        #[serde(with = "crate::serde_bookmarks")]
        bookmarks: Bookmarks,
        patches: crate::Patches,
    }

    #[test]
    fn bookmarks_and_patches_round_trip() {
        let mut b = Bookmarks::new();
        b.toggle(0x10, "a");
        b.set_slot(3, 0x20, "b");
        let mut p = crate::Patches::new();
        assert!(p.splice(5, &[0, 0], &[1, 2]));
        assert!(p.set(100, 7, 8));
        let s = serde_json::to_string(&Project {
            bookmarks: b.clone(),
            patches: p.clone(),
        })
        .unwrap();
        let back: Project = serde_json::from_str(&s).unwrap();
        assert_eq!(to_records(&back.bookmarks), to_records(&b));
        assert_eq!(back.bookmarks.slot(3), Some(0x20));
        assert_eq!(back.patches.runs(), p.runs());
        assert_eq!(back.patches.original(100), Some(7));
        // Битые данные — ошибка, а не паника.
        let bad = r#"{"bookmarks":[],"patches":{"runs":[{"offset":0,"orig":[1],"new":[1,2]}]}}"#;
        assert!(serde_json::from_str::<Project>(bad).is_err());
    }
}
