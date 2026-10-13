//! # egui-toast
//!
//! Очередь всплывающих уведомлений («тостов») для egui: четыре вида
//! ([`ToastKind`]), текст и необязательное пояснение, кнопки действий,
//! крестик, автозакрытие с паузой под курсором, угол привязки, лимит
//! видимых и тема ([`ToastTheme`]).
//!
//! ## Быстрый пример
//!
//! ```rust,no_run
//! # use egui_toast::{Toast, ToastActionEvent, Toasts};
//! # let ctx: egui::Context = egui::Context::default();
//! // Хранится в состоянии приложения.
//! let mut toasts = Toasts::new();
//! const OPEN_HEAPS: u64 = 1;
//! toasts.push(
//!     Toast::warning("Память почти исчерпана")
//!         .detail("Занято 92 % лимита")
//!         .action(OPEN_HEAPS, "Открыть в «Кучах»"),
//! );
//!
//! // Каждый кадр, после остального UI.
//! let events = toasts.show(&ctx);
//! if let Some(ToastActionEvent { id: OPEN_HEAPS, .. }) = events.action {
//!     /* открыть «Кучи» */
//! }
//! ```
//!
//! ## Данные кнопки действия
//!
//! [`Toast::action_with`] прикладывает к кнопке произвольные данные
//! ([`ToastPayload`], `Any + Send + Sync`) — например, какую таблицу
//! выгружать. Они доезжают до [`ToastEvents::action`] как есть, в том числе
//! из уведомления, отправленного рабочим потоком через [`ToastSender`]:
//!
//! ```rust,no_run
//! # use egui_toast::{Toast, ToastActionEvent, Toasts};
//! # let ctx: egui::Context = egui::Context::default();
//! # let mut toasts = Toasts::new();
//! const EXPORT: u64 = 2;
//! let sender = toasts.sender(&ctx);
//! std::thread::spawn(move || {
//!     sender.send(Toast::success("Готово").action_with(EXPORT, "Открыть", "heaps.tsv".to_owned()));
//! });
//! if let Some(ToastActionEvent { id: EXPORT, payload: Some(p), .. }) = toasts.show(&ctx).action {
//!     if let Some(path) = p.downcast_ref::<String>() { let _ = path; }
//! }
//! ```
//!
//! ## Перерисовка
//!
//! Событийная модель: пока очередь пуста или все видимые уведомления
//! «липкие» ([`Toast::sticky`]), крейт не просит ни одного кадра. Таймер
//! (`request_repaint_after`) заводится только пока есть видимое
//! уведомление с истекающим сроком, а курсор не стоит ни на одной карточке
//! и окно в фокусе. Время уведомления начинает идти, когда оно стало
//! **видимым** (лишние сверх [`Toasts::max_visible`] ждут в очереди).
//!
//! Раскладка стека считается по кэшу высот карточек. Если высота
//! карточки оказалась не той, по которой считали позиции (новая карточка),
//! стек за тот же кадр перестраивается (`request_discard`) или, когда egui
//! уже не даёт лишних проходов, запрашивается ещё один кадр; когда высоты
//! не меняются, лишних кадров нет.
//!
//! ## Время
//!
//! Пока курсор над любой карточкой, сроки **всего** стека стоят. Сроки
//! стоят и пока окно не в фокусе (`InputState::focused`), а кадр, пришедший
//! позже назначенного пробуждения больше чем на секунду (окно было
//! свёрнуто, процесс стоял), считается паузой: уведомления не истекают
//! невидимыми. Бэкенд должен выставлять `focused` (eframe делает это сам).
//!
//! ## Правка на месте и группировка повторов
//!
//! [`Toasts::update`] правит показанное уведомление по [`ToastId`]
//! (текст, вид, пояснение, кнопки, срок), не двигая его и не проигрывая
//! появление заново; срок продлевается явно
//! ([`ToastEdit::extend_timer`], [`ToastEdit::restart_timer`]).
//! [`Toast::group_key`] делает то же само: повтор с тем же ключом вливается
//! в стоящее уведомление, внутри карточки растёт «×N»
//! ([`ToastLabels::repeat`]), срок отсчитывается заново. Таймер при этом
//! по-прежнему один `request_repaint_after` до ближайшего срока: ближайший
//! `show` пересчитывает его под новый срок. [`Toasts::visible`] отдаёт
//! список показанных уведомлений ([`ToastInfo`]) без рисования и без
//! запроса кадров — для тестов и снимков. [`Toasts::queued`] отдаёт всю
//! очередь (показанные и ждущие) без `Context`, забирая и канал
//! [`ToastSender`].
//!
//! ## Из другого потока
//!
//! [`Toasts::sender`] отдаёт [`ToastSender`] (`Clone + Send`): `send` кладёт
//! уведомление в канал и будит UI (`request_repaint`); [`Toasts::show`]
//! забирает канал в начале кадра. [`Toasts::push_in`] требует `&mut Toasts`
//! и годится только в потоке UI.
//!
//! ## События и многопроходные кадры
//!
//! Каждое событие ([`ToastEvents`]) возвращается **один раз** — тем вызовом
//! [`Toasts::show`], в проходе которого оно случилось. Если egui перерисует
//! кадр вторым проходом (`request_discard`), второй вызов вернёт только
//! новые события; обрабатывайте события в каждом вызове, не затирая
//! результат предыдущего прохода.
//!
//! ## Слой
//!
//! Карточки лежат в `Order::Tooltip` — над модалками (`egui-modal`) и их
//! подложкой: уведомление остаётся кликабельным, пока открыта модалка.
//! Между карточками слой пуст: клики и прокрутка в зазорах проходят к
//! виджетам под стеком.

mod theme;

pub use theme::ToastTheme;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, Context, CornerRadius, Frame, Id, Margin, Order, Rect, RichText, Sense,
    Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};
use egui_mods_core::sanitize::{finite_or, non_negative_or, positive_or};

/// Цвет крестика по умолчанию — единый по workspace (`egui-modal`,
/// `egui-window`, `egui-tabs`).
pub const CLOSE_RED: Color32 = Color32::from_rgb(220, 90, 90);

