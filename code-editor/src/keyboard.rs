//! Раскладка принадлежит UI-потоку, а не документу. Один coordinator на Context
//! выбирает владельца в конце pass; скрытые/disabled редакторы не удерживают её.

use egui::{Id, plugin::Plugin};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyboardLayoutStatus {
    /// Раскладка не управляется (опция выключена или редактор не в фокусе).
    #[default]
    Inactive,
    /// Установленная английская раскладка активна, исходная будет возвращена.
    Active,
    /// Активация отложена до окончания текущей IME composition.
    DeferredIme,
    /// Пользователь сменил раскладку; редактор её больше не навязывает.
    UserOverride,
    /// Платформа не поддерживает управление раскладкой (не Windows).
    Unsupported,
    /// В системе нет установленной английской раскладки.
    EnglishUnavailable,
    /// Windows отклонила переключение на английскую раскладку.
    ActivationFailed,
    /// Не удалось вернуть исходную раскладку; повтор — при снятии фокуса или drop.
    RestorationFailed,
    /// UI/удаление должны происходить в исходном UI-потоке.
    WrongThread,
}

trait Backend: Send {
    fn current(&self) -> usize;
    fn english(&self) -> Option<usize>;
    fn activate(&self, layout: usize) -> bool;
    fn supported(&self) -> bool {
        true
    }
}

struct Native;

#[cfg(windows)]
impl Backend for Native {
    fn current(&self) -> usize {
        // SAFETY: idthread=0 запрашивает раскладку текущего потока, указателей нет.
        #[expect(unsafe_code)]
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout(0).addr()
        }
    }
    fn english(&self) -> Option<usize> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList;
        // SAFETY: нулевая ёмкость разрешает null и запрашивает размер списка.
        #[expect(unsafe_code)]
        let count = unsafe { GetKeyboardLayoutList(0, std::ptr::null_mut()) };
        let len = usize::try_from(count).ok().filter(|&len| len > 0)?;
        let mut layouts = vec![std::ptr::null_mut(); len];
        // SAFETY: массив содержит count доступных HKL; API не пишет за nbuff.
        #[expect(unsafe_code)]
        let written = unsafe { GetKeyboardLayoutList(count, layouts.as_mut_ptr()) };
        // PRIMARYLANGID английского = 0x09. Предпочитаем US, затем любой English.
        let layouts = &layouts[..usize::try_from(written).unwrap_or(0).min(len)];
        layouts
            .iter()
            .find(|h| h.addr() & 0xffff == 0x0409)
            .or_else(|| layouts.iter().find(|h| h.addr() & 0x3ff == 0x09))
            .map(|h| h.addr())
    }
    fn activate(&self, layout: usize) -> bool {
        // SAFETY: HKL получен из Windows и лишь передаётся обратно как адрес без
        // происхождения, не разыменовывается. flags=0 меняет только вызывающий
        // UI-поток; системная/процессная раскладка не меняется.
        #[expect(unsafe_code)]
        unsafe {
            !windows_sys::Win32::UI::Input::KeyboardAndMouse::ActivateKeyboardLayout(
                std::ptr::without_provenance_mut(layout),
                0,
            )
            .is_null()
        }
    }
}

#[cfg(not(windows))]
impl Backend for Native {
    fn current(&self) -> usize {
        0
    }
    fn english(&self) -> Option<usize> {
        None
    }
    fn activate(&self, _: usize) -> bool {
        false
    }
    fn supported(&self) -> bool {
        false
    }
}

struct Lease {
    owner: Id,
    original: usize,
    applied: usize,
    thread: std::thread::ThreadId,
}

struct State {
    backend: Box<dyn Backend>,
    lease: Option<Lease>,
    seen: HashMap<egui::ViewportId, Vec<(Id, bool)>>,
    status: KeyboardLayoutStatus,
    attempted: Option<Id>,
    viewport: Option<egui::ViewportId>,
}

