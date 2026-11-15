//! Хвост кадра egui в учёте памяти: тесселяция и отрисовка панели.
//!
//! Кадр [`crate::prof_workspace`] идёт под `prof_core::mem::quiet()`, но это
//! только тело панели. Фигуры кадра тесселирует бэкенд (eframe) уже
//! **после** прохода egui — `Context::tessellate` после `run_ui`, затем
//! отрисовка; эти выделения (`epaint::tessellator`, меши, буферы) — работа
//! интерфейса, и без учёта их записал бы в память программы (на панели с
//! десятками тысяч фигур — десятки МиБ за минуту).
//!
//! Плагин egui [`FrameTailPlugin`] (регистрируется сам первым кадром
//! панели) ставит гард на этот хвост:
//! - `output_hook` — конец прохода, до тесселяции: если в этом проходе
//!   вьюпорта рисовалась панель, открывается гард;
//! - `input_hook` следующего прохода (любого вьюпорта этого потока) —
//!   гарды закрываются: код приложения следующего кадра пишется как
//!   обычно.
//!
//! Какой гард — решает [`crate::ProfConfig::own_viewport`]:
//! - панель — единственное содержимое своего вьюпорта (окно профайлера,
//!   вьюер) — `quiet`: хвост кадра целиком работа профайлера, не пишется;
//! - панель встроена в интерфейс приложения — в той же сетке тесселируется
//!   и UI приложения, молча прятать его нечестно: хвост кадра пишется в
//!   отдельный пул [`EGUI_FRAME_POOL`] (`egui-frame`) — виден и
//!   отфильтровывается в «Памяти» (фильтр пулов).
//!
//! Вложенные проходы (immediate-вьюпорт) идут стеком: гард ребёнка
//! открывается в его `output_hook`, а вернуться в код родителя egui не
//! сообщает — поэтому хвост immediate-вьюпорта закрывается, только если
//! вьюпорт показан через [`show_viewport_immediate`] (закрывает свои гарды
//! при возврате); прямой `Context::show_viewport_immediate` хвост ребёнка
//! не прячет (иначе молча спрятался бы и код родителя после вызова).
//!
//! Граница честности: между концом прохода и началом следующего eframe
//! делает ещё свою работу (события окна, `swap_buffers`) — она попадает в
//! тот же гард (это тоже кадр UI). Свёрнутое окно eframe обновляет без
//! прохода (`App::logic` без `input_hook`): приложение, которое в `logic`
//! делает свою работу, зовёт в его начале [`close_frame_tail`].

use std::cell::RefCell;

use egui::{Context, FullOutput, RawInput, ViewportId};
use prof_core::mem::{Pool, PoolScope, Quiet};

/// Пул учёта памяти хвоста кадра встроенной панели (`egui-frame`).
pub static EGUI_FRAME_POOL: Pool = Pool::new("egui-frame", file!(), line!());

