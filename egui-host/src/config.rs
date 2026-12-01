//! Конфигурация хоста: окно, рамка, трей, темп кадров, GPU, иконка.

use std::fmt;
use std::io::Cursor;
use std::time::Duration;

/// Ошибка создания иконки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconError {
    /// Размер буфера не равен `w*h*4` или сторона нулевая.
    BadSize,
    /// Не удалось разобрать `.ico`.
    Decode(String),
    /// В `.ico` нет подходящих кадров.
    Empty,
}

impl fmt::Display for IconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadSize => f.write_str("неверный размер RGBA-буфера иконки"),
            Self::Decode(e) => write!(f, "ошибка разбора .ico: {e}"),
            Self::Empty => f.write_str("в .ico нет подходящих кадров"),
        }
    }
}

impl std::error::Error for IconError {}

/// Иконка окна/трея в формате RGBA8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub(crate) rgba: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Icon {
    /// Иконка из сырых RGBA-байт.
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> Result<Self, IconError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if width == 0 || height == 0 || expected != Some(rgba.len()) {
            return Err(IconError::BadSize);
        }
        Ok(Self {
            rgba,
            width,
            height,
        })
    }

    /// Иконка из `.ico`: берётся кадр наибольшей площади со стороной не более 256.
    /// Записи, которые не удалось декодировать, пропускаются.
    pub fn from_ico(bytes: &[u8]) -> Result<Self, IconError> {
        let dir =
            ico::IconDir::read(Cursor::new(bytes)).map_err(|e| IconError::Decode(e.to_string()))?;
        let mut best: Option<ico::IconImage> = None;
        let mut last_err: Option<String> = None;
        let mut decoded_any = false;
        for entry in dir.entries() {
            let img = match entry.decode() {
                Ok(img) => img,
                Err(e) => {
                    last_err = Some(e.to_string());
                    continue;
                }
            };
            decoded_any = true;
            if img.width() > 256 || img.height() > 256 {
                continue;
            }
            let area = |i: &ico::IconImage| u64::from(i.width()) * u64::from(i.height());
            if best.as_ref().is_none_or(|b| area(&img) > area(b)) {
                best = Some(img);
            }
        }
        match (best, decoded_any, last_err) {
            (Some(img), _, _) => {
                Self::from_rgba(img.rgba_data().to_vec(), img.width(), img.height())
            }
            (None, false, Some(e)) => Err(IconError::Decode(e)),
            (None, _, _) => Err(IconError::Empty),
        }
    }

    /// Ширина в пикселях.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Высота в пикселях.
    pub fn height(&self) -> u32 {
        self.height
    }
}

/// Оформление окна без системных декораций.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeConfig {
    /// Системная тень вокруг окна без декораций (DWM). У прозрачного окна
    /// (`HostConfig::transparent`) не включается: тень, если нужна, рисует
    /// приложение.
    pub shadow: bool,
    /// Тёмный режим системных элементов окна (`DWMWA_USE_IMMERSIVE_DARK_MODE`).
    pub dark_mode: bool,
    /// Скруглённые углы окна Windows 11 (`DWMWCP_ROUND`).
    pub round_corners: bool,
}

impl Default for ChromeConfig {
    fn default() -> Self {
        Self {
            shadow: true,
            dark_mode: true,
            round_corners: true,
        }
    }
}

/// Темп кадров.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacingConfig {
    /// Интервал кадров в фоне. Если прибавление пола к последнему кадру
    /// не представимо как `Instant` (например, `Duration::MAX`), фоновые
    /// кадры после него не планируются; это не превращается в ранний retry.
    /// Отложенный абсолютный срок сохраняется для возврата обычного пола.
    pub background_interval: Duration,
}

impl Default for PacingConfig {
    fn default() -> Self {
        Self {
            background_interval: Duration::from_micros(33_333),
        }
    }
}

/// Предпочтение при выборе адаптера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuPower {
    /// Предпочесть энергоэффективный адаптер (встроенный GPU).
    LowPower,
    /// Предпочесть производительный адаптер (дискретный GPU).
    HighPerformance,
}

