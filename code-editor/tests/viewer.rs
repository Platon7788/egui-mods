//! Просмотр: геометрия, прокрутка без каретки, загрузка с сохранением вида
//! и эталон «нулевого влияния» новых возможностей на прежние пути.

use code_editor::{
    CodeEditor, Language, LineAlign, LineState, LoadOptions, SyntaxDefinition, ViewMode,
    token::{Token, TokenKind},
};
use egui::{Key, Modifiers, Shape};
use egui_test_rig::{FrameOutput, ModifierSync, Rig, ev};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn rig() -> Rig {
    Rig::new([700.0, 450.0])
        .warmed_up()
        .sync_modifiers(ModifierSync::FromKeysAndPointer)
}

/// Стенд без синхронизации модификаторов: её событие будит egui каждый кадр,
/// и проверка перерисовок теряет смысл.
fn quiet_rig() -> Rig {
    Rig::new([700.0, 450.0]).warmed_up()
}

/// Документ 2000 строк: Rust с комментариями, строками, UTF-8, табом и CRLF.
fn document_2000() -> String {
    let mut text = String::new();
    for i in 0..2000 {
        match i % 5 {
            0 => text.push_str(&format!("fn f{i}(x: u32) -> u32 {{ x + {i} }}\n")),
            1 => text.push_str(&format!("\t// Привет, 世界 {i}\r\n")),
            2 => text.push_str(&format!("let s{i} = \"строка {i}\"; /* блок\n")),
            3 => text.push_str(&format!("   конец */ let v = [{i}; 4];\n")),
            _ if i % 20 == 4 => {
                let long = "длинная строка ".repeat(8);
                text.push_str(&format!("let long{i} = \"{long}\";\n"));
            }
            _ => text.push('\n'),
        }
    }
    text
}

/// `DefaultHasher`, у которого `usize` и `isize` занимают 64 бита на любой
/// цели: эталоны сняты на x86-64.
#[derive(Default)]
struct WideHasher(DefaultHasher);

impl Hasher for WideHasher {
    fn finish(&self) -> u64 {
        self.0.finish()
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0.write(bytes);
    }
    fn write_usize(&mut self, n: usize) {
        self.0.write_u64(n as u64);
    }
    fn write_isize(&mut self, n: isize) {
        self.0.write_i64(n as i64);
    }
}

/// Отпечаток кадра: число фигур и хэш их вида (клип, вид фигуры, границы,
/// позиция/текст/цвет для текста, заливка для прямоугольников и кругов).
/// `DefaultHasher::new()` детерминирован в пределах одной версии Rust.
fn fingerprint(output: &FrameOutput) -> (usize, u64) {
    fn rect(h: &mut WideHasher, r: egui::Rect) {
        for v in [r.min.x, r.min.y, r.max.x, r.max.y] {
            v.to_bits().hash(h);
        }
    }
    let shapes = output.flat_clipped();
    let mut h = WideHasher::default();
    for (clip, shape) in &shapes {
        rect(&mut h, *clip);
        std::mem::discriminant(shape).hash(&mut h);
        rect(&mut h, shape.visual_bounding_rect());
        match shape {
            Shape::Text(t) => {
                t.pos.x.to_bits().hash(&mut h);
                t.pos.y.to_bits().hash(&mut h);
                t.galley.text().len().hash(&mut h);
                t.galley.rows.len().hash(&mut h);
                t.fallback_color.hash(&mut h);
            }
            Shape::Rect(r) => r.fill.hash(&mut h),
            Shape::Circle(c) => c.fill.hash(&mut h),
            _ => {}
        }
    }
    (shapes.len(), h.finish())
}

/// Прогон сценария: на каждый кадр — «метка: фигуры хэш сборки перерисовка».
fn baseline_run(read_only: bool, wrap: bool) -> Vec<String> {
    let rig = quiet_rig();
    let mut editor = CodeEditor::new(document_2000());
    editor.config.language = Language::Rust;
    editor.config.read_only = read_only;
    editor.config.word_wrap = wrap;
    let mut log = Vec::new();
    let mut id = None;
    let mut record = |label: &str, output: &FrameOutput, editor: &CodeEditor| {
        let (count, hash) = fingerprint(output);
        let repaint = output.repaint_delay().as_millis().min(u128::from(u32::MAX));
        log.push(format!(
            "{label}: {count} {hash:016x} {} {repaint}",
            editor.highlight_builds()
        ));
    };
    for frame in 0..40 {
        let out = rig.frame(vec![], |ui| {
            id = Some(editor.show(ui, "editor").response.id);
        });
        if matches!(frame, 0 | 1 | 39) {
            record(&format!("idle{frame}"), &out, &editor);
        }
    }
    rig.ctx().memory_mut(|m| m.request_focus(id.unwrap()));
    editor.goto(1000, 4);
    for frame in 0..4 {
        let out = rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        record(&format!("goto{frame}"), &out, &editor);
    }
    let out = rig.frame(ev::text("x"), |ui| {
        editor.show(ui, "editor");
    });
    record("type", &out, &editor);
    editor.search.open = true;
    editor.search.query = "let".into();
    for frame in 0..2 {
        let out = rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        record(&format!("search{frame}"), &out, &editor);
    }
    let out = rig.frame(ev::key(Key::ArrowDown, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    record("down", &out, &editor);
    let out = rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    record("focused-idle", &out, &editor);
    rig.ctx().memory_mut(|m| m.surrender_focus(id.unwrap()));
    let out = rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    record("blurred-idle", &out, &editor);
    log
}

/// Эталон снят на коде до этапа 2 (геометрия, прокрутка без каретки,
/// загрузка с сохранением вида). Новые возможности выключены — кадры
/// editable и read-only путей обязаны совпадать с ним побитово.
///
/// Переснят 01.12.2026 при переходе на egui 0.38 (код редактора не менялся): у
/// стокового `TextEdit::singleline` (строка поиска) рамка на 1 px выше и текст на
/// 0.2 px правее (кадры с открытой строкой поиска и всё ниже неё), бегунок
/// `ScrollArea` смещён на тысячные доли пикселя, а в переходном кадре прокрутки
/// к концу — на 1 px; прочие расхождений не дали, кадры покоя interaction-сценария
/// совпали побитово (сверено пофигурным дампом против egui 0.37 на HEAD e13223c).
#[test]
fn zero_impact_baseline_without_new_features() {
    let mut actual = Vec::new();
    for (read_only, wrap) in [(false, false), (true, false), (false, true)] {
        actual.push(format!("== read_only={read_only} wrap={wrap}"));
        actual.extend(baseline_run(read_only, wrap));
    }
    let expected: &[&str] = &[
        "== read_only=false wrap=false",
        "idle0: 35 27314810960def08 1 0",
        "idle1: 39 a64faa464a0b92ba 1 0",
        "idle39: 39 a64faa464a0b92ba 1 4294967295",
        "goto0: 40 5fc769bc1bc92b3f 1 0",
        "goto1: 41 14d51478037d0362 1 0",
        "goto2: 42 1d6dc3e457c4b58b 1 0",
        "goto3: 42 b4d6ca4bd6fab47e 1 0",
        "type: 42 5d85c63e0de23f7e 2 0",
        "search0: 72 e5b8fcb4fe2f2f05 2 0",
        "search1: 72 103af8ce4ede5064 2 0",
        "down: 73 43ace8cf2d5c72ba 2 0",
        "focused-idle: 70 d455c86d60c597ab 2 500",
        "blurred-idle: 69 eb64d4116af1d0f5 2 4294967295",
        "== read_only=true wrap=false",
        "idle0: 35 27314810960def08 1 0",
        "idle1: 39 a64faa464a0b92ba 1 0",
        "idle39: 39 a64faa464a0b92ba 1 4294967295",
        "goto0: 40 5fc769bc1bc92b3f 1 0",
        "goto1: 41 14d51478037d0362 1 0",
        "goto2: 42 1d6dc3e457c4b58b 1 0",
        "goto3: 42 b4d6ca4bd6fab47e 1 0",
        "type: 41 4c3ed8977531a4e3 1 0",
        "search0: 71 05f09e3fa0cff25b 1 0",
        "search1: 71 9251655e9b8a59cd 1 0",
        "down: 72 565156571b02a477 1 0",
        "focused-idle: 70 20b719929569becd 1 4294967295",
        "blurred-idle: 69 6959743f63de31c8 1 4294967295",
        "== read_only=false wrap=true",
        "idle0: 32 3c739d837b86d1ed 1 0",
        "idle1: 34 ce112098b10785a2 1 0",
        "idle39: 34 ce112098b10785a2 1 4294967295",
        "goto0: 35 f2b7b343a8569390 1 0",
        "goto1: 37 6b1002c4efb23ec7 1 0",
        "goto2: 38 5d55675178ae5545 1 0",
        "goto3: 38 e6e7bc6b63feec15 1 0",
        "type: 40 b539db066e736448 2 0",
        "search0: 68 b1496bca886ac766 2 0",
        "search1: 69 c9f5d15a3afab1dd 2 0",
        "down: 67 9c42740aed0ef54b 2 0",
        "focused-idle: 66 a2475d2bb5649761 2 500",
        "blurred-idle: 65 3933b2dc628c0447 2 4294967295",
    ];
    assert_eq!(actual, expected, "\n{}", actual.join("\n"));
}

/// Прогон мыши и клавиш при выключенных новых возможностях: на каждый шаг —
/// «метка: фигуры хэш сборки перерисовка каретка длина-выделения копия».
fn interaction_run(read_only: bool, wrap: bool) -> Vec<String> {
    let rig = quiet_rig();
    let mut editor = CodeEditor::new(document_2000());
    editor.config.language = Language::Rust;
    editor.config.read_only = read_only;
    editor.config.word_wrap = wrap;
    let mut log = Vec::new();
    let mut rect = egui::Rect::NOTHING;
    let mut gutter = egui::Rect::NOTHING;
    for _ in 0..3 {
        rig.frame(vec![], |ui| {
            let o = editor.show(ui, "editor");
            rect = o.text_rect;
            gutter = o.gutter_rect;
        });
    }
    let at = |dx: f32, dy: f32| rect.min + egui::vec2(dx, dy);
    let steps: Vec<(&str, Vec<egui::Event>, usize)> = vec![
        ("hover", vec![egui::Event::PointerMoved(at(80.0, 40.0))], 30),
        ("click", ev::click(at(80.0, 40.0), Modifiers::NONE), 0),
        ("click-idle", vec![], 30),
        (
            "shift-click",
            ev::click(at(150.0, 90.0), Modifiers::SHIFT),
            0,
        ),
        ("copy", vec![egui::Event::Copy], 0),
        (
            "double",
            ev::double_click(at(40.0, 8.0), Modifiers::NONE),
            0,
        ),
        ("double-idle", vec![], 30),
        (
            "right",
            ev::right_click(at(120.0, 60.0), Modifiers::NONE),
            0,
        ),
        ("right-idle", vec![], 30),
        ("refocus", ev::click(at(60.0, 120.0), Modifiers::NONE), 0),
        (
            "wheel",
            vec![ev::wheel(egui::vec2(0.0, -200.0), Modifiers::NONE)],
            0,
        ),
        ("wheel-idle", vec![], 30),
        ("pagedown", ev::key(Key::PageDown, Modifiers::NONE), 0),
        ("shift-down", ev::key(Key::ArrowDown, Modifiers::SHIFT), 0),
        ("enter", ev::key(Key::Enter, Modifiers::NONE), 0),
        ("letter", ev::key(Key::N, Modifiers::NONE), 0),
        ("ctrl-a", ev::key(Key::A, COMMAND), 0),
        ("copy-all", vec![egui::Event::Copy], 0),
        ("copy-all2", vec![egui::Event::Copy], 0),
        ("escape", ev::key(Key::Escape, Modifiers::NONE), 0),
        (
            "gutter",
            ev::click(
                gutter.min + egui::vec2(gutter.width() - 6.0, 40.0),
                Modifiers::NONE,
            ),
            0,
        ),
        ("gutter-idle", vec![], 30),
        ("leave", vec![egui::Event::PointerGone], 30),
    ];
    for (label, events, settle) in steps {
        let mut out = rig.frame(events, |ui| {
            editor.show(ui, "editor");
        });
        if settle > 0 {
            out = rig.settle(settle, |ui| {
                editor.show(ui, "editor");
            });
        }
        let (count, hash) = fingerprint(&out);
        let repaint = out.repaint_delay().as_millis().min(u128::from(u32::MAX));
        let copied = out.copied_text().map_or(0, |t| t.len());
        log.push(format!(
            "{label}: {count} {hash:016x} {} {repaint} {:?} {} {copied}",
            editor.highlight_builds(),
            editor.cursor(),
            editor.selected_text().len(),
        ));
    }
    log
}

/// Эталон взаимодействий снят на коде до волны (HEAD 90f8428) тем же
/// сценарием: клики, Shift-клик, двойной и правый клик, колесо, клавиши,
/// копирование всего документа, Esc, клик по gutter — при выключенных новых
/// возможностях кадры, каретка, выделение и копия совпадают побитово.
///
/// Переснят 01.12.2026 при переходе на egui 0.38 (код редактора не менялся): у
/// стокового `TextEdit::singleline` (строка поиска) рамка на 1 px выше и текст на
/// 0.2 px правее, бегунок `ScrollArea` смещён на тысячные доли пикселя, а в
/// переходном кадре прокрутки к концу — на 1 px; кадры покоя совпали побитово
/// (сверено пофигурным дампом против egui 0.37 на HEAD e13223c).
#[test]
fn zero_impact_interaction_baseline_without_new_features() {
    let mut actual = Vec::new();
    for (read_only, wrap) in [(false, false), (true, false), (false, true)] {
        actual.push(format!("== read_only={read_only} wrap={wrap}"));
        actual.extend(interaction_run(read_only, wrap));
    }
    let expected: &[&str] = &[
        "== read_only=false wrap=false",
        "hover: 39 7e241d2f3113d8be 1 4294967295 (0, 0) 0 0",
        "click: 40 15b6d8563a8af5ba 1 0 (0, 0) 0 0",
        "click-idle: 40 ef5e1bd3fc7fc10b 1 483 (2, 10) 0 0",
        "shift-click: 41 fe3c8e4896438d87 1 0 (2, 10) 0 0",
        "copy: 41 09e20764e9e90377 1 0 (5, 18) 0 0",
        "double: 41 a8cbf947b713e609 1 0 (5, 18) 0 0",
        "double-idle: 40 6b402c05d5abfcdd 1 483 (0, 30) 30 0",
        "right: 41 512034dbee5354ae 1 0 (0, 30) 30 0",
        "right-idle: 40 eaeb25c6a66b70ef 1 483 (3, 14) 0 0",
        "refocus: 41 a1c95fd8283ac87e 1 0 (3, 14) 0 0",
        "wheel: 42 1c57441107b69069 1 0 (7, 7) 0 0",
        "wheel-idle: 41 ee4d6db23a86f8f9 1 466 (7, 7) 0 0",
        "pagedown: 41 ee4d6db23a86f8f9 1 0 (7, 7) 0 0",
        "shift-down: 42 1fe0e9be905c1167 1 0 (8, 7) 43 0",
        "enter: 42 48ad709c1ae4fd2a 2 0 (8, 0) 0 0",
        "letter: 42 b5708c03188e336b 2 0 (8, 0) 0 0",
        "ctrl-a: 42 91f8ffec734a215c 2 0 (2000, 0) 82770 0",
        "copy-all: 43 414aff04d95cc27b 2 0 (2000, 0) 82770 82770",
        "copy-all2: 43 a0f3cf11806dafac 2 0 (2000, 0) 82770 82770",
        "escape: 40 24494c636f7aa6a4 2 0 (2000, 0) 82770 0",
        "gutter: 41 81dd6379691adbdd 2 0 (2000, 0) 82770 0",
        "gutter-idle: 41 4dc577173be8cc06 2 4294967295 (2000, 0) 82770 0",
        "leave: 41 4dc577173be8cc06 2 4294967295 (2000, 0) 82770 0",
        "== read_only=true wrap=false",
        "hover: 39 7e241d2f3113d8be 1 4294967295 (0, 0) 0 0",
        "click: 39 7e241d2f3113d8be 1 0 (0, 0) 0 0",
        "click-idle: 40 ef5e1bd3fc7fc10b 1 4294967295 (2, 10) 0 0",
        "shift-click: 40 ef5e1bd3fc7fc10b 1 0 (2, 10) 0 0",
        "copy: 40 d5b958d444f574e0 1 0 (5, 18) 0 0",
        "double: 40 d5b958d444f574e0 1 0 (5, 18) 0 0",
        "double-idle: 40 6b402c05d5abfcdd 1 4294967295 (0, 30) 30 0",
        "right: 40 6b402c05d5abfcdd 1 0 (0, 30) 30 0",
        "right-idle: 40 eaeb25c6a66b70ef 1 4294967295 (3, 14) 0 0",
        "refocus: 40 eaeb25c6a66b70ef 1 0 (3, 14) 0 0",
        "wheel: 41 03500b675aa451b0 1 0 (7, 7) 0 0",
        "wheel-idle: 41 ee4d6db23a86f8f9 1 4294967295 (7, 7) 0 0",
        "pagedown: 41 ee4d6db23a86f8f9 1 0 (7, 7) 0 0",
        "shift-down: 41 1fcb71aefc17f480 1 0 (8, 7) 43 0",
        "enter: 41 24223c673fdb3538 1 0 (7, 7) 0 0",
        "letter: 41 13389ed56bab6c0f 1 0 (7, 7) 0 0",
        "ctrl-a: 42 7553ae103cf9b208 1 0 (2000, 0) 82812 0",
        "copy-all: 41 70f2a8e3841f90fd 1 0 (2000, 0) 82812 82812",
        "copy-all2: 41 af7e757929a34c78 1 0 (2000, 0) 82812 82812",
        "escape: 41 59f19a92a4ae6ffc 1 0 (2000, 0) 82812 0",
        "gutter: 40 90d594e12a256c17 1 0 (2000, 0) 82812 0",
        "gutter-idle: 40 13ff549356d27b24 1 4294967295 (2000, 0) 82812 0",
        "leave: 40 13ff549356d27b24 1 4294967295 (2000, 0) 82812 0",
        "== read_only=false wrap=true",
        "hover: 34 bcb178ef81baacb3 1 4294967295 (0, 0) 0 0",
        "click: 35 40c73c79a6e076cf 1 0 (0, 0) 0 0",
        "click-idle: 35 c625ad3330e75b2f 1 483 (2, 10) 0 0",
        "shift-click: 36 498e850247599dfd 1 0 (2, 10) 0 0",
        "copy: 36 3b435ce3d3b230eb 1 0 (4, 91) 0 0",
        "double: 36 de696501a5f85695 1 0 (4, 91) 0 0",
        "double-idle: 35 79da8f6395274560 1 483 (0, 30) 30 0",
        "right: 36 dccbc134642ce72d 1 0 (0, 30) 30 0",
        "right-idle: 35 615e4b26b28a94b4 1 483 (3, 14) 0 0",
        "refocus: 36 abec2f459d96cf2e 1 0 (3, 14) 0 0",
        "wheel: 37 202b0b6d0371cb98 1 0 (6, 4) 0 0",
        "wheel-idle: 37 49aff90c294ba933 1 466 (6, 4) 0 0",
        "pagedown: 37 49aff90c294ba933 1 0 (6, 4) 0 0",
        "shift-down: 38 92648005031f7193 1 0 (7, 7) 31 0",
        "enter: 38 c63dde13c3bb3c0a 2 0 (7, 0) 0 0",
        "letter: 39 4b2eab0de95991b6 2 0 (7, 0) 0 0",
        "ctrl-a: 39 0e5195a31ba2153c 2 0 (2000, 0) 82782 0",
        "copy-all: 40 d62c87380fdb32e3 2 0 (2000, 0) 82782 82782",
        "copy-all2: 39 4035d8151634e9f0 2 0 (2000, 0) 82782 82782",
        "escape: 36 54d7b23f8c90277c 2 0 (2000, 0) 82782 0",
        "gutter: 38 c12e770cfc1ea932 2 0 (2000, 0) 82782 0",
        "gutter-idle: 37 f21021b72e6dcda0 2 4294967295 (2000, 0) 82782 0",
        "leave: 37 f21021b72e6dcda0 2 4294967295 (2000, 0) 82782 0",
    ];
    assert_eq!(
        actual,
        expected,
        "
{}",
        actual.join(
            "
"
        )
    );
}

// ---------------------------------------------------------------- геометрия

/// Склейка, которую TextEdit нарисовал для документа, и её позиция.
fn painted(output: &FrameOutput, text: &str) -> (egui::Pos2, Arc<egui::Galley>) {
    output
        .galleys()
        .into_iter()
        .find(|(_, g)| g.text() == text)
        .expect("галлея документа нарисована")
}

/// Байт → индекс символа документа.
fn char_of(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// Конец содержимого строки, начинающейся в `start` (без `\r\n`/`\n`).
fn content_end(text: &str, start: usize) -> usize {
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    if text[..end].ends_with('\r') {
        end - 1
    } else {
        end
    }
}

/// Оракул — нарисованная склейка TextEdit (`pos_from_cursor`/
/// `cursor_from_pos`): для каждого байта видимых строк прямоугольник
/// символа начинается там же, где каретка штатной галлеи, а центр символа
/// возвращает его байт.
fn assert_geometry_matches_text_edit(editor: &CodeEditor, output: &FrameOutput) {
    let text = editor.text();
    let geometry = editor.geometry();
    let (pos, galley) = painted(output, text);
    let lines = geometry.visible_lines();
    assert!(!lines.is_empty());
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    for line in lines {
        let start = starts[line];
        let end = content_end(text, start);
        for (local, ch) in text[start..end].char_indices().chain([(end - start, '\n')]) {
            let byte = start + local;
            let rect = geometry.offset_to_rect(byte).expect("видимая строка");
            let cursor = egui::text::CCursor {
                index: char_of(text, byte).into(),
                prefer_next_row: byte < end,
            };
            let expected = galley.pos_from_cursor(cursor).translate(pos.to_vec2());
            assert_eq!(rect.min, expected.min, "byte {byte} {ch:?} in {text:?}");
            assert_eq!(rect.height(), expected.height(), "byte {byte}");
            if byte == end {
                assert_eq!(rect.width(), 0.0, "конец содержимого строки {line}");
                continue;
            }
            // Внутри многобайтного символа — тот же прямоугольник.
            for inner in 1..ch.len_utf8() {
                assert_eq!(geometry.offset_to_rect(byte + inner), Some(rect));
            }
            // Точка в левой четверти символа: середина глифа у egui уже
            // относится к следующей позиции каретки.
            let probe = egui::pos2(rect.left() + rect.width() / 4.0, rect.center().y);
            if rect.width() <= 0.0 || !geometry.text_clip().contains(probe) {
                continue;
            }
            assert_eq!(geometry.pos_to_offset(probe), Some(byte), "{ch:?}");
            let oracle = galley.cursor_from_pos(probe - pos);
            let oracle_byte = text
                .char_indices()
                .nth(oracle.index.0)
                .map_or(text.len(), |(b, _)| b);
            assert_eq!(oracle_byte, byte, "оракул TextEdit для {ch:?}");
        }
    }
}

#[test]
fn geometry_matches_text_edit_for_utf8_crlf_tab_and_wrap() {
    let wrapped = "перенос ".repeat(30);
    let text = format!("fn main() {{\r\n\tlet s = \"Привет, 世界 🙂\";\r\n{wrapped}\nx\t= 1;\n\n");
    for wrap in [false, true] {
        for read_only in [false, true] {
            let rig = Rig::new([420.0, 450.0]).warmed_up();
            let mut editor = CodeEditor::new(text.as_str());
            editor.config.word_wrap = wrap;
            editor.config.read_only = read_only;
            let mut out = rig.frame(vec![], |ui| {
                editor.show(ui, "editor");
            });
            for _ in 0..2 {
                out = rig.frame(vec![], |ui| {
                    let output = editor.show(ui, "editor");
                    assert_eq!(output.view, ViewMode::TextEdit);
                    assert_eq!(output.visible_lines, editor.visible_line_range());
                });
            }
            assert_eq!(editor.visible_line_range(), 0..6, "wrap={wrap}");
            assert_geometry_matches_text_edit(&editor, &out);
        }
    }
}

#[test]
fn clicks_land_where_geometry_says() {
    let text = "a\tb = \"Ж世🙂\";\r\nвторая строка\n\nlast";
    let rig = rig();
    let mut editor = CodeEditor::new(text);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let clip = editor.geometry().text_clip();
    let mut points = Vec::new();
    for line in 0..4 {
        let band = editor.geometry().line_rect(line).unwrap();
        for x in [2.0, 9.0, 23.0, 47.0, 80.0, 400.0] {
            points.push(egui::pos2(clip.left() + x, band.center().y));
        }
    }
    // Ниже последней строки — как клик TextEdit: конец документа.
    points.push(egui::pos2(clip.left() + 5.0, clip.bottom() - 3.0));
    for point in points {
        let byte = editor.geometry().pos_to_offset(point).unwrap();
        // Пауза между кликами: иначе соседние клики — двойной (слово).
        rig.frame_dt(1.0, vec![egui::Event::PointerMoved(point)], |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(ev::click(point, Modifiers::NONE), |ui| {
            editor.show(ui, "editor");
        });
        // Каретку клика TextEdit отдаёт со следующего кадра.
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        let line = text[..byte].matches('\n').count();
        let line_start = text[..byte].rfind('\n').map_or(0, |i| i + 1);
        let column = text[line_start..byte].chars().count();
        // Справа от CRLF-строки TextEdit ставит каретку и после `\r`, а
        // геометрия — в конец содержимого.
        let after_cr = text[byte..].starts_with("\r\n");
        let got = editor.cursor();
        assert!(
            got == (line, column) || (after_cr && got == (line, column + 1)),
            "{point:?} -> {byte}: {got:?}"
        );
    }
}

#[test]
fn geometry_edges_nan_gutter_past_end_and_empty_document() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    assert_eq!(editor.visible_line_range(), 0..0, "до первого show");
    assert_eq!(
        editor.geometry().pos_to_offset(egui::pos2(100.0, 50.0)),
        None
    );
    assert_eq!(editor.geometry().offset_to_rect(0), None);
    let mut gutter = egui::Rect::NOTHING;
    rig.settle(2, |ui| {
        gutter = editor.show(ui, "editor").gutter_rect;
    });
    let geometry = editor.geometry();
    let clip = geometry.text_clip();
    assert_eq!(geometry.visible_lines(), 0..1, "пустой документ — строка 0");
    assert_eq!(geometry.pos_to_offset(clip.center()), Some(0));
    let caret = geometry.offset_to_rect(0).unwrap();
    assert_eq!(caret.width(), 0.0);
    assert!(caret.height() > 0.0);
    assert_eq!(geometry.offset_to_rect(1), None);
    assert_eq!(geometry.line_at_y(caret.center().y), Some(0));
    assert_eq!(
        geometry.line_at_y(clip.bottom() - 2.0),
        None,
        "ниже документа"
    );
    for bad in [
        egui::pos2(f32::NAN, clip.center().y),
        egui::pos2(clip.center().x, f32::INFINITY),
        egui::pos2(f32::NEG_INFINITY, f32::NAN),
        gutter.center(),
        clip.left_top() - egui::vec2(1.0, 1.0),
    ] {
        assert_eq!(geometry.pos_to_offset(bad), None, "{bad:?}");
    }
    assert_eq!(geometry.line_at_y(f32::NAN), None);
    let mut rects = vec![egui::Rect::EVERYTHING];
    geometry.range_rects(0..10, &mut rects);
    assert!(rects.is_empty(), "пустой документ — нет прямоугольников");

    // Конец документа после финального `\n` принадлежит пустой строке.
    editor.set_text("ab\r\n");
    assert_eq!(editor.visible_line_range(), 0..0, "set_text очищает снимок");
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let geometry = editor.geometry();
    let end = geometry.offset_to_rect(4).unwrap();
    let cr = geometry.offset_to_rect(2).unwrap();
    assert_eq!(cr.width(), 0.0, "`\\r` — конец содержимого");
    assert_eq!(geometry.offset_to_rect(3), Some(cr), "`\\n` — тоже");
    assert!(end.top() > cr.top(), "конец документа — на пустой строке");
    assert_eq!(geometry.offset_to_rect(5), None);
    // Справа от строки — конец содержимого (перед `\r\n`).
    let right = egui::pos2(geometry.text_clip().right() - 2.0, cr.center().y);
    assert_eq!(geometry.pos_to_offset(right), Some(2));
}

#[test]
fn geometry_covers_only_visible_lines_and_range_rects_follow_rows() {
    let rig = rig();
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    let mut editor = CodeEditor::new(text.as_str());
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let geometry = editor.geometry();
    let visible = geometry.visible_lines();
    assert_eq!(visible.start, 0);
    assert!(visible.end > 10 && visible.end < 300, "{visible:?}");
    let far = text.find("line 200").unwrap();
    assert_eq!(geometry.offset_to_rect(far), None, "строка вне окна");
    assert_eq!(geometry.line_rect(200), None);
    assert_eq!(geometry.line_rect(visible.end), None);
    let band = geometry.line_rect(1).unwrap();
    assert_eq!(band.left(), geometry.text_clip().left());
    assert_eq!(band.right(), geometry.text_clip().right());
    assert_eq!(geometry.line_at_y(band.center().y), Some(1));

    // Диапазон «ne 1\nline 2\nli»: три ряда, средний — до края ряда.
    let start = text.find("ne 1").unwrap();
    let end = text.find("ne 3").unwrap();
    let mut rects = Vec::new();
    geometry.range_rects(start..end, &mut rects);
    assert_eq!(rects.len(), 3, "{rects:?}");
    let first_char = geometry.offset_to_rect(start).unwrap();
    assert_eq!(rects[0].min, first_char.min);
    let line_end = geometry
        .offset_to_rect(text.find("\nline 2").unwrap())
        .unwrap();
    assert!(rects[0].right() >= line_end.left(), "разрыв строки покрыт");
    assert_eq!(
        rects[2].right(),
        geometry.offset_to_rect(end).unwrap().left()
    );
    // Обратный и пустой диапазоны; конец за документом ограничивается.
    geometry.range_rects(end..start, &mut rects);
    assert!(rects.is_empty());
    geometry.range_rects(start..start, &mut rects);
    assert!(rects.is_empty());
    geometry.range_rects(far..usize::MAX, &mut rects);
    assert!(rects.is_empty(), "диапазон целиком вне окна");
}

// ---------------------------------------------------------------- прокрутка

fn first_visible(editor: &CodeEditor) -> usize {
    editor.visible_line_range().start
}

fn scroll_text() -> String {
    (0..500).map(|i| format!("row {i}\n")).collect()
}

#[test]
fn scroll_to_line_keeps_cursor_selection_and_focus() {
    let rig = quiet_rig();
    let mut editor = CodeEditor::new(scroll_text());
    let id = focus(&rig, &mut editor);
    editor.select_range(4..9).unwrap();
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let selected = editor.selected_text().to_owned();
    assert_eq!(selected, "0\nrow");
    let cursor = editor.cursor();

    editor.scroll_to_line(300, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 300, "Top — строка у верха");
    let band = editor.geometry().line_rect(300).unwrap();
    assert_eq!(band.top(), editor.geometry().text_clip().top());
    assert_eq!(editor.cursor(), cursor);
    assert_eq!(editor.selected_text(), selected);
    assert!(rig.ctx().memory(|m| m.has_focus(id)), "фокус не снят");

    editor.scroll_to_line(200, LineAlign::Center);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let visible = editor.visible_line_range();
    let middle = editor.geometry().text_clip().center().y;
    assert_eq!(
        editor.geometry().line_at_y(middle),
        Some(200),
        "{visible:?}"
    );
    assert_eq!(editor.selected_text(), selected);

    // IfNeeded: видимая строка не двигает прокрутку.
    let before = editor.visible_line_range();
    editor.reveal_line(before.start + 3);
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::ZERO,
        "одна перерисовка"
    );
    rig.settle(20, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.visible_line_range(), before);
    // Ниже окна — минимально: строка становится последней видимой.
    editor.reveal_line(before.end + 20);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let after = editor.visible_line_range();
    assert!(after.contains(&(before.end + 20)), "{after:?}");
    let band = editor.geometry().line_rect(before.end + 20).unwrap();
    assert_eq!(band.bottom(), editor.geometry().text_clip().bottom());
    // За концом документа — последняя строка.
    editor.reveal_line(usize::MAX);
    rig.settle(60, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.visible_line_range().end, 501);
    assert_eq!(editor.selected_text(), selected);
    assert_eq!(editor.cursor(), cursor);
}

#[test]
fn scroll_commands_last_wins_and_work_on_the_first_frame_after_set_text() {
    let rig = rig();
    let mut editor = CodeEditor::new("short");
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    editor.set_text(scroll_text());
    editor.scroll_to_line(100, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 100, "галлеи до кадра ещё не было");
    // goto после прокрутки отменяет её: каретка в центре.
    editor.scroll_to_line(10, LineAlign::Top);
    editor.goto(400, 0);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let middle = editor.geometry().text_clip().center().y;
    let center = editor.geometry().line_at_y(middle).unwrap();
    assert!(center.abs_diff(400) <= 1, "{center}");
    // Прокрутка после goto побеждает его прокрутку; каретка — от goto.
    editor.goto(50, 0);
    editor.scroll_to_line(250, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 250);
    assert_eq!(editor.cursor(), (50, 0));
}

#[test]
fn set_cursor_and_select_range_do_not_scroll() {
    let rig = quiet_rig();
    let text = scroll_text();
    let mut editor = CodeEditor::new(text.as_str());
    focus(&rig, &mut editor);
    // Дождаться конца анимации полос прокрутки после получения фокуса.
    rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    editor.set_cursor(450, 2);
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_ne!(
        out.repaint_delay(),
        std::time::Duration::ZERO,
        "каретка без прокрутки не требует второго кадра"
    );
    rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (450, 2));
    assert_eq!(first_visible(&editor), 0);
    // За границами — как goto.
    editor.set_cursor(10_000, 99);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (500, 0));

    let start = text.find("row 300").unwrap();
    editor.select_range(start..start + 7).unwrap();
    rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "row 300");
    assert_eq!(first_visible(&editor), 0);

    let mut utf8 = CodeEditor::new("Жук\r\n");
    let reversed = std::ops::Range { start: 3, end: 1 };
    for bad in [1..2, 0..1, reversed, 0..9, 9..9] {
        assert_eq!(
            utf8.select_range(bad.clone()),
            Err(code_editor::EditError::InvalidRange),
            "{bad:?}"
        );
    }
    assert_eq!(utf8.select_range(2..6), Ok(()));
    assert_eq!(utf8.selected_text(), "ук");
    assert_eq!(utf8.select_range(8..8), Ok(()), "конец документа");
}