/// Размер зоны нажатия крестика.
const CLOSE_HIT: f32 = 20.0;
/// Размах диагоналей крестика.
const CLOSE_GLYPH: f32 = 7.0;
/// Ширина цветной полосы вида.
const STRIPE_W: f32 = 4.0;
/// Допуск срабатывания таймера: egui может разбудить чуть раньше срока.
const WAKE_SLACK: f64 = 0.002;
/// Поле внутри карточки.
const PAD: i8 = 10;
/// Разрыв между кадрами дольше этого сверх назначенного пробуждения —
/// пауза (свёрнутое окно, остановка процесса): сроки не тикают.
const MAX_GAP: f64 = 1.0;
/// Высота ещё не измеренной карточки (до первого показа), пиксели.
const EST_HEIGHT: f32 = 56.0;
/// Допуск сравнения высот: меньше — не считается изменением.
const HEIGHT_EPS: f32 = 0.5;

/// Вид уведомления: цвет полосы и метка для скринридера.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Идентификатор уведомления в очереди ([`Toasts::push`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ToastId(pub u64);

/// Срок жизни уведомления.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToastDuration {
    /// Взять [`Toasts::default_duration`].
    Default,
    /// Не закрывается само — только крестиком, действием или кодом.
    Sticky,
    /// Столько секунд видимости (NaN/∞ → 5, отрицательное → 0).
    Secs(f32),
}

/// Почему уведомление ушло из очереди.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ToastDismissReason {
    /// Истёк срок.
    Expired,
    /// Крестик.
    CloseButton,
    /// Нажата кнопка действия (если не [`Toast::keep_on_action`]).
    Action,
    /// [`Toasts::dismiss`] / [`Toasts::clear`] из кода.
    Programmatic,
}

/// Данные, приложенные к кнопке действия ([`Toast::action_with`]).
///
/// Дёшево клонируется (`Arc`), `Send + Sync` — поэтому годится для
/// уведомлений, отправляемых из рабочих потоков. Тип стёрт; достаётся через
/// [`Self::downcast_ref`] / [`Self::downcast`].
///
/// Равенство — по тождеству (`Arc::ptr_eq`): два payload равны, только если это
/// один и тот же объект (клон). Содержимое не сравнивается, `T` не обязан
/// быть `PartialEq`.
#[derive(Clone)]
pub struct ToastPayload(Arc<dyn std::any::Any + Send + Sync>);

impl ToastPayload {
    /// Обернуть значение.
    #[must_use]
    pub fn new<T: std::any::Any + Send + Sync>(value: T) -> Self {
        Self(Arc::new(value))
    }

    /// Значение по ссылке, если оно типа `T`.
    #[must_use]
    pub fn downcast_ref<T: std::any::Any>(&self) -> Option<&T> {
        self.0.downcast_ref::<T>()
    }

    /// Общее владение значением, если оно типа `T` (без копирования).
    #[must_use]
    pub fn downcast<T: std::any::Any + Send + Sync>(&self) -> Option<Arc<T>> {
        Arc::clone(&self.0).downcast::<T>().ok()
    }
}

impl std::fmt::Debug for ToastPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ToastPayload(..)")
    }
}

impl PartialEq for ToastPayload {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ToastPayload {}

/// Кнопка действия уведомления.
///
/// Равенство сравнивает `id`, подпись и payload по тождеству
/// ([`ToastPayload`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToastAction {
    /// Идентификатор, который вернёт [`ToastEvents::action`].
    pub id: u64,
    /// Подпись.
    pub label: String,
    /// Данные кнопки ([`Toast::action_with`]); `None` у обычного
    /// [`Toast::action`].
    pub payload: Option<ToastPayload>,
}

/// Одно уведомление. Создаётся `Toast::info(..)` и т. п., настраивается
/// билдером и кладётся в очередь [`Toasts::push`].
#[derive(Clone, Debug)]
pub struct Toast {
    kind: ToastKind,
    text: String,
    detail: Option<String>,
    actions: Vec<ToastAction>,
    duration: ToastDuration,
    close_button: bool,
    keep_on_action: bool,
    /// Ключ группировки ([`Toast::group_key`]).
    group: Option<u64>,
}

impl Toast {
    /// Уведомление вида `kind` с основным текстом.
    #[must_use]
    pub fn new(kind: ToastKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            detail: None,
            actions: Vec::new(),
            duration: ToastDuration::Default,
            close_button: true,
            keep_on_action: false,
            group: None,
        }
    }

    #[must_use]
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(ToastKind::Info, text)
    }

    #[must_use]
    pub fn success(text: impl Into<String>) -> Self {
        Self::new(ToastKind::Success, text)
    }

    #[must_use]
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(ToastKind::Warning, text)
    }

    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self::new(ToastKind::Error, text)
    }

    /// Пояснение мелким шрифтом под основным текстом (переносится).
    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Добавить кнопку действия. Клик вернёт [`ToastActionEvent`] в
    /// [`ToastEvents::action`] и (если не [`Self::keep_on_action`]) закроет
    /// уведомление.
    #[must_use]
    pub fn action(mut self, id: u64, label: impl Into<String>) -> Self {
        self.actions.push(ToastAction {
            id,
            label: label.into(),
            payload: None,
        });
        self
    }

    /// [`Self::action`] с данными: `payload` вернётся в
    /// [`ToastActionEvent::payload`] при клике. Для уведомлений из рабочих
    /// потоков ([`ToastSender`]) — поэтому `Send + Sync`.
    #[must_use]
    pub fn action_with(
        mut self,
        id: u64,
        label: impl Into<String>,
        payload: impl std::any::Any + Send + Sync,
    ) -> Self {
        self.actions.push(ToastAction {
            id,
            label: label.into(),
            payload: Some(ToastPayload::new(payload)),
        });
        self
    }

    /// Не закрывать само: ни одного таймера, пока оно не закрыто руками.
    #[must_use]
    pub fn sticky(mut self) -> Self {
        self.duration = ToastDuration::Sticky;
        self
    }

    /// Закрыть само через `secs` секунд видимости (пауза под курсором).
    #[must_use]
    pub fn duration(mut self, secs: f32) -> Self {
        self.duration = ToastDuration::Secs(secs);
        self
    }

    /// Показывать крестик закрытия. По умолчанию — да.
    #[must_use]
    pub fn close_button(mut self, on: bool) -> Self {
        self.close_button = on;
        self
    }

    /// Прежнее имя [`Self::close_button`] (как в `egui-modal`).
    #[deprecated(note = "переименовано в `close_button`")]
    #[must_use]
    pub fn closable(self, on: bool) -> Self {
        self.close_button(on)
    }

    /// Не закрывать уведомление по клику на кнопку действия. По умолчанию —
    /// закрывать.
    #[must_use]
    pub fn keep_on_action(mut self, on: bool) -> Self {
        self.keep_on_action = on;
        self
    }

    /// Ключ группировки (опционально): пока в очереди есть уведомление с
    /// тем же ключом, новое **не добавляется**, а вливается в него —
    /// содержимое (вид, текст, пояснение, кнопки) берётся из нового, внутри
    /// карточки растёт счётчик «×N» ([`ToastLabels::repeat`]), срок
    /// отсчитывается заново, место в стеке и анимация появления не
    /// меняются. Без ключа (по умолчанию) каждое `push` — новое
    /// уведомление. Закрываемое (уже решённое к уходу) уведомление не
    /// принимает повторов.
    #[must_use]
    pub fn group_key(mut self, key: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.group = Some(Id::new(key).value());
        self
    }

    /// Вид.
    #[must_use]
    pub fn kind(&self) -> ToastKind {
        self.kind
    }

    /// Основной текст.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// Подписи для скринридера и крестика: русские или английские.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastLabels {
    /// Подпись крестика закрытия.
    pub close: String,
    pub info: String,
    pub success: String,
    pub warning: String,
    pub error: String,
    /// Шаблон счётчика повторов ([`Toast::group_key`]); `{n}` заменяется
    /// числом. По умолчанию `«×{n}»`.
    pub repeat: String,
}

