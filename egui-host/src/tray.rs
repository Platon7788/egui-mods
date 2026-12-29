//! Трей на обработчиках событий (`tray-icon`/`muda`): без опроса и таймеров.
//! Хост спит, пока пользователь не тронет значок.
//!
//! Замечание: сама `tray-icon` на время наведения на значок запускает
//! внутренний `SetTimer` (15 мс). Это внутреннее дело библиотеки: наш
//! обработчик такие события (`Enter`/`Move`/`Leave`) отфильтровывает, кадры
//! они не планируют и хост не будят.
//!
//! Регистрация значка: `TrayIcon::new` не сообщает о том, что оболочка не
//! приняла значок (ждёт `TaskbarCreated`), поэтому её проверяет проба
//! `NIM_MODIFY` (`set_tooltip`). `OnHide` при неудаче значок отбрасывает,
//! `Always` оставляет — он появится, когда стартует оболочка. Поведение с
//! реальной оболочкой модульными тестами не проверяется.

use std::sync::{Arc, Mutex, Once};

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::config::{Icon, TrayConfig, TrayMode};

const RESTORE_ID: &str = "egui-host-restore";
const QUIT_ID: &str = "egui-host-quit";

/// Что пользователь попросил у трея.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayEvent {
    Restore,
    Quit,
    /// Сейчас откроется меню значка (модальный цикл Windows).
    MenuOpening,
}

/// Приёмник событий трея; вызывается из потока обработчика `tray-icon`.
pub(crate) type TraySink = Arc<dyn Fn(TrayEvent) + Send + Sync>;

static SLOT: Mutex<Option<TraySink>> = Mutex::new(None);
static INSTALL: Once = Once::new();

/// Заменяет приёмник в глобальном слоте.
fn set_sink(sink: TraySink) {
    let mut guard = SLOT.lock().unwrap_or_else(|p| p.into_inner());
    let old = guard.replace(sink);
    // Старый приёмник уничтожается уже без замка: его Drop может быть любым.
    drop(guard);
    drop(old);
}

/// Передаёт событие приёмнику. Замок отпускается до вызова: приёмник
/// произвольный и не должен держать слот.
fn forward(ev: TrayEvent) {
    let sink = SLOT.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(sink) = sink {
        sink(ev);
    }
}

/// Ставит обработчики событий `tray-icon` и `muda`.
///
/// Обработчики глобальны для процесса и устанавливаются один раз (`Once`
/// здесь; в `tray-icon` — `OnceCell`, в `muda` 0.22 — заменяемый `Mutex`);
/// повторный вызов лишь ЗАМЕНЯЕТ приёмник. Поэтому в процессе
/// существует ровно один `Host`. Обработчики дешёвые и не блокируют: лишние
/// события (наведение, правая кнопка, двойной клик) отсеиваются внутри, хост
/// не будится.
///
/// Владение глобальными обработчиками: `egui-host` владеет общепроцессными
/// обработчиками `TrayIconEvent` и `MenuEvent`. Приложение не должно ставить
/// свои обработчики (в `muda` 0.22 чужой `MenuEvent::set_event_handler`
/// молча заменит обработчик хоста) и пользоваться `receiver()`,
/// а также создавать собственные значки трея и меню `muda` до `Host::new`:
/// чужое событие до установки фиксирует обработчик как `None`. События меню
/// с чужими id отбрасываются.
pub(crate) fn install_handlers(sink: TraySink) {
    set_sink(sink);
    INSTALL.call_once(|| {
        TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
            if let Some(ev) = filter_icon_event(&e) {
                forward(ev);
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(|e: MenuEvent| {
            if let Some(ev) = menu_event_action(&e.id) {
                forward(ev);
            }
        })));
    });
}

/// Восстановление — только отпускание ЛЕВОЙ кнопки. `DoubleClick`
/// игнорируется: `Up` второго нажатия уже восстановил окно. Наведение и
/// движение — без пробуждения.
pub(crate) fn filter_icon_event(e: &TrayIconEvent) -> Option<TrayEvent> {
    match e {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } => Some(TrayEvent::Restore),
        // tray-icon зовёт обработчик и сразу открывает меню.
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            ..
        } => Some(TrayEvent::MenuOpening),
        _ => None,
    }
}

/// Соответствие id пункта меню событию.
pub(crate) fn menu_event_action(id: &MenuId) -> Option<TrayEvent> {
    match id.0.as_str() {
        RESTORE_ID => Some(TrayEvent::Restore),
        QUIT_ID => Some(TrayEvent::Quit),
        _ => None,
    }
}

/// Значок трея. `!Send` (`tray_icon::TrayIcon` привязан к потоку): живёт
/// только в главном потоке, где создан.
pub(crate) struct Tray {
    cfg: TrayConfig,
    icon: Option<Icon>,
    live: Option<Live>,
}

struct Live {
    tray: TrayIcon,
    tooltip: String,
    restore: MenuItem,
    quit: MenuItem,
}