// ----------------------------------------------------- загрузка с видом

struct Counting(AtomicUsize);
impl SyntaxDefinition for Counting {
    fn name(&self) -> &str {
        "Counting"
    }
    fn tokenize_line(&self, line: &str, state: LineState) -> (Vec<Token>, LineState) {
        self.0.fetch_add(1, Ordering::Relaxed);
        let token = Token {
            start: 0,
            len: line.len(),
            kind: TokenKind::Identifier,
        };
        (if line.is_empty() { vec![] } else { vec![token] }, state)
    }
}

#[test]
fn replace_text_keep_view_keeps_scroll_cursor_search_and_relexes_changed_lines() {
    let rig = rig();
    let syntax = Arc::new(Counting(AtomicUsize::new(0)));
    let mut editor = CodeEditor::new(scroll_text());
    editor.config.language = Language::Custom(syntax.clone());
    editor.config.read_only = true;
    editor.set_markers(vec![code_editor::LineMarker {
        line: 3,
        kind: code_editor::MarkerKind::Warning,
        message: "w".into(),
    }]);
    editor.search.open = true;
    editor.search.query = "row 12".into();
    editor.scroll_to_line(120, LineAlign::Top);
    editor.set_cursor(130, 3);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 120);
    let builds = editor.highlight_builds();
    let lexed = syntax.0.load(Ordering::Relaxed);
    let revision = editor.revision();

    // Переименование в одной строке — новый снимок того же документа.
    let renamed = scroll_text().replace("row 125\n", "renamed 125\n");
    editor.replace_text_keep_view(renamed.as_str());
    assert_eq!(editor.revision(), revision + 1);
    assert_eq!(editor.visible_line_range(), 0..0, "снимок очищен");
    let out = rig.frame(vec![], |ui| {
        assert!(editor.show(ui, "editor").changed);
    });
    rig.settle(5, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), renamed);
    assert_eq!(first_visible(&editor), 120, "прокрутка сохранена");
    assert_eq!(editor.cursor(), (130, 3), "каретка по строке и колонке");
    assert!(editor.search.open);
    assert_eq!(editor.search.query, "row 12");
    assert_eq!(editor.markers().len(), 1, "маркеры сохранены");
    assert!(!editor.is_modified());
    assert_eq!(
        editor.highlight_builds(),
        builds + 1,
        "инкрементальная сборка"
    );
    assert_eq!(
        syntax.0.load(Ordering::Relaxed) - lexed,
        1,
        "перелексирована одна изменённая строка"
    );
    // Совпадения поиска — по новому тексту: «row 125» исчез.
    let found = editor.find_next(false).unwrap();
    assert!(renamed[found.clone()].starts_with("row 12"));
    drop(out);

    // Каретка за концом нового документа ограничивается.
    editor.set_cursor(400, 4);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    editor.replace_text_keep_view("one\ntwo");
    rig.settle(5, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (1, 3));
    assert_eq!(first_visible(&editor), 0, "egui ограничил прокрутку");
}