/// Настройки GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuConfig {
    /// Предпочтение при выборе адаптера.
    pub power: GpuPower,
    /// Разрешить программный WARP, если нет аппаратного адаптера.
    pub allow_warp: bool,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            power: GpuPower::LowPower,
            allow_warp: true,
        }
    }
}

/// Когда показывать значок в трее.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMode {
    /// Значок живёт всё время работы хоста.
    Always,
    /// Значок создаётся, когда окно прячется в трей, и удаляется при показе.
    OnHide,
}

/// Настройки трея.
///
/// `egui-host` владеет общепроцессными обработчиками `TrayIconEvent` и
/// `MenuEvent` (`OnceCell` в `tray-icon`/`muda`). Приложение не должно ставить
/// свои обработчики, пользоваться `receiver()`, а также создавать собственные
/// значки трея и меню `muda` до `Host::new`: чужое событие до установки
/// фиксирует обработчик как `None`. События меню с чужими id отбрасываются.
#[derive(Debug, Clone)]
pub struct TrayConfig {
    /// Отдельная иконка трея; `None` — использовать иконку окна.
    pub icon: Option<Icon>,
    /// Когда показывать значок.
    pub mode: TrayMode,
    /// Подсказка при наведении на значок.
    pub tooltip: String,
    /// Подпись пункта меню «показать окно».
    pub restore_label: String,
    /// Подпись пункта меню «выход».
    pub quit_label: String,
    /// Пункт «Выход» трея: `true` (по умолчанию) — окно восстанавливается и
    /// решает `HostApp::on_close_requested`; `false` — выход сразу, без показа
    /// окна и без `on_close_requested` (`on_exit` при этом вызывается). При
    /// `false` «Выход» завершает работу и при открытом подтверждении закрытия
    /// (`Pending`): подтверждение отбрасывается, `on_exit` вызывается.
    pub quit_confirms: bool,
}

impl TrayConfig {
    /// Трей с подписями меню по умолчанию («Показать» / «Выход»).
    #[must_use]
    pub fn new(mode: TrayMode, tooltip: impl Into<String>) -> Self {
        Self {
            mode,
            icon: None,
            tooltip: tooltip.into(),
            restore_label: "Показать".into(),
            quit_label: "Выход".into(),
            quit_confirms: true,
        }
    }

    /// Задаёт отдельную иконку трея, не меняя иконку окна.
    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Задаёт [`TrayConfig::quit_confirms`].
    #[must_use]
    pub fn quit_confirms(mut self, v: bool) -> Self {
        self.quit_confirms = v;
        self
    }
}

/// Полная конфигурация хоста.
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// Заголовок окна.
    pub title: String,
    /// Иконка окна; также используется треем, если `TrayConfig::icon` не задана.
    pub icon: Option<Icon>,
    /// Начальный размер клиентской области, логические пиксели.
    pub size: egui::Vec2,
    /// Минимальный размер клиентской области (`min_inner_size`), логические
    /// пиксели.
    pub min_size: Option<egui::Vec2>,
    /// Можно ли менять размер окна.
    pub resizable: bool,
    /// Прозрачный фон окна.
    pub transparent: bool,
    /// Цвет очистки кадра.
    pub clear_color: egui::Color32,
    /// Оформление рамки.
    pub chrome: ChromeConfig,
    /// Трей; `None` — без значка. Владение глобальными обработчиками событий —
    /// см. [`TrayConfig`].
    pub tray: Option<TrayConfig>,
    /// Темп кадров.
    pub pacing: PacingConfig,
    /// Настройки GPU.
    pub gpu: GpuConfig,
    /// Набор шрифтов `egui-fonts` (фича `fonts`): ставится в контекст один раз
    /// до `create` и первого кадра; `None` — хост шрифтов не трогает.
    #[cfg(feature = "fonts")]
    pub fonts: Option<egui_fonts::FontSet>,
}

