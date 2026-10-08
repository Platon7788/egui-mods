mod common;

use common::{Rig, key, text};
use egui::{Key, Modifiers, Vec2};
use egui_hex::{EditInterruptReason, EditMode, HexSource, HexState, Radix};

fn focused(source: &dyn HexSource) -> (Rig, HexState) {
    let rig = Rig::new(Vec2::new(900.0, 400.0));
    let mut state = HexState::new();
    rig.frame(source, &mut state, vec![]);
    rig.focus(source, &mut state);
    state.set_cursor_offset(0);
    (rig, state)
}

fn draft(source: &dyn HexSource) -> (Rig, HexState) {
    let (rig, mut state) = focused(source);
    rig.frame(source, &mut state, key(Key::F2, Modifiers::NONE));
    assert!(state.is_editing());
    rig.frame(source, &mut state, text("A"));
    assert!(
        state.patches().is_empty(),
        "один нибл — ещё не подтверждённый байт"
    );
    let saved = state
        .edit_draft()
        .expect("draft доступен приложению до смены модели");
    assert_eq!(saved.offset, 0);
    assert_eq!(saved.source_len, source.len());
    assert_eq!(saved.source_base, source.base());
    assert_eq!(saved.source_version, source.version());
    assert_eq!(saved.high_nibble, 0xA);
    assert_eq!(saved.low_nibble, None);
    assert_eq!(saved.read_status, egui_hex::DraftReadStatus::Stable);
    assert_eq!(saved.previous_byte, Some(0x12));
    (rig, state)
}

#[test]
fn h01_readonly_revocation_does_not_commit_pending_high_nibble() {
    let source = vec![0x12; 128];
    let (mut rig, mut state) = draft(&source);
    rig.cfg.edit = EditMode::ReadOnly;
    let out = rig.frame(&source, &mut state, key(Key::ArrowRight, Modifiers::NONE));
    assert!(
        state.patches().is_empty(),
        "ReadOnly не коммитит старую правку при навигации"
    );
    assert!(!out.ev.patches_changed);
    assert_eq!(out.ev.interrupted_edits.len(), 1);
    assert_eq!(
        out.ev.interrupted_edits[0].reason,
        EditInterruptReason::PermissionRevoked
    );
    assert_eq!(out.ev.interrupted_edits[0].draft.high_nibble, 0xA);
    assert_eq!(out.ev.interrupted_edits[0].draft.previous_byte, Some(0x12));
    assert!(!state.is_editing());
    let next = rig.frame(&source, &mut state, vec![]);
    assert!(
        next.ev.interrupted_edits.is_empty(),
        "прерывание доставляется один раз"
    );
    assert_eq!(state.cursor_offset(), 1, "обычная навигация доступна");
}

#[test]
fn h01_noneditable_radix_revocation_does_not_commit_pending_high_nibble() {
    let source = vec![0x12; 128];
    let (mut rig, mut state) = draft(&source);
    rig.cfg.radix = Radix::Dec;
    assert!(!rig.cfg.data_editable());
    let out = rig.frame(&source, &mut state, key(Key::ArrowRight, Modifiers::NONE));
    assert!(
        state.patches().is_empty(),
        "неправимый radix не подтверждает старый Hex draft"
    );
    assert!(!out.ev.patches_changed);
    assert_eq!(out.ev.interrupted_edits.len(), 1);
    assert_eq!(
        out.ev.interrupted_edits[0].reason,
        EditInterruptReason::PermissionRevoked
    );
}

struct LiveBytes {
    bytes: Vec<u8>,
    version: u64,
}
impl HexSource for LiveBytes {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read(&self, offset: u64, out: &mut [u8]) -> usize {
        self.bytes.as_slice().read(offset, out)
    }
    fn version(&self) -> u64 {
        self.version
    }
}

#[test]
fn h01_source_version_change_cannot_mix_old_and_new_nibbles() {
    let mut source = LiveBytes {
        bytes: vec![0x12; 128],
        version: 1,
    };
    let (rig, mut state) = draft(&source);
    source.bytes[0] = 0x3F;
    source.version = 2;
    let out = rig.frame(&source, &mut state, text("B"));
    assert!(
        state.patches().is_empty(),
        "A старой версии не объединяется с B новой версии"
    );
    assert!(!out.ev.patches_changed);
    assert_eq!(out.ev.interrupted_edits.len(), 1);
    assert_eq!(
        out.ev.interrupted_edits[0].reason,
        EditInterruptReason::SourceChanged
    );
    let old = out.ev.interrupted_edits[0].draft;
    assert_eq!(old.high_nibble, 0xA);
    assert_eq!(old.previous_byte, Some(0x12));
    assert_eq!(old.source_version, 1);
    assert_eq!(old.offset, 0);
    let fresh = state.edit_draft().expect("B принадлежит новому источнику");
    assert_eq!(fresh.high_nibble, 0xB);
    assert_eq!(fresh.previous_byte, Some(0x3F));
    assert_eq!(fresh.source_version, 2);
    // После прерывания новая правка по-прежнему работает в новом источнике.
    rig.frame(&source, &mut state, key(Key::ArrowRight, Modifiers::NONE));
    assert_eq!(
        state.patches().get(0),
        Some(0xBF),
        "новый B совмещается только с новым raw low F"
    );
}

