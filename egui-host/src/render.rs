//! Отрисовка wgpu и политика ошибок поверхности.
//!
//! [`SurfaceHealth`] и [`status_of`]/[`tier_order`] — чистая логика с
//! модульными тестами. [`Render`] — тонкая обёртка над wgpu/egui-wgpu; без GPU
//! её не проверить, она покрывается оконными тестами `Host`.
//!
//! Холодный старт (12f): [`Prewarm`] поднимает GPU в рабочем потоке с
//! `Host::new`, пока приложение готовится и создаётся окно. Измерения и
//! источники решений: `.superpowers/sdd/2026-10-02-egui-host/task-12f-report.md`.
//!
//! Конвейер кадра: проход UI → решение «кадр неизменен?» ([`Render::unchanged`])
//! → `acquire` → `draw`. Неизменный кадр не стоит GPU вовсе: ни тесселяции, ни
//! буферов, ни `submit`, ни `present`.
//!
//! # Почему `acquire` после прохода UI (решение 12e)
//!
//! Раньше поверхность захватывалась ДО прохода UI (ожидание vsync до снятия
//! ввода). Но пропуск кадра после такого захвата некорректен на DX12:
//!
//! * wgpu-30.0.1 `SurfaceTexture::drop` без `present` зовёт `texture_discard` →
//!   `wgpu-core present.rs:381 Surface::discard` → HAL `discard_texture`
//!   (wgpu-hal-30.0.1 `dx12/mod.rs:1764`), который лишь уменьшает
//!   `acquired_count`. Сам по себе сброс валиден и ошибок не даёт.
//! * Но `acquire_texture` (`dx12/mod.rs:1726`) при умолчании
//!   `Dx12UseFrameLatencyWaitableObject::Wait` (wgpu-types-30.0.1
//!   `backend.rs:867`) ждёт waitable-объект цепочки (`SwapChain::wait`,
//!   `dx12/mod.rs:1424`; результат `Ok(false)` по таймауту игнорируется).
//!   DXGI возвращает семафор только когда кадр, поставленный `Present`,
//!   дошёл до экрана. Захват без `present` «съедает» слот навсегда: при
//!   `desired_maximum_frame_latency = 1` следующий захват простоит весь
//!   таймаут wgpu (секунду) на каждом пропуске.
//!
//! Поэтому захват делается только для кадров, которые будут рисоваться. Цена:
//! ввод снимается и UI строится до ожидания vsync, а не после (устаревание
//! ввода не больше интервала между кадрами — столько занимает ожидание, когда
//! оно есть). Неудачный захват теперь случается после прохода UI: `TexturesDelta`
//! такого кадра применяется без поверхности ([`Render::apply_textures_only`]).
//!
//! # Граница сбоев GPU
//!
//! Наружу `Render` сбой отдаёт только значением: статусом захвата, флагом
//! обработчиков wgpu или [`DrawFault`]. Все обращения к wgpu, способные
//! паниковать, идут через [`Render::contain`]. Это не теория: на потерянном
//! устройстве `egui_wgpu::Renderer::update_buffers` паникует («Failed to create
//! staging buffer»), а DX12-захват потерю не замечает, поэтому паника приходит
//! раньше любого статуса.
//!
//! В фазе рисования работает и чужой код (`egui_wgpu::CallbackTrait`). Его
//! ошибку от сбоя GPU отличает сигнал самого wgpu: есть потеря устройства или
//! неперехваченная ошибка — [`DrawFault::Gpu`] (восстановление), нет —
//! [`DrawFault::Panic`] (хост отравляется, как при панике в `ui`).
//!
//! `configure` ничего не возвращает, а wgpu при неудаче уже снял прежнюю
//! конфигурацию. Исход узнаёт [`configure_surface`]; захват ненастроенной
//! поверхности не выполняется (на новой поверхности он бы паниковал).

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui_wgpu::{RendererOptions, ScreenDescriptor};
use winit::window::Window;

use crate::config::{GpuConfig, GpuPower};
use crate::driver::panic_message;
use crate::info::{GpuInfo, GpuTier};
use crate::memo::{FrameKey, PaintMemo};

/// Результат попытки получить текстуру поверхности.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceStatus {
    Ok,
    Outdated,
    Lost,
    Timeout,
    Occluded,
    /// Поверхность не настроена: `configure` не удался или захват ответил
    /// `Validation`. Повтор захвата без новой настройки бесполезен.
    Unconfigured,
    Other,
}

/// Чем кончилась фаза GPU, если не успехом.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DrawFault {
    /// Сбой GPU: устройство считается мёртвым, нужно `RecreateDevice`.
    Gpu,
    /// Паника без единого сигнала wgpu: ошибка в коде приложения (paint-callback)
    /// или egui. Пересоздание устройства её не исправит.
    Panic(String),
}

/// Что делать хосту после очередного статуса поверхности.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceAction {
    /// Рисовать кадр.
    Draw,
    /// Пропустить кадр, повторить в следующем слоте (не сразу).
    RetryNextSlot,
    /// Переконфигурировать поверхность.
    Reconfigure,
    /// Пересоздать поверхность.
    RecreateSurface,
    /// Пересоздать устройство целиком.
    RecreateDevice,
    /// Рендер неисправен: больше не пытаться.
    Broken,
}

/// Счётчики сбоев поверхности. Три сбоя подряд — `Broken`; пересозданий
/// устройства без единого показанного кадра — не больше [`MAX_RECREATIONS`]:
/// бесконечных повторов нет.
#[derive(Debug, Default)]
pub(crate) struct SurfaceHealth {
    failures: u32,
    lost_in_row: u32,
    unconfigured_in_row: u32,
    /// Пересозданий устройства с последнего показанного кадра.
    recreations: u32,
}

/// Сколько раз подряд (без показанного кадра) можно пересоздавать устройство.
const MAX_RECREATIONS: u32 = 2;

/// Число сбоев подряд, после которого рендер считается неисправным.
const MAX_FAILURES: u32 = 3;

impl SurfaceHealth {
    pub fn new() -> Self {
        Self::default()
    }

    /// Учитывает статус и возвращает действие.
    pub fn on_status(&mut self, s: SurfaceStatus) -> SurfaceAction {
        if s == SurfaceStatus::Ok {
            self.reset();
            return SurfaceAction::Draw;
        }
        self.failures += 1;
        if self.failures >= MAX_FAILURES {
            return SurfaceAction::Broken;
        }
        if s != SurfaceStatus::Unconfigured {
            self.unconfigured_in_row = 0;
        }
        match s {
            SurfaceStatus::Unconfigured => {
                self.lost_in_row = 0;
                self.unconfigured_in_row += 1;
                if self.unconfigured_in_row >= 2 {
                    SurfaceAction::RecreateSurface
                } else {
                    SurfaceAction::Reconfigure
                }
            }
            SurfaceStatus::Lost => {
                self.lost_in_row += 1;
                if self.lost_in_row >= 2 {
                    self.recreate_or_break()
                } else {
                    SurfaceAction::RecreateSurface
                }
            }
            SurfaceStatus::Outdated => {
                self.lost_in_row = 0;
                SurfaceAction::Reconfigure
            }
            _ => {
                self.lost_in_row = 0;
                SurfaceAction::RetryNextSlot
            }
        }
    }

    /// Как [`Self::on_status`], но с учётом «устройство мертво» (потеряно или
    /// не пересоздалось): любой сбой — сразу `RecreateDevice`, без лестницы
    /// `RecreateSurface` на заведомо негодном устройстве. Бюджет пересозданий
    /// тот же: после [`MAX_RECREATIONS`] — `Broken`, а внешнее событие окна
    /// (`reset`) открывает его заново.
    pub fn on_status_with(&mut self, s: SurfaceStatus, device_dead: bool) -> SurfaceAction {
        if device_dead && s != SurfaceStatus::Ok {
            self.lost_in_row = 0;
            self.unconfigured_in_row = 0;
            return self.recreate_or_break();
        }
        self.on_status(s)
    }

    /// Сообщение wgpu о потере устройства. Устройство пересоздаётся ВСЕГДА
    /// (счёт обычных сбоев на это решение не влияет: иначе два `Timeout`
    /// перед потерей привели бы к `Broken` без пересоздания); повторы без
    /// показанного кадра ограничены — после [`MAX_RECREATIONS`] это `Broken`.
    pub fn on_device_lost(&mut self) -> SurfaceAction {
        self.recreate_or_break()
    }

    fn recreate_or_break(&mut self) -> SurfaceAction {
        self.recreations += 1;
        if self.recreations > MAX_RECREATIONS {
            SurfaceAction::Broken
        } else {
            SurfaceAction::RecreateDevice
        }
    }

    /// Сброс для попытки восстановления по ДАННЫМ: счётчики сбоев чисты, а
    /// бюджет пересозданий устройства (`recreations`) сохраняется. Иначе
    /// мёртвое устройство пересоздавалось бы заново (и звало `on_device_lost`
    /// приложения) на каждой попытке, пока идут данные. Событие окна
    /// открывает бюджет полностью (`reset`).
    pub fn reset_for_retry(&mut self) {
        self.failures = 0;
        self.lost_in_row = 0;
        self.unconfigured_in_row = 0;
    }

    /// Сбрасывает все счётчики. Зовут: показанный без сбоев кадр (не
    /// захват: на DX12 он удаётся и на потерянном устройстве) и внешние события окна, выводящие из `Broken` (`Focused(true)`,
    /// `RedrawRequested` не от нас, `Resized` с ненулевым размером) — новая
    /// попытка снова идёт по всей лестнице восстановления.
    pub fn reset(&mut self) {
        self.reset_for_retry();
        self.recreations = 0;
    }
}

/// Статус по ответу `get_current_texture`. Для `Success`/`Suboptimal`
/// текстура уходит вызывающему отдельно, здесь это `Ok`.
pub(crate) fn status_of(t: &wgpu::CurrentSurfaceTexture) -> SurfaceStatus {
    use wgpu::CurrentSurfaceTexture as C;
    match t {
        C::Success(_) | C::Suboptimal(_) => SurfaceStatus::Ok,
        C::Timeout => SurfaceStatus::Timeout,
        C::Occluded => SurfaceStatus::Occluded,
        C::Outdated => SurfaceStatus::Outdated,
        C::Lost => SurfaceStatus::Lost,
        C::Validation => SurfaceStatus::Unconfigured,
    }
}