#[test]
fn load_text_options_select_what_survives_and_undo_is_empty() {
    let rig = rig();
    let mut editor = CodeEditor::new(scroll_text());
    let id = focus(&rig, &mut editor);
    rig.frame(ev::text("typed "), |ui| {
        editor.show(ui, "editor");
    });
    assert!(editor.is_modified());
    editor.search.open = true;
    editor.search.query = "row".into();
    editor.scroll_to_line(200, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    // Только прокрутка: каретка в начале, поиск сброшен.
    editor.load_text(scroll_text(), LoadOptions::new().keep_scroll(true));
    rig.settle(5, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 200);
    assert_eq!(editor.cursor(), (0, 0));
    assert!(!editor.search.open && editor.search.query.is_empty());
    assert!(!editor.is_modified());
    // Undo пуст: Ctrl+Z не возвращает прежний документ.
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(ev::key(Key::Z, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), scroll_text());
    // Без опций — как set_text: прокрутка и каретка в начале.
    editor.set_markers(vec![code_editor::LineMarker {
        line: 1,
        kind: code_editor::MarkerKind::Error,
        message: "e".into(),
    }]);
    editor.load_text("fresh", LoadOptions::new().keep_search(true));
    rig.settle(5, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 0);
    assert!(
        editor.markers().is_empty(),
        "без keep_line_layers маркеры очищены"
    );
    assert_eq!(LoadOptions::default(), LoadOptions::new());
    assert_ne!(LoadOptions::keep_view(), LoadOptions::new());
}

#[test]
fn read_only_documents_keep_no_saved_copy_until_editing_starts() {
    let rig = rig();
    let mut editor = CodeEditor::new("");
    editor.config.read_only = true;
    editor.set_text("viewer");
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    assert!(!editor.is_modified());
    // Снятие read-only: копия создаётся перед первой правкой.
    editor.config.read_only = false;
    assert_eq!(editor.edit(0..0, "x"), Ok(true));
    assert!(editor.is_modified());
    assert_eq!(editor.edit(0..1, ""), Ok(true));
    assert!(!editor.is_modified(), "сравнение с исходным документом");
    editor.config.read_only = true;
    editor.mark_saved();
    editor.config.read_only = false;
    let id = focus(&rig, &mut editor);
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(ev::text("y"), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.text(), "yviewer");
    assert!(editor.is_modified());
}

const COMMAND: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

fn focus(rig: &Rig, editor: &mut CodeEditor) -> egui::Id {
    let mut id = None;
    rig.frame(vec![], |ui| {
        id = Some(editor.show(ui, "editor").response.id);
    });
    let id = id.unwrap();
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    id
}

// ---------------------------------------------------------------- Virtual

/// Редактор только для чтения в пути `Virtual`.
fn virtual_editor(text: &str) -> CodeEditor {
    let mut editor = CodeEditor::new("");
    editor.config.read_only = true;
    editor.config.view = ViewMode::Virtual;
    editor.set_text(text);
    editor
}

#[test]
fn virtual_mode_needs_read_only_and_reports_the_used_path() {
    let rig = quiet_rig();
    let mut editor = CodeEditor::new(scroll_text());
    editor.config.view = ViewMode::Virtual;
    rig.frame(vec![], |ui| {
        assert_eq!(editor.show(ui, "editor").view, ViewMode::TextEdit);
    });
    editor.config.read_only = true;
    rig.frame(vec![], |ui| {
        assert_eq!(editor.show(ui, "editor").view, ViewMode::Virtual);
    });
    // Снятие read-only возвращает TextEdit с той же кареткой.
    editor.set_cursor(7, 2);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    editor.config.read_only = false;
    rig.settle(2, |ui| {
        assert_eq!(editor.show(ui, "editor").view, ViewMode::TextEdit);
    });
    assert_eq!(editor.cursor(), (7, 2));
    assert_eq!(editor.visible_line_range().start, 0);
}

#[test]
fn virtual_geometry_matches_the_text_edit_path_without_wrap() {
    let text = "fn main() {\r\n\tlet s = \"Привет, 世界 🙂\";\r\n// комментарий\nx\t= 1;\n\nlast";
    let rig = Rig::new([420.0, 450.0]).warmed_up();
    let mut oracle = CodeEditor::new(text);
    oracle.config.read_only = true;
    rig.settle(3, |ui| {
        oracle.show(ui, "editor");
    });
    let mut viewer = virtual_editor(text);
    rig.settle(3, |ui| {
        let output = viewer.show(ui, "editor");
        assert_eq!(output.visible_lines, 0..6);
    });
    let (a, b) = (oracle.geometry(), viewer.geometry());
    assert_eq!(a.visible_lines(), b.visible_lines());
    assert_eq!(a.text_clip(), b.text_clip());
    for byte in 0..=text.len() + 1 {
        assert_eq!(
            a.offset_to_rect(byte),
            b.offset_to_rect(byte),
            "byte {byte}"
        );
    }
    let clip = a.text_clip();
    for line in 0..6 {
        let band = a.line_rect(line).unwrap();
        assert_eq!(Some(band), b.line_rect(line), "line {line}");
        for x in [1.0, 9.0, 30.0, 77.0, 300.0] {
            let point = egui::pos2(clip.left() + x, band.center().y);
            assert_eq!(a.pos_to_offset(point), b.pos_to_offset(point), "{point:?}");
        }
    }
    let below = egui::pos2(clip.left() + 3.0, clip.bottom() - 2.0);
    assert_eq!(b.pos_to_offset(below), Some(text.len()), "ниже — конец");
}

#[test]
fn virtual_lays_out_only_visible_lines_and_lexes_up_to_them() {
    let syntax = Arc::new(Counting(AtomicUsize::new(0)));
    let text: String = (0..200_000).map(|i| format!("line {i}\n")).collect();
    let rig = quiet_rig();
    // Без анимации прокрутки: промежуточные кадры анимации раскладывали бы
    // строки по пути.
    rig.ctx()
        .all_styles_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
    let mut editor = virtual_editor(&text);
    editor.config.language = Language::Custom(syntax.clone());
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    let visible = editor.visible_line_range();
    assert_eq!(visible.start, 0);
    let lexed = syntax.0.load(Ordering::Relaxed);
    assert!(
        lexed <= visible.end + 2,
        "лексер — до окна: {lexed} строк при {visible:?}"
    );
    // Нарисованы только видимые строки (каждая — своя галлея).
    let texts = out.texts();
    assert!(texts.iter().any(|t| t == "line 0"));
    assert!(!texts.iter().any(|t| t == "line 1000"));
    assert_eq!(editor.highlight_builds(), 0, "кеш TextEdit не строился");

    // Прыжок в конец: лексер проходит документ один раз.
    editor.scroll_to_line(usize::MAX, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let visible = editor.visible_line_range();
    assert_eq!(visible.end, 200_001, "{visible:?}");
    let after_jump = syntax.0.load(Ordering::Relaxed);
    assert!(after_jump < 200_000 + 200, "{after_jump}");
    // Назад к середине: состояние — от ближайшей контрольной точки.
    editor.scroll_to_line(100_000, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 100_000);
    let back = syntax.0.load(Ordering::Relaxed) - after_jump;
    assert!(back < 120, "перелексировано {back}");
    let band = editor.geometry().line_rect(100_000).unwrap();
    assert_eq!(band.top(), editor.geometry().text_clip().top());
}

#[test]
fn virtual_lexer_state_carries_across_far_jumps() {
    let mut text = String::from("/* открытый комментарий\n");
    for i in 0..3000 {
        text.push_str(&format!("inside {i}\n"));
    }
    text.push_str("*/ int after;\n");
    let rig = quiet_rig();
    let mut editor = virtual_editor(&text);
    editor.config.language = Language::C;
    editor.scroll_to_line(2990, LineAlign::Top);
    let out = rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let comment = editor.theme.syntax.comment;
    let colors_of = |needle: &str| {
        let (_, galley) = out
            .galleys()
            .into_iter()
            .find(|(_, g)| g.text() == needle)
            .unwrap_or_else(|| panic!("{needle} нарисована"));
        galley
            .job
            .sections
            .iter()
            .map(|s| s.format.color)
            .collect::<Vec<_>>()
    };
    assert_eq!(colors_of("inside 2995"), vec![comment]);
    let after = colors_of("*/ int after;");
    assert_eq!(after[0], comment, "конец комментария");
    assert!(after[1..].iter().any(|&c| c != comment), "дальше — код");
}

#[test]
fn virtual_click_places_the_caret_and_idle_needs_no_repaint() {
    let text = "a\tb = \"Ж世🙂\";\r\nвторая строка\n\nlast";
    let rig = quiet_rig();
    let mut editor = virtual_editor(text);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let band = editor.geometry().line_rect(1).unwrap();
    let point = egui::pos2(editor.geometry().text_clip().left() + 30.0, band.center().y);
    let byte = editor.geometry().pos_to_offset(point).unwrap();
    rig.frame(ev::click(point, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    let column = text[text.find("вторая").unwrap()..byte].chars().count();
    assert_eq!(editor.cursor(), (1, column));
    // Простой в фокусе и без фокуса — ни одной перерисовки.
    let out = rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
    let out = rig.frame(vec![], |ui| {
        let output = editor.show(ui, "editor");
        assert!(output.response.has_focus());
        assert!(!output.changed);
    });
    assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
}

#[test]
fn virtual_replace_keep_view_relexes_from_the_changed_line() {
    let syntax = Arc::new(Counting(AtomicUsize::new(0)));
    let mut editor = virtual_editor(&scroll_text());
    editor.config.language = Language::Custom(syntax.clone());
    let rig = quiet_rig();
    editor.scroll_to_line(400, LineAlign::Top);
    editor.set_cursor(410, 2);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(first_visible(&editor), 400);
    let before = syntax.0.load(Ordering::Relaxed);
    let renamed = scroll_text().replace("row 405\n", "renamed 405\n");
    editor.replace_text_keep_view(renamed.as_str());
    rig.settle(5, |ui| {
        assert_eq!(editor.show(ui, "editor").view, ViewMode::Virtual);
    });
    assert_eq!(first_visible(&editor), 400, "прокрутка сохранена");
    assert_eq!(editor.cursor(), (410, 2));
    let relexed = syntax.0.load(Ordering::Relaxed) - before;
    assert!(
        relexed < 80,
        "перелексировано {relexed} строк — только окно"
    );
    let renamed_at = renamed.find("renamed").unwrap();
    assert!(
        editor.geometry().offset_to_rect(renamed_at).is_some(),
        "новый текст в снимке"
    );
    // set_text — новый документ с начала.
    editor.set_text("one\ntwo");
    rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.visible_line_range(), 0..2);
}

// ------------------------------------------- Virtual: паритет с TextEdit

/// Документ паритета: CRLF, табы, UTF-8 (кириллица, CJK, эмодзи), точки и
/// `_` в словах, пустая строка, хвостовые пробелы, последняя строка без `\n`.
const PARITY: &str = "fn main() {\r\n\tlet s = \"Привет, 世界 🙂\";\r\n// комментарий foo.bar_baz\n\n  x\t= 1;  \n\tif a.b(c) {} // 世界\nlast line";

/// Оракул (путь TextEdit только для чтения) и `Virtual` на одинаковых
/// стендах: одни и те же события — одни и те же каретка и выделение.
struct Pair {
    a: Rig,
    b: Rig,
    oracle: CodeEditor,
    viewer: CodeEditor,
}

impl Pair {
    fn new(text: &str) -> Self {
        let mut oracle = CodeEditor::new(text);
        oracle.config.read_only = true;
        let mut pair = Self {
            a: Rig::new([420.0, 450.0])
                .warmed_up()
                .sync_modifiers(ModifierSync::FromKeysAndPointer),
            b: Rig::new([420.0, 450.0])
                .warmed_up()
                .sync_modifiers(ModifierSync::FromKeysAndPointer),
            oracle,
            viewer: virtual_editor(text),
        };
        pair.pause();
        pair.pause();
        pair
    }

    /// Кадр с событиями на обоих стендах.
    fn frame_dt(&mut self, dt: f64, events: Vec<egui::Event>) -> (FrameOutput, FrameOutput) {
        let a = self.a.frame_dt(dt, events.clone(), |ui| {
            assert_eq!(self.oracle.show(ui, "editor").view, ViewMode::TextEdit);
        });
        let b = self.b.frame_dt(dt, events, |ui| {
            assert_eq!(self.viewer.show(ui, "editor").view, ViewMode::Virtual);
        });
        (a, b)
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> (FrameOutput, FrameOutput) {
        self.frame_dt(egui_test_rig::DEFAULT_DT, events)
    }

    /// Пустой кадр через секунду: следующие клики не сложатся в двойной.
    fn pause(&mut self) {
        self.frame_dt(1.0, vec![]);
    }

    /// Каретка и выделение обоих путей совпадают (каретку клика TextEdit
    /// отдаёт со следующего кадра — он прогоняется перед сравнением).
    fn check(&mut self, label: &str) {
        self.frame(vec![]);
        assert_eq!(
            self.oracle.cursor(),
            self.viewer.cursor(),
            "{label}: каретка"
        );
        assert_eq!(
            self.oracle.selected_text(),
            self.viewer.selected_text(),
            "{label}: выделение"
        );
    }

    fn step(&mut self, label: &str, events: Vec<egui::Event>) {
        self.frame(events);
        self.check(label);
    }

    /// Точка правее конца содержимого CRLF-строки.
    fn past_cr(&self, line: usize, p: egui::Pos2) -> bool {
        let text = self.oracle.text();
        let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
        let full = text[start..].split_inclusive('\n').next().unwrap_or("");
        let end = start + full.trim_end_matches(['\r', '\n']).len();
        full.ends_with("\r\n") && p.x >= self.oracle.geometry().offset_to_rect(end).unwrap().left()
    }

    /// Точка на строке `line` в `x` точках от левого края текста.
    fn at(&self, line: usize, x: f32) -> egui::Pos2 {
        let geometry = self.oracle.geometry();
        let band = geometry.line_rect(line).expect("строка видна");
        egui::pos2(geometry.text_clip().left() + x, band.center().y)
    }
}

/// Тройной клик двумя кадрами: двойной, затем третий клик. В одном кадре
/// egui отметил бы и двойной клик, а слово у обоих путей побеждает строку.
fn triple_click(p: egui::Pos2) -> [Vec<egui::Event>; 2] {
    [
        ev::double_click(p, Modifiers::NONE),
        ev::click(p, Modifiers::NONE),
    ]
}

#[test]
fn virtual_mouse_selection_matches_the_text_edit_path() {
    let mut pair = Pair::new(PARITY);
    for line in 0..7 {
        for x in [1.0, 13.0, 40.0, 77.0, 150.0, 390.0] {
            let p = pair.at(line, x);
            pair.pause();
            pair.step(&format!("клик {line}/{x}"), ev::click(p, Modifiers::NONE));
        }
    }
    // Shift-клик расширяет выделение от прежней каретки.
    pair.pause();
    pair.step("клик", ev::click(pair.at(1, 30.0), Modifiers::NONE));
    pair.pause();
    pair.step("shift-клик", ev::click(pair.at(4, 60.0), SHIFT));
    pair.pause();
    pair.step("shift-клик назад", ev::click(pair.at(0, 20.0), SHIFT));
    // Двойной клик — слово, тройной — строка, на каждой строке. Двойной
    // и тройной клик справа от CRLF-строки (каретка после `\r`) TextEdit egui 0.37
    // не переживает (переполнение в `select_word_at`) — там только тройной.
    for line in 0..7 {
        for x in [5.0, 35.0, 90.0, 300.0] {
            let p = pair.at(line, x);
            pair.pause();
            if pair.past_cr(line, p) {
                continue;
            }
            pair.step(
                &format!("двойной {line}/{x}"),
                ev::double_click(p, Modifiers::NONE),
            );
            pair.pause();
            let [double, third] = triple_click(p);
            pair.frame(double);
            pair.step(&format!("тройной {line}/{x}"), third);
        }
    }
    // Drag (вниз, вверх, по строке).
    for (from, to) in [
        ((1, 25.0), (5, 70.0)),
        ((5, 80.0), (0, 10.0)),
        ((2, 3.0), (2, 200.0)),
    ] {
        let (p, q) = (pair.at(from.0, from.1), pair.at(to.0, to.1));
        pair.pause();
        pair.frame(ev::press(p, Modifiers::NONE));
        for k in 1..=4 {
            let point = p + (q - p) * (k as f32 / 4.0);
            pair.frame(vec![egui::Event::PointerMoved(point)]);
        }
        pair.step(
            &format!("drag {from:?}->{to:?}"),
            ev::release(q, Modifiers::NONE),
        );
    }
    // Drag словами: второе нажатие двойного клика выделяет слово сразу.
    let (p, q) = (pair.at(2, 40.0), pair.at(5, 30.0));
    pair.pause();
    pair.frame(ev::click(p, Modifiers::NONE));
    pair.frame(ev::press(p, Modifiers::NONE));
    pair.check("второе нажатие — слово");
    pair.frame(vec![egui::Event::PointerMoved(q)]);
    pair.step("drag словами", ev::release(q, Modifiers::NONE));
    // Shift-клик после двойного клика расширяет словами, не теряя слова.
    pair.pause();
    pair.step("слово", ev::double_click(pair.at(1, 60.0), Modifiers::NONE));
    pair.frame(ev::click(pair.at(4, 30.0), SHIFT));
    pair.check("shift-клик после слова");
    // Ниже документа — конец.
    let clip = pair.oracle.geometry().text_clip();
    pair.pause();
    pair.step(
        "ниже документа",
        ev::click(
            egui::pos2(clip.left() + 5.0, clip.bottom() - 3.0),
            Modifiers::NONE,
        ),
    );
}

const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL_SHIFT: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    shift: true,
    ..Modifiers::NONE
};

#[test]
fn virtual_keyboard_navigation_and_copy_match_the_text_edit_path() {
    let mut pair = Pair::new(PARITY);
    pair.step("фокус", ev::click(pair.at(0, 1.0), Modifiers::NONE));
    let n = Modifiers::NONE;
    let mut keys: Vec<(Key, Modifiers)> = Vec::new();
    keys.extend([(Key::ArrowRight, n); 5]);
    keys.extend([(Key::ArrowRight, SHIFT); 3]);
    keys.push((Key::ArrowLeft, n)); // схлопывает выделение
    keys.extend([(Key::ArrowDown, n); 7]); // x сохраняется через таб и CJK
    keys.extend([(Key::ArrowUp, n); 8]);
    keys.extend([
        (Key::End, n),
        (Key::ArrowDown, n),
        (Key::ArrowDown, n),
        (Key::Home, n),
    ]);
    keys.extend([
        (Key::End, SHIFT),
        (Key::ArrowDown, SHIFT),
        (Key::ArrowRight, n),
    ]);
    keys.extend([(Key::End, COMMAND), (Key::ArrowUp, n), (Key::Home, COMMAND)]);
    keys.extend([(Key::ArrowRight, COMMAND); 30]); // слова через строки и CRLF
    keys.extend([(Key::ArrowLeft, COMMAND); 30]);
    keys.extend([(Key::ArrowRight, CTRL_SHIFT); 6]);
    keys.extend([(Key::ArrowDown, COMMAND), (Key::ArrowUp, CTRL_SHIFT)]);
    keys.extend([(Key::A, COMMAND), (Key::ArrowRight, n), (Key::ArrowLeft, n)]);
    keys.extend([(Key::A, COMMAND), (Key::ArrowLeft, n), (Key::End, SHIFT)]);
    for (i, (key, m)) in keys.into_iter().enumerate() {
        pair.step(&format!("#{i} {key:?} {m:?}"), ev::key(key, m));
    }
    // Копирование: Event::Copy — те же байты документа (с `\r\n`).
    pair.step("всё", ev::key(Key::A, COMMAND));
    let (a, b) = pair.frame(vec![egui::Event::Copy]);
    assert_eq!(a.copied_text().as_deref(), Some(PARITY));
    assert_eq!(b.copied_text().as_deref(), Some(PARITY));
    pair.step("кусок", ev::key(Key::ArrowLeft, n));
    for _ in 0..3 {
        pair.step("shift-вниз", ev::key(Key::ArrowDown, SHIFT));
    }
    let (a, b) = pair.frame(vec![egui::Event::Copy]);
    assert!(a.copied_text().is_some_and(|t| t.contains("\r\n")));
    assert_eq!(a.copied_text(), b.copied_text());
    // Пустое выделение ничего не копирует; Ctrl+C и Ctrl+Insert без
    // перевода интеграцией в Copy — копируют (только Virtual).
    pair.step("схлопнуть", ev::key(Key::ArrowRight, n));
    let (a, b) = pair.frame(vec![egui::Event::Copy]);
    assert_eq!((a.copied_text(), b.copied_text()), (None, None));
    pair.step("shift-вверх", ev::key(Key::ArrowUp, SHIFT));
    let selected = pair.viewer.selected_text().to_owned();
    assert!(!selected.is_empty());
    for chord in [
        ev::key(Key::C, COMMAND),
        ev::key(Key::Insert, Modifiers::CTRL),
    ] {
        let (_, b) = pair.frame(chord);
        assert_eq!(b.copied_text().as_deref(), Some(selected.as_str()));
    }
    // Ввод в документ только для чтения ничего не меняет.
    pair.frame(vec![
        egui::Event::Text("x".into()),
        egui::Event::Paste("p".into()),
        egui::Event::Cut,
        egui::Event::Ime(egui::ImeEvent::Commit("и".into())),
    ]);
    assert_eq!(pair.viewer.text(), PARITY);
    assert_eq!(
        pair.viewer.selected_text(),
        selected,
        "Cut/Paste/Text не трогают выделение"
    );
}

#[test]
fn virtual_page_keys_move_by_a_screen_and_keep_the_caret_on_screen() {
    let rig = rig();
    let text = scroll_text();
    let mut editor = virtual_editor(&text);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let p = {
        let g = editor.geometry();
        egui::pos2(
            g.text_clip().left() + 20.0,
            g.line_rect(3).unwrap().center().y,
        )
    };
    rig.frame(ev::click(p, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor().0, 3);
    let column = editor.cursor().1;
    rig.frame(ev::key(Key::PageDown, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let line = editor.cursor().0;
    assert!(line > 20, "страница вниз: {line}");
    assert_eq!(editor.cursor().1, column, "x сохраняется");
    let first = first_visible(&editor);
    assert!(first > 0 && editor.visible_line_range().contains(&line));
    assert_eq!(line - first, 3, "каретка на прежнем месте экрана");
    // Shift+PageUp выделяет страницу назад.
    rig.frame(ev::key(Key::PageUp, SHIFT), |ui| {
        editor.show(ui, "editor");
    });
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor().0, 3);
    assert_eq!(editor.selected_text().matches('\n').count(), line - 3);
    // С последней строки PageDown — конец документа.
    rig.frame(ev::key(Key::End, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    rig.frame(ev::key(Key::PageDown, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (500, 0));
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert!(
        editor.visible_line_range().contains(&500),
        "Ctrl+End показал каретку"
    );
}

#[test]
fn virtual_search_matches_the_text_edit_path() {
    let text = "let a = 1;\nLET b = a; // let\r\nlet_c = letter;\n\tlet d\n";
    let mut pair = Pair::new(text);
    for editor in [&mut pair.oracle, &mut pair.viewer] {
        editor.search.open = true;
        editor.search.query = "let".into();
    }
    pair.step("фокус", ev::click(pair.at(0, 1.0), Modifiers::NONE));
    for options in [
        code_editor::SearchOptions::default(),
        code_editor::SearchOptions {
            case_sensitive: true,
            whole_word: true,
        },
    ] {
        pair.oracle.search.options = options;
        pair.viewer.search.options = options;
        let (a, b) = pair.frame(vec![]);
        assert_eq!(pair.oracle.search.matches(), pair.viewer.search.matches());
        assert!(!pair.viewer.search.in_progress());
        // Подложки совпадений — те же прямоугольники.
        let fill = pair.oracle.theme.search_match;
        let rects = |out: &FrameOutput| {
            let mut r: Vec<_> = out
                .rects_with_fill(fill)
                .into_iter()
                .map(|s| format!("{:?}", s.rect))
                .collect();
            r.sort();
            r
        };
        assert!(!rects(&a).is_empty());
        assert_eq!(rects(&a), rects(&b), "{options:?}");
        for (i, m) in [n(), n(), n(), SHIFT, SHIFT, SHIFT, SHIFT]
            .into_iter()
            .enumerate()
        {
            pair.step(&format!("F3 #{i} {options:?}"), ev::key(Key::F3, m));
        }
    }
}

fn n() -> Modifiers {
    Modifiers::NONE
}

/// Документ в `mib` МиБ коротких строк с единственным `Needle` у конца.
fn haystack(mib: usize) -> String {
    let mut text = String::with_capacity(mib << 20);
    let mut i = 0;
    while text.len() < (mib << 20) - 64 {
        text.push_str(&format!("v{i} = sub_{i:X}(a1);\n"));
        i += 1;
    }
    text.push_str("  return Needle;\n}\n");
    text
}

#[test]
fn virtual_search_over_megabytes_runs_in_portions_and_then_idles() {
    let text = haystack(2);
    let needle = text.find("Needle").unwrap();
    let rig = quiet_rig();
    let mut editor = virtual_editor(&text);
    let id = focus(&rig, &mut editor);
    editor.search.open = true;
    editor.search.query = "needle".into();
    let mut out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert!(
        editor.search.in_progress(),
        "первый кадр не досчитывает 2 МиБ"
    );
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::ZERO,
        "пока ищет — кадры"
    );
    // F3 до конца прохода не блокирует кадр: переход — когда проход дойдёт.
    rig.ctx().memory_mut(|m| m.request_focus(id));
    out = rig.frame(ev::key(Key::F3, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    let mut frames = 1;
    while editor.search.in_progress() {
        frames += 1;
        assert!(frames < 20, "поиск идёт порциями и кончается");
        assert_eq!(out.repaint_delay(), std::time::Duration::ZERO);
        out = rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
    }
    assert!(frames >= 2, "порции: {frames}");
    assert_eq!(editor.search.matches().len(), 1);
    assert_eq!(editor.search.matches()[0], needle..needle + 6);
    out = rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "Needle", "отложенный F3 выполнен");
    let line = text[..needle].matches('\n').count();
    assert!(editor.visible_line_range().contains(&line), "и показан");
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::MAX,
        "простой после поиска"
    );
}

#[test]
fn virtual_drag_autoscrolls_past_the_edge_and_stops_at_the_end() {
    let rig = quiet_rig();
    let text = scroll_text();
    let mut editor = virtual_editor(&text);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let clip = editor.geometry().text_clip();
    let start = egui::pos2(
        clip.left() + 10.0,
        editor.geometry().line_rect(2).unwrap().center().y,
    );
    let start_byte = editor.geometry().pos_to_offset(start).unwrap();
    rig.frame(ev::press(start, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    let below = egui::pos2(clip.left() + 10.0, clip.bottom() + 40.0);
    let mut out = rig.frame(vec![egui::Event::PointerMoved(below)], |ui| {
        editor.show(ui, "editor");
    });
    // Без событий: прокрутка идёт сама, выделение растёт за указателем.
    let mut tops = Vec::new();
    for _ in 0..30 {
        assert_eq!(
            out.repaint_delay(),
            std::time::Duration::ZERO,
            "автопрокрутка просит кадр"
        );
        out = rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        tops.push(first_visible(&editor));
    }
    assert!(tops.windows(2).all(|w| w[0] <= w[1]), "монотонно: {tops:?}");
    assert!(*tops.last().unwrap() > 5, "{tops:?}");
    let (line, _) = editor.cursor();
    assert!(
        line >= editor.visible_line_range().end,
        "каретка у указателя под краем: {line}"
    );
    assert!(
        editor
            .selected_text()
            .starts_with(&text[start_byte..start_byte + 3])
    );
    // До конца документа — и больше ни одной лишней перерисовки.
    for _ in 0..3000 {
        out = rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        if out.repaint_delay() != std::time::Duration::ZERO {
            break;
        }
    }
    assert_eq!(editor.visible_line_range().end, 501);
    out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(
        out.repaint_delay(),
        std::time::Duration::MAX,
        "у края — простой"
    );
    rig.frame(ev::release(below, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (500, 0));
    assert_eq!(editor.selected_text(), &text[start_byte..]);
    // Вверх — так же.
    let from = editor.geometry().line_rect(495).unwrap().center();
    rig.frame_dt(1.0, ev::press(from, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    let above = egui::pos2(clip.left() + 10.0, clip.top() - 30.0);
    rig.frame(vec![egui::Event::PointerMoved(above)], |ui| {
        editor.show(ui, "editor");
    });
    let before = first_visible(&editor);
    rig.settle(10, |ui| {
        editor.show(ui, "editor");
    });
    assert!(first_visible(&editor) < before);
}

#[test]
fn virtual_idle_needs_no_repaint_with_focus_selection_and_open_search() {
    let rig = quiet_rig();
    let mut editor = virtual_editor(&scroll_text());
    let blurred = rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(
        blurred.repaint_delay(),
        std::time::Duration::MAX,
        "без фокуса"
    );
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    editor.search.open = true;
    editor.search.query = "row 1".into();
    rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    // Каретка не мигает: в фокусе, с выделением и открытым поиском простой
    // тоже без перерисовок (TextEdit только для чтения тоже не мигает).
    let out = rig.frame(vec![], |ui| {
        let output = editor.show(ui, "editor");
        assert!(output.response.has_focus());
    });
    assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
    assert_eq!(editor.selected_text(), scroll_text());
}

/// Узел AccessKit кадра по `Id` виджета.
fn accesskit_node(out: &FrameOutput, id: egui::Id) -> egui::accesskit::Node {
    out.accesskit_update()
        .expect("AccessKit включён")
        .nodes
        .iter()
        .find(|(node, _)| *node == id.accesskit_id())
        .map(|(_, node)| node.clone())
        .expect("узел есть")
}

#[test]
fn virtual_accesskit_exposes_the_document_and_visible_lines_only() {
    use egui::accesskit::Role;
    let rig = quiet_rig().with_accesskit();
    let long = "界".repeat(3000);
    let mut text = format!("a\tb\r\n{long}\n");
    for i in 0..300 {
        text.push_str(&format!("line {i}\n"));
    }
    let mut editor = virtual_editor(&text);
    let mut id = None;
    rig.frame(vec![], |ui| {
        id = Some(editor.show(ui, "editor").response.id);
    });
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    let document = accesskit_node(&out, id.unwrap());
    assert_eq!(document.role(), Role::Document);
    assert!(document.is_read_only());
    let visible = editor.visible_line_range();
    assert_eq!(document.children().len(), visible.len());
    let nodes = &out.accesskit_update().unwrap().nodes;
    let values: Vec<String> = document
        .children()
        .iter()
        .map(|child| {
            let node = &nodes.iter().find(|(n, _)| n == child).unwrap().1;
            assert_eq!(node.role(), Role::Label);
            assert!(node.bounds().is_some());
            node.value().unwrap_or_default().to_owned()
        })
        .collect();
    assert_eq!(values[0], "a b");
    assert_eq!(values[1].chars().count(), 1024);
    assert!(values[1].ends_with('…'));
    assert_eq!(values[2], "line 0");
    assert!(!values.iter().any(|v| v == "line 299"), "только видимые");
    // Узлы строк не перехватывают ввод: клик и курсор-«I» работают.
    let point = editor.geometry().line_rect(2).unwrap().left_center() + egui::vec2(20.0, 0.0);
    rig.frame(vec![egui::Event::PointerMoved(point)], |ui| {
        editor.show(ui, "editor");
    });
    let out = rig.frame(ev::click(point, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(out.cursor_icon(), egui::CursorIcon::Text);
    assert_eq!(editor.cursor().0, 2);
    // Без AccessKit — ни дерева, ни узлов.
    let plain = quiet_rig();
    let out = plain.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert!(out.accesskit_update().is_none());
}

#[test]
fn virtual_hint_text_matches_the_text_edit_path() {
    let mut pair = Pair::new("");
    pair.oracle.config.hint_text = Some("Нет кода".into());
    pair.viewer.config.hint_text = Some("Нет кода".into());
    let (a, b) = pair.frame(vec![]);
    let ha = a.find_text("Нет кода").expect("подсказка TextEdit");
    let hb = b.find_text("Нет кода").expect("подсказка Virtual");
    assert_eq!(ha.pos, hb.pos);
    let color = |hit: &egui_test_rig::TextHit| hit.galley.job.sections[0].format.color;
    assert_eq!(color(&ha), color(&hb));
}

#[test]
fn virtual_hostile_inputs_do_not_panic_or_move_the_caret() {
    let rig = rig();
    let mut editor = virtual_editor("ab\r\nЖук世\n");
    focus(&rig, &mut editor);
    editor.set_cursor(1, 1);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    for bad in [
        egui::pos2(f32::NAN, 10.0),
        egui::pos2(10.0, f32::INFINITY),
        egui::pos2(f32::NEG_INFINITY, f32::NAN),
        egui::pos2(f32::MAX, f32::MIN),
    ] {
        rig.frame_dt(1.0, ev::click(bad, Modifiers::NONE), |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(vec![egui::Event::PointerMoved(bad)], |ui| {
            editor.show(ui, "editor");
        });
    }
    assert_eq!(editor.text(), "ab\r\nЖук世\n");
    // Диапазоны вне документа и не на границе символа отклоняются.
    for bad in [5..6, 0..99, 4..30] {
        assert_eq!(
            editor.select_range(bad),
            Err(code_editor::EditError::InvalidRange)
        );
    }
    // Каретка за концом нового (короткого) документа ограничивается.
    editor.set_cursor(1, 4);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    editor.replace_text_keep_view("x");
    for key in [Key::ArrowDown, Key::End, Key::ArrowRight, Key::PageDown] {
        rig.frame(ev::key(key, SHIFT), |ui| {
            editor.show(ui, "editor");
        });
    }
    assert_eq!(editor.cursor(), (0, 1));

    // Двойной и тройной клик справа от CRLF-строки (TextEdit здесь падает
    // в отладочной сборке): слово и строка без паники.
    let mut crlf = virtual_editor("ab cd\r\nnext\n");
    focus(&rig, &mut crlf);
    let right = {
        let g = crlf.geometry();
        egui::pos2(
            g.text_clip().right() - 5.0,
            g.line_rect(0).unwrap().center().y,
        )
    };
    rig.frame_dt(1.0, ev::double_click(right, Modifiers::NONE), |ui| {
        crlf.show(ui, "editor");
    });
    assert_eq!(crlf.selected_text(), "cd");
    let [double, third] = triple_click(right);
    rig.frame_dt(1.0, double, |ui| {
        crlf.show(ui, "editor");
    });
    rig.frame(third, |ui| {
        crlf.show(ui, "editor");
    });
    assert!(
        crlf.selected_text().starts_with("ab cd"),
        "{:?}",
        crlf.selected_text()
    );

    // Пустой документ: все клавиши, клики и копирование.
    let mut empty = virtual_editor("");
    focus(&rig, &mut empty);
    let clip = empty.geometry().text_clip();
    let mut events = Vec::new();
    for key in [
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::Home,
        Key::End,
        Key::PageUp,
        Key::PageDown,
        Key::A,
    ] {
        for m in [Modifiers::NONE, SHIFT, COMMAND, CTRL_SHIFT] {
            events.extend(ev::key(key, m));
        }
    }
    events.push(egui::Event::Copy);
    let out = rig.frame(events, |ui| {
        empty.show(ui, "editor");
    });
    assert_eq!(out.copied_text(), None);
    let [double, third] = triple_click(clip.center());
    rig.frame_dt(1.0, double, |ui| {
        empty.show(ui, "editor");
    });
    rig.frame(third, |ui| {
        empty.show(ui, "editor");
    });
    rig.frame_dt(
        1.0,
        ev::double_click(clip.center(), Modifiers::NONE),
        |ui| {
            empty.show(ui, "editor");
        },
    );
    assert_eq!(empty.cursor(), (0, 0));
    assert_eq!(empty.selected_text(), "");
}

#[test]
fn virtual_one_megabyte_line_and_a_million_lines_stay_usable() {
    // Одна строка 1 МиБ без `\n`: слово, конец, всё — без паники.
    let unit = "v1 = v2 + 0x10; ";
    let line = unit.repeat((1 << 20) / unit.len() + 1)[..1 << 20].to_owned();
    let rig = rig();
    let mut editor = virtual_editor(&line);
    editor.config.language = Language::None;
    focus(&rig, &mut editor);
    // Левая четверть «2» в «v2» (байт 6): середина глифа у egui — уже
    // следующая позиция каретки.
    let rect = editor.geometry().offset_to_rect(6).unwrap();
    let p = egui::pos2(rect.left() + rect.width() / 4.0, rect.center().y);
    rig.frame(ev::double_click(p, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "v2");
    for (key, m) in [
        (Key::ArrowRight, COMMAND),
        (Key::End, SHIFT),
        (Key::A, COMMAND),
    ] {
        rig.frame(ev::key(key, m), |ui| {
            editor.show(ui, "editor");
        });
    }
    let out = rig.frame(vec![egui::Event::Copy], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(out.copied_text().map(|t| t.len()), Some(1 << 20));

    // 10⁶ строк: в конец, страница назад, всё и копия — весь документ.
    let text = "x\n".repeat(1_000_000);
    let mut editor = virtual_editor(&text);
    editor.config.language = Language::None;
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::End, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.cursor(), (1_000_000, 0));
    assert!(editor.visible_line_range().contains(&1_000_000));
    rig.frame(ev::key(Key::PageUp, SHIFT), |ui| {
        editor.show(ui, "editor");
    });
    assert!(editor.selected_text().len() > 10);
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    let out = rig.frame(vec![egui::Event::Copy], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(out.copied_text().map(|t| t.len()), Some(text.len()));
}

// ------------------------------------------------- семантические диапазоны

use code_editor::{
    Activation, ContextTarget, EditorHooks, EditorOutput, Hint, LineMarker, MarkerKind,
    SemanticSpan, SymbolId, UnderlineMode,
};

/// Документ с символами: `foo` (определение) и `bar`/`foo` как ссылки.
const SYMBOLS: &str = "int foo(int a) {\r\n    return bar(a) + foo(1);\r\n}\nпривет мир\n";

const FOO_DEF: SymbolId = SymbolId(1);
const BAR: SymbolId = SymbolId(2);

fn range_of(text: &str, needle: &str, nth: usize) -> std::ops::Range<usize> {
    let start = text.match_indices(needle).nth(nth).expect("есть").0;
    start..start + needle.len()
}

/// `foo` в определении — символ без ссылки; `bar` и второй `foo` — ссылки.
fn symbol_spans() -> Vec<SemanticSpan> {
    vec![
        SemanticSpan::symbol(range_of(SYMBOLS, "foo", 0), FOO_DEF),
        SemanticSpan::link(range_of(SYMBOLS, "bar", 0), BAR),
        SemanticSpan::link(range_of(SYMBOLS, "foo", 1), FOO_DEF),
    ]
}

/// Редактор только для чтения в нужном пути с готовым слоем, уже показанный.
fn symbol_editor(virtual_path: bool, rig: &Rig) -> CodeEditor {
    let mut editor = CodeEditor::new("");
    editor.config.read_only = true;
    editor.config.language = Language::C;
    editor.config.view = if virtual_path {
        ViewMode::Virtual
    } else {
        ViewMode::TextEdit
    };
    editor.set_text(SYMBOLS);
    assert_eq!(editor.set_spans(symbol_spans()), 0);
    rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    editor
}

fn middle_of(editor: &CodeEditor, byte: usize) -> egui::Pos2 {
    editor
        .geometry()
        .offset_to_rect(byte)
        .expect("видима")
        .center()
}

fn show_frame(
    rig: &Rig,
    editor: &mut CodeEditor,
    events: Vec<egui::Event>,
) -> (EditorOutput, FrameOutput) {
    let mut output = None;
    let frame = rig.frame(events, |ui| output = Some(editor.show(ui, "editor")));
    (output.unwrap(), frame)
}

#[test]
fn set_spans_validates_sorts_and_counts() {
    let mut editor = CodeEditor::new("a🙂b\r\nxyz");
    let id = SymbolId(1);
    let before = editor.spans_revision();
    let dropped = editor.set_spans(vec![
        SemanticSpan::symbol(8..10, id),
        SemanticSpan::symbol(0..1, id),
        SemanticSpan::symbol(2..3, id), // внутри эмодзи
        SemanticSpan::symbol(1..5, id),
        SemanticSpan::symbol(4..6, id), // начало внутри эмодзи
        SemanticSpan::symbol(5..5, id), // пустой
        SemanticSpan::symbol(0..1, SymbolId(2)), // тот же диапазон: первый побеждает
        SemanticSpan::link(6..9, id),   // через CRLF: многострочные допустимы
        SemanticSpan::symbol(9..99, id), // за документом
    ]);
    // 2..3, 4..6, 5..5, 0..1 (второй), 8..10 (пересекает 6..9), 9..99.
    assert_eq!(dropped, 6);
    let spans = editor.spans();
    let ranges: Vec<_> = spans.iter().map(|s| s.range.clone()).collect();
    assert_eq!(ranges, vec![0..1, 1..5, 6..9]);
    assert_eq!(spans[0].symbol, Some(id), "первый побеждает");
    assert!(spans[2].link);
    assert_eq!(editor.span_at(3).map(|s| s.range.clone()), Some(1..5));
    assert_eq!(editor.span_at(7).map(|s| s.range.clone()), Some(6..9));
    assert!(editor.span_at(5).is_none() && editor.span_at(9).is_none());
    assert!(editor.span_at(99).is_none());
    let revision = editor.spans_revision();
    assert_ne!(revision, before);
    // Тот же слой повторно: ревизия не растёт (нет лишней перекраски).
    editor.set_spans(spans.to_vec());
    assert_eq!(editor.spans_revision(), revision);
    // Пустой слой на пустом — тоже.
    let mut empty = CodeEditor::new("abc");
    assert_eq!(empty.set_spans(vec![]), 0);
    assert_eq!(empty.spans_revision(), 0);
    // Замена документа очищает.
    editor.set_text("new");
    assert!(editor.spans().is_empty());
    assert_ne!(editor.spans_revision(), revision);
}

#[test]
fn spans_are_cleared_by_edits_and_reported_once() {
    let rig = quiet_rig();
    let mut editor = CodeEditor::new(SYMBOLS);
    editor.config.language = Language::C;
    editor.set_spans(symbol_spans());
    let id = focus(&rig, &mut editor);
    let (out, _) = show_frame(&rig, &mut editor, vec![]);
    assert!(!out.spans_cleared);
    assert_eq!(out.invalid_spans, 0);
    assert!(rig.ctx().memory(|m| m.has_focus(id)));
    // Ввод пользователя.
    let (out, _) = show_frame(&rig, &mut editor, ev::text("x"));
    assert!(out.changed && out.spans_cleared, "{:?}", editor.text());
    assert!(editor.spans().is_empty());
    let (out, _) = show_frame(&rig, &mut editor, vec![]);
    assert!(!out.spans_cleared, "сообщается один раз");
    // Программная правка и замена документа.
    for step in 0..2 {
        editor.set_spans(vec![SemanticSpan::symbol(0..1, FOO_DEF)]);
        if step == 0 {
            editor.edit(0..1, "Z").unwrap();
        } else {
            editor.load_text("fresh", LoadOptions::keep_view());
        }
        assert!(editor.spans().is_empty(), "шаг {step}");
        let (out, _) = show_frame(&rig, &mut editor, vec![]);
        assert!(out.spans_cleared, "шаг {step}");
    }
    // Отброшенные диапазоны остаются в выводе кадра.
    let mut editor = CodeEditor::new("ab");
    editor.set_spans(vec![
        SemanticSpan::symbol(0..1, FOO_DEF),
        SemanticSpan::symbol(1..9, FOO_DEF),
    ]);
    let (out, _) = show_frame(&rig, &mut editor, vec![]);
    assert_eq!(out.invalid_spans, 1);
}

fn underline_segments(frame: &FrameOutput, color: egui::Color32) -> usize {
    frame
        .flat()
        .iter()
        .filter(|shape| matches!(shape, Shape::LineSegment { stroke, .. } if stroke.color == color))
        .count()
}

#[test]
fn hover_reports_symbol_offset_hand_and_underline_in_both_paths() {
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        let link = editor.theme.symbol_link;
        let bar = range_of(SYMBOLS, "bar", 0);
        // Правая половина последней буквы `r` — символ под указателем, хотя
        // каретка встала бы уже за диапазоном.
        let last = editor.geometry().offset_to_rect(bar.end - 1).unwrap();
        let right_half = egui::pos2(last.right() - 1.0, last.center().y);
        let (out, frame) = show_frame(
            &rig,
            &mut editor,
            vec![egui::Event::PointerMoved(right_half)],
        );
        assert_eq!(
            out.hovered_symbol,
            Some((BAR, bar.clone())),
            "{virtual_path}"
        );
        assert_eq!(out.hovered_offset, Some(bar.end - 1));
        assert_eq!(frame.cursor_icon(), egui::CursorIcon::PointingHand);
        assert_eq!(underline_segments(&frame, link), 1, "подчёркнут только bar");
        // Правее диапазона: ни символа, ни руки, ни подчёркивания.
        let after = middle_of(&editor, bar.end);
        let (out, frame) = show_frame(&rig, &mut editor, vec![egui::Event::PointerMoved(after)]);
        assert_eq!(out.hovered_symbol, None);
        assert_eq!(out.hovered_offset, Some(bar.end));
        assert_ne!(frame.cursor_icon(), egui::CursorIcon::PointingHand);
        assert_eq!(underline_segments(&frame, link), 0);
        // Символ без ссылки: событие есть, руки и подчёркивания нет.
        let def = range_of(SYMBOLS, "foo", 0);
        let over_def = vec![egui::Event::PointerMoved(middle_of(&editor, def.start))];
        let (out, frame) = show_frame(&rig, &mut editor, over_def);
        assert_eq!(out.hovered_symbol, Some((FOO_DEF, def)));
        assert_ne!(frame.cursor_icon(), egui::CursorIcon::PointingHand);
        assert_eq!(underline_segments(&frame, link), 0);
        // Вне текста (gutter) — ничего.
        let gutter = egui::pos2(editor.geometry().text_clip().left() - 6.0, last.center().y);
        let (out, _) = show_frame(&rig, &mut editor, vec![egui::Event::PointerMoved(gutter)]);
        assert_eq!((out.hovered_symbol, out.hovered_offset), (None, None));
        // Режимы подчёркивания.
        let over_bar = egui::Event::PointerMoved(middle_of(&editor, bar.start));
        editor.config.symbol_underline = UnderlineMode::Always;
        let (_, frame) = show_frame(&rig, &mut editor, vec![egui::Event::PointerMoved(gutter)]);
        assert_eq!(
            underline_segments(&frame, link),
            2,
            "обе ссылки без наведения"
        );
        editor.config.symbol_underline = UnderlineMode::Never;
        let (_, frame) = show_frame(&rig, &mut editor, vec![over_bar]);
        assert_eq!(underline_segments(&frame, link), 0);
    }
}

#[test]
fn clicks_on_symbols_report_the_symbol_and_keep_the_caret() {
    for virtual_path in [false, true] {
        let rig = rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        let bar = range_of(SYMBOLS, "bar", 0);
        let click = ev::click(middle_of(&editor, bar.start + 1), Modifiers::NONE);
        let (out, _) = show_frame(&rig, &mut editor, click);
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        let event = out.symbol_clicked.expect("клик по символу");
        assert_eq!(
            (event.symbol, event.range.clone(), event.via),
            (BAR, bar.clone(), Activation::Click)
        );
        assert!(out.symbol_activated.is_none());
        let caret = (1, SYMBOLS.lines().nth(1).unwrap().find("bar").unwrap() + 1);
        assert_eq!(editor.cursor(), caret, "каретка как обычно: {virtual_path}");
        // Символ без `link` тоже кликается; пустое место — нет.
        let def = range_of(SYMBOLS, "foo", 0);
        let click = ev::click(middle_of(&editor, def.start), Modifiers::SHIFT);
        let (out, _) = show_frame(&rig, &mut editor, click);
        let event = out.symbol_clicked.expect("клик по символу без ссылки");
        assert_eq!((event.symbol, event.modifiers.shift), (FOO_DEF, true));
        let plain = middle_of(&editor, SYMBOLS.find("int").unwrap());
        let (out, _) = show_frame(&rig, &mut editor, ev::click(plain, Modifiers::NONE));
        assert!(out.symbol_clicked.is_none());
    }
}

#[test]
fn double_click_on_a_link_activates_without_selecting_the_word() {
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        focus(&rig, &mut editor);
        let bar = range_of(SYMBOLS, "bar", 0);
        let before = editor.cursor();
        let double = ev::double_click(middle_of(&editor, bar.start + 1), Modifiers::NONE);
        let (out, _) = show_frame(&rig, &mut editor, double);
        let event = out.symbol_activated.expect("активация");
        assert_eq!(
            (event.symbol, event.range, event.via),
            (BAR, bar.clone(), Activation::DoubleClick)
        );
        assert!(out.symbol_clicked.is_none(), "двойной клик — не ещё и клик");
        assert_eq!(
            editor.selected_text(),
            "",
            "слово не выделено: {virtual_path}"
        );
        assert_eq!(editor.cursor(), before);
        // Отмена выделения доезжает до экрана: кадр перерисован, дальше тишина.
        // egui 0.38: наведение на `ScrollArea` зажигает плавающую полосу с задержкой
        // и анимацией (`Ui::delayed_highlight`, ~12 кадров по 1/60 с) — ограниченная
        // анимация egui, не наша перерисовка; ждём её конца. Дальше остаётся лишь
        // отложенный таймер подсказки (`HoverDelay`, отсчёт `tooltip_delay` с наведения):
        // после 14 кадров до него ещё > 100 мс (часы стенда детерминированы).
        let out = rig.settle(14, |ui| {
            let out = editor.show(ui, "editor");
            assert!(out.symbol_activated.is_none());
        });
        assert_eq!(editor.selected_text(), "");
        if virtual_path {
            // Путь `TextEdit` с фокусом после клика перерисовывается и без
            // слоя диапазонов (проверено без него) — это не наша перерисовка.
            assert!(
                out.repaint_delay() > std::time::Duration::from_millis(100),
                "{:?} {:?}",
                out.repaint_delay(),
                rig.ctx().repaint_causes()
            );
        }
        // Двойной клик по символу без ссылки — слово (пауза: иначе egui
        // сочтёт клики продолжением прежних).
        rig.frame_dt(1.0, vec![], |ui| {
            editor.show(ui, "editor");
        });
        let def = range_of(SYMBOLS, "foo", 0);
        let double = ev::double_click(middle_of(&editor, def.start), Modifiers::NONE);
        let (out, _) = show_frame(&rig, &mut editor, double);
        assert!(out.symbol_activated.is_none());
        // Выделение TextEdit отдаёт со следующего кадра.
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.selected_text(), "foo", "{virtual_path}");
        // Опция выключена — слово выделяется и у ссылки.
        editor.config.activate_on_double_click = false;
        rig.frame_dt(1.0, vec![], |ui| {
            editor.show(ui, "editor");
        });
        let double = ev::double_click(middle_of(&editor, bar.start + 1), Modifiers::NONE);
        let (out, _) = show_frame(&rig, &mut editor, double);
        assert!(out.symbol_activated.is_none());
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.selected_text(), "bar");
    }
}

#[test]
fn enter_activates_the_link_under_the_caret_only_in_read_only_mode() {
    let enter = || ev::key(Key::Enter, Modifiers::NONE);
    let column_of_bar = SYMBOLS.lines().nth(1).unwrap().find("bar").unwrap();
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        focus(&rig, &mut editor);
        let bar = range_of(SYMBOLS, "bar", 0);
        // Каретка внутри и сразу за концом диапазона.
        for column in [column_of_bar + 1, column_of_bar + 3] {
            editor.set_cursor(1, column);
            rig.frame(vec![], |ui| {
                editor.show(ui, "editor");
            });
            assert_eq!(
                editor.symbol_at_cursor().map(|s| s.0),
                Some(BAR),
                "{column}"
            );
            let mut seen = None;
            rig.frame(enter(), |ui| {
                let out = editor.show(ui, "editor");
                seen = Some((
                    out.symbol_activated,
                    ui.input(|i| i.key_pressed(Key::Enter)),
                ));
            });
            let (event, still_pressed) = seen.unwrap();
            let event = event.unwrap_or_else(|| panic!("Enter на колонке {column}"));
            assert_eq!(
                (event.symbol, event.range, event.via),
                (BAR, bar.clone(), Activation::Enter)
            );
            assert!(!still_pressed, "Enter поглощён");
        }
        // Вне ссылки Enter остаётся у виджета и ничего не активирует.
        editor.set_cursor(0, 1);
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        let mut seen = None;
        rig.frame(enter(), |ui| {
            let out = editor.show(ui, "editor");
            seen = Some((
                out.symbol_activated,
                ui.input(|i| i.key_pressed(Key::Enter)),
            ));
        });
        assert_eq!(seen.unwrap(), (None, true));
    }
    // Editable: Enter остаётся вводом и ничего не активирует.
    let rig = quiet_rig();
    let mut editor = CodeEditor::new(SYMBOLS);
    editor.config.language = Language::C;
    editor.set_spans(symbol_spans());
    focus(&rig, &mut editor);
    editor.set_cursor(1, column_of_bar + 1);
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    let (out, _) = show_frame(&rig, &mut editor, enter());
    assert!(out.symbol_activated.is_none());
    assert!(
        out.changed && editor.text().contains("b\nar"),
        "{:?}",
        editor.text()
    );
}

struct MenuHooks {
    targets: Vec<ContextTarget>,
}

impl EditorHooks for MenuHooks {
    fn context_menu(&mut self, ui: &mut egui::Ui, target: &ContextTarget) {
        self.targets.push(target.clone());
        let _ = ui.button("Rename symbol");
    }
}

#[test]
fn right_click_reports_the_target_and_draws_the_menu_in_the_skin() {
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        let bar = range_of(SYMBOLS, "bar", 0);
        let on_bar = middle_of(&editor, bar.start + 1);
        // Событие приходит всегда, меню — только по `context_menu`.
        let (out, frame) = show_frame(&rig, &mut editor, ev::right_click(on_bar, Modifiers::NONE));
        let gutter_rect = out.gutter_rect;
        let target = out.context.expect("правый клик");
        assert_eq!(target.symbol, Some((BAR, bar.clone())));
        assert_eq!(
            (target.offset, target.line, target.in_gutter),
            (Some(bar.start + 1), Some(1), false)
        );
        assert_eq!(target.selection, None);
        assert!(!frame.has_text("Rename symbol"));
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        // Строка в gutter.
        let gutter = egui::pos2(gutter_rect.center().x, on_bar.y);
        let (out, _) = show_frame(&rig, &mut editor, ev::right_click(gutter, Modifiers::NONE));
        let target = out.context.expect("правый клик по gutter");
        assert_eq!(
            (target.in_gutter, target.offset, target.line),
            (true, None, Some(1))
        );

        // Меню: открывается, живёт, закрывается выбором пункта.
        editor.config.context_menu = true;
        let mut hooks = MenuHooks { targets: vec![] };
        let skin_bg = editor.theme.overlay.bg;
        let mut shown = None;
        let frame = rig.frame(ev::right_click(on_bar, Modifiers::NONE), |ui| {
            shown = Some(editor.show_with(ui, "editor", &mut hooks));
        });
        assert!(shown.unwrap().context.is_some());
        let _ = frame;
        // Область меню egui показывает со следующего кадра (измерение).
        let frame = rig.settle(20, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(
            frame.has_text("Rename symbol"),
            "{virtual_path}: {:?}",
            frame.texts()
        );
        assert!(!frame.rects_with_fill(skin_bg).is_empty(), "панель в скине");
        assert_eq!(
            hooks.targets.last().unwrap().symbol,
            Some((BAR, bar.clone()))
        );
        let button = frame.find_text("Rename symbol").unwrap().pos;
        let click = ev::click(button + egui::vec2(4.0, 4.0), Modifiers::NONE);
        rig.frame(click, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        let frame = rig.settle(3, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(!frame.has_text("Rename symbol"), "закрыто выбором пункта");
    }
}

struct HintHooks {
    calls: Vec<SymbolId>,
}

impl EditorHooks for HintHooks {
    fn symbol_hint(&mut self, symbol: SymbolId, _: std::ops::Range<usize>, out: &mut Hint) -> bool {
        self.calls.push(symbol);
        if symbol == FOO_DEF {
            return false;
        }
        out.title("bar-title").dim("описание");
        true
    }
}

#[test]
fn symbol_hint_appears_after_the_delay_is_cached_and_costs_no_idle_frames() {
    let max = std::time::Duration::MAX;
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.config.hint_delay = 0.25;
        let mut hooks = HintHooks { calls: vec![] };
        let bar = range_of(SYMBOLS, "bar", 0);
        let over =
            |editor: &CodeEditor, at: usize| vec![egui::Event::PointerMoved(middle_of(editor, at))];
        let start = rig.time();
        let first = rig.frame(over(&editor, bar.start + 1), |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(!first.has_text("bar-title"), "не сразу");
        assert!(
            first.repaint_delay() <= std::time::Duration::from_millis(300),
            "одна отложенная перерисовка"
        );
        let mut at = None;
        for _ in 0..30 {
            let frame = rig.frame(vec![], |ui| {
                editor.show_with(ui, "editor", &mut hooks);
            });
            if frame.has_text("bar-title") {
                at = Some(rig.time() - start);
                break;
            }
        }
        assert!(at.expect("подсказка появилась") >= 0.25 - 1e-6);
        // Показанная подсказка — без перерисовок; хук позван один раз.
        let idle = rig.settle(30, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(idle.has_text("bar-title"));
        assert_eq!(idle.repaint_delay(), max, "{virtual_path}");
        assert_eq!(hooks.calls, vec![BAR]);
        // Уход и возвращение: подсказка из кэша, хук не зовётся.
        let gutter = egui::pos2(editor.geometry().text_clip().left() - 6.0, 40.0);
        rig.frame(vec![egui::Event::PointerMoved(gutter)], |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        let gone = rig.settle(4, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(!gone.has_text("bar-title"));
        rig.frame(over(&editor, bar.start + 1), |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        let back = rig.settle(30, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(back.has_text("bar-title"));
        assert_eq!(hooks.calls, vec![BAR], "кэш по символу");
        // Символ без подсказки: хук один раз, подсказки нет, дальше тишина.
        let def = range_of(SYMBOLS, "foo", 1);
        rig.frame(over(&editor, def.start), |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        let none = rig.settle(40, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert!(!none.has_text("bar-title"));
        assert_eq!(hooks.calls, vec![BAR, FOO_DEF]);
        assert_eq!(none.repaint_delay(), max);
        // Новый слой сбрасывает кэш.
        editor.set_spans(vec![
            SemanticSpan::link(bar.clone(), BAR),
            SemanticSpan::symbol(0..3, SymbolId(9)),
        ]);
        rig.settle(2, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        rig.frame(over(&editor, bar.start + 1), |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        rig.settle(30, |ui| {
            editor.show_with(ui, "editor", &mut hooks);
        });
        assert_eq!(hooks.calls, vec![BAR, FOO_DEF, BAR]);
        // Без хуков (`show`) подсказки нет и лишних перерисовок нет.
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        rig.frame(over(&editor, bar.start + 1), |ui| {
            editor.show(ui, "editor");
        });
        let plain = rig.settle(40, |ui| {
            editor.show(ui, "editor");
        });
        assert!(!plain.has_text("bar-title"));
        assert_eq!(plain.repaint_delay(), max);
    }
}

#[test]
fn spans_recolor_tokens_in_the_virtual_window() {
    let rig = quiet_rig();
    let mut editor = symbol_editor(true, &rig);
    let foo = range_of(SYMBOLS, "foo", 0);
    let bar = range_of(SYMBOLS, "bar", 0);
    editor.set_spans(vec![
        SemanticSpan::styled(foo.clone(), TokenKind::Global),
        SemanticSpan::link(bar.clone(), BAR).with_kind(TokenKind::Import),
    ]);
    let out = rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    let colors = |needle: &str| {
        let (_, galley) = out
            .galleys()
            .into_iter()
            .find(|(_, g)| g.text() == needle)
            .unwrap_or_else(|| panic!("{needle}: {:?}", out.texts()));
        galley
            .job
            .sections
            .iter()
            .map(|s| {
                (
                    galley.job.text[s.byte_range.start.0..s.byte_range.end.0].to_owned(),
                    s.format.color,
                )
            })
            .collect::<Vec<_>>()
    };
    let syntax = editor.theme.syntax.clone();
    let first = colors("int foo(int a) {\r");
    assert!(first.contains(&("foo".into(), syntax.global)), "{first:?}");
    assert!(
        first
            .iter()
            .any(|(t, c)| t == "int" && *c == syntax.type_name)
    );
    let second = colors("    return bar(a) + foo(1);\r");
    assert!(
        second.contains(&("bar".into(), syntax.import)),
        "{second:?}"
    );
    // Второй `foo` без диапазона — как раскрасил лексер.
    assert!(
        second
            .iter()
            .any(|(t, c)| t == "foo" && *c == syntax.function)
    );
    // Перекраска исчезает вместе со слоем.
    editor.set_spans(vec![]);
    let out = rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    let (_, galley) = out
        .galleys()
        .into_iter()
        .find(|(_, g)| g.text() == "int foo(int a) {\r")
        .unwrap();
    assert!(
        galley
            .job
            .sections
            .iter()
            .all(|s| s.format.color != syntax.global)
    );
}

#[test]
fn marker_hints_use_the_overlay_skin_in_both_paths() {
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.set_markers(vec![LineMarker {
            line: 1,
            kind: MarkerKind::Warning,
            message: "marker-note".into(),
        }]);
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        let gutter = editor.geometry().text_clip().left() - 18.0;
        let y = editor.geometry().line_rect(1).unwrap().center().y;
        let skin_bg = editor.theme.overlay.bg;
        rig.frame(
            vec![egui::Event::PointerMoved(egui::pos2(gutter, y))],
            |ui| {
                editor.show(ui, "editor");
            },
        );
        let mut shown = None;
        for _ in 0..90 {
            let frame = rig.frame(vec![], |ui| {
                editor.show(ui, "editor");
            });
            if frame.has_text("marker-note") {
                shown = Some(frame);
                break;
            }
        }
        assert!(shown.is_some(), "подсказка маркера: {virtual_path}");
        // Подсказка проявляется плавно: цвет панели — после анимации.
        let frame = rig.settle(30, |ui| {
            editor.show(ui, "editor");
        });
        assert!(!frame.rects_with_fill(skin_bg).is_empty(), "панель в скине");
    }
}

#[test]
fn spans_without_hooks_or_events_add_no_idle_frames_and_empty_layer_costs_nothing() {
    for virtual_path in [false, true] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        let idle = rig.settle(30, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            idle.repaint_delay(),
            std::time::Duration::MAX,
            "{virtual_path}"
        );
        // Пустой слой: наведение ничего не сообщает и не просит кадров.
        editor.set_spans(vec![]);
        let bar = range_of(SYMBOLS, "bar", 0);
        let over_bar = vec![egui::Event::PointerMoved(middle_of(&editor, bar.start))];
        let (out, _) = show_frame(&rig, &mut editor, over_bar);
        assert!(out.hovered_symbol.is_none() && out.hovered_offset.is_none());
        let idle = rig.settle(30, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
    }
}

// ---------------------------------------------------- вхождения и слои хоста

use code_editor::{GutterLabel, InlineText, LineHighlight, RangeHighlight};
use egui::Color32;

const PATHS: [bool; 2] = [false, true];

/// Редактор только для чтения в нужном пути, уже показанный.
fn layered_editor(virtual_path: bool, rig: &Rig, text: &str) -> CodeEditor {
    let mut editor = CodeEditor::new("");
    editor.config.read_only = true;
    editor.config.language = Language::C;
    editor.config.view = if virtual_path {
        ViewMode::Virtual
    } else {
        ViewMode::TextEdit
    };
    editor.set_text(text);
    rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    editor
}

fn hover(rig: &Rig, editor: &mut CodeEditor, pos: egui::Pos2) -> FrameOutput {
    show_frame(rig, editor, vec![egui::Event::PointerMoved(pos)]).1
}

/// Указатель над серединой символа, начинающегося в байте `byte`.
fn hover_byte(rig: &Rig, editor: &mut CodeEditor, byte: usize) -> FrameOutput {
    let pos = middle_of(editor, byte);
    hover(rig, editor, pos)
}

/// Левые верхние углы нарисованных подложек цвета `fill`.
fn fills(frame: &FrameOutput, fill: Color32) -> Vec<(f32, f32)> {
    let mut out: Vec<_> = frame
        .rects_with_fill(fill)
        .iter()
        .map(|r| (r.rect.min.x, r.rect.min.y))
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

/// Левые верхние углы символов, с которых начинаются `ranges`.
fn starts_of(editor: &CodeEditor, ranges: &[std::ops::Range<usize>]) -> Vec<(f32, f32)> {
    let mut out: Vec<_> = ranges
        .iter()
        .map(|r| {
            let rect = editor.geometry().offset_to_rect(r.start).expect("видима");
            (rect.min.x, rect.min.y)
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

const WORDS: &str =
    "int alpha = beta + alpha;\nalphabet(alpha, Alpha);\nreturn \"alpha\";\nпривет привет мир\n";

fn all_ranges(text: &str, needle: &str) -> Vec<std::ops::Range<usize>> {
    text.match_indices(needle)
        .map(|(at, _)| at..at + needle.len())
        .collect()
}

#[test]
fn occurrences_are_off_by_default_and_follow_the_word_under_the_pointer() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = layered_editor(virtual_path, &rig, WORDS);
        let color = editor.theme.occurrence;
        let alpha = range_of(WORDS, "alpha", 0);
        let over_alpha = middle_of(&editor, alpha.start + 1);
        // По умолчанию выключено: ни одной подложки.
        let frame = hover(&rig, &mut editor, over_alpha);
        assert!(fills(&frame, color).is_empty(), "{virtual_path}");
        editor.config.highlight_occurrences = true;
        let frame = hover(&rig, &mut editor, over_alpha);
        // Целые слова, с учётом регистра: `alphabet` и `Alpha` не берутся;
        // сравнение — по тексту, поэтому литерал `"alpha"` тоже.
        let expected: Vec<_> = all_ranges(WORDS, "alpha")
            .into_iter()
            .filter(|r| !WORDS[r.end..].chars().next().unwrap().is_alphanumeric())
            .collect();
        assert_eq!(expected.len(), 4);
        assert_eq!(
            fills(&frame, color),
            starts_of(&editor, &expected),
            "{virtual_path}"
        );
        // Указатель ушёл с текста и каретка не в фокусе — подсветки нет.
        let gutter = egui::pos2(editor.geometry().text_clip().left() - 6.0, 5.0);
        let frame = hover(&rig, &mut editor, gutter);
        assert!(fills(&frame, color).is_empty());
        // Кириллица — тоже слово.
        let hello = range_of(WORDS, "привет", 0);
        let frame = hover_byte(&rig, &mut editor, hello.start);
        assert_eq!(
            fills(&frame, color),
            starts_of(&editor, &all_ranges(WORDS, "привет"))
        );
    }
}

#[test]
fn keywords_numbers_and_punctuation_are_not_keys() {
    const SRC: &str = "return a; return b + 1;\n";
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = layered_editor(virtual_path, &rig, SRC);
        editor.config.highlight_occurrences = true;
        let color = editor.theme.occurrence;
        for (needle, nth) in [("return", 0), ("return", 1), ("1", 0), ("+", 0), (";", 0)] {
            let at = range_of(SRC, needle, nth).start;
            let frame = hover_byte(&rig, &mut editor, at);
            assert!(
                fills(&frame, color).is_empty(),
                "{needle:?}#{nth}: {virtual_path}"
            );
        }
        let at = range_of(SRC, "a", 0).start;
        let frame = hover_byte(&rig, &mut editor, at);
        assert_eq!(fills(&frame, color).len(), 1, "идентификатор — ключ");
    }
}

#[test]
fn occurrences_use_the_host_symbol_and_the_caret_in_focus_without_a_selection() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.config.highlight_occurrences = true;
        let color = editor.theme.occurrence;
        // Символ хоста: определение и ссылка `foo` — один ключ; `bar` — другой.
        let foo = [range_of(SYMBOLS, "foo", 0), range_of(SYMBOLS, "foo", 1)];
        let frame = hover_byte(&rig, &mut editor, foo[1].start);
        assert_eq!(fills(&frame, color), starts_of(&editor, &foo));
        let bar = range_of(SYMBOLS, "bar", 0);
        let frame = hover_byte(&rig, &mut editor, bar.start);
        assert_eq!(
            fills(&frame, color),
            starts_of(&editor, std::slice::from_ref(&bar))
        );
        // Без фокуса каретка ключа не даёт.
        let out_of_text = egui::pos2(editor.geometry().text_clip().left() - 6.0, 5.0);
        let frame = hover(&rig, &mut editor, out_of_text);
        assert!(fills(&frame, color).is_empty(), "{virtual_path}");
        // Клик ставит каретку и фокус; указатель уходит — ключ по каретке.
        let id = focus(&rig, &mut editor);
        rig.frame(ev::click(middle_of(&editor, foo[0].start), n()), |ui| {
            editor.show(ui, "editor");
        });
        assert!(rig.ctx().memory(|m| m.has_focus(id)));
        let frame = hover(&rig, &mut editor, out_of_text);
        assert_eq!(fills(&frame, color), starts_of(&editor, &foo), "каретка");
        // Выделение ключа не даёт.
        rig.frame(ev::key(Key::ArrowRight, SHIFT), |ui| {
            editor.show(ui, "editor");
        });
        let frame = hover(&rig, &mut editor, out_of_text);
        assert!(!editor.selected_text().is_empty());
        assert!(fills(&frame, color).is_empty(), "выделение: {virtual_path}");
    }
}

#[test]
fn occurrences_cover_only_visible_lines_and_cost_nothing_at_rest() {
    let text = "foo\n".repeat(1_000_000);
    let rig = quiet_rig();
    let mut editor = layered_editor(true, &rig, &text);
    editor.config.highlight_occurrences = true;
    let color = editor.theme.occurrence;
    let first = middle_of(&editor, 0);
    let frame = hover(&rig, &mut editor, first);
    let visible = editor.visible_line_range();
    assert_eq!(fills(&frame, color).len(), visible.len());
    assert!(visible.len() < 100);
    // Прыжок в конец: подсвечены строки конца, а не документ.
    editor.scroll_to_line(999_000, LineAlign::Top);
    rig.settle(6, |ui| {
        editor.show(ui, "editor");
    });
    let start = editor.visible_line_range().start * 4;
    let at = editor.geometry().offset_to_rect(start).unwrap();
    let frame = hover(&rig, &mut editor, at.center());
    assert_eq!(
        fills(&frame, color).len(),
        editor.visible_line_range().len()
    );
    // Покой: перерисовок нет.
    let idle = rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
}

const LINE_FILL: Color32 = Color32::from_rgba_premultiplied(120, 0, 0, 120);
const RANGE_FILL: Color32 = Color32::from_rgba_premultiplied(0, 120, 0, 120);
const BLUE_FILL: Color32 = Color32::from_rgba_premultiplied(0, 0, 90, 90);
const MAGENTA: Color32 = Color32::from_rgb(255, 0, 255);

fn index_of_rect(frame: &FrameOutput, fill: Color32) -> usize {
    frame
        .flat()
        .iter()
        .position(|s| matches!(s, Shape::Rect(r) if r.fill == fill))
        .unwrap_or_else(|| panic!("нет подложки {fill:?}"))
}

fn index_of_text(frame: &FrameOutput, needle: &str) -> usize {
    frame
        .flat()
        .iter()
        .position(|s| matches!(s, Shape::Text(t) if t.galley.text().contains(needle)))
        .unwrap_or_else(|| panic!("нет текста {needle:?}"))
}

struct Overlay {
    calls: usize,
    visible: std::ops::Range<usize>,
    clip: egui::Rect,
}

impl EditorHooks for Overlay {
    fn paint_overlay(&mut self, painter: &egui::Painter, geometry: &code_editor::EditorGeometry) {
        self.calls += 1;
        self.visible = geometry.visible_lines();
        self.clip = painter.clip_rect();
        if let Some(rect) = geometry.offset_to_rect(0) {
            painter.rect_filled(rect.expand(1.0), 0, MAGENTA);
        }
    }
}

#[test]
fn layers_are_painted_bottom_to_top_and_the_overlay_hook_sees_the_geometry() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = layered_editor(virtual_path, &rig, WORDS);
        editor.config.highlight_occurrences = true;
        editor.config.symbol_underline = UnderlineMode::Always;
        editor.set_spans(vec![SemanticSpan::link(range_of(WORDS, "beta", 0), BAR)]);
        editor.search.open = true;
        editor.search.query = "beta".into();
        editor.set_line_highlights(vec![LineHighlight {
            line: 0,
            color: LINE_FILL,
        }]);
        let dropped = editor.set_range_highlights(vec![RangeHighlight {
            range: range_of(WORDS, "alpha", 0),
            color: RANGE_FILL,
        }]);
        assert_eq!(dropped, 0);
        let id = focus(&rig, &mut editor);
        // Каретка в `alpha` (ключ вхождений) и в фокусе — строка каретки.
        editor.set_cursor(0, 5);
        let mut hook = Overlay {
            calls: 0,
            visible: 0..0,
            clip: egui::Rect::NOTHING,
        };
        for _ in 0..2 {
            rig.frame(vec![], |ui| {
                editor.show_with(ui, "editor", &mut hook);
            });
        }
        assert!(rig.ctx().memory(|m| m.has_focus(id)));
        let out_of_text = egui::pos2(editor.geometry().text_clip().left() - 6.0, 5.0);
        rig.frame(vec![egui::Event::PointerMoved(out_of_text)], |ui| {
            editor.show_with(ui, "editor", &mut hook);
        });
        let before = hook.calls;
        let frame = rig.frame(vec![], |ui| {
            editor.show_with(ui, "editor", &mut hook);
        });
        let theme = &editor.theme;
        let order = [
            index_of_rect(&frame, LINE_FILL),
            index_of_rect(&frame, theme.current_line),
            index_of_rect(&frame, RANGE_FILL),
            index_of_rect(&frame, theme.search_match),
            index_of_rect(&frame, theme.occurrence),
            index_of_text(&frame, "alpha"),
            frame
                .flat()
                .iter()
                .position(|s| matches!(s, Shape::LineSegment { stroke, .. } if stroke.color == theme.symbol_link))
                .expect("подчёркивание"),
            index_of_rect(&frame, MAGENTA),
        ];
        assert!(
            order.windows(2).all(|w| w[0] < w[1]),
            "{virtual_path}: {order:?}"
        );
        // Хук: раз за кадр, видимые строки совпадают со снимком, клип — текст.
        assert_eq!(hook.calls, before + 1, "{virtual_path}");
        assert_eq!(hook.visible, editor.geometry().visible_lines());
        assert!(!hook.visible.is_empty());
        assert_eq!(hook.clip, editor.geometry().text_clip());
    }
}

#[test]
fn line_highlights_cover_all_wrapped_rows_and_skip_lines_past_the_end() {
    let rig = Rig::new([300.0, 450.0]).warmed_up();
    let text = "word ".repeat(40) + "\nshort\n";
    let mut editor = CodeEditor::new("");
    editor.config.read_only = true;
    editor.config.word_wrap = true;
    editor.set_text(&text);
    editor.set_line_highlights(vec![
        LineHighlight {
            line: 2,
            color: BLUE_FILL,
        },
        LineHighlight {
            line: 0,
            color: LINE_FILL,
        },
        LineHighlight {
            line: 9_999,
            color: MAGENTA,
        },
    ]);
    assert_eq!(editor.line_highlights()[0].line, 0, "сортировка");
    let frame = rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    let band = editor.geometry().line_rect(0).unwrap();
    let drawn = frame.rects_with_fill(LINE_FILL);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].rect, band);
    let row = editor.geometry().line_rect(1).unwrap().height();
    assert!(
        band.height() > row * 1.5,
        "перенесённая строка — несколько рядов"
    );
    assert!(
        frame.rects_with_fill(MAGENTA).is_empty(),
        "за концом не рисуется"
    );
    // Пустая последняя строка (после финального `\n`) — тоже строка документа.
    assert_eq!(frame.rects_with_fill(BLUE_FILL).len(), 1);
}

#[test]
fn range_highlights_validate_and_die_with_the_text() {
    let text = "a🙂b\r\nxyz abc";
    let mut editor = CodeEditor::new(text);
    let layer = vec![
        RangeHighlight {
            range: 8..11,
            color: RANGE_FILL,
        },
        RangeHighlight {
            range: 0..1,
            color: RANGE_FILL,
        },
        RangeHighlight {
            range: 2..3, // внутри эмодзи
            color: RANGE_FILL,
        },
        RangeHighlight {
            range: 5..5, // пустой
            color: RANGE_FILL,
        },
        RangeHighlight {
            range: 6..99, // за документом
            color: RANGE_FILL,
        },
        RangeHighlight {
            range: 0..6, // пересекает: допустимо
            color: MAGENTA,
        },
    ];
    assert_eq!(editor.set_range_highlights(layer), 3);
    let kept: Vec<_> = editor
        .range_highlights()
        .iter()
        .map(|h| h.range.clone())
        .collect();
    assert_eq!(
        kept,
        vec![0..1, 0..6, 8..11],
        "по началу, пересечения допустимы"
    );
    let one = || {
        vec![RangeHighlight {
            range: 0..1,
            color: RANGE_FILL,
        }]
    };
    editor.edit(0..1, "Z").unwrap();
    assert!(editor.range_highlights().is_empty(), "правка очищает");
    editor.set_range_highlights(one());
    editor.load_text("new", LoadOptions::keep_view());
    assert!(
        editor.range_highlights().is_empty(),
        "load_text очищает всегда"
    );
    editor.set_range_highlights(one());
    editor.set_text("new");
    assert!(editor.range_highlights().is_empty());
}

#[test]
fn range_highlights_draw_one_rect_per_row_and_overlaps_stack_in_order() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = layered_editor(virtual_path, &rig, WORDS);
        // Хвост первой строки, вся вторая, начало третьей.
        let multi = range_of(WORDS, "beta", 0).start..range_of(WORDS, "return", 0).start + 3;
        // Внутри первого диапазона, но позже по началу: рисуется поверх.
        let inner = range_of(WORDS, "alphabet", 0);
        editor.set_range_highlights(vec![
            RangeHighlight {
                range: inner,
                color: BLUE_FILL,
            },
            RangeHighlight {
                range: multi.clone(),
                color: RANGE_FILL,
            },
        ]);
        let frame = rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        let mut rects = Vec::new();
        editor.geometry().range_rects(multi, &mut rects);
        assert_eq!(rects.len(), 3, "{virtual_path}");
        assert_eq!(frame.rects_with_fill(RANGE_FILL).len(), 3);
        assert_eq!(frame.rects_with_fill(BLUE_FILL).len(), 1);
        assert!(index_of_rect(&frame, RANGE_FILL) < index_of_rect(&frame, BLUE_FILL));
    }
}

#[test]
fn custom_marker_draws_the_glyph_or_a_dot_and_hints_through_the_skin() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = layered_editor(virtual_path, &rig, WORDS);
        let red = Color32::from_rgb(250, 60, 60);
        let blue = Color32::from_rgb(60, 60, 250);
        editor.set_markers(vec![
            LineMarker {
                line: 0,
                kind: MarkerKind::Custom {
                    glyph: '▶',
                    color: red,
                },
                message: "current-address".into(),
            },
            LineMarker {
                line: 1,
                kind: MarkerKind::Custom {
                    glyph: '\t',
                    color: blue,
                },
                message: String::new(),
            },
        ]);
        let frame = rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        let glyph = frame
            .text_hits()
            .into_iter()
            .find(|t| t.text == "▶")
            .unwrap_or_else(|| panic!("глиф: {:?}", frame.texts()));
        assert_eq!(glyph.color, red);
        let gutter = editor.geometry().text_clip().left();
        assert!(glyph.pos.x < gutter, "в полосе маркеров");
        // Управляющий символ — точка цвета маркера.
        let dots = frame
            .flat()
            .iter()
            .filter(|s| matches!(s, Shape::Circle(c) if c.fill == blue))
            .count();
        assert_eq!(dots, 1);
        // Подсказка — в скине.
        let y = editor.geometry().line_rect(0).unwrap().center().y;
        let at = egui::pos2(gutter - 18.0, y);
        rig.frame(vec![egui::Event::PointerMoved(at)], |ui| {
            editor.show(ui, "editor");
        });
        let mut shown = false;
        for _ in 0..90 {
            let frame = rig.frame(vec![], |ui| {
                editor.show(ui, "editor");
            });
            if frame.has_text("current-address") {
                shown = true;
                break;
            }
        }
        assert!(shown, "подсказка Custom-маркера: {virtual_path}");
    }
}

/// Ширина цифры шрифта редактора.
fn digit_width(rig: &Rig) -> f32 {
    let mut width = 0.0;
    rig.frame(vec![], |ui| {
        width = ui.fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(14.0), '0'));
    });
    width
}

#[test]
fn gutter_label_column_shifts_the_text_by_a_width_independent_of_scrolling() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
        let mut editor = layered_editor(virtual_path, &rig, &text);
        let base = editor.geometry().text_clip().left();
        let digit = digit_width(&rig);
        // Без меток и с нулевым минимумом колонки нет.
        editor.set_gutter_labels(vec![]);
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.geometry().text_clip().left(), base);
        // Минимум задаёт ширину заранее.
        editor.config.gutter_label_min_chars = 6;
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        let min = editor.geometry().text_clip().left();
        assert!(
            (min - base - (6.0 * digit + 8.0)).abs() < 0.01,
            "{virtual_path}"
        );
        // Метки длиннее минимума расширяют колонку; санация: перевод строки
        // режет, длина ограничена 32 символами.
        editor.set_gutter_labels(vec![
            GutterLabel {
                line: 3,
                text: "0x00401000\nignored".into(),
            },
            GutterLabel {
                line: 200,
                text: "0x1".into(),
            },
            GutterLabel {
                line: 5,
                text: "w".repeat(80),
            },
            GutterLabel {
                line: 7,
                text: String::new(),
            },
        ]);
        assert_eq!(editor.gutter_labels().len(), 3);
        assert_eq!(editor.gutter_labels()[1].text.chars().count(), 32);
        assert!(editor.gutter_labels()[1].text.ends_with('…'));
        let frame = rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        let wide = editor.geometry().text_clip().left();
        assert!(
            (wide - base - (32.0 * digit + 8.0)).abs() < 0.01,
            "{virtual_path}"
        );
        let label = frame
            .text_hits()
            .into_iter()
            .find(|t| t.text == "0x00401000")
            .expect("метка нарисована в gutter");
        assert_eq!(label.color, editor.theme.gutter_label);
        assert!(label.pos.x < wide);
        // Прокрутка к строке без меток колонку не меняет.
        editor.scroll_to_line(250, LineAlign::Top);
        rig.settle(6, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.geometry().text_clip().left(), wide);
        // Метки не часть документа.
        assert!(!editor.text().contains("0x00401000"));
    }
}

#[test]
fn inline_text_is_painting_only_and_widens_the_scroll_area() {
    for virtual_path in PATHS {
        let rig = Rig::new([300.0, 450.0]).warmed_up();
        let text = "short\nsecond line\n";
        let mut editor = CodeEditor::new("");
        editor.config.read_only = true;
        editor.config.view = if virtual_path {
            ViewMode::Virtual
        } else {
            ViewMode::TextEdit
        };
        editor.set_text(text);
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        let long = "// inline ".to_owned() + &"w".repeat(80);
        editor.set_inline_suffix(vec![
            InlineText {
                line: 0,
                text: long.clone(),
                color: None,
            },
            InlineText {
                line: 0,
                text: "tail\r\nignored".into(),
                color: Some(MAGENTA),
            },
            InlineText {
                line: 1,
                text: "\u{7}x".into(),
                color: None,
            },
            InlineText {
                line: 1,
                text: String::new(),
                color: None,
            },
        ]);
        let frame = rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        // Рисуется один раз на строку: части через пробел, санация.
        let hit = frame
            .text_hits()
            .into_iter()
            .find(|t| t.text.starts_with("// inline"))
            .unwrap_or_else(|| panic!("{:?}", frame.texts()));
        assert_eq!(hit.text, format!("{long} tail"));
        let end = editor.geometry().offset_to_rect(5).unwrap();
        assert!(hit.pos.x > end.right(), "после конца строки с зазором");
        assert!(frame.has_text("\u{FFFD}x"));
        // Документ, поиск, выделение и каретка inline не видят.
        assert_eq!(editor.text(), text);
        editor.search.open = true;
        editor.search.query = "inline".into();
        editor.refresh_search();
        assert!(editor.search.matches().is_empty());
        editor.search.open = false;
        // Клик в зоне inline — каретка в конец строки.
        let click = egui::pos2(hit.pos.x + 20.0, hit.pos.y + 4.0);
        let focus_id = focus(&rig, &mut editor);
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(ev::click(click, n()), |ui| {
            editor.show(ui, "editor");
        });
        // Каретку клика TextEdit отдаёт со следующего кадра.
        rig.frame(vec![], |ui| {
            editor.show(ui, "editor");
        });
        assert!(rig.ctx().memory(|m| m.has_focus(focus_id)));
        assert_eq!(editor.cursor(), (0, 5), "{virtual_path}");
        assert_eq!(editor.selected_text(), "");
        // Ширина прокрутки учитывает inline: содержимое уезжает влево.
        let left0 = editor.geometry().offset_to_rect(0).unwrap().left();
        rig.frame(vec![ev::wheel(egui::vec2(-2_000.0, 0.0), n())], |ui| {
            editor.show(ui, "editor");
        });
        rig.settle(8, |ui| {
            editor.show(ui, "editor");
        });
        let left1 = editor.geometry().offset_to_rect(0).unwrap().left();
        assert!(left0 - left1 > 100.0, "{virtual_path}: {left0} -> {left1}");
        // Дальше по вертикали (inline-строка ушла за край) ширина та же.
        let many: String = (0..300).map(|i| format!("l{i}\n")).collect();
        editor.load_text(text.to_owned() + &many, LoadOptions::keep_view());
        editor.set_inline_suffix(vec![InlineText {
            line: 0,
            text: long,
            color: None,
        }]);
        rig.settle(4, |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(vec![ev::wheel(egui::vec2(-2_000.0, 0.0), n())], |ui| {
            editor.show(ui, "editor");
        });
        rig.settle(8, |ui| {
            editor.show(ui, "editor");
        });
        let reach = editor.geometry().offset_to_rect(0).unwrap().left();
        editor.scroll_to_line(250, LineAlign::Top);
        rig.settle(8, |ui| {
            editor.show(ui, "editor");
        });
        rig.frame(vec![ev::wheel(egui::vec2(-2_000.0, 0.0), n())], |ui| {
            editor.show(ui, "editor");
        });
        rig.settle(8, |ui| {
            editor.show(ui, "editor");
        });
        let first = editor.visible_line_range().start;
        let start = editor.text().lines().take(first).map(|l| l.len() + 1).sum();
        let shifted = editor.geometry().offset_to_rect(start).unwrap().left();
        assert!(
            (shifted - reach).abs() < 1.0,
            "{virtual_path}: максимум прокрутки {reach} -> {shifted}"
        );
    }
}

#[test]
fn layers_cost_nothing_when_cleared_and_idle_frames_stay_quiet() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut plain = layered_editor(virtual_path, &rig, WORDS);
        let reference = rig.settle(40, |ui| {
            plain.show(ui, "editor");
        });
        let mut editor = layered_editor(virtual_path, &rig, WORDS);
        editor.set_line_highlights(vec![LineHighlight {
            line: 0,
            color: LINE_FILL,
        }]);
        editor.set_range_highlights(vec![RangeHighlight {
            range: 0..3,
            color: RANGE_FILL,
        }]);
        editor.set_inline_suffix(vec![InlineText {
            line: 0,
            text: "x".into(),
            color: None,
        }]);
        editor.set_gutter_labels(vec![GutterLabel {
            line: 0,
            text: "0x1".into(),
        }]);
        editor.config.highlight_occurrences = true;
        let layered = rig.settle(40, |ui| {
            editor.show(ui, "editor");
        });
        assert_ne!(fingerprint(&layered), fingerprint(&reference));
        assert_eq!(
            layered.repaint_delay(),
            std::time::Duration::MAX,
            "{virtual_path}"
        );
        // Слои сняты — кадр побитово такой же, как без них.
        editor.set_line_highlights(vec![]);
        editor.set_range_highlights(vec![]);
        editor.set_inline_suffix(vec![]);
        editor.set_gutter_labels(vec![]);
        editor.config.highlight_occurrences = false;
        let cleared = rig.settle(40, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            fingerprint(&cleared),
            fingerprint(&reference),
            "{virtual_path}"
        );
    }
}

#[test]
fn a_million_lines_of_layers_stay_visible_window_only() {
    let rig = quiet_rig();
    let text = "foo bar\n".repeat(1_000_000);
    let mut editor = layered_editor(true, &rig, &text);
    editor.config.highlight_occurrences = true;
    let lines = 1_000_000;
    editor.set_line_highlights(
        (0..lines)
            .map(|line| LineHighlight {
                line,
                color: LINE_FILL,
            })
            .collect(),
    );
    let dropped = editor.set_range_highlights(
        (0..lines)
            .map(|line| RangeHighlight {
                range: line * 8..line * 8 + 3,
                color: RANGE_FILL,
            })
            .chain([RangeHighlight {
                range: 0..text.len(),
                color: MAGENTA,
            }])
            .collect(),
    );
    assert_eq!(dropped, 0);
    editor.set_inline_suffix(
        (0..lines)
            .map(|line| InlineText {
                line,
                text: format!("; {line}"),
                color: None,
            })
            .collect(),
    );
    editor.set_gutter_labels(
        (0..lines)
            .map(|line| GutterLabel {
                line,
                text: format!("{line:x}"),
            })
            .collect(),
    );
    rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    editor.scroll_to_line(999_000, LineAlign::Top);
    rig.settle(8, |ui| {
        editor.show(ui, "editor");
    });
    // Минимум по нескольким сериям: устойчив к фоновой нагрузке (параллельные тесты гейта),
    // но по-прежнему ловит рост стоимости кадра с числом строк.
    let mut frame = None;
    let mut per_frame = std::time::Duration::MAX;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        for _ in 0..10 {
            frame = Some(rig.frame(vec![], |ui| {
                editor.show(ui, "editor");
            }));
        }
        per_frame = per_frame.min(started.elapsed() / 10);
    }
    let frame = frame.unwrap();
    let visible = editor.visible_line_range();
    // Фигуры слоёв — только видимые строки (по одной подложке на строку).
    assert_eq!(frame.rects_with_fill(LINE_FILL).len(), visible.len());
    assert_eq!(frame.rects_with_fill(RANGE_FILL).len(), visible.len());
    assert!(frame.flat().len() < 40 * visible.len().max(1));
    assert!(
        per_frame < std::time::Duration::from_millis(250),
        "{per_frame:?}"
    );
}

// ------------------------------------------- клавиши хоста, gutter, меню

use code_editor::{EditorLabels, HostKey};
use egui::{Event, KeyboardShortcut};

fn shortcut(modifiers: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(modifiers, key)
}

/// Нажатие клавиши и её `Text`, как их присылает `egui-winit`.
fn typed(key: Key, modifiers: Modifiers, text: &str) -> Vec<Event> {
    vec![
        ev::key_event(key, true, modifiers),
        Event::Text(text.to_owned()),
        ev::key_event(key, false, modifiers),
    ]
}

/// Кадр с событиями; вместе с выводом — события, которые видит `ctx.input`
/// после `show`.
fn show_seen(rig: &Rig, editor: &mut CodeEditor, events: Vec<Event>) -> (EditorOutput, Vec<Event>) {
    let mut output = None;
    let mut seen = Vec::new();
    rig.frame(events, |ui| {
        output = Some(editor.show(ui, "editor"));
        seen = ui.input(|i| i.events.clone());
    });
    (output.unwrap(), seen)
}

fn pressed_key(seen: &[Event], key: Key) -> bool {
    seen.iter()
        .any(|e| matches!(e, Event::Key { key: k, pressed: true, .. } if *k == key))
}

fn has_text_event(seen: &[Event]) -> bool {
    seen.iter().any(|e| matches!(e, Event::Text(_)))
}

fn has_focus(rig: &Rig, id: egui::Id) -> bool {
    rig.ctx().memory(|m| m.has_focus(id))
}

/// Кликнуть по `bar` (каретка внутри ссылки) и дать редактору два кадра с
/// фокусом.
fn focus_on_bar(rig: &Rig, editor: &mut CodeEditor) -> egui::Id {
    let bar = range_of(SYMBOLS, "bar", 0);
    let on_bar = middle_of(editor, bar.start + 1);
    let (out, _) = show_frame(rig, editor, ev::click(on_bar, Modifiers::NONE));
    let id = out.response.id;
    rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    id
}

#[test]
fn host_keys_are_absorbed_before_the_widget_in_both_paths() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        let n = shortcut(Modifiers::NONE, Key::N);
        let shift_n = shortcut(Modifiers::SHIFT, Key::N);
        let alt_left = shortcut(Modifiers::ALT, Key::ArrowLeft);
        editor.config.host_keys = vec![
            n,
            shift_n,
            shortcut(Modifiers::NONE, Key::X),
            shortcut(Modifiers::NONE, Key::Semicolon),
            shortcut(Modifiers::NONE, Key::Escape),
            alt_left,
        ];
        focus_on_bar(&rig, &mut editor);
        let bar = range_of(SYMBOLS, "bar", 0);
        let before = editor.cursor();
        assert_eq!(editor.symbol_at_cursor(), Some((BAR, bar.clone())));
        let caret_byte = {
            let (line, column) = before;
            let start: usize = SYMBOLS.split_inclusive('\n').take(line).map(str::len).sum();
            start
                + SYMBOLS[start..]
                    .char_indices()
                    .nth(column)
                    .map_or(SYMBOLS.len() - start, |(i, _)| i)
        };

        // N: клавиша и её `Text` поглощены, каретка и символ — в событии.
        let (out, seen) = show_seen(&rig, &mut editor, typed(Key::N, Modifiers::NONE, "n"));
        assert_eq!(out.host_keys.len(), 1, "{virtual_path}");
        let hit: &HostKey = &out.host_keys[0];
        assert_eq!(hit.shortcut, n);
        assert_eq!(hit.cursor, before);
        assert_eq!(hit.offset, caret_byte);
        assert_eq!(hit.symbol, Some((BAR, bar.clone())));
        assert!(!pressed_key(&seen, Key::N) && !has_text_event(&seen));

        // Shift+N — отдельное, более специфичное сочетание; его Text («N») тоже.
        let (out, seen) = show_seen(&rig, &mut editor, typed(Key::N, Modifiers::SHIFT, "N"));
        assert_eq!(
            out.host_keys.iter().map(|k| k.shortcut).collect::<Vec<_>>(),
            [shift_n]
        );
        assert!(!has_text_event(&seen));

        // Раскладка не важна: «т» на месте N (Text следует за клавишей).
        let (out, seen) = show_seen(&rig, &mut editor, typed(Key::N, Modifiers::NONE, "т"));
        assert_eq!(out.host_keys.len(), 1);
        assert!(!has_text_event(&seen));

        // X и «;».
        for (key, text) in [(Key::X, "x"), (Key::Semicolon, ";")] {
            let (out, seen) = show_seen(&rig, &mut editor, typed(key, Modifiers::NONE, text));
            assert_eq!(out.host_keys.len(), 1, "{key:?}");
            assert!(!pressed_key(&seen, key) && !has_text_event(&seen));
        }

        // Alt+←: событие хосту, каретка не двигается (TextEdit сдвинул бы по слову).
        let (out, seen) = show_seen(&rig, &mut editor, ev::key(Key::ArrowLeft, Modifiers::ALT));
        assert_eq!(out.host_keys.len(), 1);
        assert_eq!(out.host_keys[0].shortcut, alt_left);
        assert!(!pressed_key(&seen, Key::ArrowLeft));
        assert_eq!(editor.cursor(), before, "{virtual_path}");

        // Нерезервированная буква не тронута: видна в `ctx.input` после show.
        let (out, seen) = show_seen(&rig, &mut editor, typed(Key::M, Modifiers::NONE, "m"));
        assert!(out.host_keys.is_empty());
        assert!(pressed_key(&seen, Key::M), "{virtual_path}");
        assert!(seen.iter().any(|e| matches!(e, Event::Text(t) if t == "m")));

        // Без резервации все клавиши остаются виджету (стрелка двигает каретку).
        editor.config.host_keys.clear();
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::ArrowLeft, Modifiers::NONE));
        assert!(out.host_keys.is_empty());
        assert_ne!(editor.cursor(), before);
    }
}

#[test]
fn host_keys_need_focus_and_a_reserved_letter_stops_printing_in_edit_mode() {
    for virtual_path in PATHS {
        // Без фокуса событий нет, клавиша не тронута.
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.config.host_keys = vec![shortcut(Modifiers::NONE, Key::N)];
        let (out, seen) = show_seen(&rig, &mut editor, typed(Key::N, Modifiers::NONE, "n"));
        assert!(out.host_keys.is_empty());
        assert!(pressed_key(&seen, Key::N) && has_text_event(&seen));
    }
    // Редактирование: зарезервированная буква не печатается, прочие — да.
    let rig = quiet_rig();
    let mut editor = CodeEditor::new("abc");
    editor.config.host_keys = vec![shortcut(Modifiers::NONE, Key::N)];
    let id = focus(&rig, &mut editor);
    editor.goto(0, 3);
    rig.settle(2, |ui| {
        editor.show(ui, "editor");
    });
    let (out, _) = show_seen(&rig, &mut editor, typed(Key::N, Modifiers::NONE, "n"));
    assert_eq!(out.host_keys.len(), 1);
    assert_eq!(editor.text(), "abc");
    let (out, _) = show_seen(&rig, &mut editor, typed(Key::M, Modifiers::NONE, "m"));
    assert!(out.host_keys.is_empty());
    assert_eq!(editor.text(), "abcm");
    assert!(has_focus(&rig, id));
}

#[test]
fn escape_as_a_host_key_keeps_focus_even_on_the_first_focused_frame() {
    for virtual_path in PATHS {
        let esc = shortcut(Modifiers::NONE, Key::Escape);
        // Контроль: без резервации egui снимает фокус на Esc.
        let rig = quiet_rig();
        let mut control = symbol_editor(virtual_path, &rig);
        let id = focus_on_bar(&rig, &mut control);
        assert!(has_focus(&rig, id));
        let (out, _) = show_seen(&rig, &mut control, ev::key(Key::Escape, Modifiers::NONE));
        assert!(out.host_keys.is_empty());
        assert!(!has_focus(&rig, id), "{virtual_path}: контроль");

        // С резервацией фокус остаётся, событие приходит каждый раз.
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.config.host_keys = vec![esc];
        let id = focus_on_bar(&rig, &mut editor);
        for _ in 0..3 {
            let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::Escape, Modifiers::NONE));
            assert_eq!(out.host_keys.len(), 1, "{virtual_path}");
            assert!(has_focus(&rig, id), "{virtual_path}");
        }

        // Первый кадр с фокусом: фильтр прошлого кадра ещё не знает о
        // резервации, egui снимает фокус до show — редактор возвращает его.
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.config.host_keys = vec![esc];
        let bar = range_of(SYMBOLS, "bar", 0);
        let on_bar = middle_of(&editor, bar.start + 1);
        let (out, _) = show_frame(&rig, &mut editor, ev::click(on_bar, Modifiers::NONE));
        let id = out.response.id;
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::Escape, Modifiers::NONE));
        assert_eq!(out.host_keys.len(), 1, "{virtual_path}: первый кадр");
        assert!(has_focus(&rig, id), "{virtual_path}: первый кадр");
    }
}