impl Live {
    /// Проба регистрации: `set_tooltip` делает `NIM_MODIFY` и возвращает `Err`,
    /// если оболочка значок не знает (tray-icon platform_impl/windows/mod.rs:
    /// 247-249). Позицию на экране (`rect()`) не проверяем: в Windows 11 новые
    /// значки уходят в скрытое переполнение, где `GetRect` может не работать.
    fn registered(&self) -> bool {
        self.tray.set_tooltip(Some(&self.tooltip)).is_ok()
    }
}

impl Tray {
    /// `Always` — значок строится сразу; `OnHide` — при `on_hide`.
    /// Без отдельной иконки и иконки окна трей не строится (предупреждение).
    pub fn new(cfg: TrayConfig, icon: Option<&Icon>) -> Self {
        let icon = cfg.icon.as_ref().or(icon).cloned();
        let mut t = Self {
            cfg,
            icon,
            live: None,
        };
        if t.cfg.mode == TrayMode::Always {
            t.build();
        }
        t
    }

    /// OnHide: создать значок. Если оболочки нет (киоск, ранний старт), проба
    /// регистрации не проходит, значок отбрасывается и `is_shown()` остаётся
    /// `false` — вызывающий обязан проверить его и свернуть окно обычным
    /// способом, а не прятать в трей.
    pub fn on_hide(&mut self) {
        if self.cfg.mode == TrayMode::OnHide {
            self.build();
        }
    }

    /// OnHide: удалить значок.
    pub fn on_show(&mut self) {
        if self.cfg.mode == TrayMode::OnHide {
            self.live = None;
        }
    }

    /// Новая иконка: живому значку применяется сразу, отсутствующему — при сборке.
    pub fn set_icon(&mut self, icon: Icon) {
        if let Some(l) = &self.live {
            match tray_icon::Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height) {
                Ok(native) => {
                    if let Err(e) = l.tray.set_icon(Some(native)) {
                        tracing::warn!("иконка трея не обновлена: {e}");
                    }
                }
                Err(e) => tracing::warn!("иконка трея не обновлена: {e}"),
            }
        }
        self.icon = Some(icon);
        if self.cfg.mode == TrayMode::Always && self.live.is_none() {
            self.build();
        }
    }

    /// Новые подписи меню; живому значку применяются сразу.
    pub fn set_labels(&mut self, restore: String, quit: String) {
        self.cfg.restore_label = restore;
        self.cfg.quit_label = quit;
        if let Some(l) = &self.live {
            l.restore.set_text(&self.cfg.restore_label);
            l.quit.set_text(&self.cfg.quit_label);
        }
    }

    /// Принимать ли события трея: пока объект значка существует (в обоих
    /// режимах). События приходят только от зарегистрированного значка, так
    /// что дополнительная проба не нужна. Дёшево, можно звать на каждом событии.
    pub fn accepts_events(&self) -> bool {
        self.live.is_some()
    }

    /// Значок создан И зарегистрирован оболочкой: проба `NIM_MODIFY`
    /// (round-trip в оболочку), поэтому звать только в момент решения о
    /// сворачивании в трей, не на каждом кадре. `false` — хост сворачивает
    /// окно обычным способом.
    pub fn is_shown(&self) -> bool {
        self.live.as_ref().is_some_and(Live::registered)
    }

    /// Сбой (киоск/RDP, нет иконки) — `warn!`. Нет зарегистрированного значка:
    /// `OnHide` — значок отбрасывается (показывать его негде), `Always` —
    /// значок остаётся: `tray-icon` держит скрытое окно и сама перерегистрирует
    /// значок по `TaskbarCreated`, когда оболочка появится (ранний старт).
    fn build(&mut self) {
        if self.live.is_some() {
            return;
        }
        let Some(icon) = &self.icon else {
            tracing::warn!("трей не создан: нет иконки трея или окна");
            return;
        };
        match build_live(&self.cfg, icon) {
            Ok(l) => {
                if !l.registered() {
                    if self.cfg.mode == TrayMode::OnHide {
                        tracing::warn!("трей не создан: оболочка не зарегистрировала значок");
                        return;
                    }
                    tracing::warn!(
                        "оболочка ещё не зарегистрировала значок трея; \
                         он появится при её запуске (TaskbarCreated)"
                    );
                }
                self.live = Some(l);
            }
            Err(e) => tracing::warn!("трей не создан: {e}"),
        }
    }
}

