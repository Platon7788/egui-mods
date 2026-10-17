//! Воспроизводимый пилот полного headless UI пути. Замеры не являются тестом
//! аппаратно-независимого SLA и запускаются отдельно от обязательного gate.

use code_editor::CodeEditor;
use egui::{Event, FontId, Id, ScrollArea, TextEdit};
use egui_test_rig::Rig;
use std::{hint::black_box, time::Instant};

struct Sample {
    cold: f64,
    idle: Vec<f64>,
    focused: Vec<f64>,
    edit: Vec<f64>,
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn measure(mut render: impl FnMut(&Rig, Vec<Event>) -> Id) -> Sample {
    let rig = Rig::new([700.0, 450.0]).warmed_up();
    let start = Instant::now();
    let id = render(&rig, vec![]);
    let cold = ms(start);
    for _ in 0..3 {
        render(&rig, vec![]);
    }
    let mut sample = Sample {
        cold,
        idle: Vec::new(),
        focused: Vec::new(),
        edit: Vec::new(),
    };
    for _ in 0..12 {
        let start = Instant::now();
        render(&rig, vec![]);
        sample.idle.push(ms(start));
    }
    rig.ctx().memory_mut(|m| m.request_focus(id));
    for _ in 0..12 {
        let start = Instant::now();
        render(&rig, vec![]);
        sample.focused.push(ms(start));
    }
    for _ in 0..5 {
        let start = Instant::now();
        render(&rig, vec![Event::Text("x".into())]);
        sample.edit.push(ms(start));
    }
    sample
}

#[test]
#[ignore = "замер зависит от хоста и запускается отдельно с --ignored --nocapture"]
fn paired_textedit_and_editor() {
    println!(
        "lines,round,implementation,cold_ms,idle_median_ms,focused_median_ms,edit_median_ms,idle_max_ms"
    );
    for lines in [200, 2000, 10_000] {
        let source = (0..lines)
            .map(|i| format!("let value_{i} = {i}; // Привет\n"))
            .collect::<String>();
        // AB/BA порядок снижает влияние прогрева/нагрузки на один вариант.
        for (round, order) in [(0, [false, true]), (1, [true, false])] {
            for custom in order {
                let mut sample = if custom {
                    let mut editor = CodeEditor::new(source.clone());
                    let result = measure(|rig, events| {
                        let mut id = None;
                        rig.frame(events, |ui| {
                            let output = editor.show(ui, "editor");
                            id = Some(output.response.id);
                            black_box(output);
                        });
                        id.unwrap()
                    });
                    assert_eq!(
                        editor.highlight_builds(),
                        6,
                        "перестройка только при пяти реальных правках"
                    );
                    result
                } else {
                    let mut text = source.clone();
                    measure(|rig, events| {
                        let mut id = None;
                        rig.frame(events, |ui| {
                            ScrollArea::both()
                                .auto_shrink([false, false])
                                .max_height(430.0)
                                .show(ui, |ui| {
                                    let output = TextEdit::multiline(&mut text)
                                        .code_editor()
                                        .font(FontId::monospace(14.0))
                                        .id(Id::unique("baseline"))
                                        .desired_width(f32::INFINITY)
                                        .cursor_at_end(false)
                                        .show(ui);
                                    id = Some(output.response.id);
                                    black_box(output);
                                });
                        });
                        id.unwrap()
                    })
                };
                let max = sample.idle.iter().copied().fold(0.0, f64::max);
                println!(
                    "{lines},{round},{},{:.3},{:.3},{:.3},{:.3},{max:.3}",
                    if custom { "editor" } else { "textedit" },
                    sample.cold,
                    median(&mut sample.idle),
                    median(&mut sample.focused),
                    median(&mut sample.edit)
                );
            }
        }
    }
}

fn median_of(mut values: Vec<f64>) -> f64 {
    median(&mut values)
}

/// Документ около 1 MB: задержка нажатия клавиши, программной правки и
/// обращений хоста за кадр. Запуск: `cargo test -p code-editor --release
/// --test performance -- --ignored --nocapture megabyte`.
#[test]
#[ignore = "замер зависит от хоста; запускать в release с --ignored --nocapture"]
fn megabyte_document_latency() {
    let source = (0..24_000)
        .map(|i| format!("let value_{i:05} = {i:05}; // Привет\n"))
        .collect::<String>();
    println!("document: {} bytes, 24000 lines", source.len());
    let mut editor = CodeEditor::new(source);
    let rig = Rig::new([700.0, 450.0]).warmed_up();
    let mut id = Id::NULL;
    let start = Instant::now();
    rig.frame(vec![], |ui| {
        id = editor.show(ui, "editor").response.id;
    });
    println!("cold first frame: {:.1} ms", ms(start));
    editor.goto(12_000, 5);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
    }
    let mut idle = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        idle.push(ms(start));
    }
    println!("idle frame median: {:.2} ms", median_of(idle));
    let builds = editor.highlight_builds();
    let mut keys = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        rig.frame(vec![Event::Text("x".into())], |ui| {
            editor.show(ui, "editor");
        });
        keys.push(ms(start));
    }
    println!(
        "keystroke frame median: {:.2} ms (max {:.2}), highlight builds: {}",
        median_of(keys.clone()),
        keys.iter().copied().fold(0.0, f64::max),
        editor.highlight_builds() - builds
    );
    let mut programmatic = Vec::new();
    for i in 0..30 {
        let start = Instant::now();
        let at = editor.text().len() / 2;
        editor
            .edit(at..at, if i % 2 == 0 { "y" } else { "z" })
            .unwrap();
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        programmatic.push(ms(start));
    }
    println!(
        "programmatic edit+frame median: {:.2} ms",
        median_of(programmatic)
    );
    editor.goto(23_000, 0);
    let start = Instant::now();
    for _ in 0..200 {
        black_box(editor.selected_text());
        black_box(editor.cursor());
    }
    println!(
        "selected_text+cursor (cursor near the end): {:.3} ms/call",
        ms(start) / 200.0
    );
}