impl HostConfig {
    /// Конфигурация по умолчанию с заданным заголовком.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            icon: None,
            size: egui::vec2(480.0, 360.0),
            min_size: None,
            resizable: true,
            transparent: false,
            clear_color: egui::Color32::from_rgb(12, 16, 22),
            chrome: ChromeConfig::default(),
            tray: None,
            pacing: PacingConfig::default(),
            gpu: GpuConfig::default(),
            #[cfg(feature = "fonts")]
            fonts: None,
        }
    }

    /// Задаёт заголовок окна.
    #[must_use]
    pub fn title(mut self, v: impl Into<String>) -> Self {
        self.title = v.into();
        self
    }
    /// Задаёт иконку окна и трея.
    #[must_use]
    pub fn icon(mut self, v: Icon) -> Self {
        self.icon = Some(v);
        self
    }
    /// Задаёт начальный размер клиентской области (логические пиксели).
    #[must_use]
    pub fn size(mut self, v: egui::Vec2) -> Self {
        self.size = v;
        self
    }
    /// Задаёт минимальный размер клиентской области (логические пиксели).
    #[must_use]
    pub fn min_size(mut self, v: egui::Vec2) -> Self {
        self.min_size = Some(v);
        self
    }
    /// Разрешает или запрещает менять размер окна.
    #[must_use]
    pub fn resizable(mut self, v: bool) -> Self {
        self.resizable = v;
        self
    }
    /// Включает прозрачный фон окна (презентация через DirectComposition).
    #[must_use]
    pub fn transparent(mut self, v: bool) -> Self {
        self.transparent = v;
        self
    }
    /// Задаёт цвет очистки кадра.
    #[must_use]
    pub fn clear_color(mut self, v: egui::Color32) -> Self {
        self.clear_color = v;
        self
    }
    /// Задаёт оформление рамки.
    #[must_use]
    pub fn chrome(mut self, v: ChromeConfig) -> Self {
        self.chrome = v;
        self
    }
    /// Включает трей с заданными настройками.
    #[must_use]
    pub fn tray(mut self, v: TrayConfig) -> Self {
        self.tray = Some(v);
        self
    }
    /// Задаёт темп кадров.
    #[must_use]
    pub fn pacing(mut self, v: PacingConfig) -> Self {
        self.pacing = v;
        self
    }
    /// Задаёт настройки GPU.
    #[must_use]
    pub fn gpu(mut self, v: GpuConfig) -> Self {
        self.gpu = v;
        self
    }
    /// Задаёт набор шрифтов `egui-fonts` (фича `fonts`).
    ///
    /// `Host::run` вызывает `egui_fonts::install` один раз на контекст, до
    /// `create` и первого кадра. Ошибка установки (файл не прочитан, шрифт не
    /// скомпилирован) не останавливает запуск: она пишется в `tracing::error!`,
    /// окно работает со шрифтами egui по умолчанию. Отчёт или ошибку получает
    /// `create` — `CreationContext::fonts`: приложение, которому шрифт
    /// обязателен, решает само.
    ///
    /// Не сочетайте `FontSet::system_fallback(true)` с `egui_host::fonts::install`
    /// (фича `system-fonts`): будет два системных провайдера. Хост сам системные
    /// шрифты не ставит, поэтому достаточно выбрать один способ.
    #[cfg(feature = "fonts")]
    #[must_use]
    pub fn fonts(mut self, v: egui_fonts::FontSet) -> Self {
        self.fonts = Some(v);
        self
    }
}

