//! Сцена `c-readonly`: просмотрщик C-псевдокода дизассемблера — данные,
//! слои хоста и события (`ViewMode::Virtual`, символы, вхождения, текущий
//! адрес «▶», inline-заметки, колонка адресов, клавиши хоста, меню).

use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Instant;

use code_editor::{
    CodeEditor, ContextTarget, EditorHooks, EditorTheme, GutterLabel, Hint, InlineText, Language,
    LineHighlight, LineMarker, MarkerKind, SemanticSpan, SymbolId, TokenKind, UnderlineMode,
    ViewMode,
};
use egui::{Color32, Key, KeyboardShortcut, Modifiers};

const SOURCE: &str = "\
// parse_packet @ 0x140001A20 (pseudocode)
#include <stdint.h>

int __fastcall parse_packet(const uint8_t *buffer, size_t size)
{
  PacketHeader *header = (PacketHeader *)buffer;
  size_t offset = sizeof(PacketHeader);
  int status = 0;

  if ( size < offset )
    goto fail;
  g_packet_count++;
  while ( offset < size )
  {
    status = decode_field(buffer + offset, size - offset);
    if ( status < 0 )
      goto fail;
    offset += status;
  }
  memcpy(g_last_packet, buffer, size);
  LogMessage(\"parsed %zu bytes\", size);
  return 0;
fail:
  LogMessage(\"bad packet (status %d)\", status);
  return -1;
}
";

/// Строки-остановки клавиши `N`: текущий адрес перескакивает по ним.
const STOPS: [&str; 9] = [
    "if ( size < offset )",
    "g_packet_count++;",
    "status = decode_field",
    "if ( status < 0 )",
    "offset += status;",
    "memcpy(",
    "LogMessage(\"parsed",
    "return 0;",
    "LogMessage(\"bad",
];

/// Остановка, с которой сцена начинается (снимок: `N` сдвигает её вниз).
const START_STOP: usize = 1;

/// Символ псевдокода: имя, класс окраски и текст подсказки.
struct Sym {
    name: &'static str,
    kind: TokenKind,
    what: &'static str,
    detail: &'static str,
}

const fn sym(name: &'static str, kind: TokenKind, what: &'static str, detail: &'static str) -> Sym {
    Sym {
        name,
        kind,
        what,
        detail,
    }
}

const SYMS: [Sym; 11] = [
    sym(
        "parse_packet",
        TokenKind::Function,
        "function",
        "sub_140001A20, 2 xrefs",
    ),
    sym(
        "decode_field",
        TokenKind::Function,
        "function",
        "sub_140001B40, returns consumed bytes",
    ),
    sym("memcpy", TokenKind::Import, "import", "msvcrt.dll!memcpy"),
    sym(
        "LogMessage",
        TokenKind::Import,
        "import",
        "app.dll!LogMessage",
    ),
    sym(
        "g_packet_count",
        TokenKind::Global,
        "global",
        "dword_14003A010, 7 xrefs",
    ),
    sym(
        "g_last_packet",
        TokenKind::Global,
        "global",
        "byte_14003A100[256]",
    ),
    sym(
        "buffer",
        TokenKind::Param,
        "parameter",
        "const uint8_t *, rcx",
    ),
    sym("size", TokenKind::Param, "parameter", "size_t, rdx"),
    sym(
        "header",
        TokenKind::Local,
        "local",
        "PacketHeader *, [rsp+28h]",
    ),
    sym("offset", TokenKind::Local, "local", "size_t, rdi"),
    sym("status", TokenKind::Local, "local", "int, rbx"),
];

/// Метка `fail`: красится как `Label`, без символа и подсказки.
const LABEL: &str = "fail";

/// Первый адрес функции и шаг адресов по строкам (колонка gutter).
const BASE_ADDRESS: u64 = 0x1_4000_1A20;

/// Сцена: редактор, текущий адрес, заметки и строка статуса событий.
pub struct CView {
    pub editor: CodeEditor,
    stops: Vec<usize>,
    stop: usize,
    notes: BTreeMap<usize, String>,
    applied: Option<(usize, Color32)>,
    status: String,
}

/// Хуки сцены: подсказка символа и пункты контекстного меню.
struct Hooks<'a> {
    status: &'a mut String,
}

impl EditorHooks for Hooks<'_> {
    fn symbol_hint(&mut self, symbol: SymbolId, _range: Range<usize>, out: &mut Hint) -> bool {
        let Some(sym) = usize::try_from(symbol.0).ok().and_then(|i| SYMS.get(i)) else {
            return false;
        };
        out.title(sym.name)
            .text(format!("{} - {}", sym.what, sym.detail))
            .dim("double click: go to definition");
        true
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, target: &ContextTarget) {
        let name = target
            .symbol
            .as_ref()
            .and_then(|(id, _)| usize::try_from(id.0).ok().and_then(|i| SYMS.get(i)))
            .map(|s| s.name);
        let label = |what: &str| name.map_or_else(|| what.to_owned(), |n| format!("{what} {n}"));
        if ui
            .add_enabled(name.is_some(), egui::Button::new(label("Rename")))
            .clicked()
        {
            *self.status = format!("menu: rename {}", name.unwrap_or("-"));
        }
        if ui
            .add_enabled(name.is_some(), egui::Button::new(label("Xrefs to")))
            .clicked()
        {
            *self.status = format!("menu: xrefs to {}", name.unwrap_or("-"));
        }
    }
}