/// Статус, которым `acquire` отвечает, не трогая поверхность: устройство
/// мертво или поверхности нет (пересоздание не довели до конца). `Lost` ведёт
/// `SurfaceHealth` к `RecreateDevice`, а не к бесконечным повторам.
fn forced_status(device_dead: bool, has_surface: bool) -> Option<SurfaceStatus> {
    (device_dead || !has_surface).then_some(SurfaceStatus::Lost)
}

/// Порядок попыток выбора адаптера: `(force_fallback_adapter, класс)`.
/// Аппаратный всегда первым; WARP — только при `allow_warp`. `force_warp`
/// (диагностика, [`FORCE_WARP_ENV`]) убирает аппаратный шаг, если WARP
/// разрешён; иначе переключатель игнорируется: запрет WARP сильнее.
pub(crate) fn tier_order(cfg: &GpuConfig, force_warp: bool) -> Vec<(bool, GpuTier)> {
    if force_warp && cfg.allow_warp {
        return vec![(true, GpuTier::Warp)];
    }
    let mut v = vec![(false, GpuTier::Hardware)];
    if cfg.allow_warp {
        v.push((true, GpuTier::Warp));
    }
    v
}

fn backend_name(b: wgpu::Backend) -> &'static str {
    match b {
        wgpu::Backend::Dx12 => "dx12",
        _ => "other",
    }
}

/// Instance только под DX12; для прозрачного окна — презентация через
/// DirectComposition (`DxgiFromVisual`), иначе альфа-канал не поддерживается.
fn make_instance(transparent: bool) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    };
    if transparent {
        desc.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }
    wgpu::Instance::new(desc)
}

/// Режим альфы прозрачного окна: `PreMultiplied`, если поддержан, иначе
/// `Opaque`. Второе значение — окно действительно компонуется с альфой.
fn choose_alpha(supported: &[wgpu::CompositeAlphaMode]) -> (wgpu::CompositeAlphaMode, bool) {
    if supported.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        (wgpu::CompositeAlphaMode::PreMultiplied, true)
    } else {
        (wgpu::CompositeAlphaMode::Opaque, false)
    }
}

/// `GpuInfo::transparent`: прозрачность запрошена И выбран `PreMultiplied`.
fn gpu_transparent(requested: bool, chosen: wgpu::CompositeAlphaMode) -> bool {
    requested && chosen == wgpu::CompositeAlphaMode::PreMultiplied
}

/// Предупреждение об откате на непрозрачное окно: один раз за процесс
/// (`configure_gpu` вызывается и при пересоздании устройства).
fn warn_opaque_fallback() {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "PreMultiplied не поддерживается: окно будет непрозрачным (GpuInfo::transparent = false)"
        );
    }
}

/// Применима ли дельта текстуры: частичное обновление (`pos`) требует уже
/// существующей текстуры. После пересоздания устройства новых текстур нет, а
/// egui ещё может прислать «заплатку» — пропускаем, а не паникуем.
fn delta_applicable(has_pos: bool, texture_exists: bool) -> bool {
    !has_pos || texture_exists
}

/// Бюджет дескрипторов CBV/SRV/UAV устройства (`max_non_sampler_bindings`,
/// см. [`device_limits`]): одна привязка на каждую живую текстуру egui плюс всё,
/// что привяжут `Shape::Callback`.
const DESCRIPTOR_BUDGET: u32 = 65_536;

/// Счёт живых текстур egui против [`DESCRIPTOR_BUDGET`]. Число меняется только
/// при установке и освобождении текстур, поэтому проверка не стоит ничего.
#[derive(Debug, Default)]
struct TextureBudget {
    live: usize,
    warned: bool,
}

impl TextureBudget {
    fn added(&mut self) {
        self.live += 1;
    }

    fn freed(&mut self) {
        self.live = self.live.saturating_sub(1);
    }

    /// `true` один раз: когда живых текстур стало не меньше 80% лимита.
    fn take_warning(&mut self, limit: u32) -> bool {
        if self.warned || self.live * 5 < limit as usize * 4 {
            return false;
        }
        self.warned = true;
        true
    }
}

/// Применяет `textures_delta.set` (с опустошением).
fn apply_set(
    renderer: &mut egui_wgpu::Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    textures_delta: &mut egui::TexturesDelta,
    budget: &mut TextureBudget,
) {
    for (id, deltas) in textures_delta.set.drain() {
        for delta in deltas {
            let existed = renderer.texture(&id).is_some();
            if !delta_applicable(delta.pos.is_some(), existed) {
                tracing::warn!("пропущено частичное обновление отсутствующей текстуры {id:?}");
                continue;
            }
            renderer.update_texture(device, queue, id, &delta);
            if !existed {
                budget.added();
            }
        }
    }
    if budget.take_warning(DESCRIPTOR_BUDGET) {
        tracing::warn!(
            "живых текстур egui {} из бюджета дескрипторов {DESCRIPTOR_BUDGET}: при \
             исчерпании wgpu потеряет устройство (OutOfMemory)",
            budget.live
        );
    }
}

/// Освобождает `textures_delta.free` (с опустошением).
fn apply_free(
    renderer: &mut egui_wgpu::Renderer,
    textures_delta: &mut egui::TexturesDelta,
    budget: &mut TextureBudget,
) {
    for id in textures_delta.free.drain() {
        if renderer.texture(&id).is_some() {
            budget.freed();
        }
        renderer.free_texture(&id);
    }
}

/// Похоже ли сообщение о потере устройства на исчерпание дескрипторов/памяти.
fn is_descriptor_exhaustion(reason: &str, msg: &str) -> bool {
    let text = format!("{reason} {msg}").to_lowercase();
    ["outofmemory", "out of memory", "descriptor"]
        .iter()
        .any(|k| text.contains(k))
}

/// Сколько прошло с момента запроса окна. Часы не идут назад.
fn init_elapsed(start: Instant, now: Instant) -> Duration {
    now.saturating_duration_since(start)
}

/// Флаги, выставляемые обработчиками wgpu (могут вызываться из любого
/// потока). Свои на каждое устройство: поздние вызовы старого устройства
/// после пересоздания новые флаги не трогают.
#[derive(Debug, Default, Clone)]
struct Flags {
    fault: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
}

impl Flags {
    fn install(&self, device: &wgpu::Device) {
        let fault = Arc::clone(&self.fault);
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            tracing::error!("ошибка wgpu: {e}");
            fault.store(true, Ordering::Release);
        }));
        let lost = Arc::clone(&self.lost);
        device.set_device_lost_callback(move |reason, msg| {
            tracing::error!("устройство wgpu потеряно ({reason:?}): {msg}");
            if is_descriptor_exhaustion(&format!("{reason:?}"), &msg) {
                tracing::error!(
                    "похоже на исчерпание бюджета дескрипторов ({DESCRIPTOR_BUDGET}): \
                     по одному на живую текстуру egui плюс привязки paint-callback; \
                     освободите ненужные текстуры"
                );
            }
            lost.store(true, Ordering::Release);
        });
    }

    /// Есть ли неразобранный сигнал wgpu.
    fn pending(&self) -> bool {
        self.lost.load(Ordering::Acquire) || self.fault.load(Ordering::Acquire)
    }

    fn clear(&self) {
        self.lost.store(false, Ordering::Release);
        self.fault.store(false, Ordering::Release);
    }
}

/// Внесённые сбои для оконных тестов: отказ `configure` на исправном железе
/// иначе не вызвать.
#[cfg(feature = "testing")]
pub(crate) mod inject {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    static CONFIGURE: AtomicU32 = AtomicU32::new(0);

    /// Следующие `n` настроек поверхности не удадутся.
    pub fn fail_configure(n: u32) {
        CONFIGURE.store(n, Ordering::Release);
    }

    static PAINT_PANIC: AtomicBool = AtomicBool::new(false);

    /// Следующий кадр хоста запаникует вне приложения и вне фазы GPU.
    pub fn panic_in_paint() {
        PAINT_PANIC.store(true, Ordering::Release);
    }

    pub fn check_paint() {
        assert!(
            !PAINT_PANIC.swap(false, Ordering::AcqRel),
            "внесённая паника хоста"
        );
    }

    pub(super) fn take_configure() -> bool {
        CONFIGURE
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
            .is_ok()
    }
}

/// Настраивает поверхность и сообщает, удалось ли это.
///
/// `Surface::configure` исход не возвращает. Ошибки проверки, памяти и
/// внутренние ловят области ошибок (мимо `on_uncaptured_error`, поэтому сбой не
/// считается дважды), а потеря устройства в области не попадает: её видно
/// только по флагу `lost`.
fn configure_surface(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    flags: &Flags,
    config: &wgpu::SurfaceConfiguration,
) -> bool {
    #[cfg(feature = "testing")]
    if inject::take_configure() {
        tracing::error!("настройка поверхности: внесённый сбой");
        return false;
    }
    let errors = catch_unwind(AssertUnwindSafe(|| {
        // Снимаются строго в обратном порядке.
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        surface.configure(device, config);
        [
            pollster::block_on(internal.pop()),
            pollster::block_on(memory.pop()),
            pollster::block_on(validation.pop()),
        ]
    }));
    match errors {
        Ok(errors) => {
            let mut ok = !flags.lost.load(Ordering::Acquire);
            for e in errors.into_iter().flatten() {
                tracing::error!("настройка поверхности: {e}");
                ok = false;
            }
            ok
        }
        Err(p) => {
            tracing::error!(
                "паника при настройке поверхности: {}",
                panic_message(p.as_ref())
            );
            false
        }
    }
}

