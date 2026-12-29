//! `Host` — адаптер winit: склеивает ядро цикла (`Driver`), отрисовку
//! (`Render`), платформенный слой Win32 и трей в рабочий цикл окна.
//!
//! Цикл событийный: `ControlFlow::Wait` либо `WaitUntil(срок Pacer)`; ни
//! опроса, ни таймеров. Кадр планирует только `Pacer` (ввод, `repaint_delay`
//! egui, пробуждения из потоков), а `Host` лишь исполняет его решения.
//!
//! Порядок в `paint`: сбои GPU → ввод → `run_ui` → platform output → «кадр
//! неизменен?» → захват поверхности → отрисовка → команды окна. Захват идёт
//! после прохода UI и только для рисуемых кадров (почему — в `render.rs`);
//! неизменный кадр не стоит GPU вовсе.

use std::collections::VecDeque;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use egui::{Color32, Vec2, ViewportId, vec2};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::monitor::MonitorHandle;
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::window::{ResizeDirection, UserAttentionType, Window, WindowAttributes, WindowId};

use crate::app::HostApp;
use crate::config::{GpuConfig, HostConfig, Icon};
use crate::ctl::{Command, ResizeDir};
use crate::driver::{CloseOutcome, Driver, FrameOut, Next, panic_message};
use crate::info::{FrameCause, GpuInfo, PhaseTimes};
use crate::memo::cause_invalidates;
use crate::platform::win32::{self, SysEvent, SysWatch};
use crate::render::{DrawFault, Prewarm, Render, SurfaceAction, SurfaceHealth, SurfaceStatus};
use crate::session::{Recheck, RecheckGate, SessionState};

/// Не чаще раза за этот срок сверяем скрытый сеанс с системой.
const SESSION_RECHECK_INTERVAL: Duration = Duration::from_secs(1);
#[cfg(feature = "tray")]
use crate::tray::{Tray, TrayEvent};
use crate::wake::{Inbox, Sender, WakeState, Waker, channel, install_repaint_observer, waker};

/// Отступ от краёв монитора при ограничении размера окна (логические
/// пиксели): запас под панель задач и рамку.
const SCREEN_MARGIN: f32 = 60.0;

/// Хост уже запускался в этом процессе (`Host::new` — один раз).
static RAN: AtomicBool = AtomicBool::new(false);

/// Ошибка запуска или работы хоста.
///
/// `A` — тип приложения: `run` возвращает `HostError<A>`, `Host::new` —
/// `HostError<()>`.
#[derive(Debug)]
pub enum HostError<A = ()> {
    /// Не удалось запустить: цикл событий, окно, GPU (вся цепочка
    /// «аппаратный → WARP»). Паника в `create` сюда не относится: это
    /// `Panicked { app: None }`. Хост сам ничего не
    /// показывает: решает вызывающий (MessageBox, режим без окна).
    Boot(String),
    /// Паника в `HostApp` (`ui`, `on_message`, `background` и т. д.). Окно
    /// закрыто, `on_exit` отработал; приложение возвращается, если его
    /// состояние ещё доступно.
    Panicked {
        /// Текст паники.
        message: String,
        /// Приложение после выхода.
        app: Option<Box<A>>,
    },
    /// Второй `Host::new` в одном процессе.
    AlreadyRan,
}

impl<A> fmt::Display for HostError<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Boot(e) => write!(f, "не удалось запустить хост: {e}"),
            Self::Panicked { message, .. } => write!(f, "паника в приложении: {message}"),
            Self::AlreadyRan => f.write_str("Host уже создавался в этом процессе"),
        }
    }
}

impl<A: fmt::Debug> std::error::Error for HostError<A> {}

/// Событие, которое потоки и обработчики шлют циклу winit.
#[derive(Debug)]
enum HostEvent {
    /// Пробуждение из `Waker`/`Sender`/`Published`: одно на пачку.
    Wake,
    /// В очереди системных событий окна появилась запись (сеанс, дисплей).
    Sys,
    /// Пользователь тронул значок или меню трея.
    #[cfg(feature = "tray")]
    Tray(TrayEvent),
    /// Запрос технологии доступности (UI Automation через AccessKit).
    #[cfg(feature = "accesskit")]
    AccessKit(egui_winit::accesskit_winit::Event),
}

#[cfg(feature = "accesskit")]
impl From<egui_winit::accesskit_winit::Event> for HostEvent {
    fn from(ev: egui_winit::accesskit_winit::Event) -> Self {
        Self::AccessKit(ev)
    }
}

/// Что делать хосту с событием AccessKit (как `on_accesskit_window_event` eframe).
#[cfg(feature = "accesskit")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AccessKitReaction {
    /// Включить построение дерева (`Context::enable_accesskit`).
    enable: bool,
    /// Выключить его (`Context::disable_accesskit`).
    disable: bool,
    /// Передать запрос действия в egui-winit.
    forward_action: bool,
    /// Запросить кадр (причина `Input`); скрытое окно его отбросит.
    frame: bool,
}

#[cfg(feature = "accesskit")]
///
/// `painting` — окно сейчас рисует (пейсер не в состоянии «не рисуем»). Запрос
/// действия, пока окно не рисует (скрыто, трей, сворачивание), в egui не
/// передаётся: его выполнил бы первый кадр после показа, уже против
/// изменившегося интерфейса (не тот элемент под `NodeId`).
fn accesskit_reaction(
    ev: &egui_winit::accesskit_winit::WindowEvent,
    painting: bool,
) -> AccessKitReaction {
    use egui_winit::accesskit_winit::WindowEvent as Ak;
    let none = AccessKitReaction {
        enable: false,
        disable: false,
        forward_action: false,
        frame: false,
    };
    match ev {
        // Первое дерево отдаём кадром сразу: заглушка платформы живёт до него.
        Ak::InitialTreeRequested => AccessKitReaction {
            enable: true,
            frame: true,
            ..none
        },
        Ak::ActionRequested(_) => AccessKitReaction {
            forward_action: painting,
            frame: true,
            ..none
        },
        // Отключение ничего не меняет на экране: кадр не нужен.
        Ak::AccessibilityDeactivated => AccessKitReaction {
            disable: true,
            ..none
        },
    }
}

/// Реакция на событие AccessKit с учётом того, рисует ли окно сейчас.
#[cfg(feature = "accesskit")]
fn accesskit_reaction_for(
    pacer: &crate::pacing::Pacer,
    ev: &egui_winit::accesskit_winit::WindowEvent,
) -> AccessKitReaction {
    accesskit_reaction(ev, !pacer.is_not_painting())
}

/// Прокси цикла, разделяемый потоками. `EventLoopProxy` — `Send`, но не
/// `Sync`, поэтому за мьютексом; замок держится только на время `send_event`
/// (это `PostMessage`, обратного входа в оконную процедуру нет).
type SharedProxy = Arc<Mutex<EventLoopProxy<HostEvent>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Отправляет событие циклу; закрытый цикл игнорируется.
fn post(proxy: &SharedProxy, ev: HostEvent) {
    let _ = lock(proxy).send_event(ev);
}

/// Контекст создания приложения: всё, что нужно приложению до первого кадра.
pub struct CreationContext<'a, M> {
    /// Контекст egui (шрифты и стили можно настроить сразу).
    pub egui_ctx: &'a egui::Context,
    /// Ручка пробуждения цикла; клонируется и раздаётся потокам.
    pub waker: Waker,
    /// Отправитель сообщений приложению (`HostApp::on_message`).
    pub sender: Sender<M>,
    /// Сведения о выбранном GPU.
    pub gpu: &'a GpuInfo,
    window: Arc<Window>,
    #[cfg(feature = "fonts")]
    fonts: Option<&'a Result<egui_fonts::InstallReport, egui_fonts::FontError>>,
}

impl<M> CreationContext<'_, M> {
    /// Итог установки [`HostConfig::fonts`](crate::HostConfig::fonts) (фича
    /// `fonts`): отчёт или ошибка; `None` — набор не задан. Хост ошибку только
    /// пишет в журнал и запускается со шрифтами egui; приложение, которому
    /// шрифт обязателен, решает само (сообщение, выход из `create`).
    #[cfg(feature = "fonts")]
    #[must_use]
    pub fn fonts(&self) -> Option<&Result<egui_fonts::InstallReport, egui_fonts::FontError>> {
        self.fonts
    }

    /// Владеющая ручка окна для native dialogs и интеграций ОС (raw `HWND` —
    /// через `HasWindowHandle::window_handle()`).
    /// Клон удерживает окно до завершения операции; приложение не должно
    /// удерживать его после остановки своих фоновых задач при выходе.
    pub fn native_window(
        &self,
    ) -> impl raw_window_handle::HasWindowHandle
    + raw_window_handle::HasDisplayHandle
    + Send
    + Sync
    + Clone
    + 'static {
        Arc::clone(&self.window)
    }
}

/// Хост: цикл событий и общие примитивы пробуждения. Окна ещё нет — оно
/// создаётся в [`Host::run`]; `waker` и `sender` можно раздать потокам заранее.
pub struct Host<M: Send + 'static> {
    event_loop: EventLoop<HostEvent>,
    proxy: SharedProxy,
    wake: Arc<WakeState>,
    inbox: Inbox<M>,
    sender: Sender<M>,
    /// Прогрев GPU, начатый в `new` (см. [`Prewarm`]).
    prewarm: Option<Prewarm>,
}

