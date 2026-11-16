//! Тесты каталога и установки. Часть тестов видна только при включённых
//! фичах (`cargo test -p egui-fonts --features ...`): без фич остаётся
//! проверка пустого каталога и файловых источников.

use std::sync::Arc;
use std::time::Duration;

use egui::{Context, FontDefinitions, FontFamily, FontId};
use egui_fonts::{
    FontError, FontSet, FontSource, Kind, Role, Style, catalog, catalog_total_bytes,
    heading_family, install, lookup, ui_family,
};
use egui_test_rig::Rig;
use skrifa::MetadataProvider as _;

/// Сколько шрифтовых фич включено в этой сборке.
fn enabled_font_features() -> usize {
    [
        cfg!(feature = "ui-inter"),
        cfg!(feature = "ui-roboto"),
        cfg!(feature = "ui-plex-sans"),
        cfg!(feature = "ui-noto-sans"),
        cfg!(feature = "mono-jetbrains"),
        cfg!(feature = "mono-fira-code"),
        cfg!(feature = "mono-plex"),
        cfg!(feature = "mono-source-code"),
        cfg!(feature = "mono-cascadia"),
        cfg!(feature = "script-hebrew"),
        cfg!(feature = "script-arabic"),
        cfg!(feature = "script-devanagari"),
        cfg!(feature = "script-thai"),
        cfg!(feature = "script-armenian"),
        cfg!(feature = "script-georgian"),
        cfg!(feature = "script-bengali"),
        cfg!(feature = "script-tamil"),
        cfg!(feature = "cjk-sc"),
        cfg!(feature = "cjk-tc"),
        cfg!(feature = "cjk-jp"),
        cfg!(feature = "cjk-kr"),
        cfg!(feature = "symbols"),
        cfg!(feature = "symbols2"),
        cfg!(feature = "math"),
        cfg!(feature = "nerd"),
        cfg!(feature = "emoji-mono"),
        cfg!(feature = "emoji-color"),
        cfg!(feature = "emoji-color-flags"),
    ]
    .into_iter()
    .filter(|on| *on)
    .count()
}

/// Образец текста, который cmap шрифта фичи обязан покрыть.
const SAMPLES: &[(&str, &str)] = &[
    #[cfg(feature = "ui-inter")]
    ("ui-inter", "Привет, мир Αβγ"),
    #[cfg(feature = "ui-roboto")]
    ("ui-roboto", "Привет, мир Αβγ"),
    #[cfg(feature = "ui-plex-sans")]
    ("ui-plex-sans", "Привет, мир Αβγ"),
    #[cfg(feature = "ui-noto-sans")]
    ("ui-noto-sans", "Привет, мир Αβγ"),
    #[cfg(feature = "mono-jetbrains")]
    ("mono-jetbrains", "Привет, мир Αβγ"),
    #[cfg(feature = "mono-fira-code")]
    ("mono-fira-code", "Привет, мир Αβγ"),
    // В IBM Plex Mono греческого почти нет (CATALOG.md).
    #[cfg(feature = "mono-plex")]
    ("mono-plex", "Привет, мир"),
    #[cfg(feature = "mono-source-code")]
    ("mono-source-code", "Привет, мир Αβγ"),
    #[cfg(feature = "mono-cascadia")]
    ("mono-cascadia", "Привет, мир Αβγ"),
    #[cfg(feature = "script-hebrew")]
    ("script-hebrew", "שלום"),
    #[cfg(feature = "script-arabic")]
    ("script-arabic", "مرحبا"),
    #[cfg(feature = "script-devanagari")]
    ("script-devanagari", "नमस्ते"),
    #[cfg(feature = "script-thai")]
    ("script-thai", "สวัสดี"),
    #[cfg(feature = "script-armenian")]
    ("script-armenian", "Բարև"),
    #[cfg(feature = "script-georgian")]
    ("script-georgian", "გამარჯობა"),
    #[cfg(feature = "script-bengali")]
    ("script-bengali", "নমস্কার"),
    #[cfg(feature = "script-tamil")]
    ("script-tamil", "வணக்கம்"),
    #[cfg(feature = "cjk-sc")]
    ("cjk-sc", "你好世界"),
    #[cfg(feature = "cjk-tc")]
    ("cjk-tc", "你好世界"),
    #[cfg(feature = "cjk-jp")]
    ("cjk-jp", "こんにちは日本語"),
    #[cfg(feature = "cjk-kr")]
    ("cjk-kr", "안녕하세요"),
    #[cfg(feature = "symbols")]
    ("symbols", "←↑→↓"),
    #[cfg(feature = "symbols2")]
    ("symbols2", "⠁⠃⠉"),
    #[cfg(feature = "math")]
    ("math", "∑∫√∞"),
    #[cfg(feature = "nerd")]
    ("nerd", "\u{E0B0}\u{E0B1}\u{E725}"),
    #[cfg(feature = "emoji-mono")]
    ("emoji-mono", "😀🙂"),
    #[cfg(feature = "emoji-color")]
    ("emoji-color", "😀🙂"),
    #[cfg(feature = "emoji-color-flags")]
    ("emoji-color-flags", "😀🙂"),
];

fn ink(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
}

const ROBOTO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/roboto/Roboto-Regular.ttf"
);
const ARMENIAN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/noto-sans-armenian/NotoSansArmenian-Regular.ttf"
);
const GEORGIAN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/noto-sans-georgian/NotoSansGeorgian-Regular.ttf"
);

/// Есть ли у семейства глифы для всех символов текста (без рендерера:
/// дельты атласа некому применить).
fn has_all(ctx: &Context, family: FontFamily, text: &str) -> bool {
    let font = FontId::new(16.0, family);
    let mut found = false;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        found = ui.fonts_mut(|f| f.has_glyphs(&font, text));
    });
    out.textures_delta.clear();
    found
}

