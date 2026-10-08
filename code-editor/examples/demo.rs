//! Демо редактора: темы workspace, языки, маркеры, поиск/замена и read-only.

use code_editor::{CodeEditor, Language, LineMarker, MarkerKind, UppercaseMode};

struct Demo {
    editor: CodeEditor,
    theme: egui_theme_kit::ActiveTheme,
    shot: Option<String>,
    frames: usize,
}

impl Demo {
    fn new(ctx: &egui::Context) -> Self {
        let mut editor = CodeEditor::new(
            "//! Редактор кода для egui\n\nfn main() {\n    let message = \"Привет, мир!\";\n    println!(\"{message}\");\n}\n\n/* Вложенные комментарии\n   /* и raw strings */\n*/\nconst DATA: &str = r#\"{\"status\": \"ok\"}\"#;\n",
        );
        editor.set_markers(vec![LineMarker {
            line: 4,
            kind: MarkerKind::Breakpoint,
            message: "Breakpoint requested by host".into(),
        }]);
        editor.config.breakpoint_clicks = true;
        let mut theme = egui_theme_kit::ActiveTheme::restore(ctx, None);
        match std::env::var("CODE_EDITOR_SCENE").as_deref() {
            Ok("hex") => {
                editor.config.language = Language::Hex;
                editor.config.hex_auto_space = true;
                editor.config.uppercase = UppercaseMode::HexOnly;
                editor.set_text("00 FF 41 42 43 0A\nDE AD BE EF\n// Type hex digits: local byte spacing; paste stays exact\n");
            }
            Ok("lua") => {
                editor.config.language = Language::Lua;
                editor.set_text("-- Lua 5.5: long brackets, escaped strings, hex floats\nglobal packet_count\nlocal data = [=[Привет, мир!\nСохраняем полный UTF-8 текст]=]\n--[==[ Многострочный комментарий\n       ]=] не закрывает этот уровень\n]==]\nlocal load = 0x1.fp+2\nfunction inspect(packet)\n    if packet.size >= 1024 then\n        return packet.data .. data\n    end\n    return nil\nend\n");
            }
            Ok("light") => {
                theme.switch_to_id(ctx, "day-rider");
            }
            Ok("wrap") => {
                editor.set_text(format!(
                    "// {}\nfn main() {{}}\n",
                    "Длинная строка с переносом и правильным номером. ".repeat(15)
                ));
                editor.config.word_wrap = true;
            }
            Ok("search") => {
                editor.labels = code_editor::EditorLabels::russian();
                editor.search.open = true;
                editor.search.show_replace = true;
                editor.search.query = "let".into();
                editor.search.replacement = "const".into();
            }
            Ok("readonly") => {
                editor.config.read_only = true;
            }
            Ok("empty") => {
                editor.set_text("");
            }
            Ok("scroll") => {
                editor.set_text(
                    (0..1000)
                        .map(|i| format!("let value_{i} = {i};\n"))
                        .collect::<String>(),
                );
                editor.goto(750, 0);
            }
            _ => {}
        }
        Self {
            editor,
            theme,
            shot: std::env::var("CODE_EDITOR_SHOT").ok(),
            frames: 0,
        }
    }
}

impl eframe::App for Demo {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.editor.theme = self.theme.widgets().code_editor.clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Code editor");
            ui.horizontal_wrapped(|ui| {
                self.theme.picker(ui);
                egui::ComboBox::from_id_salt("language")
                    .selected_text(self.editor.config.language.name())
                    .show_ui(ui, |ui| {
                        for language in Language::builtins() {
                            ui.selectable_value(
                                &mut self.editor.config.language,
                                language.clone(),
                                language.name(),
                            );
                        }
                    });
                ui.checkbox(&mut self.editor.config.word_wrap, "Wrap");
                ui.checkbox(&mut self.editor.config.read_only, "Read only");
                ui.checkbox(&mut self.editor.config.line_numbers, "Line numbers");
                ui.checkbox(&mut self.editor.config.hex_auto_space, "Hex auto space");
                egui::ComboBox::from_id_salt("uppercase")
                    .selected_text(format!("Case: {:?}", self.editor.config.uppercase))
                    .show_ui(ui, |ui| {
                        for mode in [
                            UppercaseMode::Off,
                            UppercaseMode::All,
                            UppercaseMode::HexOnly,
                        ] {
                            ui.selectable_value(
                                &mut self.editor.config.uppercase,
                                mode,
                                format!("{mode:?}"),
                            );
                        }
                    });
                ui.checkbox(
                    &mut self.editor.config.english_layout_on_focus,
                    "English on focus",
                );
                if ui.button("Uppercase selection").clicked() {
                    let _ = self.editor.uppercase_selection(false);
                }
                if ui.button("Find / replace").clicked() {
                    self.editor.search.open = true;
                    self.editor.search.show_replace = true;
                }
                if ui.button("Mark saved").clicked() {
                    self.editor.mark_saved();
                }
            });
            let search_height = if self.editor.search.open { 75.0 } else { 0.0 };
            self.editor.config.max_height =
                (ui.available_height() - 30.0 - search_height).max(50.0);
            let output = self.editor.show(ui, "source");
            if let Some(line) = output.breakpoint_clicked {
                let mut markers = self.editor.markers().to_vec();
                if markers
                    .iter()
                    .any(|m| m.line == line && m.kind == MarkerKind::Breakpoint)
                {
                    markers.retain(|m| m.line != line || m.kind != MarkerKind::Breakpoint);
                } else {
                    markers.push(LineMarker {
                        line,
                        kind: MarkerKind::Breakpoint,
                        message: "Breakpoint".into(),
                    });
                }
                self.editor.set_markers(markers);
            }
            ui.label(format!(
                "Line {}, column {} | {} bytes | {} | highlight builds: {}",
                output.cursor.0 + 1,
                output.cursor.1 + 1,
                self.editor.text().len(),
                if self.editor.is_modified() {
                    "Modified"
                } else {
                    "Saved"
                },
                self.editor.highlight_builds()
            ));
        });
        if let Some(path) = &self.shot {
            let ctx = ui.ctx();
            self.frames += 1;
            if self.frames == 10 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            let image = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = image {
                match save_png(path, &image) {
                    Ok(()) => eprintln!("Screenshot saved: {path}"),
                    Err(error) => eprintln!("Screenshot failed: {error}"),
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.frames > 180 {
                eprintln!("Screenshot timeout");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
}

fn save_png(path: &str, image: &egui::ColorImage) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(image.as_raw())?;
    Ok(())
}

fn main() -> eframe::Result {
    eframe::run_native(
        "egui code editor",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1050.0, 700.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(Demo::new(&cc.egui_ctx)))),
    )
}