/// Гард хвоста кадра.
enum Guard {
    Quiet(#[allow(dead_code, reason = "held only for its Drop")] Quiet),
    Pool(#[allow(dead_code, reason = "held only for its Drop")] PoolScope),
}

/// Состояние потока UI.
#[derive(Default)]
struct Tail {
    /// Идущие проходы (вложенные — immediate-вьюпорты).
    passes: Vec<(Context, ViewportId)>,
    /// Панель рисовалась в проходе вьюпорта: (контекст, вьюпорт, своё окно).
    marks: Vec<(Context, ViewportId, bool)>,
    /// Открытые гарды (закрываются в обратном порядке).
    guards: Vec<Guard>,
    /// Вложенных [`show_viewport_immediate`], которые закроют хвост ребёнка.
    closers: usize,
}

impl Tail {
    fn close_to(&mut self, depth: usize) {
        while self.guards.len() > depth {
            // Гард пула восстанавливает прежний пул — строго LIFO.
            drop(self.guards.pop());
        }
    }
}

thread_local! {
    static TAIL: RefCell<Tail> = RefCell::new(Tail::default());
}

/// Плагин egui: гард учёта памяти на хвост кадра (см. модуль).
/// Регистрируется сам первым кадром [`crate::prof_workspace`]; вручную —
/// `ctx.add_plugin(FrameTailPlugin)` (повтор ничего не делает).
#[derive(Debug, Default)]
pub struct FrameTailPlugin;

impl egui::Plugin for FrameTailPlugin {
    fn debug_name(&self) -> &'static str {
        "egui-prof::FrameTailPlugin"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let _ = TAIL.try_with(|t| {
            let mut t = t.borrow_mut();
            // Хвост прошлого кадра кончился: начинается проход.
            t.close_to(0);
            t.passes.push((ctx.clone(), input.viewport_id));
        });
    }

    fn output_hook(&mut self, ctx: &Context, _output: &mut FullOutput) {
        let _ = TAIL.try_with(|t| {
            let mut t = t.borrow_mut();
            // Вьюпорт закончившегося прохода: стек проходов, иначе (первый
            // кадр после регистрации — `input_hook` ещё не звался) — метка.
            let vp = match t.passes.iter().rposition(|(c, _)| c == ctx) {
                Some(i) => Some(t.passes.remove(i).1),
                None => t.marks.iter().rev().find(|m| m.0 == *ctx).map(|m| m.1),
            };
            let Some(vp) = vp else { return };
            let nested = t.passes.iter().any(|(c, _)| c == ctx);
            // Метки этого прохода: встроенная панель хоть одна — пул.
            let mut own = None;
            t.marks.retain(|(c, v, o)| {
                if c == ctx && *v == vp {
                    own = Some(own.unwrap_or(true) && *o);
                    false
                } else {
                    true
                }
            });
            let Some(own) = own else { return };
            if nested && t.closers == 0 {
                // Immediate-вьюпорт без закрывающей обёртки: гард
                // спрятал бы и код родителя (см. модуль).
                return;
            }
            let g = if own {
                Guard::Quiet(prof_core::mem::quiet())
            } else {
                Guard::Pool(EGUI_FRAME_POOL.scope())
            };
            t.guards.push(g);
        });
    }
}

/// Кадр панели во вьюпорте `ctx`: зарегистрировать плагин (один раз) и
/// пометить проход (`own_viewport` — панель одна в своём вьюпорте).
pub(crate) fn mark(ctx: &Context, own_viewport: bool) {
    if ctx.plugin_opt::<FrameTailPlugin>().is_none() {
        ctx.add_plugin(FrameTailPlugin);
    }
    let vp = ctx.viewport_id();
    let _ = TAIL.try_with(|t| {
        let mut t = t.borrow_mut();
        // Проход без `input_hook` (плагин только что зарегистрирован,
        // другой контекст этого потока): раз идёт проход, прежний хвост
        // кадра уже кончился.
        if !t.passes.iter().any(|(c, _)| c == ctx) {
            t.close_to(0);
        }
        // Несколько панелей в проходе — одна метка на вьюпорт.
        match t.marks.iter_mut().find(|m| m.0 == *ctx && m.1 == vp) {
            Some(m) => m.2 &= own_viewport,
            None => t.marks.push((ctx.clone(), vp, own_viewport)),
        }
    });
}

/// Закрыть хвост кадра сейчас (гарды потока). Для кода приложения, который
/// eframe зовёт без прохода egui: `App::logic` свёрнутого окна (см.
/// модуль). Лишний вызов ничего не делает.
pub fn close_frame_tail() {
    let _ = TAIL.try_with(|t| t.borrow_mut().close_to(0));
}

/// `Context::show_viewport_immediate`, после которого хвост кадра
/// immediate-вьюпорта (тесселяция и отрисовка его панели внутри прохода
/// родителя) закрыт: код родителя после вызова пишется как обычно. Для
/// окна профайлера в immediate-вьюпорте.
pub fn show_viewport_immediate<T>(
    ctx: &Context,
    id: ViewportId,
    builder: egui::ViewportBuilder,
    ui_cb: impl FnMut(&mut egui::Ui, egui::ViewportClass) -> T,
) -> T {
    let depth = TAIL
        .try_with(|t| {
            let mut t = t.borrow_mut();
            t.closers += 1;
            t.guards.len()
        })
        .unwrap_or(0);
    let out = ctx.show_viewport_immediate(id, builder, ui_cb);
    let _ = TAIL.try_with(|t| {
        let mut t = t.borrow_mut();
        t.closers = t.closers.saturating_sub(1);
        t.close_to(depth);
    });
    out
}

/// Открыто гардов хвоста на этом потоке (тесты).
#[doc(hidden)]
#[must_use]
pub fn open_frame_tail_guards() -> usize {
    TAIL.try_with(|t| t.borrow().guards.len()).unwrap_or(0)
}