fn primary_names(ctx: &Context, family: &FontFamily) -> Vec<String> {
    let mut names = Vec::new();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        names = ui.fonts(|f| {
            f.definitions()
                .families
                .get(family)
                .cloned()
                .unwrap_or_default()
        });
    });
    out.textures_delta.clear();
    names
}

// --- (а) каталог ----------------------------------------------------------

#[test]
fn catalog_follows_the_enabled_features() {
    let n = enabled_font_features();
    assert_eq!(catalog().len(), n);
    if n == 0 {
        assert!(catalog().is_empty());
        assert_eq!(catalog_total_bytes(), 0);
        let report = install(&Context::default(), &FontSet::new()).unwrap();
        assert_eq!(report.embedded_bytes, 0);
        assert!(report.installed.is_empty());
    }
    assert_eq!(FontSet::new().embedded_bytes(), 0);
    let total: usize = catalog().iter().map(|i| i.embedded_bytes).sum();
    assert_eq!(total, catalog_total_bytes());
    for info in catalog() {
        assert!(!info.files.is_empty(), "{}", info.id);
        let sum: usize = info.files.iter().map(|f| f.data.len()).sum();
        assert_eq!(sum, info.embedded_bytes, "{}", info.id);
        assert!(lookup(info.id).is_some());
        assert!(info.regular().is_some(), "{}", info.id);
        // Правило проекта: только OFL/Apache/MIT; выражение SPDX из них через AND.
        assert!(
            info.license
                .split(" AND ")
                .all(|l| matches!(l, "OFL-1.1" | "Apache-2.0" | "MIT")),
            "{}: {}",
            info.id,
            info.license
        );
        // NOTICE называет те же лицензии (сверка семейства по первому файлу).
        if info.id == "nerd" {
            assert_eq!(
                info.license, "MIT AND OFL-1.1",
                "в подмножестве есть Weather Icons (OFL)"
            );
        }
    }
    let mut ids: Vec<_> = catalog().iter().map(|i| i.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "id записей каталога уникальны");
}

/// SHA-256 (FIPS 180-4) без зависимостей — только для сверки `NOTICE`.
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    let (blocks, _) = msg.as_chunks::<64>();
    for block in blocks {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// Правило «новый шрифт = лицензия + строка NOTICE + SHA-256» — проверкой, а не
/// договорённостью: каждый файл шрифта в `assets/` описан в `NOTICE` с тем же
/// размером и SHA-256, каждая строка `NOTICE` указывает на файл, у каждого
/// каталога со шрифтом есть `LICENSE*`, итог `NOTICE` равен сумме размеров.
/// Не зависит от фич: сверяет файлы на диске (то, что раздаётся в пакете).
#[test]
fn notice_matches_every_font_file_by_size_and_sha256() {
    // Контрольные векторы FIPS 180-4.
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let notice = std::fs::read_to_string(root.join("NOTICE")).unwrap();
    // (имя файла, размер, sha) из пар строк «Font: … -- <файл> (<n> bytes)» / «SHA-256: …».
    let mut rows: Vec<(String, u64, String)> = Vec::new();
    let mut pending: Option<(String, u64)> = None;
    for line in notice.lines() {
        if let Some(rest) = line.strip_prefix("Font:") {
            let (_, tail) = rest.rsplit_once(" -- ").expect("строка Font: без « -- »");
            let (name, size) = tail.split_once(" (").unwrap();
            let size = size.trim_suffix(" bytes)").parse().unwrap();
            assert!(pending.replace((name.to_owned(), size)).is_none(), "{line}");
        } else if let Some(sha) = line.strip_prefix("SHA-256:") {
            let (name, size) = pending.take().expect("SHA-256 без строки Font:");
            rows.push((name, size, sha.trim().to_owned()));
        }
    }
    assert!(pending.is_none());
    let mut files = Vec::new();
    for dir in std::fs::read_dir(root.join("assets")).unwrap() {
        let dir = dir.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        let mut fonts = 0;
        let mut licence = false;
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            licence |= name.starts_with("LICENSE");
            if matches!(
                f.extension().and_then(|e| e.to_str()),
                Some("ttf" | "otf" | "ttc" | "woff" | "woff2")
            ) {
                fonts += 1;
                files.push((name, f));
            }
        }
        assert!(
            fonts == 0 || licence,
            "{}: шрифт без LICENSE*",
            dir.display()
        );
    }
    assert_eq!(
        files.len(),
        rows.len(),
        "файлов шрифтов и строк NOTICE поровну"
    );
    let mut total = 0;
    for (name, path) in &files {
        let row = rows
            .iter()
            .find(|r| &r.0 == name)
            .unwrap_or_else(|| panic!("{name}: нет строки в NOTICE"));
        let data = std::fs::read(path).unwrap();
        assert_eq!(data.len() as u64, row.1, "{name}: размер");
        assert_eq!(sha256(&data), row.2, "{name}: SHA-256");
        total += row.1;
    }
    assert!(
        notice.contains(&format!("Total size of assets/ font files: {total} bytes")),
        "итог NOTICE не равен сумме {total}"
    );
}

// --- (б) cmap каждой включённой фичи ---------------------------------------

#[test]
fn every_file_parses_and_cmap_covers_its_sample() {
    // У каждой записи есть образец, и наоборот.
    for info in catalog() {
        assert!(
            SAMPLES.iter().any(|(id, _)| *id == info.id),
            "нет образца для {}",
            info.id
        );
    }
    for (id, sample) in SAMPLES {
        let info = lookup(id).unwrap_or_else(|| panic!("нет записи {id}"));
        for file in info.files {
            let font = skrifa::FontRef::new(file.data)
                .unwrap_or_else(|e| panic!("{} не разбирается: {e}", file.name));
            // Образец проверяем на всех весах только у основных шрифтов.
            let all_weights = matches!(info.kind, Kind::Ui | Kind::Mono);
            if file.style != Style::Regular && !all_weights {
                continue;
            }
            let charmap = font.charmap();
            for c in sample.chars().filter(|c| !c.is_whitespace()) {
                let glyph = charmap.map(c);
                assert!(
                    glyph.is_some_and(|g| g != skrifa::GlyphId::NOTDEF),
                    "{}: нет глифа U+{:04X} {c}",
                    file.name,
                    u32::from(c)
                );
            }
        }
    }
}

