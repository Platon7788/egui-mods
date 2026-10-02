//! Отрисовка wgpu и политика ошибок поверхности.
//!
//! [`SurfaceHealth`] и [`status_of`]/[`tier_order`] — чистая логика с
//! модульными тестами. [`Render`] — тонкая обёртка над wgpu/egui-wgpu; без GPU
//! её не проверить, она покрывается оконными тестами `Host`.
//!
//! Конвейер кадра: `acquire` → `draw` (или `skip`, если кадр не рисуется, но
//! `TexturesDelta` надо погасить — egui паникует, если дельта потеряна).

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_wgpu::{RendererOptions, ScreenDescriptor};
use winit::window::Window;

use crate::config::{GpuConfig, GpuPower};
use crate::info::{GpuInfo, GpuTier};

/// Результат попытки получить текстуру поверхности.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceStatus {
    Ok,
    Outdated,
    Lost,
    Timeout,
    Occluded,
    Other,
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

/// Счётчик подряд идущих сбоев поверхности. Три сбоя подряд — `Broken`,
/// чтобы не было бесконечных повторов.
#[derive(Debug, Default)]
pub(crate) struct SurfaceHealth {
    failures: u32,
    lost_in_row: u32,
}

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
        match s {
            SurfaceStatus::Lost => {
                self.lost_in_row += 1;
                if self.lost_in_row >= 2 {
                    SurfaceAction::RecreateDevice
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

    /// Сбрасывает счётчики (после успешного кадра или внешнего события окна).
    pub fn reset(&mut self) {
        self.failures = 0;
        self.lost_in_row = 0;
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
        C::Validation => SurfaceStatus::Other,
    }
}

/// Порядок попыток выбора адаптера: `(force_fallback_adapter, класс)`.
/// Аппаратный всегда первым; WARP — только при `allow_warp`.
pub(crate) fn tier_order(cfg: &GpuConfig) -> Vec<(bool, GpuTier)> {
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

/// Всё, что даёт одна успешная инициализация GPU.
struct Up {
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    info: GpuInfo,
}

/// Поднимает instance, поверхность, адаптер (цепочка `tier_order`), устройство
/// и рендерер egui. Размер берётся из `size` (не меньше 1x1).
fn bring_up(
    window: &Arc<Window>,
    gpu: &GpuConfig,
    transparent: bool,
    size: (u32, u32),
) -> Result<Up, String> {
    let start = Instant::now();
    let instance = make_instance(transparent);
    let surface = instance
        .create_surface(Arc::clone(window))
        .map_err(|e| format!("create_surface: {e}"))?;
    let power = match gpu.power {
        GpuPower::LowPower => wgpu::PowerPreference::LowPower,
        GpuPower::HighPerformance => wgpu::PowerPreference::HighPerformance,
    };

    let mut errors = Vec::new();
    let mut picked = None;
    for (fallback, tier) in tier_order(gpu) {
        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: power,
                compatible_surface: Some(&surface),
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
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::default(),
        })) {
            Ok((device, queue)) => {
                picked = Some((adapter, device, queue, tier));
                break;
            }
            Err(e) => errors.push(format!("{tier:?}: устройство: {e}")),
        }
    }
    let Some((adapter, device, queue, tier)) = picked else {
        return Err(format!("нет подходящего GPU ({})", errors.join("; ")));
    };

    let mut config = surface
        .get_default_config(&adapter, size.0.max(1), size.1.max(1))
        .ok_or_else(|| "поверхность не поддерживается адаптером".to_owned())?;
    let caps = surface.get_capabilities(&adapter);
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
        config.alpha_mode = if caps
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
        {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            tracing::warn!("PreMultiplied не поддерживается: окно будет непрозрачным");
            wgpu::CompositeAlphaMode::Opaque
        };
    }
    surface.configure(&device, &config);

    let renderer = egui_wgpu::Renderer::new(&device, config.format, RendererOptions::default());
    let ai = adapter.get_info();
    let info = GpuInfo {
        backend: backend_name(ai.backend),
        adapter: ai.name,
        tier,
        init: start.elapsed(),
    };
    Ok(Up {
        instance,
        surface,
        device,
        queue,
        config,
        renderer,
        info,
    })
}

/// Слой отрисовки: wgpu-поверхность + рендерер egui.
pub(crate) struct Render {
    window: Arc<Window>,
    gpu: GpuConfig,
    transparent: bool,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    /// Длительность тесселяции последнего кадра.
    pub(crate) last_tess: Duration,
    /// Длительность GPU-фазы (буферы, проход, submit, present) последнего кадра.
    pub(crate) last_gpu: Duration,
    /// Длительность последнего `acquire`.
    pub(crate) last_acquire: Duration,
}

impl Render {
    /// Поднимает GPU для окна по цепочке «аппаратный → WARP».
    pub fn new(
        window: Arc<Window>,
        gpu: &GpuConfig,
        transparent: bool,
    ) -> Result<(Self, GpuInfo), String> {
        let s = window.inner_size();
        let up = bring_up(&window, gpu, transparent, (s.width, s.height))?;
        let info = up.info.clone();
        Ok((
            Self {
                window,
                gpu: *gpu,
                transparent,
                instance: up.instance,
                surface: up.surface,
                device: up.device,
                queue: up.queue,
                config: up.config,
                renderer: up.renderer,
                last_tess: Duration::ZERO,
                last_gpu: Duration::ZERO,
                last_acquire: Duration::ZERO,
            },
            info,
        ))
    }