impl<M: Send + 'static> Host<M> {
    /// Создаёт цикл событий, прокси и (с фичей `tray`) ставит глобальные
    /// обработчики трея. Второй вызов в процессе — `HostError::AlreadyRan`;
    /// ошибка цикла событий — `HostError::Boot`.
    pub fn new() -> Result<Self, HostError<()>> {
        if RAN.swap(true, Ordering::AcqRel) {
            return Err(HostError::AlreadyRan);
        }
        Self::build(Prewarm::spawn()).map_err(|e| {
            // Неудачная попытка не расходует «единственный» запуск.
            RAN.store(false, Ordering::Release);
            HostError::Boot(e)
        })
    }

    /// Как [`Host::new`], но GPU целиком (instance, адаптер, устройство,
    /// очередь, рендерер egui) поднимается в рабочем потоке сразу, по
    /// настройкам, известным заранее. `Host::new` успевает лишь загрузить
    /// драйвер и перечислить адаптеры: устройство ждёт `GpuConfig` и
    /// прозрачность из `run`. Если приложению до `run` нужно заметное время
    /// на свою подготовку, `with_gpu` перекрывает с ней всю инициализацию GPU.
    ///
    /// В `run` те же `config.gpu` и `config.transparent` берут готовый (или
    /// ещё достраиваемый: одно блокирующее ожидание) прогрев. Если они
    /// отличаются, прогрев отбрасывается (с ограниченным ожиданием его
    /// потока), GPU строится обычным путём: цена только впустую потраченные
    /// ресурсы. Остальные свойства те же, что у `new`.
    ///
    /// # Errors
    /// Как у [`Host::new`].
    pub fn with_gpu(gpu: GpuConfig, transparent: bool) -> Result<Self, HostError<()>> {
        if RAN.swap(true, Ordering::AcqRel) {
            return Err(HostError::AlreadyRan);
        }
        Self::build(Prewarm::spawn_with(gpu, transparent)).map_err(|e| {
            RAN.store(false, Ordering::Release);
            HostError::Boot(e)
        })
    }

    fn build(prewarm: Option<Prewarm>) -> Result<Self, String> {
        // GPU поднимается с первой же строки (аргумент собран до цикла
        // событий): драйвер грузится, пока строится цикл, создаётся окно и
        // готовится приложение. Настройки `new` прогрев получает в `run`.
        // На Windows цикл событий допустим в любом потоке: поток, создавший
        // цикл, и есть поток окна (подкласс окна и значок трея привязаны к
        // нему же). Предупреждение winit касается macOS; без этого `Host`
        // нельзя было бы запустить ни из тестового потока, ни из рабочего.
        let event_loop = EventLoop::<HostEvent>::with_user_event()
            .with_any_thread(true)
            .build()
            .map_err(|e| format!("EventLoop: {e}"))?;
        event_loop.set_control_flow(ControlFlow::Wait);
        let proxy: SharedProxy = Arc::new(Mutex::new(event_loop.create_proxy()));
        let wake = {
            let proxy = Arc::clone(&proxy);
            WakeState::new(Arc::new(move || post(&proxy, HostEvent::Wake)))
        };
        let (sender, inbox) = channel::<M>(&wake);
        #[cfg(feature = "tray")]
        {
            let proxy = Arc::clone(&proxy);
            crate::tray::install_handlers(Arc::new(move |e| post(&proxy, HostEvent::Tray(e))));
        }
        Ok(Self {
            event_loop,
            proxy,
            wake,
            inbox,
            sender,
            prewarm,
        })
    }

    /// Ручка пробуждения цикла.
    pub fn waker(&self) -> Waker {
        waker(&self.wake)
    }

    /// Отправитель сообщений приложению.
    pub fn sender(&self) -> Sender<M> {
        self.sender.clone()
    }

    /// Запускает цикл и блокирует поток до закрытия окна.
    ///
    /// `create` вызывается один раз, когда окно и GPU готовы, но до первого
    /// кадра; сообщения и пробуждения, пришедшие раньше, доставляются сразу
    /// после него. Возвращает приложение после `on_exit`.
    ///
    /// Приложение лежит в `Box` с момента, как `create` вернул значение:
    /// хост не перекладывает `A` по стеку, а возвращаемый `Box<A>` не
    /// заставляет вызывающего держать `A` в кадре `main`. Приложению любого
    /// размера не нужен большой стек (кроме самого `create`: он возвращает `A`
    /// по значению, и этот кадр за вызывающим).
    ///
    /// # Errors
    /// `HostError::Boot` — окно или GPU;
    /// `HostError::Panicked { app: None }` — паника в `create`;
    /// `HostError::Panicked` — паника в приложении (окно закрыто, `on_exit`
    /// отработал).
    pub fn run<A, F>(self, config: HostConfig, create: F) -> Result<Box<A>, HostError<A>>
    where
        A: HostApp<Msg = M>,
        F: FnOnce(&CreationContext<'_, M>) -> A,
    {
        let Self {
            event_loop,
            proxy,
            wake,
            inbox,
            sender,
            prewarm,
        } = self;
        // Отсюда считается `GpuInfo::init` на любом пути.
        let gpu_requested = Instant::now();
        // Прогрев GPU идёт с `Host::new`/`with_gpu`. Прогрев `with_gpu` с
        // другими настройками бесполезен: отбрасываем (`Drop` ждёт поток).
        let prewarm = prewarm.filter(|p| {
            let ok = p.accepts(&config.gpu, config.transparent);
            if !ok {
                tracing::debug!("настройки GPU в run отличаются от with_gpu: прогрев отброшен");
            }
            ok
        });
        if let Some(p) = &prewarm {
            p.request(&config.gpu, config.transparent);
        }
        let ctx = egui::Context::default();
        // Шрифты — до `create` и первого кадра (один раз на контекст); итог
        // отдаётся приложению в `CreationContext::fonts`.
        #[cfg(feature = "fonts")]
        let fonts = config
            .fonts
            .as_ref()
            .map(|set| crate::config::install_fonts(&ctx, set));
        // До `create`: потоки, запущенные в нём, уже могут звать
        // `ctx.request_repaint()`. Этот поток и есть поток цикла.
        install_repaint_observer(&ctx, &wake);
        let driver = Driver::new(ctx.clone(), Arc::clone(&wake), inbox, &config.pacing);
        let mut runner = Runner {
            clear: config.clear_color,
            min_size: config.min_size,
            config,
            create: Some(create),
            #[cfg(feature = "fonts")]
            fonts,
            ctx,
            waker: waker(&wake),
            sender,
            proxy,
            driver,
            health: SurfaceHealth::new(),
            sys_queue: Arc::new(Mutex::new(VecDeque::new())),
            window: None,
            hwnd: 0,
            render: None,
            prewarm,
            gpu_requested,
            egui_state: None,
            sys_watch: None,
            #[cfg(feature = "tray")]
            tray: None,
            monitor: None,
            session: SessionState::default(),
            recheck: RecheckGate::default(),
            session_hidden: false,
            last_cursor_icon: egui::CursorIcon::Default,
            last_ime: None,
            viewport_inited: false,
            last_screen_rect: None,
            phases_warmup: false,
            started: false,
            shown: false,
            boot_error: None,
            create_panic: None,
            app: None,
            probe: TimerProbe::default(),
            redraw_ours: false,
            last_cursor: None,
            minimized_by_app: false,
            modal: false,
            session_ending: false,
        };
        // Последний рубеж: паники приложения и GPU сюда не доходят (`guarded`,
        // `Render::contain`), остаются ошибки хоста, winit и egui. Без перехвата
        // приложение пропало бы вместе с несохранённым состоянием.
        let result = catch_unwind(AssertUnwindSafe(|| event_loop.run_app(&mut runner)))
            .unwrap_or_else(|p| {
                if runner.driver.poisoned().is_none() {
                    runner.driver.poison(panic_message(p.as_ref()));
                }
                Ok(())
            });
        // `exiting` уже отработал; повтор безопасен и нужен, если цикл
        // завершился ошибкой, не дойдя до него.
        runner.teardown();
        if let Err(e) = result {
            runner
                .boot_error
                .get_or_insert_with(|| format!("цикл событий: {e}"));
        }
        if let Some(e) = boot_failure(runner.boot_error.take(), runner.create_panic.take()) {
            return Err(e);
        }
        let app = runner.app.take();
        if let Some(message) = runner.driver.poisoned() {
            return Err(HostError::Panicked {
                message: message.to_owned(),
                app,
            });
        }
        app.ok_or_else(|| HostError::Boot("окно не было создано".to_owned()))
    }
}

/// Вызывает `create` под `catch_unwind`. Паника записывается в `slot` (итог
/// `run` — `Panicked`, не `Boot`, см. `boot_failure`: вызывающий не должен
/// уходить в «режим без окна») и возвращается текстом для `boot_error`.
fn run_create<A>(create: impl FnOnce() -> A, slot: &mut Option<String>) -> Result<Box<A>, String> {
    catch_unwind(AssertUnwindSafe(|| Box::new(create()))).map_err(|p| {
        let message = format!("паника в create: {}", panic_message(p.as_ref()));
        *slot = Some(message.clone());
        message
    })
}

/// Ошибка запуска: паника в `create` — `Panicked` без приложения, любой другой
/// сбой запуска — `Boot`.
fn boot_failure<A>(boot: Option<String>, create_panic: Option<String>) -> Option<HostError<A>> {
    match (create_panic, boot) {
        (Some(message), _) => Some(HostError::Panicked { message, app: None }),
        (None, Some(e)) => Some(HostError::Boot(e)),
        (None, None) => None,
    }
}

/// Признаки «холостого» пробуждения по сроку (`HostStats::timer_wakes`).
#[derive(Default)]
struct TimerProbe {
    /// Проход начался с `StartCause::ResumeTimeReached`.
    armed: bool,
    frames: u64,
    background_runs: u64,
}

/// Состояние цикла winit.
struct Runner<A: HostApp, F> {
    config: HostConfig,
    create: Option<F>,
    /// Итог установки `HostConfig::fonts` для `CreationContext::fonts`.
    #[cfg(feature = "fonts")]
    fonts: Option<Result<egui_fonts::InstallReport, egui_fonts::FontError>>,
    ctx: egui::Context,
    waker: Waker,
    sender: Sender<A::Msg>,
    proxy: SharedProxy,
    driver: Driver<A>,
    health: SurfaceHealth,
    /// Системные события окна: подкласс окна кладёт, цикл разбирает.
    sys_queue: Arc<Mutex<VecDeque<SysEvent>>>,
    window: Option<Arc<Window>>,
    hwnd: isize,
    render: Option<Render>,
    /// GPU, поднимающийся в рабочем потоке, пока создаётся окно; забирает
    /// `boot`.
    prewarm: Option<Prewarm>,
    /// Момент вызова `Host::run` (начало отсчёта `GpuInfo::init`).
    gpu_requested: Instant,
    egui_state: Option<egui_winit::State>,
    sys_watch: Option<SysWatch>,
    #[cfg(feature = "tray")]
    tray: Option<Tray>,
    monitor: Option<MonitorHandle>,
    min_size: Option<Vec2>,
    clear: Color32,
    /// Блокировка и дисплей сеанса.
    session: SessionState,
    /// Ограничитель частоты сверок скрытого сеанса с системой.
    recheck: RecheckGate,
    /// Итог `session.hidden()` на прошлом разборе.
    session_hidden: bool,
    /// Курсор и IME последнего кадра: платформенный вывод фоновых запусков
    /// не должен их сбрасывать.
    last_cursor_icon: egui::CursorIcon,
    last_ime: Option<egui::output::IMEOutput>,
    /// Информация о окне для egui уже передавалась (`is_init`).
    viewport_inited: bool,
    /// Область окна последнего видимого кадра: свёрнутому окну Windows отдаёт
    /// размер полоски (~160×28), и кадр скрытого окна раскладывается по ней.
    last_screen_rect: Option<egui::Rect>,
    /// Следующий кадр первый после пересоздания устройства (`phases_outlier`).
    phases_warmup: bool,
    /// `resumed` уже отработал.
    started: bool,
    /// Первый показ окна состоялся (после первого кадра).
    shown: bool,
    boot_error: Option<String>,
    /// Паника в `create` (приложения нет): итог `run` — `Panicked`, не `Boot`.
    create_panic: Option<String>,
    /// Приложение после `driver.exit()`.
    app: Option<Box<A>>,
    probe: TimerProbe,
    /// Мы вызвали `request_redraw` и ждём `RedrawRequested`.
    redraw_ours: bool,
    /// Последняя известная позиция курсора (физические пиксели).
    last_cursor: Option<PhysicalPosition<f64>>,
    /// Применена команда сворачивания (флаг сбрасывает `reveal` перед кадром,
    /// чтобы узнать, свернул ли окно первый `ui`).
    minimized_by_app: bool,
    /// Windows крутит свой цикл сообщений (перенос, размер, меню окна или
    /// трея): `about_to_wait` не приходит, расписание ведёт [`Self::pump_modal`].
    /// Конец цикла — первый же `about_to_wait`.
    modal: bool,
    /// Пришёл `WM_ENDSESSION`: выходить немедленно.
    session_ending: bool,
}

