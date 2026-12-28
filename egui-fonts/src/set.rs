//! `FontSet` — описание того, какие шрифты нужны приложению.

use std::path::PathBuf;
use std::sync::Arc;

use crate::catalog::{Cjk, Emoji, MonoFont, Script, Symbols, UiFont, lookup};
use crate::error::FontError;
use crate::install::{Config, FileCache};
use crate::sharpness::Sharpness;
use crate::source::FontSource;

/// Роль шрифта, поданного как [`FontSource`] (`file`, `bytes`, `source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Role {
    /// Основной пропорциональный шрифт (`FontFamily::Proportional`).
    Ui,
    /// Основной моноширинный (`FontFamily::Monospace`).
    Mono,
    /// Шрифт заголовков: именованное семейство [`heading_family`](crate::heading_family).
    Heading,
    /// Запасной шрифт: спрашивается только для символа, которого нет в
    /// основных; ставится раньше встроенных запасных (приложение знает лучше).
    Fallback,
}

/// Набор шрифтов приложения: builder без побочных эффектов. Ничего не читает
/// и не меняет, пока его не передали в [`install`](crate::install).
///
/// Типизированные методы принимают перечисления [`UiFont`], [`MonoFont`],
/// [`Script`], [`Cjk`], [`Symbols`], [`Emoji`], у которых есть только варианты
/// включённых фич: выбор не включённого шрифта не компилируется.
///
/// Клон дешёвый (общий `Arc`), сравнение клонов — O(1) по указателю: так
/// повторный `install` того же набора (хоть каждый кадр) не обходит его
/// содержимое. Равные наборы, собранные заново, сравниваются по значению,
/// без выделений памяти.
#[derive(Clone, Debug, Default)]
pub struct FontSet {
    spec: Arc<Spec>,
}

/// Содержимое [`FontSet`] (за `Arc`: клоны набора делят его).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spec {
    pub(crate) ui: Option<FontSource>,
    pub(crate) mono: Option<FontSource>,
    pub(crate) heading: Option<FontSource>,
    /// Запасные в порядке добавления (дубликаты отбрасываются).
    pub(crate) fallbacks: Vec<FontSource>,
    /// Какой регион CJK первым отвечает за общие ханьцзы.
    pub(crate) han: Option<Cjk>,
    pub(crate) system_fallback: bool,
    pub(crate) icons: bool,
    pub(crate) ui_sharpness: Sharpness,
    pub(crate) mono_sharpness: Sharpness,
    pub(crate) heading_sharpness: Sharpness,
}

impl PartialEq for FontSet {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.spec, &other.spec) || self.spec == other.spec
    }
}

impl Eq for FontSet {}

impl FontSet {
    /// Пустой набор: `install` ничего не добавит, кроме провайдера.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Содержимое набора для чтения.
    pub(crate) fn spec(&self) -> &Spec {
        &self.spec
    }

    /// Содержимое для изменения: общий с клонами `Arc` копируется (copy-on-write).
    fn spec_mut(&mut self) -> &mut Spec {
        Arc::make_mut(&mut self.spec)
    }

    /// Основной шрифт интерфейса (первым в `Proportional`).
    #[must_use]
    pub fn ui(mut self, font: UiFont) -> Self {
        self.spec_mut().ui = Some(font.into());
        self
    }

    /// Основной моноширинный шрифт (первым в `Monospace`).
    #[must_use]
    pub fn mono(mut self, font: MonoFont) -> Self {
        self.spec_mut().mono = Some(font.into());
        self
    }

    /// Шрифт заголовков: жирное начертание (или обычное, если жирного нет)
    /// в семействе [`heading_family`](crate::heading_family). Без вызова
    /// семейство строится из жирного начертания шрифта интерфейса.
    #[must_use]
    pub fn heading(mut self, font: UiFont) -> Self {
        self.spec_mut().heading = Some(font.into());
        self
    }

    /// Подгонка букв к пикселям для роли: свои значения у текста окна, листинга
    /// и заголовков. По умолчанию [`Sharpness::Egui`] (вид не меняется).
    /// `Role::Fallback` не настраивается: запасные шрифты остаются как в egui.
    ///
    /// Набор с другим значением — другой набор: чтобы сменить подгонку на
    /// лету (настройка, новый масштаб экрана), вызовите [`install`](crate::install)
    /// ещё раз. Настройка действует на весь контекст, а не на отдельное окно.
    #[must_use]
    pub fn sharpness(mut self, role: Role, sharpness: Sharpness) -> Self {
        match role {
            Role::Ui => self.spec_mut().ui_sharpness = sharpness,
            Role::Mono => self.spec_mut().mono_sharpness = sharpness,
            Role::Heading => self.spec_mut().heading_sharpness = sharpness,
            Role::Fallback => {}
        }
        self
    }

    /// Письменности: запасные шрифты, подключаемые по первому символу.
    #[must_use]
    pub fn scripts(mut self, scripts: impl IntoIterator<Item = Script>) -> Self {
        for script in scripts {
            self.push_fallback(script.into());
        }
        self
    }

    /// Одна письменность, см. [`Self::scripts`].
    #[must_use]
    pub fn script(self, script: Script) -> Self {
        self.scripts([script])
    }