impl State {
    fn restore(&mut self) {
        let Some(lease) = self.lease.as_ref() else {
            return;
        };
        if lease.thread != std::thread::current().id() {
            self.status = KeyboardLayoutStatus::WrongThread;
            return;
        }
        if self.backend.current() == lease.applied
            && lease.original != lease.applied
            && !self.backend.activate(lease.original)
        {
            self.status = KeyboardLayoutStatus::RestorationFailed;
            return;
        }
        self.lease = None;
        self.status = KeyboardLayoutStatus::Inactive;
    }
    fn finish(&mut self, owner: Option<Id>) {
        let Some(owner) = owner else {
            self.restore();
            self.attempted = None;
            if self.lease.is_none() {
                self.status = KeyboardLayoutStatus::Inactive;
            }
            return;
        };
        if let Some(lease) = &mut self.lease {
            if lease.thread != std::thread::current().id() {
                self.status = KeyboardLayoutStatus::WrongThread;
                return;
            }
            if self.backend.current() != lease.applied {
                self.lease = None;
                self.attempted = Some(owner);
                self.status = KeyboardLayoutStatus::UserOverride;
                return;
            }
            // Передача фокуса между opt-in редакторами сохраняет исходный HKL.
            lease.owner = owner;
            self.attempted = Some(owner);
            self.status = KeyboardLayoutStatus::Active;
            return;
        }
        if self.attempted == Some(owner) {
            return;
        }
        self.attempted = Some(owner);
        if !self.backend.supported() {
            self.status = KeyboardLayoutStatus::Unsupported;
            return;
        }
        let original = self.backend.current();
        let Some(applied) = self.backend.english() else {
            self.status = KeyboardLayoutStatus::EnglishUnavailable;
            return;
        };
        if original == 0 || (original != applied && !self.backend.activate(applied)) {
            self.status = KeyboardLayoutStatus::ActivationFailed;
            return;
        }
        self.lease = Some(Lease {
            owner,
            original,
            applied,
            thread: std::thread::current().id(),
        });
        self.status = KeyboardLayoutStatus::Active;
    }
}

struct Coordinator(Arc<Mutex<State>>);

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Plugin for Coordinator {
    fn debug_name(&self) -> &'static str {
        "code-editor keyboard layout"
    }
    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        // Живые viewport читаются до блокировки: записи закрытых окон уходят,
        // чтобы карта не росла на каждое когда-либо открытое окно.
        let alive: Vec<egui::ViewportId> = ui.input(|i| i.raw.viewports.keys().copied().collect());
        let viewport = ui.ctx().viewport_id();
        let mut state = lock(&self.0);
        state
            .seen
            .retain(|id, _| *id == viewport || alive.contains(id));
        state.seen.entry(viewport).or_default().clear();
    }
    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        let focus = ui.memory(|m| m.focused());
        let window_focused = ui.input(|i| i.focused);
        let mut state = lock(&self.0);
        let viewport = ui.ctx().viewport_id();
        // Список очищается на месте: ёмкость Vec переиспользуется каждый pass.
        let seen = state.seen.entry(viewport).or_default();
        let owner = focus.filter(|id| window_focused && seen.iter().any(|(seen, _)| seen == id));
        let owner_composing = owner.is_some_and(|id| {
            seen.iter()
                .any(|(seen, composing)| *seen == id && *composing)
        });
        seen.clear();
        // Фоновый viewport не может освободить lease другого активного окна.
        if state.viewport.is_some_and(|owner| owner != viewport) && !window_focused {
            return;
        }
        if owner_composing
            && state.lease.is_none()
            && (state.attempted != owner || state.status == KeyboardLayoutStatus::DeferredIme)
        {
            state.viewport = Some(viewport);
            state.status = KeyboardLayoutStatus::DeferredIme;
            state.attempted = owner;
            return;
        }
        if state.status == KeyboardLayoutStatus::DeferredIme {
            state.attempted = None;
        }
        state.finish(owner);
        // При отказе restore/wrong-thread lease остаётся у прежнего viewport:
        // его редактор должен видеть ошибку и иметь право повторить cleanup.
        if state.lease.is_none() || state.status == KeyboardLayoutStatus::Active {
            state.viewport = Some(viewport);
        }
    }
}
impl Drop for Coordinator {
    fn drop(&mut self) {
        lock(&self.0).restore();
    }
}