/// Результат первой фазы: всё, кроме настройки поверхности. Создание
/// поверхности HWND не занимает, поэтому фаза безопасна, пока старая
/// поверхность ещё жива.
struct Acquired {
    surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    tier: GpuTier,
    start: Instant,
    /// Собственная длительность работы прогрева (0 без прогрева).
    prewarm_ms: u64,
}

/// Долгоживущие объекты GPU, не зависящие от настройки поверхности.
struct Core {
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    flags: Flags,
}

/// Диагностический переключатель: принудительный WARP (аппаратный адаптер не
/// пробуется). Нужен, чтобы проверять и измерять путь отката; в обычной работе
/// не задан. Действует только вместе с `GpuConfig::allow_warp`. Пока он задан,
/// отказ WARP — ошибка `Boot` без повтора на железе, в том числе при
/// пересоздании устройства.
pub(crate) const FORCE_WARP_ENV: &str = "EGUI_HOST_FORCE_WARP";

fn force_warp_from_env() -> bool {
    static WARNED: std::sync::Once = std::sync::Once::new();
    let on = std::env::var_os(FORCE_WARP_ENV).is_some_and(|v| !v.is_empty() && v != "0");
    if on {
        WARNED.call_once(|| {
            tracing::warn!("{FORCE_WARP_ENV} задан: аппаратный адаптер не используется");
        });
    }
    on
}

/// Предел стороны поверхности: максимум DX12.
const MAX_SURFACE_SIDE: u32 = 16_384;

/// Предел стороны текстур egui. Меньше предела поверхности намеренно: ширину
/// атласа шрифтов egui берёт по нему, и 16384 удвоили бы атлас без пользы.
const MAX_EGUI_TEXTURE_SIDE: u32 = 8_192;

/// Лимиты устройства: умолчания wgpu, но с меньшим `max_non_sampler_bindings`.
///
/// wgpu-hal-30.0.1 `dx12/device.rs:119` заводит по этому лимиту
/// shader-visible кучу дескрипторов CBV/SRV/UAV (`descriptor.rs:48`,
/// `CreateDescriptorHeap`): размер кучи примерно 32 Б × лимит. При умолчании
/// в 1 000 000 это около 32 МБ и лишние миллисекунды на каждом запуске, при
/// [`DESCRIPTOR_BUDGET`] = 65 536 — около 2 МБ.
///
/// **Бюджет:** одна привязка на каждую живую текстуру egui плюс всё, что
/// привяжут `Shape::Callback`. Исчерпание заставляет wgpu записать в `log`
/// «Unable to allocate descriptors», вернуть OutOfMemory и потерять устройство
/// (пересоздание, загрузка заново, `Broken`). Поэтому [`TextureBudget`]
/// предупреждает на 80%, а обработчик потери устройства подсказывает причину.
///
/// Сторона текстуры — сколько даёт адаптер, но не больше [`MAX_SURFACE_SIDE`]:
/// при умолчании 8192 окно на три монитора 4K настроить нельзя.
fn device_limits(adapter: &wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits {
        max_texture_dimension_2d: adapter.max_texture_dimension_2d.min(MAX_SURFACE_SIDE),
        max_non_sampler_bindings: DESCRIPTOR_BUDGET,
        ..wgpu::Limits::default()
    }
}

/// Выбор адаптера по цепочке `tier_order` и открытие устройства. Поверхность
/// необязательна: без неё совместимость проверяется позже
/// (`Adapter::is_surface_supported`), на DX12 любой адаптер показывает в любой
/// HWND.
fn select_gpu(
    instance: &wgpu::Instance,
    gpu: &GpuConfig,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue, GpuTier), String> {
    let power = match gpu.power {
        GpuPower::LowPower => wgpu::PowerPreference::LowPower,
        GpuPower::HighPerformance => wgpu::PowerPreference::HighPerformance,
    };
    let mut errors = Vec::new();
    for (fallback, tier) in tier_order(gpu, force_warp_from_env()) {
        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: power,
                compatible_surface: surface,
                force_fallback_adapter: fallback,
                apply_limit_buckets: false,
            })) {
                Ok(a) => a,
                Err(e) => {
                    errors.push(format!("{tier:?}: адаптер: {e}"));
                    continue;
                }
            };
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("egui-host device"),
            required_features: wgpu::Features::empty(),
            required_limits: device_limits(&adapter.limits()),
            // `Performance` сразу занимает блоки игрового размера (128 и 64 МБ),
            // а окну egui нужны атлас и несколько малых буферов. Замер `demo
            // --scenario anim` 29.12.2026: память процесса 319 → 141 МБ (WARP
            // 240 → 78), запуск и время кадра — в пределах шума.
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::default(),
        })) {
            Ok((device, queue)) => return Ok((adapter, device, queue, tier)),
            Err(e) => errors.push(format!("{tier:?}: устройство: {e}")),
        }
    }
    Err(format!("нет подходящего GPU ({})", errors.join("; ")))
}

/// Фаза 1: instance, поверхность (без `configure`), адаптер по цепочке
/// `tier_order`, устройство и очередь, обработчики ошибок. `start` — момент
/// запроса окна (для `GpuInfo::init`; при откате с прогрева часы не
/// перезапускаются).
fn acquire_gpu(
    window: &Arc<Window>,
    gpu: &GpuConfig,
    transparent: bool,
    start: Instant,
) -> Result<(Core, Acquired), String> {
    let instance = make_instance(transparent);
    let surface = instance
        .create_surface(Arc::clone(window))
        .map_err(|e| format!("create_surface: {e}"))?;
    let (adapter, device, queue, tier) = select_gpu(&instance, gpu, Some(&surface))?;
    let flags = Flags::default();
    flags.install(&device);
    Ok((
        Core {
            instance,
            device,
            queue,
            flags,
        },
        Acquired {
            surface,
            adapter,
            tier,
            start,
            prewarm_ms: 0,
        },
    ))
}

/// Формат, под который прогрев заранее собирает рендерер egui. Это формат
/// DX12-поверхности после снятия sRGB (`configure_gpu` приводит к линейному);
/// при расхождении рендерер просто строится заново.
const WARM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Всё, что готово до появления окна.
struct Warm {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    tier: GpuTier,
    flags: Flags,
    renderer: egui_wgpu::Renderer,
    /// Собственная длительность работы потока (без ожидания настроек).
    took: Duration,
}

/// Запрос к прогреву: настройки, известные лишь в `Host::run`.
struct WarmRequest {
    gpu: GpuConfig,
    transparent: bool,
}

/// Подходит ли прогрев с настройками `pre` (`GpuConfig`, прозрачность) окну с
/// настройками `gpu`/`transparent`. Прогрев `with_gpu` строит instance,
/// адаптер и устройство сразу, поэтому при расхождении он бесполезен.
pub(crate) fn prewarm_matches(pre: (&GpuConfig, bool), gpu: &GpuConfig, transparent: bool) -> bool {
    pre.0 == gpu && pre.1 == transparent
}

/// Адаптер, устройство, очередь и рендерер egui по готовому instance.
/// `keepalive` держит пробные адаптеры живыми до готовности устройства.
fn build_warm(
    instance: wgpu::Instance,
    keepalive: Vec<wgpu::Adapter>,
    gpu: &GpuConfig,
    t0: Instant,
) -> Result<Warm, String> {
    let (adapter, device, queue, tier) = select_gpu(&instance, gpu, None)?;
    let flags = Flags::default();
    flags.install(&device);
    let renderer = egui_wgpu::Renderer::new(&device, WARM_FORMAT, RendererOptions::default());
    drop(keepalive);
    Ok(Warm {
        instance,
        adapter,
        device,
        queue,
        tier,
        flags,
        renderer,
        took: t0.elapsed(),
    })
}

/// Прогрев GPU в рабочем потоке, начатый в `Host::new`, пока приложение
/// готовит свои данные и конфигурацию, а позже — пока главный поток создаёт
/// окно.
///
/// Поток делает в два приёма. Не зависящее от настроек: instance и первое
/// перечисление адаптеров (оно и платит за загрузку драйвера и создание
/// пробного устройства; повторное перечисление после этого стоит около
/// миллисекунды). Затем он блокируется на `recv` до `Prewarm::request` (в
/// `Host::run`, где известны `GpuConfig` и прозрачность) и достраивает адаптер
/// по настройкам, устройство и рендерер egui. Для прозрачного окна instance
/// создаётся заново (способ презентации задаётся только при создании instance).
/// Поток разовый, опроса нет: `finish` ждёт его конца `join`. Если `Host`
/// отброшен без `run`, `recv` возвращает ошибку и поток завершается сам.
///
/// `Drop` один раз дожидается конца потока (`join`): иначе `ExitProcess` мог бы
/// убить поток посреди `DllMain` драйвера и повиснуть на выходе. Ожидание
/// ограничено оставшейся работой потока (сотни мс на холодном драйвере).
///
/// **Цена:** `Host`, который держат без `run`, удерживает по одному пробному
/// `ID3D12Device` на каждый адаптер (иначе драйвер выгрузился бы). Создавайте
/// `Host` после ранних выходов (`--help`, проверки аргументов).
pub(crate) struct Prewarm {
    /// Настройки, с которыми поток уже работает (`with_gpu`); `None` — поток
    /// ждёт их в `request`.
    preset: Option<(GpuConfig, bool)>,
    tx: Option<std::sync::mpsc::Sender<WarmRequest>>,
    handle: Option<std::thread::JoinHandle<Result<Warm, String>>>,
}