impl ToastLabels {
    /// Русские подписи (по умолчанию).
    #[must_use]
    pub fn ru() -> Self {
        Self {
            repeat: "×{n}".into(),
            close: "Закрыть".into(),
            info: "Информация".into(),
            success: "Успех".into(),
            warning: "Предупреждение".into(),
            error: "Ошибка".into(),
        }
    }

    /// Английские подписи.
    #[must_use]
    pub fn en() -> Self {
        Self {
            repeat: "×{n}".into(),
            close: "Close".into(),
            info: "Information".into(),
            success: "Success".into(),
            warning: "Warning".into(),
            error: "Error".into(),
        }
    }

    /// Счётчик повторов для `n`.
    fn repeat_text(&self, n: u32) -> String {
        self.repeat.replace("{n}", &n.to_string())
    }

    fn kind(&self, kind: ToastKind) -> &str {
        match kind {
            ToastKind::Info => &self.info,
            ToastKind::Success => &self.success,
            ToastKind::Warning => &self.warning,
            ToastKind::Error => &self.error,
        }
    }
}

impl Default for ToastLabels {
    fn default() -> Self {
        Self::ru()
    }
}

/// Что произошло за один вызов [`Toasts::show`].
///
/// Каждое событие возвращается один раз — вызовом, в проходе которого оно
/// случилось (см. раздел «События и многопроходные кадры» в документации
/// крейта).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToastEvents {
    /// Нажата кнопка действия. Одно за вызов.
    pub action: Option<ToastActionEvent>,
    /// Ушедшие из очереди (с причиной).
    pub dismissed: Vec<(ToastId, ToastDismissReason)>,
}

/// Нажатая кнопка действия ([`ToastEvents::action`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToastActionEvent {
    /// Уведомление, чью кнопку нажали.
    pub toast: ToastId,
    /// Идентификатор кнопки ([`Toast::action`]).
    pub id: u64,
    /// Данные кнопки ([`Toast::action_with`]); `None` у обычной.
    pub payload: Option<ToastPayload>,
}

/// Снимок уведомления очереди ([`Toasts::visible`], [`Toasts::queued`]) —
/// для тестов и снимков приложения.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToastInfo {
    pub id: ToastId,
    pub kind: ToastKind,
    /// Основной текст (без счётчика «×N»).
    pub text: String,
    pub detail: Option<String>,
    /// Подпись первой кнопки действия.
    pub action_label: Option<String>,
    /// Все кнопки действий (с payload, см. [`ToastAction::payload`]).
    pub actions: Vec<ToastAction>,
    /// Сколько осталось до автозакрытия на момент последнего кадра;
    /// `None` — липкое **или срок ещё не идёт**: уведомление не показано
    /// ([`Self::shown`] = `false`) либо только что влито в группу / получило
    /// `restart_timer` и ждёт ближайшего `show`. Различайте по `shown` и
    /// [`ToastDuration`] вашего `Toast`. Стоит на паузе вместе со сроками
    /// стека.
    pub remaining: Option<Duration>,
    /// Сколько раз пришла группа ([`Toast::group_key`]); 1 — без повторов.
    pub count: u32,
    /// Нарисовано ли в последнем кадре. У [`Toasts::visible`] всегда `true`;
    /// у [`Toasts::queued`] `false` для ждущих сверх [`Toasts::max_visible`]
    /// и ещё не дошедших до первого кадра.
    pub shown: bool,
}

/// Итог [`Toasts::push_outcome`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToastPush {
    /// Новое уведомление или то, в которое влилось повторное.
    pub id: ToastId,
    /// `true` — повтор влился в существующее уведомление группы.
    pub merged: bool,
    /// Счётчик группы после вызова (1 — новое).
    pub count: u32,
}

/// Правка показанного уведомления «на месте» ([`Toasts::update`]).
///
/// Карточка не пересоздаётся: место в стеке, порядок и анимация появления
/// сохраняются. Срок управляется явно: по умолчанию правка его **не**
/// трогает; [`Self::restart_timer`] и [`Self::extend_timer`] — продление.
#[derive(Debug)]
pub struct ToastEdit<'a> {
    toast: &'a mut Toast,
    deadline: &'a mut Option<f64>,
    count: u32,
}