#[test]
fn host_keys_run_after_search_escape_and_before_builtin_shortcuts_and_enter() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        let esc = shortcut(Modifiers::NONE, Key::Escape);
        editor.config.host_keys = vec![esc];
        focus_on_bar(&rig, &mut editor);

        // Esc при открытой панели поиска закрывает поиск и хосту не достаётся.
        editor.search.open = true;
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::Escape, Modifiers::NONE));
        assert!(out.host_keys.is_empty(), "{virtual_path}");
        assert!(!editor.search.open);
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::Escape, Modifiers::NONE));
        assert_eq!(out.host_keys.len(), 1, "{virtual_path}");

        // Встроенное Ctrl+F уступает резервации хоста.
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::F, COMMAND));
        assert!(out.host_keys.is_empty());
        assert!(editor.search.open, "без резервации поиск открывается");
        // Панель взяла фокус в поле запроса — вернём его редактору.
        editor.search.open = false;
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        focus_on_bar(&rig, &mut editor);
        editor.config.host_keys.push(shortcut(COMMAND, Key::F));
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::F, COMMAND));
        assert_eq!(out.host_keys.len(), 1);
        assert!(!editor.search.open, "{virtual_path}: резервация побеждает");

        // Enter у ссылки: без резервации — активация, с ней — событие хоста.
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::Enter, Modifiers::NONE));
        let activated = out.symbol_activated.expect("Enter активирует ссылку");
        assert_eq!(activated.symbol, BAR);
        editor
            .config
            .host_keys
            .push(shortcut(Modifiers::NONE, Key::Enter));
        let (out, _) = show_seen(&rig, &mut editor, ev::key(Key::Enter, Modifiers::NONE));
        assert!(out.symbol_activated.is_none(), "{virtual_path}");
        assert_eq!(out.host_keys.len(), 1);
        assert_eq!(out.host_keys[0].symbol.as_ref().map(|s| s.0), Some(BAR));
    }
}