fn line_of(needle: &str) -> usize {
    SOURCE
        .lines()
        .position(|l| l.contains(needle))
        .unwrap_or_default()
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Диапазоны-символы по тексту: каждое слово из таблицы — ссылка.
fn spans() -> Vec<SemanticSpan> {
    let bytes = SOURCE.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && is_word(bytes[i]) {
            i += 1;
        }
        let word = &SOURCE[start..i];
        // Слова в комментарии заголовка и внутри строк не трогаем.
        let line_start = SOURCE[..start].rfind('\n').map_or(0, |p| p + 1);
        let prefix = &SOURCE[line_start..start];
        if prefix.starts_with("//") || prefix.matches('"').count() % 2 == 1 {
            continue;
        }
        if let Some(index) = SYMS.iter().position(|s| s.name == word) {
            out.push(SemanticSpan {
                range: start..i,
                symbol: Some(SymbolId(index as u64)),
                kind: Some(SYMS[index].kind),
                link: true,
            });
        } else if word == LABEL {
            out.push(SemanticSpan {
                range: start..i,
                symbol: None,
                kind: Some(TokenKind::Label),
                link: false,
            });
        }
    }
    out
}

fn name_of(id: SymbolId) -> &'static str {
    usize::try_from(id.0)
        .ok()
        .and_then(|i| SYMS.get(i))
        .map_or("?", |s| s.name)
}