    /// Меняет размер поверхности. `true` — размер действительно изменился.
    /// Нулевой размер (свёрнуто) игнорируется.
    pub fn resize(&mut self, w: u32, h: u32) -> bool {
        if w == 0 || h == 0 || (w == self.config.width && h == self.config.height) {
            return false;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        true
    }

    /// Текущий размер поверхности в пикселях.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Максимальная сторона текстуры устройства.
    pub fn max_texture_side(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }

    /// Берёт текстуру поверхности или сообщает статус.
    pub fn acquire(&mut self) -> Result<wgpu::SurfaceTexture, SurfaceStatus> {
        let t0 = Instant::now();
        let got = self.surface.get_current_texture();
        self.last_acquire = t0.elapsed();
        let status = status_of(&got);
        match got {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Ok(t),
            _ => Err(status),
        }
    }

    /// Восстановление по действию `SurfaceHealth`. Прочие действия — no-op.
    /// При `RecreateDevice` старое устройство живёт, пока не готово новое;
    /// ошибка — `Err` (хост переходит в `Broken`). Текстуры egui после
    /// пересоздания устройства потеряны: хост обязан заставить egui прислать
    /// их заново.
    pub fn recover(&mut self, action: SurfaceAction) -> Result<(), String> {
        match action {
            SurfaceAction::Reconfigure => {
                self.surface.configure(&self.device, &self.config);
                Ok(())
            }
            SurfaceAction::RecreateSurface => {
                let surface = self
                    .instance
                    .create_surface(Arc::clone(&self.window))
                    .map_err(|e| format!("create_surface: {e}"))?;
                surface.configure(&self.device, &self.config);
                self.surface = surface;
                Ok(())
            }
            SurfaceAction::RecreateDevice => {
                let size = (self.config.width, self.config.height);
                let up = bring_up(&self.window, &self.gpu, self.transparent, size)?;
                // Порядок освобождения старого: рендерер → поверхность → устройство.
                self.renderer = up.renderer;
                self.surface = up.surface;
                let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
                self.device = up.device;
                self.queue = up.queue;
                self.config = up.config;
                self.instance = up.instance;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Рисует кадр и показывает его.
    pub fn draw(
        &mut self,
        frame: wgpu::SurfaceTexture,
        ctx: &egui::Context,
        out: egui::FullOutput,
        clear: egui::Color32,
        window: &Window,
    ) {
        let t0 = Instant::now();
        let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
        self.last_tess = t0.elapsed();

        let t1 = Instant::now();
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                self.renderer
                    .update_texture(&self.device, &self.queue, *id, delta);
            }
        }
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui encoder"),
            });
        let screen = ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: out.pixels_per_point,
        };
        let user_cmds =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, &jobs, &screen);
        let [r, g, b, a] = clear.to_normalized_gamma_f32();
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            self.renderer.render(&mut pass, &jobs, &screen);
        }
        for id in &out.textures_delta.free {
            self.renderer.free_texture(id);
        }
        self.queue
            .submit(user_cmds.into_iter().chain([encoder.finish()]));
        window.pre_present_notify();
        self.queue.present(frame);
        self.last_gpu = t1.elapsed();
    }

    /// Применяет и очищает `TexturesDelta` для кадра, который не рисуется.
    pub fn skip(&mut self, textures: &mut egui::TexturesDelta) {
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.renderer
                    .update_texture(&self.device, &self.queue, *id, delta);
            }
        }
        for id in &textures.free {
            self.renderer.free_texture(id);
        }
        textures.clear();
    }

    /// Явный порядок освобождения: рендерер → поверхность → ожидание GPU →
    /// очередь и устройство.
    pub fn shutdown(self) {
        let Self {
            renderer,
            surface,
            device,
            queue,
            ..
        } = self;
        drop(renderer);
        drop(surface);
        if let Err(e) = device.poll(wgpu::PollType::wait_indefinitely()) {
            tracing::debug!("poll при завершении: {e}");
        }
        drop(queue);
        drop(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SurfaceAction::*;
    use SurfaceStatus as S;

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
        assert_eq!(tier_order(&cfg), vec![(false, GpuTier::Hardware)]);
    }

    #[test]
    fn tier_order_with_warp_falls_back() {
        let cfg = GpuConfig {
            power: GpuPower::HighPerformance,
            allow_warp: true,
        };
        assert_eq!(
            tier_order(&cfg),
            vec![(false, GpuTier::Hardware), (true, GpuTier::Warp)]
        );
    }

    #[test]
    fn status_of_maps_non_texture_variants() {
        use wgpu::CurrentSurfaceTexture as C;
        assert_eq!(status_of(&C::Timeout), S::Timeout);
        assert_eq!(status_of(&C::Occluded), S::Occluded);
        assert_eq!(status_of(&C::Outdated), S::Outdated);
        assert_eq!(status_of(&C::Lost), S::Lost);
        assert_eq!(status_of(&C::Validation), S::Other);
    }
}