/// Документ gutter-тестов: CRLF, последняя строка без перевода.
const GUTTER_TEXT: &str = "alpha\nbeta\r\ngamma\ndelta\nlast";

fn gutter_editor(virtual_path: bool, rig: &Rig) -> CodeEditor {
    let mut editor = layered_editor(virtual_path, rig, GUTTER_TEXT);
    editor.config.gutter_line_select = true;
    rig.settle(3, |ui| {
        editor.show(ui, "editor");
    });
    editor
}

/// Точка в gutter на высоте строки `line`, `dx` — от левого края gutter.
fn gutter_point(editor: &mut CodeEditor, rig: &Rig, line: usize, dx: f32) -> egui::Pos2 {
    let (out, _) = show_frame(rig, editor, vec![]);
    let y = editor
        .geometry()
        .line_rect(line)
        .expect("строка видна")
        .center()
        .y;
    egui::pos2(out.gutter_rect.left() + dx, y)
}

/// Колонка номеров: правее полосы маркеров (14 точек).
const NUMBERS_DX: f32 = 22.0;
const STRIP_DX: f32 = 6.0;

fn copy_text(rig: &Rig, editor: &mut CodeEditor) -> Option<String> {
    let frame = rig.frame(vec![Event::Copy], |ui| {
        editor.show(ui, "editor");
    });
    frame.copied_text()
}

