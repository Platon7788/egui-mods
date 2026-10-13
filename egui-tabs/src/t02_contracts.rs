//! Оракулы владения и независимых шрифтов: общий headless Rig.
use super::*;
use egui_test_rig::{ModifierSync, Rig, ev};

struct Item;
impl TabItem for Item {
    fn title(&self) -> &str {
        "Document"
    }
    fn badge(&self) -> Option<Badge> {
        Some(Badge::label(
            "WWWWWWWWWW",
            egui::Color32::from_rgb(80, 80, 80),
        ))
    }
}

#[test]
fn badge_family_replacement_remeasures_existing_tabs_like_fresh_tabs() {
    let rig = Rig::new([1000.0, 400.0]).warmed_up();
    let family = egui::FontFamily::Name("badge-test".into());
    let mut definitions = egui::FontDefinitions::default();
    definitions.families.insert(
        family.clone(),
        definitions.families[&egui::FontFamily::Proportional].clone(),
    );
    rig.ctx().set_fonts(definitions.clone());
    let mut tabs = TabControl::new("cached");
    tabs.config.badge_font = egui::FontId::new(20.0, family.clone());
    tabs.config.tab_max_width = 1000.0;
    tabs.add(Item);
    rig.frame(vec![], |ui| {
        tabs.show(ui);
    });
    let before = tabs.entries[0].f.width;
    definitions.families.insert(
        family,
        definitions.families[&egui::FontFamily::Monospace].clone(),
    );
    rig.ctx().set_fonts(definitions);
    let mut fresh = TabControl::with_config("fresh", tabs.config.clone());
    fresh.add(Item);
    rig.frame(vec![], |ui| {
        tabs.show(ui);
        fresh.show(ui);
    });
    let reference = fresh.entries[0].f.width;
    assert!(
        (before - reference).abs() > 1.0,
        "Шрифты должны реально различаться"
    );
    assert!(
        (tabs.entries[0].f.width - reference).abs() < 0.1,
        "Смена только badge-family не должна оставлять устаревшую ширину"
    );
}

#[test]
fn disabled_and_native_unfocused_strips_preserve_shortcut_events() {
    for native_focused in [true, false] {
        let rig = Rig::new([500.0, 200.0])
            .sync_modifiers(ModifierSync::FromKeys)
            .warmed_up();
        rig.set_focused(native_focused);
        let mut tabs = TabControl::new("guard");
        tabs.config.keyboard_shortcuts = true;
        let id = tabs.add(Item);
        rig.frame(vec![], |ui| {
            tabs.show(ui);
        });
        let modifiers = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        rig.frame(ev::key(Key::W, modifiers), |ui| {
            if native_focused {
                ui.disable();
            }
            let response = tabs.show(ui);
            assert!(response.actions().is_empty());
            assert!(ui.input(|i| i.events.iter().any(|e| matches!(
                e,
                egui::Event::Key {
                    key: Key::W,
                    pressed: true,
                    ..
                }
            ))));
        });
        assert!(tabs.get(id).is_some());
    }
}

#[test]
fn take_all_items_preserves_owners_without_callbacks_and_id_reuse() {
    struct Uncallable(u32);
    impl TabItem for Uncallable {
        fn title(&self) -> &str {
            panic!("callback при переносе")
        }
        fn is_pinned(&self) -> bool {
            panic!("callback при переносе")
        }
    }
    let mut tabs = TabControl::new("owners");
    let first = tabs.add(Uncallable(1));
    let last = tabs.add(Uncallable(2));
    let owners = tabs.take_all_items();
    assert_eq!(owners.iter().map(|v| v.0).collect::<Vec<_>>(), [1, 2]);
    assert!(tabs.is_empty());
    assert_eq!(tabs.active(), None);
    let next = tabs.add(Uncallable(3));
    assert!(next > last && last > first);
}