    /// Регион CJK (можно несколько: кана — из японского, хангыль — из корейского,
    /// общие ханьцзы — из региона [`Self::han`] или первого по порядку каталога).
    #[must_use]
    pub fn cjk(mut self, cjk: Cjk) -> Self {
        self.push_fallback(cjk.into());
        self
    }

    /// Регион, чей рисунок ханьцзы побеждает, когда выбрано несколько регионов
    /// (одновременно выбирает его, как [`Self::cjk`]). Без вызова при двух и
    /// более регионах первый в порядке каталога (sc, tc, jp, kr) побеждает, а
    /// `InstallReport::warnings` это сообщает.
    #[must_use]
    pub fn han(mut self, cjk: Cjk) -> Self {
        self.push_fallback(cjk.into());
        self.spec_mut().han = Some(cjk);
        self
    }

    /// Emoji. Если выбрано несколько, отвечает первый по приоритету: цветные
    /// с флагами, цветные, монохромные (остальные — в предупреждения).
    #[must_use]
    pub fn emoji(mut self, emoji: Emoji) -> Self {
        self.push_fallback(emoji.into());
        self
    }

    /// Символы, математика, значки разработчика.
    #[must_use]
    pub fn symbols(mut self, symbols: impl IntoIterator<Item = Symbols>) -> Self {
        for s in symbols {
            self.push_fallback(s.into());
        }
        self
    }

    /// Один набор символов, см. [`Self::symbols`].
    #[must_use]
    pub fn symbol(self, symbols: Symbols) -> Self {
        self.symbols([symbols])
    }

    /// Системный источник (`egui_system_font_provider`, fontique) после
    /// всех наших шрифтов: отвечает за то, чего нет у нас (полный CJK, редкие
    /// письма). Нужна фича `system-fonts`, иначе `install` вернёт `NotCompiledIn`.
    /// Не включайте одновременно с `egui_host::fonts::install` — будет два
    /// системных провайдера.
    #[must_use]
    pub fn system_fallback(mut self, on: bool) -> Self {
        self.spec_mut().system_fallback = on;
        self
    }

    /// Подключить провайдер значков `egui-icons` (без дубля шрифта). Нужна
    /// фича `icons`, иначе `install` вернёт `NotCompiledIn`.
    #[must_use]
    pub fn icons(mut self, on: bool) -> Self {
        self.spec_mut().icons = on;
        self
    }

    /// Файл шрифта приложения для роли. Читается синхронно в `install`;
    /// ошибка чтения или разбора — `Err`, контекст не меняется.
    #[must_use]
    pub fn file(self, role: Role, path: impl Into<PathBuf>) -> Self {
        self.source(role, FontSource::File(path.into()))
    }

    /// Байты шрифта приложения для роли.
    #[must_use]
    pub fn bytes(self, role: Role, bytes: impl Into<Arc<[u8]>>) -> Self {
        self.source(role, FontSource::Bytes(bytes.into()))
    }

    /// Статические байты шрифта (`include_bytes!`) для роли, без копирования.
    #[must_use]
    pub fn static_bytes(self, role: Role, bytes: &'static [u8]) -> Self {
        self.source(role, FontSource::Static(bytes))
    }

    /// Любой источник для роли; `Fallback` добавляет, остальные заменяют.
    #[must_use]
    pub fn source(mut self, role: Role, source: FontSource) -> Self {
        match role {
            Role::Ui => self.spec_mut().ui = Some(source),
            Role::Mono => self.spec_mut().mono = Some(source),
            Role::Heading => self.spec_mut().heading = Some(source),
            Role::Fallback => self.push_fallback(source),
        }
        self
    }

    fn push_fallback(&mut self, source: FontSource) {
        if !self.spec.fallbacks.contains(&source) {
            self.spec_mut().fallbacks.push(source);
        }
    }

    /// Сколько байт встроенных файлов подключает набор (без файлов и байт
    /// приложения, без дублей). Неизвестные `id` не считаются.
    #[must_use]
    pub fn embedded_bytes(&self) -> usize {
        let mut seen: Vec<&str> = Vec::new();
        let mut sum = 0;
        let spec = &*self.spec;
        let sources = [&spec.ui, &spec.mono, &spec.heading]
            .into_iter()
            .flatten()
            .chain(&spec.fallbacks);
        for source in sources {
            if let FontSource::Embedded(id) = source
                && !seen.contains(id)
                && let Some(info) = lookup(id)
            {
                seen.push(id);
                sum += info.embedded_bytes;
            }
        }
        sum
    }

    /// Положить основные шрифты (UI, моноширинный) первыми в семейства чужого
    /// `FontDefinitions` — для определений, собираемых без `Context`. С
    /// контекстом берите [`set_fonts`](crate::set_fonts): он делает то же,
    /// вызывает `Context::set_fonts` и ставит провайдер одним шагом, тогда как
    /// `apply_to` + `Context::set_fonts` + `install` в проходе, где текст уже
    /// раскладывался, оставляют имя основного шрифта в цепочке дважды
    /// (безвредно). Запасные и именованные семейства даёт провайдер `install`.
    ///
    /// # Errors
    ///
    /// Как [`install`](crate::install): файл не прочитан, байты не разобраны,
    /// шрифт не скомпилирован.
    pub fn apply_to(&self, definitions: &mut egui::FontDefinitions) -> Result<(), FontError> {
        Config::build(self, &mut FileCache::default())?.apply_primaries(definitions);
        Ok(())
    }
}