impl<A, F> Runner<A, F>
where
    A: HostApp,
    F: FnOnce(&CreationContext<'_, A::Msg>) -> A,
{
    /// Поднимает окно, GPU, egui, трей и приложение. Всё созданное сразу
    /// кладётся в поля, чтобы `teardown` освободил его при любой ошибке.
    fn boot(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let size = self.config.size;
        let mut attrs = WindowAttributes::default()
            .with_title(self.config.title.clone())
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(self.config.transparent)
            .with_resizable(self.config.resizable)
            .with_inner_size(LogicalSize::new(f64::from(size.x), f64::from(size.y)));
        if let Some(m) = self.config.min_size {
            attrs = attrs.with_min_inner_size(LogicalSize::new(f64::from(m.x), f64::from(m.y)));
        }
        if let Some(icon) = self.config.icon.as_ref().and_then(window_icon) {
            attrs = attrs.with_window_icon(Some(icon));
        }
        let window = Arc::new(
            el.create_window(attrs)
                .map_err(|e| format!("create_window: {e}"))?,
        );
        self.window = Some(Arc::clone(&window));
        center_window(&window, f64::from(size.x), f64::from(size.y));

        let hwnd = win32::hwnd_of(&window)
            .ok_or_else(|| "дескриптор окна не относится к Win32".to_owned())?;
        self.hwnd = hwnd;
        win32::apply_dwm(hwnd, &self.config.chrome, self.config.transparent);

        let (render, gpu) = Render::new(
            Arc::clone(&window),
            &self.config.gpu,
            self.config.transparent,
            self.prewarm.take(),
            self.gpu_requested,
        )?;
        let max_side = render.max_texture_side();
        self.render = Some(render);

        let scale = window.scale_factor() as f32;
        let mut state = egui_winit::State::new(
            self.ctx.clone(),
            ViewportId::ROOT,
            &*window,
            Some(scale),
            window.theme(),
            Some(max_side),
        );
        // `focused` egui-winit берёт из событий; начальное состояние — по факту.
        state.egui_input_mut().focused = window.has_focus();
        // AccessKit требует ещё невидимого окна.
        #[cfg(feature = "accesskit")]
        state.init_accesskit(el, &window, lock(&self.proxy).clone());
        self.egui_state = Some(state);

        // Системные события: подкласс окна. Приёмник выполняется внутри
        // диспетчеризации winit, поэтому он лишь записывает событие и будит цикл.
        let queue = Arc::clone(&self.sys_queue);
        let proxy = Arc::clone(&self.proxy);
        self.sys_watch = Some(win32::install(
            hwnd,
            Box::new(move |ev| {
                lock(&queue).push_back(ev);
                post(&proxy, HostEvent::Sys);
            }),
        ));

        self.init_tray();

        self.sync_monitor(true);
        {
            let st = self.driver.state_mut();
            st.gpu = gpu.clone();
            st.focused = window.has_focus();
            st.maximized = window.is_maximized();
        }
        self.sync_window_input();

        let cc = CreationContext {
            egui_ctx: &self.ctx,
            waker: self.waker.clone(),
            sender: self.sender.clone(),
            gpu: &gpu,
            window: Arc::clone(&window),
            #[cfg(feature = "fonts")]
            fonts: self.fonts.as_ref(),
        };
        let create = self
            .create
            .take()
            .ok_or_else(|| "create уже вызывался".to_owned())?;
        let app = run_create(|| create(&cc), &mut self.create_panic)?;
        let cmds = self.driver.set_app(app, Instant::now());
        self.apply(el, cmds);
        Ok(())
    }

    #[cfg(feature = "tray")]
    fn init_tray(&mut self) {
        if let Some(cfg) = self.config.tray.clone() {
            self.tray = Some(Tray::new(cfg, self.config.icon.as_ref()));
        }
    }

    #[cfg(not(feature = "tray"))]
    fn init_tray(&mut self) {
        if self.config.tray.is_some() {
            tracing::warn!("HostConfig::tray задан, но фича `tray` выключена: трея не будет");
        }
    }

    /// Выход из цикла: `el.exit()` плюс пробуждение через прокси.
    ///
    /// winit 0.30 на Windows: `prepare_wait` шлёт `AboutToWait` ПЕРЕД
    /// `MsgWaitForMultipleObjectsEx(QS_ALLINPUT, MWMO_INPUTAVAILABLE)`
    /// (winit-0.30.13 runner.rs ~200, 313; event_loop.rs ~382-383, 747), а
    /// `exit_code()` проверяется только после возврата из этого ожидания
    /// (event_loop.rs:269-282). `exit()` из `about_to_wait` (фоновая работа
    /// скрытого окна) оставил бы цикл спать в ожидании до постороннего
    /// сообщения. Сообщение прокси (`Sys`) постится ещё до начала ожидания, но
    /// `MWMO_INPUTAVAILABLE` гарантирует, что уже лежащее в очереди сообщение
    /// ожидание всё равно прерывает. Ошибка отправки (цикл закрыт) безвредна.
    fn exit_loop(&self, el: &ActiveEventLoop) {
        el.exit();
        post(&self.proxy, HostEvent::Sys);
    }

    /// Освобождает всё в порядке выхода (идемпотентно): скрыть окно →
    /// `driver.exit()` (закрывает `Sender`, зовёт `on_exit`) → трей →
    /// `SysWatch` → GPU → окно.
    fn teardown(&mut self) {
        if let Some(w) = &self.window {
            w.set_visible(false);
        }
        if let Some(app) = self.driver.exit() {
            self.app = Some(app);
        }
        #[cfg(feature = "tray")]
        {
            self.tray = None;
        }
        // Подкласс снимается до уничтожения окна. Порядок важен: wndproc окна
        // образует стек (LIFO). `SysWatch` (подкласс comctl) ставится позже
        // адаптера AccessKit, который живёт в `egui_state` и тоже подменяет
        // `GWLP_WNDPROC`. Поэтому сначала `sys_watch`, затем `egui_state` и
        // только потом окно: иначе снятие подкласса оставило бы висеть
        // указатель на уже снятую оконную процедуру.
        self.sys_watch = None;
        if let Some(render) = self.render.take() {
            render.shutdown();
        }
        self.egui_state = None;
        self.window = None;
    }

    // ---------------------------------------------------------------- кадр

    /// Рисует кадр. Вызывается из `resumed` (первый кадр до показа окна),
    /// `RedrawRequested`, `Resized` и из `about_to_wait` для невидимого окна.
    fn paint(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        // После `exit()` winit дорабатывает пачку событий: кадров больше нет.
        if el.exiting()
            || self.driver.poisoned().is_some()
            || self.driver.pacer_ref().is_not_painting()
        {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        if self.render.is_none() || self.egui_state.is_none() {
            return;
        }

        // Сбои GPU, о которых сообщили обработчики wgpu.
        if !self.check_gpu_flags(now) {
            return;
        }

        // Метка кадра: после ранних выходов.
        #[cfg(feature = "prof")]
        prof_core::profile_frame!();

        // Ввод.
        #[cfg(feature = "prof")]
        let zone_input = prof_core::profile_scope!("input");
        let Some(input) = self.take_input(&window) else {
            return;
        };
        #[cfg(feature = "prof")]
        drop(zone_input);

        // UI.
        let t_ui = Instant::now();
        let out = {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("ui");
            self.driver.frame(input, now)
        };
        let ui_time = t_ui.elapsed();
        let Some(mut out) = out else {
            // Отравлен (или окно перестало рисовать): рисовать нечего.
            return;
        };

        #[cfg(feature = "testing")]
        crate::render::inject::check_paint();

        // Платформенный вывод кадра.
        #[cfg(feature = "prof")]
        let zone_platform = prof_core::profile_scope!("platform_output");
        let platform_output = std::mem::take(&mut out.output.platform_output);
        self.last_cursor_icon = platform_output.cursor_icon;
        self.last_ime = platform_output.ime;
        if let Some(state) = self.egui_state.as_mut() {
            state.handle_platform_output(&window, platform_output);
        }
        #[cfg(feature = "prof")]
        drop(zone_platform);

        // Отрисовка. Захват поверхности идёт ПОСЛЕ прохода UI и только для
        // кадров, которые будут рисоваться (обоснование — в `render.rs`).
        if self.render.is_none() {
            out.output.textures_delta.clear();
            self.driver
                .requeue_screenshots(std::mem::take(&mut out.screenshots));
            // Кадр посчитан, но не показан: учёт `frames = presents +
            // unchanged + skipped`. Фазы остались от предыдущего: не агрегировать.
            let stats = self.driver.stats_mut();
            stats.skipped += 1;
            stats.drawn = false;
            stats.phases_outlier = true;
        } else {
            self.draw_or_skip(now, ui_time, &mut out);
        }

        #[cfg(feature = "prof")]
        let _zone_commands = prof_core::profile_scope!("platform_output");
        self.apply(el, std::mem::take(&mut out.commands));
        self.flush_background_output(&window);
    }

    /// Ввод кадра: темп egui, сведения окна и накопленные события.
    fn take_input(&mut self, window: &Window) -> Option<egui::RawInput> {
        self.sync_predicted_dt();
        let state = self.egui_state.as_mut()?;
        let info = state
            .egui_input_mut()
            .viewports
            .entry(ViewportId::ROOT)
            .or_default();
        egui_winit::update_viewport_info(info, &self.ctx, window, !self.viewport_inited);
        self.viewport_inited = true;
        let mut input = state.take_egui_input(window);
        if self.driver.pacer_ref().is_not_painting() {
            // Кадр скрытого окна — в размере последнего видимого, а если окно
            // ещё не показывалось — в размере поверхности (им же снимается).
            let fallback = self.render.as_ref().map(|r| {
                let [w, h] = r.size();
                let ppp = self.ctx.pixels_per_point();
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32) / ppp)
            });
            if let Some(rect) = self.last_screen_rect.or(fallback) {
                input.screen_rect = Some(rect);
            }
        } else if input.screen_rect.is_some() {
            self.last_screen_rect = input.screen_rect;
        }
        Some(input)
    }

    /// Разовый кадр скрытого окна (`RequestPaintWhileHidden` или ожидающий
    /// снимок): UI строится и вывод применяется (платформенный, команды,
    /// дельты текстур), поверхность не трогается — у свёрнутого окна её нет.
    /// Снимок рисуется в текстуру захвата; невыполнимый отбрасывается, чтобы
    /// не просить кадр снова и снова.
    fn paint_hidden(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if el.exiting() || self.driver.poisoned().is_some() || self.egui_state.is_none() {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        let Some(input) = self.take_input(&window) else {
            return;
        };
        let Some(mut out) = self.driver.frame(input, now) else {
            return;
        };
        let platform_output = std::mem::take(&mut out.output.platform_output);
        self.last_cursor_icon = platform_output.cursor_icon;
        self.last_ime = platform_output.ime;
        if let Some(state) = self.egui_state.as_mut() {
            state.handle_platform_output(&window, platform_output);
        }
        let mut shots = std::mem::take(&mut out.screenshots);
        let drawn = match self.render.as_mut() {
            Some(render) => {
                render.draw_offscreen(&self.ctx, &mut out.output, self.clear, &mut shots)
            }
            None => {
                out.output.textures_delta.clear();
                Ok(())
            }
        };
        if let Err(DrawFault::Panic(message)) = drawn {
            self.driver.poison(message);
        }
        if !shots.is_empty() {
            tracing::warn!("снимок скрытого окна не выполнен: запрос отброшен");
        }
        // Учёт `frames == presents + unchanged + skipped`: на экран не выведен.
        let stats = self.driver.stats_mut();
        stats.skipped += 1;
        stats.drawn = false;
        self.apply(el, std::mem::take(&mut out.commands));
        self.flush_background_output(&window);
    }

    /// Забывает показанный кадр: следующий проход рисуется обязательно.
    fn invalidate_screen(&mut self) {
        if let Some(render) = self.render.as_mut() {
            render.invalidate();
        }
    }

    /// Вторая половина `paint`: пропустить неизменный кадр либо захватить
    /// поверхность и нарисовать.
    fn draw_or_skip(&mut self, now: Instant, ui_time: Duration, out: &mut FrameOut) {
        let (Some(window), true) = (self.window.clone(), self.render.is_some()) else {
            out.output.textures_delta.clear();
            self.driver
                .requeue_screenshots(std::mem::take(&mut out.screenshots));
            let stats = self.driver.stats_mut();
            stats.skipped += 1;
            stats.drawn = false;
            return;
        };
        let Some(render) = self.render.as_mut() else {
            return;
        };
        // Снимок требует настоящего кадра: неизменный пропускать нельзя.
        if out.screen_dirty || cause_invalidates(out.cause) || !out.screenshots.is_empty() {
            render.invalidate();
        }

        // Кадр, неотличимый от показанного: ни тесселяции, ни GPU. Платформенный
        // вывод, команды, расписание и причины обработаны как у нарисованного.
        if render.unchanged(&self.ctx, &out.output, self.clear, now) {
            // Дельта пуста (иначе кадр не совпал бы); очистка — на случай
            // изменения контракта.
            out.output.textures_delta.clear();
            let stats = self.driver.stats_mut();
            stats.unchanged += 1;
            stats.drawn = false;
            stats.acquire = Duration::ZERO;
            stats.tessellate = Duration::ZERO;
            stats.gpu = Duration::ZERO;
            stats.ui = ui_time;
            stats.phases_outlier = false;
            self.driver.note_unchanged();
            return;
        }

        let acquired = {
            #[cfg(feature = "prof")]
            let _zone = prof_core::profile_scope!("acquire");
            render.acquire()
        };
        let tex = match acquired {
            Ok(t) => t,
            Err(status) => {
                // Проход UI уже был: дельты текстур применяем без поверхности.
                render.apply_textures_only(&mut out.output.textures_delta);
                self.driver
                    .requeue_screenshots(std::mem::take(&mut out.screenshots));
                let stats = self.driver.stats_mut();
                stats.drawn = false;
                stats.ui = ui_time;
                stats.phases_outlier = true;
                self.on_surface_failure(status, now);
                return;
            }
        };
        let mut shots = std::mem::take(&mut out.screenshots);
        let drawn = render.draw(
            tex,
            &self.ctx,
            &mut out.output,
            self.clear,
            &window,
            &mut shots,
        );
        let clean = render.is_clean();
        self.driver.requeue_screenshots(shots);
        if let Err(fault) = drawn {
            let stats = self.driver.stats_mut();
            stats.drawn = false;
            stats.ui = ui_time;
            stats.phases_outlier = true;
            match fault {
                DrawFault::Gpu => self.on_surface_failure(SurfaceStatus::Lost, now),
                DrawFault::Panic(message) => {
                    self.driver.stats_mut().skipped += 1;
                    self.driver.poison(message);
                }
            }
            return;
        }
        if clean {
            // Только показанный кадр доказывает, что GPU жив: захват на DX12
            // удаётся и на потерянном устройстве.
            self.health.reset();
            self.driver.note_render_ok();
        } else {
            // Сбой сообщён во время этого кадра. Разберёт его начало следующего
            // (`check_gpu_flags`), и он нужен сразу: в простое его могло бы не
            // быть, а на экране остался бы испорченный.
            self.driver.request_frame(FrameCause::Retry, now);
        }
        let stats = self.driver.stats_mut();
        stats.presents += 1;
        stats.drawn = true;
        stats.acquire = render.last_acquire;
        stats.tessellate = render.last_tess;
        stats.gpu = render.last_gpu;
        stats.ui = ui_time;
        // Первый ПОКАЗАННЫЙ кадр (не первый проход: захват мог не удаться).
        let first = stats.presents == 1;
        stats.phases_outlier = first || self.phases_warmup;
        self.phases_warmup = false;
        if first {
            // Первый кадр (атлас шрифтов) отдельно: потребители
            // считают среднее и максимум без него.
            stats.first_frame = PhaseTimes {
                acquire: stats.acquire,
                ui: stats.ui,
                tessellate: stats.tessellate,
                gpu: stats.gpu,
            };
        }
    }

    /// Обрабатывает флаги потери устройства и сбоев wgpu. Потеря устройства
    /// равна `RecreateDevice`, сбой — неудаче в `SurfaceHealth`. `false` — кадр
    /// рисовать нельзя (рендер неисправен или приложение отравлено).
    fn check_gpu_flags(&mut self, now: Instant) -> bool {
        if self.driver.poisoned().is_some() {
            return false;
        }
        let Some(render) = self.render.as_mut() else {
            return false;
        };
        let (lost, fault) = (render.take_lost(), render.take_fault());
        if lost || fault {
            // Что на экране после сбоя, неизвестно.
            render.invalidate();
        }
        if lost {
            // Потеря устройства ВСЕГДА пересоздаёт устройство; бесконечная
            // череда потерь без показанного кадра ограничена отдельным счётчиком.
            if self.health.on_device_lost() == SurfaceAction::Broken {
                self.set_broken(now);
                return false;
            }
            if !self.recreate_device(now) {
                return false;
            }
        }
        if fault {
            tracing::warn!("неперехваченная ошибка wgpu учтена как сбой поверхности");
            if self.health.on_status(SurfaceStatus::Other) == SurfaceAction::Broken {
                self.set_broken(now);
                return false;
            }
        }
        self.driver.poisoned().is_none()
    }

    /// Неудача `acquire` или потеря GPU при рисовании: действие по `SurfaceHealth`; повтор — в следующем
    /// слоте (`begin_paint` взводит пол темпа, мгновенных повторов нет).
    fn on_surface_failure(&mut self, status: SurfaceStatus, now: Instant) {
        // Мёртвое устройство (потеряно или не пересоздалось) сразу ведёт к
        // `RecreateDevice`: иначе после неудачного пересоздания окно оставалось
        // бы пустым до исчерпания лестницы на негодном устройстве.
        let dead = self.render.as_ref().is_some_and(Render::is_dead);
        let action = self.health.on_status_with(status, dead);
        self.driver.stats_mut().skipped += 1;
        self.driver.fail_paint();
        match action {
            SurfaceAction::Draw | SurfaceAction::RetryNextSlot => {
                self.driver.request_frame(FrameCause::Retry, now);
            }
            SurfaceAction::Reconfigure | SurfaceAction::RecreateSurface => {
                let r = self.render.as_mut().map(|r| r.recover(action));
                match r {
                    Some(Ok(())) => self.driver.request_frame(FrameCause::Retry, now),
                    Some(Err(e)) => {
                        tracing::error!("восстановление поверхности не удалось: {e}");
                        self.set_broken(now);
                    }
                    None => self.set_broken(now),
                }
            }
            SurfaceAction::RecreateDevice => {
                self.recreate_device(now);
            }
            SurfaceAction::Broken => self.set_broken(now),
        }
    }

    /// Пересоздаёт устройство GPU и сообщает приложению. `false` — не удалось
    /// (рендер помечен неисправным).
    fn recreate_device(&mut self, now: Instant) -> bool {
        // Паника приложения: контекст egui остался посреди прохода, GPU не трогаем.
        if self.driver.poisoned().is_some() {
            return false;
        }
        let Some(render) = self.render.as_mut() else {
            return false;
        };
        if let Err(e) = render.recover(SurfaceAction::RecreateDevice) {
            tracing::error!("пересоздание устройства GPU не удалось: {e}");
            self.set_broken(now);
            return false;
        }
        // Шрифты egui существуют только после первого кадра.
        if self.driver.stats().frames > 0 {
            render.restore_textures(&self.ctx);
        }
        self.driver.state_mut().gpu = render.gpu_info().clone();
        // Предел текстуры у нового устройства может быть другим.
        let max_side = render.max_texture_side();
        if let Some(state) = self.egui_state.as_mut() {
            state.set_max_texture_side(max_side);
        }
        // `health` здесь НЕ сбрасывается: устойчивая потеря поверхности обязана
        // дойти до `Broken`. Сбрасывает только показанный кадр.
        self.driver.device_lost();
        // Первый кадр на новом устройстве дорог (атлас, ресурсы): не в среднее.
        self.phases_warmup = true;
        self.driver.request_frame(FrameCause::Retry, now);
        true
    }

    /// Внешнее событие окна (ввод, фокус, размер, перерисовка ОС) выводит из
    /// `Broken`: счётчики сбоев сбрасываются, и восстановление идёт заново по
    /// всей лестнице. Вне `Broken` счётчики не трогаются: иначе поток
    /// `Resized` при перетаскивании края окна вечно держал бы лестницу на
    /// нижней ступени и она не доходила бы до `RecreateDevice`.
    fn leave_broken(&mut self, now: Instant) {
        if self.driver.pacer_ref().is_broken() {
            self.health.reset();
            self.driver.begin_window_retry(now);
        } else {
            self.driver.pacer().set_broken(false, now);
        }
    }

    /// Данные при `Broken` — попытка восстановления (с откатом, см.
    /// `Pacer::note_wake_broken`): лестница сбоев заново, как после события окна.
    fn recover_on_data(&mut self, now: Instant) {
        if self.driver.take_recovery(now) {
            tracing::debug!("попытка восстановления рендера по данным");
            // Бюджет пересозданий устройства не открываем: мёртвое устройство
            // не должно пересоздаваться на каждой попытке по данным.
            self.health.reset_for_retry();
            self.driver.begin_recovery(now);
        }
    }

    fn set_broken(&mut self, now: Instant) {
        tracing::error!(
            "рендер неисправен: кадры по событиям окна и по данным (с откатом 1..30 с)"
        );
        self.driver.pacer().set_broken(true, now);
    }

    /// Применяет платформенный вывод фоновых запусков `background()`.
    /// Курсор и IME берутся от последнего кадра: пустые значения вывода,
    /// где кадра не было, иначе сбросили бы их.
    fn flush_background_output(&mut self, window: &Window) {
        let bg = self.driver.take_platform_output();
        if bg.commands.is_empty() {
            return;
        }
        let output = egui::PlatformOutput {
            commands: bg.commands,
            cursor_icon: self.last_cursor_icon,
            ime: self.last_ime,
            // Фоновый проход строит дерево только из корня: передав его, мы
            // свернули бы дерево UI Automation до пустого окна. Дерево уходит
            // лишь с настоящим кадром.
            #[cfg(feature = "accesskit")]
            accesskit_update: None,
            ..Default::default()
        };
        if let Some(state) = self.egui_state.as_mut() {
            state.handle_platform_output(window, output);
        }
    }

    /// `predicted_dt` egui — ожидаемый интервал кадра текущего присутствия.
    /// Значение переносится между кадрами (`RawInput::take` его не трогает).
    fn sync_predicted_dt(&mut self) {
        let dt = self.driver.pacer_ref().predicted_dt().as_secs_f32();
        if let Some(state) = self.egui_state.as_mut() {
            state.egui_input_mut().predicted_dt = dt;
        }
    }

    /// Фоновой логике нужны свежие оконные сведения, даже если после
    /// сворачивания не было UI. `take_egui_input` здесь не вызывается:
    /// накопленные клавиши, текст и viewport events остаются следующему кадру.
    fn sync_window_input(&mut self) {
        let (Some(window), Some(state)) = (&self.window, &mut self.egui_state) else {
            return;
        };
        let input = state.egui_input_mut();
        let info = input.viewports.entry(ViewportId::ROOT).or_default();
        egui_winit::update_viewport_info(info, &self.ctx, window, !self.viewport_inited);
        input.focused = info.focused.unwrap_or(input.focused);
        self.driver.state_mut().focused = input.focused;
        self.driver.update_window_input(input);
    }

    /// Перечитывает монитор окна и его частоту обновления. `force` — даже если
    /// монитор тот же (смена режима дисплея).
    fn sync_monitor(&mut self, force: bool) {
        let Some(window) = &self.window else {
            return;
        };
        let monitor = window.current_monitor();
        if !force && monitor == self.monitor {
            return;
        }
        if let Some(d) =
            refresh_interval(monitor.as_ref().and_then(|m| m.refresh_rate_millihertz()))
        {
            self.driver.pacer().set_refresh(d);
        }
        self.monitor = monitor;
    }

    // ------------------------------------------------------------- команды

    /// Исполняет команды окна.
    fn apply(&mut self, el: &ActiveEventLoop, cmds: Vec<Command>) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let now = Instant::now();
        for cmd in cmds {
            // Показ, восстановление, сворачивание и скрытие меняют то, что
            // видно на экране: прежнему кадру больше не верим.
            if matches!(
                cmd,
                Command::Show | Command::Restore | Command::Minimize | Command::HideToTray
            ) {
                self.invalidate_screen();
            }
            match cmd {
                Command::Show => {
                    // До первого кадра окно показывает `resumed` (без белой вспышки).
                    if self.reveal(el, &window, now) {
                        continue;
                    }
                    self.on_shown(now);
                }
                Command::Restore => {
                    if self.reveal(el, &window, now) {
                        continue;
                    }
                    window.set_minimized(false);
                    window.focus_window();
                    self.on_shown(now);
                }
                Command::Focus => window.focus_window(),
                Command::RequestPaste => {
                    if let Some(state) = self.egui_state.as_mut() {
                        let text = state.clipboard_text();
                        if queue_clipboard_paste(state.egui_input_mut(), text) {
                            self.driver.request_frame(FrameCause::Input, now);
                        }
                    }
                }
                Command::Minimize => {
                    self.minimized_by_app = true;
                    window.set_minimized(true);
                }
                Command::HideToTray => {
                    if self.hide_to_tray() {
                        window.set_visible(false);
                        self.driver.pacer().set_in_tray(true, now);
                    } else {
                        self.minimized_by_app = true;
                        window.set_minimized(true);
                    }
                }
                Command::SetMaximized(v) => window.set_maximized(v),
                Command::ToggleMaximize => window.set_maximized(!window.is_maximized()),
                Command::RequestAttention => {
                    window.request_user_attention(Some(UserAttentionType::Informational));
                }
                Command::SetTrayLabels { restore, quit } => self.set_tray_labels(restore, quit),
                Command::SetTrayIcon(icon) => self.set_tray_icon(icon),
                Command::Close => win32::close_self(self.hwnd),
                Command::Exit => {
                    self.exit_loop(el);
                    // Остальные команды пачки после выхода не исполняются.
                    break;
                }
                Command::ResizeTo { size, center } => self.resize_to(&window, size, center),
                Command::SetMinSize(size) => {
                    self.min_size = size;
                    window.set_min_inner_size(
                        size.map(|s| LogicalSize::new(f64::from(s.x), f64::from(s.y))),
                    );
                }
                Command::SetClearColor(c) => self.clear = c,
                Command::SetTitle(t) => window.set_title(&t),
                // Отпускание кнопки после модального цикла ОС egui не теряет и
                // без нашей помощи: `drag_window` лишь ПОСТИТ `WM_NCLBUTTONDOWN`
                // (winit-0.30.13 platform_impl/windows/window.rs:516-518), а на
                // `WM_EXITSIZEMOVE` сам winit постит `WM_LBUTTONUP`
                // (event_loop.rs:1208-1213), который egui видит как отпускание.
                Command::BeginDrag => {
                    if let Err(e) = window.drag_window() {
                        tracing::debug!("drag_window отклонён: {e}");
                    }
                }
                Command::BeginResize(dir) => {
                    if let Err(e) = window.drag_resize_window(to_winit_resize(dir)) {
                        tracing::debug!("drag_resize_window отклонён: {e}");
                    }
                }
            }
        }
    }

    /// Показывает окно: выводит из свёрнутого состояния и делает видимым. Если
    /// кадр ещё ни разу не рисовался (старт в трее), он рисуется до показа,
    /// иначе первый показ выдал бы незакрашенное содержимое.
    ///
    /// `true` — показ завершён здесь, вызывающий ничего не доделывает: первый
    /// `ui` (нарисованный здесь) снова спрятал окно (`HideToTray`), запросил
    /// выход или свернул окно (тогда окно видимо, но свёрнуто).
    fn reveal(&mut self, el: &ActiveEventLoop, window: &Window, now: Instant) -> bool {
        if !self.shown {
            return false;
        }
        if self.driver.stats().frames == 0 {
            // Без этого `paint` отказался бы рисовать скрытое окно: «в трее» и
            // «свёрнуто» (старт свёрнутым) снимаются до кадра.
            self.driver.pacer().set_in_tray(false, now);
            if window.is_minimized() == Some(true) {
                window.set_minimized(false);
                self.driver.pacer().set_minimized(false, now);
            }
            self.minimized_by_app = false;
            self.paint(el);
            if el.exiting() || self.driver.pacer_ref().is_hidden() {
                return true;
            }
            if std::mem::take(&mut self.minimized_by_app) {
                // Первый `ui` сам свернул окно: оно остаётся свёрнутым, но
                // видимым (в панели задач), как при обычном сворачивании.
                // Присутствие «свёрнуто» хост узнает по `Resized`.
                window.set_visible(true);
                self.on_shown(now);
                return true;
            }
        }
        if window.is_minimized() == Some(true) {
            window.set_minimized(false);
        }
        window.set_visible(true);
        false
    }

    /// Окно показано: значок OnHide убирается, присутствие «в трее» снимается.
    fn on_shown(&mut self, now: Instant) {
        self.tray_on_show();
        self.driver.pacer().set_in_tray(false, now);
        self.driver.note_cause(FrameCause::Show);
    }

    /// `ResizeTo`: размер ограничивается монитором (минус поля) и минимумом.
    fn resize_to(&mut self, window: &Window, size: Vec2, center: bool) {
        let monitor = window
            .current_monitor()
            .or_else(|| window.primary_monitor())
            .map(|m| {
                let s = m.size().to_logical::<f64>(window.scale_factor());
                vec2(s.width as f32, s.height as f32)
            });
        let want = compute_default_main_size(size, monitor, self.min_size);
        let _ = window.request_inner_size(LogicalSize::new(f64::from(want.x), f64::from(want.y)));
        if center {
            center_window(window, f64::from(want.x), f64::from(want.y));
        }
    }

    // ---------------------------------------------------------------- трей

    /// Прячет окно в трей: `true` — значок есть и зарегистрирован, окно можно
    /// скрыть; `false` — свернуть обычным способом (значок OnHide при этом
    /// отбрасывается).
    #[cfg(feature = "tray")]
    fn hide_to_tray(&mut self) -> bool {
        let Some(tray) = self.tray.as_mut() else {
            return false;
        };
        tray.on_hide();
        if tray.is_shown() {
            true
        } else {
            tray.on_show();
            false
        }
    }

    #[cfg(not(feature = "tray"))]
    fn hide_to_tray(&mut self) -> bool {
        false
    }

    #[cfg(feature = "tray")]
    fn tray_on_show(&mut self) {
        if let Some(t) = self.tray.as_mut() {
            t.on_show();
        }
    }

    #[cfg(not(feature = "tray"))]
    fn tray_on_show(&mut self) {}

    #[cfg(feature = "tray")]
    fn set_tray_labels(&mut self, restore: String, quit: String) {
        if let Some(t) = self.tray.as_mut() {
            t.set_labels(restore, quit);
        }
    }

    #[cfg(not(feature = "tray"))]
    fn set_tray_labels(&mut self, _restore: String, _quit: String) {}

    #[cfg(feature = "tray")]
    fn set_tray_icon(&mut self, icon: Icon) {
        if let Some(t) = self.tray.as_mut() {
            t.set_icon(icon);
        }
    }

    #[cfg(not(feature = "tray"))]
    fn set_tray_icon(&mut self, _icon: Icon) {}

    /// Событие AccessKit. Отравленный хост его игнорирует; кадр идёт обычным
    /// путём `request_frame`, поэтому скрытое окно (пейсер не рисует) его
    /// отбрасывает, а дерево уходит с первым кадром после показа.
    #[cfg(feature = "accesskit")]
    fn on_accesskit(&mut self, ev: &egui_winit::accesskit_winit::WindowEvent) {
        if self.driver.poisoned().is_some() {
            return;
        }
        let react = accesskit_reaction_for(self.driver.pacer_ref(), ev);
        if react.enable {
            self.ctx.enable_accesskit();
        }
        if react.disable {
            self.ctx.disable_accesskit();
        }
        if react.forward_action {
            if let (Some(state), egui_winit::accesskit_winit::WindowEvent::ActionRequested(req)) =
                (self.egui_state.as_mut(), ev)
            {
                state.on_accesskit_action_request(req.clone());
            }
        }
        if react.frame {
            self.driver.request_frame(FrameCause::Input, Instant::now());
        }
    }

    /// Событие трея. Принимается, только пока значок существует; кадры оно
    /// само не планирует.
    #[cfg(feature = "tray")]
    fn on_tray_event(&mut self, el: &ActiveEventLoop, ev: TrayEvent) {
        if !self.tray.as_ref().is_some_and(Tray::accepts_events) {
            return;
        }
        if ev == TrayEvent::MenuOpening {
            // Меню трея — модальный цикл окна tray-icon: `WM_ENTERMENULOOP`
            // приходит ему, а не нам. Событие отправлено до открытия меню и
            // разбирается уже внутри него.
            self.modal = true;
            return;
        }
        let quit_confirms = self.config.tray.as_ref().is_none_or(|t| t.quit_confirms);
        match tray_action(ev, quit_confirms) {
            TrayAction::Restore => self.apply(el, vec![Command::Restore]),
            TrayAction::ConfirmQuit => {
                self.apply(el, vec![Command::Restore]);
                // Подтверждение выхода должно быть видно: окно уже восстановлено.
                self.request_close(el);
            }
            // Без показа окна и без `on_close_requested`; `on_exit` зовёт
            // `teardown` в обычном порядке выхода.
            TrayAction::QuitNow => self.exit_loop(el),
        }
    }

    // ------------------------------------------------------------- события

    /// Запрос закрытия: приложение решает, закрыть или отложить.
    fn request_close(&mut self, el: &ActiveEventLoop) {
        match self.driver.close_requested() {
            CloseOutcome::Close => self.exit_loop(el),
            CloseOutcome::Pending(cmds) => {
                self.apply(el, cmds);
                self.driver.request_frame(FrameCause::Show, Instant::now());
            }
        }
    }

    /// Разбирает очередь системных событий окна. Замок отпускается до
    /// действий: вызовы окна могут повторно войти в приёмник подкласса.
    fn process_sys_events(&mut self) {
        let events: Vec<SysEvent> = lock(&self.sys_queue).drain(..).collect();
        if events.is_empty() {
            return;
        }
        let now = Instant::now();
        for ev in events {
            match ev {
                SysEvent::SessionConnected => {
                    self.session.apply(ev);
                    // Состояние дисплея после подключения неизвестно, а
                    // запросить его нельзя: перерегистрация обычно приводит
                    // к немедленному уведомлению с текущим значением. Это
                    // наблюдаемое поведение, не гарантия документации:
                    // попытка в меру возможного (запасной путь — ввод).
                    if let Some(w) = self.sys_watch.as_mut() {
                        w.renew_display();
                    }
                }
                SysEvent::SessionLocked
                | SysEvent::SessionUnlocked
                | SysEvent::DisplayOff
                | SysEvent::DisplayOn => self.session.apply(ev),
                SysEvent::Volume(change) => self.driver.push_volume(change),
                SysEvent::ModalLoop => self.modal = true,
                // Работу делает `pump_modal` после разбора очереди.
                SysEvent::ModalTick => {}
                SysEvent::SessionEnding => self.session_ending = true,
                SysEvent::DisplayChanged => {
                    // Режим дисплея или композиция сменились: показанному
                    // кадру не верим.
                    self.invalidate_screen();
                    self.sync_monitor(true);
                }
            }
        }
        let was_hidden = self.session_hidden;
        let hidden = self.session.hidden();
        self.session_hidden = hidden;
        self.driver.pacer().set_session_hidden(hidden, now);
        if was_hidden && !hidden {
            // Кадр показа после разблокировки/включения дисплея.
            self.driver.note_cause(FrameCause::Show);
        }
    }

    /// Цикл собирается заснуть (после пробуждения), а сеанс считается
    /// заблокированным: сверка с системой (пропущенный `Unlock`), иначе данные
    /// не дойдут до экрана без ввода. Событийно, без таймеров, и не чаще раза в
    /// `SESSION_RECHECK_INTERVAL`: при быстром источнике и реально
    /// заблокированном сеансе это не тысяча запросов в секунду. Пропущенная
    /// сверка оставляет один фоновый срок, чтобы единичное событие не оставило
    /// ложное скрытие. Скрытие одним выключенным дисплеем не сверяется:
    /// `GUID_SESSION_DISPLAY_STATUS` — уведомление о сеансе, а запросить
    /// состояние дисплея нельзя (защита от пропущенного `DisplayOn` — ввод).
    fn recheck_session(&mut self, now: Instant) {
        if !self.session_hidden || !self.session.needs_lock_query() {
            return;
        }
        match self.recheck.poll(now, SESSION_RECHECK_INTERVAL) {
            Recheck::Run => {}
            Recheck::Defer(d) => {
                self.driver.pacer().request_background(d, now);
                return;
            }
            Recheck::Skip => return,
        }
        let locked = win32::session_locked();
        if !self.session.reconcile(locked) {
            return;
        }
        tracing::debug!(?locked, "сеанс не скрыт: сверка с системой");
        self.session_hidden = false;
        self.driver.pacer().set_session_hidden(false, now);
        self.driver.note_cause(FrameCause::Show);
    }

    /// Ввод пользователя доказывает, что сеанс и дисплей живы (пропущенное
    /// `DisplayOn`, RDP): скрытие по состоянию сеанса снимается.
    fn clear_session_hidden(&mut self, now: Instant) {
        self.session = SessionState::default();
        self.session_hidden = false;
        self.driver.pacer().set_session_hidden(false, now);
        self.driver.note_cause(FrameCause::Show);
    }

    fn on_window_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        // Отравленный хост закрывается без вопроса и ничего больше не
        // обрабатывает: egui после паники остаётся посреди прохода.
        if self.driver.poisoned().is_some() {
            if matches!(event, WindowEvent::CloseRequested) {
                self.exit_loop(el);
            }
            return;
        }
        // `RedrawRequested` — следствие, а не раздражитель: в простое
        // (ни ввода, ни пробуждений) счётчик стоит на месте.
        if !matches!(event, WindowEvent::RedrawRequested) {
            self.driver.stats_mut().events += 1;
        }
        tracing::trace!(kind = event_kind(&event), "событие окна");
        let response = match self.egui_state.as_mut() {
            Some(state) => state.on_window_event(&window, &event),
            None => return,
        };
        let now = Instant::now();
        if self.session_hidden && proves_session_live(&event, self.last_cursor) {
            self.clear_session_hidden(now);
        }
        if let WindowEvent::CursorMoved { position, .. } = &event {
            self.last_cursor = Some(*position);
        }
        // События, после которых показанному кадру верить нельзя (сомнение —
        // рисовать): размер, масштаб, тема, перекрытие окна.
        if matches!(
            event,
            WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::ThemeChanged(_)
                | WindowEvent::Occluded(_)
        ) {
            self.invalidate_screen();
        }
        match event {
            WindowEvent::Resized(size) => self.on_resized(el, size.width, size.height),
            WindowEvent::RedrawRequested => {
                // Не наш запрос — перерисовка по требованию ОС: она выводит
                // из `Broken`; наш собственный запрос — нет.
                let ours = std::mem::take(&mut self.redraw_ours);
                // Перерисовка по требованию ОС: показанному кадру не верим.
                // (`WM_PAINT`, слившийся с нашим запросом, winit отличить не
                // даёт: такой кадр считается нашим.)
                if !ours {
                    self.invalidate_screen();
                }
                if ours {
                    self.driver.pacer().set_broken(false, now);
                } else {
                    self.leave_broken(now);
                }
                self.driver
                    .force_cause((!ours).then_some(FrameCause::OsRedraw));
                self.paint(el);
                self.driver.force_cause(None);
            }
            WindowEvent::Focused(focused) => {
                self.driver.state_mut().focused = focused;
                if focused {
                    self.leave_broken(now);
                }
                self.driver.pacer().set_focused(focused, now);
                self.driver.request_frame(FrameCause::Focus, now);
            }
            WindowEvent::Moved(_) => self.sync_monitor(false),
            WindowEvent::ScaleFactorChanged { .. } => {
                self.sync_monitor(false);
                self.driver.request_frame(FrameCause::Resize, now);
            }
            WindowEvent::CloseRequested => self.request_close(el),
            _ => {
                if response.repaint {
                    self.driver.request_frame(FrameCause::Input, now);
                }
            }
        }
    }

    /// Проход расписания: восстановление, фоновая работа, кадр по сроку.
    fn schedule(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        self.recheck_session(now);
        self.recover_on_data(now);
        if self.driver.pacer_ref().is_not_painting() {
            self.sync_window_input();
        }
        let (next, cmds) = self.driver.about_to_wait(now);
        if self.driver.pacer_ref().is_not_painting() {
            // Запрошенная перерисовка не придёт: окно перестало рисовать.
            self.redraw_ours = false;
        }
        self.apply(el, cmds);
        if let Some(window) = self.window.clone() {
            self.flush_background_output(&window);
        }

        // Холостое пробуждение по сроку: ни кадра, ни фоновой работы.
        if std::mem::take(&mut self.probe.armed) {
            let stats = self.driver.stats();
            let idle = !matches!(next, Next::Paint | Next::PaintHidden)
                && stats.frames == self.probe.frames
                && stats.background_runs == self.probe.background_runs;
            if idle {
                self.driver.stats_mut().timer_wakes += 1;
            }
        }

        if next == Next::PaintHidden {
            self.paint_hidden(el);
        }
        if next == Next::Paint {
            match self.window.as_ref() {
                // Невидимому окну `RedrawRequested` не придёт.
                // Цикл меню Windows запрошенную перерисовку тоже не доставляет.
                Some(w) if self.modal || w.is_visible() == Some(false) => self.paint(el),
                Some(w) => {
                    self.redraw_ours = true;
                    w.request_redraw();
                }
                None => {}
            }
        }
    }

    /// Проход расписания внутри чужого цикла сообщений. Без него сроки,
    /// анимации и живые данные стоят, пока пользователь держит заголовок окна
    /// или открытое меню. Таймер взводится только на известный срок: в простое
    /// окно не будится и здесь.
    fn pump_modal(&mut self, el: &ActiveEventLoop) {
        if !self.modal || self.window.is_none() || el.exiting() {
            return;
        }
        self.schedule(el);
        let wait = self
            .driver
            .pacer_ref()
            .deadline()
            .map(|t| t.saturating_duration_since(Instant::now()));
        win32::set_modal_timer(self.hwnd, wait);
    }

    /// Завершение сеанса Windows: `on_exit` выполняется сейчас, до ответа
    /// системе, — после ответа процесс могут убить. Подтверждение
    /// (`on_close_requested`) не спрашивается: показать его уже негде.
    fn end_session(&mut self, el: &ActiveEventLoop) {
        if !std::mem::take(&mut self.session_ending) {
            return;
        }
        tracing::info!("сеанс Windows завершается: выход");
        if let Some(app) = self.driver.exit() {
            self.app = Some(app);
        }
        win32::exit_done();
        self.exit_loop(el);
    }

    fn on_resized(&mut self, el: &ActiveEventLoop, w: u32, h: u32) {
        let now = Instant::now();
        // Свёрнутое безрамочное окно приходит как `Resized(160x28)` (размер
        // значка), а не 0x0: смотрим ещё и на состояние окна в ОС.
        let os_minimized = self.window.as_ref().and_then(|win| win.is_minimized());
        if is_minimized_resize(w, h, os_minimized) {
            self.driver.pacer().set_minimized(true, now);
            return;
        }
        self.driver.pacer().set_minimized(false, now);
        self.leave_broken(now);
        self.driver.note_cause(FrameCause::Resize);
        if let Some(window) = &self.window {
            self.driver.state_mut().maximized = window.is_maximized();
        }
        let resized = self.render.as_mut().is_some_and(|r| r.resize(w, h));
        if resized {
            // Модальный цикл ресайза Windows не обслуживает отложенный
            // redraw: кадр рисуется сразу.
            self.paint(el);
        } else {
            // Восстановление с тем же размером: `Resized` и следующий
            // `Focused(true)` сливаются в один кадр.
            self.driver.request_frame(FrameCause::Resize, now);
        }
    }
}

