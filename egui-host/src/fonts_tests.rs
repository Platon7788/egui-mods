use super::*;
use egui::{Color32, FontFamily, FontId};
use egui_test_rig::Rig;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "egui-host-fonts-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_invalid_empty_and_oversized_fonts_report_without_installing() {
    let dir = Fixture::new();
    std::fs::write(dir.0.join("msyh.ttc"), b"not an OpenType font").unwrap();
    std::fs::write(dir.0.join("msjh.ttc"), []).unwrap();
    let oversized = std::fs::File::create(dir.0.join("YuGothR.ttc")).unwrap();
    oversized.set_len(MAX_FILE_BYTES as u64 + 1).unwrap();
    drop(oversized);
    let loaded = SystemFontFallbacks::load_from_directory(&dir.0);
    assert!(loaded.report.loaded.is_empty());
    assert_eq!(loaded.report.missing, CJK_PROBE);
    assert_eq!(loaded.report.skipped.len(), CANDIDATES.len());
    assert_eq!(loaded.report.retained_bytes, 0);
    let rig = Rig::new([640.0, 480.0]).warmed_up();
    let before = rig.ctx().fonts(|f| f.definitions().clone());
    loaded.install(rig.ctx());
    rig.frame(vec![], |ui| {
        ui.label("Пакет without font pack");
    });
    assert_eq!(rig.ctx().fonts(|f| f.definitions().clone()), before);
}

#[test]
fn a_parseable_latin_font_does_not_silently_claim_cjk_support() {
    let dir = Fixture::new();
    let defs = egui::FontDefinitions::default();
    let font = &defs.font_data[&defs.families[&FontFamily::Monospace][0]];
    std::fs::write(dir.0.join("msyh.ttc"), font.font.as_ref()).unwrap();
    let loaded = SystemFontFallbacks::load_from_directory(&dir.0);
    assert!(loaded.report.loaded.is_empty());
    assert_eq!(loaded.report.missing, CJK_PROBE);
    assert!(
        loaded.report.skipped[0]
            .reason
            .contains("Нет новых символов")
    );
}

#[test]
fn bounded_read_accepts_exact_limit_and_rejects_one_byte_more() {
    let dir = Fixture::new();
    let path = dir.0.join("test.ttf");
    std::fs::write(&path, [1, 2, 3]).unwrap();
    let mut read = 0;
    assert_eq!(read_bounded(&path, 3, &mut read).unwrap(), [1, 2, 3]);
    assert_eq!(read, 3);
    assert!(read_bounded(&path, 2, &mut read).is_err());
    assert_eq!(read, 3, "метаданные отклоняются до чтения");
}

#[test]
fn installed_fonts_preserve_primary_and_custom_families_and_render_reported_coverage() {
    let loaded = SystemFontFallbacks::load();
    let report = loaded.report().clone();
    assert!(report.retained_bytes <= MAX_RETAINED_BYTES);
    eprintln!("System fallback report: {report:?}");
    let mut defs = egui::FontDefinitions::default();
    let custom = FontFamily::Name("test-icons".into());
    defs.families.insert(
        custom.clone(),
        defs.families[&FontFamily::Monospace].clone(),
    );
    let rig = Rig::new([640.0, 480.0]).warmed_up();
    rig.ctx().set_fonts(defs.clone());
    rig.frame(vec![], |ui| {
        ui.label("init");
    });
    loaded.install(rig.ctx());
    rig.frame(vec![], |ui| {
        ui.label(CJK_PROBE);
    });
    rig.ctx().fonts_mut(|fonts| {
        assert_eq!(
            fonts.definitions().families[&custom],
            defs.families[&custom]
        );
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            assert!(fonts.definitions().families[&family].starts_with(&defs.families[&family]));
            for (name, data) in &defs.font_data {
                assert_eq!(fonts.definitions().font_data[name], *data);
            }
            let id = FontId::new(14.0, family);
            let missing = fonts
                .layout_no_wrap("\u{10ffff}".into(), id.clone(), Color32::WHITE)
                .rows[0]
                .glyphs[0]
                .uv_rect;
            for ch in CJK_PROBE
                .chars()
                .filter(|&c| !report.missing.contains(c))
                .chain("ПакетABC".chars())
            {
                let g = fonts.layout_no_wrap(ch.to_string(), id.clone(), Color32::WHITE);
                assert!(!g.rows[0].glyphs[0].uv_rect.is_nothing(), "empty {ch}");
                assert_ne!(g.rows[0].glyphs[0].uv_rect, missing, "replacement {ch}");
            }
        }
    });
}