// --- (д) раскладка: глиф вместо «тофу» --------------------------------------

/// Набор из всех включённых шрифтов: UI/моно — первые из каталога (иначе
/// Roboto из файла: без основного шрифта семейство пусто), остальное — запасные.
fn everything() -> FontSet {
    let mut set = FontSet::new();
    let mut ui = false;
    let mut mono = false;
    for info in catalog() {
        let source = FontSource::Embedded(info.id);
        match info.kind {
            Kind::Ui if !ui => {
                ui = true;
                set = set.source(Role::Ui, source);
            }
            Kind::Mono if !mono => {
                mono = true;
                set = set.source(Role::Mono, source);
            }
            Kind::Ui | Kind::Mono => {}
            _ => set = set.source(Role::Fallback, source),
        }
    }
    if !ui {
        set = set.file(Role::Ui, ROBOTO);
    }
    if !mono {
        set = set.file(Role::Mono, ROBOTO);
    }
    set
}

#[test]
fn samples_draw_glyphs_not_tofu_in_every_text_family() {
    let ctx = Context::default();
    let set = everything();
    let report = install(&ctx, &set).unwrap();
    // Отчёт считает ровно выбранное: лишние UI/моно-шрифты каталога в набор не входят.
    assert_eq!(report.embedded_bytes, set.embedded_bytes());
    assert!(report.embedded_bytes <= catalog_total_bytes());
    // Контроль: символ без глифа нигде не «находится».
    assert!(!has_all(&ctx, FontFamily::Proportional, "\u{0378}"));
    for (id, sample) in SAMPLES {
        let text: String = ink(sample).collect();
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            // Моноширинный Plex без греческого: основной шрифт моно — первый
            // из каталога, образцы письма идут из запасных.
            assert!(
                has_all(&ctx, family.clone(), &text),
                "{id}: «{text}» в {family:?}"
            );
        }
    }
}

#[test]
fn layout_of_a_script_has_width_and_a_galley() {
    // Раскладка (а не только has_glyph): ширина > 0 и по глифу на символ.
    let ctx = Context::default();
    install(&ctx, &everything()).unwrap();
    let mut widths = Vec::new();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        for (_, sample) in SAMPLES {
            let text: String = ink(sample).collect();
            let galley = ui.painter().layout_no_wrap(
                text.clone(),
                FontId::proportional(16.0),
                egui::Color32::WHITE,
            );
            widths.push((text, galley.size().x));
        }
    });
    out.textures_delta.clear();
    for (text, w) in widths {
        assert!(w > 0.0, "{text}");
    }
}

// --- (в) идемпотентность и set_fonts -----------------------------------------

#[test]
fn install_is_idempotent_and_survives_set_fonts() {
    let ctx = Context::default();
    let set = everything();
    let first = install(&ctx, &set).unwrap();
    assert!(!first.already_installed);
    let again = install(&ctx, &set).unwrap();
    assert!(again.already_installed);
    assert_eq!(first.embedded_bytes, again.embedded_bytes);
    assert_eq!(first.installed, again.installed);
    // Основной шрифт стоит в семействе один раз и первым.
    let names = primary_names(&ctx, &FontFamily::Proportional);
    assert!(!names.is_empty());
    assert_eq!(names.iter().filter(|n| **n == names[0]).count(), 1);
    let before = names[0].clone();

    // Полный set_fonts стирает основные шрифты, но не провайдер.
    ctx.set_fonts(FontDefinitions::empty());
    assert!(!primary_names(&ctx, &FontFamily::Proportional).contains(&before));
    // Повторный install возвращает основные шрифты, провайдер не дублируется.
    let restored = install(&ctx, &set).unwrap();
    assert!(restored.already_installed);
    assert!(primary_names(&ctx, &FontFamily::Proportional).contains(&before));
}

#[test]
fn fallback_scripts_survive_set_fonts() {
    let ctx = Context::default();
    let set = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, ARMENIAN);
    install(&ctx, &set).unwrap();
    assert!(has_all(&ctx, FontFamily::Proportional, "Բարև"));
    let mut defs = FontDefinitions::empty();
    set.apply_to(&mut defs).unwrap();
    ctx.set_fonts(defs.clone());
    assert!(has_all(&ctx, FontFamily::Proportional, "Բարև"));
    assert!(has_all(&ctx, FontFamily::Monospace, "Բարև"));
    // apply_to идемпотентен: второй вызов не дублирует имя в цепочке.
    let len = defs.families[&FontFamily::Proportional].len();
    set.apply_to(&mut defs).unwrap();
    assert_eq!(defs.families[&FontFamily::Proportional].len(), len);
    // Полный set_fonts без основного шрифта: провайдер отвечает, пока есть
    // хоть какой-то основной шрифт цепочки.
    ctx.set_fonts(FontDefinitions::empty());
    install(&ctx, &set).unwrap();
    assert!(has_all(&ctx, FontFamily::Proportional, "Բարև"));
}

#[test]
fn changing_the_set_replaces_the_provider_answers() {
    let ctx = Context::default();
    let a = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, ARMENIAN);
    install(&ctx, &a).unwrap();
    assert!(has_all(&ctx, FontFamily::Proportional, "Բարև"));
    let b = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, GEORGIAN);
    let report = install(&ctx, &b).unwrap();
    assert!(!report.already_installed);
    assert!(has_all(&ctx, FontFamily::Proportional, "გამარჯობა"));
    assert!(
        !has_all(&ctx, FontFamily::Proportional, "Բարև"),
        "прежнее поколение провайдера молчит"
    );
}