#[test]
fn gutter_line_select_selects_whole_lines_shift_extends_and_drag_ranges() {
    for virtual_path in PATHS {
        let rig = rig();
        let mut editor = gutter_editor(virtual_path, &rig);
        let click = |rig: &Rig, editor: &mut CodeEditor, line: usize, m: Modifiers| {
            let at = gutter_point(editor, rig, line, NUMBERS_DX);
            let (out, _) = show_frame(rig, editor, ev::click(at, m));
            rig.settle(3, |ui| {
                editor.show(ui, "editor");
            });
            out
        };
        // Клик: строка целиком с переводом (CRLF), фокус — редактору.
        let out = click(&rig, &mut editor, 1, Modifiers::NONE);
        assert_eq!(editor.selected_text(), "beta\r\n", "{virtual_path}");
        assert!(has_focus(&rig, out.response.id), "{virtual_path}");
        assert_eq!(copy_text(&rig, &mut editor).as_deref(), Some("beta\r\n"));
        // Shift-клик продолжает от якоря вниз и вверх.
        click(&rig, &mut editor, 3, Modifiers::SHIFT);
        assert_eq!(editor.selected_text(), "beta\r\ngamma\ndelta\n");
        click(&rig, &mut editor, 0, Modifiers::SHIFT);
        assert_eq!(editor.selected_text(), "alpha\nbeta\r\n", "{virtual_path}");
        // Последняя строка без перевода — до конца документа.
        click(&rig, &mut editor, 4, Modifiers::NONE);
        assert_eq!(editor.selected_text(), "last");
        // Перетаскивание вверх: от конца строки-якоря до начала строки под
        // указателем.
        let from = gutter_point(&mut editor, &rig, 3, NUMBERS_DX);
        let to = gutter_point(&mut editor, &rig, 1, NUMBERS_DX);
        rig.drag(from, to, 4, Modifiers::NONE, |ui| {
            editor.show(ui, "editor");
        });
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            editor.selected_text(),
            "beta\r\ngamma\ndelta\n",
            "{virtual_path}"
        );
        assert_eq!(
            copy_text(&rig, &mut editor).as_deref(),
            Some("beta\r\ngamma\ndelta\n")
        );
        // За нижним краем области — последняя видимая строка.
        let below = egui::pos2(from.x, editor.geometry().text_clip().bottom() + 200.0);
        rig.drag(from, below, 4, Modifiers::NONE, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.selected_text(), "delta\nlast", "{virtual_path}");
        // Ниже последней строки клик ничего не делает.
        let selection = editor.selected_text().to_owned();
        let empty_below = egui::pos2(from.x, editor.geometry().text_clip().bottom() - 4.0);
        show_frame(&rig, &mut editor, ev::click(empty_below, Modifiers::NONE));
        assert_eq!(editor.selected_text(), selection, "{virtual_path}");
    }
}

