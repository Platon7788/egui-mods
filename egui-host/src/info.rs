//! Информационные типы хоста: состояние присутствия, сведения о GPU, счётчики.

use std::time::Duration;

/// Состояние окна с точки зрения темпа кадров.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Presence {
    /// Окно в фокусе.
    #[default]
    Focused,
    /// Окно видно, но без фокуса.
    Background,
    /// Окно скрыто (свёрнуто / в трее).
    Hidden,
    /// Рендер неисправен, кадры не рисуются.
    Broken,
}

/// Класс выбранного адаптера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuTier {
    /// Аппаратный адаптер.
    Hardware,
    /// Программный WARP.
    Warp,
}

/// Сведения о GPU после инициализации.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    /// Имя бэкенда wgpu.
    pub backend: &'static str,
    /// Имя адаптера.
    pub adapter: String,
    /// Класс адаптера.
    pub tier: GpuTier,
    /// Время инициализации.
    pub init: Duration,
}

impl Default for GpuInfo {
    fn default() -> Self {
        Self {
            backend: "none",
            adapter: String::new(),
            tier: GpuTier::Hardware,
            init: Duration::ZERO,
        }
    }
}

/// Счётчики и тайминги хоста.
#[derive(Debug, Clone)]
pub struct HostStats {
    /// Кадров нарисовано.
    pub frames: u64,
    /// Пачек пробуждений обработано.
    pub wakes: u64,
    /// Сообщений Win32 отправлено.
    pub posted: u64,
    /// Холостых пробуждений по сроку без кадра и без фоновой работы.
    pub timer_wakes: u64,
    /// Кадров пропущено из-за ошибок поверхности.
    pub skipped: u64,
    /// Запусков фоновой работы.
    pub background_runs: u64,
    /// Длительность фазы получения кадра поверхности (последний кадр).
    pub acquire: Duration,
    /// Длительность фазы построения UI (последний кадр).
    pub ui: Duration,
    /// Длительность фазы тесселяции (последний кадр).
    pub tessellate: Duration,
    /// Длительность фазы GPU (последний кадр).
    pub gpu: Duration,
    /// Текущее состояние присутствия.
    pub presence: Presence,
    /// Период обновления монитора.
    pub refresh: Duration,
}

impl Default for HostStats {
    fn default() -> Self {
        Self {
            frames: 0,
            wakes: 0,
            posted: 0,
            timer_wakes: 0,
            skipped: 0,
            background_runs: 0,
            acquire: Duration::ZERO,
            ui: Duration::ZERO,
            tessellate: Duration::ZERO,
            gpu: Duration::ZERO,
            presence: Presence::Focused,
            refresh: Duration::from_micros(16_667),
        }
    }
}