/// Две первые установки в один контекст из разных потоков одновременно: обе
/// не находят состояния контекста. Без вставки «только если нет» каждая ставила
/// своё состояние и провайдер поколения 0; состояние проигравшего никто больше не
/// менял, и его провайдер отвечал своим набором и после смены набора.
#[test]
fn concurrent_first_installs_leave_one_live_provider() {
    let a = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, ARMENIAN);
    let b = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, GEORGIAN);
    let c = FontSet::new().file(Role::Ui, ROBOTO);
    for round in 0..8 {
        let ctx = Context::default();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            for set in [&a, &b] {
                let (ctx, barrier) = (&ctx, &barrier);
                s.spawn(move || {
                    barrier.wait();
                    install(ctx, set).unwrap();
                });
            }
        });
        assert!(!install(&ctx, &c).unwrap().already_installed);
        assert!(has_all(&ctx, FontFamily::Proportional, "Abc"));
        assert!(
            !has_all(&ctx, FontFamily::Proportional, "Բարև")
                && !has_all(&ctx, FontFamily::Proportional, "გამარჯობა"),
            "раунд {round}: провайдер прежнего набора всё ещё отвечает"
        );
    }
}

/// R15: замена определений в проходе, где текст уже раскладывался. egui
/// применяет `set_fonts` только со следующего прохода, поэтому пара
/// `Context::set_fonts` + `install` теряет основной шрифт (до следующего
/// `install`), а `egui_fonts::set_fonts` оставляет его ровно один раз.
#[test]
fn set_fonts_inside_a_pass_keeps_the_primary_font_once() {
    let set = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, ARMENIAN);
    let in_pass = |ctx: &Context, f: &dyn Fn(&Context)| {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.label("Abc"); // шрифты этого прохода уже использованы
            f(ui.ctx());
        });
        out.textures_delta.clear();
    };

    // Пара Context::set_fonts + install: поведение egui, которое обходит set_fonts.
    let ctx = Context::default();
    install(&ctx, &set).unwrap();
    let roboto = primary_names(&ctx, &FontFamily::Proportional)[0].clone();
    in_pass(&ctx, &|ctx| {
        ctx.set_fonts(FontDefinitions::default());
        install(ctx, &set).unwrap();
    });
    assert!(
        !primary_names(&ctx, &FontFamily::Proportional).contains(&roboto),
        "egui стал применять set_fonts сразу — пересмотреть R15"
    );
    // Следующий install того же набора (быстрый путь) замечает потерю и возвращает шрифт.
    assert!(install(&ctx, &set).unwrap().already_installed);
    let names = primary_names(&ctx, &FontFamily::Proportional);
    assert_eq!(names.first(), Some(&roboto), "{names:?}");

    // egui_fonts::set_fonts в том же положении: шрифт на месте с первого кадра и один.
    let ctx = Context::default();
    install(&ctx, &set).unwrap();
    let _ = primary_names(&ctx, &FontFamily::Proportional);
    in_pass(&ctx, &|ctx| {
        egui_fonts::set_fonts(ctx, &set, FontDefinitions::default()).unwrap();
        install(ctx, &set).unwrap();
    });
    let names = primary_names(&ctx, &FontFamily::Proportional);
    assert_eq!(names.first(), Some(&roboto), "{names:?}");
    assert_eq!(
        names.iter().filter(|n| **n == roboto).count(),
        1,
        "{names:?}"
    );
    // Шрифты egui по умолчанию из новых определений — за основным.
    assert!(names.len() > 1, "{names:?}");
    assert!(has_all(&ctx, FontFamily::Proportional, "Abc Բարև"));
    install(&ctx, &set).unwrap();
    let again = primary_names(&ctx, &FontFamily::Proportional);
    assert_eq!(again, names, "повтор ничего не добавляет");

    // Ошибка набора: контекст не тронут, set_fonts не вызван.
    let bad = FontSet::new().file(Role::Ui, "no/such/font.ttf");
    assert!(matches!(
        egui_fonts::set_fonts(&ctx, &bad, FontDefinitions::empty()),
        Err(FontError::Io { .. })
    ));
    assert_eq!(primary_names(&ctx, &FontFamily::Proportional), names);
}

