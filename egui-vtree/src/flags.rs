//! Генерационные флаги: снимок O(1); toggle общей версии копирует одну
//! страницу и корень O(числа страниц), не множество O(числа узлов).
use crate::NodeId;
use std::sync::Arc;
const PAGE: usize = 256;
#[derive(Clone, Debug, Default)]
pub(crate) struct Flags {
    pages: Arc<Vec<Arc<[u32; PAGE]>>>,
}
impl Flags {
    pub(crate) fn contains(&self, id: &NodeId) -> bool {
        self.pages
            .get(id.slot() / PAGE)
            .is_some_and(|p| p[id.slot() % PAGE] == id.generation.get())
    }
    pub(crate) fn insert(&mut self, id: NodeId) {
        let page = id.slot() / PAGE;
        let pages = Arc::make_mut(&mut self.pages);
        if pages.len() <= page {
            pages.resize_with(page + 1, || Arc::new([0; PAGE]));
        }
        Arc::make_mut(&mut pages[page])[id.slot() % PAGE] = id.generation.get();
    }
    pub(crate) fn remove(&mut self, id: &NodeId) -> bool {
        if !self.contains(id) {
            return false;
        }
        let pages = Arc::make_mut(&mut self.pages);
        Arc::make_mut(&mut pages[id.slot() / PAGE])[id.slot() % PAGE] = 0;
        true
    }
    pub(crate) fn clear(&mut self) {
        self.pages = Arc::default();
    }
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&NodeId) -> bool) {
        for page in 0..self.pages.len() {
            for slot in 0..PAGE {
                let generation = self.pages[page][slot];
                if generation == 0 {
                    continue;
                }
                let id =
                    NodeId::from_u64(((page * PAGE + slot) as u64) << 32 | u64::from(generation))
                        .expect("ненулевое поколение");
                if !keep(&id) {
                    self.remove(&id);
                }
            }
        }
    }
}
