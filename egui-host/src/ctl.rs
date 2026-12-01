//! Команды окна: `WindowCtl` (для пользовательского кода) и `Frame`
//! (контекст кадра UI). Модуль чистый — без winit.

use std::mem::discriminant;
use std::ops::{Deref, DerefMut};

use crate::{GpuInfo, HostStats, Icon, Presence};

/// Направление изменения размера окна за край или угол.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeDir {
    /// Верхний край.
    North,
    /// Нижний край.
    South,
    /// Правый край.
    East,
    /// Левый край.
    West,
    /// Правый верхний угол.
    NorthEast,
    /// Левый верхний угол.
    NorthWest,
    /// Правый нижний угол.
    SouthEast,
    /// Левый нижний угол.
    SouthWest,
}

/// Команда окну, накопленная за кадр ([`WindowCtl`] / [`Frame`]).
///
/// Хост выполняет команды после кадра. Вне цикла (тесты, офскрин-снимки)
/// их читают через [`Frame::commands`] у [`Frame::detached`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Command {
    /// [`WindowCtl::show`].
    Show,
    /// [`WindowCtl::restore`].
    Restore,
    /// [`WindowCtl::focus`].
    Focus,
    /// [`WindowCtl::minimize`].
    Minimize,
    /// [`WindowCtl::hide_to_tray`].
    HideToTray,
    /// [`WindowCtl::set_maximized`].
    SetMaximized(bool),
    /// [`Frame::toggle_maximize`].
    ToggleMaximize,
    /// [`WindowCtl::request_attention`].
    RequestAttention,
    /// [`WindowCtl::set_tray_labels`].
    SetTrayLabels {
        /// Пункт «развернуть».
        restore: String,
        /// Пункт «выход».
        quit: String,
    },
    /// [`WindowCtl::set_tray_icon`].
    SetTrayIcon(Icon),
    /// [`WindowCtl::close`].
    Close,
    /// [`WindowCtl::exit`].
    Exit,
    /// [`WindowCtl::resize_to`].
    ResizeTo {
        /// Новый размер, точки.
        size: egui::Vec2,
        /// Центрировать на мониторе.
        center: bool,
    },
    /// [`WindowCtl::set_min_size`].
    SetMinSize(Option<egui::Vec2>),
    /// [`WindowCtl::set_clear_color`].
    SetClearColor(egui::Color32),
    /// [`WindowCtl::set_title`].
    SetTitle(String),
    /// [`Frame::begin_drag`].
    BeginDrag,
    /// [`Frame::begin_resize`].
    BeginResize(ResizeDir),
    /// Читает текст системного буфера и передаёт `Event::Paste` следующему кадру.
    RequestPaste,
}

/// Снимок состояния окна, доступный UI на время кадра.
#[derive(Debug, Clone)]
pub(crate) struct WindowState {
    pub focused: bool,
    pub maximized: bool,
    pub presence: Presence,
    pub gpu: GpuInfo,
    pub stats: HostStats,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            focused: false,
            maximized: false,
            presence: Presence::Focused,
            gpu: GpuInfo::default(),
            stats: HostStats::default(),
        }
    }
}

/// Управление окном из UI: чтение состояния и постановка команд.
///
/// Команды не выполняются сразу — хост применяет их после кадра. За
/// несколько проходов кадра команды одного вида сливаются (побеждает
/// последняя), `exit` поглощает `close`.
pub struct WindowCtl {
    pub(crate) state: WindowState,
    pub(crate) cmds: Vec<Command>,
}

impl WindowCtl {
    pub(crate) fn new(state: WindowState) -> Self {
        Self {
            state,
            cmds: Vec::new(),
        }
    }

    /// Есть ли у окна фокус ввода.
    pub fn focused(&self) -> bool {
        self.state.focused
    }

    /// Развёрнуто ли окно на всю рабочую область.
    pub fn maximized(&self) -> bool {
        self.state.maximized
    }

    /// Текущее состояние присутствия окна (влияет на темп кадров).
    pub fn presence(&self) -> Presence {
        self.state.presence
    }

    /// Сведения о GPU.
    pub fn gpu(&self) -> &GpuInfo {
        &self.state.gpu
    }

    /// Счётчики и тайминги хоста.
    pub fn stats(&self) -> &HostStats {
        &self.state.stats
    }

    /// Показывает окно (из трея или свёрнутого состояния).
    pub fn show(&mut self) {
        self.cmds.push(Command::Show);
    }

    /// Показывает окно, разворачивает его из свёрнутого состояния и даёт фокус.
    pub fn restore(&mut self) {
        self.cmds.push(Command::Restore);
    }

    /// Выводит окно на передний план и даёт ему фокус.
    pub fn focus(&mut self) {
        self.cmds.push(Command::Focus);
    }

    /// Сворачивает окно.
    pub fn minimize(&mut self) {
        self.cmds.push(Command::Minimize);
    }