impl Drop for Prewarm {
    fn drop(&mut self) {
        // Сначала закрываем канал: поток, ждущий настроек, выйдет сам.
        drop(self.tx.take());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Prewarm {
    /// Запускает прогрев. `None` — поток не стартовал (хост пойдёт обычным
    /// путём).
    pub fn spawn() -> Option<Self> {
        Self::with_worker(None, |rx| {
            let t0 = Instant::now();
            let mut instance = make_instance(false);
            // Холодная часть: драйвер грузится и пробуется здесь. Адаптеры
            // держим живыми до конца: пока жив пробный `ID3D12Device`,
            // драйвер остаётся загруженным, и повторное перечисление
            // (`request_adapter`, а для прозрачного окна ещё и новый
            // instance) стоит около миллисекунды, а не заново сотни.
            let keepalive = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
            let busy = t0.elapsed();
            let req = rx
                .recv()
                .map_err(|_| "хост отброшен до run: прогрев не нужен".to_owned())?;
            let t1 = Instant::now();
            if req.transparent {
                instance = make_instance(true);
            }
            let mut w = build_warm(instance, keepalive, &req.gpu, t1)?;
            w.took += busy;
            Ok(w)
        })
    }

    /// Полный прогрев по настройкам, известным заранее (`Host::with_gpu`):
    /// instance (с `DxgiFromVisual` для прозрачного окна), адаптер, устройство,
    /// очередь и рендерер сразу, без ожидания `Host::run`.
    pub fn spawn_with(gpu: GpuConfig, transparent: bool) -> Option<Self> {
        Self::with_worker(Some((gpu, transparent)), move |_rx| {
            let t0 = Instant::now();
            let instance = make_instance(transparent);
            let keepalive = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
            build_warm(instance, keepalive, &gpu, t0)
        })
    }

    /// Годится ли этот прогрев для окна с такими настройками. Прогрев
    /// «в два приёма» (`spawn`) годится любому.
    pub fn accepts(&self, gpu: &GpuConfig, transparent: bool) -> bool {
        self.preset
            .is_none_or(|(g, t)| prewarm_matches((&g, t), gpu, transparent))
    }

    /// Запускает рабочий поток с телом `work` (в тестах подставляется своё).
    fn with_worker(
        preset: Option<(GpuConfig, bool)>,
        work: impl FnOnce(std::sync::mpsc::Receiver<WarmRequest>) -> Result<Warm, String>
        + Send
        + 'static,
    ) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel::<WarmRequest>();
        std::thread::Builder::new()
            .name("egui-host-gpu".to_owned())
            .spawn(move || work(rx))
            .map_err(|e| tracing::warn!("поток прогрева GPU не запущен: {e}"))
            .ok()
            .map(|handle| Self {
                preset,
                tx: Some(tx),
                handle: Some(handle),
            })
    }

    /// Сообщает прогреву настройки (`Host::run`). Ошибка отправки значит, что
    /// поток уже завершился; `finish` вернёт `None`.
    pub fn request(&self, gpu: &GpuConfig, transparent: bool) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WarmRequest {
                gpu: *gpu,
                transparent,
            });
        }
    }

    /// Дожидается прогрева. `None` при любой неудаче (ошибка, паника):
    /// вызывающий строит GPU заново обычным путём и получит ту же ошибку, если
    /// она настоящая.
    fn finish(mut self) -> Option<Warm> {
        let handle = self.handle.take()?;
        match handle.join() {
            Ok(Ok(w)) => Some(w),
            Ok(Err(e)) => {
                tracing::warn!("прогрев GPU не удался: {e}");
                None
            }
            Err(_) => {
                tracing::warn!("поток прогрева GPU завершился паникой");
                None
            }
        }
    }
}

/// Итог второй фазы.
struct Configured {
    config: wgpu::SurfaceConfiguration,
    /// Поверхность настроена. `false` запуску не мешает: первый же захват
    /// поведёт по лестнице восстановления.
    ok: bool,
    renderer: egui_wgpu::Renderer,
    info: GpuInfo,
}

/// Фаза 2: конфигурация поверхности и рендерер egui. Старая поверхность к этому моменту должна быть
/// уже освобождена (один swapchain на HWND).
fn configure_gpu(
    a: &Acquired,
    device: &wgpu::Device,
    flags: &Flags,
    transparent: bool,
    size: (u32, u32),
    warm_renderer: Option<egui_wgpu::Renderer>,
) -> Result<Configured, String> {
    let mut config = a
        .surface
        .get_default_config(&a.adapter, size.0.max(1), size.1.max(1))
        .ok_or_else(|| "поверхность не поддерживается адаптером".to_owned())?;
    let caps = a.surface.get_capabilities(&a.adapter);
    if a.tier == GpuTier::Warp && caps.usages.contains(wgpu::TextureUsages::COPY_DST) {
        config.usage |= wgpu::TextureUsages::COPY_DST;
    }
    config.present_mode = wgpu::PresentMode::AutoVsync;
    // Один кадр в полёте: UI дешёвый, второй кадр лишь добавляет задержку.
    config.desired_maximum_frame_latency = 1;
    // egui сам кодирует sRGB и ждёт линейную поверхность.
    if config.format.is_srgb() {
        let linear = config.format.remove_srgb_suffix();
        if caps.formats.contains(&linear) {
            config.format = linear;
        } else if let Some(f) = caps.formats.iter().copied().find(|f| !f.is_srgb()) {
            config.format = f;
        }
    }
    if transparent {
        let (mode, premultiplied) = choose_alpha(&caps.alpha_modes);
        config.alpha_mode = mode;
        if !premultiplied {
            warn_opaque_fallback();
        }
    }
    let ok = configure_surface(&a.surface, device, flags, &config);

    let renderer = match warm_renderer {
        Some(r) if config.format == WARM_FORMAT => r,
        other => {
            if other.is_some() {
                tracing::debug!(
                    "формат поверхности {:?} не совпал с прогретым: рендерер строится заново",
                    config.format
                );
            }
            egui_wgpu::Renderer::new(device, config.format, RendererOptions::default())
        }
    };
    let ai = a.adapter.get_info();
    let info = GpuInfo {
        backend: backend_name(ai.backend),
        adapter: ai.name.into(),
        tier: a.tier,
        init: init_elapsed(a.start, Instant::now()),
        prewarm_ms: a.prewarm_ms,
        transparent: gpu_transparent(transparent, config.alpha_mode),
    };
    tracing::info!(
        "GPU: {} / {} / {:?}, инициализация {} мс",
        info.backend,
        info.adapter,
        info.tier,
        info.init.as_millis()
    );
    Ok(Configured {
        config,
        ok,
        renderer,
        info,
    })
}

/// Слой отрисовки: wgpu-поверхность + рендерер egui.
///
/// `renderer` и `surface` — `Option` лишь на время `recover(RecreateDevice)`:
/// если пересоздание не удалось, они остаются `None`, хост переходит в
/// `Broken`, а `acquire`/`draw` вырождаются в безопасные no-op.
pub(crate) struct Render {
    window: Arc<Window>,
    gpu: GpuConfig,
    transparent: bool,
    surface: Option<wgpu::Surface<'static>>,
    /// Объекты устройства. `None` — старое уже освобождено, а новое создать не
    /// удалось (см. [`Render::recreate_device`]).
    core: Option<Core>,
    config: wgpu::SurfaceConfiguration,
    /// Последняя настройка поверхности удалась (см. [`configure_surface`]).
    configured: bool,
    renderer: Option<egui_wgpu::Renderer>,
    flags: Flags,
    info: GpuInfo,
    /// Устройство потеряно или не пересоздалось: держится, пока
    /// `RecreateDevice` не удастся (см. [`forced_status`]).
    dead: AtomicBool,
    /// Длительность тесселяции последнего кадра.
    pub(crate) last_tess: Duration,
    /// Длительность GPU-фазы (буферы, проход, submit, present) последнего кадра.
    pub(crate) last_gpu: Duration,
    /// Длительность последнего `acquire`.
    pub(crate) last_acquire: Duration,
    /// Что сейчас на экране (для пропуска неизменных кадров).
    memo: PaintMemo,
    /// WARP: сохранённый кадр и scratch для растеризации только изменённой области.
    retained: Option<(wgpu::Texture, wgpu::Texture)>,
    damage: crate::damage::DamageMemo,
    /// Цель кадра со снимком (`ViewportCommand::Screenshot`): кадр рисуется в
    /// неё, копируется на поверхность и в буфер чтения. Создаётся по первому
    /// запросу, сбрасывается вместе с сохранённым кадром WARP.
    capture: Option<egui_wgpu::capture::CaptureState>,
    /// Живые текстуры egui против бюджета дескрипторов.
    budget: TextureBudget,
}

/// Проход egui в `view`: очистка цветом `clear` и примитивы кадра.
fn egui_pass(
    renderer: &egui_wgpu::Renderer,
    encoder: &mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    jobs: &[egui::ClippedPrimitive],
    screen: &ScreenDescriptor,
    clear: egui::Color32,
) {
    let [r, g, b, a] = clear.to_normalized_gamma_f32();
    let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("egui pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(r),
                    g: f64::from(g),
                    b: f64::from(b),
                    a: f64::from(a),
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let mut pass = pass.forget_lifetime();
    renderer.render(&mut pass, jobs, screen);
}

/// Ограничение всех слоёв одним физическим damage rect сохраняет порядок
/// смешивания: рисуются также неизменные фигуры, перекрывающие изменённые.
fn restrict_jobs(jobs: &mut [egui::ClippedPrimitive], region: [u32; 4], p: f32) {
    let clip = damage_clip(region, p);
    for job in jobs {
        job.clip_rect = job.clip_rect.intersect(clip);
    }
}

/// Физическая область переведена в точки только на границе тесселяции/scissor.
fn damage_clip(region: [u32; 4], p: f32) -> egui::Rect {
    let [x, y, w, h] = region;
    egui::Rect::from_min_max(
        egui::pos2(x as f32 / p, y as f32 / p),
        egui::pos2((x + w) as f32 / p, (y + h) as f32 / p),
    )
}

/// Сохраняем все пересекающиеся слои, но coarse culling не строит геометрию
/// за пределами damage. Последующий scissor остаётся окончательной границей.
fn restrict_shapes(shapes: &mut [egui::epaint::ClippedShape], region: [u32; 4], p: f32) {
    let clip = damage_clip(region, p);
    for shape in shapes {
        // Epaint cull строки проверяет mesh_bounds до добавления TextShape underline.
        // Толстое подчёркивание может попасть в damage без самих глифов.
        if !has_external_underline(&shape.shape) {
            shape.clip_rect = shape.clip_rect.intersect(clip);
        }
    }
}

fn has_external_underline(shape: &egui::epaint::Shape) -> bool {
    match shape {
        egui::epaint::Shape::Text(text) => !text.underline.is_empty(),
        egui::epaint::Shape::Vec(shapes) => shapes.iter().any(has_external_underline),
        _ => false,
    }
}

/// Полный damage можно рисовать прямо в saved, не копируя scratch.
fn retained_target<'a>(
    saved: &'a wgpu::Texture,
    scratch: &'a wgpu::Texture,
    region: [u32; 4],
) -> &'a wgpu::Texture {
    if region == [0, 0, saved.width(), saved.height()] {
        saved
    } else {
        scratch
    }
}