impl ToastEdit<'_> {
    /// Текущий основной текст.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.toast.text
    }

    /// Текущий вид.
    #[must_use]
    pub fn kind(&self) -> ToastKind {
        self.toast.kind
    }

    /// Счётчик группы (1 — без повторов).
    #[must_use]
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Заменить основной текст.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.toast.text = text.into();
    }

    /// Заменить вид (цвет полосы, метка для скринридера).
    pub fn set_kind(&mut self, kind: ToastKind) {
        self.toast.kind = kind;
    }

    /// Задать пояснение.
    pub fn set_detail(&mut self, detail: impl Into<String>) {
        self.toast.detail = Some(detail.into());
    }

    /// Убрать пояснение.
    pub fn clear_detail(&mut self) {
        self.toast.detail = None;
    }

    /// Добавить кнопку действия (как [`Toast::action`]).
    pub fn add_action(&mut self, id: u64, label: impl Into<String>) {
        self.toast.actions.push(ToastAction {
            id,
            label: label.into(),
            payload: None,
        });
    }

    /// Добавить кнопку действия с данными (как [`Toast::action_with`]).
    pub fn add_action_with(
        &mut self,
        id: u64,
        label: impl Into<String>,
        payload: impl std::any::Any + Send + Sync,
    ) {
        self.toast.actions.push(ToastAction {
            id,
            label: label.into(),
            payload: Some(ToastPayload::new(payload)),
        });
    }

    /// Убрать все кнопки действий (вместе с их данными).
    pub fn clear_actions(&mut self) {
        self.toast.actions.clear();
    }

    /// Начать срок заново: полный срок отсчитывается с ближайшего кадра
    /// (для липкого — ничего). Кадр нужно разбудить самому
    /// ([`Toasts::update_in`]).
    pub fn restart_timer(&mut self) {
        *self.deadline = None;
    }

    /// Продлить срок ещё на `secs` секунд (NaN/∞/отрицательное → 0).
    /// Не показанное ещё или липкое уведомление не меняется: срок
    /// у него и так полный / отсутствует.
    pub fn extend_timer(&mut self, secs: f32) {
        if let Some(d) = self.deadline.as_mut() {
            *d += f64::from(finite_or(secs, 0.0).max(0.0));
        }
    }

    /// Новый срок `secs` секунд, отсчёт заново (как [`Toast::duration`]).
    pub fn set_duration(&mut self, secs: f32) {
        self.toast.duration = ToastDuration::Secs(secs);
        *self.deadline = None;
    }

    /// Сделать липким: таймер снимается (как [`Toast::sticky`]).
    pub fn set_sticky(&mut self) {
        self.toast.duration = ToastDuration::Sticky;
        *self.deadline = None;
    }
}

/// Состояние одного уведомления в очереди.
#[derive(Debug)]
struct Entry {
    id: ToastId,
    toast: Toast,
    /// Сколько раз пришла группа ([`Toast::group_key`]).
    count: u32,
    /// Момент закрытия (время egui, секунды); `None` — ещё не показано или
    /// липкое.
    deadline: Option<f64>,
    /// Было ли под курсором в прошлом проходе (пауза таймера всего стека).
    hovered: bool,
    /// Причина закрытия, если оно уже решено (код или клик): уйдёт из
    /// очереди в ближайшем `show`.
    closing: Option<ToastDismissReason>,
    /// Высота карточки по итогам прошлого показа; `None` — не измерена.
    height: Option<f32>,
}

impl Entry {
    fn new(id: ToastId, toast: Toast) -> Self {
        Self {
            id,
            toast,
            count: 1,
            deadline: None,
            hovered: false,
            closing: None,
            height: None,
        }
    }

    /// Снимок для [`Toasts::visible`] / [`Toasts::queued`]; `now` — время
    /// egui, от которого считается остаток срока.
    fn info(&self, shown: bool, now: f64) -> ToastInfo {
        ToastInfo {
            id: self.id,
            kind: self.toast.kind,
            text: self.toast.text.clone(),
            detail: self.toast.detail.clone(),
            action_label: self.toast.actions.first().map(|a| a.label.clone()),
            actions: self.toast.actions.clone(),
            remaining: self
                .deadline
                .map(|d| Duration::from_secs_f64((d - now).max(0.0))),
            count: self.count,
            shown,
        }
    }
}

/// Отправитель уведомлений из любого потока ([`Toasts::sender`]).
///
/// `Clone + Send`: клонируйте в рабочие потоки. [`Self::send`] кладёт
/// уведомление в канал и будит UI; уведомление появится в очереди при
/// ближайшем [`Toasts::show`] (или [`Toasts::push`] / [`Toasts::dismiss`]).
#[derive(Clone, Debug)]
pub struct ToastSender {
    tx: Sender<(ToastId, Toast)>,
    next_id: Arc<AtomicU64>,
    ctx: Context,
}

impl ToastSender {
    /// Отправить уведомление и разбудить UI (`request_repaint`). Возвращает
    /// его [`ToastId`] — тот же, что придёт в [`ToastEvents`]. Если очередь
    /// уже уничтожена, уведомление теряется.
    pub fn send(&self, toast: Toast) -> ToastId {
        let id = ToastId(self.next_id.fetch_add(1, Ordering::Relaxed));
        if self.tx.send((id, toast)).is_ok() {
            self.ctx.request_repaint();
        }
        id
    }
}

/// Очередь уведомлений. Хранится в состоянии приложения; [`Toasts::show`]
/// вызывается раз в кадр.
#[derive(Debug)]
pub struct Toasts {
    id_salt: Id,
    items: Vec<Entry>,
    next_id: Arc<AtomicU64>,
    tx: Sender<(ToastId, Toast)>,
    rx: Receiver<(ToastId, Toast)>,
    /// Время прошлого `show` (для компенсации пауз).
    last_seen: Option<f64>,
    /// Время, на которое мы заказали пробуждение (ближайший срок).
    wake: Option<f64>,
    anchor: Align2,
    margin: Vec2,
    width: f32,
    spacing: f32,
    max_visible: usize,
    default_duration: f32,
    theme: Option<ToastTheme>,
    labels: ToastLabels,
}

impl Default for Toasts {
    fn default() -> Self {
        Self::new()
    }
}

/// Что карточке нужно от очереди (без заимствования всей очереди).
struct CardCfg<'a> {
    labels: &'a ToastLabels,
    width: f32,
    id_salt: Id,
}