fn build_live(cfg: &TrayConfig, icon: &Icon) -> Result<Live, String> {
    let ti = tray_icon::Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height)
        .map_err(|e| e.to_string())?;
    let restore = MenuItem::with_id(RESTORE_ID, &cfg.restore_label, true, None);
    let quit = MenuItem::with_id(QUIT_ID, &cfg.quit_label, true, None);
    let menu = Menu::new();
    menu.append(&restore).map_err(|e| e.to_string())?;
    menu.append(&quit).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_tooltip(&cfg.tooltip)
        .with_icon(ti)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;
    // `TrayIcon::new` игнорирует неудачную регистрацию и ждёт `TaskbarCreated`
    // (tray-icon platform_impl/windows/mod.rs:159-162), поэтому `Ok` ещё не
    // значит, что значок есть. Регистрацию проверяет `Live::registered`;
    // решает, что делать при неудаче, вызывающий (`Tray::build`).
    Ok(Live {
        tray,
        tooltip: cfg.tooltip.clone(),
        restore,
        quit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tray_icon::{Rect, TrayIconId};

    fn click(button: MouseButton, state: MouseButtonState) -> TrayIconEvent {
        TrayIconEvent::Click {
            id: TrayIconId::new("t"),
            position: Default::default(),
            rect: Rect::default(),
            button,
            button_state: state,
            activation_token: None,
        }
    }

    #[test]
    fn left_up_restores_everything_else_ignored() {
        assert_eq!(
            filter_icon_event(&click(MouseButton::Left, MouseButtonState::Up)),
            Some(TrayEvent::Restore)
        );
        assert_eq!(
            filter_icon_event(&click(MouseButton::Left, MouseButtonState::Down)),
            None
        );
        assert_eq!(
            filter_icon_event(&click(MouseButton::Right, MouseButtonState::Up)),
            Some(TrayEvent::MenuOpening),
            "меню откроется сразу после события"
        );
        assert_eq!(
            filter_icon_event(&click(MouseButton::Right, MouseButtonState::Down)),
            None
        );
        assert_eq!(
            filter_icon_event(&click(MouseButton::Middle, MouseButtonState::Up)),
            None
        );
    }

    #[test]
    fn hover_and_double_click_ignored() {
        let id = TrayIconId::new("t");
        let (position, rect) = (Default::default(), Rect::default());
        for e in [
            TrayIconEvent::DoubleClick {
                id: id.clone(),
                position,
                rect,
                button: MouseButton::Left,
            },
            TrayIconEvent::Enter {
                id: id.clone(),
                position,
                rect,
            },
            TrayIconEvent::Move {
                id: id.clone(),
                position,
                rect,
            },
            TrayIconEvent::Leave { id, position, rect },
        ] {
            assert_eq!(filter_icon_event(&e), None);
        }
    }

    #[test]
    fn menu_ids_map_to_events() {
        assert_eq!(
            menu_event_action(&MenuId::new("egui-host-restore")),
            Some(TrayEvent::Restore)
        );
        assert_eq!(
            menu_event_action(&MenuId::new("egui-host-quit")),
            Some(TrayEvent::Quit)
        );
        assert_eq!(menu_event_action(&MenuId::new("other")), None);
    }

    #[test]
    fn second_install_replaces_sink() {
        let (a, b) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let sink = |c: &Arc<AtomicUsize>| -> TraySink {
            let c = c.clone();
            Arc::new(move |_| {
                c.fetch_add(1, Ordering::SeqCst);
            })
        };
        install_handlers(sink(&a));
        forward(TrayEvent::Restore);
        install_handlers(sink(&b));
        forward(TrayEvent::Quit);
        forward(TrayEvent::Restore);
        assert_eq!((a.load(Ordering::SeqCst), b.load(Ordering::SeqCst)), (1, 2));
    }

    #[test]
    fn without_icon_tray_is_not_shown() {
        let mut t = Tray::new(TrayConfig::new(TrayMode::OnHide, "x"), None);
        assert!(!t.accepts_events());
        t.on_hide();
        assert!(!t.is_shown());
        t.on_show();
        assert!(!t.accepts_events());
        let always = Tray::new(TrayConfig::new(TrayMode::Always, "x"), None);
        assert!(!always.accepts_events() && !always.is_shown());
    }
    #[test]
    fn tray_icon_override_and_window_fallback() {
        let window = Icon::from_rgba(vec![10, 20, 30, 255], 1, 1).unwrap();
        let custom = Icon::from_rgba(vec![40, 50, 60, 255], 1, 1).unwrap();
        let default = TrayConfig::new(TrayMode::OnHide, "x");
        assert!(default.icon.is_none());
        let fallback = Tray::new(default, Some(&window));
        assert_eq!(fallback.icon.unwrap().rgba, [10, 20, 30, 255]);
        for window in [Some(&window), None] {
            let tray = Tray::new(
                TrayConfig::new(TrayMode::OnHide, "x").icon(custom.clone()),
                window,
            );
            assert_eq!(tray.icon.unwrap().rgba, [40, 50, 60, 255]);
            assert!(tray.live.is_none());
        }
    }

    #[test]
    fn runtime_icon_is_retained_while_on_hide_tray_is_absent() {
        let mut tray = Tray::new(TrayConfig::new(TrayMode::OnHide, "x"), None);
        tray.set_icon(Icon::from_rgba(vec![70, 80, 90, 255], 1, 1).unwrap());
        assert_eq!(tray.icon.as_ref().unwrap().rgba, [70, 80, 90, 255]);
        assert!(!tray.accepts_events());
        tray.on_show();
        assert_eq!(tray.icon.as_ref().unwrap().rgba, [70, 80, 90, 255]);
    }
}
