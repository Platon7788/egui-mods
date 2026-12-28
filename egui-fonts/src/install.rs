//! Установка набора в `egui::Context`: основные шрифты — через `FontInsert`
//! (`Highest`), запасные и именованные семейства — через `FontProvider`.
//!
//! Решения (Ruling — `.xflow/changes/egui-fonts-manager/design.md`):
//!
//! * R6/R15: основной шрифт живёт в `FontDefinitions` (`Highest`) и потому не
//!   переживает `Context::set_fonts`; запасные и именованные семейства — в
//!   провайдере и переживают. Заменить определения, сохранив основные шрифты, —
//!   [`set_fonts`].
//! * R7/R13: провайдер смотрит cmap выбранных граней (`skrifa`), таблицы
//!   «диапазон → файл» нет. Подтаблица cmap выбирается один раз на грань
//!   (`MappingIndex`); грани встроенных шрифтов — одни на процесс.
//! * R8/R14: тот же набор — быстрый путь без выделений памяти; другой — новое
//!   поколение провайдера, прежние молчат; основной шрифт предыдущего набора
//!   остаётся позади нового (`add_font` не умеет удалять).
//! * R16: файлы приложения читаются один раз на контекст; перечитываются, только
//!   если у файла сменились размер или время изменения.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, RwLock, Weak};
use std::time::SystemTime;

use egui::epaint::text::{
    FallbackRequest, FontData, FontInsert, FontPriority, FontProvider, InsertFontFamily,
};
use egui::{Context, FontDefinitions, FontFamily, Id};
use skrifa::MetadataProvider as _;
use skrifa::charmap::{Charmap, MappingIndex};

use crate::catalog::{FontInfo, Kind, Style, catalog, lookup};
use crate::error::FontError;
use crate::set::FontSet;
use crate::sharpness::{Sharpness, for_auto_hinter};
use crate::source::{FontSource, validate};
use crate::tweak::{Tweak, start_for};

type Blob = Arc<dyn AsRef<[u8]> + Send + Sync>;

const UI_PREFIX: &str = "egui-fonts:ui:";
const MONO_PREFIX: &str = "egui-fonts:mono:";
const HEADING: &str = "egui-fonts:heading";

/// Именованное семейство шрифта интерфейса для начертания. `Regular` — это
/// `FontFamily::Proportional`. Остальные доступны, если у выбранного шрифта
/// есть такое начертание ([`InstallReport::families`]).
#[must_use]
pub fn ui_family(style: Style) -> FontFamily {
    match style {
        Style::Regular => FontFamily::Proportional,
        s => FontFamily::Name(format!("{UI_PREFIX}{}", s.slug()).into()),
    }
}

/// Именованное семейство моноширинного шрифта для начертания; `Regular` —
/// `FontFamily::Monospace`.
#[must_use]
pub fn mono_family(style: Style) -> FontFamily {
    match style {
        Style::Regular => FontFamily::Monospace,
        s => FontFamily::Name(format!("{MONO_PREFIX}{}", s.slug()).into()),
    }
}

/// Семейство заголовков: шрифт [`FontSet::heading`], а без него жирное
/// начертание шрифта интерфейса. Назначается стилю `TextStyle::Heading` самим
/// приложением (`install` стиль не меняет).
#[must_use]
pub fn heading_family() -> FontFamily {
    FontFamily::Name(HEADING.into())
}

/// Результат [`install`]. Клон дешёвый: списки — общие `Arc`-срезы, поэтому
/// повторный `install` того же набора возвращает отчёт без выделений памяти.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct InstallReport {
    /// Тот же набор уже был установлен в этот контекст: провайдер не менялся.
    pub already_installed: bool,
    /// `id` встроенных шрифтов набора и метки внешних (`file:ui`), по порядку
    /// ответа: основные, затем запасные.
    pub installed: Arc<[String]>,
    /// Сумма встроенных файлов набора, байт (без дублей).
    pub embedded_bytes: usize,
    /// Сумма файлов и байт приложения, байт.
    pub external_bytes: usize,
    /// Семейства, которыми можно пользоваться: основные и именованные с
    /// шрифтом (начертание, заголовок).
    pub families: Arc<[FontFamily]>,
    /// Системный источник включён.
    pub system_fallback: bool,
    /// Провайдер значков `egui-icons` включён.
    pub icons: bool,
    /// Неочевидные последствия набора (несколько регионов CJK без `han`,
    /// несколько emoji-шрифтов).
    pub warnings: Arc<[String]>,
}

/// Установить набор шрифтов в контекст.
///
/// Атомарна: файлы читаются и проверяются до первого изменения контекста,
/// при ошибке контекст не тронут. Идемпотентна: тот же набор повторно — без
/// эффекта, кроме возврата основных шрифтов, если их стёр `Context::set_fonts`
/// (для замены определений в том же проходе — [`set_fonts`]). Повтор того же
/// набора не выделяет памяти и не перечитывает файлы; клон набора узнаётся
/// по указателю, без обхода. Вызов хоть каждый кадр стоит нескольких
/// блокировок egui.
/// Перерисовку egui просит один раз — при добавлении провайдера; повторные
/// вызовы холостых кадров не будят. Шрифты разбираются egui при первом
/// символе, которого нет в предыдущих гранях.
///
/// # Errors
///
/// [`FontError::NotCompiledIn`] (шрифт не скомпилирован, `system-fonts`/`icons`
/// без фичи), [`FontError::Io`] (файл не прочитан), [`FontError::Parse`]
/// (мусорные байты).
pub fn install(ctx: &Context, set: &FontSet) -> Result<InstallReport, FontError> {
    let existing = ctx.data(|d| d.get_temp::<Arc<Shared>>(shared_id()));
    // Быстрый путь (R14): тот же набор — и имена основных шрифтов на месте.
    if let Some(shared) = &existing
        && let Some(config) = shared.config_for(set)
    {
        if !config.primaries_in_place(ctx) {
            shared.add_primaries(ctx, &config);
        }
        return Ok(config.report(true));
    }
    let prepared = prepare(ctx, existing, set)?;
    Ok(commit(ctx, set, &prepared, true))
}