/// Partial рисуется в очищенный scratch и копируется в saved. Full рисуется
/// сразу в очищенный saved, без лишней полной копии. В swapchain копируется целый кадр: его буфер нельзя
/// считать сохранённым между Present (flip-discard).
fn resolve_retained(
    encoder: &mut wgpu::CommandEncoder,
    saved: &wgpu::Texture,
    scratch: &wgpu::Texture,
    output: &wgpu::Texture,
    region: [u32; 4],
) {
    if region != [0, 0, saved.width(), saved.height()] {
        let [x, y, w, h] = region;
        let origin = wgpu::Origin3d { x, y, z: 0 };
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                origin,
                ..scratch.as_image_copy()
            },
            wgpu::TexelCopyTextureInfo {
                origin,
                ..saved.as_image_copy()
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }
    encoder.copy_texture_to_texture(saved.as_image_copy(), output.as_image_copy(), output.size());
}

impl Render {
    /// Поднимает GPU для окна по цепочке «аппаратный → WARP».
    ///
    /// `requested` — момент вызова `Host::run`: от него считается
    /// `GpuInfo::init` на любом пути (прогрев или откат).
    ///
    /// `prewarm` — GPU, поднятый заранее в рабочем потоке: его ждёт блокирующий
    /// `join` (разовое ожидание, не опрос). Если прогрев не удался или его
    /// адаптер не показывает в это окно, GPU строится обычным путём с
    /// поверхностью, и цепочка «аппаратный → WARP» не меняется.
    pub fn new(
        window: Arc<Window>,
        gpu: &GpuConfig,
        transparent: bool,
        prewarm: Option<Prewarm>,
        requested: Instant,
    ) -> Result<(Self, GpuInfo), String> {
        let s = window.inner_size();
        let size = (s.width, s.height);
        let warm = prewarm.and_then(Prewarm::finish);
        let (core, a, warm_renderer) = match warm.map(|w| Self::attach(&window, w, requested)) {
            Some(Ok(t)) => t,
            other => {
                if let Some(Err(e)) = other {
                    tracing::warn!("прогретый GPU не подошёл окну: {e}");
                }
                let (core, a) = acquire_gpu(&window, gpu, transparent, requested)?;
                (core, a, None)
            }
        };
        let Configured {
            config,
            ok,
            renderer,
            info,
        } = configure_gpu(
            &a,
            &core.device,
            &core.flags,
            transparent,
            size,
            warm_renderer,
        )?;
        let flags = core.flags.clone();
        let surface = a.surface;
        Ok((
            Self {
                window,
                gpu: *gpu,
                transparent,
                core: Some(core),
                surface: Some(surface),
                config,
                configured: ok,
                renderer: Some(renderer),
                flags,
                info: info.clone(),
                dead: AtomicBool::new(false),
                last_tess: Duration::ZERO,
                last_gpu: Duration::ZERO,
                last_acquire: Duration::ZERO,
                memo: PaintMemo::default(),
                retained: None,
                capture: None,
                damage: crate::damage::DamageMemo::default(),
                budget: TextureBudget::default(),
            },
            info,
        ))
    }

    /// Создаёт поверхность прогретого instance и проверяет, что адаптер
    /// прогрева её показывает.
    fn attach(
        window: &Arc<Window>,
        w: Warm,
        requested: Instant,
    ) -> Result<(Core, Acquired, Option<egui_wgpu::Renderer>), String> {
        let surface = w
            .instance
            .create_surface(Arc::clone(window))
            .map_err(|e| format!("create_surface: {e}"))?;
        if !w.adapter.is_surface_supported(&surface) {
            return Err("адаптер не поддерживает поверхность окна".to_owned());
        }
        let Warm {
            instance,
            adapter,
            device,
            queue,
            tier,
            flags,
            renderer,
            took,
        } = w;
        Ok((
            Core {
                instance,
                device,
                queue,
                flags,
            },
            Acquired {
                surface,
                adapter,
                tier,
                start: requested,
                prewarm_ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
            },
            Some(renderer),
        ))
    }

    /// Сведения о текущем GPU (обновляются после `RecreateDevice`).
    pub fn gpu_info(&self) -> &GpuInfo {
        &self.info
    }

    /// Был ли с прошлого вызова неперехваченный сбой wgpu (валидация и т. п.).
    /// Хост учитывает его как сбой в `SurfaceHealth`.
    pub fn take_fault(&self) -> bool {
        self.flags.fault.swap(false, Ordering::AcqRel)
    }

    /// Было ли с прошлого вызова потеряно устройство. Хост отвечает
    /// `recover(RecreateDevice)`.
    pub fn take_lost(&self) -> bool {
        let lost = self.flags.lost.swap(false, Ordering::AcqRel);
        if lost {
            // Флаг потери разовый, а само устройство мертво, пока его не
            // пересоздали: запоминаем это отдельно.
            self.dead.store(true, Ordering::Release);
        }
        lost
    }

    /// Устройство мертво (потеряно или не пересоздалось).
    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    /// Меняет размер поверхности. `true` — размер действительно изменился.
    /// Нулевой размер (свёрнуто) игнорируется.
    pub fn resize(&mut self, w: u32, h: u32) -> bool {
        if w == 0 || h == 0 || (w == self.config.width && h == self.config.height) {
            return false;
        }
        self.config.width = w;
        self.config.height = h;
        self.invalidate();
        self.configure();
        true
    }

    /// Настраивает текущую поверхность; исход — в `configured`.
    fn configure(&mut self) {
        if let (Some(s), Some(core)) = (&self.surface, &self.core) {
            self.configured = configure_surface(s, &core.device, &self.flags, &self.config);
        }
    }

    /// Выполняет фазу GPU, превращая панику в [`DrawFault`]. После паники
    /// рендерер egui остался посреди работы, а устройству верить нельзя: первое
    /// освобождается, второе помечается мёртвым.
    fn contain<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> Result<R, DrawFault> {
        catch_unwind(AssertUnwindSafe(|| f(self))).map_err(|p| self.condemn(p.as_ref()))
    }

    fn condemn(&mut self, p: &(dyn Any + Send)) -> DrawFault {
        let message = panic_message(p);
        let signalled = self.is_dead() || self.flags.pending();
        // Сигналы учтены этим исходом: второй раз их считать нельзя.
        self.flags.clear();
        self.dead.store(true, Ordering::Release);
        let renderer = self.renderer.take();
        // Освобождение ресурсов мёртвого устройства тоже может паниковать.
        if catch_unwind(AssertUnwindSafe(|| {
            self.invalidate();
            drop(renderer);
        }))
        .is_err()
        {
            tracing::error!("паника при освобождении ресурсов GPU");
        }
        if signalled {
            tracing::error!("сбой GPU при отрисовке: {message}");
            DrawFault::Gpu
        } else {
            DrawFault::Panic(message)
        }
    }

    /// Нет неразобранных сигналов wgpu: показанному кадру можно верить.
    pub fn is_clean(&self) -> bool {
        !self.is_dead() && !self.flags.pending()
    }