/// Ставит набор шрифтов в контекст; ошибка — в журнал, запуск продолжается.
/// Итог возвращается для `CreationContext::fonts`.
#[cfg(feature = "fonts")]
pub(crate) fn install_fonts(
    ctx: &egui::Context,
    set: &egui_fonts::FontSet,
) -> Result<egui_fonts::InstallReport, egui_fonts::FontError> {
    let result = egui_fonts::install(ctx, set);
    match &result {
        Ok(report) => {
            for warning in report.warnings.iter() {
                tracing::warn!("egui-fonts: {warning}");
            }
            tracing::debug!(
                "egui-fonts: поставлено {} шрифтов, встроено {} байт",
                report.installed.len(),
                report.embedded_bytes
            );
        }
        Err(e) => tracing::error!("egui-fonts: набор шрифтов не установлен: {e}"),
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = HostConfig::new("x");
        assert_eq!(c.pacing.background_interval, Duration::from_micros(33_333));
        assert_eq!(c.gpu.power, GpuPower::LowPower);
        assert!(
            c.gpu.allow_warp && c.chrome.shadow && c.chrome.dark_mode && c.chrome.round_corners
        );
        assert!(c.tray.is_none() && !c.transparent && c.resizable);
    }

    #[cfg(feature = "fonts")]
    #[test]
    fn fonts_config_installs_once_without_errors() {
        use egui_fonts::FontSet;
        let set = FontSet::new();
        let c = HostConfig::new("x").fonts(set.clone());
        assert_eq!(c.fonts.as_ref(), Some(&set));
        assert!(HostConfig::new("x").fonts.is_none());
        let ctx = egui::Context::default();
        let first = install_fonts(&ctx, c.fonts.as_ref().unwrap()).unwrap();
        assert!(!first.already_installed);
        // Хост поставил набор: повторный `install` того же набора — без эффекта.
        assert!(egui_fonts::install(&ctx, &set).unwrap().already_installed);
        // Ошибка установки возвращается значением (для `CreationContext::fonts`),
        // а не теряется в журнале; контекст не тронут.
        let missing = FontSet::new().file(egui_fonts::Role::Ui, "no/such/font.ttf");
        assert!(matches!(
            install_fonts(&egui::Context::default(), &missing),
            Err(egui_fonts::FontError::Io { .. })
        ));
    }

    #[test]
    fn rgba_icon_checks_size() {
        assert!(Icon::from_rgba(vec![0; 16], 2, 2).is_ok());
        assert!(matches!(
            Icon::from_rgba(vec![0; 15], 2, 2),
            Err(IconError::BadSize)
        ));
        assert!(matches!(
            Icon::from_rgba(vec![], 0, 0),
            Err(IconError::BadSize)
        ));
    }

    #[test]
    fn ico_picks_largest_frame_up_to_256() {
        let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
        for side in [16u32, 32, 48] {
            let img =
                ico::IconImage::from_rgba_data(side, side, vec![255; (side * side * 4) as usize]);
            dir.add_entry(ico::IconDirEntry::encode(&img).unwrap());
        }
        let mut bytes = Vec::new();
        dir.write(&mut bytes).unwrap();
        let icon = Icon::from_ico(&bytes).unwrap();
        assert_eq!((icon.width(), icon.height()), (48, 48));
        assert!(matches!(Icon::from_ico(b"junk"), Err(IconError::Decode(_))));
    }

    fn ico_bytes(sides: &[u32]) -> Vec<u8> {
        let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
        for &side in sides {
            let img =
                ico::IconImage::from_rgba_data(side, side, vec![255; (side * side * 4) as usize]);
            dir.add_entry(ico::IconDirEntry::encode(&img).unwrap());
        }
        let mut bytes = Vec::new();
        dir.write(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn ico_ignores_frames_over_256() {
        let icon = Icon::from_ico(&ico_bytes(&[16, 32, 48, 512])).unwrap();
        assert_eq!((icon.width(), icon.height()), (48, 48));
        assert!(matches!(
            Icon::from_ico(&ico_bytes(&[512])),
            Err(IconError::Empty)
        ));
    }

    #[test]
    fn ico_skips_corrupt_entries() {
        let mut bytes = ico_bytes(&[16, 32]);
        // Запись каталога: 6 байт заголовка + 16 на запись; размер данных — смещение 8,
        // смещение данных — 12. Портим данные первой записи (16x16).
        let size = u32::from_le_bytes(bytes[14..18].try_into().unwrap()) as usize;
        let off = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
        bytes[off..off + size].fill(0xFF);
        let icon = Icon::from_ico(&bytes).unwrap();
        assert_eq!((icon.width(), icon.height()), (32, 32));
        // Все записи битые и ни одна не подошла -> Decode.
        let mut all = ico_bytes(&[16]);
        let size = u32::from_le_bytes(all[14..18].try_into().unwrap()) as usize;
        let off = u32::from_le_bytes(all[18..22].try_into().unwrap()) as usize;
        all[off..off + size].fill(0xFF);
        assert!(matches!(Icon::from_ico(&all), Err(IconError::Decode(_))));
    }
}