#[test]
fn h01_readonly_undo_shortcut_leaves_committed_overlay_and_stack_unchanged() {
    let source = vec![0x12; 128];
    let (mut rig, mut state) = focused(&source);
    assert!(state.write_bytes(&source, 0, &[0xAB], 0.0));
    let undo_count = state.undo_stack().undo_count();
    rig.cfg.edit = EditMode::ReadOnly;
    let out = rig.frame(&source, &mut state, key(Key::Z, Modifiers::COMMAND));
    assert_eq!(
        state.patches().get(0),
        Some(0xAB),
        "ReadOnly не откатывает committed overlay"
    );
    assert_eq!(state.undo_stack().undo_count(), undo_count);
    assert!(!out.ev.patches_changed);
}

#[test]
fn h01_readonly_redo_shortcut_leaves_overlay_and_stack_unchanged() {
    let source = vec![0x12; 128];
    let (mut rig, mut state) = focused(&source);
    assert!(state.write_bytes(&source, 0, &[0xAB], 0.0));
    assert!(
        state.undo(&source),
        "programmatic undo принадлежит приложению"
    );
    let redo_count = state.undo_stack().redo_count();
    rig.cfg.edit = EditMode::ReadOnly;
    let out = rig.frame(&source, &mut state, key(Key::Y, Modifiers::COMMAND));
    assert!(
        state.patches().is_empty(),
        "ReadOnly не восстанавливает overlay через UI redo"
    );
    assert_eq!(state.undo_stack().redo_count(), redo_count);
    assert!(!out.ev.patches_changed);
}

#[test]
fn h01_read_callback_version_publish_preserves_interrupted_high_nibble() {
    use std::cell::Cell;
    struct PublishingSource {
        version: Cell<u64>,
        armed: Cell<bool>,
    }
    impl HexSource for PublishingSource {
        fn len(&self) -> u64 {
            128
        }
        fn version(&self) -> u64 {
            self.version.get()
        }
        fn read(&self, offset: u64, out: &mut [u8]) -> usize {
            if out.len() == 1 && self.armed.replace(false) {
                self.version.set(self.version.get() + 1);
            }
            let n = out.len().min((128 - offset) as usize);
            out[..n].fill(if self.version.get() >= 3 { 0x3F } else { 0x12 });
            n
        }
    }
    let source = PublishingSource {
        version: Cell::new(1),
        armed: Cell::new(false),
    };
    let (rig, mut state) = focused(&source);
    rig.frame(&source, &mut state, key(Key::F2, Modifiers::NONE));
    // Новая версия инвалидирует прошлое окно; публикация следующей версии
    // происходит именно внутри byte_at.read при создании нового draft.
    source.version.set(2);
    source.armed.set(true);
    let undo = state.undo_stack().undo_count();
    let out = rig.frame(&source, &mut state, text("A"));
    assert_eq!(
        source.version.get(),
        3,
        "контроль: read действительно публиковал версию"
    );
    assert!(state.patches().is_empty());
    assert_eq!(state.undo_stack().undo_count(), undo);
    assert_eq!(out.ev.interrupted_edits.len(), 1);
    let interrupted = out.ev.interrupted_edits[0];
    assert_eq!(interrupted.reason, EditInterruptReason::SourceChanged);
    assert_eq!(interrupted.draft.high_nibble, 0xA);
    assert_eq!(interrupted.draft.offset, 0);
    assert_eq!(interrupted.draft.source_version, 2);
    assert_eq!(
        interrupted.draft.read_status,
        egui_hex::DraftReadStatus::Raced
    );
    assert!(
        interrupted.draft.previous_byte.is_none(),
        "рваное чтение не объявляем достоверным байтом"
    );
    assert!(state.edit_draft().is_none());
    assert!(
        rig.frame(&source, &mut state, vec![])
            .ev
            .interrupted_edits
            .is_empty()
    );
}