    /// Размер поверхности в физических пикселях (последний ненулевой).
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [self.config.width, self.config.height]
    }

    /// Максимальная сторона текстуры для egui.
    pub fn max_texture_side(&self) -> usize {
        self.core
            .as_ref()
            .map_or(MAX_EGUI_TEXTURE_SIDE, |c| {
                c.device.limits().max_texture_dimension_2d
            })
            .min(MAX_EGUI_TEXTURE_SIDE) as usize
    }

    /// Берёт текстуру поверхности или сообщает статус.
    pub fn acquire(&mut self) -> Result<wgpu::SurfaceTexture, SurfaceStatus> {
        let r = self
            .contain(Self::acquire_inner)
            .unwrap_or(Err(SurfaceStatus::Lost));
        if r.is_err() {
            // Кадр не состоится: что на экране, неизвестно.
            self.memo.invalidate();
            self.damage.invalidate();
            self.retained = None;
            self.capture = None;
        }
        r
    }

    fn acquire_inner(&mut self) -> Result<wgpu::SurfaceTexture, SurfaceStatus> {
        if let Some(status) = forced_status(self.is_dead(), self.surface.is_some()) {
            return Err(status);
        }
        let Some(surface) = &self.surface else {
            return Err(SurfaceStatus::Lost);
        };
        if !self.configured {
            return Err(SurfaceStatus::Unconfigured);
        }
        let t0 = Instant::now();
        let got = surface.get_current_texture();
        self.last_acquire = t0.elapsed();
        let status = status_of(&got);
        match got {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Ok(t),
            _ => {
                // Отказ захвата учитывается статусом; те же события в флагах
                // дали бы второй счёт на следующем проходе.
                self.flags.fault.store(false, Ordering::Release);
                if self.take_lost() {
                    return Err(SurfaceStatus::Lost);
                }
                Err(status)
            }
        }
    }

    /// Восстановление по действию `SurfaceHealth`. Прочие действия — no-op.
    ///
    /// * `Reconfigure` — `configure` на текущем размере.
    /// * `RecreateSurface` — новая поверхность присваивается в `self.surface`
    ///   (старая освобождается и снимает свой swapchain с HWND) и только
    ///   затем настраивается.
    /// * `RecreateDevice` — сначала освобождается всё старое
    ///   ([`Self::release`]), затем `acquire_gpu` и настройка новой поверхности.
    ///   Не удалось — объектов GPU нет, устройство считается мёртвым. Сведения о новом GPU — в
    ///   [`Self::gpu_info`]. Текстуры egui потеряны: хост вызывает
    ///   [`Self::restore_textures`] и `Driver::device_lost`.
    ///
    /// Ошибка — `Err`; хост переходит в `Broken`. Неудача одной настройки сюда
    /// не относится: её увидит следующий захват (`Unconfigured`).
    pub fn recover(&mut self, action: SurfaceAction) -> Result<(), String> {
        self.contain(|r| r.recover_inner(action))
            .unwrap_or_else(|f| Err(format!("паника: {f:?}")))
    }

    fn recover_inner(&mut self, action: SurfaceAction) -> Result<(), String> {
        self.invalidate();
        match action {
            SurfaceAction::Reconfigure => {
                self.configure();
                Ok(())
            }
            SurfaceAction::RecreateSurface => {
                let Some(core) = &self.core else {
                    return Err("устройства нет".to_owned());
                };
                let surface = core
                    .instance
                    .create_surface(Arc::clone(&self.window))
                    .map_err(|e| format!("create_surface: {e}"))?;
                // Присваивание освобождает старую поверхность до `configure`.
                self.surface = Some(surface);
                self.configure();
                Ok(())
            }
            SurfaceAction::RecreateDevice => {
                let r = self.recreate_device();
                // Пока пересоздание не удалось, устройство считается мёртвым:
                // следующий `acquire` снова приведёт к `RecreateDevice`.
                self.dead.store(r.is_err(), Ordering::Release);
                r
            }
            _ => Ok(()),
        }
    }

    /// Освобождает всё, что держит устройство: рендерер → текстуры → поверхность
    /// → ожидание GPU → очередь, устройство и instance (его адаптеры тоже держат
    /// `ID3D12Device`).
    fn release(&mut self) {
        self.invalidate();
        self.renderer = None;
        self.surface = None;
        self.configured = false;
        if let Some(core) = self.core.take() {
            if let Err(e) = core.device.poll(wgpu::PollType::wait_indefinitely()) {
                tracing::debug!("poll перед освобождением устройства: {e}");
            }
        }
    }

    fn recreate_device(&mut self) -> Result<(), String> {
        let size = (self.config.width, self.config.height);
        // Старое освобождается ДО создания нового. D3D12 держит одно устройство
        // на адаптер, пока на него есть ссылки: после потери тот же адаптер
        // отдавал бы прежнее, уже удалённое устройство. Окно молча переезжало на
        // другую видеокарту или WARP, а без них не восстанавливалось вовсе.
        self.release();
        let (core, a) = acquire_gpu(&self.window, &self.gpu, self.transparent, Instant::now())?;
        self.flags = core.flags.clone();
        let Configured {
            config,
            ok,
            renderer,
            info,
        } = configure_gpu(&a, &core.device, &core.flags, self.transparent, size, None)?;
        self.core = Some(core);
        self.surface = Some(a.surface);
        self.config = config;
        self.configured = ok;
        self.renderer = Some(renderer);
        // `prewarm_ms` — длительность прогрева при запуске: пересоздание её
        // не меняет, значение переносится (иначе после пересоздания был бы 0).
        let prewarm_ms = self.info.prewarm_ms;
        self.info = GpuInfo { prewarm_ms, ..info };
        // Новый рендерер: текстур в нём нет, атлас загрузит `restore_textures`.
        self.budget = TextureBudget::default();
        Ok(())
    }

    /// Заново загружает атлас шрифтов egui в новый рендерер (после
    /// `RecreateDevice`) и сбрасывает кэш картинок egui. Собственные текстуры
    /// приложения восстанавливает `HostApp::on_device_lost`.
    pub fn restore_textures(&mut self, ctx: &egui::Context) {
        self.invalidate();
        if self.renderer.is_none() {
            return;
        }
        ctx.forget_all_images();
        let image = ctx.fonts(|f| f.image());
        let delta = egui::epaint::ImageDelta::full(image, egui::TextureOptions::LINEAR);
        // Сбой помечает устройство мёртвым: дальше его увидит захват.
        let _ = self.contain(|r| {
            if let (Some(renderer), Some(core)) = (r.renderer.as_mut(), &r.core) {
                renderer.update_texture(
                    &core.device,
                    &core.queue,
                    egui::TextureId::Managed(0),
                    &delta,
                );
            }
        });
    }

    /// Забывает показанный кадр: следующий рисуется обязательно (первый кадр,
    /// показ окна, `Occluded`, смена темы или масштаба, любое сомнение).
    pub fn invalidate(&mut self) {
        self.memo.invalidate();
        self.damage.invalidate();
        self.retained = None;
        self.capture = None;
    }

    /// Совпадает ли кадр с показанным (см. [`crate::memo`]). `true` — GPU не
    /// трогать. Дельта текстур должна быть пуста, иначе кадр не совпадает.
    ///
    /// Каждый вызов — проход UI в момент `now` (нужен паузе отказа от
    /// сравнения, см. [`crate::memo::BACKOFF_AFTER`]).
    pub fn unchanged(
        &mut self,
        ctx: &egui::Context,
        out: &egui::FullOutput,
        clear: egui::Color32,
        now: Instant,
    ) -> bool {
        self.memo.tick(now);
        if self.renderer.is_none() || !self.memo.comparing() {
            return false;
        }
        let key = self.key(ctx, out.pixels_per_point, clear);
        let same = self
            .memo
            .unchanged(&out.shapes, key, !out.textures_delta.is_empty());
        if same {
            self.memo.note_skip();
        }
        same
    }

    fn key(&self, ctx: &egui::Context, pixels_per_point: f32, clear: egui::Color32) -> FrameKey {
        FrameKey {
            pixels_per_point,
            size: [self.config.width, self.config.height],
            clear,
            tessellation: ctx.tessellation_options(|o| *o),
        }
    }

    /// Применяет дельты текстур без поверхности: проход UI уже состоялся, а
    /// захват не удался. Без этого дельта пропала бы (в debug egui паникует).
    pub fn apply_textures_only(&mut self, textures_delta: &mut egui::TexturesDelta) {
        self.memo.invalidate();
        self.damage.invalidate();
        self.retained = None;
        self.capture = None;
        // Паника — сбой GPU: её увидит следующий захват (устройство мертво).
        let _ = self.contain(|r| {
            if let (Some(renderer), Some(core)) = (r.renderer.as_mut(), &r.core) {
                apply_set(
                    renderer,
                    &core.device,
                    &core.queue,
                    textures_delta,
                    &mut r.budget,
                );
                apply_free(renderer, textures_delta, &mut r.budget);
            }
        });
        // Неприменённое потеряно вместе с рендерером; новому атлас целиком
        // отдаст `restore_textures`.
        textures_delta.clear();
    }

    /// Кадр скрытого окна: дельты текстур применяются, запросы снимка из
    /// `shots` рисуются в текстуру захвата без поверхности
    /// (`CaptureState::copy_textures(.., None, ..)`) и отдаются обратным
    /// вызовам; на экран ничего не выводится. Невыполнимые запросы остаются в
    /// `shots`. Память показанного кадра сбрасывается: атлас мог измениться.
    pub fn draw_offscreen(
        &mut self,
        ctx: &egui::Context,
        out: &mut egui::FullOutput,
        clear: egui::Color32,
        shots: &mut Vec<egui::ScreenshotCallback>,
    ) -> Result<(), DrawFault> {
        let r = self.contain(|r| r.draw_offscreen_inner(ctx, out, clear, shots));
        out.textures_delta.clear();
        r
    }

    fn draw_offscreen_inner(
        &mut self,
        ctx: &egui::Context,
        out: &mut egui::FullOutput,
        clear: egui::Color32,
        shots: &mut Vec<egui::ScreenshotCallback>,
    ) {
        let shapes = std::mem::take(&mut out.shapes);
        let pixels_per_point = out.pixels_per_point;
        let textures_delta = &mut out.textures_delta;
        self.memo.invalidate();
        self.damage.invalidate();
        let capture = !shots.is_empty() && self.capture_supported();
        let (Some(renderer), Some(core)) = (self.renderer.as_mut(), &self.core) else {
            return;
        };
        apply_set(
            renderer,
            &core.device,
            &core.queue,
            textures_delta,
            &mut self.budget,
        );
        if capture {
            let size = wgpu::Extent3d {
                width: self.config.width,
                height: self.config.height,
                depth_or_array_layers: 1,
            };
            let (device, format) = (&core.device, self.config.format);
            let state = self
                .capture
                .get_or_insert_with(|| egui_wgpu::capture::CaptureState::new(device, size, format));
            state.update(device, size);
            let jobs = ctx.tessellate(shapes, pixels_per_point);
            let screen = ScreenDescriptor {
                size_in_pixels: [size.width, size.height],
                pixels_per_point,
            };
            let mut encoder = core
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("egui hidden capture"),
                });
            let user_cmds =
                renderer.update_buffers(&core.device, &core.queue, &mut encoder, &jobs, &screen);
            let view = state
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            egui_pass(renderer, &mut encoder, &view, &jobs, &screen, clear);
            let buffer = state.copy_textures(&core.device, None, &mut encoder);
            core.queue
                .submit(user_cmds.into_iter().chain([encoder.finish()]));
            state.read_screen_rgba(buffer, std::mem::take(shots));
            if let Err(e) = core.device.poll(wgpu::PollType::wait_indefinitely()) {
                tracing::warn!("снимок скрытого окна: ожидание GPU: {e}");
            }
        }
        apply_free(renderer, textures_delta, &mut self.budget);
    }

    /// Рисует кадр и показывает его.
    ///
    /// Порядок: дельты текстур → буферы → проход → `submit` → освобождение
    /// текстур (после `submit`, пока команды их ещё используют) →
    /// `pre_present_notify` → `present`. `TexturesDelta` гасится целиком при
    /// любом исходе (она живёт у вызывающего: её `Drop` с остатком во время
    /// раскрутки паники оборвал бы процесс). `Ok` — `present` вызван; верен ли
    /// кадр, скажет [`Self::is_clean`]. Запросы снимка из `shots` выполняются
    /// этим кадром (вектор пустеет); невыполненные остаются.
    pub fn draw(
        &mut self,
        frame: wgpu::SurfaceTexture,
        ctx: &egui::Context,
        out: &mut egui::FullOutput,
        clear: egui::Color32,
        window: &Window,
        shots: &mut Vec<egui::ScreenshotCallback>,
    ) -> Result<(), DrawFault> {
        let r = self.contain(|r| r.draw_inner(frame, ctx, out, clear, window, shots));
        out.textures_delta.clear();
        // Рендерера нет — `draw_inner` ничего не показал.
        if r.is_ok() && self.renderer.is_none() {
            return Err(DrawFault::Gpu);
        }
        r
    }

    fn draw_inner(
        &mut self,
        frame: wgpu::SurfaceTexture,
        ctx: &egui::Context,
        out: &mut egui::FullOutput,
        clear: egui::Color32,
        window: &Window,
        shots: &mut Vec<egui::ScreenshotCallback>,
    ) {
        let mut shapes = std::mem::take(&mut out.shapes);
        let pixels_per_point = out.pixels_per_point;
        let textures_delta = &mut out.textures_delta;
        // Пока кадр не показан, помнить о прежнем нельзя: `begin_draw` сбрасывает
        // память, а любой выход до `present` оставляет её пустой.
        let key = self.key(ctx, pixels_per_point, clear);
        // Снимок: кадр целиком в текстуру захвата (поверхность COPY_SRC не
        // обязана поддерживать), оттуда — на экран и в буфер чтения.
        let capture = !shots.is_empty() && self.capture_supported();
        if !shots.is_empty() && !capture {
            tracing::warn!(
                format = ?self.config.format,
                "снимок кадра не поддержан форматом поверхности: запрос отброшен"
            );
            shots.clear();
        }
        let retained = !capture
            && self.config.usage.contains(wgpu::TextureUsages::COPY_DST)
            && self.info.tier == GpuTier::Warp;
        let region = if retained {
            self.damage.region(&shapes, key, !textures_delta.is_empty())
        } else {
            [0, 0, self.config.width, self.config.height]
        };
        if let (true, None, Some(core)) = (retained, &self.retained, &self.core) {
            let desc = wgpu::TextureDescriptor {
                label: Some("WARP retained frame"),
                size: wgpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            };
            self.retained = Some((
                core.device.create_texture(&desc),
                core.device.create_texture(&desc),
            ));
        }
        let (Some(renderer), Some(core)) = (self.renderer.as_mut(), &self.core) else {
            self.invalidate();
            return;
        };
        self.memo.begin_draw(&shapes, key);
        if retained {
            self.damage.record(&shapes, key);
        }
        if retained && region != [0, 0, self.config.width, self.config.height] {
            restrict_shapes(&mut shapes, region, pixels_per_point);
        }
        let t0 = Instant::now();
        let mut jobs = {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("tessellate");
            ctx.tessellate(shapes, pixels_per_point)
        };
        self.last_tess = t0.elapsed();
        if retained {
            restrict_jobs(&mut jobs, region, pixels_per_point);
        }

        let t1 = Instant::now();
        #[cfg(feature = "prof")]
        let _zone = prof_core::profile_scope!("gpu");
        {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("textures");
            apply_set(
                renderer,
                &core.device,
                &core.queue,
                textures_delta,
                &mut self.budget,
            );
        }
        if capture {
            let size = frame.texture.size();
            let format = self.config.format;
            let device = &core.device;
            self.capture
                .get_or_insert_with(|| egui_wgpu::capture::CaptureState::new(device, size, format))
                .update(device, size);
            // Сохранённый кадр WARP этот кадр не получил: следующий — целиком.
            self.damage.invalidate();
        }
        let target = match (&self.capture, &self.retained) {
            (Some(c), _) if capture => &c.texture,
            (_, Some((saved, scratch))) if retained => retained_target(saved, scratch, region),
            _ => &frame.texture,
        };
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = core
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui encoder"),
            });
        let screen = ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        let user_cmds = {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("buffers");
            renderer.update_buffers(&core.device, &core.queue, &mut encoder, &jobs, &screen)
        };
        #[cfg(feature = "prof")]
        let zone_encode = prof_core::profile_scope!("encode");
        egui_pass(renderer, &mut encoder, &view, &jobs, &screen, clear);
        let capture_buffer = match self.capture.as_mut() {
            Some(c) if capture => Some(c.copy_textures(&core.device, Some(&frame), &mut encoder)),
            _ => None,
        };
        if let (true, Some((saved, scratch))) = (retained, &self.retained) {
            resolve_retained(&mut encoder, saved, scratch, &frame.texture, region);
        }
        let cmd = encoder.finish();
        #[cfg(feature = "prof")]
        drop(zone_encode);
        {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("submit");
            core.queue.submit(user_cmds.into_iter().chain([cmd]));
        }
        if let (Some(buffer), Some(c)) = (capture_buffer, &self.capture) {
            c.read_screen_rgba(buffer, std::mem::take(shots));
            // Обратные вызовы — при отображении буфера; ждать следующего
            // кадра нельзя (его может не быть), поэтому дожидаемся здесь.
            if let Err(e) = core.device.poll(wgpu::PollType::wait_indefinitely()) {
                tracing::warn!("снимок кадра: ожидание GPU: {e}");
            }
        }
        {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("textures");
            apply_free(renderer, textures_delta, &mut self.budget);
        }
        window.pre_present_notify();
        {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("present");
            core.queue.present(frame);
        }
        self.memo.presented(true);

        self.last_gpu = t1.elapsed();
    }

    /// Снимок читает `Rgba8Unorm`/`Bgra8Unorm` (`CaptureState::read_screen_rgba`).
    fn capture_supported(&self) -> bool {
        matches!(
            self.config.format,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
        ) && self.config.width > 0
            && self.config.height > 0
    }

    /// Освобождение при выходе (порядок — в [`Self::release`]).
    pub fn shutdown(mut self) {
        // Паника здесь отняла бы у вызывающего приложение, уже прошедшее `on_exit`.
        let r = catch_unwind(AssertUnwindSafe(move || self.release()));
        if let Err(p) = r {
            tracing::error!("паника при освобождении GPU: {}", panic_message(p.as_ref()));
        }
    }
}

