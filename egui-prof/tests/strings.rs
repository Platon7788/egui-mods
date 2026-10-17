//! Строки панели: полнота переводов [`ProfStrings`], английская панель
//! без кириллицы во всех видах, никаких подписей мимо набора строк в коде
//! крейта.

mod common;

use egui::{Id, Ui};
use egui_prof::{MemoryTab, ProfConfig, ProfState, ProfStrings, ProfTheme, ProfView};
use egui_test_rig::{FrameOutput, Rig};
use prof_core::Capture;
use prof_core::analysis::synth::{SynthConfig, synth_capture};

fn cyrillic(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, '\u{0400}'..='\u{04FF}' | '\u{0500}'..='\u{052F}'))
}

#[test]
fn every_string_has_both_translations_and_english_has_no_cyrillic() {
    let (ru, en) = (ProfStrings::ru(), ProfStrings::en());
    let ru: Vec<_> = ru.iter().collect();
    let en: Vec<_> = en.iter().collect();
    assert_eq!(ru.len(), en.len());
    assert!(ru.len() > 250, "все строки панели в наборе: {}", ru.len());
    for ((name, r), (name_en, e)) in ru.iter().zip(&en) {
        assert_eq!(name, name_en);
        assert!(!r.is_empty(), "{name}: пустой русский");
        assert!(!e.is_empty(), "{name}: пустой английский");
        assert!(!cyrillic(e), "{name}: кириллица в английском: {e}");
    }
    // Русский набор — действительно русский (не копия английского).
    let russian = ru.iter().filter(|(_, r)| cyrillic(r)).count();
    assert!(russian * 10 > ru.len() * 8, "русских строк {russian}");
    assert_eq!(ProfStrings::default(), ProfStrings::ru());
}

#[test]
fn theme_builders_switch_only_the_strings() {
    let dark = ProfTheme::dark();
    assert_eq!(dark.strings, ProfStrings::ru());
    let en = ProfTheme::dark().english();
    assert_eq!(en.strings, ProfStrings::en());
    assert_eq!(en.bg, dark.bg, "цвета те же");
    let custom = ProfStrings {
        workspace_save: "Speichern…".into(),
        ..ProfStrings::en()
    };
    let t = ProfTheme::light().with_strings(custom.clone());
    assert_eq!(t.strings, custom);
    assert_eq!(t.strings.quoted("x"), "“x”");
    assert_eq!(ProfStrings::ru().quoted("x"), "«x»");
}

/// Кадры, пока фоновые расчёты не кончатся (тема — английская).
fn settle(
    rig: &Rig,
    cap: &Capture,
    cfg: &ProfConfig,
    theme: &ProfTheme,
    st: &mut ProfState,
) -> FrameOutput {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let draw = |dt: f64, st: &mut ProfState| {
        rig.frame_dt(dt, vec![], |ui: &mut Ui| {
            let _ = common::show_id(ui, Id::unique("strings"), cap, cfg, theme, st);
        })
    };
    let _ = draw(1.0 / 60.0, st);
    while st.analysis_busy() || !st.analysis_quiescent() {
        assert!(std::time::Instant::now() < deadline, "расчёт завис");
        std::thread::sleep(std::time::Duration::from_millis(2));
        let _ = draw(0.0, st);
    }
    // Ещё пара кадров: вид достроен по готовому расчёту.
    let _ = draw(0.0, st);
    draw(0.0, st)
}