#[test]
fn gutter_clicks_do_nothing_without_the_flag_and_share_the_gutter_with_breakpoints() {
    for virtual_path in PATHS {
        let rig = rig();
        // Выключено по умолчанию: клик по номеру не выделяет и не фокусирует.
        let mut off = layered_editor(virtual_path, &rig, GUTTER_TEXT);
        rig.settle(2, |ui| {
            off.show(ui, "editor");
        });
        let at = gutter_point(&mut off, &rig, 2, NUMBERS_DX);
        let (out, _) = show_frame(&rig, &mut off, ev::click(at, Modifiers::NONE));
        assert_eq!(off.selected_text(), "");
        assert!(!has_focus(&rig, out.response.id));

        // Маркер на строке 2 (подсказка — hover) не мешает выделению по номеру.
        let rig = self::rig();
        let mut editor = gutter_editor(virtual_path, &rig);
        editor.set_markers(vec![LineMarker {
            line: 2,
            kind: MarkerKind::Warning,
            message: "предупреждение".into(),
        }]);
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        let at = gutter_point(&mut editor, &rig, 2, NUMBERS_DX);
        show_frame(&rig, &mut editor, ev::click(at, Modifiers::NONE));
        assert_eq!(editor.selected_text(), "gamma\n", "{virtual_path}");

        // С breakpoint_clicks: полоса маркеров (левые 14) — точка останова,
        // остальное — выделение.
        editor.config.breakpoint_clicks = true;
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        let strip = gutter_point(&mut editor, &rig, 3, STRIP_DX);
        let (out, _) = show_frame(&rig, &mut editor, ev::click(strip, Modifiers::NONE));
        assert_eq!(out.breakpoint_clicked, Some(3), "{virtual_path}");
        assert_eq!(editor.selected_text(), "gamma\n", "полоса не выделяет");
        let numbers = gutter_point(&mut editor, &rig, 3, NUMBERS_DX);
        let (out, _) = show_frame(&rig, &mut editor, ev::click(numbers, Modifiers::NONE));
        assert_eq!(out.breakpoint_clicked, None, "{virtual_path}");
        assert_eq!(editor.selected_text(), "delta\n");
    }
}