/// R16: файл приложения читается один раз на контекст. Смена набора туда и
/// обратно не перечитывает диск (файл заперт для чтения); изменённый файл
/// (другие размер и время) перечитывается при следующей сборке набора.
#[cfg(windows)]
#[test]
fn file_is_read_once_per_context_and_reread_when_it_changes() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let dir = std::env::temp_dir().join(format!("egui-fonts-file-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ui.ttf");
    std::fs::copy(ROBOTO, &path).unwrap();

    let ctx = Context::default();
    let a = FontSet::new().file(Role::Ui, &path);
    let b = a.clone().file(Role::Fallback, ARMENIAN);
    let armenian = std::fs::metadata(ARMENIAN).unwrap().len() as usize;
    let first = install(&ctx, &a).unwrap();
    {
        // Без совместного доступа: прочитать файл нельзя, метаданные — можно.
        let _lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(std::fs::read(&path).is_err(), "блокировка не мешает чтению");
        let with_b = install(&ctx, &b).unwrap();
        assert_eq!(with_b.external_bytes, first.external_bytes + armenian);
        let back = install(&ctx, &a).unwrap();
        assert!(
            !back.already_installed,
            "A→B→A — новая сборка набора, но без чтения"
        );
    }
    // Файл заменён: другое содержимое — другое имя грани и размер в отчёте.
    std::fs::copy(GEORGIAN, &path).unwrap();
    let georgian = std::fs::metadata(GEORGIAN).unwrap().len() as usize;
    let changed = install(&ctx, &b).unwrap();
    assert_eq!(changed.external_bytes, georgian + armenian);
    assert!(has_all(&ctx, FontFamily::Proportional, "გამარჯობა"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn named_families_heading_and_styles() {
    let ctx = Context::default();
    let set = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Heading, ARMENIAN)
        .file(Role::Fallback, GEORGIAN);
    let report = install(&ctx, &set).unwrap();
    assert!(report.families.contains(&heading_family()));
    assert!(has_all(&ctx, heading_family(), "Բարև"));
    // В семействе заголовка работают и запасные шрифты набора.
    assert!(has_all(&ctx, heading_family(), "გამარჯობა"));
    // Без начертания в файле именованного семейства нет, а `Regular` — это Proportional.
    assert!(!report.families.contains(&ui_family(Style::Bold)));
    assert_eq!(ui_family(Style::Regular), FontFamily::Proportional);
}

// --- (е) источники: файлы и ошибки ---------------------------------------------

#[test]
fn file_source_errors_are_values() {
    let ctx = Context::default();
    let missing = FontSet::new().file(Role::Ui, "no/such/font.ttf");
    assert!(matches!(install(&ctx, &missing), Err(FontError::Io { .. })));
    let garbage = FontSet::new().bytes(Role::Fallback, Arc::<[u8]>::from(vec![0u8; 64]));
    let err = install(&ctx, &garbage).unwrap_err();
    assert!(matches!(err, FontError::Parse { .. }), "{err}");
    assert!(!err.to_string().is_empty());
    let truncated = std::fs::read(ARMENIAN).unwrap();
    let truncated = FontSet::new().bytes(Role::Ui, Arc::<[u8]>::from(truncated[..40].to_vec()));
    assert!(matches!(
        install(&ctx, &truncated),
        Err(FontError::Parse { .. })
    ));
    let unknown = FontSet::new().source(Role::Ui, FontSource::Embedded("ui-nonexistent"));
    assert!(matches!(
        install(&ctx, &unknown),
        Err(FontError::NotCompiledIn { .. })
    ));
    // Установка атомарна: после ошибок контекст чист и принимает хороший набор.
    let good = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, ARMENIAN);
    let report = install(&ctx, &good).unwrap();
    assert!(!report.already_installed);
    assert!(report.external_bytes > 0);
    assert_eq!(report.embedded_bytes, 0);
    assert!(has_all(&ctx, FontFamily::Proportional, "Բարև"));

    // Статические байты и Arc<[u8]> тоже принимаются.
    let bytes: Arc<[u8]> = std::fs::read(GEORGIAN).unwrap().into();
    let ctx2 = Context::default();
    let set = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .bytes(Role::Fallback, bytes);
    install(&ctx2, &set).unwrap();
    assert!(has_all(&ctx2, FontFamily::Monospace, "გამარჯობა"));
}

#[test]
fn optional_sources_without_their_features_are_errors() {
    let ctx = Context::default();
    let system = install(&ctx, &FontSet::new().system_fallback(true));
    let icons = install(&Context::default(), &FontSet::new().icons(true));
    assert_eq!(
        matches!(system, Err(FontError::NotCompiledIn { .. })),
        !cfg!(feature = "system-fonts")
    );
    assert_eq!(
        matches!(icons, Err(FontError::NotCompiledIn { .. })),
        !cfg!(feature = "icons")
    );
}

#[cfg(feature = "icons")]
#[test]
fn icons_role_shares_the_icons_font() {
    let ctx = Context::default();
    let set = FontSet::new().file(Role::Ui, ROBOTO).icons(true);
    let report = install(&ctx, &set).unwrap();
    assert!(report.icons);
    let icon = egui_icons::icons::ICON_ADD.codepoint;
    assert!(has_all(&ctx, FontFamily::Proportional, icon));
}

#[cfg(feature = "system-fonts")]
#[test]
fn system_fallback_installs_without_errors() {
    let ctx = Context::default();
    let set = FontSet::new().file(Role::Ui, ROBOTO).system_fallback(true);
    let report = install(&ctx, &set).unwrap();
    assert!(report.system_fallback);
    // Латиница берётся из своего шрифта, системный источник не опрашивается.
    assert!(has_all(&ctx, FontFamily::Proportional, "Abc"));
}

// --- (ж) повторный install: быстрый путь без выделений ----------------------------

/// Счётный аллокатор: число выделений **текущего потока** (тесты идут
/// параллельно, общий счётчик смешал бы чужие выделения).
struct CountingAlloc;

thread_local! {
    // `const`-инициализация без `Drop`: доступ не выделяет память и не
    // регистрирует деструктор, поэтому безопасен внутри аллокатора.
    static ALLOCS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

// SAFETY: каждый метод делегирует `System` с теми же аргументами и возвращает
// его результат без изменений: контракты `GlobalAlloc` (выравнивание, размер,
// владение указателем) выполняет `System`. Счётчик — `Cell<u64>` потока без
// собственных выделений; `try_with` не паникует при разрушении потока. Без
// `unsafe` число выделений внутри `install` не измерить.
#[expect(unsafe_code, reason = "счётчик выделений — только в тесте")]
unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: контракт вызывающего передаётся `System` как есть.
        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: контракт вызывающего передаётся `System` как есть.
        unsafe { std::alloc::System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        // SAFETY: `ptr` выделен этим же аллокатором (то есть `System`) с `layout`.
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: `ptr` выделен `System` с `layout`; `new_size` проверил вызывающий.
        unsafe { std::alloc::System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

fn allocs() -> u64 {
    ALLOCS.with(std::cell::Cell::get)
}

/// `Debug` набора не печатает байты шрифтов (мегабайты в журнале).
#[test]
fn debug_of_a_set_does_not_dump_font_bytes() {
    let bytes: Arc<[u8]> = vec![0xAB; 4096].into();
    let set = FontSet::new()
        .bytes(Role::Ui, bytes)
        .static_bytes(Role::Fallback, &[1, 2, 3])
        .file(Role::Mono, "a.ttf");
    let text = format!("{set:?}");
    assert!(text.contains("Bytes(4096 bytes)"), "{text}");
    assert!(text.contains("Static(3 bytes)"), "{text}");
    assert!(text.contains("a.ttf"), "{text}");
    assert!(text.len() < 400, "{text}");
}

/// Набор, отчёт и ошибка передаются между потоками (настройка в фоне,
/// установка на UI-потоке).
#[test]
fn public_types_are_send_and_sync() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<FontSet>();
    send_sync::<egui_fonts::InstallReport>();
    send_sync::<FontError>();
    send_sync::<FontSource>();
}

/// Вызов `install` каждый кадр «по неосторожности»: тот же набор (тот же
/// объект, его клон или равный, собранный заново) — без выделений памяти и
/// без перечитывания файлов; основные шрифты на месте.
#[test]
fn repeated_install_of_the_same_set_does_not_allocate() {
    let ctx = Context::default();
    let set = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Mono, ROBOTO)
        .file(Role::Fallback, ARMENIAN)
        .file(Role::Fallback, GEORGIAN);
    let rebuilt = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Mono, ROBOTO)
        .file(Role::Fallback, ARMENIAN)
        .file(Role::Fallback, GEORGIAN);
    let clone = set.clone();
    install(&ctx, &set).unwrap();
    // Кадры: определения применены, основные шрифты в семействах.
    assert!(has_all(&ctx, FontFamily::Proportional, "Abc Բարև"));
    assert!(has_all(&ctx, FontFamily::Monospace, "Abc"));
    let _ = install(&ctx, &set).unwrap();

    const N: u32 = 200;
    for (what, s) in [("same", &set), ("clone", &clone), ("rebuilt", &rebuilt)] {
        let before = allocs();
        let t0 = std::time::Instant::now();
        for _ in 0..N {
            let report = install(&ctx, s).unwrap();
            assert!(report.already_installed);
            std::hint::black_box(report);
        }
        let per_call = t0.elapsed() / N;
        let n = allocs() - before;
        eprintln!(
            "install ({what}): {per_call:?}/call, {:.1} allocs/call",
            n as f64 / f64::from(N)
        );
        assert_eq!(n, 0, "повторный install ({what}) выделяет память");
    }
}

// --- (г) нет холостых кадров -------------------------------------------------------

#[test]
fn install_does_not_keep_the_event_loop_awake() {
    let rig = Rig::new([300.0, 100.0]).warmed_up();
    let ctx = rig.ctx().clone();
    let set = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Fallback, ARMENIAN);
    let ui = |ui: &mut egui::Ui| {
        ui.label("Abc Բարև");
    };
    install(&ctx, &set).unwrap();
    // Первый кадр после установки может просить перерисовку (один раз) ...
    rig.settle(3, ui);
    // ... дальше egui простаивает, повторный install того же набора не будит.
    for _ in 0..3 {
        assert_eq!(rig.frame(vec![], ui).repaint_delay(), Duration::MAX);
    }
    install(&ctx, &set).unwrap();
    install(&ctx, &set).unwrap();
    for _ in 0..3 {
        assert_eq!(
            rig.frame(vec![], ui).repaint_delay(),
            Duration::MAX,
            "повторный install не должен просить кадры"
        );
    }
}