#[derive(Default)]
pub(crate) struct Registration {
    state: Option<Arc<Mutex<State>>>,
    id: Option<Id>,
    viewport: Option<egui::ViewportId>,
}
impl Registration {
    pub fn status(&self) -> KeyboardLayoutStatus {
        self.state
            .as_ref()
            .map_or(KeyboardLayoutStatus::Inactive, |s| {
                let state = lock(s);
                if state.viewport == self.viewport
                    && (state.attempted == self.id
                        || state
                            .lease
                            .as_ref()
                            .is_some_and(|l| Some(l.owner) == self.id))
                {
                    state.status
                } else {
                    KeyboardLayoutStatus::Inactive
                }
            })
    }
    pub fn submit(&mut self, ctx: &egui::Context, id: Id, enabled: bool, composing: bool) {
        if !enabled {
            self.release();
            return;
        }
        if ctx.plugin_opt::<Coordinator>().is_none() {
            ctx.add_plugin(Coordinator(Arc::new(Mutex::new(State {
                backend: Box::new(Native),
                lease: None,
                seen: HashMap::new(),
                status: KeyboardLayoutStatus::Inactive,
                attempted: None,
                viewport: None,
            }))));
        }
        let handle = ctx.plugin::<Coordinator>();
        let state = handle.lock().0.clone();
        let viewport = ctx.viewport_id();
        if self.id != Some(id)
            || self.viewport != Some(viewport)
            || !self.state.as_ref().is_some_and(|s| Arc::ptr_eq(s, &state))
        {
            self.release();
        }
        lock(&state)
            .seen
            .entry(viewport)
            .or_default()
            .push((id, composing));
        self.id = Some(id);
        self.viewport = Some(viewport);
        self.state = Some(state);
    }
    fn release(&mut self) {
        if let Some(state) = &self.state {
            let mut state = lock(state);
            if state.viewport == self.viewport {
                if state
                    .lease
                    .as_ref()
                    .is_some_and(|l| Some(l.owner) == self.id)
                {
                    state.restore();
                }
                if state.attempted == self.id {
                    state.attempted = None;
                }
                // Отказ восстановления остаётся наблюдаемым до успешной попытки.
                if state
                    .lease
                    .as_ref()
                    .is_some_and(|l| Some(l.owner) == self.id)
                {
                    return;
                }
            }
        }
        self.state = None;
        self.id = None;
        self.viewport = None;
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct Fake {
        current: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
        english: Option<usize>,
    }
    impl Backend for Fake {
        fn current(&self) -> usize {
            self.current.load(Ordering::SeqCst)
        }
        fn english(&self) -> Option<usize> {
            self.english
        }
        fn activate(&self, layout: usize) -> bool {
            if self.fail.load(Ordering::SeqCst) {
                return false;
            }
            self.current.store(layout, Ordering::SeqCst);
            true
        }
    }
    fn fake() -> (Arc<Mutex<State>>, Arc<AtomicUsize>, Arc<AtomicBool>) {
        let current = Arc::new(AtomicUsize::new(2));
        let fail = Arc::new(AtomicBool::new(false));
        let state = State {
            backend: Box::new(Fake {
                current: current.clone(),
                fail: fail.clone(),
                english: Some(1),
            }),
            lease: None,
            seen: HashMap::new(),
            status: KeyboardLayoutStatus::Inactive,
            attempted: None,
            viewport: None,
        };
        (Arc::new(Mutex::new(state)), current, fail)
    }

    #[test]
    fn transfers_keep_baseline_manual_override_and_failures_are_explicit() {
        let (state, current, fail) = fake();
        let mut state = lock(&state);
        let a = Id::unique("a");
        let b = Id::unique("b");
        state.finish(Some(a));
        assert_eq!(current.load(Ordering::SeqCst), 1);
        state.finish(Some(b));
        state.finish(None);
        assert_eq!(current.load(Ordering::SeqCst), 2);
        fail.store(true, Ordering::SeqCst);
        state.finish(Some(a));
        assert_eq!(state.status, KeyboardLayoutStatus::ActivationFailed);
        assert_eq!(current.load(Ordering::SeqCst), 2);
        state.finish(None);
        fail.store(false, Ordering::SeqCst);
        state.finish(Some(a));
        fail.store(true, Ordering::SeqCst);
        state.finish(None);
        assert_eq!(state.status, KeyboardLayoutStatus::RestorationFailed);
        fail.store(false, Ordering::SeqCst);
        state.finish(None);
        assert_eq!(current.load(Ordering::SeqCst), 2);
        state.finish(Some(a));
        current.store(3, Ordering::SeqCst);
        state.finish(Some(a));
        assert_eq!(state.status, KeyboardLayoutStatus::UserOverride);
        state.finish(Some(a));
        state.finish(None);
        assert_eq!(current.load(Ordering::SeqCst), 3);
        state.finish(Some(a));
        state.finish(None);
        assert_eq!(current.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn missing_english_and_wrong_thread_never_change_layout() {
        let (state, current, _) = fake();
        let a = Id::unique("a");
        lock(&state).finish(Some(a));
        let other = state.clone();
        std::thread::spawn(move || lock(&other).restore())
            .join()
            .unwrap();
        assert_eq!(lock(&state).status, KeyboardLayoutStatus::WrongThread);
        assert_eq!(current.load(Ordering::SeqCst), 1);
        lock(&state).restore();
        assert_eq!(current.load(Ordering::SeqCst), 2);
        lock(&state).backend = Box::new(Fake {
            current: current.clone(),
            fail: Arc::new(AtomicBool::new(false)),
            english: None,
        });
        lock(&state).attempted = None;
        lock(&state).finish(Some(a));
        assert_eq!(
            lock(&state).status,
            KeyboardLayoutStatus::EnglishUnavailable
        );
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn hidden_disabled_blur_and_editor_drop_restore_in_end_pass() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, _) = fake();
        rig.ctx().add_plugin(Coordinator(state));
        let mut editor = crate::CodeEditor::new("source");
        editor.config.english_layout_on_focus = true;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            editor.keyboard_layout_status(),
            KeyboardLayoutStatus::Active
        );
        assert_eq!(current.load(Ordering::SeqCst), 1);
        rig.frame(vec![], |_| {});
        assert_eq!(current.load(Ordering::SeqCst), 2);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(vec![], |ui| {
            ui.add_enabled_ui(false, |ui| {
                editor.show(ui, "editor");
            });
        });
        assert_eq!(current.load(Ordering::SeqCst), 2);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        drop(editor);
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn failed_restore_on_viewport_switch_keeps_owner_status_and_drop_retry() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, fail) = fake();
        rig.ctx().add_plugin(Coordinator(state.clone()));
        let mut editor = crate::CodeEditor::new("");
        editor.config.english_layout_on_focus = true;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        fail.store(true, Ordering::SeqCst);
        let mut input = rig.input_at(None, vec![]);
        let other = egui::ViewportId::from_hash_of("new-foreground");
        input.viewport_id = other;
        input.focused = true;
        input.viewports.insert(other, egui::ViewportInfo::default());
        rig.run(input, |_| {});
        assert_eq!(lock(&state).viewport, Some(egui::ViewportId::ROOT));
        assert_eq!(
            editor.keyboard_layout_status(),
            KeyboardLayoutStatus::RestorationFailed
        );
        assert_eq!(current.load(Ordering::SeqCst), 1);
        fail.store(false, Ordering::SeqCst);
        drop(editor);
        assert_eq!(current.load(Ordering::SeqCst), 2);
        assert!(lock(&state).lease.is_none());
    }