    /// Прячет окно в трей. Без трея (или если иконку создать нельзя) — обычное
    /// сворачивание.
    pub fn hide_to_tray(&mut self) {
        self.cmds.push(Command::HideToTray);
    }

    /// Разворачивает (`true`) или возвращает обычный размер (`false`).
    pub fn set_maximized(&mut self, v: bool) {
        self.cmds.push(Command::SetMaximized(v));
    }

    /// Просит ОС привлечь внимание пользователя к окну.
    pub fn request_attention(&mut self) {
        self.cmds.push(Command::RequestAttention);
    }

    /// Задаёт подписи пунктов меню трея: «показать» и «выход».
    pub fn set_tray_labels(&mut self, restore: impl Into<String>, quit: impl Into<String>) {
        self.cmds.push(Command::SetTrayLabels {
            restore: restore.into(),
            quit: quit.into(),
        });
    }

    /// Меняет только иконку трея после кадра; без трея команда игнорируется.
    /// Для скрытого `OnHide` значка сохраняется до следующего сворачивания.
    pub fn set_tray_icon(&mut self, icon: Icon) {
        self.cmds.push(Command::SetTrayIcon(icon));
    }

    /// Закрывает окно: запрос идёт через `CloseRequested` в
    /// `HostApp::on_close_requested`, приложение может отложить закрытие
    /// (`CloseDecision::Pending`) — тот же путь, что у Alt+F4.
    pub fn close(&mut self) {
        self.cmds.push(Command::Close);
    }

    /// Подтверждённый выход без вопроса, независимо от трея; поглощает `close`.
    pub fn exit(&mut self) {
        self.cmds.push(Command::Exit);
    }

    /// Задаёт размер окна; `center` — ещё и центрировать на мониторе.
    pub fn resize_to(&mut self, size: egui::Vec2, center: bool) {
        self.cmds.push(Command::ResizeTo { size, center });
    }

    /// Задаёт минимальный размер окна (`None` — без ограничения).
    pub fn set_min_size(&mut self, size: Option<egui::Vec2>) {
        self.cmds.push(Command::SetMinSize(size));
    }

    /// Задаёт цвет очистки фона окна.
    pub fn set_clear_color(&mut self, c: egui::Color32) {
        self.cmds.push(Command::SetClearColor(c));
    }

    /// Задаёт заголовок окна.
    pub fn set_title(&mut self, t: impl Into<String>) {
        self.cmds.push(Command::SetTitle(t.into()));
    }

    /// Забирает накопленные команды в нормализованном виде.
    pub(crate) fn take_commands(&mut self) -> Vec<Command> {
        normalize(std::mem::take(&mut self.cmds))
    }
}

/// Контекст кадра UI: `WindowCtl` плюс операции, нужные только в кадре
/// (перетаскивание, изменение размера).
pub struct Frame {
    pub(crate) ctl: WindowCtl,
}

impl Deref for Frame {
    type Target = WindowCtl;

    fn deref(&self) -> &WindowCtl {
        &self.ctl
    }
}

impl DerefMut for Frame {
    fn deref_mut(&mut self) -> &mut WindowCtl {
        &mut self.ctl
    }
}

impl Frame {
    pub(crate) fn new(state: WindowState) -> Self {
        Self {
            ctl: WindowCtl::new(state),
        }
    }

    /// Кадр вне цикла хоста — для тестов и офскрин-снимков `HostApp::ui`
    /// на голом `egui::Context`: `chrome::title_bar` / `resize_zones`
    /// рисуются по `focused`/`maximized`, команды копятся как обычно и
    /// читаются через [`Self::commands`]. Присутствие — `Focused`, GPU и
    /// статистика — по умолчанию; окна нет, выполнять команды некому.
    #[must_use]
    pub fn detached(focused: bool, maximized: bool) -> Self {
        Self::new(WindowState {
            focused,
            maximized,
            ..WindowState::default()
        })
    }

    /// Команды кадра в том виде, в каком их получит хост (нормализованы:
    /// последняя каждого вида, `exit` поглощает `close`). Очередь не
    /// забирается: в кадре хоста команды по-прежнему выполнятся.
    #[must_use]
    pub fn commands(&self) -> Vec<Command> {
        normalize(self.ctl.cmds.clone())
    }

    /// Начинает перетаскивание окна (вызывать при нажатии на заголовок).
    pub fn begin_drag(&mut self) {
        self.ctl.cmds.push(Command::BeginDrag);
    }

    /// Начинает изменение размера окна за указанный край или угол.
    pub fn begin_resize(&mut self, dir: ResizeDir) {
        self.ctl.cmds.push(Command::BeginResize(dir));
    }

    /// Переключает развёрнутое состояние окна.
    pub fn toggle_maximize(&mut self) {
        self.ctl.cmds.push(Command::ToggleMaximize);
    }
}