// --- фичи ----------------------------------------------------------------------------

#[cfg(all(feature = "ui-inter", feature = "mono-jetbrains"))]
#[test]
fn recommended_pair_installs_and_reports_sizes() {
    use egui_fonts::{MonoFont, UiFont};
    let ctx = Context::default();
    let set = FontSet::new()
        .ui(UiFont::Inter)
        .mono(MonoFont::JetBrains)
        .heading(UiFont::Inter);
    let expected = UiFont::Inter.info().embedded_bytes + MonoFont::JetBrains.info().embedded_bytes;
    assert_eq!(set.embedded_bytes(), expected);
    let report = install(&ctx, &set).unwrap();
    assert_eq!(
        report.embedded_bytes, expected,
        "heading не считается дважды"
    );
    assert_eq!(*report.installed, ["ui-inter", "mono-jetbrains"]);
    assert!(report.families.contains(&ui_family(Style::Bold)));
    assert!(report.families.contains(&ui_family(Style::Medium)));
    assert!(report.families.contains(&ui_family(Style::Italic)));
    assert!(
        report
            .families
            .contains(&egui_fonts::mono_family(Style::Bold))
    );
    for family in [
        ui_family(Style::Bold),
        ui_family(Style::Italic),
        egui_fonts::mono_family(Style::Bold),
        heading_family(),
    ] {
        assert!(has_all(&ctx, family.clone(), "Привет"), "{family:?}");
    }
    assert!(has_all(&ctx, FontFamily::Monospace, "Привет"));
    // Моноширинное семейство без курсива: именованного семейства нет.
    assert!(
        !report
            .families
            .contains(&egui_fonts::mono_family(Style::Italic))
    );
}

// --- R3: RTL без bidi, R1: цвет ----------------------------------------------------------

/// Глифы первой строки текста: `(символ, x, цветной)` в порядке `Galley`.
#[allow(
    dead_code,
    reason = "нужна только тестам с фичами письменностей и emoji"
)]
fn glyph_row(ctx: &Context, text: &str) -> Vec<(char, f32, bool)> {
    let mut row = Vec::new();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let galley = ui.painter().layout_no_wrap(
            text.to_owned(),
            FontId::proportional(20.0),
            egui::Color32::WHITE,
        );
        row = galley.rows[0]
            .row
            .glyphs
            .iter()
            .map(|g| (g.chr, g.pos.x, g.is_color))
            .collect();
    });
    out.textures_delta.clear();
    row
}