impl<A, F> ApplicationHandler<HostEvent> for Runner<A, F>
where
    A: HostApp,
    F: FnOnce(&CreationContext<'_, A::Msg>) -> A,
{
    fn new_events(&mut self, _el: &ActiveEventLoop, cause: StartCause) {
        let _handler = win32::enter_handler();
        let stats = self.driver.stats();
        self.probe = TimerProbe {
            armed: matches!(cause, StartCause::ResumeTimeReached { .. }),
            frames: stats.frames,
            background_runs: stats.background_runs,
        };
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        let _handler = win32::enter_handler();
        if self.started {
            return;
        }
        self.started = true;
        if let Err(e) = self.boot(el) {
            self.boot_error = Some(e);
            self.exit_loop(el);
            return;
        }
        // Невидимое окно `RedrawRequested` на Windows не получает
        // (egui#5229), поэтому первый кадр рисуется прямым вызовом, а окно
        // показывается при любом его исходе: несостоявшийся кадр
        // планируется заново.
        self.paint(el);
        self.shown = true;
        // «Старт в трее»/свёрнутым (`HideToTray` из `on_message` или первого
        // `ui`) уже скрыл окно: показывать его нельзя.
        let hidden = self.driver.pacer_ref().is_hidden();
        if let Some(window) = &self.window {
            if show_after_first_paint(hidden, el.exiting()) {
                window.set_visible(true);
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: HostEvent) {
        let _handler = win32::enter_handler();
        match event {
            HostEvent::Wake => {
                self.process_sys_events();
                let now = Instant::now();
                let _ = self.check_gpu_flags(now);
                if self.driver.pacer_ref().is_not_painting() {
                    self.sync_window_input();
                }
                let cmds = self.driver.on_wake(now);
                self.apply(el, cmds);
            }
            HostEvent::Sys => self.process_sys_events(),
            #[cfg(feature = "tray")]
            HostEvent::Tray(ev) => self.on_tray_event(el, ev),
            #[cfg(feature = "accesskit")]
            HostEvent::AccessKit(ev) => self.on_accesskit(&ev.window_event),
        }
        self.end_session(el);
        self.pump_modal(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let _handler = win32::enter_handler();
        self.on_window_event(el, event);
        self.pump_modal(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let _handler = win32::enter_handler();
        if std::mem::take(&mut self.modal) {
            win32::set_modal_timer(self.hwnd, None);
        }
        if self.window.is_none() || el.exiting() {
            return;
        }
        self.schedule(el);
        let flow = match self.driver.pacer_ref().deadline() {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        };
        el.set_control_flow(flow);
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        let _handler = win32::enter_handler();
        self.teardown();
    }
}

// ------------------------------------------------------------ чистые функции

/// Показывать ли окно после первого кадра: нет, если оно уже спрятано
/// (в трей, свёрнуто, сеанс заблокирован) командой, пришедшей до показа.
/// Свёрнуто ли окно по событию `Resized`: нулевой размер или ОС говорит, что
/// окно свёрнуто (размер значка в панели задач — не нулевой).
fn is_minimized_resize(w: u32, h: u32, os_minimized: Option<bool>) -> bool {
    w == 0 || h == 0 || os_minimized == Some(true)
}

/// Событие, которое возможно только при живом сеансе и включённом дисплее:
/// ввод пользователя или получение фокуса. `CursorMoved` с той же позицией, что
/// и раньше, — синтетический (Windows шлёт их и без движения мыши) и ничего не
/// доказывает.
fn proves_session_live(e: &WindowEvent, last_cursor: Option<PhysicalPosition<f64>>) -> bool {
    match e {
        WindowEvent::KeyboardInput { .. }
        | WindowEvent::MouseInput { .. }
        | WindowEvent::Focused(true) => true,
        WindowEvent::CursorMoved { position, .. } => last_cursor != Some(*position),
        _ => false,
    }
}

/// Что делать с событием трея.
#[cfg(feature = "tray")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayAction {
    Restore,
    /// Восстановить окно и спросить `on_close_requested`.
    ConfirmQuit,
    /// Выйти сразу.
    QuitNow,
}

#[cfg(feature = "tray")]
fn tray_action(ev: TrayEvent, quit_confirms: bool) -> TrayAction {
    match (ev, quit_confirms) {
        // `MenuOpening` сюда не доходит (см. `on_tray_event`).
        (TrayEvent::Restore | TrayEvent::MenuOpening, _) => TrayAction::Restore,
        (TrayEvent::Quit, true) => TrayAction::ConfirmQuit,
        (TrayEvent::Quit, false) => TrayAction::QuitNow,
    }
}

/// Не показывать и после `exit()` из первого кадра.
fn show_after_first_paint(presence_hidden: bool, exiting: bool) -> bool {
    !presence_hidden && !exiting
}

/// Размер основного окна с учётом монитора: не больше монитора минус поля
/// ([`SCREEN_MARGIN`]), но не меньше минимума. Без сведений о мониторе
/// размер не ограничивается сверху. Перенос `compute_default_main_size` из
/// E-NxT (`shell/src/event_loop.rs`).
fn compute_default_main_size(want: Vec2, monitor: Option<Vec2>, min: Option<Vec2>) -> Vec2 {
    let m = monitor.unwrap_or(Vec2::splat(f32::MAX));
    let floor = min.unwrap_or(Vec2::ZERO);
    vec2(
        want.x.min(m.x - SCREEN_MARGIN).max(floor.x).max(1.0),
        want.y.min(m.y - SCREEN_MARGIN).max(floor.y).max(1.0),
    )
}

/// Левый верхний угол окна размера `win` (физические пиксели), центрированного
/// на мониторе с позицией `mpos` и размером `msize`.
fn centered_position(mpos: (i32, i32), msize: (u32, u32), win: (f64, f64)) -> (i32, i32) {
    let x = mpos.0 + ((f64::from(msize.0) - win.0) / 2.0).round() as i32;
    let y = mpos.1 + ((f64::from(msize.1) - win.1) / 2.0).round() as i32;
    (x, y)
}

/// Центрирует окно на текущем мониторе для логического размера. Размер
/// пересчитывается в физический по масштабу окна (внешний размер до
/// применения `request_inner_size` ещё не обновился).
fn center_window(window: &Window, logical_w: f64, logical_h: f64) {
    let Some(monitor) = window.current_monitor() else {
        return;
    };
    let scale = window.scale_factor();
    let msize = monitor.size();
    let mpos = monitor.position();
    let (x, y) = centered_position(
        (mpos.x, mpos.y),
        (msize.width, msize.height),
        (logical_w * scale, logical_h * scale),
    );
    window.set_outer_position(PhysicalPosition::new(x, y));
}

/// Интервал обновления по частоте монитора в миллигерцах; нулевая или
/// отсутствующая частота — `None`.
fn refresh_interval(millihertz: Option<u32>) -> Option<Duration> {
    let mhz = millihertz.filter(|&m| m > 0)?;
    Some(Duration::from_secs_f64(1000.0 / f64::from(mhz)))
}

fn to_winit_resize(dir: ResizeDir) -> ResizeDirection {
    match dir {
        ResizeDir::North => ResizeDirection::North,
        ResizeDir::South => ResizeDirection::South,
        ResizeDir::East => ResizeDirection::East,
        ResizeDir::West => ResizeDirection::West,
        ResizeDir::NorthEast => ResizeDirection::NorthEast,
        ResizeDir::NorthWest => ResizeDirection::NorthWest,
        ResizeDir::SouthEast => ResizeDirection::SouthEast,
        ResizeDir::SouthWest => ResizeDirection::SouthWest,
    }
}

/// Короткое имя вида события окна (для журнала простоя).
fn event_kind(e: &WindowEvent) -> &'static str {
    match e {
        WindowEvent::Resized(_) => "Resized",
        WindowEvent::Moved(_) => "Moved",
        WindowEvent::RedrawRequested => "RedrawRequested",
        WindowEvent::Focused(_) => "Focused",
        WindowEvent::CursorMoved { .. } => "CursorMoved",
        WindowEvent::CursorEntered { .. } => "CursorEntered",
        WindowEvent::CursorLeft { .. } => "CursorLeft",
        WindowEvent::MouseInput { .. } => "MouseInput",
        WindowEvent::MouseWheel { .. } => "MouseWheel",
        WindowEvent::KeyboardInput { .. } => "KeyboardInput",
        WindowEvent::ModifiersChanged(_) => "ModifiersChanged",
        WindowEvent::Occluded(_) => "Occluded",
        WindowEvent::ThemeChanged(_) => "ThemeChanged",
        WindowEvent::ScaleFactorChanged { .. } => "ScaleFactorChanged",
        WindowEvent::CloseRequested => "CloseRequested",
        _ => "other",
    }
}

/// Иконка окна winit из `Icon`; битая иконка — без иконки.
fn window_icon(icon: &Icon) -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height).ok()
}

/// Тот же текстовый путь, что у Ctrl+V в egui-winit; пустой буфер не будит UI.
fn queue_clipboard_paste(input: &mut egui::RawInput, text: Option<String>) -> bool {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return false;
    };
    input
        .events
        .push(egui::Event::Paste(text.replace("\r\n", "\n")));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_request_delivers_one_normalized_event_and_empty_is_idle() {
        let mut input = egui::RawInput::default();
        assert!(!queue_clipboard_paste(&mut input, None));
        assert!(!queue_clipboard_paste(&mut input, Some(String::new())));
        assert!(input.events.is_empty());
        assert!(queue_clipboard_paste(
            &mut input,
            Some("s: 01\r\nc: ё🙂".into())
        ));
        assert!(
            matches!(input.events.as_slice(), [egui::Event::Paste(text)] if text == "s: 01\nc: ё🙂")
        );
    }

    #[test]
    fn main_size_keeps_want_on_a_huge_monitor() {
        let s = compute_default_main_size(vec2(1200.0, 800.0), Some(vec2(3840.0, 2160.0)), None);
        assert_eq!(s, vec2(1200.0, 800.0));
    }

    #[test]
    fn main_size_shrinks_leaving_a_margin() {
        let s = compute_default_main_size(vec2(1200.0, 800.0), Some(vec2(1024.0, 768.0)), None);
        assert_eq!(s, vec2(1024.0 - SCREEN_MARGIN, 768.0 - SCREEN_MARGIN));
    }

    #[test]
    fn main_size_never_goes_below_min() {
        let s = compute_default_main_size(
            vec2(1200.0, 800.0),
            Some(vec2(800.0, 600.0)),
            Some(vec2(850.0, 700.0)),
        );
        assert_eq!(s, vec2(850.0, 700.0));
    }

    #[test]
    fn main_size_without_monitor_is_unbounded_and_without_min_positive() {
        assert_eq!(
            compute_default_main_size(vec2(1200.0, 800.0), None, None),
            vec2(1200.0, 800.0)
        );
        // Крошечный монитор без минимума не даёт нулевого окна.
        let s = compute_default_main_size(vec2(100.0, 100.0), Some(vec2(10.0, 10.0)), None);
        assert_eq!(s, vec2(1.0, 1.0));
    }

    #[test]
    fn centering_accounts_for_monitor_origin() {
        assert_eq!(
            centered_position((0, 0), (1920, 1080), (800.0, 600.0)),
            (560, 240)
        );
        // Второй монитор слева от основного: отрицательное начало.
        assert_eq!(
            centered_position((-1920, 0), (1920, 1080), (800.0, 600.0)),
            (-1360, 240)
        );
        // Окно больше монитора уходит в минус, но симметрично.
        assert_eq!(
            centered_position((0, 0), (1000, 1000), (1200.0, 1000.0)),
            (-100, 0)
        );
    }

    #[test]
    fn refresh_from_millihertz() {
        assert_eq!(
            refresh_interval(Some(60_000)),
            Some(Duration::from_secs_f64(1.0 / 60.0))
        );
        assert_eq!(
            refresh_interval(Some(144_000)).map(|d| d.as_micros()),
            Some(6944)
        );
        assert_eq!(refresh_interval(Some(0)), None);
        assert_eq!(refresh_interval(None), None);
    }

    #[test]
    fn resize_directions_map_one_to_one() {
        use ResizeDir::*;
        let all = [
            (North, ResizeDirection::North),
            (South, ResizeDirection::South),
            (East, ResizeDirection::East),
            (West, ResizeDirection::West),
            (NorthEast, ResizeDirection::NorthEast),
            (NorthWest, ResizeDirection::NorthWest),
            (SouthEast, ResizeDirection::SouthEast),
            (SouthWest, ResizeDirection::SouthWest),
        ];
        for (ours, theirs) in all {
            assert_eq!(to_winit_resize(ours), theirs);
        }
    }

    #[test]
    fn minimized_is_detected_by_os_state_not_only_zero_size() {
        assert!(is_minimized_resize(0, 0, None));
        assert!(
            is_minimized_resize(160, 28, Some(true)),
            "значок свёрнутого окна"
        );
        assert!(!is_minimized_resize(760, 520, Some(false)));
        assert!(!is_minimized_resize(760, 520, None));
    }

    #[test]
    fn start_hidden_is_not_shown_after_first_paint() {
        assert!(show_after_first_paint(false, false));
        assert!(
            !show_after_first_paint(true, false),
            "старт в трее остаётся в трее"
        );
        assert!(
            !show_after_first_paint(false, true),
            "после exit() из первого кадра окно не показывается"
        );
    }

    #[cfg(feature = "tray")]
    #[test]
    fn tray_quit_follows_quit_confirms() {
        assert_eq!(
            tray_action(TrayEvent::Quit, true),
            TrayAction::ConfirmQuit,
            "по умолчанию: Restore и on_close_requested"
        );
        assert_eq!(tray_action(TrayEvent::Quit, false), TrayAction::QuitNow);
        for c in [true, false] {
            assert_eq!(tray_action(TrayEvent::Restore, c), TrayAction::Restore);
        }
        assert!(crate::config::TrayConfig::new(crate::config::TrayMode::Always, "x").quit_confirms);
        assert!(
            !crate::config::TrayConfig::new(crate::config::TrayMode::Always, "x")
                .quit_confirms(false)
                .quit_confirms
        );
    }

    #[test]
    fn input_and_focus_prove_the_session_is_live() {
        use winit::dpi::PhysicalPosition;
        use winit::event::{DeviceId, ElementState, MouseButton};
        let device_id = DeviceId::dummy();
        let at = PhysicalPosition::new(1.0, 2.0);
        let moved = WindowEvent::CursorMoved {
            device_id,
            position: at,
        };
        assert!(proves_session_live(&moved, None), "первая позиция");
        assert!(proves_session_live(
            &moved,
            Some(PhysicalPosition::new(5.0, 5.0))
        ));
        assert!(
            !proves_session_live(&moved, Some(at)),
            "та же позиция — синтетическое событие"
        );
        assert!(proves_session_live(
            &WindowEvent::MouseInput {
                device_id,
                state: ElementState::Pressed,
                button: MouseButton::Left,
            },
            None
        ));
        assert!(proves_session_live(&WindowEvent::Focused(true), None));
        // `KeyboardInput` собрать нельзя (`KeyEvent` непрозрачен), он входит в
        // тот же `matches!`.
        assert!(!proves_session_live(&WindowEvent::Focused(false), None));
        assert!(!proves_session_live(
            &WindowEvent::CursorLeft { device_id },
            None
        ));
        assert!(!proves_session_live(&WindowEvent::RedrawRequested, None));
        assert!(!proves_session_live(&WindowEvent::Occluded(true), None));
    }

    #[cfg(feature = "accesskit")]
    #[test]
    fn accesskit_reaction_follows_eframe() {
        use egui::accesskit::{Action, ActionRequest, NodeId, TreeId};
        use egui_winit::accesskit_winit::WindowEvent as Ak;
        let r = |enable, disable, forward_action, frame| AccessKitReaction {
            enable,
            disable,
            forward_action,
            frame,
        };
        assert_eq!(
            accesskit_reaction(&Ak::InitialTreeRequested, true),
            r(true, false, false, true)
        );
        let req = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(1),
            data: None,
        };
        assert_eq!(
            accesskit_reaction(&Ak::ActionRequested(req.clone()), true),
            r(false, false, true, true)
        );
        // Не рисуем: действие не передаётся (иначе выполнится позже, против
        // изменившегося интерфейса), кадр запрашивается как раньше.
        assert_eq!(
            accesskit_reaction(&Ak::ActionRequested(req), false),
            r(false, false, false, true)
        );
        assert_eq!(
            accesskit_reaction(&Ak::AccessibilityDeactivated, true),
            r(false, true, false, false)
        );
    }

    #[cfg(feature = "accesskit")]
    #[test]
    fn hidden_window_does_not_forward_accesskit_actions() {
        use crate::config::PacingConfig;
        use crate::pacing::Pacer;
        use egui::accesskit::{Action, ActionRequest, NodeId, TreeId};
        use egui_winit::accesskit_winit::WindowEvent as Ak;
        let ev = Ak::ActionRequested(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(1),
            data: None,
        });
        let mut pacer = Pacer::new(&PacingConfig::default());
        assert!(accesskit_reaction_for(&pacer, &ev).forward_action);
        pacer.set_minimized(true, Instant::now());
        assert!(pacer.is_not_painting());
        let r = accesskit_reaction_for(&pacer, &ev);
        assert!(!r.forward_action, "скрытому окну действие не передаётся");
        assert!(r.frame);
    }

    #[test]
    fn create_panic_is_recorded_and_not_propagated() {
        let mut slot = None;
        let r = run_create::<u8>(|| panic!("create-boom"), &mut slot);
        assert!(r.is_err());
        assert!(slot.as_deref().is_some_and(|m| m.contains("create-boom")));
        let mut slot = None;
        let r = run_create(|| 7u8, &mut slot);
        assert_eq!(r.map(|b| *b), Ok(7));
        assert!(slot.is_none());
    }

    #[test]
    fn create_panic_is_panicked_not_boot() {
        let msg = "паника в create: x".to_owned();
        let e = boot_failure::<u8>(Some(msg.clone()), Some(msg));
        assert!(matches!(e, Some(HostError::Panicked { app: None, .. })));
        let e = boot_failure::<u8>(Some("нет GPU".into()), None);
        assert!(matches!(e, Some(HostError::Boot(_))));
        assert!(boot_failure::<u8>(None, None).is_none());
    }

    #[test]
    fn host_error_display_is_informative() {
        let boot: HostError = HostError::Boot("нет GPU".into());
        assert!(boot.to_string().contains("нет GPU"));
        let p: HostError<u8> = HostError::Panicked {
            message: "boom".into(),
            app: Some(Box::new(1)),
        };
        assert!(p.to_string().contains("boom"));
        assert!(HostError::<()>::AlreadyRan.to_string().contains("Host"));
        let e: &dyn std::error::Error = &boot;
        assert!(e.source().is_none());
    }
}