impl CView {
    pub fn new() -> Self {
        let mut editor = CodeEditor::new("");
        editor.config.language = Language::C;
        editor.config.read_only = true;
        editor.config.view = ViewMode::Virtual;
        editor.config.symbol_underline = UnderlineMode::Hover;
        editor.config.highlight_occurrences = true;
        editor.config.context_menu = true;
        editor.config.gutter_line_select = true;
        editor.config.gutter_label_min_chars = 4;
        editor.config.hint_delay = 0.35;
        editor.config.host_keys = [Key::N, Key::X, Key::Semicolon, Key::Escape]
            .into_iter()
            .map(|key| KeyboardShortcut::new(Modifiers::NONE, key))
            .collect();
        editor.set_text(SOURCE);
        let rejected = editor.set_spans(spans());
        debug_assert_eq!(rejected, 0);
        editor.set_gutter_labels(
            SOURCE
                .lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
                .map(|(line, _)| GutterLabel {
                    line,
                    text: format!("{:04X}", 0x1A20 + 4 * line),
                })
                .collect(),
        );
        let notes = BTreeMap::from([
            (
                line_of("status = decode_field"),
                "// returns consumed bytes".to_owned(),
            ),
            (line_of("memcpy("), "// at most 0x100 bytes".to_owned()),
        ]);
        Self {
            editor,
            stops: STOPS.iter().map(|n| line_of(n)).collect(),
            stop: START_STOP,
            notes,
            applied: None,
            status: "no events yet".into(),
        }
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    fn current_line(&self) -> usize {
        self.stops[self.stop]
    }

    /// Текущий адрес («▶», фон строки) и inline-заметки. Перестраиваются
    /// только при смене строки, цвета темы или набора заметок.
    fn apply_layers(&mut self, theme: &EditorTheme, force: bool) {
        let line = self.current_line();
        let key = (line, theme.symbol_link);
        if !force && self.applied == Some(key) {
            return;
        }
        self.applied = Some(key);
        self.editor.set_markers(vec![LineMarker {
            line,
            kind: MarkerKind::Custom {
                glyph: '\u{25B6}',
                color: theme.symbol_link,
            },
            message: format!("current address 0x{:X}", BASE_ADDRESS + 4 * line as u64),
        }]);
        let [r, g, b, _] = theme.symbol_link.to_array();
        self.editor.set_line_highlights(vec![LineHighlight {
            line,
            color: Color32::from_rgba_unmultiplied(r, g, b, 34),
        }]);
        self.editor.set_inline_suffix(
            self.notes
                .iter()
                .map(|(&line, text)| InlineText {
                    line,
                    text: text.clone(),
                    color: None,
                })
                .collect(),
        );
    }

    /// Один кадр сцены; события редактора попадают в строку статуса.
    pub fn show(&mut self, ui: &mut egui::Ui, theme: &EditorTheme) {
        self.editor.theme = theme.clone();
        self.apply_layers(theme, false);
        let mut hooks = Hooks {
            status: &mut self.status,
        };
        let out = self.editor.show_with(ui, "c-view", &mut hooks);
        if let Some(event) = &out.symbol_clicked {
            self.status = format!("click: {}", name_of(event.symbol));
        }
        if let Some(event) = &out.symbol_activated {
            self.status = format!(
                "activate ({:?}): {} - would jump to its definition",
                event.via,
                name_of(event.symbol)
            );
        }
        for key in &out.host_keys {
            let at = format!("line {}", key.cursor.0 + 1);
            let name = key.symbol.as_ref().map(|(id, _)| name_of(*id));
            match key.shortcut.logical_key {
                Key::N => {
                    self.stop = (self.stop + 1) % self.stops.len();
                    let line = self.current_line();
                    self.editor.reveal_line(line);
                    self.status = format!("host key N: next address, line {}", line + 1);
                }
                Key::X => {
                    let count = key.symbol.as_ref().map_or(0, |(id, _)| {
                        self.editor
                            .spans()
                            .iter()
                            .filter(|s| s.symbol == Some(*id))
                            .count()
                    });
                    self.status = format!(
                        "host key X: {count} xrefs of {} ({at})",
                        name.unwrap_or("-")
                    );
                }
                Key::Semicolon => {
                    let line = key.cursor.0;
                    if self.notes.remove(&line).is_none() {
                        self.notes.insert(line, "// my note".to_owned());
                    }
                    self.apply_layers(theme, true);
                    self.status = format!("host key ;: toggled note on {at}");
                }
                _ => {
                    let (line, column) = key.cursor;
                    self.editor.set_cursor(line, column);
                    self.status = format!("host key Esc: selection cleared ({at})");
                }
            }
        }
    }

    /// Сценарий снимка по номеру кадра: клик по `decode_field`, `N`,
    /// выделение вызова `memcpy`, затем наведение на `status` (подсказка,
    /// подчёркивание, вхождения). `ready` — момент, с которого указатель
    /// стоит над словом (подсказке нужна задержка).
    pub fn shot_script(
        &mut self,
        frame: usize,
        input: &mut egui::RawInput,
        ready: &mut Option<Instant>,
    ) {
        let geometry = self.editor.geometry();
        let word = |needle: &str, nth: usize| {
            SOURCE
                .match_indices(needle)
                .nth(nth)
                .and_then(|(at, _)| geometry.offset_to_rect(at + 1))
                .map(|r| r.center())
        };
        let modifiers = Modifiers::NONE;
        // Окно снимка может не получить фокус ОС; без него egui снимает фокус виджета.
        if frame >= 3 {
            input.focused = true;
        }
        match frame {
            3 => {
                if let Some(pos) = word("decode_field", 0) {
                    input.events.push(egui::Event::PointerMoved(pos));
                }
            }
            4 | 5 => {
                if let Some(pos) = word("decode_field", 0) {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: frame == 4,
                        modifiers,
                    });
                }
            }
            7 => {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key: Key::N,
                        physical_key: Some(Key::N),
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
            }
            9 => {
                let at = SOURCE.find("memcpy(").unwrap_or_default();
                let end = SOURCE[at..].find(';').map_or(at, |n| at + n + 1);
                let _ = self.editor.select_range(at..end);
            }
            11.. => {
                if let Some(pos) = word("status", 5) {
                    input.events.push(egui::Event::PointerMoved(pos));
                    ready.get_or_insert_with(Instant::now);
                }
            }
            _ => {}
        }
    }
}