#[test]
fn english_panel_paints_no_cyrillic_in_any_view() {
    let cap = synth_capture(&SynthConfig {
        frames: 60,
        memory: true,
        ..SynthConfig::default()
    });
    // Данные записи — латиница: всё кириллическое на экране было бы
    // подписью панели.
    for l in cap.locations() {
        assert!(!cyrillic(&l.name), "синтетика: {}", l.name);
    }
    let cfg = ProfConfig {
        live: false,
        ..ProfConfig::default()
    };
    let theme = ProfTheme::dark().english();
    let rig = Rig::new([1500.0, 1000.0]);
    let mut st = ProfState::new();
    st.set_paused(true);
    let _ = st.replace_baseline(Some((std::sync::Arc::new(cap.clone()), "base".into())));
    let mut seen = 0;
    for view in ProfView::ALL {
        st.set_view(view);
        let tabs: &[MemoryTab] = if view == ProfView::Memory {
            &MemoryTab::ALL
        } else {
            &[MemoryTab::Callsites]
        };
        for &tab in tabs {
            st.set_memory_tab(tab);
            let out = settle(&rig, &cap, &cfg, &theme, &mut st);
            let texts = out.texts();
            seen += texts.len();
            let bad: Vec<_> = texts.iter().filter(|t| cyrillic(t)).collect();
            assert!(bad.is_empty(), "{view:?}/{tab:?}: {bad:?}");
        }
    }
    assert!(seen > 200, "виды нарисованы: {seen} надписей");
    // Русская тема на том же — кириллица есть (проверка не пустая).
    let ru = ProfTheme::dark();
    st.set_view(ProfView::Memory);
    let out = settle(&rig, &cap, &cfg, &ru, &mut st);
    assert!(out.texts().iter().any(|t| cyrillic(t)));
}

/// Строковые литералы с кириллицей в коде крейта (без комментариев,
/// тестов и сообщений `assert!`/`expect`/`panic!`): подписи интерфейса
/// обязаны идти через [`ProfStrings`].
#[test]
fn ui_code_has_no_cyrillic_literals_outside_the_string_set() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == "strings.rs" || path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        let body = production_prefix(&src);
        for (i, line) in body.lines().enumerate() {
            let code = strip_comment(line);
            if [
                "assert",
                "panic!",
                "expect(",
                "unreachable!",
                "eprintln!",
                "println!",
            ]
            .iter()
            .any(|m| code.contains(m))
            {
                continue;
            }
            for lit in literals(code) {
                if cyrillic(lit) {
                    bad.push(format!("{name}:{}: {lit}", i + 1));
                }
            }
        }
    }
    assert!(bad.is_empty(), "подписи мимо ProfStrings: {bad:#?}");
}

/// Локальные test-only поля/методы не обрезают последующий production-код.
/// Пропускаем только завершающий модуль тестов, а не первое cfg(test).
fn production_prefix(src: &str) -> &str {
    let marker = "#[cfg(test)]";
    let end = src
        .match_indices(marker)
        .find_map(|(offset, _)| {
            src[offset + marker.len()..]
                .trim_start()
                .starts_with("mod ")
                .then_some(offset)
        })
        .unwrap_or(src.len());
    &src[..end]
}

#[test]
fn scanner_skips_only_the_real_test_module() {
    let source = r#"struct Jobs { #[cfg(test)] fail: bool }
#[cfg(test)] fn injected_failure() {}
fn actual_ui() { let caption = "Видимая строка"; }
#[cfg(test)]
mod tests { fn fixture() { let text = "Тестовая строка"; } }
"#;
    let body = production_prefix(source);
    assert!(
        body.contains("Видимая строка"),
        "test-only поля не скрывают подписи UI"
    );
    assert!(!body.contains("Тестовая строка"));
    assert_eq!(production_prefix("fn normal() {}"), "fn normal() {}");
}

/// Строка без комментария `//` (вне литералов).
fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        match c {
            '"' if prev != '\\' => in_str = !in_str,
            '/' if !in_str && line[i..].starts_with("//") => return &line[..i],
            _ => {}
        }
        prev = if prev == '\\' && c == '\\' { ' ' } else { c };
    }
    line
}

/// Тела строковых литералов строки (без экранирования — для поиска
/// кириллицы достаточно).
fn literals(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        if c == '"' && prev != '\\' {
            match start.take() {
                Some(s) => out.push(&line[s..i]),
                None => start = Some(i + 1),
            }
        }
        prev = if prev == '\\' && c == '\\' { ' ' } else { c };
    }
    out
}