#[cfg(all(
    feature = "ui-inter",
    feature = "script-hebrew",
    feature = "script-arabic"
))]
#[test]
fn rtl_order_without_bidi() {
    use egui_fonts::{Script, UiFont};
    let ctx = Context::default();
    install(
        &ctx,
        &FontSet::new()
            .ui(UiFont::Inter)
            .scripts([Script::Hebrew, Script::Arabic]),
    )
    .unwrap();
    let x_of = |row: &[(char, f32, bool)], c: char| row.iter().find(|g| g.0 == c).map(|g| g.1);

    // Чисто RTL-метки: шейпинг по правилам письма — первый символ правее последнего.
    let he = glyph_row(&ctx, "שלום");
    eprintln!("שלום: {he:?}");
    // Глифы идут в визуальном порядке (слева направо: ם ו ל ש): первая буква справа.
    assert!(
        x_of(&he, 'ש').unwrap() > x_of(&he, 'ם').unwrap(),
        "иврит одним прогоном идёт справа налево"
    );
    let ar = glyph_row(&ctx, "مرحبا");
    eprintln!("مرحبا: {ar:?}");
    assert!(x_of(&ar, 'م').unwrap() > x_of(&ar, 'ا').unwrap());

    // Две RTL-слова в LTR-окружении: при честном bidi `עולם` стоит левее `שלום`.
    let mixed = glyph_row(&ctx, "abc שלום עולם def");
    eprintln!("mixed: {mixed:?}");
    let shin = x_of(&mixed, 'ש').unwrap();
    let ayin = x_of(&mixed, 'ע').unwrap();
    let (a, d) = (x_of(&mixed, 'a').unwrap(), x_of(&mixed, 'd').unwrap());
    assert!(a < d, "латиница слева направо");
    // Фиксируем фактическое поведение (Ruling R3): порядок слов не по UAX #9.
    assert!(
        shin < ayin,
        "если это упало — bidi заработал, пересмотреть R3 (shin={shin}, ayin={ayin})"
    );
}

/// R1: цветной emoji рисуется своими цветами (`is_color`), а не цветом текста;
/// монохромный — окрашивается. Фича `emoji-color` включает `epaint/color_fonts`.
#[cfg(feature = "emoji-color")]
#[test]
fn color_emoji_glyphs_are_color() {
    use egui_fonts::Emoji;
    let ctx = Context::default();
    install(
        &ctx,
        &FontSet::new().file(Role::Ui, ROBOTO).emoji(Emoji::Color),
    )
    .unwrap();
    // Первый кадр: провайдер добавлен, семейства пересобираются на следующем.
    let _ = glyph_row(&ctx, "x");
    let row = glyph_row(&ctx, "😀🚀");
    eprintln!("emoji: {row:?}");
    assert!(
        row.iter().filter(|g| g.0 != 'x').all(|g| g.2),
        "цветные глифы COLRv1 должны иметь is_color"
    );
    // Латиница рядом цветной не становится.
    assert!(glyph_row(&ctx, "x").iter().all(|g| !g.2));
}

// ---------------------------------------------------------------------------
// Слой bidi: визуальный порядок глифов в Galley.

/// Символы строки в порядке слева направо по позициям глифов `Galley`; нулевой
/// ширины (продолжения кластеров, невидимки) пропущены.
#[cfg(all(
    feature = "bidi",
    feature = "ui-inter",
    feature = "script-hebrew",
    feature = "script-arabic"
))]
fn visual_chars(ctx: &Context, text: &str) -> String {
    let mut glyphs: Vec<(char, f32)> = Vec::new();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let galley = ui.painter().layout_no_wrap(
            text.to_owned(),
            FontId::proportional(20.0),
            egui::Color32::WHITE,
        );
        assert_eq!(galley.rows.len(), 1, "{text:?}");
        glyphs = galley.rows[0]
            .row
            .glyphs
            .iter()
            .filter(|g| g.advance_width > 0.0)
            .map(|g| (g.chr, g.pos.x))
            .collect();
    });
    out.textures_delta.clear();
    glyphs.sort_by(|a, b| a.1.total_cmp(&b.1));
    glyphs.into_iter().map(|g| g.0).collect()
}

