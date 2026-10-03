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
///
/// `#[non_exhaustive]`: поля добавляются (12j: `prewarm_ms`, 12k:
/// `transparent`), снаружи структуру не собирают литералом.
#[derive(Debug, Clone)]
#[non_exhaustive]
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
    /// Собственная длительность работы прогрева GPU в рабочем потоке, мс
    /// (0 без прогрева). `init` — ожидание после `Host::run`: прогрев,
    /// закончившийся раньше, даёт там около нуля, и эта цифра честно
    /// показывает, сколько GPU стоил на самом деле. После пересоздания
    /// устройства значение сохраняется (это длительность прогрева при
    /// запуске); `init` же описывает последнее построение GPU.
    pub prewarm_ms: u64,
    /// Окно на деле компонуется с премультиплицированной альфой (DComp и
    /// `PreMultiplied`). `false` — прозрачность не запрашивалась либо
    /// запрошена, но адаптер/поверхность откатились на непрозрачное окно:
    /// приложение может тогда не рисовать скруглённые углы поверх чёрного.
    pub transparent: bool,
}

impl GpuInfo {
    /// Сведения о GPU для тестов приложений (`testing::Harness::set_gpu_info`):
    /// структура `#[non_exhaustive]`, литералом снаружи её не собрать.
    /// Остальные поля как у `Default`.
    #[cfg(feature = "testing")]
    #[must_use]
    pub fn for_test(transparent: bool) -> Self {
        Self {
            transparent,
            ..Self::default()
        }
    }
}

impl Default for GpuInfo {
    fn default() -> Self {
        Self {
            backend: "none",
            adapter: Arc::from(""),
            tier: GpuTier::Hardware,
            init: Duration::ZERO,
            prewarm_ms: 0,
            transparent: false,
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

impl FrameCause {
    /// Сила причины: чем больше, тем она важнее. Порядок фиксирован:
    /// `Show > Resize > Focus > Input > OsRedraw > Wake > Retry > Animation >
    /// EguiRepaint > Other`.
    fn strength(self) -> u8 {
        match self {
            Self::Show => 9,
            Self::Resize => 8,
            Self::Focus => 7,
            Self::Input => 6,
            Self::OsRedraw => 5,
            Self::Wake => 4,
            Self::Retry => 3,
            Self::Animation => 2,
            Self::EguiRepaint => 1,
            Self::Other => 0,
        }
    }

    /// Сильнейшая из двух причин (при равенстве — `self`).
    #[must_use]
    pub(crate) fn stronger(self, other: Self) -> Self {
        if other.strength() > self.strength() {
            other
        } else {
            self
        }
    }

    /// Сильнейшая из двух необязательных причин.
    #[must_use]
    pub(crate) fn merge(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        match (a, b) {
            (Some(a), Some(b)) => Some(a.stronger(b)),
            (a, b) => a.or(b),
        }
    }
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

/// Длительности фаз одного кадра.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PhaseTimes {
    /// Получение кадра поверхности.
    pub acquire: Duration,
    /// Построение UI.
    pub ui: Duration,
    /// Тесселяция.
    pub tessellate: Duration,
    /// GPU (текстуры, буферы, проход, `submit`, `present`).
    pub gpu: Duration,
}

/// Счётчики и тайминги хоста.
#[derive(Debug, Clone)]
pub struct HostStats {
    /// Проходов UI (кадров построено). Инвариант:
    /// `frames == presents + unchanged + skipped`.
    pub frames: u64,
    /// Кадров показано на экране (GPU-работа выполнена, `present` вызван).
    pub presents: u64,
    /// Проходов UI, пропущенных как неотличимых от уже показанного кадра:
    /// ни тесселяции, ни загрузки буферов, ни `submit`, ни `present`.
    pub unchanged: u64,
    /// Последний проход дошёл до GPU. `false` — он пропущен как неизменный
    /// (или не показан из-за сбоя): `tessellate`, `gpu` и `acquire` равны нулю,
    /// и в среднее по этим фазам такой проход входить не должен.
    pub drawn: bool,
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
    /// Длительность фазы получения кадра поверхности (последний кадр). У
    /// неизменного кадра — ноль (захвата не было); при неудачном захвате не
    /// обновляется и остаётся значением последнего удачного.
    pub acquire: Duration,
    /// Длительность фазы построения UI (последний кадр).
    pub ui: Duration,
    /// Длительность фазы тесселяции (последний кадр).
    pub tessellate: Duration,
    /// Длительность фазы GPU (последний кадр).
    pub gpu: Duration,
    /// Фазы самого первого нарисованного кадра (сборка атласа шрифтов делает его
    /// заметно дороже остальных). Среднее и максимум по кадрам считаются без него:
    /// потребитель берёт `acquire`/`ui`/`tessellate`/`gpu` со второго кадра.
    pub first_frame: PhaseTimes,
    /// Фазы последнего кадра выбивающиеся: самый первый кадр или первый после
    /// пересоздания устройства GPU (пересборка атласа и ресурсов). В среднее и
    /// максимум по кадрам такой кадр не включают.
    pub phases_outlier: bool,
    /// Текущее состояние присутствия.
    pub presence: Presence,
    /// Период обновления монитора.
    pub refresh: Duration,
}

impl Default for HostStats {
    fn default() -> Self {
        Self {
            frames: 0,
            presents: 0,
            unchanged: 0,
            drawn: false,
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
            first_frame: PhaseTimes::default(),
            phases_outlier: false,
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

    #[test]
    fn gpu_info_is_opaque_by_default() {
        assert!(!GpuInfo::default().transparent);
    }
}
