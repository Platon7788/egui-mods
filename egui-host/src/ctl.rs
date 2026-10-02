//! Команды окна: `WindowCtl` (для пользовательского кода) и `Frame`
//! (контекст кадра UI). Модуль чистый — без winit.

use std::mem::discriminant;
use std::ops::{Deref, DerefMut};

use crate::{GpuInfo, HostStats, Presence};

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

/// Команда окну, накопленная за кадр.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    Show,
    Restore,
    Focus,
    Minimize,
    HideToTray,
    SetMaximized(bool),
    ToggleMaximize,
    RequestAttention,
    SetTrayLabels { restore: String, quit: String },
    Close,
    Exit,
    ResizeTo { size: egui::Vec2, center: bool },
    SetMinSize(Option<egui::Vec2>),
    SetClearColor(egui::Color32),
    SetTitle(String),
    BeginDrag,
    BeginResize(ResizeDir),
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
    #[cfg_attr(not(test), expect(dead_code, reason = "создаётся Driver в задаче 5"))]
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
    #[cfg_attr(not(test), expect(dead_code, reason = "вызывается Driver в задаче 5"))]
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
    #[cfg_attr(not(test), expect(dead_code, reason = "создаётся Driver в задаче 5"))]
    pub(crate) fn new(state: WindowState) -> Self {
        Self {
            ctl: WindowCtl::new(state),
        }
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "вызывается через take_commands")
)]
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
#[cfg_attr(not(test), expect(dead_code, reason = "вызывается Driver в задаче 5"))]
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
