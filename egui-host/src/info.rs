//! Информационные типы хоста: состояние присутствия, сведения о GPU, счётчики.

use std::sync::Arc;
use std::time::Duration;

/// Состояние окна с точки зрения темпа кадров.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// Окно в фокусе.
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
    /// Имя адаптера. `Arc<str>`: снимок состояния окна копируется на каждом
    /// кадре, и копия не должна выделять память.
    pub adapter: Arc<str>,
    /// Класс адаптера.
    pub tier: GpuTier,
    /// Время инициализации.
    pub init: Duration,
}

impl Default for GpuInfo {
    fn default() -> Self {
        Self {
            backend: "none",
            adapter: Arc::from(""),
            tier: GpuTier::Hardware,
            init: Duration::ZERO,
        }
    }
}

/// Причина кадра: почему был запрошен срок, по которому он нарисован.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameCause {
    Input,
    Wake,
    EguiRepaint,
    Animation,
    OsRedraw,
    Resize,
    Focus,
    Show,
    Retry,
    Other,
}

/// Сколько кадров нарисовано по каждой причине (сумма равна `HostStats::frames`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameCauses {
    /// Ввод пользователя (мышь, клавиатура, прочие события окна с `repaint`).
    pub input: u64,
    /// Пробуждение из потока (`Waker`, `Sender`, `Published`) или срок `wake_after`.
    pub wake: u64,
    /// Продолжение, которого попросил сам egui (`repaint_delay` < MAX).
    pub egui_repaint: u64,
    /// Непрерывная анимация приложения (`HostApp::animation`).
    pub animation: u64,
    /// `RedrawRequested` от ОС (`WM_PAINT`), который хост сам не запрашивал.
    pub os_redraw: u64,
    /// Изменение размера или масштаба окна.
    pub resize: u64,
    /// Смена фокуса.
    pub focus: u64,
    /// Показ окна: возврат из трея, свёрнутого состояния, блокировки сеанса.
    pub show: u64,
    /// Повтор после неудачного захвата поверхности.
    pub retry: u64,
    /// Прочее: первый кадр и нераспознанные запросы.
    pub other: u64,
}

impl FrameCauses {
    pub(crate) fn add(&mut self, c: FrameCause) {
        let slot = match c {
            FrameCause::Input => &mut self.input,
            FrameCause::Wake => &mut self.wake,
            FrameCause::EguiRepaint => &mut self.egui_repaint,
            FrameCause::Animation => &mut self.animation,
            FrameCause::OsRedraw => &mut self.os_redraw,
            FrameCause::Resize => &mut self.resize,
            FrameCause::Focus => &mut self.focus,
            FrameCause::Show => &mut self.show,
            FrameCause::Retry => &mut self.retry,
            FrameCause::Other => &mut self.other,
        };
        *slot += 1;
    }
}

/// Счётчики и тайминги хоста.
#[derive(Debug, Clone)]
pub struct HostStats {
    /// Кадров нарисовано.
    pub frames: u64,
    /// Кадры по причинам запроса.
    pub frames_by_cause: FrameCauses,
    /// Событий окна winit получено, кроме `RedrawRequested` (отладочный
    /// счётчик простоя: рост значит, что окно кто-то трогает — например,
    /// указатель мыши над окном, и кадры по таким событиям законны).
    pub events: u64,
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
            frames_by_cause: FrameCauses::default(),
            events: 0,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloning_gpu_info_does_not_copy_the_adapter_name() {
        let a = GpuInfo {
            adapter: Arc::from("Test GPU"),
            ..GpuInfo::default()
        };
        let b = a.clone();
        assert!(
            Arc::ptr_eq(&a.adapter, &b.adapter),
            "общая строка, не копия"
        );
        assert_eq!(&*b.adapter, "Test GPU");
    }
}