/// Сливает команды нескольких проходов: остаётся последняя команда каждого
/// вида, порядок — по последним вхождениям; `Exit` поглощает `Close` и
/// ставится последним.
pub(crate) fn normalize(cmds: Vec<Command>) -> Vec<Command> {
    let has_exit = cmds.contains(&Command::Exit);
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for c in cmds.into_iter().rev() {
        if has_exit && matches!(c, Command::Close | Command::Exit) {
            continue;
        }
        let k = discriminant(&c);
        if !seen.contains(&k) {
            seen.push(k);
            out.push(c);
        }
    }
    out.reverse();
    if has_exit {
        out.push(Command::Exit);
    }
    out
}

/// Переводит `ViewportCommand` egui в команду окна; неподдерживаемые — `None`.
pub(crate) fn map_viewport_command(cmd: &egui::ViewportCommand) -> Option<Command> {
    use egui::ViewportCommand as V;
    Some(match cmd {
        V::Close => Command::Close,
        V::StartDrag => Command::BeginDrag,
        V::Visible(true) => Command::Show,
        V::Visible(false) => Command::HideToTray,
        V::Minimized(true) => Command::Minimize,
        V::Minimized(false) => Command::Restore,
        V::Maximized(v) => Command::SetMaximized(*v),
        V::Focus => Command::Focus,
        V::RequestPaste => Command::RequestPaste,
        V::Title(t) => Command::SetTitle(t.clone()),
        V::RequestUserAttention(egui::UserAttentionType::Reset) => return None,
        V::RequestUserAttention(_) => Command::RequestAttention,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{UserAttentionType, ViewportCommand, vec2};

    #[test]
    fn last_command_of_each_kind_wins_in_order() {
        let out = normalize(vec![
            Command::ResizeTo {
                size: vec2(1.0, 1.0),
                center: false,
            },
            Command::Minimize,
            Command::ResizeTo {
                size: vec2(2.0, 2.0),
                center: true,
            },
        ]);
        assert_eq!(
            out,
            vec![
                Command::Minimize,
                Command::ResizeTo {
                    size: vec2(2.0, 2.0),
                    center: true
                }
            ]
        );
    }

    #[test]
    fn normalize_exact_cases() {
        assert_eq!(normalize(vec![]), vec![]);
        assert_eq!(
            normalize(vec![Command::Close, Command::Exit]),
            vec![Command::Exit]
        );
        assert_eq!(
            normalize(vec![Command::Exit, Command::Exit]),
            vec![Command::Exit]
        );
        let r = Command::ResizeTo {
            size: vec2(1.0, 1.0),
            center: false,
        };
        assert_eq!(
            normalize(vec![
                Command::Minimize,
                r.clone(),
                Command::Restore,
                Command::Minimize
            ]),
            vec![r, Command::Restore, Command::Minimize]
        );
    }

    #[test]
    fn two_toggles_collapse_to_one() {
        let out = normalize(vec![Command::ToggleMaximize, Command::ToggleMaximize]);
        assert_eq!(out, vec![Command::ToggleMaximize]);
    }

    #[test]
    fn exit_is_sticky_and_last() {
        let out = normalize(vec![Command::Exit, Command::Minimize, Command::Close]);
        assert_eq!(out.last(), Some(&Command::Exit));
        assert!(!out.contains(&Command::Close), "Exit поглощает Close");
        assert_eq!(out, vec![Command::Minimize, Command::Exit]);
    }

    #[test]
    fn frame_collects_across_passes() {
        let mut f = Frame::new(WindowState::default());
        f.begin_drag(); // проход 1
        f.exit(); // проход 1
        f.begin_drag(); // проход 2 (request_discard)
        let cmds = f.take_commands();
        assert_eq!(cmds, vec![Command::BeginDrag, Command::Exit]);
    }

    #[test]
    fn viewport_commands_map_to_window_commands() {
        assert_eq!(
            map_viewport_command(&ViewportCommand::RequestPaste),
            Some(Command::RequestPaste)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Close),
            Some(Command::Close)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::StartDrag),
            Some(Command::BeginDrag)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Visible(true)),
            Some(Command::Show)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Visible(false)),
            Some(Command::HideToTray)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Minimized(true)),
            Some(Command::Minimize)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Minimized(false)),
            Some(Command::Restore)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Maximized(true)),
            Some(Command::SetMaximized(true))
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Maximized(false)),
            Some(Command::SetMaximized(false))
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Focus),
            Some(Command::Focus)
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Title("a".into())),
            Some(Command::SetTitle("a".into()))
        );
        assert_eq!(
            map_viewport_command(&ViewportCommand::Fullscreen(true)),
            None
        );
    }

    #[test]
    fn user_attention_maps_except_reset() {
        for t in [
            UserAttentionType::Critical,
            UserAttentionType::Informational,
        ] {
            assert_eq!(
                map_viewport_command(&ViewportCommand::RequestUserAttention(t)),
                Some(Command::RequestAttention)
            );
        }
        assert_eq!(
            map_viewport_command(&ViewportCommand::RequestUserAttention(
                UserAttentionType::Reset
            )),
            None
        );
    }
}
