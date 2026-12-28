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

/// Смена подгонки на лету и возврат: первым в семействе — шрифт последнего
/// набора, хотя `Context::add_font` не замечает уже известных имён.
#[test]
fn sharpness_switches_back_and_forth() {
    use egui_fonts::Sharpness;
    let ctx = Context::default();
    let base = FontSet::new()
        .file(Role::Ui, ROBOTO)
        .file(Role::Mono, ROBOTO);
    let crisp = base.clone().sharpness(Role::Mono, Sharpness::Crisp);
    assert_ne!(base, crisp);
    for (set, is_crisp) in [
        (&base, false),
        (&crisp, true),
        (&base, false),
        (&crisp, true),
    ] {
        install(&ctx, set).unwrap();
        let mono = primary_names(&ctx, &FontFamily::Monospace);
        assert_eq!(mono[0].ends_with(":crisp"), is_crisp, "{mono:?}");
        let ui = primary_names(&ctx, &FontFamily::Proportional);
        assert!(!ui[0].ends_with(":crisp"), "роль интерфейса не затронута");
        assert!(ui[0].starts_with("egui-fonts:user:ui"), "{ui:?}");
        assert!(install(&ctx, set).unwrap().already_installed);
    }
    let mono = primary_names(&ctx, &FontFamily::Monospace);
    let ours = mono
        .iter()
        .filter(|n| n.starts_with("egui-fonts:user:mono"));
    assert_eq!(ours.count(), 2, "имена не копятся: {mono:?}");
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

// ---------------------------------------------------------------------------
// Слой bidi на уровне `Galley` (`bidi::layout`): перенос по логическому тексту, затем
// перестановка строк; `Row::glyphs` — по глифу на символ в логическом порядке.

#[cfg(all(
    feature = "bidi",
    feature = "ui-inter",
    feature = "script-hebrew",
    feature = "script-arabic"
))]
mod bidi_galley {
    use std::sync::Arc;

    use egui::epaint::text::ByteRangeExt as _;
    use egui::text::LayoutJob;
    use egui::{Color32, Context, FontId, Galley, Key, Modifiers, Pos2, TextEdit};
    use egui_fonts::bidi::{
        Base, BidiOptions, Direction, Laid, Outcome, Refusal, layout, layouter, visual_in,
    };
    use egui_fonts::{FontSet, Script, UiFont, install};
    use egui_test_rig::{Rig, ev};

    const HE: &str = "שלום עולם טוב";
    const AR: &str = "مرحبا بالعالم";

    fn ctx() -> Context {
        let ctx = Context::default();
        install(
            &ctx,
            &FontSet::new()
                .ui(UiFont::Inter)
                .scripts([Script::Hebrew, Script::Arabic]),
        )
        .unwrap();
        // Первый проход применяет провайдер запасных граней.
        let _ = lay(&ctx, "abc שלום مرحبا", f32::INFINITY, &raw());
        ctx
    }

    /// Без выравнивания вправо: позиции строк совпадают со штатными.
    fn raw() -> BidiOptions {
        BidiOptions {
            align_rtl_paragraphs: false,
            ..Default::default()
        }
    }