#[cfg(test)]
#[path = "render_damage_tests.rs"]
mod damage_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use SurfaceAction::*;
    use SurfaceStatus as S;

    #[test]
    fn transparent_means_premultiplied_was_chosen() {
        use wgpu::CompositeAlphaMode as M;
        assert!(gpu_transparent(true, M::PreMultiplied));
        assert!(!gpu_transparent(true, M::Opaque), "откат на непрозрачное");
        assert!(!gpu_transparent(false, M::PreMultiplied));
        assert!(!gpu_transparent(false, M::Opaque));
    }

    #[test]
    fn alpha_falls_back_to_opaque_without_premultiplied() {
        use wgpu::CompositeAlphaMode as M;
        assert_eq!(
            choose_alpha(&[M::Opaque, M::PreMultiplied]),
            (M::PreMultiplied, true)
        );
        assert_eq!(
            choose_alpha(&[M::Opaque, M::PostMultiplied]),
            (M::Opaque, false)
        );
        assert_eq!(choose_alpha(&[]), (M::Opaque, false));
    }

    #[test]
    fn ok_resets_and_draws() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
        assert_eq!(h.on_status(S::Ok), Draw);
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
    }

    #[test]
    fn outdated_reconfigures() {
        assert_eq!(SurfaceHealth::new().on_status(S::Outdated), Reconfigure);
    }

    #[test]
    fn lost_twice_recreates_device() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status(S::Lost), RecreateSurface);
        assert_eq!(h.on_status(S::Lost), RecreateDevice);
    }

    #[test]
    fn three_failures_in_a_row_break() {
        let mut h = SurfaceHealth::new();
        h.on_status(S::Timeout);
        h.on_status(S::Other);
        assert_eq!(h.on_status(S::Outdated), Broken);
    }

    #[test]
    fn occluded_counts_as_failure_but_not_broken_alone() {
        assert_eq!(SurfaceHealth::new().on_status(S::Occluded), RetryNextSlot);
    }

    #[test]
    fn reset_for_retry_keeps_the_recreation_budget() {
        let mut h = SurfaceHealth::new();
        // Бюджет пересозданий исчерпан: следующий отказ — сразу Broken.
        for _ in 0..3 {
            h.on_device_lost();
        }
        h.on_status(S::Lost);
        h.reset_for_retry();
        assert_eq!(
            h.on_device_lost(),
            Broken,
            "попытка по данным не открывает бюджет заново"
        );
        assert_eq!(
            h.on_status(S::Lost),
            RecreateSurface,
            "счётчики сбоев чисты"
        );
        h.reset();
        assert_eq!(
            h.on_device_lost(),
            RecreateDevice,
            "полный сброс — как раньше"
        );
    }

    #[test]
    fn reset_clears_counters() {
        let mut h = SurfaceHealth::new();
        h.on_status(S::Lost);
        h.reset();
        assert_eq!(h.on_status(S::Lost), RecreateSurface);
    }

    #[test]
    fn non_lost_failure_breaks_lost_streak() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status(S::Lost), RecreateSurface);
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
        assert_eq!(h.on_status(S::Lost), Broken); // третий сбой подряд
    }

    #[test]
    fn tier_order_without_warp_is_hardware_only() {
        let cfg = GpuConfig {
            power: GpuPower::LowPower,
            allow_warp: false,
        };
        assert_eq!(tier_order(&cfg, false), vec![(false, GpuTier::Hardware)]);
    }

    #[test]
    fn tier_order_with_warp_falls_back() {
        let cfg = GpuConfig {
            power: GpuPower::HighPerformance,
            allow_warp: true,
        };
        assert_eq!(
            tier_order(&cfg, false),
            vec![(false, GpuTier::Hardware), (true, GpuTier::Warp)]
        );
    }

    #[test]
    fn forced_warp_skips_hardware_only_when_warp_is_allowed() {
        let allowed = GpuConfig {
            power: GpuPower::LowPower,
            allow_warp: true,
        };
        assert_eq!(tier_order(&allowed, true), vec![(true, GpuTier::Warp)]);
        // Запрет WARP сильнее диагностического переключателя.
        let denied = GpuConfig {
            allow_warp: false,
            ..allowed
        };
        assert_eq!(tier_order(&denied, true), vec![(false, GpuTier::Hardware)]);
    }

    #[test]
    fn device_limits_shrink_only_the_descriptor_heap() {
        let d = wgpu::Limits::default();
        let l = device_limits(&d);
        assert!(l.max_non_sampler_bindings < d.max_non_sampler_bindings);
        assert!(l.max_non_sampler_bindings >= 65_536);
        assert_eq!(l.max_texture_dimension_2d, d.max_texture_dimension_2d);
        assert_eq!(l.max_bind_groups, d.max_bind_groups);
    }

    #[test]
    fn surface_side_follows_the_adapter_up_to_the_dx12_maximum() {
        let side = |max| {
            device_limits(&wgpu::Limits {
                max_texture_dimension_2d: max,
                ..wgpu::Limits::default()
            })
            .max_texture_dimension_2d
        };
        assert_eq!(side(4096), 4096, "больше, чем есть, просить нельзя");
        assert_eq!(side(16_384), 16_384, "окно шире 8192 настраивается");
        assert_eq!(side(32_768), 16_384);
    }

    #[test]
    fn unconfigured_surface_is_configured_again_then_recreated() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status(S::Unconfigured), Reconfigure);
        assert_eq!(h.on_status(S::Unconfigured), RecreateSurface);
        assert_eq!(h.on_status(S::Unconfigured), Broken);
        h.reset_for_retry();
        assert_eq!(h.on_status(S::Unconfigured), Reconfigure, "лестница заново");
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
        h.reset();
        h.on_status(S::Unconfigured);
        h.on_status(S::Ok);
        assert_eq!(h.on_status(S::Unconfigured), Reconfigure);
    }

    #[test]
    fn delta_applicable_guards_patches_of_missing_textures() {
        assert!(delta_applicable(false, false));
        assert!(delta_applicable(true, true));
        assert!(delta_applicable(false, true));
        assert!(!delta_applicable(true, false));
    }

    #[test]
    fn status_of_maps_non_texture_variants() {
        use wgpu::CurrentSurfaceTexture as C;
        assert_eq!(status_of(&C::Timeout), S::Timeout);
        assert_eq!(status_of(&C::Occluded), S::Occluded);
        assert_eq!(status_of(&C::Outdated), S::Outdated);
        assert_eq!(status_of(&C::Lost), S::Lost);
        assert_eq!(status_of(&C::Validation), S::Unconfigured);
    }

    #[test]
    fn persistent_loss_reaches_broken_without_external_resets() {
        // Протокол хоста: `Lost` -> RecreateSurface/RecreateDevice, счётчик не
        // сбрасывается (его сбрасывает только удачный захват).
        let mut h = SurfaceHealth::new();
        let mut steps = 0;
        loop {
            steps += 1;
            if h.on_status(S::Lost) == Broken {
                break;
            }
            assert!(steps < 10, "бесконечная череда потерь");
        }
        assert!(steps <= 3, "Broken за {steps} шагов");
    }

    #[test]
    fn device_lost_after_two_timeouts_recreates_instead_of_breaking() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
        assert_eq!(h.on_device_lost(), RecreateDevice);
    }

    #[test]
    fn repeated_device_loss_without_success_breaks() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_device_lost(), RecreateDevice);
        assert_eq!(h.on_device_lost(), RecreateDevice);
        assert_eq!(h.on_device_lost(), Broken);
    }

    #[test]
    fn successful_acquire_clears_the_recreation_budget() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_device_lost(), RecreateDevice);
        assert_eq!(h.on_device_lost(), RecreateDevice);
        assert_eq!(h.on_status(S::Ok), Draw);
        assert_eq!(h.on_device_lost(), RecreateDevice);
    }

    #[test]
    fn external_reset_restarts_the_ladder_after_broken() {
        let mut h = SurfaceHealth::new();
        h.on_status(S::Timeout);
        h.on_status(S::Other);
        assert_eq!(h.on_status(S::Outdated), Broken);
        // Внешнее событие окна выводит из Broken.
        h.reset();
        assert_eq!(h.on_status(S::Lost), RecreateSurface);
        assert_eq!(h.on_status(S::Lost), RecreateDevice);
    }

    #[test]
    fn forced_status_is_lost_when_dead_or_surfaceless() {
        assert_eq!(forced_status(false, true), None);
        assert_eq!(forced_status(true, true), Some(S::Lost));
        assert_eq!(forced_status(false, false), Some(S::Lost));
        assert_eq!(forced_status(true, false), Some(S::Lost));
    }

    #[test]
    fn dead_device_escalates_to_recreate_on_the_first_failure() {
        let mut h = SurfaceHealth::new();
        // Любой статус, не только `Lost`: сразу на пересоздание устройства.
        assert_eq!(h.on_status_with(S::Other, true), RecreateDevice);
        assert_eq!(h.on_status_with(S::Lost, true), RecreateDevice);
        // Бюджет исчерпан — Broken, а не вечный цикл.
        assert_eq!(h.on_status_with(S::Lost, true), Broken);
    }

    #[test]
    fn broken_after_failed_recreations_retries_after_an_external_reset() {
        let mut h = SurfaceHealth::new();
        // Сценарий I2: пересоздание устройства не удаётся, устройство мертво.
        let mut steps = Vec::new();
        for _ in 0..3 {
            steps.push(h.on_status_with(S::Lost, true));
        }
        assert_eq!(steps, vec![RecreateDevice, RecreateDevice, Broken]);
        // Внешнее событие окна выводит из Broken: первая же неудача снова
        // ведёт к пересозданию устройства (а не к `Other` x3 -> Broken).
        h.reset();
        assert_eq!(h.on_status_with(S::Lost, true), RecreateDevice);
        // Удачный захват на живом устройстве возвращает обычную лестницу.
        assert_eq!(h.on_status_with(S::Ok, false), Draw);
        assert_eq!(h.on_status_with(S::Timeout, false), RetryNextSlot);
    }

    #[test]
    fn live_device_keeps_the_ordinary_ladder() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status_with(S::Lost, false), RecreateSurface);
        assert_eq!(h.on_status_with(S::Outdated, false), Reconfigure);
    }

    #[test]
    fn transient_timeout_after_good_recovery_is_not_broken() {
        let mut h = SurfaceHealth::new();
        h.on_status(S::Timeout);
        assert_eq!(h.on_device_lost(), RecreateDevice);
        assert_eq!(h.on_status(S::Ok), Draw);
        assert_eq!(h.on_status(S::Timeout), RetryNextSlot);
    }

    #[test]
    fn lost_twice_through_acquire_counts_toward_the_recreation_budget() {
        let mut h = SurfaceHealth::new();
        assert_eq!(h.on_status(S::Lost), RecreateSurface);
        assert_eq!(h.on_status(S::Lost), RecreateDevice);
        assert_eq!(h.on_device_lost(), RecreateDevice);
        assert_eq!(h.on_device_lost(), Broken);
    }

    #[test]
    fn init_is_measured_from_the_window_request_not_from_a_restart() {
        // Откат на обычный путь не должен перезапускать часы: время ожидания
        // считается от `requested`, а не от момента, когда начался откат.
        let requested = Instant::now();
        let later = requested + Duration::from_millis(250);
        assert_eq!(init_elapsed(requested, later), Duration::from_millis(250));
        // Часы не идут назад.
        assert_eq!(init_elapsed(later, requested), Duration::ZERO);
    }

    #[test]
    fn descriptor_exhaustion_is_recognised_in_device_lost_reports() {
        assert!(is_descriptor_exhaustion(
            "Unknown",
            "Unable to allocate descriptors"
        ));
        assert!(is_descriptor_exhaustion("OutOfMemory", ""));
        assert!(is_descriptor_exhaustion("Unknown", "ran out of memory"));
        assert!(!is_descriptor_exhaustion("Destroyed", "device removed"));
    }

    #[test]
    fn texture_budget_warns_once_at_eighty_percent() {
        let mut b = TextureBudget::default();
        for _ in 0..79 {
            b.added();
        }
        assert!(!b.take_warning(100));
        b.added();
        assert!(b.take_warning(100), "80 из 100: предупреждение");
        assert!(!b.take_warning(100), "второй раз не предупреждаем");
        b.freed();
        b.added();
        assert!(!b.take_warning(100), "после освобождения тоже один раз");
        assert_eq!(b.live, 80);
    }

    #[test]
    fn texture_budget_free_never_underflows() {
        let mut b = TextureBudget::default();
        b.freed();
        assert_eq!(b.live, 0);
    }

    #[test]
    fn prewarm_drop_joins_the_worker() {
        use std::sync::atomic::AtomicBool;
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        let p = Prewarm::with_worker(None, move |rx| {
            // Хост отброшен: `recv` вернёт ошибку, затем «долгая» работа.
            let _ = rx.recv();
            std::thread::sleep(Duration::from_millis(150));
            flag.store(true, Ordering::Release);
            Err("тест".to_owned())
        })
        .expect("поток");
        drop(p);
        assert!(
            done.load(Ordering::Acquire),
            "Drop обязан дождаться конца рабочего потока"
        );
    }

    #[test]
    fn prewarm_matches_same_config() {
        let g = GpuConfig::default();
        assert!(prewarm_matches((&g, false), &g, false));
        assert!(prewarm_matches((&g, true), &g, true));
    }

    #[test]
    fn prewarm_rejects_different_gpu_config() {
        let a = GpuConfig::default();
        let b = GpuConfig {
            allow_warp: !a.allow_warp,
            ..a
        };
        assert!(!prewarm_matches((&a, false), &b, false));
    }

    #[test]
    fn prewarm_rejects_different_transparency() {
        let g = GpuConfig::default();
        assert!(!prewarm_matches((&g, false), &g, true));
        assert!(!prewarm_matches((&g, true), &g, false));
    }
}
