use std::time::Duration;

use egui_hex::{Patches, Pattern, SearchJob, SearchScope};

#[test]
fn h03_invalid_pattern_terminal_error_never_reads_source() {
    use egui_hex::HexSource;
    use std::cell::Cell;
    struct Probe(Cell<usize>);
    impl HexSource for Probe {
        fn len(&self) -> u64 {
            100
        }
        fn read(&self, _: u64, _: &mut [u8]) -> usize {
            self.0.set(self.0.get() + 1);
            0
        }
    }
    let source = Probe(Cell::new(0));
    for invalid in [
        Pattern {
            bytes: vec![1, 2],
            mask: vec![0xFF],
        },
        pattern(&vec![1; egui_hex::MAX_SEARCH_PATTERN_BYTES + 1]),
    ] {
        let mut job = SearchJob::new(invalid, 100, 10, usize::MAX);
        assert!(job.error().is_some());
        assert!(job.is_done());
        assert!(job.step(&source, &Patches::new(), Duration::MAX));
        assert!(job.results().is_empty());
        assert_eq!(job.total(), 0);
    }
    assert_eq!(source.0.get(), 0);
}

#[test]
fn h03_chunk_ledger_and_exact_pattern_limit() {
    use egui_hex::{HexSource, MAX_SEARCH_CHUNK_BYTES, MAX_SEARCH_PATTERN_BYTES};
    use std::cell::Cell;
    struct Probe {
        max_read: Cell<usize>,
        len: u64,
    }
    impl HexSource for Probe {
        fn len(&self) -> u64 {
            self.len
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            self.max_read.set(self.max_read.get().max(out.len()));
            let count = out.len().min((self.len - offset) as usize);
            out[..count].fill(1);
            count
        }
    }
    let source = Probe {
        max_read: Cell::new(0),
        len: (MAX_SEARCH_CHUNK_BYTES * 3) as u64,
    };
    let mut job = SearchJob::new(pattern(&[1, 1]), source.len(), 0, usize::MAX);
    job.step(&source, &Patches::new(), Duration::ZERO);
    assert!(source.max_read.get() > 0);
    assert!(source.max_read.get() <= MAX_SEARCH_CHUNK_BYTES + 1);
    assert!(job.results().is_empty());
    assert!(job.total() > 0, "cap=0 сохраняет точный счётчик");
    let source = vec![1; MAX_SEARCH_PATTERN_BYTES];
    let mut job = SearchJob::new(pattern(&source), source.len() as u64, 1, 4096);
    assert!(job.error().is_none(), "граница включительна");
    assert!(job.step(&source, &Patches::new(), Duration::from_secs(1)));
    assert_eq!(job.results(), &[0]);
}

#[test]
fn h03_oversized_pattern_is_visible_error_instead_of_silent_success() {
    use egui_hex::{HexConfig, HexState, SearchQuery, TextEncoding};
    let mut state = HexState::new();
    state.find(
        SearchQuery::Text {
            text: "A".repeat(65_537),
            encoding: TextEncoding::Utf8,
            ignore_case: false,
        },
        1_000_000,
        &HexConfig::default(),
    );
    assert!(
        state
            .search()
            .error
            .as_ref()
            .is_some_and(|error| !error.to_string().is_empty()),
        "pattern выше явного лимита должен вернуть диагностируемую ошибку"
    );
    assert!(!state.search().running());
    assert!(state.search().results.is_empty());
    assert_eq!(state.search().total, 0);
}

fn pattern(bytes: &[u8]) -> Pattern {
    Pattern {
        bytes: bytes.to_vec(),
        mask: vec![0xFF; bytes.len()],
    }
}

#[test]
fn h03_backward_at_u64_max_preserves_last_match_without_overflow() {
    use egui_hex::HexSource;
    struct Virtual;
    impl HexSource for Virtual {
        fn len(&self) -> u64 {
            u64::MAX
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            let n = out.len().min((u64::MAX - offset) as usize);
            out[..n].fill(1);
            n
        }
    }
    let scope = SearchScope {
        range: None,
        backward: true,
        first_only: true,
    };
    let mut job = SearchJob::with_scope(pattern(&[1, 1]), u64::MAX, &scope, 1, 4096);
    assert!(job.step(&Virtual, &Patches::new(), Duration::from_secs(1)));
    assert_eq!(job.results(), &[u64::MAX - 2]);
    assert_eq!(job.total(), 1);
}

#[test]
fn h03_extreme_chunk_preserves_tiny_source_matches_without_overflow() {
    let source = vec![1, 2, 1, 2, 1, 2];
    let mut job = SearchJob::new(pattern(&[1, 2]), source.len() as u64, 10, usize::MAX);
    assert!(job.step(&source, &Patches::new(), Duration::from_secs(1)));
    assert_eq!(job.results(), &[0, 2, 4]);
    assert_eq!(job.total(), 3);
}

#[test]
fn h03_extreme_duration_does_not_overflow_deadline() {
    let source = vec![1, 2, 1, 2];
    let mut job = SearchJob::new(pattern(&[1, 2]), source.len() as u64, 10, 4096);
    assert!(job.step(&source, &Patches::new(), Duration::MAX));
    assert_eq!(job.results(), &[0, 2]);
}

#[test]
fn h03_cross_chunk_direction_cap_and_first_match_equal_independent_model() {
    let mut source = vec![0; 20_017];
    for offset in [0, 4095, 4096, 8191, 8192, 12_288, 20_014] {
        source[offset..offset + 3].copy_from_slice(&[1, 2, 3]);
    }
    // Намеренно независимая модель: простые windows, а не Pattern::find_all.
    let all: Vec<u64> = source
        .windows(3)
        .enumerate()
        .filter_map(|(i, w)| (w == [1, 2, 3]).then_some(i as u64))
        .collect();
    for backward in [false, true] {
        for first_only in [false, true] {
            for cap in [0, 1, 3, 100] {
                let scope = SearchScope {
                    range: Some(1..source.len() as u64),
                    backward,
                    first_only,
                };
                let mut expected: Vec<u64> = all.iter().copied().filter(|&o| o >= 1).collect();
                if backward {
                    expected.reverse();
                }
                let total = if first_only {
                    expected.len().min(1)
                } else {
                    expected.len()
                };
                expected.truncate(if first_only { 1 } else { cap });
                let mut job = SearchJob::with_scope(
                    pattern(&[1, 2, 3]),
                    source.len() as u64,
                    &scope,
                    cap,
                    4096,
                );
                let mut finished = false;
                for _ in 0..100_000 {
                    if job.step(&source, &Patches::new(), Duration::ZERO) {
                        finished = true;
                        break;
                    }
                }
                assert!(
                    finished,
                    "даже нулевой cooperative budget обязан делать progress"
                );
                assert_eq!(
                    job.results(),
                    expected,
                    "backward={backward} first={first_only} cap={cap}"
                );
                assert_eq!(job.total(), total as u64);
                assert_eq!(job.progress(), 1.0);
            }
        }
    }
}
