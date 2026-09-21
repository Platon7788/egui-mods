//! Оверлей патчей: правки поверх источника только для чтения.
//!
//! Каждый патч хранит оригинал и новое значение — диф «изменённые байты»
//! и откат к оригиналу не требуют перечитывать источник. Запись с
//! `new == orig` удаляется: байт снова «непатчен».

use std::collections::BTreeMap;

/// Непрерывный отрезок патчей — для применения потребителем.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PatchRun {
    /// Смещение в источнике.
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// Оверлей патчей по смещениям.
#[derive(Clone, Debug, Default)]
pub struct Patches {
    /// `offset → (оригинал, новое)`.
    map: BTreeMap<u64, (u8, u8)>,
    version: u64,
}

impl Patches {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Новое значение байта, если он патчен.
    #[inline]
    #[must_use]
    pub fn get(&self, offset: u64) -> Option<u8> {
        self.map.get(&offset).map(|&(_, n)| n)
    }

    /// Оригинал байта, если он патчен.
    #[inline]
    #[must_use]
    pub fn original(&self, offset: u64) -> Option<u8> {
        self.map.get(&offset).map(|&(o, _)| o)
    }

    #[inline]
    #[must_use]
    pub fn is_patched(&self, offset: u64) -> bool {
        self.map.contains_key(&offset)
    }

    /// Записать байт. `orig` — значение в источнике (для первого патча
    /// байта; для уже патченного байта сохраняется прежний оригинал).
    /// Возвращает `true`, если оверлей изменился.
    #[must_use = "результат говорит, изменился ли оверлей"]
    pub fn set(&mut self, offset: u64, orig: u8, new: u8) -> bool {
        let orig = self.original(offset).unwrap_or(orig);
        let changed = if new == orig {
            self.map.remove(&offset).is_some()
        } else {
            self.map.insert(offset, (orig, new)) != Some((orig, new))
        };
        if changed {
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    /// Откатить байт к оригиналу. Возвращает оригинал, если байт был патчен.
    #[must_use = "возвращается оригинал байта"]
    pub fn revert(&mut self, offset: u64) -> Option<u8> {
        let (o, _) = self.map.remove(&offset)?;
        self.version = self.version.wrapping_add(1);
        Some(o)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Растёт при каждом изменении — ключ кэшей.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// `(смещение, оригинал, новое)` по возрастанию смещений.
    pub fn iter(&self) -> impl Iterator<Item = (u64, u8, u8)> + '_ {
        self.map.iter().map(|(&o, &(a, b))| (o, a, b))
    }

    /// Патчи, склеенные в непрерывные отрезки.
    #[must_use]
    pub fn runs(&self) -> Vec<PatchRun> {
        let mut out: Vec<PatchRun> = Vec::new();
        for (off, _, new) in self.iter() {
            match out.last_mut() {
                Some(run) if run.offset + run.bytes.len() as u64 == off => run.bytes.push(new),
                _ => out.push(PatchRun {
                    offset: off,
                    bytes: vec![new],
                }),
            }
        }
        out
    }

    /// Наложить патчи на буфер, начинающийся со смещения `buf_offset`.
    pub fn apply_to(&self, buf: &mut [u8], buf_offset: u64) {
        if self.map.is_empty() || buf.is_empty() {
            return;
        }
        let end = buf_offset.saturating_add(buf.len() as u64);
        for (&off, &(_, new)) in self.map.range(buf_offset..end) {
            buf[(off - buf_offset) as usize] = new;
        }
    }

    /// Патчи в диапазоне смещений: `(смещение, оригинал, новое)`.
    pub fn range(&self, range: std::ops::Range<u64>) -> impl Iterator<Item = (u64, u8, u8)> + '_ {
        self.map.range(range).map(|(&o, &(a, b))| (o, a, b))
    }

    /// Есть ли патчи в диапазоне смещений.
    #[must_use]
    pub fn any_in(&self, range: std::ops::Range<u64>) -> bool {
        self.map.range(range).next().is_some()
    }

    /// Сбросить все патчи.
    pub fn clear(&mut self) {
        if !self.map.is_empty() {
            self.map.clear();
            self.version = self.version.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_revert_and_noop_removal() {
        let mut p = Patches::new();
        assert!(p.set(10, 0xAA, 0xBB));
        assert_eq!(p.get(10), Some(0xBB));
        assert_eq!(p.original(10), Some(0xAA));
        // Повторная запись того же — без изменений.
        assert!(!p.set(10, 0x00, 0xBB));
        // Оригинал сохраняется первым, orig-аргумент игнорируется.
        assert!(p.set(10, 0x00, 0xCC));
        assert_eq!(p.original(10), Some(0xAA));
        // Возврат к оригиналу — байт больше не патчен.
        assert!(p.set(10, 0x00, 0xAA));
        assert!(!p.is_patched(10));
        assert!(p.is_empty());
        assert!(p.set(3, 1, 2));
        assert_eq!(p.revert(3), Some(1));
        assert_eq!(p.revert(3), None);
    }

    #[test]
    fn runs_and_apply() {
        let mut p = Patches::new();
        for (i, b) in [(5u64, 1u8), (6, 2), (7, 3), (9, 4), (20, 5)] {
            let _ = p.set(i, 0, b);
        }
        let runs = p.runs();
        assert_eq!(runs.len(), 3);
        assert_eq!(
            runs[0],
            PatchRun {
                offset: 5,
                bytes: vec![1, 2, 3]
            }
        );
        assert_eq!(runs[1].offset, 9);
        assert_eq!(runs[2].offset, 20);
        let mut buf = [0u8; 8];
        p.apply_to(&mut buf, 4);
        assert_eq!(buf, [0, 1, 2, 3, 0, 4, 0, 0]);
        assert!(p.any_in(19..21));
        assert!(!p.any_in(10..20));
        let v = p.version();
        p.clear();
        assert!(p.version() > v);
        p.clear();
        assert_eq!(p.version(), v + 1, "пустой clear версию не двигает");
    }

    #[test]
    fn apply_at_edges_does_not_panic() {
        let mut p = Patches::new();
        let _ = p.set(u64::MAX - 1, 0, 7);
        let mut buf = [0u8; 4];
        p.apply_to(&mut buf, u64::MAX - 2);
        assert_eq!(buf, [0, 7, 0, 0]);
        p.apply_to(&mut [], 0);
    }
}