fn card_id_of(salt: Id, id: ToastId) -> Id {
    salt.with(("card", id.0))
}

fn close_id_of(salt: Id, id: ToastId) -> Id {
    salt.with(("close", id.0))
}

/// Убрать из очереди решённые к закрытию (и, если дан `now`, истёкшие).
/// `true`, если что-то ушло.
fn reap(items: &mut Vec<Entry>, now: Option<f64>, events: &mut ToastEvents) -> bool {
    let before = events.dismissed.len();
    let mut i = 0;
    while i < items.len() {
        let e = &items[i];
        let expired = now.is_some_and(|n| e.deadline.is_some_and(|d| n + WAKE_SLACK >= d));
        let reason = e.closing.or(expired.then_some(ToastDismissReason::Expired));
        if let Some(reason) = reason {
            let e = items.remove(i);
            events.dismissed.push((e.id, reason));
        } else {
            i += 1;
        }
    }
    events.dismissed.len() != before
}

impl Toasts {
    /// Пустая очередь: правый нижний угол, 4 видимых, 5 секунд, ширина 320.
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            id_salt: Id::new("egui-toast"),
            items: Vec::new(),
            next_id: Arc::new(AtomicU64::new(1)),
            tx,
            rx,
            last_seen: None,
            wake: None,
            anchor: Align2::RIGHT_BOTTOM,
            margin: vec2(16.0, 16.0),
            width: 320.0,
            spacing: 8.0,
            max_visible: 4,
            default_duration: 5.0,
            theme: None,
            labels: ToastLabels::ru(),
        }
    }

    /// Соль идентификатора, если в одном окне две очереди.
    #[must_use]
    pub fn id_salt(mut self, salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.id_salt = Id::new(("egui-toast", salt));
        self
    }

    /// Угол экрана, к которому привязан стек. По умолчанию — правый нижний.
    #[must_use]
    pub fn anchor(mut self, anchor: Align2) -> Self {
        self.anchor = anchor;
        self
    }

    /// Отступ стека от края экрана (NaN/∞ → 16, отрицательное → 0).
    #[must_use]
    pub fn margin(mut self, margin: Vec2) -> Self {
        self.margin = vec2(
            non_negative_or(margin.x, 16.0),
            non_negative_or(margin.y, 16.0),
        );
        self
    }

    /// Ширина карточки (NaN/∞/неположительная → 320, не меньше 120).
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = positive_or(width, 320.0).max(120.0);
        self
    }

    /// Сколько уведомлений видно одновременно (минимум 1); остальные ждут
    /// в очереди, и срок у них не идёт.
    #[must_use]
    pub fn max_visible(mut self, n: usize) -> Self {
        self.max_visible = n.max(1);
        self
    }

    /// Срок по умолчанию, секунды (NaN/∞/неположительное → 5).
    #[must_use]
    pub fn default_duration(mut self, secs: f32) -> Self {
        self.default_duration = positive_or(secs, 5.0);
        self
    }

    /// Тема. По умолчанию — [`ToastTheme::from_visuals`] активного стиля.
    #[must_use]
    pub fn theme(mut self, theme: &ToastTheme) -> Self {
        self.theme = Some(theme.clone());
        self
    }

    /// Подписи (русские по умолчанию).
    #[must_use]
    pub fn labels(mut self, labels: ToastLabels) -> Self {
        self.labels = labels;
        self
    }

    /// Забрать из канала ([`Self::sender`]) всё, что туда успели положить.
    fn drain(&mut self) {
        while let Ok((id, toast)) = self.rx.try_recv() {
            self.insert(id, toast);
        }
    }

    /// В конец очереди или, при совпавшем [`Toast::group_key`], в
    /// существующее уведомление группы (срок — заново, место — прежнее).
    fn insert(&mut self, id: ToastId, toast: Toast) -> ToastPush {
        if let Some(g) = toast.group
            && let Some(e) = self
                .items
                .iter_mut()
                .find(|e| e.toast.group == Some(g) && e.closing.is_none())
        {
            e.count = e.count.saturating_add(1);
            e.toast = toast;
            e.deadline = None;
            return ToastPush {
                id: e.id,
                merged: true,
                count: e.count,
            };
        }
        self.items.push(Entry::new(id, toast));
        ToastPush {
            id,
            merged: false,
            count: 1,
        }
    }

    /// Положить уведомление в конец очереди. Без `Context` кадр не
    /// запрашивается: обычно `push` зовут из обработчика события, после
    /// которого кадр и так будет; иначе — [`Self::push_in`] (в потоке UI)
    /// или [`Self::sender`] (из любого потока).
    ///
    /// С [`Toast::group_key`] повтор вливается в уже стоящее уведомление
    /// группы, и возвращается **его** id.
    pub fn push(&mut self, toast: Toast) -> ToastId {
        self.push_outcome(toast).id
    }

    /// [`Self::push`], но с итогом: влилось ли в существующее
    /// уведомление группы и каков счётчик (например, чтобы писать в журнал
    /// только первое уведомление группы).
    pub fn push_outcome(&mut self, toast: Toast) -> ToastPush {
        self.drain();
        let id = ToastId(self.next_id.fetch_add(1, Ordering::Relaxed));
        self.insert(id, toast)
    }

    /// Править уведомление «на месте» (текст, вид, пояснение, кнопки,
    /// срок): карточка остаётся на своём месте и не проигрывает появление
    /// заново. `false`, если такого нет или оно уже решено к закрытию.
    /// Кадр сам не запрашивается — [`Self::update_in`] или кадр от события,
    /// из обработчика которого вы зовёте `update`.
    ///
    /// Срок правка не трогает, пока явно не позвать
    /// [`ToastEdit::restart_timer`] / [`ToastEdit::extend_timer`] /
    /// [`ToastEdit::set_duration`]; следующий `show` сам пересчитает
    /// будильник под новый срок.
    pub fn update(&mut self, id: ToastId, edit: impl FnOnce(&mut ToastEdit<'_>)) -> bool {
        self.drain();
        let Some(e) = self
            .items
            .iter_mut()
            .find(|e| e.id == id && e.closing.is_none())
        else {
            return false;
        };
        let mut handle = ToastEdit {
            toast: &mut e.toast,
            deadline: &mut e.deadline,
            count: e.count,
        };
        edit(&mut handle);
        true
    }

    /// [`Self::update`] + `ctx.request_repaint()` — для вызова вне кадра
    /// в потоке UI.
    pub fn update_in(
        &mut self,
        ctx: &Context,
        id: ToastId,
        edit: impl FnOnce(&mut ToastEdit<'_>),
    ) -> bool {
        let found = self.update(id, edit);
        if found {
            ctx.request_repaint();
        }
        found
    }

    /// Показанные сейчас уведомления в порядке очереди — для тестов и
    /// снимков приложения. Чистое чтение: ничего не рисует, не будит UI и
    /// не меняет очередь. Видимо то, что нарисовано в последнем кадре
    /// (ждущие в очереди сверх [`Self::max_visible`], ещё не показанные и
    /// закрываемые не входят). Остаток срока считается на время последнего
    /// кадра и стоит на паузе вместе со сроками стека.
    pub fn visible(&self, ctx: &Context) -> impl Iterator<Item = ToastInfo> + use<'_> {
        let (time, focused) = ctx.input(|i| (i.time, i.focused));
        let shown = self.items.len().min(self.max_visible);
        let paused = !focused || self.items[..shown].iter().any(|e| e.hovered);
        let last = self.last_seen.unwrap_or(time);
        let now = if paused { last } else { time.max(last) };
        self.items[..shown]
            .iter()
            .filter(|e| e.height.is_some() && e.closing.is_none())
            .map(move |e| e.info(true, now))
    }

    /// Вся очередь по порядку — показанные и ждущие (сверх
    /// [`Self::max_visible`] либо ещё не дошедшие до первого кадра), без
    /// закрываемых. Читается без `Context` и без рисования.
    ///
    /// Сначала забирает канал [`ToastSender`] тем же путём, что и
    /// [`Self::show`] (группировка по [`Toast::group_key`], ids, правки), так
    /// что отправленное из другого потока видно сразу, без кадра. Кадр не
    /// запрашивается (будить UI уже успел `send`), а следующий `show` ведёт
    /// себя так, будто `queued` не вызывали: канал просто уже пуст.
    ///
    /// [`ToastInfo::shown`] — нарисовано ли в последнем кадре (то же правило,
    /// что у [`Self::visible`]). `remaining` у показанных считается на момент
    /// последнего кадра (часов нет — без экстраполяции, поэтому между кадрами
    /// не убывает); у не показанных — `None`: срок не идёт, пока уведомление
    /// не стало видимым. Липкие тоже `None`; отличайте по `shown`.
    pub fn queued(&mut self) -> impl Iterator<Item = ToastInfo> + '_ {
        self.drain();
        let now = self.last_seen.unwrap_or(0.0);
        let max = self.max_visible;
        self.items
            .iter()
            .enumerate()
            .filter(|(_, e)| e.closing.is_none())
            .map(move |(i, e)| e.info(i < max && e.height.is_some(), now))
    }

    /// [`Self::push`] + `ctx.request_repaint()` — для вызова вне кадра в
    /// потоке UI (по сообщению канала, из обработчика). Из другого потока —
    /// [`Self::sender`].
    pub fn push_in(&mut self, ctx: &Context, toast: Toast) -> ToastId {
        let id = self.push(toast);
        ctx.request_repaint();
        id
    }

    /// Отправитель для фоновых потоков: `Clone + Send`, `send(toast)`
    /// кладёт уведомление в канал и будит UI через `ctx`. [`Self::show`]
    /// забирает канал в начале кадра; ids общие с [`Self::push`].
    #[must_use]
    pub fn sender(&self, ctx: &Context) -> ToastSender {
        ToastSender {
            tx: self.tx.clone(),
            next_id: Arc::clone(&self.next_id),
            ctx: ctx.clone(),
        }
    }

    /// Закрыть уведомление из кода. Оно уйдёт (с событием
    /// `Programmatic`) в ближайшем [`Self::show`]; кадр сами не
    /// запрашиваем. `false`, если такого нет.
    pub fn dismiss(&mut self, id: ToastId) -> bool {
        self.drain();
        match self.items.iter_mut().find(|e| e.id == id) {
            Some(e) => {
                e.closing.get_or_insert(ToastDismissReason::Programmatic);
                true
            }
            None => false,
        }
    }

    /// Закрыть все уведомления (как [`Self::dismiss`] для каждого).
    pub fn clear(&mut self) {
        self.drain();
        for e in &mut self.items {
            e.closing.get_or_insert(ToastDismissReason::Programmatic);
        }
    }

    /// Сколько уведомлений в очереди (видимых и ожидающих). Отправленные
    /// через [`ToastSender`], но ещё не забранные из канала, не учитываются;
    /// канал забирают [`Self::show`], [`Self::queued`], `push`, `update`,
    /// `dismiss` и `clear`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Пуста ли очередь (см. оговорку у [`Self::len`]).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Id карточки уведомления: `ctx.read_response(..).rect` даёт её
    /// прямоугольник (для тестов приложения).
    #[must_use]
    pub fn card_id(&self, id: ToastId) -> Id {
        card_id_of(self.id_salt, id)
    }

    /// Id крестика уведомления — для `ctx.read_response(..)` в тестах
    /// приложения.
    #[must_use]
    pub fn close_button_id(&self, id: ToastId) -> Id {
        close_id_of(self.id_salt, id)
    }

    /// Прямоугольник карточки по итогам последнего кадра; `None`, если она
    /// не рисовалась (ждёт в очереди, ушла, ещё не было кадра).
    #[must_use]
    pub fn card_rect(&self, ctx: &Context, id: ToastId) -> Option<Rect> {
        // Берём прямоугольник слоя, а не `read_response`: после кадра в два
        // прохода тот может вернуть положение из отброшенного прохода.
        self.items
            .iter()
            .find(|e| e.id == id && e.height.is_some())
            .and_then(|e| ctx.memory(|m| m.area_rect(self.id_salt.with(("area", e.id.0)))))
    }

    /// Прямоугольник крестика по итогам последнего кадра; `None`, если
    /// крестика нет ([`Toast::close_button`]`(false)`) или карточка не
    /// рисовалась.
    #[must_use]
    pub fn close_button_rect(&self, ctx: &Context, id: ToastId) -> Option<Rect> {
        let close = self
            .items
            .iter()
            .any(|e| e.id == id && e.toast.close_button);
        close
            .then(|| self.card_rect(ctx, id).map(close_hit_rect))
            .flatten()
    }

    /// Нарисовать стек и обработать ввод. Звать раз в кадр (или проход),
    /// после остального UI (слой — `Order::Tooltip`, над модалками).
    ///
    /// Возвращает события этого вызова; каждое событие — ровно один раз.
    pub fn show(&mut self, ctx: &Context) -> ToastEvents {
        self.drain();
        let mut events = ToastEvents::default();
        let (now, focused) = ctx.input(|i| (i.time, i.focused));

        // 1) Пауза: пока курсор над любой карточкой, окно не в фокусе или
        // кадр пришёл много позже заказанного пробуждения (свёрнутое окно,
        // остановка процесса), сроки всего стека стоят.
        let elapsed = non_negative_or(now - self.last_seen.unwrap_or(now), 0.0);
        let vis = self.items.len().min(self.max_visible);
        let hovered = self.items[..vis].iter().any(|e| e.hovered);
        let stalled = elapsed > MAX_GAP && self.wake.is_none_or(|w| now - w > MAX_GAP);
        if elapsed > 0.0 && (hovered || !focused || stalled) {
            for d in self.items.iter_mut().filter_map(|e| e.deadline.as_mut()) {
                *d += elapsed;
            }
        }
        self.last_seen = Some(now);

        // 2) Истёкшие и закрытые из кода уходят до расчёта видимых.
        reap(&mut self.items, Some(now), &mut events);

        // 3) Видимые: срок начинает идти с первого показа.
        let vis = self.items.len().min(self.max_visible);
        for e in &mut self.items[..vis] {
            if e.deadline.is_none() {
                e.deadline = match e.toast.duration {
                    ToastDuration::Sticky => None,
                    ToastDuration::Default => Some(now + f64::from(self.default_duration)),
                    ToastDuration::Secs(s) => Some(now + f64::from(finite_or(s, 5.0).max(0.0))),
                };
            }
        }

        // 4) Рисуем и собираем клики.
        if vis > 0 {
            self.draw(ctx, vis, &mut events);
        }

        // 5) Закрытые кликом убираем; стек перестроится в следующем кадре.
        if reap(&mut self.items, None, &mut events) {
            ctx.request_repaint();
        }

        // 6) Таймер — только пока есть видимое истекающее, курсор не над
        // стеком и окно в фокусе.
        let vis = self.items.len().min(self.max_visible);
        self.wake = None;
        if focused && !self.items[..vis].iter().any(|e| e.hovered) {
            let next = self.items[..vis]
                .iter()
                .filter_map(|e| e.deadline)
                .map(|d| (d - now).max(0.0))
                .fold(None, |acc: Option<f64>, r| {
                    Some(acc.map_or(r, |a| a.min(r)))
                });
            if let Some(rem) = next {
                self.wake = Some(now + rem);
                ctx.request_repaint_after(Duration::from_secs_f64(rem + WAKE_SLACK));
            }
        }
        events
    }

    /// Раскладка стека по кэшу высот и рисование: по Area на карточку, чтобы
    /// зазоры между карточками не перехватывали ввод.
    fn draw(&mut self, ctx: &Context, n: usize, events: &mut ToastEvents) {
        let owned;
        let theme = match &self.theme {
            Some(t) => t,
            None => {
                owned = ToastTheme::from_visuals(&ctx.global_style().visuals);
                &owned
            }
        };
        let cfg = CardCfg {
            labels: &self.labels,
            width: self.width,
            id_salt: self.id_salt,
        };
        let screen = ctx.content_rect();
        let card_w = card_width(self.width);
        let est = self
            .items
            .iter()
            .find_map(|e| e.height)
            .unwrap_or(EST_HEIGHT);
        let height = |e: &Entry| e.height.unwrap_or(est);
        let total = self.items[..n].iter().map(height).sum::<f32>() + self.spacing * (n - 1) as f32;
        let x = match self.anchor.x() {
            Align::Min => screen.left() + self.margin.x,
            Align::Center => screen.center().x - card_w * 0.5,
            Align::Max => screen.right() - self.margin.x - card_w,
        };
        let mut y = match self.anchor.y() {
            Align::Min => screen.top() + self.margin.y,
            Align::Center => screen.center().y - total * 0.5,
            Align::Max => screen.bottom() - self.margin.y - total,
        };
        // Новое — у края привязки: сверху вверху, снизу внизу.
        let reversed = self.anchor.y() == Align::Min;

        let mut moved = false;
        for k in 0..n {
            let idx = if reversed { n - 1 - k } else { k };
            let used = height(&self.items[idx]);
            let pos = pos2(x, y);
            y += used + self.spacing;
            let e = &mut self.items[idx];
            let r = egui::Area::new(self.id_salt.with(("area", e.id.0)))
                .order(Order::Tooltip)
                .fixed_pos(pos)
                .interactable(true)
                .sense(Sense::hover())
                .show(ctx, |ui| card(ui, e, theme, &cfg))
                .inner;
            e.hovered = r.hovered;
            // Первый показ: Area меряет карточку невидимым проходом, поэтому
            // перекладываем сразу, а не кадром позже.
            moved |= e.height.is_none() || (r.height - used).abs() > HEIGHT_EPS;
            e.height = Some(r.height);
            if let Some(a) = r.action {
                if events.action.is_none() {
                    // Payload клонируется (Arc) только по клику.
                    events.action = Some(ToastActionEvent {
                        toast: e.id,
                        id: e.toast.actions[a].id,
                        payload: e.toast.actions[a].payload.clone(),
                    });
                }
                if !e.toast.keep_on_action {
                    e.closing = Some(ToastDismissReason::Action);
                }
            } else if r.close {
                e.closing = Some(ToastDismissReason::CloseButton);
            }
        }

        // Высота оказалась не той, по которой считали позиции: перекладываем
        // в этом же кадре, а если egui проходов больше не даёт — просим ещё
        // кадр. Высота карточки зависит только от её содержимого и ширины,
        // поэтому цикл ограничен: на втором проходе кэш точный.
        if moved {
            if !ctx.will_discard() {
                ctx.request_discard("egui-toast: стек перестроен");
            }
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        }
    }
}

