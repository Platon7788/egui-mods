//! Малое окно кэша остается корректным вокруг границ signed индекса.

use egui_listing::{LineBuilder, ListingConfig, ListingSource};

use egui_listing::state::LineCache;

struct HugeSource;

impl ListingSource for HugeSource {
    fn line_count(&self) -> usize {
        usize::MAX
    }

    fn version(&self) -> u64 {
        1
    }

    fn find_by_address(&self, address: u64) -> Option<usize> {
        usize::try_from(address)
            .ok()
            .filter(|index| *index < usize::MAX)
    }

    fn build_line(&self, index: usize, out: &mut LineBuilder<'_>) {
        out.address(index as u64).mnemonic(&format!("row_{index}"));
    }
}

fn assert_window(cache: &LineCache, first: usize, length: usize) {
    assert_eq!(cache.range(), first..first + length);
    assert_eq!(cache.filled_count(), length);
    for index in first..first + length {
        let (line, code, _, _) = cache.get(index).expect("все слоты заполнены");
        assert_eq!(line.address, Some(index as u64));
        assert_eq!(code.text.trim(), format!("row_{index}"));
    }
}

#[test]
fn small_cache_window_can_cross_signed_index_boundary_in_both_directions() {
    let boundary = isize::MAX as usize;
    let source = HugeSource;
    let config = ListingConfig::default();
    let mut cache = LineCache::default();
    for first in [boundary - 2, boundary + 2, boundary - 1, boundary + 1] {
        cache.rebuild(&source, first..first + 4, &config, 1, 80);
        assert_window(&cache, first, 4);
    }
}

#[test]
fn disjoint_small_cache_windows_cover_full_unsigned_index_domain() {
    let source = HugeSource;
    let config = ListingConfig::default();
    let mut cache = LineCache::default();
    for first in [0, usize::MAX - 8, 1, isize::MAX as usize + 3, 2] {
        cache.rebuild(&source, first..first + 4, &config, 1, 80);
        assert_window(&cache, first, 4);
    }
}