    #[test]
    fn context_drop_restores_even_if_editor_is_still_alive() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, _) = fake();
        rig.ctx().add_plugin(Coordinator(state));
        let mut editor = crate::CodeEditor::new("");
        editor.config.english_layout_on_focus = true;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(current.load(Ordering::SeqCst), 1);
        drop(rig);
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "реальные HKL текущего Windows UI-потока; запускать отдельно"]
    fn native_layout_focus_hide_and_drop_restore_original_hkl() {
        let original = Native.current();
        let english = Native.english().expect("установленная English раскладка");
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let mut editor = crate::CodeEditor::new("local x = 1");
        editor.config.english_layout_on_focus = true;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            editor.keyboard_layout_status(),
            KeyboardLayoutStatus::Active
        );
        assert_eq!(Native.current(), english);
        rig.frame(vec![], |_| {});
        assert_eq!(Native.current(), original);
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        drop(editor);
        assert_eq!(Native.current(), original);
        eprintln!(
            "native HKL: original={original:#x}, english={english:#x}; focus/hide/drop restored"
        );
    }

    #[test]
    fn enabling_during_ime_defers_until_commit_without_changing_bytes() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, _) = fake();
        rig.ctx().add_plugin(Coordinator(state));
        let mut editor = crate::CodeEditor::new("");
        editor.config.uppercase = crate::UppercaseMode::All;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "あ".into(),
                active_range_chars: Some(0..1),
            })],
            |ui| {
                editor.show(ui, "editor");
            },
        );
        editor.config.english_layout_on_focus = true;
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            editor.keyboard_layout_status(),
            KeyboardLayoutStatus::DeferredIme
        );
        assert_eq!(current.load(Ordering::SeqCst), 2);
        rig.frame(
            vec![egui::Event::Ime(egui::ImeEvent::Commit("abcあ".into()))],
            |ui| {
                editor.show(ui, "editor");
            },
        );
        assert_eq!(editor.text(), "abcあ");
        assert_eq!(
            editor.keyboard_layout_status(),
            KeyboardLayoutStatus::Active
        );
        assert_eq!(current.load(Ordering::SeqCst), 1);
        drop(editor);
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn ime_navigation_and_ignored_newlines_do_not_activate_layout_early() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, _) = fake();
        rig.ctx().add_plugin(Coordinator(state));
        let mut editor = crate::CodeEditor::new("");
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "abc".into(),
                active_range_chars: Some(0..3),
            })],
            |ui| {
                editor.show(ui, "editor");
            },
        );
        editor.config.english_layout_on_focus = true;
        for events in [
            egui_test_rig::ev::key(egui::Key::ArrowRight, egui::Modifiers::NONE),
            vec![egui::Event::Ime(egui::ImeEvent::Commit("\n".into()))],
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "\r".into(),
                active_range_chars: None,
            })],
        ] {
            rig.frame(events, |ui| {
                editor.show(ui, "editor");
            });
            assert_eq!(current.load(Ordering::SeqCst), 2);
            assert_eq!(
                editor.keyboard_layout_status(),
                KeyboardLayoutStatus::DeferredIme
            );
        }
        editor.config.search_enabled = false;
        rig.frame(
            egui_test_rig::ev::key(
                egui::Key::K,
                egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..egui::Modifiers::NONE
                },
            ),
            |ui| {
                editor.show(ui, "editor");
            },
        );
        assert_eq!(
            editor.keyboard_layout_status(),
            KeyboardLayoutStatus::Active
        );
        drop(editor);
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn nested_background_pass_preserves_outer_editor_registration() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, _) = fake();
        rig.ctx().add_plugin(Coordinator(state));
        let mut editor = crate::CodeEditor::new("");
        editor.config.english_layout_on_focus = true;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
            let mut input = rig.input_at(None, vec![]);
            let viewport = egui::ViewportId::from_hash_of("nested-background");
            input.viewport_id = viewport;
            input.focused = false;
            input
                .viewports
                .insert(viewport, egui::ViewportInfo::default());
            rig.run(input, |_| {});
        });
        assert_eq!(current.load(Ordering::SeqCst), 1);
        drop(editor);
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn background_viewport_does_not_release_the_focused_viewport_lease() {
        let rig = egui_test_rig::Rig::new([500.0, 400.0]).warmed_up();
        let (state, current, _) = fake();
        rig.ctx().add_plugin(Coordinator(state));
        let mut editor = crate::CodeEditor::new("");
        editor.config.english_layout_on_focus = true;
        let mut id = Id::NULL;
        rig.frame(vec![], |ui| {
            id = editor.show(ui, "editor").response.id;
        });
        rig.ctx().memory_mut(|m| m.request_focus(id));
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(current.load(Ordering::SeqCst), 1);
        let mut input = rig.input_at(None, vec![]);
        let background = egui::ViewportId::from_hash_of("background");
        input.viewport_id = background;
        input.focused = false;
        input
            .viewports
            .insert(background, egui::ViewportInfo::default());
        let mut other = crate::CodeEditor::new("other");
        other.config.english_layout_on_focus = true;
        rig.run(input, |ui| {
            other.show(ui, "editor");
        });
        drop(other);
        assert_eq!(current.load(Ordering::SeqCst), 1);
        rig.frame(vec![], |_| {});
        assert_eq!(current.load(Ordering::SeqCst), 2);
    }
}
