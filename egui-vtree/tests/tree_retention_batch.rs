//! Пакетное admission сравнивается с независимой Vec-моделью whole-root FIFO.
use egui_vtree::{TreeArena, TreeRetention, TreeRetentionError, TreeSubtree};
use std::{cell::Cell, rc::Rc};

fn group(start: usize, count: usize) -> TreeSubtree<usize> {
    let mut tree = TreeSubtree::new(start);
    for n in 1..count {
        tree.add_child(0, start + n).unwrap();
    }
    tree
}

#[test]
fn thousand_roots_in_hundred_batches_match_naive_fifo_without_partial_admission() {
    let policy = TreeRetention::with_capacity(73);
    let mut arena = TreeArena::new();
    let mut oracle: Vec<Vec<usize>> = Vec::new();
    for batch in 0..100 {
        let inputs: Vec<Vec<_>> = (0..10)
            .map(|n| {
                let start = (batch * 10 + n) * 10;
                (0..n % 3 + 1).map(|i| start + i).collect()
            })
            .collect();
        let incoming_len: usize = inputs.iter().map(Vec::len).sum();
        while oracle.iter().map(Vec::len).sum::<usize>() + incoming_len > 73 {
            oracle.remove(0);
        }
        oracle.extend(inputs.iter().cloned());
        let admitted = policy
            .admit_roots(
                &mut arena,
                inputs.iter().map(|g| group(g[0], g.len())).collect(),
                &[],
            )
            .unwrap();
        assert_eq!(admitted.nodes.len(), 10);
        for (mapping, expected) in admitted.nodes.iter().zip(&inputs) {
            assert_eq!(mapping.len(), expected.len());
            assert_eq!(
                mapping
                    .iter()
                    .map(|&id| *arena.get(id).unwrap().data())
                    .collect::<Vec<_>>(),
                *expected
            );
        }
        let actual: Vec<Vec<_>> = arena
            .roots()
            .iter()
            .map(|&root| {
                let node = arena.get(root).unwrap();
                let mut values = vec![*node.data()];
                for &child in node.children() {
                    let child_node = arena.get(child).unwrap();
                    assert_eq!(child_node.parent(), Some(root));
                    values.push(*child_node.data());
                }
                values
            })
            .collect();
        assert_eq!(actual, oracle);
        assert_eq!(arena.len(), oracle.iter().map(Vec::len).sum::<usize>());
        assert!(
            admitted
                .retention
                .removed()
                .iter()
                .all(|id| !arena.contains(*id))
        );
    }
}

#[test]
fn oversized_or_protected_batch_returns_every_subtree_before_any_mutation() {
    let mut arena = TreeArena::new();
    let old = arena.add_root(9usize);
    let policy = TreeRetention::with_capacity(3);
    let version = arena.version();
    let error = policy
        .admit_roots(&mut arena, vec![group(10, 2), group(20, 2)], &[])
        .unwrap_err();
    assert_eq!(error.reason, TreeRetentionError::IncomingTooLarge);
    assert_eq!(
        error
            .incoming
            .iter()
            .map(TreeSubtree::len)
            .collect::<Vec<_>>(),
        [2, 2]
    );
    assert_eq!(arena.version(), version);
    assert_eq!(arena.roots(), [old]);
    let error = policy
        .admit_roots(&mut arena, vec![group(10, 1), group(20, 2)], &[old])
        .unwrap_err();
    assert_eq!(error.reason, TreeRetentionError::ProtectedRoots);
    assert_eq!(error.incoming.len(), 2);
    assert_eq!(arena.version(), version);
    // Отказ возвращает владельцу полные данные; он может повторить с новой политикой.
    let admitted = TreeRetention::default()
        .admit_roots(&mut arena, error.incoming, &[])
        .unwrap();
    assert_eq!(*arena.get(admitted.nodes[0][0]).unwrap().data(), 10);
    assert_eq!(*arena.get(admitted.nodes[1][1]).unwrap().data(), 21);
    assert_eq!(arena.len(), 4);
}

#[test]
fn empty_batch_is_noop_and_capacity_decrease_is_explicit() {
    let mut arena = TreeArena::new();
    arena.add_root(1usize);
    let policy = TreeRetention::with_capacity(0);
    let version = arena.version();
    let admitted = policy.admit_roots(&mut arena, vec![], &[]).unwrap();
    assert!(admitted.nodes.is_empty() && admitted.retention.is_empty());
    assert_eq!(arena.len(), 1);
    assert_eq!(arena.version(), version);
    policy.enforce_capacity(&mut arena, &[]).unwrap();
    assert!(arena.is_empty());
}

#[test]
fn victim_destructor_panic_observes_all_incoming_forests_published() {
    #[derive(Debug)]
    struct Data {
        id: usize,
        counts: Rc<[Cell<usize>; 5]>,
        panic: Rc<Cell<bool>>,
    }
    impl Drop for Data {
        fn drop(&mut self) {
            self.counts[self.id].set(self.counts[self.id].get() + 1);
            if self.id == 0 && self.panic.replace(false) {
                panic!("batch destructor oracle");
            }
        }
    }
    let counts = Rc::new([
        Cell::new(0),
        Cell::new(0),
        Cell::new(0),
        Cell::new(0),
        Cell::new(0),
    ]);
    let panic = Rc::new(Cell::new(true));
    let value = |id| Data {
        id,
        counts: counts.clone(),
        panic: panic.clone(),
    };
    let mut arena = TreeArena::new();
    let old = arena.add_root(value(0));
    let mut first = TreeSubtree::new(value(1));
    first.add_child(0, value(2)).unwrap();
    let mut second = TreeSubtree::new(value(3));
    second.add_child(0, value(4)).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = TreeRetention::with_capacity(4).admit_roots(&mut arena, vec![first, second], &[]);
    }));
    assert!(result.is_err());
    assert!(!arena.contains(old));
    assert_eq!(arena.len(), 4);
    assert_eq!(arena.roots().len(), 2);
    let roots = arena.roots();
    assert_eq!(arena.get(roots[0]).unwrap().data().id, 1);
    assert_eq!(arena.get(roots[1]).unwrap().data().id, 3);
    for &root in roots {
        let child = arena.get(root).unwrap().children()[0];
        assert_eq!(arena.get(child).unwrap().parent(), Some(root));
    }
    assert_eq!(counts[0].get(), 1);
    assert!(counts[1..].iter().all(|count| count.get() == 0));
    drop(arena);
    assert!(counts.iter().all(|count| count.get() == 1));
}