/// Заменить `FontDefinitions` контекста и установить набор одним шагом:
/// основные шрифты набора кладутся первыми в `definitions` (как
/// [`FontSet::apply_to`]), затем `Context::set_fonts` и установка провайдера.
///
/// Единый путь вместо пары `Context::set_fonts` + [`install`]. egui применяет
/// новые определения только в начале следующего прохода и до тех пор их не
/// показывает. Поэтому `install` сразу после `set_fonts` в проходе, где текст
/// уже раскладывался, видит прежние определения: основной шрифт «на месте» и
/// пропадает со следующего кадра (до следующего `install`), а тройка
/// `apply_to` + `set_fonts` + `install` ставит имя основного шрифта в цепочку
/// дважды. Здесь основные шрифты уже лежат в новых определениях и повторно не
/// добавляются.
///
/// # Errors
///
/// Как [`install`]; при ошибке контекст не тронут (и `set_fonts` не вызван).
pub fn set_fonts(
    ctx: &Context,
    set: &FontSet,
    mut definitions: FontDefinitions,
) -> Result<InstallReport, FontError> {
    let existing = ctx.data(|d| d.get_temp::<Arc<Shared>>(shared_id()));
    let prepared = prepare(ctx, existing, set)?;
    prepared.config.apply_primaries(&mut definitions);
    ctx.set_fonts(definitions);
    // До начала следующего прохода egui не видит новых определений: в этом
    // проходе имена основных шрифтов в очередь `add_font` не ставим.
    prepared
        .shared
        .mark_queued(ctx.cumulative_pass_nr(), &prepared.config.primaries);
    Ok(commit(ctx, set, &prepared, false))
}

fn shared_id() -> Id {
    Id::unique("egui-fonts::shared")
}

/// Разобранный набор и состояние контекста; контекст ещё не менялся (кроме
/// записи `Shared` в память контекста при первой установке).
struct Prepared {
    shared: Arc<Shared>,
    config: Arc<Config>,
    /// Поколение нового провайдера; `None` — набор тот же, провайдер есть.
    generation: Option<u64>,
}

/// Шаг 1: всё, что может упасть, — до изменений контекста.
fn prepare(
    ctx: &Context,
    existing: Option<Arc<Shared>>,
    set: &FontSet,
) -> Result<Prepared, FontError> {
    check_optional(set)?;
    if let Some(shared) = existing {
        return prepare_existing(shared, set, None);
    }
    let mut files = FileCache::default();
    let config = Arc::new(Config::build(set, &mut files)?);
    let fresh = Arc::new(Shared::new(set.clone(), Arc::clone(&config), files));
    // Вставка «только если нет» — под одной блокировкой памяти контекста.
    // Иначе два потока, оба не нашедшие `Shared`, поставили бы по своему
    // состоянию и провайдеру поколения 0: состояние проигравшего никто больше
    // не сменит, и его провайдер отвечал бы прежним набором всегда (тест
    // `concurrent_first_installs_leave_one_live_provider`).
    let raced = ctx.data_mut(|d| match d.get_temp::<Arc<Shared>>(shared_id()) {
        Some(other) => Some(other),
        None => {
            d.insert_temp(shared_id(), Arc::clone(&fresh));
            None
        }
    });
    match raced {
        Some(other) => prepare_existing(other, set, Some(config)),
        None => Ok(Prepared {
            shared: fresh,
            config,
            generation: Some(0),
        }),
    }
}

/// Подготовка при уже существующем состоянии контекста. `built` — набор,
/// собранный проигравшим гонку первой установки (не собирать дважды).
fn prepare_existing(
    shared: Arc<Shared>,
    set: &FontSet,
    built: Option<Arc<Config>>,
) -> Result<Prepared, FontError> {
    if let Some(config) = shared.config_for(set) {
        return Ok(Prepared {
            shared,
            config,
            generation: None,
        });
    }
    let config = match built {
        Some(config) => config,
        None => Arc::new(Config::build(set, &mut shared.files())?),
    };
    let generation = shared.replace(set.clone(), Arc::clone(&config));
    Ok(Prepared {
        shared,
        config,
        generation: Some(generation),
    })
}

/// Шаг 2: изменения контекста; упасть уже не может.
fn commit(ctx: &Context, set: &FontSet, p: &Prepared, add_primaries: bool) -> InstallReport {
    let spec = set.spec();
    if spec.system_fallback {
        p.shared.start_system();
    }
    #[cfg(feature = "icons")]
    if spec.icons {
        egui_icons::install(ctx);
    }
    if add_primaries {
        if p.generation.is_some() {
            p.shared.raise_primaries(ctx, &p.config);
        }
        p.shared.add_primaries(ctx, &p.config);
    }
    if let Some(generation) = p.generation {
        // Сам просит один repaint и пересборку семейств.
        ctx.add_font_provider(Arc::new(Provider {
            shared: Arc::clone(&p.shared),
            config: Arc::downgrade(&p.config),
            generation,
        }));
    }
    p.config.report(p.generation.is_none())
}