/// Зона нажатия крестика в правом верхнем углу карточки `card`.
fn close_hit_rect(card: Rect) -> Rect {
    Rect::from_min_size(
        pos2(
            card.right() - f32::from(PAD) * 0.5 - CLOSE_HIT,
            card.top() + 4.0,
        ),
        Vec2::splat(CLOSE_HIT),
    )
}

/// Полная ширина карточки при ширине стека `width`.
fn card_width(width: f32) -> f32 {
    let inner_w = (width - f32::from(PAD) * 2.0 - STRIPE_W).max(40.0);
    inner_w + f32::from(PAD) * 2.0 + STRIPE_W
}

/// Карточка одного уведомления.
fn card(ui: &mut Ui, e: &Entry, theme: &ToastTheme, cfg: &CardCfg<'_>) -> CardResult {
    let mut out = CardResult::default();
    let t = &e.toast;
    let accent = theme.kind_color(t.kind);
    let urgent = matches!(t.kind, ToastKind::Warning | ToastKind::Error);
    let close_pad = if t.close_button { CLOSE_HIT } else { 0.0 };
    let inner_w = (cfg.width - f32::from(PAD) * 2.0 - STRIPE_W).max(40.0);

    // Id по уведомлению, а не по позиции: узлы AccessKit стабильны, когда
    // стек перестраивается.
    let frame = ui.scope_builder(
        UiBuilder::new()
            .id_salt(("card", e.id.0))
            .sense(Sense::hover()),
        |ui| {
            ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                node.set_role(if urgent {
                    egui::accesskit::Role::Alert
                } else {
                    egui::accesskit::Role::Status
                });
                node.set_live(if urgent {
                    egui::accesskit::Live::Assertive
                } else {
                    egui::accesskit::Live::Polite
                });
                // Строка собирается только когда AccessKit включён.
                let repeat = (e.count > 1).then(|| cfg.labels.repeat_text(e.count));
                let head = match &repeat {
                    Some(r) => format!("{} {}", t.text, r),
                    None => t.text.clone(),
                };
                node.set_label(match &t.detail {
                    Some(d) => format!("{}: {}. {}", cfg.labels.kind(t.kind), head, d),
                    None => format!("{}: {}", cfg.labels.kind(t.kind), head),
                });
            });
            Frame::new()
                .fill(theme.card_fill)
                .stroke(theme.card_stroke)
                .corner_radius(theme.corner_radius)
                .shadow(theme.shadow)
                .inner_margin(Margin {
                    left: PAD + STRIPE_W as i8,
                    right: PAD,
                    top: PAD,
                    bottom: PAD,
                })
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.vertical(|ui| {
                        ui.set_max_width(inner_w - close_pad);
                        if e.count > 1 {
                            // Счётчик повторов — в той же строке, приглушённым
                            // цветом.
                            let mut job = LayoutJob::default();
                            job.append(
                                &t.text,
                                0.0,
                                TextFormat::simple(theme.text_font.clone(), theme.text),
                            );
                            job.append(
                                &cfg.labels.repeat_text(e.count),
                                6.0,
                                TextFormat::simple(theme.text_font.clone(), theme.detail),
                            );
                            ui.add(egui::Label::new(job).wrap());
                        } else {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&t.text)
                                        .font(theme.text_font.clone())
                                        .color(theme.text),
                                )
                                .wrap(),
                            );
                        }
                        if let Some(d) = &t.detail {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(d)
                                        .font(theme.detail_font.clone())
                                        .color(theme.detail),
                                )
                                .wrap(),
                            );
                        }
                        if !t.actions.is_empty() {
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                for (k, a) in t.actions.iter().enumerate() {
                                    let btn = egui::Button::new(
                                        RichText::new(&a.label)
                                            .font(theme.action_font.clone())
                                            .color(theme.action_ink()),
                                    )
                                    .fill(theme.action_fill)
                                    .stroke(Stroke::NONE);
                                    if ui.add(btn).clicked() {
                                        out.action = Some(k);
                                    }
                                }
                            });
                        }
                    });
                })
        },
    );
    let rect = frame.inner.response.rect;
    out.height = rect.height();

    // Цветная полоса вида — по левому краю карточки.
    let cr = theme.corner_radius;
    ui.painter().rect_filled(
        Rect::from_min_size(rect.min, vec2(STRIPE_W, rect.height())),
        CornerRadius {
            nw: cr.nw,
            sw: cr.sw,
            ne: 0,
            se: 0,
        },
        accent,
    );

    // Ответ карточки — по нему читают rect; наведение — по указателю.
    // Регистрируется до крестика, чтобы тот оставался сверху.
    let _ = ui.interact(rect, card_id_of(cfg.id_salt, e.id), Sense::hover());
    out.hovered = ui.rect_contains_pointer(rect);

    // Крестик — поверх правого верхнего угла.
    if t.close_button {
        let hit = close_hit_rect(rect);
        let resp = ui
            .interact(hit, close_id_of(cfg.id_salt, e.id), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &cfg.labels.close)
        });
        let color = if resp.hovered() || resp.has_focus() {
            brighten(theme.close, 1.2)
        } else {
            theme.close
        };
        if resp.has_focus() {
            // Клавиатурный фокус: рамка 1 px внутри зоны нажатия (цвет — `info`,
            // в теме палитры это акцент).
            egui_mods_core::chrome::focus_ring(ui.painter(), hit, theme.info);
        }
        egui_mods_core::paint::cross(
            ui.painter(),
            hit.center(),
            CLOSE_GLYPH * 0.5,
            Stroke::new(1.4, color),
        );
        out.close = resp.clicked();
    }

    out
}

#[derive(Default)]
struct CardResult {
    /// Индекс нажатой кнопки в `Toast::actions`.
    action: Option<usize>,
    close: bool,
    hovered: bool,
    height: f32,
}

/// Умножить каналы (непрозрачного) цвета, с насыщением.
fn brighten(c: Color32, factor: f32) -> Color32 {
    let f = |v: u8| (f32::from(v) * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

#[cfg(test)]
mod tests;