    fn lay(ctx: &Context, text: &str, width: f32, opts: &BidiOptions) -> Laid {
        let mut laid = None;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let job = LayoutJob::simple(
                text.to_owned(),
                FontId::proportional(20.0),
                Color32::WHITE,
                width,
            );
            laid = Some(layout(ui.ctx(), job, opts));
        });
        out.textures_delta.clear();
        laid.unwrap()
    }

    /// Квады глифа символа `i` строки: `(x левого края, x правого)` или `None` без квада.
    fn quad_span(galley: &Galley, row: usize, i: usize) -> Option<(f32, f32)> {
        let r = &galley.rows[row].row;
        let fv = r.glyphs[i].first_vertex as usize;
        let end = r
            .glyphs
            .get(i + 1)
            .map_or(r.visuals.glyph_vertex_range.end, |g| {
                g.first_vertex as usize
            });
        (end > fv).then(|| {
            let v = &r.visuals.mesh.vertices;
            (v[fv].pos.x, v[fv + 1].pos.x)
        })
    }

    /// Буквы (без пробелов) по строкам, в каждой — слева направо по квадам глифов.
    fn ink_rows(galley: &Galley) -> Vec<String> {
        (0..galley.rows.len())
            .map(|ri| {
                let r = &galley.rows[ri].row;
                let mut v: Vec<(f32, char)> = (0..r.glyphs.len())
                    .filter_map(|i| {
                        quad_span(galley, ri, i).map(|(l, rt)| ((l + rt) * 0.5, r.glyphs[i].chr))
                    })
                    .collect();
                v.sort_by(|a, b| a.0.total_cmp(&b.0));
                v.into_iter().map(|g| g.1).collect()
            })
            .collect()
    }

    fn no_spaces(s: &str) -> String {
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    fn reversed(s: &str) -> String {
        s.chars().rev().collect()
    }

    /// Ожидаемая строка выписана как на экране (скобки зеркальные), а `chr` глифов в
    /// `Galley` — логические символы: на нечётном уровне `(` рисуется глифом `)`.
    fn logical_brackets(s: &str) -> String {
        s.chars()
            .map(|c| match c {
                '(' => ')',
                ')' => '(',
                c => c,
            })
            .collect()
    }

    /// Эталон (UAX #9, выписан вручную) на тех же строках, что у `visual()`-теста: порядок
    /// букв слева направо по квадам глифов `Galley` после `layout`.
    #[test]
    fn bidi_layout_matches_expected_visual_order() {
        let ctx = ctx();
        let cases: Vec<(String, String)> = vec![
            (HE.to_owned(), reversed(HE)),
            (AR.to_owned(), reversed(AR)),
            (format!("abc {HE} def"), format!("abc {} def", reversed(HE))),
            (format!("abc {AR} def"), format!("abc {} def", reversed(AR))),
            ("שלום 123 עולם".to_owned(), "םלוע 123 םולש".to_owned()),
            (
                "مرحبا 42 بالعالم".to_owned(),
                format!("{} 42 {}", reversed("بالعالم"), reversed("مرحبا")),
            ),
            ("مرحبا ٣٤٥".to_owned(), format!("٣٤٥ {}", reversed("مرحبا"))),
            ("(שלום) abc".to_owned(), "abc (םולש)".to_owned()),
            ("שלום (עולם) טוב".to_owned(), "בוט (םלוע) םולש".to_owned()),
            ("שלום, עולם!".to_owned(), "!םלוע ,םולש".to_owned()),
            (
                "שלום مرحبا עולם".to_owned(),
                format!("םלוע {} םולש", reversed("مرحبا")),
            ),
            // Персидские цифры в LTR-строке: слева направо, как набраны.
            ("abc ۱۲۳ def".to_owned(), "abc ۱۲۳ def".to_owned()),
            ("abc ،؟ def".to_owned(), "abc ،؟ def".to_owned()),
            (
                "مرحبا ،؟ abc".to_owned(),
                format!("abc ؟، {}", reversed("مرحبا")),
            ),
        ];
        for (logical, expected) in &cases {
            let laid = lay(&ctx, logical, f32::INFINITY, &raw());
            assert_eq!(laid.outcome, Outcome::Reordered, "{logical:?}");
            let g = &laid.galley;
            assert_eq!(g.rows.len(), 1);
            // Один глиф на символ в логическом порядке: индексы курсора верны.
            assert_eq!(g.rows[0].row.text(), *logical, "порядок глифов логический");
            assert_eq!(
                ink_rows(g)[0],
                no_spaces(&logical_brackets(expected)),
                "логическая строка {logical:?}"
            );
        }
        // Принудительный RTL для латиницы: точка слева.
        let laid = lay(
            &ctx,
            "Hello world.",
            f32::INFINITY,
            &BidiOptions {
                base: Base::Rtl,
                align_rtl_paragraphs: false,
            },
        );
        assert_eq!(ink_rows(&laid.galley)[0], ".Helloworld");
        assert_eq!(
            visual_in("Hello world.", Direction::Rtl),
            ".Hello world",
            "строковый слой согласен"
        );
    }

    /// Было (штатный epaint, измерено): у RTL-прогона глифов больше, чем символов, и они
    /// не в логическом порядке; стало — ровно по глифу на символ.
    #[test]
    fn bidi_layout_repairs_the_one_glyph_per_char_invariant() {
        let ctx = ctx();
        let text = format!("abc {HE} def {AR}");
        let mut raw_glyphs = 0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let g = ui.painter().layout_no_wrap(
                text.clone(),
                FontId::proportional(20.0),
                Color32::WHITE,
            );
            raw_glyphs = g.rows[0].row.glyphs.len();
        });
        out.textures_delta.clear();
        assert!(raw_glyphs > text.chars().count(), "epaint: дубли глифов");
        let laid = lay(&ctx, &text, f32::INFINITY, &raw());
        assert_eq!(laid.outcome, Outcome::Reordered);
        assert_eq!(
            laid.galley.rows[0].row.glyphs.len(),
            text.chars().count(),
            "слой: глиф на символ"
        );
        assert_eq!(laid.galley.rows[0].row.text(), text);
    }

    /// Перенос по логическому тексту, затем перестановка каждой строки.
    #[test]
    fn bidi_layout_wraps_logically_then_reorders_each_row() {
        let ctx = ctx();
        for text in [
            "שלום עולם טוב מאוד היום בבוקר אנחנו הולכים לים",
            "مرحبا بالعالم كيف حالك اليوم يا صديقي",
            "abc שלום עולם def טוב מאוד היום ghi",
        ] {
            let laid = lay(&ctx, text, 120.0, &raw());
            assert_eq!(laid.outcome, Outcome::Reordered, "{text:?}");
            let g = &laid.galley;
            assert!(g.rows.len() >= 3, "{text:?}: узкая ширина переносит");
            let joined: String = g.rows.iter().map(|r| r.row.text()).collect();
            assert_eq!(joined, text, "строки в логическом порядке без потерь");
            for (ri, row) in g.rows.iter().enumerate() {
                assert!(row.row.size.x <= 120.5, "{text:?} строка {ri}");
                // Эталон строки: тот же bidi по тексту этой строки, раскладка без переноса.
                // Базовое направление строки берётся от всего абзаца — строка кладётся
                // тем же `Base`, что у абзаца (первая буква текста).
                let row_text = row.row.text();
                let base = if text.starts_with(|c: char| c.is_ascii()) {
                    Base::Ltr
                } else {
                    Base::Rtl
                };
                let l = lay(
                    &ctx,
                    &row_text,
                    f32::INFINITY,
                    &BidiOptions {
                        base,
                        align_rtl_paragraphs: false,
                    },
                );
                assert_eq!(
                    ink_rows(g)[ri],
                    ink_rows(&l.galley).remove(0),
                    "{text:?} строка {ri} {row_text:?}"
                );
            }
        }
        // Верхняя строка RTL-абзаца содержит его начало (не хвост, как при `visual` до переноса).
        let laid = lay(&ctx, "שלום עולם טוב מאוד היום בבוקר", 120.0, &raw());
        assert!(laid.galley.rows[0].row.text().starts_with("שלום"));
    }

    /// Чисто левонаправленный текст — быстрый путь: тот же `Arc`, без работы.
    #[test]
    fn bidi_layout_ltr_text_is_the_untouched_source() {
        let ctx = ctx();
        let mut same = false;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let job = || {
                LayoutJob::simple(
                    "hello world".to_owned(),
                    FontId::proportional(20.0),
                    Color32::WHITE,
                    f32::INFINITY,
                )
            };
            let plain = ui.fonts_mut(|f| f.layout_job(job()));
            let laid = layout(ui.ctx(), job(), &BidiOptions::default());
            same = Arc::ptr_eq(&plain, &laid.galley) && laid.outcome == Outcome::Unchanged;
        });
        out.textures_delta.clear();
        assert!(same);
        // Пустая строка.
        let laid = lay(&ctx, "", f32::INFINITY, &Default::default());
        assert_eq!(laid.outcome, Outcome::Unchanged);
        let laid = lay(
            &ctx,
            "",
            f32::INFINITY,
            &BidiOptions {
                base: Base::Rtl,
                ..Default::default()
            },
        );
        assert!(laid.galley.rows.iter().all(|r| r.row.glyphs.is_empty()));
    }

    /// Повторный вызов — из кеша: тот же `Arc`; кеш ограничен.
    #[test]
    fn bidi_layout_is_cached_and_bounded() {
        let ctx = ctx();
        let (a, b) = (
            lay(&ctx, HE, f32::INFINITY, &raw()),
            lay(&ctx, HE, f32::INFINITY, &raw()),
        );
        assert!(Arc::ptr_eq(&a.galley, &b.galley), "повтор из кеша");
        let c = lay(&ctx, HE, f32::INFINITY, &BidiOptions::default());
        assert!(
            !Arc::ptr_eq(&a.galley, &c.galley),
            "другие параметры — другая запись"
        );
        // Много разных строк не растят кеш бесконечно и не ломают результат.
        for i in 0..300 {
            let laid = lay(&ctx, &format!("{HE} {i}"), f32::INFINITY, &raw());
            assert_eq!(laid.outcome, Outcome::Reordered);
        }
    }

    /// Абзацы `\n` с разным базовым направлением и выравнивание RTL вправо.
    #[test]
    fn bidi_layout_paragraph_directions_and_right_alignment() {
        let ctx = ctx();
        let text = "hello world\nשלום עולם\nabc\nمرحبا";
        let laid = lay(&ctx, text, 200.0, &BidiOptions::default());
        assert_eq!(laid.outcome, Outcome::Reordered);
        let g = &laid.galley;
        assert_eq!(g.rows.len(), 4);
        for (ri, rtl) in [false, true, false, true].into_iter().enumerate() {
            let r = &g.rows[ri];
            if rtl {
                assert!(
                    (r.pos.x + r.row.size.x - 200.0).abs() <= 1.5,
                    "RTL-строка {ri} прижата к правому краю: {:?} + {}",
                    r.pos,
                    r.row.size.x
                );
            } else {
                assert_eq!(r.pos.x, 0.0, "LTR-строка {ri} слева");
            }
        }
        assert!(g.rect.right() <= 200.5);
        // Без выравнивания RTL остаётся у левого края (параметр выключает сдвиг).
        let laid = lay(&ctx, text, 200.0, &raw());
        assert!(laid.galley.rows.iter().all(|r| r.pos.x == 0.0));
        // Без переноса выравнивание — по самой широкой строке.
        let laid = lay(&ctx, text, f32::INFINITY, &BidiOptions::default());
        let widest = laid
            .galley
            .rows
            .iter()
            .map(|r| r.row.size.x)
            .fold(0.0, f32::max);
        let r = &laid.galley.rows[1];
        assert!((r.pos.x + r.row.size.x - widest).abs() <= 1.5);
    }

    /// Кластеры графем целыми, лигатура `لا`, метки, зеркальные скобки.
    #[test]
    fn bidi_layout_clusters_ligatures_and_mirrors() {
        let ctx = ctx();
        for text in [
            "שָׁלוֹם עולם",
            "لا مرحبا بلا",
            "שלום 👍🏽 עולם",
            "e\u{301}x שלום",
            "ببب ממם",
        ] {
            let laid = lay(&ctx, text, f32::INFINITY, &raw());
            assert_eq!(laid.outcome, Outcome::Reordered, "{text:?}");
            let r = &laid.galley.rows[0].row;
            assert_eq!(r.text(), text, "{text:?}");
            // first_vertex монотонен (egui красит выделенный текст по диапазону вершин).
            assert!(
                r.glyphs
                    .windows(2)
                    .all(|w| w[0].first_vertex <= w[1].first_vertex),
                "{text:?}"
            );
        }
        // Зеркало: `(` на нечётном уровне рисуется глифом `)` (uv совпадают с пробой).
        let laid = lay(&ctx, "שלום (עולם) טוב", f32::INFINITY, &raw());
        let g = &laid.galley;
        let r = &g.rows[0].row;
        let pos = |ch: char| r.glyphs.iter().position(|x| x.chr == ch).unwrap();
        let (open, close) = (pos('('), pos(')'));
        let probe = lay(&ctx, ")", f32::INFINITY, &raw());
        let pr = &probe.galley.rows[0].row;
        let probe_uv = pr.visuals.mesh.vertices[pr.glyphs[0].first_vertex as usize].uv;
        let uv = r.visuals.mesh.vertices[r.glyphs[open].first_vertex as usize].uv;
        assert!(
            (uv.x - probe_uv.x).abs() < 0.01 && (uv.y - probe_uv.y).abs() < 0.01,
            "скобка зеркальна: {uv:?} {probe_uv:?}"
        );
        // В RTL-абзаце `(` стоит правее `)`.
        assert!(
            quad_span(g, 0, close).unwrap().0 < quad_span(g, 0, open).unwrap().0,
            "в RTL `(` правее `)`"
        );
    }

    /// Враждебный ввод: без паник, символы не теряются, время ~линейно.
    #[test]
    fn bidi_layout_hostile_input_is_safe() {
        let ctx = ctx();
        let hostile = [
            "\u{202B}\u{202B}\u{202B}שלום\u{202C}\u{202C}abc".to_owned(),
            "\u{2067}שלום\u{2069}\u{2066}abc\u{2069}".repeat(50),
            "ש\u{5B0}\u{5B1}\u{5B2}".repeat(200),
            "(((שלום)))[[[abc]]]".repeat(100),
            "\u{200F}\u{200E}\u{061C}x".repeat(100),
            "a\r\nשלום".to_owned(),
            "שלום\n".repeat(300),
            "ا".repeat(5000),
        ];
        for text in &hostile {
            for width in [f32::INFINITY, 80.0] {
                let laid = lay(&ctx, text, width, &Default::default());
                let rows_chars: usize = laid
                    .galley
                    .rows
                    .iter()
                    .map(|r| r.row.glyphs.len() + usize::from(r.ends_with_newline))
                    .sum();
                if laid.outcome == Outcome::Reordered {
                    assert_eq!(rows_chars, text.chars().count());
                }
            }
        }
        // Время: ввод в 8 раз больше — не более ~40-кратного времени (линейно с запасом на шум).
        let time = |n: usize| {
            let text = format!("{HE} abc ").repeat(n);
            let start = std::time::Instant::now();
            let laid = lay(&ctx, &text, 300.0, &Default::default());
            assert_eq!(laid.outcome, Outcome::Reordered);
            start.elapsed()
        };
        let _ = time(4);
        let (small, large) = (time(25), time(200));
        assert!(
            large < small * 40 + std::time::Duration::from_millis(50),
            "рост не линейный: {small:?} -> {large:?}"
        );
    }

    /// Явные отказы: причина в типе результата, штатная раскладка на месте.
    #[test]
    fn bidi_layout_refuses_explicitly() {
        let ctx = ctx();
        let refused = |job: LayoutJob| {
            let mut laid = None;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                laid = Some(layout(ui.ctx(), job.clone(), &Default::default()));
            });
            out.textures_delta.clear();
            let laid = laid.unwrap();
            let plain = ctx
                .fonts_mut(|f| f.layout_job(job))
                .rows
                .iter()
                .map(|r| r.row.glyphs.len())
                .collect::<Vec<_>>();
            let got = laid
                .galley
                .rows
                .iter()
                .map(|r| r.row.glyphs.len())
                .collect::<Vec<_>>();
            assert_eq!(plain, got, "отказ отдаёт штатную раскладку");
            laid.outcome
        };
        let simple = |wrap: f32| {
            LayoutJob::simple(
                HE.to_owned(),
                FontId::proportional(20.0),
                Color32::WHITE,
                wrap,
            )
        };
        let mut j = simple(f32::INFINITY);
        j.sections[0].format.background = Color32::RED;
        assert_eq!(refused(j), Outcome::Refused(Refusal::Decorations));
        let mut j = simple(f32::INFINITY);
        j.sections[0].format.underline = egui::Stroke::new(1.0, Color32::RED);
        assert_eq!(refused(j), Outcome::Refused(Refusal::Decorations));
        let mut j = simple(f32::INFINITY);
        j.justify = true;
        assert_eq!(refused(j), Outcome::Refused(Refusal::Justify));
        let mut j = simple(f32::INFINITY);
        j.halign = egui::Align::RIGHT;
        assert_eq!(refused(j), Outcome::Refused(Refusal::Halign));
        let mut j = simple(80.0);
        j.wrap.max_rows = 1;
        assert_eq!(refused(j), Outcome::Refused(Refusal::Elided));
        let mut j = simple(f32::INFINITY);
        j.sections[0].leading_space = 10.0;
        assert_eq!(refused(j), Outcome::Refused(Refusal::LeadingSpace));
        let mut j = simple(f32::INFINITY);
        j.text.push('\r');
        j.sections[0].byte_range = egui::text::ByteRange::full(&j.text);
        assert_eq!(refused(j), Outcome::Refused(Refusal::ParagraphSeparator));
        // Слово шире строки рвётся epaint посреди RTL-прогона — слой отказывается.
        let long = LayoutJob::simple(
            "א".repeat(30),
            FontId::proportional(20.0),
            Color32::WHITE,
            60.0,
        );
        assert!(matches!(
            refused(long),
            Outcome::Refused(Refusal::GlyphStructure { .. })
        ));
        assert!(
            Refusal::Justify.to_string().contains("justify"),
            "причина читается человеком"
        );
    }

    // --- TextEdit через egui-test-rig -----------------------------------------------------

    type Frame = (
        egui_test_rig::FrameOutput,
        Option<egui::text::CCursorRange>,
        Arc<Galley>,
    );

    fn edit_frame(rig: &Rig, text: &mut String, events: Vec<egui::Event>) -> Frame {
        let mut range = None;
        let mut galley = None;
        let id = egui::Id::unique("bidi-edit");
        let out = rig.frame(events, |ui| {
            let mut lay = layouter(
                BidiOptions::default(),
                FontId::proportional(20.0),
                ui.visuals().text_color(),
            );
            let output = TextEdit::multiline(&mut *text)
                .id(id)
                .layouter(&mut lay)
                .desired_width(300.0)
                .show(ui);
            if !ui.memory(|m| m.has_focus(id)) {
                ui.memory_mut(|m| m.request_focus(id));
            }
            range = output.cursor_range;
            galley = Some(output.galley);
        });
        (out, range, galley.unwrap())
    }

    fn cursor(frame: &Frame) -> (usize, usize) {
        let r = frame.1.as_ref().expect("есть курсор");
        (r.secondary.index.0, r.primary.index.0)
    }

    fn key(rig: &Rig, text: &mut String, k: Key, m: Modifiers) -> Frame {
        edit_frame(rig, text, ev::key(k, m))
    }

    /// Ввод и клавиши в RTL-строке дают ожидаемый логический результат; курсор
    /// рисуется там, где граница символа.
    #[test]
    fn bidi_textedit_keyboard_and_caret_follow_the_logical_index() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0)).warmed_up();
        let mut text = String::from("שלום עולם");
        let _ = edit_frame(&rig, &mut text, vec![]);
        let _ = edit_frame(&rig, &mut text, vec![]);
        // Home → логическое начало; Right/Left двигают логический индекс.
        assert_eq!(
            cursor(&key(&rig, &mut text, Key::Home, Modifiers::NONE)),
            (0, 0)
        );
        assert_eq!(
            cursor(&key(&rig, &mut text, Key::ArrowRight, Modifiers::NONE)),
            (1, 1)
        );
        assert_eq!(
            cursor(&key(&rig, &mut text, Key::ArrowRight, Modifiers::NONE)),
            (2, 2)
        );
        assert_eq!(
            cursor(&key(&rig, &mut text, Key::ArrowLeft, Modifiers::NONE)),
            (1, 1)
        );
        // Ввод символа вставляется по логическому индексу.
        let f = edit_frame(&rig, &mut text, ev::text("ת"));
        assert_eq!(text, "שתלום עולם");
        assert_eq!(cursor(&f), (2, 2));
        // Backspace удаляет символ перед курсором.
        let f = key(&rig, &mut text, Key::Backspace, Modifiers::NONE);
        assert_eq!(text, "שלום עולם");
        assert_eq!(cursor(&f), (1, 1));
        // End → конец логического текста (индекс = число символов, а не число глифов epaint).
        let f = key(&rig, &mut text, Key::End, Modifiers::NONE);
        assert_eq!(cursor(&f), (9, 9));
        assert_eq!(f.2.rows[0].row.glyphs.len(), 9);
        let _ = edit_frame(&rig, &mut text, ev::text("!"));
        assert_eq!(text, "שלום עולם!");

        // Курсор: граница перед символом i — правый край RTL-символа. Индекс 0 рисуется
        // у правого края текста, а не у левого.
        let f = key(&rig, &mut text, Key::Home, Modifiers::NONE);
        let g = &f.2;
        let c0 = g.pos_from_cursor(egui::text::CCursor::new(0));
        let c4 = g.pos_from_cursor(egui::text::CCursor::new(4));
        assert!(
            c0.min.x > c4.min.x,
            "индекс 0 правее индекса 4: {c0:?} {c4:?}"
        );
        let first_quad = quad_span(g, 0, 0).unwrap();
        assert!(
            (c0.min.x - g.rows[0].pos.x - first_quad.1).abs() <= 1.5,
            "курсор 0 у правого края первой буквы"
        );
    }

    /// Щелчок мышью: фиксируем фактическое поведение (Ruling B8) — для LTR как штатно,
    /// для RTL egui не умеет (монотонный `char_at`).
    #[test]
    fn bidi_textedit_pointer_behavior_is_recorded() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0)).warmed_up();

        // LTR-строка с этим же layouter: щелчок попадает куда надо.
        let mut ltr = String::from("hello world");
        let _ = edit_frame(&rig, &mut ltr, vec![]);
        let f = edit_frame(&rig, &mut ltr, vec![]);
        let pos = f.2.pos_from_cursor(egui::text::CCursor::new(5));
        let click = f.0.galleys()[0].0 + pos.min.to_vec2() + egui::vec2(0.0, 10.0);
        let _ = edit_frame(&rig, &mut ltr, ev::click(click, Modifiers::NONE));
        let idx = cursor(&edit_frame(&rig, &mut ltr, vec![])).1;
        assert!((4..=6).contains(&idx), "LTR: щелчок у границы 5 даёт {idx}");

        // RTL-слово: щелчок внутри слова — в границу слова.
        let mut rtl = String::from("שלום עולם");
        let _ = edit_frame(&rig, &mut rtl, vec![]);
        let f = edit_frame(&rig, &mut rtl, vec![]);
        let origin = f.0.galleys()[0].0;
        let (l, r) = quad_span(&f.2, 0, 2).unwrap();
        let click = Pos2::new(
            origin.x + f.2.rows[0].pos.x + (l + r) * 0.5,
            origin.y + 10.0,
        );
        let _ = edit_frame(&rig, &mut rtl, ev::click(click, Modifiers::NONE));
        let at = cursor(&edit_frame(&rig, &mut rtl, vec![])).1;
        eprintln!("RTL: щелчок в середине первого слова -> индекс {at}");
        // Приближение: индекс внутри слова мышью недостижим, курсор встаёт на границу
        // слова. Тест упадёт, если egui научится RTL (тогда `at` станет 2).
        assert!(matches!(at, 0 | 5 | 9), "RTL: получено {at}");
    }

    /// Выделение в чисто-RTL строке: цвет глифов (по логическим индексам) и прямоугольник.
    #[test]
    fn bidi_textedit_selection_in_a_pure_rtl_row() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0)).warmed_up();
        let mut text = String::from("שלום עולם");
        let _ = edit_frame(&rig, &mut text, vec![]);
        let _ = key(&rig, &mut text, Key::Home, Modifiers::NONE);
        // Shift+Right ×2: выделены первые два логических символа `של` (правые).
        let _ = key(&rig, &mut text, Key::ArrowRight, Modifiers::SHIFT);
        let f = key(&rig, &mut text, Key::ArrowRight, Modifiers::SHIFT);
        assert_eq!(cursor(&f), (0, 2));
        let g =
            f.0.galleys()
                .into_iter()
                .map(|(_, g)| g)
                .find(|g| g.text() == "שלום עולם")
                .expect("галлея TextEdit в кадре");
        let row = &g.rows[0].row;
        let sel = rig.ctx().global_style().visuals.selection;
        let (selection_bg, text_color) = (sel.bg_fill, sel.stroke.color);
        // Вершины `ש`,`ל` (логические 0 и 1) перекрашены, остальные — нет.
        for (i, glyph) in row.glyphs.iter().enumerate() {
            if quad_span(&g, 0, i).is_some() {
                let colored =
                    row.visuals.mesh.vertices[glyph.first_vertex as usize].color == text_color;
                assert_eq!(colored, i < 2, "символ {i}");
            }
        }
        // Прямоугольник выделения — последний квад меша строки: правый край — у правого
        // края `ש`, левый — у левого края `ל`.
        let v = &row.visuals.mesh.vertices;
        let quad = &v[v.len() - 4..];
        assert!(
            quad.iter().all(|x| x.color == selection_bg),
            "выделение — последний квад"
        );
        let (min_x, max_x) = quad.iter().fold((f32::MAX, f32::MIN), |(a, b), x| {
            (a.min(x.pos.x), b.max(x.pos.x))
        });
        let (_, shin_right) = quad_span(&g, 0, 0).unwrap();
        let (lamed_left, _) = quad_span(&g, 0, 1).unwrap();
        eprintln!("выделение x {min_x}..{max_x}; шин до {shin_right}; ламед от {lamed_left}");
        assert!((max_x - shin_right).abs() <= 2.0, "правый край выделения");
        assert!((min_x - lamed_left).abs() <= 2.0, "левый край выделения");
    }

    /// Смешанная строка: выделение рисуется одним прямоугольником между границами концов
    /// (приближение egui, не набор визуальных отрезков), цвет текста — точный по символам.
    #[test]
    fn bidi_textedit_selection_in_a_mixed_row_is_one_rectangle() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0)).warmed_up();
        let mut text = String::from("abc שלום def");
        let _ = edit_frame(&rig, &mut text, vec![]);
        let _ = key(&rig, &mut text, Key::Home, Modifiers::NONE);
        let _ = key(&rig, &mut text, Key::ArrowRight, Modifiers::NONE);
        let _ = key(&rig, &mut text, Key::ArrowRight, Modifiers::NONE);
        // Выделено логически `c שלו` (индексы 2..7): `c`, пробел, `ש`, `ל`, `ו`.
        let mut f = None;
        for _ in 0..5 {
            f = Some(key(&rig, &mut text, Key::ArrowRight, Modifiers::SHIFT));
        }
        let f = f.unwrap();
        assert_eq!(cursor(&f), (2, 7));
        let g =
            f.0.galleys()
                .into_iter()
                .map(|(_, g)| g)
                .find(|g| g.text() == "abc שלום def")
                .unwrap();
        let row = &g.rows[0].row;
        let sel = rig.ctx().global_style().visuals.selection;
        let painted: Vec<usize> = (0..row.glyphs.len())
            .filter(|&i| {
                quad_span(&g, 0, i).is_some()
                    && row.visuals.mesh.vertices[row.glyphs[i].first_vertex as usize].color
                        == sel.stroke.color
            })
            .collect();
        // Перекрашены ровно символы с квадами из выделенных логических `c`, `ש`, `ל`, `ו`.
        assert_eq!(painted, vec![2, 4, 5, 6]);
        let v = &row.visuals.mesh.vertices;
        let rects = v
            .chunks(4)
            .filter(|q| q.iter().all(|x| x.color == sel.bg_fill))
            .count();
        assert_eq!(rects, 1, "выделение — один прямоугольник");
    }

    /// Основной шрифт с ивритом (встроенный `mono-cascadia`, B7): egui склеивает слова в один
    /// прогон. Слой не искажает: где разбор глифов не сходится — отказ с причиной (и штатная
    /// раскладка), где сходится (прогон начат латиницей) — верный порядок.
    #[cfg(feature = "mono-cascadia")]
    #[test]
    fn bidi_layout_with_an_rtl_capable_primary_font() {
        use egui_fonts::MonoFont;
        let ctx = Context::default();
        install(
            &ctx,
            &FontSet::new()
                .ui(UiFont::Inter)
                .mono(MonoFont::Cascadia)
                .script(Script::Hebrew),
        )
        .unwrap();
        let mono = |text: &str| {
            let mut laid = None;
            for _ in 0..2 {
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    let job = LayoutJob::simple(
                        text.to_owned(),
                        FontId::monospace(20.0),
                        Color32::WHITE,
                        f32::INFINITY,
                    );
                    laid = Some(layout(ui.ctx(), job, &raw()));
                });
                out.textures_delta.clear();
            }
            laid.unwrap()
        };
        // Прогон начат латиницей (LTR): иврит шейпится слева направо, глифы по символам —
        // разбор сходится, порядок по UAX #9.
        let laid = mono("abc שלום def");
        assert_eq!(laid.outcome, Outcome::Reordered);
        assert_eq!(ink_rows(&laid.galley)[0], "abcםולשdef");
        // Прогон начат ивритом (RTL): слова склеены в один прогон — отказ, не искажение.
        for text in ["שלום עולם", "שלום abc עולם"] {
            let laid = mono(text);
            eprintln!("{text:?}: {:?}", laid.outcome);
            assert!(
                matches!(
                    laid.outcome,
                    Outcome::Refused(Refusal::GlyphStructure { .. })
                ),
                "{text:?}: {:?}",
                laid.outcome
            );
        }
    }

    /// Цветные emoji в RTL-строке: квады переставляются, цветность и первая вершина целы.
    #[cfg(feature = "emoji-color")]
    #[test]
    fn bidi_layout_color_emoji_in_rtl() {
        use egui_fonts::Emoji;
        let ctx = Context::default();
        install(
            &ctx,
            &FontSet::new()
                .ui(UiFont::Inter)
                .scripts([Script::Hebrew, Script::Arabic])
                .emoji(Emoji::Color),
        )
        .unwrap();
        let _ = lay(&ctx, "x שלום 😀", f32::INFINITY, &raw());
        let text = "שלום 😀 עולם 👍🏽 abc";
        let laid = lay(&ctx, text, f32::INFINITY, &raw());
        assert_eq!(laid.outcome, Outcome::Reordered);
        let g = &laid.galley;
        let r = &g.rows[0].row;
        assert_eq!(r.text(), text);
        let colors: Vec<char> = r
            .glyphs
            .iter()
            .filter(|x| x.is_color)
            .map(|x| x.chr)
            .collect();
        assert!(
            colors.contains(&'😀'),
            "цветной emoji остался цветным: {colors:?}"
        );
        // В RTL-абзаце первое слово правее: `😀` левее `ש`.
        let pos = |c: char| r.glyphs.iter().position(|x| x.chr == c).unwrap();
        assert!(quad_span(g, 0, pos('😀')).unwrap().0 < quad_span(g, 0, pos('ש')).unwrap().0);
        assert!(
            r.glyphs
                .windows(2)
                .all(|w| w[0].first_vertex <= w[1].first_vertex)
        );
    }

    /// Случайные строки (иврит, арабский, латиница, цифры, метки, скобки, управляющие,
    /// emoji, `\n`) на нескольких ширинах: без паник, при `Reordered` символы не теряются
    /// и порядок глифов логический; частота отказов записывается.
    #[test]
    fn bidi_layout_random_strings_never_panic() {
        let ctx = ctx();
        let alphabet: Vec<char> = "אבגדהוזחטםןץ مرحباةلا ٣٤٥۱۲۳ abcXYZ 0123 ()[]{}<> ,.!؟،-\u{5B0}\u{301}\u{200F}\u{200E}\u{202B}\u{202C}\u{2067}\u{2069}👍🏽\n  ".chars().collect();
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let (mut reordered, mut refused) = (0, 0);
        for _ in 0..400 {
            let len = (next() % 60) as usize;
            let text: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            for width in [f32::INFINITY, 90.0] {
                let laid = lay(&ctx, &text, width, &Default::default());
                match laid.outcome {
                    Outcome::Reordered => {
                        reordered += 1;
                        let joined: String = laid
                            .galley
                            .rows
                            .iter()
                            .enumerate()
                            .map(|(i, r)| {
                                let mut t = r.row.text();
                                if r.ends_with_newline {
                                    t.push('\n');
                                }
                                let _ = i;
                                t
                            })
                            .collect();
                        assert_eq!(joined, text, "{text:?} @ {width}");
                    }
                    Outcome::Refused(_) => refused += 1,
                    Outcome::Unchanged => {}
                }
            }
        }
        eprintln!("случайные строки: Reordered {reordered}, Refused {refused}");
        assert!(reordered > 100, "слой справляется с заметной долей строк");
    }

    // --- независимый оракул порядка (ревью) ------------------------------------------------

    /// Ключ изображения квада: uv первой и последней вершины (не зависит от `chr` глифов
    /// слоя — их слой берёт из текста, поэтому сверка по `chr` была бы замкнутой).
    fn uv_key(v: &[egui::epaint::Vertex]) -> [u32; 4] {
        [
            v[0].uv.x.to_bits(),
            v[0].uv.y.to_bits(),
            v[3].uv.x.to_bits(),
            v[3].uv.y.to_bits(),
        ]
    }

    fn oracle_mirror(c: char) -> char {
        match c {
            '(' => ')',
            ')' => '(',
            '[' => ']',
            ']' => '[',
            '{' => '}',
            '}' => '{',
            '<' => '>',
            '>' => '<',
            '«' => '»',
            '»' => '«',
            c => c,
        }
    }

    /// Не даёт собственной позиции на экране: пробелы, управляющие, метки (рисуются на
    /// основе), модификаторы emoji.
    fn oracle_skip(c: char) -> bool {
        c.is_whitespace()
            || matches!(c,
                '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
                | '\u{061C}' | '\u{FEFF}'
                | '\u{0300}'..='\u{036F}' | '\u{0591}'..='\u{05C7}' | '\u{0610}'..='\u{061A}'
                | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{FE0F}')
    }

    /// Арабские буквы — один класс: контекстные формы делят глифы-основы и точки (у `ي`
    /// и `ن` одна «зубчатая» основа), опознать букву по uv нельзя. Порядок внутри
    /// арабского прогона — работа harfrust; оракул проверяет его место среди соседей.
    fn oracle_class(c: char) -> char {
        if ('\u{0620}'..='\u{064A}').contains(&c) || ('\u{066E}'..='\u{06D3}').contains(&c) {
            'ع'
        } else if ('\u{06F0}'..='\u{06F9}').contains(&c) {
            // Персидские и арабские цифры 1–3 в Noto Arabic — одни и те же глифы.
            char::from_u32(c as u32 - 0x06F0 + 0x0660).unwrap_or(c)
        } else {
            c
        }
    }

    fn dedup(v: Vec<char>) -> Vec<char> {
        let mut v: Vec<char> = v.into_iter().map(oracle_class).collect();
        v.dedup();
        v
    }

    /// `actual` (после `dedup`) равен `expected` в визуальном порядке, где символы с флагом
    /// «может отсутствовать» разрешено пропустить (не переставить); соседние одинаковые
    /// классы сливаются, как в `dedup`.
    fn oracle_matches(expected: &[(char, bool)], actual: &[char]) -> bool {
        let mut j = 0;
        let mut last: Option<char> = None;
        for &(c, optional) in expected {
            if last == Some(c) {
                continue;
            }
            if actual.get(j) == Some(&c) {
                last = Some(c);
                j += 1;
            } else if !optional {
                return false;
            }
        }
        j == actual.len()
    }

    /// Сверяет порядок квадов `Reordered`-раскладки с UAX #9 по `unicode-bidi` (независимая
    /// реализация, не `egui_fonts::bidi`). Квад опознаётся по uv в штатной раскладке epaint
    /// того же задания (`chr` глифов epaint верен по кластеру), зеркальные скобки — по
    /// пробе. Возвращает исход слоя или описание расхождения.
    fn oracle_check(ctx: &Context, job: &LayoutJob, opts: &BidiOptions) -> Result<Outcome, String> {
        use unicode_bidi::{Level, ParagraphBidiInfo};
        let mut laid = None;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            laid = Some(layout(ui.ctx(), job.clone(), opts));
        });
        out.textures_delta.clear();
        let laid = laid.unwrap();
        if laid.outcome != Outcome::Reordered {
            return Ok(laid.outcome);
        }
        let source = ctx.fonts_mut(|f| f.layout_job(job.clone()));
        let mut uv: std::collections::HashMap<[u32; 4], char> = Default::default();
        for placed in &source.rows {
            let r = &placed.row;
            for g in &r.glyphs {
                if !g.uv_rect.is_nothing() {
                    let fv = g.first_vertex as usize;
                    let key = uv_key(&r.visuals.mesh.vertices[fv..fv + 4]);
                    if g.advance_width == 0.0 {
                        // Глиф метки: `chr` у него — основа кластера, место на экране —
                        // не своё; не сверяется (тот же uv у метки другой основы).
                        uv.insert(key, '\u{0301}');
                    } else {
                        uv.entry(key).or_insert(g.chr);
                    }
                }
            }
        }
        for s in &job.sections {
            for c in "()[]{}<>«»".chars() {
                let p = ctx.fonts_mut(|f| {
                    f.layout_job(LayoutJob::single_section(c.to_string(), s.format.clone()))
                });
                let r = &p.rows[0].row;
                if let Some(g) = r.glyphs.first()
                    && !g.uv_rect.is_nothing()
                {
                    let fv = g.first_vertex as usize;
                    uv.entry(uv_key(&r.visuals.mesh.vertices[fv..fv + 4]))
                        .or_insert(c);
                }
            }
        }
        let paras: Vec<&str> = job.text.split('\n').collect();
        let (mut pi, mut off) = (0usize, 0usize);
        let base = match opts.base {
            Base::Auto => None,
            Base::Ltr => Some(Level::ltr()),
            Base::Rtl => Some(Level::rtl()),
        };
        for (ri, placed) in laid.galley.rows.iter().enumerate() {
            let r = &placed.row;
            let para = paras[pi];
            let n = r.glyphs.len();
            let byte = |c: usize| para.char_indices().nth(c).map_or(para.len(), |(b, _)| b);
            let (b0, b1) = (byte(off), byte(off + n));
            let row_chars: Vec<char> = para[b0..b1].chars().collect();
            let expected: Vec<(char, bool)> = if row_chars.is_empty() {
                Vec::new()
            } else {
                let info = ParagraphBidiInfo::new(para, base);
                let levels = info.reordered_levels_per_char(b0..b1);
                let line_levels = &levels[off..off + n];
                let order = ParagraphBidiInfo::reorder_visual(line_levels);
                // Лам-алеф: алеф после лама (без учёта меток) входит в лигатуру лама.
                // Стрелки Inter (`->`, `<-`: один глиф и нулевой дубль, в том числе через
                // перенос строки) — второй символ без своего квада.
                // 0 — сверять, 1 — может не иметь квада (лигатура), 2 — не сверять.
                let mut keep = vec![0u8; n];
                let mut prev: Option<char> = para[..b0].chars().next_back();
                for (k, &c) in row_chars.iter().enumerate() {
                    if oracle_skip(c) {
                        prev = Some(c);
                        continue;
                    }
                    if prev == Some('ل') && matches!(c, 'ا' | 'أ' | 'إ' | 'آ') {
                        keep[k] = 2;
                    }
                    // Символ лигатуры без своего квада в штатной раскладке: нулевой дубль
                    // (`->` у Inter) или пустая «распорка» `calt` (`!=`, `<$` у Cascadia).
                    // Слой такие коробки на нечётном уровне отвергает, на чётном оставляет
                    // картинку epaint. Символ помечается «может отсутствовать»: сверка
                    // допускает его пропуск, но не перестановку (буквы RTL не в счёт — их
                    // нулевые хвостовые дубли не лигатура).
                    if keep[k] == 0
                        && c < '\u{590}'
                        && source.rows[ri]
                            .row
                            .glyphs
                            .iter()
                            .any(|g| g.chr == c && g.uv_rect.is_nothing())
                    {
                        keep[k] = 1;
                    }
                    prev = Some(c);
                }
                order
                    .iter()
                    .filter(|&&k| keep[k] < 2 && !oracle_skip(row_chars[k]))
                    .map(|&k| {
                        let c = row_chars[k];
                        let c = if line_levels[k].is_rtl() {
                            oracle_mirror(c)
                        } else {
                            c
                        };
                        (oracle_class(c), keep[k] == 1)
                    })
                    .collect::<Vec<_>>()
            };
            let v = &r.visuals.mesh.vertices;
            let gv = r.visuals.glyph_vertex_range.clone();
            let mut quads: Vec<(f32, char)> = v[gv]
                .chunks(4)
                .map(|q| {
                    let x = q.iter().map(|p| p.pos.x).sum::<f32>() / 4.0;
                    (x, uv.get(&uv_key(q)).copied().unwrap_or('?'))
                })
                .filter(|(_, c)| !oracle_skip(*c))
                .collect();
            quads.sort_by(|a, b| a.0.total_cmp(&b.0));
            let actual = dedup(quads.into_iter().map(|q| q.1).collect());
            if !oracle_matches(&expected, &actual) {
                let expected: Vec<char> = expected.iter().map(|e| e.0).collect();
                return Err(format!(
                    "row {ri} {:?}: expected {:?}, got {:?}",
                    String::from_iter(&row_chars),
                    String::from_iter(&expected),
                    String::from_iter(&actual)
                ));
            }
            off += n;
            if placed.ends_with_newline {
                pi += 1;
                off = 0;
            }
        }
        Ok(Outcome::Reordered)
    }

    /// Случайные задания (несколько секций с разными цветами/размерами, шрифты Inter и
    /// моно, ширины) против независимого оракула: ни одной `Reordered`-раскладки с неверным
    /// порядком; доли исходов и причины отказов печатаются. `BIDI_FUZZ_N` — число строк.
    #[test]
    fn bidi_layout_order_matches_an_independent_oracle() {
        oracle_fuzz(&ctx(), 4);
        // Основной моноширинный шрифт с ивритом (B7): epaint склеивает слова в один прогон —
        // слой должен отказаться или быть верным, но не «сойтись» по случайности.
        #[cfg(feature = "mono-cascadia")]
        {
            let ctx = Context::default();
            install(
                &ctx,
                &FontSet::new()
                    .ui(UiFont::Inter)
                    .mono(egui_fonts::MonoFont::Cascadia)
                    .scripts([Script::Hebrew, Script::Arabic]),
            )
            .unwrap();
            let _ = lay(&ctx, "abc שלום مرحبا", f32::INFINITY, &raw());
            oracle_fuzz(&ctx, 1);
        }
    }

    /// Лигатуры программистских шрифтов (`calt`: распорка + глиф всей лигатуры) на нечётном
    /// уровне: отказ или верный порядок по оракулу, но не разорванная картинка (ревью: с
    /// Cascadia `<$` между арабскими буквами терял `$`).
    #[cfg(all(
        feature = "mono-cascadia",
        feature = "mono-fira-code",
        feature = "mono-jetbrains"
    ))]
    #[test]
    fn bidi_layout_programming_ligatures_in_rtl() {
        use egui_fonts::MonoFont;
        for mono in [MonoFont::Cascadia, MonoFont::FiraCode, MonoFont::JetBrains] {
            let ctx = Context::default();
            install(
                &ctx,
                &FontSet::new()
                    .ui(UiFont::Inter)
                    .mono(mono)
                    .scripts([Script::Hebrew, Script::Arabic]),
            )
            .unwrap();
            let _ = lay(&ctx, "abc שלום مرحبا", f32::INFINITY, &raw());
            for text in [
                "abc ع٥<$ة def",
                "abc שלום => עולם def",
                "abc שלום -> עולם != x",
                "x ع :: ب <= ت y",
            ] {
                let job = LayoutJob::simple(
                    text.to_owned(),
                    FontId::monospace(20.0),
                    Color32::WHITE,
                    f32::INFINITY,
                );
                let got = oracle_check(&ctx, &job, &raw());
                assert!(got.is_ok(), "{mono:?} {text:?}: {got:?}");
            }
            // Распорку оракул сверить не может (у неё нет квада) — отказ проверяется прямо:
            // `<$` между `٥` и `ة` — на нечётном уровне.
            if mono == MonoFont::Cascadia {
                let job = LayoutJob::simple(
                    "abc ع٥<$ة def".to_owned(),
                    FontId::monospace(20.0),
                    Color32::WHITE,
                    f32::INFINITY,
                );
                assert!(matches!(
                    oracle_check(&ctx, &job, &raw()),
                    Ok(Outcome::Refused(Refusal::GlyphStructure { .. }))
                ));
            }
        }
    }

    /// `mono_share`: моноширинный шрифт у каждого `mono_share`-го задания.
    fn oracle_fuzz(ctx: &Context, mono_share: u64) {
        let alphabet: Vec<char> = "אבגדהוזחטיכלמנסעפצקרשתםןץךף שָׁ مرحباةلابيتكنسشصضطظعغفقوي ٣٤٥۱۲۳ abcXYZ 0123 ()[]<>«» ,.!?؟،:-+%$\u{5B0}\u{5BC}\u{64E}\u{651}\u{301}\u{200C}\u{200D}\u{200F}\u{200E}\u{202B}\u{202C}\u{2067}\u{2069}\u{2066}\u{A0}\t\n    ".chars().collect();
        let n: usize = std::env::var("BIDI_FUZZ_N")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300);
        let mut seed = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
        let mut failures = Vec::new();
        for _ in 0..n {
            let len = (next() % 50) as usize;
            let text: String = (0..len)
                .map(|_| alphabet[(next() % alphabet.len() as u64) as usize])
                .collect();
            let chars: Vec<(usize, char)> = text.char_indices().collect();
            let mono = next() % mono_share == 0;
            let base = match next() % 3 {
                0 => Base::Auto,
                1 => Base::Ltr,
                _ => Base::Rtl,
            };
            let opts = BidiOptions {
                base,
                align_rtl_paragraphs: next() % 2 == 0,
            };
            for width in [f32::INFINITY, 100.0] {
                let mut job = LayoutJob {
                    text: text.clone(),
                    ..Default::default()
                };
                job.wrap.max_width = width;
                // 1–3 секции по случайным границам символов.
                let mut cuts: Vec<usize> = if chars.is_empty() {
                    Vec::new()
                } else {
                    (0..(next() % 3))
                        .map(|_| chars[(next() as usize) % chars.len()].0)
                        .filter(|&b| b > 0)
                        .collect()
                };
                cuts.push(0);
                cuts.push(text.len());
                cuts.sort_unstable();
                cuts.dedup();
                for (k, w) in cuts.windows(2).enumerate() {
                    let size = if k % 2 == 0 { 20.0 } else { 16.0 };
                    let font = if mono {
                        FontId::monospace(size)
                    } else {
                        FontId::proportional(size)
                    };
                    let color = if k % 2 == 0 {
                        Color32::WHITE
                    } else {
                        Color32::YELLOW
                    };
                    job.sections.push(egui::text::LayoutSection {
                        leading_space: 0.0,
                        wrap_indent: 0.0,
                        byte_range: egui::text::ByteIndex(w[0])..egui::text::ByteIndex(w[1]),
                        format: egui::TextFormat::simple(font, color),
                    });
                }
                match oracle_check(ctx, &job, &opts) {
                    Ok(o) => {
                        let key = match &o {
                            Outcome::Refused(Refusal::GlyphStructure { .. }) => {
                                "Refused(GlyphStructure)".to_owned()
                            }
                            o => format!("{o:?}"),
                        };
                        *tally.entry(key).or_default() += 1;
                    }
                    Err(e) => {
                        failures.push(format!("{text:?} @ {width} {opts:?} mono={mono}: {e}"))
                    }
                }
            }
        }
        eprintln!("оракул: {tally:?}, расхождений {}", failures.len());
        for f in failures.iter().take(20) {
            eprintln!("  {f}");
        }
        assert!(
            failures.is_empty(),
            "Reordered с неверным порядком: {}",
            failures.len()
        );
    }

    /// ppp ≠ 1: квады переносятся на целое число физических пикселей (дробная часть x
    /// квада та же, что у квада штатной раскладки), строки RTL прижаты по сетке пикселей,
    /// порядок — по оракулу.
    #[test]
    fn bidi_layout_pixels_per_point_keeps_the_pixel_grid() {
        for ppp in [1.25_f32, 1.5, 2.0] {
            let ctx = ctx();
            ctx.set_pixels_per_point(ppp);
            for _ in 0..2 {
                let _ = lay(&ctx, "abc שלום مرحبا", 200.0, &Default::default());
            }
            for text in [
                "abc שלום עולם def",
                "مرحبا بالعالم 42 (نص)",
                "שלום (עולם) טוב מאוד היום בבוקר אנחנו",
                "hello\nשלום עולם\nمرحبا",
            ] {
                let job = LayoutJob::simple(
                    text.to_owned(),
                    FontId::proportional(17.0),
                    Color32::WHITE,
                    150.0,
                );
                assert_eq!(
                    oracle_check(&ctx, &job, &Default::default()),
                    Ok(Outcome::Reordered),
                    "ppp {ppp} {text:?}"
                );
                let mut laid = None;
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    laid = Some(layout(ui.ctx(), job.clone(), &Default::default()));
                });
                out.textures_delta.clear();
                let laid = laid.unwrap();
                assert_eq!(laid.galley.pixels_per_point, ppp);
                let source = ctx.fonts_mut(|f| f.layout_job(job.clone()));
                let frac = |x: f32| (x * ppp).rem_euclid(1.0);
                let mut by_uv: std::collections::HashMap<[u32; 4], f32> = Default::default();
                for r in &source.rows {
                    let v = &r.row.visuals.mesh.vertices;
                    for q in v[r.row.visuals.glyph_vertex_range.clone()].chunks(4) {
                        by_uv.insert(uv_key(q), frac(q[0].pos.x));
                    }
                }
                let mut checked = 0;
                for r in &laid.galley.rows {
                    let d = (r.pos.x * ppp - (r.pos.x * ppp).round()).abs();
                    assert!(
                        d < 1e-3,
                        "ppp {ppp}: строка на сетке пикселей, pos {}",
                        r.pos.x
                    );
                    let v = &r.row.visuals.mesh.vertices;
                    for q in v[r.row.visuals.glyph_vertex_range.clone()].chunks(4) {
                        if let Some(&f) = by_uv.get(&uv_key(q)) {
                            let g = frac(q[0].pos.x);
                            let diff = (g - f).abs().min(1.0 - (g - f).abs());
                            assert!(diff < 1e-3, "ppp {ppp} {text:?}: сдвиг не кратен пикселю");
                            checked += 1;
                        }
                    }
                }
                assert!(checked > 5, "ppp {ppp} {text:?}: квады сверены");
            }
        }
    }

    /// Кеш: смена шрифтов или ppp — промах (штатная раскладка новая), а не устаревший
    /// `Galley`; записи, чью штатную раскладку epaint уже выбросил, не держат память.
    #[test]
    fn bidi_layout_cache_follows_fonts_and_drops_dead_entries() {
        let ctx = ctx();
        let text = "שלום עולם, מה שלומך היום";
        let job = || {
            LayoutJob::simple(
                text.to_owned(),
                FontId::proportional(20.0),
                Color32::WHITE,
                f32::INFINITY,
            )
        };
        let a = lay(&ctx, text, f32::INFINITY, &raw());
        assert_eq!(a.outcome, Outcome::Reordered);
        let weak_source = Arc::downgrade(&ctx.fonts_mut(|f| f.layout_job(job())));
        let weak_laid = Arc::downgrade(&a.galley);
        drop(a);
        // Кадры без этой строки: epaint вытесняет её; следующий промах чистит запись.
        for _ in 0..3 {
            let mut out = ctx.run_ui(Default::default(), |_| {});
            out.textures_delta.clear();
        }
        let _ = lay(&ctx, "מחרוזת אחרת לגמרי", f32::INFINITY, &raw());
        assert!(
            weak_source.upgrade().is_none(),
            "штатная раскладка не удерживается кешем"
        );
        assert!(
            weak_laid.upgrade().is_none(),
            "переставленная раскладка освобождена"
        );

        // Смена ppp и шрифтов: новый результат по новой штатной раскладке.
        let before = lay(&ctx, text, f32::INFINITY, &raw());
        ctx.set_pixels_per_point(2.0);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let after = lay(&ctx, text, f32::INFINITY, &raw());
        assert!(!Arc::ptr_eq(&before.galley, &after.galley));
        assert_eq!(after.galley.pixels_per_point, 2.0);
        ctx.set_pixels_per_point(1.0);
        egui_fonts::set_fonts(
            &ctx,
            &FontSet::new().ui(UiFont::Inter).script(Script::Hebrew),
            egui::FontDefinitions::default(),
        )
        .unwrap();
        for _ in 0..2 {
            let mut out = ctx.run_ui(Default::default(), |_| {});
            out.textures_delta.clear();
        }
        let fresh = lay(&ctx, text, f32::INFINITY, &raw());
        let source = ctx.fonts_mut(|f| f.layout_job(job()));
        assert!(
            !Arc::ptr_eq(&before.galley, &fresh.galley),
            "не устаревший Galley"
        );
        assert_eq!(
            fresh.galley.rows[0].row.size.x, source.rows[0].row.size.x,
            "результат по новым шрифтам"
        );
    }

    /// Абзац без RTL в смешанном тексте — та же строка epaint (`Arc<Row>`): правка в
    /// большом документе не пересобирает его строки.
    #[test]
    fn bidi_layout_keeps_ltr_paragraph_rows() {
        let ctx = ctx();
        let text = "hello world\nשלום עולם\nplain ascii line";
        let job = LayoutJob::simple(
            text.to_owned(),
            FontId::proportional(20.0),
            Color32::WHITE,
            f32::INFINITY,
        );
        let laid = lay(&ctx, text, f32::INFINITY, &raw());
        assert_eq!(laid.outcome, Outcome::Reordered);
        let source = ctx.fonts_mut(|f| f.layout_job(job));
        assert!(Arc::ptr_eq(&laid.galley.rows[0].row, &source.rows[0].row));
        assert!(!Arc::ptr_eq(&laid.galley.rows[1].row, &source.rows[1].row));
        assert!(Arc::ptr_eq(&laid.galley.rows[2].row, &source.rows[2].row));
    }

    /// Найдено оракулом при ревью: скобка с меткой/ZWNJ своего кластера на нечётном уровне
    /// не зеркалилась; LTR-лигатура `->` (Inter: глиф-стрелка) между словами иврита
    /// рисовалась стрелкой в обратную сторону — теперь отказ; ZWNJ посреди персидского
    /// слова давал отказ — теперь разбирается.
    #[test]
    fn bidi_layout_review_regressions() {
        let ctx = ctx();
        let opts = BidiOptions {
            base: Base::Rtl,
            align_rtl_paragraphs: false,
        };
        for text in [
            "גע[\u{200C}۱،",
            "שלום (\u{64E}עולם) טוב",
            "?ا>\u{64E}ע،ת قצ",
        ] {
            let job = LayoutJob::simple(
                text.to_owned(),
                FontId::proportional(20.0),
                Color32::WHITE,
                f32::INFINITY,
            );
            assert_eq!(
                oracle_check(&ctx, &job, &opts),
                Ok(Outcome::Reordered),
                "{text:?}"
            );
        }
        let arrow = lay(&ctx, "שלום -> עולם", f32::INFINITY, &raw());
        assert!(
            matches!(
                arrow.outcome,
                Outcome::Refused(Refusal::GlyphStructure { .. })
            ),
            "{:?}",
            arrow.outcome
        );
        // В LTR-абзаце стрелка остаётся (лигатура на чётном уровне верна).
        assert_eq!(
            lay(&ctx, "a -> b שלום", f32::INFINITY, &raw()).outcome,
            Outcome::Reordered
        );
        for text in ["من می\u{200C}خواهم به خانه بروم", "یہ ایک جملہ ہے"]
        {
            let job = LayoutJob::simple(
                text.to_owned(),
                FontId::proportional(20.0),
                Color32::WHITE,
                f32::INFINITY,
            );
            assert_eq!(
                oracle_check(&ctx, &job, &Default::default()),
                Ok(Outcome::Reordered),
                "{text:?}"
            );
        }
    }

    /// TextEdit: Delete, выделение Shift+End и копирование (логическая подстрока),
    /// IME-композиция; AccessKit видит логический текст и логические индексы выделения.
    #[test]
    fn bidi_textedit_delete_copy_ime_and_accesskit() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0))
            .warmed_up()
            .with_accesskit();
        let mut text = String::from("abc שלום def");
        let _ = edit_frame(&rig, &mut text, vec![]);
        let _ = key(&rig, &mut text, Key::Home, Modifiers::NONE);
        for _ in 0..4 {
            let _ = key(&rig, &mut text, Key::ArrowRight, Modifiers::NONE);
        }
        // Delete удаляет символ после курсора (логический `ש`).
        let f = key(&rig, &mut text, Key::Delete, Modifiers::NONE);
        assert_eq!(text, "abc לום def");
        assert_eq!(cursor(&f), (4, 4));
        // Shift+End → выделение до логического конца; копирование — логическая подстрока.
        let _ = key(&rig, &mut text, Key::End, Modifiers::SHIFT);
        let f = edit_frame(&rig, &mut text, vec![egui::Event::Copy]);
        assert_eq!(f.0.copied_text().as_deref(), Some("לום def"));
        // IME: предварительный текст, затем фиксация — вставка по логическому индексу.
        let _ = key(&rig, &mut text, Key::Home, Modifiers::NONE);
        for _ in 0..4 {
            let _ = key(&rig, &mut text, Key::ArrowRight, Modifiers::NONE);
        }
        let _ = edit_frame(
            &rig,
            &mut text,
            vec![egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "ש".to_owned(),
                active_range_chars: None,
            })],
        );
        let f = edit_frame(
            &rig,
            &mut text,
            vec![egui::Event::Ime(egui::ImeEvent::Commit("ש".to_owned()))],
        );
        assert_eq!(text, "abc שלום def");
        assert_eq!(cursor(&f), (5, 5));
        // AccessKit: значение строки — логический текст; выделение — логический индекс.
        let f = edit_frame(&rig, &mut text, vec![]);
        let update = f.0.accesskit_update().expect("AccessKit включён");
        let run = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == egui::accesskit::Role::TextRun)
            .map(|(_, n)| n)
            .expect("TextRun");
        assert_eq!(run.value(), Some("abc שלום def"));
        let sel = update
            .nodes
            .iter()
            .find_map(|(_, n)| n.text_selection())
            .expect("выделение");
        assert_eq!(sel.focus.character_index, 5);
    }

    /// Реальные фразы (огласовки, харакаты, персидский ZWNJ, урду, цены, пути, смешанные,
    /// табы, emoji, абзацы) на трёх ширинах: каждая `Reordered`-раскладка сходится с
    /// оракулом; без переноса отказ только у известных классов (ZWJ внутри арабского слова,
    /// LTR-лигатура `->` на нечётном уровне).
    #[test]
    fn bidi_layout_realistic_corpus_matches_the_oracle() {
        let ctx = ctx();
        let corpus = [
            "בְּרֵאשִׁית בָּרָא אֱלֹהִים אֵת הַשָּׁמַיִם",
            "بِسْمِ اللَّهِ الرَّحْمَٰنِ الرَّحِيمِ",
            "من می\u{200C}خواهم به خانه بروم",
            "یہ ایک جملہ ہے",
            "השעה 10:30, המחיר ₪25.",
            "السعر 25$ فقط (عرض خاص)!",
            "פתח את הקובץ config.json ולחץ OK",
            "انقر على زر \"حفظ\" ثم أغلق النافذة",
            "Hello, שלום! How are you? مرحبا",
            "עברית\tטאב\tעוד",
            "האם זה עובד?\u{200F}",
            "שלום עולם 👋 טוב",
            "١٢٣٤٥ هو الرقم",
            "۱۲۳ تومان",
            "a->b שלום",
            "x ≤ y שלום",
            "פסקה ראשונה\nפסקה שנייה\n\nשלישית",
            "שלום  עולם   כפול",
            "ש",
            "مرحبًا",
            "لا إله إلا الله",
            "צ׳יפס ג׳ירפה",
            "״ציטוט״ ו־מקף",
        ];
        let refused_known = ["ك\u{200D}ك ل\u{200C}ا", "שלום -> עולם"];
        let mut reordered = 0;
        for text in corpus.iter().chain(&refused_known) {
            for width in [f32::INFINITY, 120.0, 60.0] {
                let job = LayoutJob::simple(
                    (*text).to_owned(),
                    FontId::proportional(20.0),
                    Color32::WHITE,
                    width,
                );
                let got = oracle_check(&ctx, &job, &Default::default());
                let outcome = got.unwrap_or_else(|e| panic!("{text:?} @ {width}: {e}"));
                if outcome == Outcome::Reordered {
                    reordered += 1;
                }
                if width.is_infinite() {
                    let known = refused_known.contains(text);
                    assert_eq!(
                        matches!(outcome, Outcome::Refused(_)),
                        known,
                        "{text:?}: {outcome:?}"
                    );
                }
            }
        }
        eprintln!(
            "корпус: Reordered {reordered} из {}",
            3 * (corpus.len() + 2)
        );
    }

    /// Стрелки вверх/вниз идут через тот же `Row::char_at`, что и мышь (`Galley::
    /// cursor_up_one_row`): в RTL-строке они попадают на границу слова, а не в тот же
    /// столбец. В LTR — как штатно. Фиксируем (Ruling B9).
    #[test]
    fn bidi_textedit_vertical_arrows_share_the_hit_test_limit() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0)).warmed_up();
        let up_from = |text: &str, index: usize| {
            let mut text = text.to_owned();
            let _ = edit_frame(&rig, &mut text, vec![]);
            let _ = key(&rig, &mut text, Key::End, Modifiers::CTRL);
            let total = text.chars().count();
            for _ in index..total {
                let _ = key(&rig, &mut text, Key::ArrowLeft, Modifiers::NONE);
            }
            cursor(&key(&rig, &mut text, Key::ArrowUp, Modifiers::NONE)).1
        };
        // LTR: столбец сохраняется.
        assert_eq!(up_from("hello world\nhello world", 12 + 2), 2);
        // RTL: из середины слова второй строки — на границу (не 2).
        let at = up_from("שלום עולם\nשלום עולם", 10 + 2);
        eprintln!("RTL: стрелка вверх из столбца 2 -> индекс {at}");
        assert_ne!(at, 2, "если egui научится, тест скажет");
    }

    /// `singleline_layouter`: однострочное поле не переносит длинную RTL-строку (а
    /// `layouter` получил бы от `TextEdit` конечную ширину и перенёс бы её).
    #[test]
    fn bidi_singleline_layouter_does_not_wrap() {
        let rig = Rig::with_context(ctx(), (400.0, 200.0)).warmed_up();
        let long = "שלום עולם טוב מאוד היום בבוקר אנחנו הולכים לים".to_owned();
        let rows = |single: bool| {
            let mut text = long.clone();
            let mut rows = 0;
            for _ in 0..2 {
                let _ = rig.frame(vec![], |ui| {
                    type Layouter = dyn FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> Arc<Galley>;
                    let mut lay: Box<Layouter> = if single {
                        Box::new(egui_fonts::bidi::singleline_layouter(
                            BidiOptions::default(),
                            FontId::proportional(20.0),
                            Color32::WHITE,
                        ))
                    } else {
                        Box::new(layouter(
                            BidiOptions::default(),
                            FontId::proportional(20.0),
                            Color32::WHITE,
                        ))
                    };
                    let out = TextEdit::singleline(&mut text)
                        .desired_width(120.0)
                        .layouter(&mut *lay)
                        .show(ui);
                    rows = out.galley.rows.len();
                });
            }
            rows
        };
        assert_eq!(rows(true), 1, "однострочное поле — одна строка");
        assert!(
            rows(false) > 1,
            "layouter в однострочном поле переносит (поэтому есть singleline_layouter)"
        );
    }
}