/// `system-fonts` и `icons` без фич — ошибка, а не молчаливый пропуск.
fn check_optional(set: &FontSet) -> Result<(), FontError> {
    let spec = set.spec();
    if spec.system_fallback && !cfg!(feature = "system-fonts") {
        return Err(FontError::NotCompiledIn {
            what: "system-fonts".into(),
        });
    }
    if spec.icons && !cfg!(feature = "icons") {
        return Err(FontError::NotCompiledIn {
            what: "icons".into(),
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------

/// Файл начертания и заранее разобранный cmap.
struct FaceFile {
    style: Style,
    blob: Blob,
    cmap: Cmap,
    /// Байты для [`Sharpness::Crisp`]: копия делается один раз на файл.
    fitted: OnceLock<Blob>,
}

/// Таблица символов грани, подготовленная один раз.
enum Cmap {
    /// Встроенный файл (`&'static`): готовая `Charmap` над статическими
    /// байтами — запрос сразу ищет символ в подтаблице, без разбора заголовка.
    Static(Charmap<'static>),
    /// Байты приложения: индекс выбранной подтаблицы (перебор записей и
    /// границ формата 12 — дорогая часть поиска — один раз); на запросе
    /// остаётся разбор каталога таблиц.
    Indexed(MappingIndex),
}

impl FaceFile {
    fn new_static(style: Style, data: &'static [u8]) -> Self {
        let charmap = skrifa::FontRef::new(data)
            .map(|font| font.charmap())
            .unwrap_or_default();
        Self {
            style,
            blob: Arc::new(data),
            cmap: Cmap::Static(charmap),
            fitted: OnceLock::new(),
        }
    }

    fn new(style: Style, blob: Blob) -> Self {
        let index = skrifa::FontRef::new((*blob).as_ref())
            .map(|font| MappingIndex::new(&font))
            .unwrap_or_default();
        Self {
            style,
            blob,
            cmap: Cmap::Indexed(index),
            fitted: OnceLock::new(),
        }
    }

    fn blob_for(&self, sharpness: Sharpness) -> Blob {
        if sharpness != Sharpness::Crisp {
            return Arc::clone(&self.blob);
        }
        Arc::clone(
            self.fitted
                .get_or_init(|| match for_auto_hinter((*self.blob).as_ref()) {
                    std::borrow::Cow::Borrowed(_) => Arc::clone(&self.blob),
                    std::borrow::Cow::Owned(bytes) => Arc::new(bytes),
                }),
        )
    }

    /// Есть ли глиф для `c` (cmap, не `.notdef`). Без выделений памяти:
    /// `FontRef` и `Charmap` — представления над теми же байтами.
    fn covers(&self, c: char) -> bool {
        let glyph = match &self.cmap {
            Cmap::Static(charmap) => charmap.map(c),
            Cmap::Indexed(index) => skrifa::FontRef::new((*self.blob).as_ref())
                .ok()
                .and_then(|font| index.charmap(&font).map(c)),
        };
        glyph.is_some_and(|glyph| glyph != skrifa::GlyphId::NOTDEF)
    }
}

/// Один шрифт набора: несколько начертаний одного семейства.
struct Face {
    /// Устойчивый ключ для имён `FontInsert`.
    key: String,
    /// `id` каталога; `None` — шрифт приложения.
    embedded: Option<&'static str>,
    files: Vec<FaceFile>,
    tweak: Tweak,
    bytes: usize,
}

/// Грани встроенных шрифтов: по одной на запись каталога на весь процесс
/// (их делят все контексты, окна и наборы), неизменяемые; cmap выбран при
/// создании. Байты — `&'static` из `include_bytes!`, не копируются: `Blob`
/// хранит ссылку, а `FontData` получает клон того же `Arc`.
static EMBEDDED: LazyLock<Box<[Arc<Face>]>> = LazyLock::new(|| {
    catalog()
        .iter()
        .map(|i| Arc::new(Face::embedded(i)))
        .collect()
});

fn embedded_face(id: &str) -> Option<Arc<Face>> {
    let pos = catalog().iter().position(|i| i.id == id)?;
    EMBEDDED.get(pos).map(Arc::clone)
}

impl Face {
    fn embedded(info: &'static FontInfo) -> Self {
        Self {
            key: info.id.to_owned(),
            embedded: Some(info.id),
            files: info
                .files
                .iter()
                .map(|f| FaceFile::new_static(f.style, f.data))
                .collect(),
            tweak: start_for(info.id),
            bytes: info.embedded_bytes,
        }
    }

    fn external(role: &str, label: &str, blob: Blob, bytes: usize) -> Self {
        Self {
            key: format!("user:{role}:{label}"),
            embedded: None,
            files: vec![FaceFile::new(Style::Regular, blob)],
            tweak: Tweak::NONE,
            bytes,
        }
    }

    /// Файл начертания, а при отсутствии — обычного (или первого).
    fn pick(&self, style: Style) -> Option<&FaceFile> {
        let found = |s| self.files.iter().find(|f| f.style == s);
        found(style)
            .or_else(|| found(Style::Regular))
            .or_else(|| self.files.first())
    }

    fn has(&self, style: Style) -> bool {
        self.files.iter().any(|f| f.style == style)
    }

    fn insert(
        &self,
        style: Style,
        families: Vec<InsertFontFamily>,
        tweak: Tweak,
        mono: bool,
        sharpness: Sharpness,
    ) -> Option<FontInsert> {
        let file = self.pick(style)?;
        let base = if self.embedded.is_some() {
            tweak.font_tweak(mono)
        } else {
            egui::epaint::text::FontTweak::default()
        };
        let data = FontData::from_blob(file.blob_for(sharpness), 0).tweak(sharpness.apply(base));
        Some(FontInsert {
            name: format!(
                "egui-fonts:{}:{}:{}{}",
                self.key,
                file.style.slug(),
                if mono { "m" } else { "u" },
                sharpness.suffix()
            ),
            data,
            families,
        })
    }
}

/// Какие символы запасной шрифт вправе забрать.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    Any,
    /// Символы, которые Unicode по умолчанию рисует как emoji: дополнительные
    /// плоскости U+1F000 и выше и `Emoji_Presentation=Yes` в BMP (`⚡ ⭐ ✅`).
    /// Спрашивается раньше символьных шрифтов, чтобы Noto Sans Symbols 2 не
    /// отнял их у emoji (R13).
    EmojiDefault,
    /// Всё выше Latin-1: в cmap emoji-шрифтов есть цифры, `#`, `*`, `©`, они
    /// подменили бы основной шрифт.
    AboveLatin1,
}

impl Filter {
    fn accepts(self, c: char) -> bool {
        match self {
            Self::Any => true,
            Self::EmojiDefault => u32::from(c) >= 0x1F000 || is_bmp_emoji_presentation(c),
            Self::AboveLatin1 => u32::from(c) >= 0x100,
        }
    }
}

/// `Emoji_Presentation=Yes` в BMP по `emoji-data.txt` Unicode 18.0
/// (<https://www.unicode.org/Public/UCD/latest/ucd/emoji/emoji-data.txt>,
/// 2026-01-30): 60 кодпоинтов в 33 диапазонах. Остальные символы BMP (`❤ ⚠ ↔
/// ☀`) по умолчанию текстовые (`Emoji_Presentation=No`) и идут из символьных
/// шрифтов; `U+FE0F` провайдер надёжно учесть не может — egui кеширует ответ
/// на пару (семейство, первый символ кластера).
const BMP_EMOJI_PRESENTATION: &[(u32, u32)] = &[
    (0x231A, 0x231B),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
];

fn is_bmp_emoji_presentation(c: char) -> bool {
    let c = u32::from(c);
    BMP_EMOJI_PRESENTATION
        .binary_search_by(|&(lo, hi)| {
            if hi < c {
                std::cmp::Ordering::Less
            } else if lo > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

struct Entry {
    face: Arc<Face>,
    filter: Filter,
}

/// Разобранный набор: то, что провайдер отдаёт egui. Неизменяем после
/// сборки; смена набора — новая конфигурация.
pub(crate) struct Config {
    ui: Option<Arc<Face>>,
    mono: Option<Arc<Face>>,
    heading: Option<Arc<Face>>,
    /// Запасные в порядке ответа.
    entries: Vec<Entry>,
    /// Позиция японского региона в `entries`: кана — сначала из него.
    kana_first: Option<usize>,
    system: bool,
    ui_sharpness: Sharpness,
    mono_sharpness: Sharpness,
    heading_sharpness: Sharpness,
    /// Основные шрифты для `Context::add_font` (готовые; клонируются только
    /// на медленном пути, когда их нет в определениях egui).
    primaries: Vec<FontInsert>,
    /// Отчёт (`already_installed == false`); быстрый путь отдаёт его клон.
    report: InstallReport,
}

/// Пользовательский шрифт получает метку по содержимому: другой файл на
/// той же роли — другое имя, а не молчаливое «уже установлен».
fn content_key(bytes: &[u8]) -> String {
    let mut h = std::hash::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}-{}", h.finish(), bytes.len())
}

/// Файлы приложения, прочитанные в этом контексте (R16). Ключ — путь;
/// свежесть — размер и время изменения из `fs::metadata` (дешевле чтения).
/// Записи живут, пока жив контекст: egui и так держит данные каждого
/// установленного шрифта, а различных путей у приложения единицы.
#[derive(Default)]
pub(crate) struct FileCache {
    files: Vec<CachedFile>,
}

struct CachedFile {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
    blob: Blob,
    label: Arc<str>,
    bytes: usize,
}

impl FileCache {
    /// Байты файла и метка содержимого: из кеша, если размер и время
    /// изменения те же; иначе чтение, разбор и замена записи.
    fn load(&mut self, path: &Path) -> Result<(Blob, Arc<str>, usize), FontError> {
        let io = |source| FontError::Io {
            path: path.to_path_buf(),
            source,
        };
        let meta = std::fs::metadata(path).map_err(io)?;
        check_font_file(meta.is_file(), meta.len()).map_err(io)?;
        // Без времени изменения (редкие ФС) свежесть не проверить: не кешируем.
        let modified = meta.modified().ok();
        if let Some(modified) = modified
            && let Some(hit) = self
                .files
                .iter()
                .find(|f| f.path == path && f.len == meta.len() && f.modified == modified)
        {
            return Ok((Arc::clone(&hit.blob), Arc::clone(&hit.label), hit.bytes));
        }
        let data = std::fs::read(path).map_err(io)?;
        validate(&data, || path.display().to_string())?;
        let label: Arc<str> = content_key(&data).into();
        let bytes = data.len();
        let blob: Blob = Arc::new(data);
        // Промах: заодно забыть файлы, которые держит только кеш (их нет ни в
        // текущем наборе, ни в определениях egui). Иначе приложение, листающее
        // файлы шрифтов (предпросмотр), держало бы в памяти каждый прочитанный.
        // Байты в использовании остаются: A→B→A диск не трогает.
        self.files
            .retain(|f| f.path != path && Arc::strong_count(&f.blob) > 1);
        if let Some(modified) = modified {
            self.files.push(CachedFile {
                path: path.to_path_buf(),
                len: meta.len(),
                modified,
                blob: Arc::clone(&blob),
                label: Arc::clone(&label),
                bytes,
            });
        }
        Ok((blob, label, bytes))
    }
}

/// Годится ли путь для чтения целиком. Не обычный файл (каталог, канал,
/// устройство: `/dev/zero` читался бы бесконечно, FIFO — повис бы) и файл
/// больше 4 ГиБ (смещения таблиц OpenType — 32-битные, такой файл шрифтом быть
/// не может) отвергаются до чтения.
fn check_font_file(is_file: bool, len: u64) -> Result<(), std::io::Error> {
    use std::io::{Error, ErrorKind};
    if !is_file {
        return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
    }
    if len > u64::from(u32::MAX) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "larger than 4 GiB: not an OpenType font",
        ));
    }
    Ok(())
}

fn load(source: &FontSource, role: &str, files: &mut FileCache) -> Result<Arc<Face>, FontError> {
    match source {
        FontSource::Embedded(id) => embedded_face(id).ok_or_else(|| FontError::NotCompiledIn {
            what: (*id).to_owned(),
        }),
        FontSource::File(path) => {
            let (blob, label, bytes) = files.load(path)?;
            Ok(Arc::new(Face::external(role, &label, blob, bytes)))
        }
        FontSource::Bytes(bytes) => {
            validate(bytes, || format!("bytes ({role})"))?;
            let label = content_key(bytes);
            let blob: Blob = Arc::new(Arc::clone(bytes));
            Ok(Arc::new(Face::external(role, &label, blob, bytes.len())))
        }
        FontSource::Static(bytes) => {
            validate(bytes, || format!("static bytes ({role})"))?;
            let label = content_key(bytes);
            let blob: Blob = Arc::new(*bytes);
            Ok(Arc::new(Face::external(role, &label, blob, bytes.len())))
        }
    }
}

/// Ключ порядка ответа запасных: приложение, письма, CJK, пиктограммы emoji,
/// символы. Внутри группы — порядок каталога; регион `han` — первым среди CJK;
/// у emoji приоритет «цветные с флагами, цветные, монохромные».
fn tier(face: &Face, han: Option<&str>) -> (u8, usize) {
    let Some(info) = face.embedded.and_then(lookup) else {
        return (0, 0);
    };
    let pos = catalog()
        .iter()
        .position(|i| i.id == info.id)
        .unwrap_or(usize::MAX);
    match info.kind {
        Kind::Script => (1, pos),
        Kind::Cjk => (
            2,
            if han == Some(info.id) {
                0
            } else {
                pos.saturating_add(1)
            },
        ),
        Kind::Emoji => (
            3,
            match info.id {
                "emoji-color-flags" => 0,
                "emoji-color" => 1,
                _ => 2,
            },
        ),
        Kind::Symbols => (4, pos),
        _ => (5, pos),
    }
}

impl Config {
    pub(crate) fn build(set: &FontSet, files: &mut FileCache) -> Result<Self, FontError> {
        let spec = set.spec();
        let mut primary = |source: &Option<FontSource>, role: &str| {
            source.as_ref().map(|s| load(s, role, files)).transpose()
        };
        let ui = primary(&spec.ui, "ui")?;
        let mono = primary(&spec.mono, "mono")?;
        let heading = primary(&spec.heading, "heading")?;

        let mut faces = Vec::with_capacity(spec.fallbacks.len());
        for (i, source) in spec.fallbacks.iter().enumerate() {
            faces.push(load(source, &format!("fallback{i}"), files)?);
        }
        let mut warnings = Vec::new();

        let han_id = spec.han.map(|c| c.id());
        let keys: Vec<(u8, usize)> = faces.iter().map(|f| tier(f, han_id)).collect();
        let mut idx: Vec<usize> = (0..faces.len()).collect();
        idx.sort_by_key(|&i| (keys[i], i));

        let cjk: Vec<&str> = idx
            .iter()
            .filter_map(|&i| faces[i].embedded.filter(|_| keys[i].0 == 2))
            .collect();
        if cjk.len() > 1 && han_id.is_none() {
            warnings.push(format!(
                "several CJK fonts selected ({}) without FontSet::han: shared Han ideographs \
                 come from `{}`; kana from `cjk-jp` when present",
                cjk.join(", "),
                cjk[0]
            ));
        }
        let emoji: Vec<&str> = idx
            .iter()
            .filter_map(|&i| faces[i].embedded.filter(|_| keys[i].0 == 3))
            .collect();
        if emoji.len() > 1 {
            warnings.push(format!(
                "several emoji fonts selected ({}): `{}` answers every emoji, the others are redundant",
                emoji.join(", "),
                emoji[0]
            ));
        }

        // Значки egui-icons (Material Symbols) и `nerd` занимают одни и те же
        // кодпоинты Private Use (1053 из 1560 у `nerd`, в т. ч. Powerline
        // U+E0A0–E0B3). Провайдер значков кладёт свой шрифт в `Proportional` и
        // `Monospace` заранее, а `nerd` отвечает только на промах — в этих
        // семействах победят значки Material, молча.
        if spec.icons && faces.iter().any(|f| f.embedded == Some("nerd")) {
            warnings.push(
                "`icons` and `nerd` share Private Use code points (Powerline U+E0A0.. and most \
                 Nerd glyphs): in Proportional/Monospace the egui-icons font answers first, \
                 so those Nerd glyphs are shadowed"
                    .to_owned(),
            );
        }

        // Слой `bidi` верен, только когда буквы иврита/арабского лежат в другой грани,
        // чем пробелы и латиница: egui режет текст на прогоны по грани и шейпит прогон в
        // направлении его первой буквы. Основной шрифт с ивритом/арабским (системный
        // Arial, встроенный `mono-cascadia`) склеивает строку в один прогон — результат
        // `bidi::visual` в этом семействе неверен, а `bidi::layout` (уровень `Galley`) отказывается
        // от строк, где прогон начат RTL-буквой (Ruling B8; ревью B9: с Cascadia 95 % случайных
        // смешанных строк — отказ, остальные сверены с оракулом). Ревью: раньше знал только README.
        #[cfg(feature = "bidi")]
        for (face, role) in [(&ui, "ui"), (&mono, "mono"), (&heading, "heading")] {
            if let Some(face) = face
                && let Some(script) = [('\u{5D0}', "Hebrew"), ('\u{627}', "Arabic")]
                    .into_iter()
                    .find(|&(c, _)| face.files.iter().any(|f| f.covers(c)))
                    .map(|(_, s)| s)
            {
                warnings.push(format!(
                    "the `{role}` font `{}` contains {script} letters: egui shapes a line in that \
                     family as one run, right to left when its first letter is RTL: \
                     `bidi::visual` misorders it and `bidi::layout` refuses such lines \
                     (`Outcome::Refused`, egui's own layout is drawn); keep a Latin-only font \
                     in this role and the RTL script as a fallback",
                    face.embedded.unwrap_or(face.key.as_str())
                ));
            }
        }

        let mut entries = Vec::new();
        let mut second_pass = Vec::new();
        for &i in &idx {
            let face = Arc::clone(&faces[i]);
            if keys[i].0 == 3 {
                // Первый проход — символы с emoji-видом по умолчанию (группа 3,
                // между CJK и символами), второй — остальное выше Latin-1.
                entries.push(Entry {
                    face: Arc::clone(&face),
                    filter: Filter::EmojiDefault,
                });
                second_pass.push(Entry {
                    face,
                    filter: Filter::AboveLatin1,
                });
            } else {
                entries.push(Entry {
                    face,
                    filter: Filter::Any,
                });
            }
        }
        // Эмодзи второго прохода — после символьных шрифтов.
        entries.extend(second_pass);
        let kana_first = entries
            .iter()
            .position(|e| e.face.embedded == Some("cjk-jp"));

        let mut config = Self {
            ui,
            mono,
            heading,
            entries,
            kana_first,
            system: spec.system_fallback,
            ui_sharpness: spec.ui_sharpness,
            mono_sharpness: spec.mono_sharpness,
            heading_sharpness: spec.heading_sharpness,
            primaries: Vec::new(),
            report: InstallReport::default(),
        };
        config.primaries = config.primary_inserts();
        config.report = config.make_report(set, warnings);
        Ok(config)
    }

    /// Основные шрифты для `Context::add_font`: Regular в `Proportional` и
    /// `Monospace` первыми.
    fn primary_inserts(&self) -> Vec<FontInsert> {
        let highest = |family: FontFamily| {
            vec![InsertFontFamily {
                family,
                priority: FontPriority::Highest,
            }]
        };
        let mut out = Vec::new();
        if let Some(face) = &self.ui {
            out.extend(face.insert(
                Style::Regular,
                highest(FontFamily::Proportional),
                Tweak::NONE,
                false,
                self.ui_sharpness,
            ));
        }
        if let Some(face) = &self.mono {
            out.extend(face.insert(
                Style::Regular,
                highest(FontFamily::Monospace),
                Tweak::NONE,
                true,
                self.mono_sharpness,
            ));
        }
        out
    }

    /// Положить основные шрифты первыми в чужие определения (без дублей имён).
    pub(crate) fn apply_primaries(&self, definitions: &mut FontDefinitions) {
        for insert in &self.primaries {
            for target in &insert.families {
                let chain = definitions
                    .families
                    .entry(target.family.clone())
                    .or_default();
                if !chain.contains(&insert.name) {
                    chain.insert(0, insert.name.clone());
                }
            }
            definitions
                .font_data
                .insert(insert.name.clone(), Arc::new(insert.data.clone()));
        }
    }

    /// Все основные шрифты уже в определениях egui. Без выделений памяти.
    fn primaries_in_place(&self, ctx: &Context) -> bool {
        if self.primaries.is_empty() {
            return true;
        }
        // До конца первого прохода у контекста может не быть `Fonts`
        // (`Context::fonts` тогда паникует): медленный путь, `add_font`
        // проверит имена сам.
        if ctx.cumulative_pass_nr() == 0 {
            return false;
        }
        ctx.fonts(|fonts| {
            let data = &fonts.definitions().font_data;
            self.primaries.iter().all(|p| data.contains_key(&p.name))
        })
    }

    fn report(&self, already_installed: bool) -> InstallReport {
        InstallReport {
            already_installed,
            ..self.report.clone()
        }
    }

    fn make_report(&self, set: &FontSet, warnings: Vec<String>) -> InstallReport {
        let mut installed = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        let mut embedded_bytes = 0;
        let mut external_bytes = 0;
        let faces = [
            (&self.ui, "ui"),
            (&self.mono, "mono"),
            (&self.heading, "heading"),
        ]
        .into_iter()
        .filter_map(|(f, role)| f.as_ref().map(|f| (f, role)))
        .chain(self.entries.iter().map(|e| (&e.face, "fallback")));
        for (face, role) in faces {
            if seen.contains(&face.key.as_str()) {
                continue;
            }
            seen.push(&face.key);
            if let Some(id) = face.embedded {
                installed.push(id.to_owned());
                embedded_bytes += face.bytes;
            } else {
                installed.push(format!("file:{role}"));
                external_bytes += face.bytes;
            }
        }
        let mut families = Vec::new();
        if self.ui.is_some() {
            families.push(FontFamily::Proportional);
        }
        if self.mono.is_some() {
            families.push(FontFamily::Monospace);
        }
        for (face, to_family) in [
            (&self.ui, ui_family as fn(Style) -> FontFamily),
            (&self.mono, mono_family),
        ] {
            if let Some(face) = face {
                families.extend(
                    [Style::Medium, Style::Bold, Style::Italic]
                        .into_iter()
                        .filter(|s| face.has(*s))
                        .map(to_family),
                );
            }
        }
        if self.heading.is_some() || self.ui.is_some() {
            families.push(heading_family());
        }
        let spec = set.spec();
        InstallReport {
            already_installed: false,
            installed: installed.into(),
            embedded_bytes,
            external_bytes,
            families: families.into(),
            system_fallback: spec.system_fallback,
            icons: spec.icons,
            warnings: warnings.into(),
        }
    }

    /// Шрифты именованных семейств egui: начертания и заголовок.
    fn named(&self, family: &FontFamily) -> Option<FontInsert> {
        let FontFamily::Name(name) = family else {
            return None;
        };
        let highest = vec![InsertFontFamily {
            family: family.clone(),
            priority: FontPriority::Highest,
        }];
        if &**name == HEADING {
            let (face, style) = match (&self.heading, &self.ui) {
                (Some(h), _) => (h, Style::Bold),
                (None, Some(u)) => (u, Style::Bold),
                (None, None) => return None,
            };
            return face.insert(style, highest, Tweak::NONE, false, self.heading_sharpness);
        }
        let (rest, face, mono, sharpness) = if let Some(rest) = name.strip_prefix(UI_PREFIX) {
            (rest, self.ui.as_ref()?, false, self.ui_sharpness)
        } else {
            let rest = name.strip_prefix(MONO_PREFIX)?;
            (rest, self.mono.as_ref()?, true, self.mono_sharpness)
        };
        let style = [Style::Medium, Style::Bold, Style::Italic]
            .into_iter()
            .find(|s| s.slug() == rest)?;
        face.has(style)
            .then(|| face.insert(style, highest, Tweak::NONE, mono, sharpness))?
    }

    /// Запасной шрифт для первого символа кластера. Поиск — без выделений
    /// памяти (готовые индексы cmap); выделяется только ответ.
    fn fallback_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let c = request.cluster.chars().next()?;
        let (mono, style) = match classify(request.family)? {
            Slot::Ui(s) => (false, s),
            Slot::Mono(s) => (true, s),
            Slot::Heading => (false, Style::Bold),
        };
        let kana = is_kana(c).then_some(self.kana_first).flatten();
        let order = kana
            .into_iter()
            .chain((0..self.entries.len()).filter(|i| Some(*i) != kana));
        for i in order {
            let entry = &self.entries[i];
            if !entry.filter.accepts(c) {
                continue;
            }
            let Some(file) = entry.face.pick(style) else {
                continue;
            };
            if !file.covers(c) {
                continue;
            }
            return entry.face.insert(
                style,
                vec![InsertFontFamily {
                    family: request.family.clone(),
                    priority: FontPriority::Lowest,
                }],
                entry.face.tweak,
                mono,
                Sharpness::Egui,
            );
        }
        None
    }
}

/// Какому набору принадлежит семейство egui.
enum Slot {
    Ui(Style),
    Mono(Style),
    Heading,
}

fn classify(family: &FontFamily) -> Option<Slot> {
    match family {
        FontFamily::Proportional => Some(Slot::Ui(Style::Regular)),
        FontFamily::Monospace => Some(Slot::Mono(Style::Regular)),
        FontFamily::Name(name) => {
            if &**name == HEADING {
                return Some(Slot::Heading);
            }
            let style = |rest: &str| {
                [Style::Medium, Style::Bold, Style::Italic]
                    .into_iter()
                    .find(|s| s.slug() == rest)
            };
            if let Some(rest) = name.strip_prefix(UI_PREFIX) {
                style(rest).map(Slot::Ui)
            } else if let Some(rest) = name.strip_prefix(MONO_PREFIX) {
                style(rest).map(Slot::Mono)
            } else {
                None
            }
        }
    }
}

/// Хирагана, катакана и их полуширинные формы.
fn is_kana(c: char) -> bool {
    matches!(u32::from(c), 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F)
}

// ---------------------------------------------------------------------------

struct Current {
    set: FontSet,
    config: Arc<Config>,
}

/// Основные шрифты, поставленные в очередь `add_font` (или положенные в
/// новые определения [`set_fonts`]) в проходе с номером `.0`.
type Queued = (u64, Vec<String>);

/// Состояние установки в контексте, общее для всех поколений провайдера.
struct Shared {
    /// Текущий набор и его конфигурация; пишет только `install`.
    state: RwLock<Current>,
    /// Поколение актуального провайдера. Провайдер сверяет его атомарно, без
    /// блокировок на пути запроса egui.
    generation: AtomicU64,
    /// egui применяет очередь шрифтов в начале следующего прохода и до тех
    /// пор не видит имён, поэтому второй `install` в том же проходе задвоил
    /// бы имя в цепочке семейства.
    queued: Mutex<Queued>,
    /// Прочитанные файлы приложения (R16).
    files: Mutex<FileCache>,
    #[cfg(feature = "system-fonts")]
    system: OnceLock<egui_system_font_provider::SystemFontProvider>,
}

impl Shared {
    fn new(set: FontSet, config: Arc<Config>, files: FileCache) -> Self {
        Self {
            state: RwLock::new(Current { set, config }),
            generation: AtomicU64::new(0),
            queued: Mutex::new((u64::MAX, Vec::new())),
            files: Mutex::new(files),
            #[cfg(feature = "system-fonts")]
            system: OnceLock::new(),
        }
    }

    /// Конфигурация, если `set` — текущий набор. Клон набора узнаётся по
    /// указателю, остальные сравниваются по значению; выделений нет.
    fn config_for(&self, set: &FontSet) -> Option<Arc<Config>> {
        let state = self.state.read().unwrap_or_else(|p| p.into_inner());
        (state.set == *set).then(|| Arc::clone(&state.config))
    }

    fn files(&self) -> MutexGuard<'_, FileCache> {
        self.files.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn queued(&self, pass: u64) -> MutexGuard<'_, Queued> {
        let mut queued = self.queued.lock().unwrap_or_else(|p| p.into_inner());
        if queued.0 != pass {
            *queued = (pass, Vec::new());
        }
        queued
    }

    /// Поставить в очередь `add_font` основные шрифты, ещё не поставленные в
    /// этом проходе (уже применённые egui отбросит сам).
    fn add_primaries(&self, ctx: &Context, config: &Config) {
        let mut queued = self.queued(ctx.cumulative_pass_nr());
        for insert in &config.primaries {
            if !queued.1.contains(&insert.name) {
                queued.1.push(insert.name.clone());
                ctx.add_font(insert.clone());
            }
        }
    }

    /// Возврат к прежнему набору (A → B → A): egui уже знает его шрифты,
    /// `add_font` такие имена пропускает, и первым остался бы шрифт B.
    /// Известные, но не первые в своём семействе поднимаются наверх.
    fn raise_primaries(&self, ctx: &Context, config: &Config) {
        // До первого прохода `Fonts` ещё нет — нет и прежних наборов.
        if ctx.cumulative_pass_nr() == 0 {
            return;
        }
        let raised = ctx.fonts(|fonts| {
            let known = fonts.definitions();
            let buried = |insert: &FontInsert| {
                known.font_data.contains_key(&insert.name)
                    && insert.families.iter().any(|target| {
                        known
                            .families
                            .get(&target.family)
                            .and_then(|chain| chain.first())
                            != Some(&insert.name)
                    })
            };
            if !config.primaries.iter().any(buried) {
                return None;
            }
            let mut definitions = known.clone();
            for insert in config.primaries.iter().filter(|i| buried(i)) {
                for target in &insert.families {
                    let chain = definitions
                        .families
                        .entry(target.family.clone())
                        .or_default();
                    chain.retain(|name| *name != insert.name);
                    chain.insert(0, insert.name.clone());
                }
            }
            Some(definitions)
        });
        if let Some(definitions) = raised {
            ctx.set_fonts(definitions);
        }
    }

    /// Отметить основные шрифты как уже положенные в определения этого прохода.
    fn mark_queued(&self, pass: u64, primaries: &[FontInsert]) {
        let mut queued = self.queued(pass);
        for insert in primaries {
            if !queued.1.contains(&insert.name) {
                queued.1.push(insert.name.clone());
            }
        }
    }

    /// Подменить конфигурацию; вернуть новое поколение.
    fn replace(&self, set: FontSet, config: Arc<Config>) -> u64 {
        let mut state = self.state.write().unwrap_or_else(|p| p.into_inner());
        state.set = set;
        state.config = config;
        // Под блокировкой записи: поколения идут в порядке замен.
        self.generation.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Начать перечисление системных шрифтов (фоновые потоки) один раз.
    fn start_system(&self) {
        #[cfg(feature = "system-fonts")]
        self.system
            .get_or_init(egui_system_font_provider::SystemFontProvider::new);
    }

    fn system_font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        #[cfg(feature = "system-fonts")]
        {
            self.system.get()?.font_for(request)
        }
        #[cfg(not(feature = "system-fonts"))]
        {
            let _ = request;
            None
        }
    }
}

/// Провайдер egui: именованные семейства и запасные шрифты по cmap. Каждое
/// поколение держит свою конфигурацию слабой ссылкой: устаревший провайдер
/// (egui провайдеры не удаляет) молчит и не держит в памяти прежний набор.
struct Provider {
    shared: Arc<Shared>,
    config: Weak<Config>,
    generation: u64,
}

impl Provider {
    /// Конфигурация, если это поколение ещё актуально: атомарное чтение и
    /// счётчик `Arc`, без блокировок.
    fn config(&self) -> Option<Arc<Config>> {
        if self.shared.generation.load(Ordering::Relaxed) != self.generation {
            return None;
        }
        self.config.upgrade()
    }
}

impl FontProvider for Provider {
    fn fonts_for_family(&self, family: &FontFamily) -> Vec<FontInsert> {
        self.config()
            .and_then(|c| c.named(family))
            .into_iter()
            .collect()
    }

    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let config = self.config()?;
        config.fallback_for(request).or_else(|| {
            config
                .system
                .then(|| self.shared.system_font_for(request))
                .flatten()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports, reason = "часть тестов видна только при фичах")]
    use crate::catalog::{Cjk, Emoji, Script, Symbols};

    fn build(set: &FontSet) -> Config {
        Config::build(set, &mut FileCache::default()).unwrap()
    }

    /// Таблица `Emoji_Presentation=Yes` в BMP: упорядочена, без пересечений,
    /// 60 кодпоинтов (`emoji-data.txt` Unicode 18.0); текстовые по умолчанию
    /// символы (`❤ ⚠ ↔ ☀ ✔`, стрелки, математика) в неё не входят.
    #[test]
    fn bmp_emoji_presentation_table_matches_unicode() {
        for [(_, a_hi), (b_lo, _)] in BMP_EMOJI_PRESENTATION.array_windows() {
            assert!(a_hi + 1 < *b_lo, "диапазоны слились или не по порядку");
        }
        let count: u32 = BMP_EMOJI_PRESENTATION
            .iter()
            .map(|(lo, hi)| {
                assert!(lo <= hi && *hi < 0x1_0000);
                hi - lo + 1
            })
            .sum();
        assert_eq!(count, 60);
        for c in [
            '⌚', '⏩', '⚡', '⚽', '⛔', '✅', '✨', '❌', '❓', '➕', '⬛', '⭐', '⭕',
        ] {
            assert!(is_bmp_emoji_presentation(c), "{c}");
        }
        for c in ['❤', '⚠', '↔', '→', '☀', '✔', '∑', '©', '#', '1', '\u{2B56}'] {
            assert!(!is_bmp_emoji_presentation(c), "{c}");
        }
    }

    /// R13: `⚡ ⭐ ✅` (emoji по умолчанию) — из emoji-шрифта раньше символьного;
    /// `❤` (текст по умолчанию), Брайль и стрелки — из символьного.
    #[cfg(all(feature = "emoji-mono", feature = "symbols", feature = "symbols2"))]
    #[test]
    fn emoji_presentation_goes_to_emoji_text_presentation_to_symbols() {
        let set = FontSet::new()
            .symbols([Symbols::Symbols, Symbols::Symbols2])
            .emoji(Emoji::Mono);
        let config = build(&set);
        let name = |c| ask(&config, c, &FontFamily::Proportional).unwrap().name;
        for c in ['⚡', '⭐', '⚽', '⌚'] {
            assert!(
                name(c).starts_with("egui-fonts:emoji-mono:"),
                "{c}: {}",
                name(c)
            );
        }
        for c in ['❤', '⠁'] {
            assert!(
                name(c).starts_with("egui-fonts:symbols2:"),
                "{c}: {}",
                name(c)
            );
        }
        assert!(
            name('←').starts_with("egui-fonts:symbols:"),
            "{}",
            name('←')
        );
    }

    fn ask(config: &Config, c: char, family: &FontFamily) -> Option<FontInsert> {
        let cluster = c.to_string();
        config.fallback_for(&FallbackRequest {
            cluster: &cluster,
            family,
        })
    }

    /// Замер (печать, не порог): цена запроса провайдера на промах по всем
    /// запасным (худший случай — символа нет ни в одной грани).
    #[test]
    fn provider_miss_cost() {
        let mut set = FontSet::new();
        for info in crate::catalog::catalog() {
            set = set.source(crate::Role::Fallback, FontSource::Embedded(info.id));
        }
        let config = build(&set);
        let n = 2000;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(ask(&config, '\u{0378}', &FontFamily::Proportional));
        }
        eprintln!(
            "provider miss over {} entries: {:?}/request",
            config.entries.len(),
            t0.elapsed() / n
        );
    }

    #[test]
    fn foreign_named_families_are_not_answered() {
        let config = build(&FontSet::new());
        let icons = FontFamily::Name("egui-icons".into());
        assert!(ask(&config, 'a', &icons).is_none());
        assert!(classify(&icons).is_none());
        assert!(classify(&heading_family()).is_some());
        assert!(config.named(&icons).is_none());
    }

    #[cfg(feature = "emoji-mono")]
    #[test]
    fn emoji_do_not_take_latin_1_from_the_primary_font() {
        let config = build(&FontSet::new().emoji(Emoji::Mono));
        for c in ['1', '#', '*', '©', '®'] {
            assert!(ask(&config, c, &FontFamily::Proportional).is_none(), "{c}");
        }
        assert!(ask(&config, '😀', &FontFamily::Proportional).is_some());
    }

    #[cfg(all(feature = "emoji-mono", feature = "symbols2"))]
    #[test]
    fn pictographs_go_to_emoji_before_symbol_fonts() {
        let set = FontSet::new()
            .symbols([Symbols::Symbols2])
            .emoji(Emoji::Mono);
        let config = build(&set);
        let name = |c| ask(&config, c, &FontFamily::Proportional).unwrap().name;
        assert!(name('😀').starts_with("egui-fonts:emoji-mono:"));
        // Символы BMP и Брайль — из символьного шрифта, а не из emoji.
        assert!(name('⠁').starts_with("egui-fonts:symbols2:"));
    }

    #[cfg(all(feature = "emoji-color", feature = "emoji-mono"))]
    #[test]
    fn several_emoji_fonts_warn_and_colour_wins() {
        let set = FontSet::new().emoji(Emoji::Mono).emoji(Emoji::Color);
        let config = build(&set);
        assert_eq!(
            config.report.warnings.len(),
            1,
            "{:?}",
            config.report.warnings
        );
        let name = ask(&config, '😀', &FontFamily::Proportional).unwrap().name;
        assert!(name.starts_with("egui-fonts:emoji-color:"), "{name}");
    }

    #[cfg(feature = "script-hebrew")]
    #[test]
    fn starting_tweak_depends_on_the_family_class() {
        let config = build(&FontSet::new().script(Script::Hebrew));
        let ui = ask(&config, 'ש', &FontFamily::Proportional).unwrap();
        let mono = ask(&config, 'ש', &FontFamily::Monospace).unwrap();
        assert_eq!(ui.data.tweak.y_offset_factor, -0.024);
        assert_eq!(mono.data.tweak.y_offset_factor, -0.028);
        assert_ne!(ui.name, mono.name, "разные поправки — разные имена граней");
        assert!(ui.name.ends_with(":u") && mono.name.ends_with(":m"));
        // Только на промах и только в запрошенное семейство, как Lowest.
        assert_eq!(ui.families.len(), 1);
        assert_eq!(ui.families[0].priority, FontPriority::Lowest);
        // Нет глифа — нет ответа.
        assert!(ask(&config, '你', &FontFamily::Proportional).is_none());
    }

    /// Значки egui-icons и `nerd` делят кодпоинты PUA: предупреждение в отчёте.
    #[cfg(all(feature = "icons", feature = "nerd"))]
    #[test]
    fn icons_with_nerd_warn_about_shared_private_use() {
        let both = build(&FontSet::new().symbol(Symbols::Nerd).icons(true));
        assert!(
            both.report.warnings.iter().any(|w| w.contains("nerd")),
            "{:?}",
            both.report.warnings
        );
        let nerd = build(&FontSet::new().symbol(Symbols::Nerd));
        assert!(nerd.report.warnings.is_empty());
    }

    /// Не обычный файл и файл больше 4 ГиБ отвергаются до чтения.
    #[test]
    fn non_regular_or_huge_files_are_refused_before_reading() {
        assert!(check_font_file(true, 1 << 20).is_ok());
        assert!(check_font_file(true, u64::from(u32::MAX)).is_ok());
        let huge = check_font_file(true, u64::from(u32::MAX) + 1).unwrap_err();
        assert_eq!(huge.kind(), std::io::ErrorKind::InvalidInput);
        let dir = check_font_file(false, 0).unwrap_err();
        assert_eq!(dir.kind(), std::io::ErrorKind::InvalidInput);
        // Каталог по-настоящему: ошибка Io с причиной, а не чтение.
        let err = FileCache::default()
            .load(Path::new(env!("CARGO_MANIFEST_DIR")))
            .err()
            .expect("каталог не шрифт");
        assert!(
            matches!(&err, FontError::Io { source, .. } if source.kind() == std::io::ErrorKind::InvalidInput),
            "{err}"
        );
    }

    /// Кеш файлов не держит байты, которыми больше никто не пользуется:
    /// листание A, B, C оставляет в кеше только последний; файл, чьи байты ещё
    /// у кого-то (набор, egui), остаётся и не перечитывается.
    #[test]
    fn file_cache_forgets_files_nobody_uses() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let a = dir.join("noto-sans-armenian/NotoSansArmenian-Regular.ttf");
        let b = dir.join("noto-sans-georgian/NotoSansGeorgian-Regular.ttf");
        let c = dir.join("noto-sans-tamil/NotoSansTamil-Regular.ttf");
        let mut cache = FileCache::default();
        let (held_a, ..) = cache.load(&a).unwrap();
        drop(cache.load(&b).unwrap());
        drop(cache.load(&c).unwrap());
        let paths: Vec<_> = cache.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(paths, [a.clone(), c.clone()], "B никто не держит — забыт");
        // A держит вызывающий: попадание в кеш, тот же `Arc`.
        let (again, ..) = cache.load(&a).unwrap();
        assert!(Arc::ptr_eq(&held_a, &again));
    }

    #[cfg(all(feature = "cjk-sc", feature = "cjk-jp"))]
    #[test]
    fn han_region_is_explicit_or_warned() {
        let name = |config: &Config, c| ask(config, c, &FontFamily::Proportional).unwrap().name;
        // Без han: порядок каталога (sc раньше jp), предупреждение.
        let both = build(&FontSet::new().cjk(Cjk::Jp).cjk(Cjk::Sc));
        assert_eq!(both.report.warnings.len(), 1, "{:?}", both.report.warnings);
        assert!(name(&both, '日').starts_with("egui-fonts:cjk-sc:"));
        // Кана — из японского региона при любом порядке.
        assert!(name(&both, 'こ').starts_with("egui-fonts:cjk-jp:"));
        // С han: выбранный регион, без предупреждения.
        let jp = build(&FontSet::new().cjk(Cjk::Sc).han(Cjk::Jp));
        assert!(jp.report.warnings.is_empty());
        assert!(name(&jp, '日').starts_with("egui-fonts:cjk-jp:"));
        // Один регион — не предупреждение.
        let one = build(&FontSet::new().cjk(Cjk::Sc));
        assert!(one.report.warnings.is_empty());
    }
}
