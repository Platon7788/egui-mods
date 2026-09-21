//! Генерационные идентификаторы и slab-хранилище.
//!
//! `NodeId`/`EdgeId` — пара `(slot, generation)`: удаление освобождает слот и
//! увеличивает поколение, поэтому старый идентификатор больше *не найдёт*
//! новый объект в том же слоте. Состояние виджета (выделение, hover,
//! позиции) хранит такие id и не боится «висячих» ссылок при
//! пересборке графа потребителем.
//!
//! Раскладка индексирует массивы по `slot` — это даёт детерминизм и
//! O(1)-доступ без хэш-таблиц.

use std::fmt;

/// Идентификатор узла графа.
#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct NodeId {
    pub(crate) slot: u32,
    pub(crate) generation: u32,
}

impl NodeId {
    /// Индекс слота: плотный `0..capacity`, стабилен, пока узел жив.
    #[must_use]
    pub fn slot(self) -> u32 {
        self.slot
    }
    /// Поколение слота (для отладки/сериализации).
    #[must_use]
    pub fn generation(self) -> u32 {
        self.generation
    }
    /// Упаковка в `u64` (например, для `egui::Id::with`).
    #[must_use]
    pub fn to_u64(self) -> u64 {
        (u64::from(self.slot) << 32) | u64::from(self.generation)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "n{}", self.slot)
    }
}

/// Идентификатор ребра графа.
#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct EdgeId {
    pub(crate) slot: u32,
    pub(crate) generation: u32,
}

impl EdgeId {
    /// Индекс слота ребра.
    #[must_use]
    pub fn slot(self) -> u32 {
        self.slot
    }

    /// Поколение слота — растёт при переиспользовании слота новым ребром.
    #[must_use]
    pub fn generation(self) -> u32 {
        self.generation
    }
}

impl fmt::Display for EdgeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "e{}", self.slot)
    }
}

/// Ключ slab-а: то, что умеет собираться из `(slot, generation)`.
pub(crate) trait SlabKey: Copy {
    fn make(slot: u32, generation: u32) -> Self;
    fn parts(self) -> (u32, u32);
}

impl SlabKey for NodeId {
    fn make(slot: u32, generation: u32) -> Self {
        Self { slot, generation }
    }
    fn parts(self) -> (u32, u32) {
        (self.slot, self.generation)
    }
}

impl SlabKey for EdgeId {
    fn make(slot: u32, generation: u32) -> Self {
        Self { slot, generation }
    }
    fn parts(self) -> (u32, u32) {
        (self.slot, self.generation)
    }
}

#[derive(Clone, Debug)]
struct Entry<T> {
    generation: u32,
    value: Option<T>,
}

/// Slab с free-list и поколениями. Итерация — в порядке слотов.
#[derive(Clone, Debug)]
pub(crate) struct Slab<K, T> {
    entries: Vec<Entry<T>>,
    free: Vec<u32>,
    len: usize,
    _k: std::marker::PhantomData<K>,
}

impl<K: SlabKey, T> Default for Slab<K, T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            free: Vec::new(),
            len: 0,
            _k: std::marker::PhantomData,
        }
    }
}

impl<K: SlabKey, T> Slab<K, T> {
    pub(crate) fn insert(&mut self, value: T) -> K {
        self.len += 1;
        if let Some(slot) = self.free.pop() {
            let e = &mut self.entries[slot as usize];
            e.value = Some(value);
            return K::make(slot, e.generation);
        }
        let slot = u32::try_from(self.entries.len()).expect("slab: слишком много слотов");
        self.entries.push(Entry {
            generation: 1,
            value: Some(value),
        });
        K::make(slot, 1)
    }

    pub(crate) fn remove(&mut self, key: K) -> Option<T> {
        let (slot, generation) = key.parts();
        let e = self.entries.get_mut(slot as usize)?;
        if e.generation != generation || e.value.is_none() {
            return None;
        }
        let v = e.value.take();
        e.generation = e.generation.wrapping_add(1).max(1);
        self.free.push(slot);
        self.len -= 1;
        v
    }

    pub(crate) fn get(&self, key: K) -> Option<&T> {
        let (slot, generation) = key.parts();
        let e = self.entries.get(slot as usize)?;
        if e.generation != generation {
            return None;
        }
        e.value.as_ref()
    }

    pub(crate) fn get_mut(&mut self, key: K) -> Option<&mut T> {
        let (slot, generation) = key.parts();
        let e = self.entries.get_mut(slot as usize)?;
        if e.generation != generation {
            return None;
        }
        e.value.as_mut()
    }

    /// Значение по слоту (без проверки поколения) — для раскладки, которая
    /// индексирует массивы по slot.
    pub(crate) fn by_slot(&self, slot: u32) -> Option<&T> {
        self.entries
            .get(slot as usize)
            .and_then(|e| e.value.as_ref())
    }

    /// Ключ живого слота.
    pub(crate) fn key_of_slot(&self, slot: u32) -> Option<K> {
        let e = self.entries.get(slot as usize)?;
        e.value.as_ref().map(|_| K::make(slot, e.generation))
    }

    pub(crate) fn contains(&self, key: K) -> bool {
        self.get(key).is_some()
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// Число слотов (живых и свободных) — размер массивов «по slot».
    pub(crate) fn capacity_slots(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn clear(&mut self) {
        // Поколения слотов растут, чтобы старые id остались невалидными.
        for e in &mut self.entries {
            if e.value.take().is_some() {
                e.generation = e.generation.wrapping_add(1).max(1);
            }
        }
        self.free.clear();
        self.free.extend((0..self.entries.len() as u32).rev());
        self.len = 0;
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (K, &T)> + '_ {
        self.entries.iter().enumerate().filter_map(|(i, e)| {
            e.value
                .as_ref()
                .map(|v| (K::make(i as u32, e.generation), v))
        })
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (K, &mut T)> + '_ {
        self.entries.iter_mut().enumerate().filter_map(|(i, e)| {
            let generation = e.generation;
            e.value.as_mut().map(|v| (K::make(i as u32, generation), v))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_remove_reuses_slot_with_new_generation() {
        let mut s: Slab<NodeId, &str> = Slab::default();
        let a = s.insert("a");
        let b = s.insert("b");
        assert_eq!(a.slot(), 0);
        assert_eq!(b.slot(), 1);
        assert_eq!(s.remove(a), Some("a"));
        assert_eq!(s.get(a), None, "устаревший id не находит ничего");
        let c = s.insert("c");
        assert_eq!(c.slot(), 0, "слот переиспользован");
        assert_ne!(c.generation(), a.generation());
        assert_eq!(s.get(c), Some(&"c"));
        assert_eq!(s.get(a), None);
        assert_eq!(s.len(), 2);
        let keys: Vec<u32> = s.iter().map(|(k, _)| k.slot()).collect();
        assert_eq!(keys, vec![0, 1], "итерация в порядке слотов");
    }

    #[test]
    fn clear_invalidates_everything() {
        let mut s: Slab<EdgeId, u8> = Slab::default();
        let a = s.insert(1);
        s.clear();
        assert!(!s.contains(a));
        assert_eq!(s.len(), 0);
        let b = s.insert(2);
        assert_eq!(b.slot(), 0);
        assert!(s.get(a).is_none());
    }
}