/// Главный тест слоя: фраза на иврите/арабском из нескольких слов, цифры, скобки и
/// смешанные строки после `bidi::visual` идут по позициям глифов так, как их
/// показывает bidi-движок; без слоя egui ставит слова слева направо.
#[cfg(all(
    feature = "bidi",
    feature = "ui-inter",
    feature = "script-hebrew",
    feature = "script-arabic"
))]
#[test]
fn bidi_visual_matches_glyph_positions_in_galley() {
    use egui_fonts::bidi::{Direction, visual, visual_in};
    use egui_fonts::{Script, UiFont};

    let ctx = Context::default();
    install(
        &ctx,
        &FontSet::new()
            .ui(UiFont::Inter)
            .scripts([Script::Hebrew, Script::Arabic]),
    )
    .unwrap();
    // Первый проход применяет провайдер запасных граней.
    let _ = visual_chars(&ctx, "abc שלום مرحبا");

    let reversed = |s: &str| s.chars().rev().collect::<String>();
    // (логическая строка, ожидаемые символы слева направо) — выписано по правилам UAX #9.
    let he = "שלום עולם טוב";
    let ar = "مرحبا بالعالم";
    let cases: Vec<(String, String)> = vec![
        // Чисто RTL: визуально — обратный порядок символов.
        (he.to_owned(), reversed(he)),
        (ar.to_owned(), reversed(ar)),
        // LTR-абзац с RTL-фразой внутри: латиница на месте, фраза зеркальна.
        (format!("abc {he} def"), format!("abc {} def", reversed(he))),
        (format!("abc {ar} def"), format!("abc {} def", reversed(ar))),
        // Числа внутри RTL — слева направо, как цифры.
        ("שלום 123 עולם".to_owned(), "םלוע 123 םולש".to_owned()),
        (
            "مرحبا 42 بالعالم".to_owned(),
            format!("{} 42 {}", reversed("بالعالم"), reversed("مرحبا")),
        ),
        // Арабско-индийские цифры (AN): тоже слева направо.
        ("مرحبا ٣٤٥".to_owned(), format!("٣٤٥ {}", reversed("مرحبا"))),
        // Скобки RTL-абзаца: зеркалирование + латиница внутри остаётся слева направо.
        ("(שלום) abc".to_owned(), "abc (םולש)".to_owned()),
        ("שלום (עולם) טוב".to_owned(), "בוט (םלוע) םולש".to_owned()),
        // Пунктуация в конце уходит влево.
        ("שלום, עולם!".to_owned(), "!םלוע ,םולש".to_owned()),
        // Иврит и арабский рядом через пробел.
        (
            "שלום مرحبا עולם".to_owned(),
            format!("םלוע {} םולש", reversed("مرحبا")),
        ),
        // Ревью: персидские цифры (класс EN, письмо Arabic) в LTR-строке — egui шейпит
        // их справа налево, слой обязан развернуть группу (раньше быстрый путь отдавал
        // строку как есть, и на экране было `۳۲۱`).
        ("abc ۱۲۳ def".to_owned(), "abc ۱۲۳ def".to_owned()),
        // Ревью: группа из одних Common-символов арабского блока (`،` `؟`) `harfrust`
        // шейпит слева направо — её нельзя разворачивать (раньше `،` и `؟` менялись местами).
        ("abc ،؟ def".to_owned(), "abc ،؟ def".to_owned()),
        (
            "مرحبا ،؟ abc".to_owned(),
            format!("abc ؟، {}", reversed("مرحبا")),
        ),
    ];
    for (logical, expected) in &cases {
        let shown = visual(logical);
        let got = visual_chars(&ctx, &shown);
        assert_eq!(&got, expected, "логическая строка {logical:?}");
    }

    // «До»: без слоя слова фразы стоят слева направо — отличие от ожидаемого.
    for logical in [he, ar, "שלום 123 עולם"] {
        let raw = visual_chars(&ctx, logical);
        let expected = visual_chars(&ctx, &visual(logical));
        assert_ne!(raw, expected, "{logical:?}: слой ничего не изменил");
    }

    // Принудительный RTL для латиницы с точкой: точка слева.
    assert_eq!(
        visual_chars(&ctx, &visual_in("Hello world.", Direction::Rtl)),
        ".Hello world"
    );

    // Первое слово фразы — правее остальных (по первой букве каждого слова).
    let shown = visual("שלום עולם טוב");
    let row = glyph_row(&ctx, &shown);
    let x_of = |c: char| row.iter().find(|g| g.0 == c).unwrap().1;
    assert!(x_of('ש') > x_of('ע') && x_of('ע') > x_of('ט'), "{row:?}");
}

/// Ревью: основной шрифт с ивритом/арабским (встроенный `mono-cascadia`, системный
/// Arial) склеивает строку в один прогон egui, и `bidi::visual` в этом семействе
/// ошибается. Раньше об этом молчали и отчёт, и журнал — теперь `InstallReport::warnings`
/// называет роль и шрифт; сам дефект схемы зафиксирован по `Galley` (упадёт, если egui
/// начнёт сегментировать по письму — тогда предупреждение пересмотреть).
#[cfg(all(
    feature = "bidi",
    feature = "ui-inter",
    feature = "mono-cascadia",
    feature = "script-hebrew"
))]
#[test]
fn bidi_warns_when_a_primary_font_contains_rtl_letters() {
    use egui_fonts::bidi::visual;
    use egui_fonts::{MonoFont, Script, UiFont};

    let ok = install(
        &Context::default(),
        &FontSet::new().ui(UiFont::Inter).script(Script::Hebrew),
    )
    .unwrap();
    assert!(ok.warnings.is_empty(), "{:?}", ok.warnings);

    let ctx = Context::default();
    let report = install(
        &ctx,
        &FontSet::new()
            .ui(UiFont::Inter)
            .mono(MonoFont::Cascadia)
            .script(Script::Hebrew),
    )
    .unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("`mono`") && w.contains("mono-cascadia") && w.contains("Hebrew")),
        "{:?}",
        report.warnings
    );
    assert!(
        !report.warnings.iter().any(|w| w.contains("`ui`")),
        "{:?}",
        report.warnings
    );

    // Монопространство с Cascadia: egui сам переворачивает всю строку (один прогон),
    // и слой, переставив слова, делает порядок неверным.
    let mono_chars = |text: &str| -> String {
        let mut glyphs: Vec<(char, f32)> = Vec::new();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let galley = ui.painter().layout_no_wrap(
                text.to_owned(),
                FontId::monospace(20.0),
                egui::Color32::WHITE,
            );
            glyphs = galley.rows[0]
                .row
                .glyphs
                .iter()
                .filter(|g| g.advance_width > 0.0)
                .map(|g| (g.chr, g.pos.x))
                .collect();
        });
        out.textures_delta.clear();
        glyphs.sort_by(|a, b| a.1.total_cmp(&b.1));
        glyphs.into_iter().map(|g| g.0).collect()
    };
    let he = "שלום עולם";
    let expected: String = he.chars().rev().collect();
    let _ = mono_chars(he);
    assert_eq!(mono_chars(he), expected, "egui без слоя: один RTL-прогон");
    assert_ne!(
        mono_chars(&visual(he)),
        expected,
        "слой в такой грани ошибается"
    );
}