/// Нажать пункт открытого меню по подписи; кадр клика.
fn click_menu_item(rig: &Rig, editor: &mut CodeEditor, label: &str) -> FrameOutput {
    let frame = rig.settle(20, |ui| {
        editor.show(ui, "editor");
    });
    let item = frame
        .find_text(label)
        .unwrap_or_else(|| panic!("нет пункта {label}: {:?}", frame.texts()));
    let click = ev::click(item.pos + egui::vec2(4.0, 4.0), Modifiers::NONE);
    rig.frame(click, |ui| {
        editor.show(ui, "editor");
    })
}

#[test]
fn built_in_context_menu_copies_selects_and_never_resets_the_selection() {
    for virtual_path in PATHS {
        let rig = rig();
        let mut editor = layered_editor(virtual_path, &rig, GUTTER_TEXT);
        // По умолчанию меню нет.
        let at = middle_of(&editor, 8);
        show_frame(&rig, &mut editor, ev::right_click(at, Modifiers::NONE));
        let frame = rig.settle(20, |ui| {
            editor.show(ui, "editor");
        });
        assert!(!frame.has_text("Copy"), "{virtual_path}: выключено");

        editor.config.context_menu = true;
        // Выделение «beta\r\n»; правый клик ниже по тексту его не сбрасывает.
        let beta = range_of(GUTTER_TEXT, "beta\r\n", 0);
        editor.select_range(beta.clone()).unwrap();
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        focus(&rig, &mut editor);
        editor.select_range(beta.clone()).unwrap();
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        let on_delta = middle_of(&editor, range_of(GUTTER_TEXT, "delta", 0).start + 2);
        let (out, _) = show_frame(
            &rig,
            &mut editor,
            ev::right_click(on_delta, Modifiers::NONE),
        );
        let target = out.context.expect("правый клик");
        assert_eq!(target.selection, Some(beta.clone()), "{virtual_path}");
        assert_eq!(target.line, Some(3));
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.selected_text(), "beta\r\n", "{virtual_path}");

        // «Копировать» — выделение; «Копировать строку» — строка под
        // указателем без перевода; «Выделить всё».
        let out = click_menu_item(&rig, &mut editor, "Copy");
        assert_eq!(out.copied_text().as_deref(), Some("beta\r\n"));
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        show_frame(
            &rig,
            &mut editor,
            ev::right_click(on_delta, Modifiers::NONE),
        );
        let out = click_menu_item(&rig, &mut editor, "Copy line");
        assert_eq!(
            out.copied_text().as_deref(),
            Some("delta"),
            "{virtual_path}"
        );
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        show_frame(
            &rig,
            &mut editor,
            ev::right_click(on_delta, Modifiers::NONE),
        );
        click_menu_item(&rig, &mut editor, "Select all");
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(editor.selected_text(), GUTTER_TEXT, "{virtual_path}");
        // Меню закрыто, фокус у редактора.
        let frame = rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        assert!(!frame.has_text("Select all"));

        // Без выделения «Копировать» недоступен: клик ничего не копирует.
        editor.set_cursor(0, 0);
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        show_frame(
            &rig,
            &mut editor,
            ev::right_click(on_delta, Modifiers::NONE),
        );
        let out = click_menu_item(&rig, &mut editor, "Copy");
        assert_eq!(out.copied_text(), None, "{virtual_path}");

        // Подписи — из EditorLabels.
        editor.labels = EditorLabels::russian();
        rig.settle(30, |ui| {
            editor.show(ui, "editor");
        });
        show_frame(
            &rig,
            &mut editor,
            ev::right_click(on_delta, Modifiers::NONE),
        );
        let frame = rig.settle(20, |ui| {
            editor.show(ui, "editor");
        });
        for label in ["Копировать", "Копировать строку", "Выделить всё"]
        {
            assert!(frame.has_text(label), "{virtual_path}: {label}");
        }
    }
}

#[test]
fn context_menu_opens_from_the_keyboard_at_the_caret_in_read_only_mode() {
    for virtual_path in PATHS {
        let rig = rig();
        let mut editor = layered_editor(virtual_path, &rig, GUTTER_TEXT);
        editor.config.context_menu = true;
        focus(&rig, &mut editor);
        editor.set_cursor(2, 2);
        rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        // Без Menu меню нет; Menu и Shift+F10 открывают его у каретки.
        let frame = rig.settle(3, |ui| {
            editor.show(ui, "editor");
        });
        assert!(!frame.has_text("Select all"));
        for (key, modifiers) in [(Key::Menu, Modifiers::NONE), (Key::F10, Modifiers::SHIFT)] {
            // Esc закрытого меню снимает фокус (клавиши хоста не заданы).
            focus(&rig, &mut editor);
            let (out, _) = show_frame(&rig, &mut editor, ev::key(key, modifiers));
            let target = out
                .context
                .unwrap_or_else(|| panic!("меню с клавиатуры: {virtual_path} {key:?}"));
            assert_eq!(target.line, Some(2), "{virtual_path}: {key:?}");
            assert!(!target.in_gutter);
            let caret = editor
                .geometry()
                .offset_to_rect(target.offset.unwrap())
                .unwrap();
            assert_eq!(target.pos, caret.left_bottom());
            let frame = rig.settle(20, |ui| {
                editor.show(ui, "editor");
            });
            assert!(frame.has_text("Select all"), "{virtual_path}: {key:?}");
            // Esc закрывает меню.
            rig.frame(ev::key(Key::Escape, Modifiers::NONE), |ui| {
                editor.show(ui, "editor");
            });
            let frame = rig.settle(5, |ui| {
                editor.show(ui, "editor");
            });
            assert!(!frame.has_text("Select all"), "{virtual_path}: {key:?}");
        }
        // Меню выключено — клавиша не поглощается.
        editor.config.context_menu = false;
        let (out, seen) = show_seen(&rig, &mut editor, ev::key(Key::Menu, Modifiers::NONE));
        assert!(out.context.is_none() && pressed_key(&seen, Key::Menu));
    }
}

#[test]
fn the_new_flags_cost_no_idle_frames_and_labels_have_both_languages() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = symbol_editor(virtual_path, &rig);
        editor.config.gutter_line_select = true;
        editor.config.context_menu = true;
        editor.config.host_keys = vec![
            shortcut(Modifiers::NONE, Key::N),
            shortcut(Modifiers::NONE, Key::Escape),
        ];
        let idle = rig.settle(30, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            idle.repaint_delay(),
            std::time::Duration::MAX,
            "{virtual_path}"
        );
        // В фокусе тоже (Virtual не мигает, TextEdit-путь — только мигание каретки).
        focus_on_bar(&rig, &mut editor);
        let idle = rig.settle(30, |ui| {
            editor.show(ui, "editor");
        });
        if virtual_path {
            assert_eq!(idle.repaint_delay(), std::time::Duration::MAX);
        }
    }
    let (en, ru) = (EditorLabels::default(), EditorLabels::russian());
    assert_eq!(
        [&*en.copy, &*en.copy_line, &*en.select_all],
        ["Copy", "Copy line", "Select all"]
    );
    assert_eq!(
        [&*ru.copy, &*ru.copy_line, &*ru.select_all],
        ["Копировать", "Копировать строку", "Выделить всё"]
    );
}

/// Ревью этапа 12, п. 4(а): после клика по тексту (фокус, указатель остаётся
/// над текстом) оба пути только чтения затихают. Кадры с `repaint_delay = 0`
/// сразу после клика — анимация появления плавающих полос прокрутки egui
/// (`ScrollArea`, `animate_bool_responsive`, ≈ 0.2 с), она конечна; далее —
/// ни одной перерисовки, в том числе у `TextEdit` в фокусе.
#[test]
fn read_only_focused_with_pointer_over_text_settles_in_both_paths() {
    for virtual_path in PATHS {
        for hover_only in [false, true] {
            let rig = quiet_rig();
            let mut editor = CodeEditor::new(document_2000());
            editor.config.language = Language::Rust;
            editor.config.read_only = true;
            if virtual_path {
                editor.config.view = ViewMode::Virtual;
            }
            let mut rect = egui::Rect::NOTHING;
            for _ in 0..3 {
                rig.frame(vec![], |ui| rect = editor.show(ui, "editor").text_rect);
            }
            let p = rect.min + egui::vec2(60.0, 30.0);
            let events = if hover_only {
                vec![egui::Event::PointerMoved(p)]
            } else {
                ev::click(p, Modifiers::NONE)
            };
            let mut id = None;
            rig.frame(events, |ui| {
                id = Some(editor.show(ui, "editor").response.id)
            });
            let focused = rig.ctx().memory(|m| m.has_focus(id.unwrap()));
            assert_eq!(focused, !hover_only, "virtual={virtual_path}");
            // Анимация полос egui конечна: не дольше полусекунды.
            let mut settled_after = None;
            for frame in 0..30 {
                let out = rig.frame(vec![], |ui| {
                    editor.show(ui, "editor");
                });
                if out.repaint_delay() == std::time::Duration::MAX {
                    settled_after = Some(frame);
                    break;
                }
            }
            let settled_after = settled_after.unwrap_or_else(|| {
                panic!("virtual={virtual_path} hover_only={hover_only}: no idle in 30 frames")
            });
            assert!(
                settled_after <= 20,
                "virtual={virtual_path}: {settled_after}"
            );
            // И дальше — ни одного кадра.
            for _ in 0..10 {
                let out = rig.frame(vec![], |ui| {
                    editor.show(ui, "editor");
                });
                assert_eq!(
                    out.repaint_delay(),
                    std::time::Duration::MAX,
                    "virtual={virtual_path} hover_only={hover_only}"
                );
            }
        }
    }
}

/// Кадр редактора и фокусируемой кнопки после него (куда уходит Tab).
fn show_with_button(rig: &Rig, editor: &mut CodeEditor, events: Vec<Event>) -> EditorOutput {
    let mut output = None;
    rig.frame(events, |ui| {
        output = Some(editor.show(ui, "editor"));
        let _ = ui.button("after");
    });
    output.unwrap()
}

/// Ревью этапа 12: зарезервированный Tab не уводит фокус и на первом кадре с
/// фокусом (направление egui уже выставлено в `begin_pass` по фильтру прошлого
/// кадра — редактор его отменяет), в обоих путях.
#[test]
fn tab_as_a_host_key_keeps_focus_even_on_the_first_focused_frame() {
    for virtual_path in PATHS {
        for shift in [false, true] {
            let rig = quiet_rig();
            let mut editor = symbol_editor(virtual_path, &rig);
            let reserved = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            editor.config.host_keys = vec![shortcut(reserved, Key::Tab)];
            for _ in 0..2 {
                show_with_button(&rig, &mut editor, vec![]);
            }
            let bar = range_of(SYMBOLS, "bar", 0);
            let on_bar = middle_of(&editor, bar.start + 1);
            let id = show_with_button(&rig, &mut editor, ev::click(on_bar, Modifiers::NONE))
                .response
                .id;
            for frame in 0..3 {
                let out = show_with_button(&rig, &mut editor, ev::key(Key::Tab, reserved));
                assert_eq!(out.host_keys.len(), 1, "{virtual_path} {shift} {frame}");
                show_with_button(&rig, &mut editor, vec![]);
                assert!(
                    has_focus(&rig, id),
                    "{virtual_path} shift={shift} frame={frame}"
                );
            }
        }
    }
}

/// Ревью этапа 12: резервация Tab/Esc с модификаторами не отнимает у
/// просмотрщика обычные Tab (уход фокуса) и Esc (снятие фокуса).
#[test]
fn modified_tab_or_escape_host_keys_leave_plain_tab_and_escape_to_egui() {
    for (reserved, plain) in [
        (shortcut(Modifiers::CTRL, Key::Tab), Key::Tab),
        (shortcut(Modifiers::SHIFT, Key::Tab), Key::Tab),
        (shortcut(Modifiers::SHIFT, Key::Escape), Key::Escape),
    ] {
        let rig = quiet_rig();
        let mut editor = symbol_editor(true, &rig);
        editor.config.host_keys = vec![reserved];
        for _ in 0..2 {
            show_with_button(&rig, &mut editor, vec![]);
        }
        let bar = range_of(SYMBOLS, "bar", 0);
        let on_bar = middle_of(&editor, bar.start + 1);
        let id = show_with_button(&rig, &mut editor, ev::click(on_bar, Modifiers::NONE))
            .response
            .id;
        for _ in 0..3 {
            show_with_button(&rig, &mut editor, vec![]);
        }
        assert!(has_focus(&rig, id));
        let out = show_with_button(&rig, &mut editor, ev::key(plain, Modifiers::NONE));
        assert!(out.host_keys.is_empty(), "{reserved:?}");
        show_with_button(&rig, &mut editor, vec![]);
        assert!(!has_focus(&rig, id), "{reserved:?}: фокус остался");
    }
}

/// Ревью этапа 12: `replace_text_keep_view` более короткого документа при
/// прокрутке за его конец — кадр замены просит ещё один кадр, и тот
/// показывает строки (без перерисовки `Virtual` оставался пустым до ввода).
#[test]
fn virtual_shorter_replace_keep_view_repaints_into_a_filled_window() {
    let rig = quiet_rig();
    let mut editor = virtual_editor(&scroll_text());
    editor.scroll_to_line(490, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    assert!(first_visible(&editor) > 400);
    // Короче прокрутки, но выше области: полосы прокрутки остаются, их
    // анимация кадр не просит.
    let shorter: String = (0..100)
        .map(|i| {
            format!(
                "new {i}
"
            )
        })
        .collect();
    editor.replace_text_keep_view(shorter);
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert!(
        out.repaint_delay() < std::time::Duration::MAX,
        "кадр замены"
    );
    let out = rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.visible_line_range().end, 101);
    assert!(out.has_text("new 99"));
    let out = rig.settle(30, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
}

/// Ревью этапа 12: отступ содержимого `ScrollArea` из стиля не рассогласует
/// окно строк `Virtual` с рисованием.
#[test]
fn virtual_ignores_the_style_scroll_content_margin() {
    let rig = quiet_rig();
    rig.ctx()
        .all_styles_mut(|s| s.spacing.scroll.content_margin = egui::Margin::same(20));
    let mut editor = virtual_editor(&scroll_text());
    editor.scroll_to_line(100, LineAlign::Top);
    rig.settle(40, |ui| {
        editor.show(ui, "editor");
    });
    let geometry = editor.geometry();
    assert_eq!(
        geometry.line_at_y(geometry.text_clip().top() + 2.0),
        Some(100)
    );
}

/// Ревью этапа 12: два PageDown за один кадр (автоповтор на медленном кадре)
/// сдвигают вид на две страницы, PageDown и ↓ за кадр не уводят каретку за
/// край — каретка видна.
#[test]
fn virtual_several_page_keys_in_one_frame_keep_the_caret_on_screen() {
    for second in [Key::PageDown, Key::ArrowDown] {
        let rig = rig();
        let mut editor = virtual_editor(&scroll_text());
        rig.settle(2, |ui| {
            editor.show(ui, "editor");
        });
        let p = {
            let g = editor.geometry();
            let y = g.line_rect(g.visible_lines().end - 2).unwrap().center().y;
            egui::pos2(g.text_clip().left() + 20.0, y)
        };
        rig.frame(ev::click(p, Modifiers::NONE), |ui| {
            editor.show(ui, "editor");
        });
        let mut events = ev::key(Key::PageDown, Modifiers::NONE);
        events.extend(ev::key(second, Modifiers::NONE));
        rig.frame(events, |ui| {
            editor.show(ui, "editor");
        });
        rig.settle(40, |ui| {
            editor.show(ui, "editor");
        });
        let line = editor.cursor().0;
        let visible = editor.visible_line_range();
        assert!(
            visible.contains(&line),
            "{second:?}: {line} вне {visible:?}"
        );
        // Видна целиком, а не срезана краем.
        let rect = editor.geometry().line_rect(line).unwrap();
        assert!(
            rect.bottom() <= editor.geometry().text_clip().bottom() + 0.5,
            "{second:?}"
        );
    }
}

/// Ревью этапа 12: сырое Ctrl+C и `Event::Copy` одного кадра (eframe web
/// присылает оба) — одна копия в буфер обмена.
#[test]
fn virtual_copy_key_and_copy_event_in_one_frame_copy_once() {
    let rig = rig();
    let mut editor = virtual_editor(&scroll_text());
    focus(&rig, &mut editor);
    rig.frame(ev::key(Key::A, COMMAND), |ui| {
        editor.show(ui, "editor");
    });
    let mut events = ev::key(Key::C, COMMAND);
    events.push(egui::Event::Copy);
    let out = rig.frame(events, |ui| {
        editor.show(ui, "editor");
    });
    let copies = out
        .commands()
        .iter()
        .filter(|c| matches!(c, egui::OutputCommand::CopyText(_)))
        .count();
    assert_eq!(copies, 1);
    assert_eq!(
        out.copied_text().map(|t| t.len()),
        Some(scroll_text().len())
    );
}

/// Ревью этапа 12: перетаскивание по gutter, начатое ниже последней строки,
/// не продолжает якорь прошлого жеста.
#[test]
fn gutter_drag_from_below_the_document_does_not_reuse_the_old_anchor() {
    for virtual_path in PATHS {
        let rig = quiet_rig();
        let mut editor = gutter_editor(virtual_path, &rig);
        let last = editor.line_count() - 1;
        let at_last = gutter_point(&mut editor, &rig, last, NUMBERS_DX);
        show_frame(&rig, &mut editor, ev::click(at_last, Modifiers::NONE));
        let after_click = editor.selected_text().to_owned();
        assert!(!after_click.is_empty());
        let below = egui::pos2(at_last.x, at_last.y + 60.0);
        let top = gutter_point(&mut editor, &rig, 0, NUMBERS_DX);
        rig.drag(below, top, 4, Modifiers::NONE, |ui| {
            editor.show(ui, "editor");
        });
        assert_eq!(
            editor.selected_text(),
            after_click,
            "{virtual_path}: жест без якоря выделение не меняет"
        );
    }
}

/// Ревью этапа 12: отложенный F3 доходит до конца и после выключения
/// `search_enabled` (панель, двигавшая проход, больше не рисуется) — без
/// бесконечных кадров.
#[test]
fn virtual_pending_find_completes_after_search_is_disabled() {
    let text = haystack(2);
    let rig = quiet_rig();
    let mut editor = virtual_editor(&text);
    let id = focus(&rig, &mut editor);
    editor.search.open = true;
    editor.search.query = "needle".into();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(ev::key(Key::F3, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert!(editor.search.in_progress());
    editor.config.search_enabled = false;
    let out = rig.settle(60, |ui| {
        editor.show(ui, "editor");
    });
    assert!(!editor.search.in_progress());
    assert_eq!(editor.selected_text(), "Needle");
    assert_eq!(out.repaint_delay(), std::time::Duration::MAX);
}

/// Ревью этапа 12: `EditorTheme` осталась `Eq` (скин оверлея — без чисел с
/// плавающей точкой), ломающего изменения нет.
#[test]
fn editor_theme_and_overlay_skin_stay_eq() {
    fn eq<T: Eq>() {}
    eq::<code_editor::EditorTheme>();
    eq::<egui_mods_core::overlay::OverlaySkin>();
    assert_eq!(
        code_editor::EditorTheme::dark(),
        code_editor::EditorTheme::dark()
    );
}

/// Ревью этапа 12: `invalidate_highlighting` (сброс окна и лексера `Virtual`)
/// не теряет отложенный F3.
#[test]
fn virtual_pending_find_survives_invalidate_highlighting() {
    let text = haystack(2);
    let rig = quiet_rig();
    let mut editor = virtual_editor(&text);
    let id = focus(&rig, &mut editor);
    editor.search.open = true;
    editor.search.query = "needle".into();
    rig.frame(vec![], |ui| {
        editor.show(ui, "editor");
    });
    rig.ctx().memory_mut(|m| m.request_focus(id));
    rig.frame(ev::key(Key::F3, Modifiers::NONE), |ui| {
        editor.show(ui, "editor");
    });
    assert!(editor.search.in_progress());
    editor.invalidate_highlighting();
    rig.settle(60, |ui| {
        editor.show(ui, "editor");
    });
    assert_eq!(editor.selected_text(), "Needle");
}
