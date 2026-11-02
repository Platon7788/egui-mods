//! Записи анимаций egui (A3): переходы панели — раскрытие, страница, чипы,
//! комета, лупа и параллакс, «подпрыгивание» бейджа, перелёт HUD — живут в
//! памяти экземпляра (её собирает реестр, `memory_ttl`/`forget`), а не в
//! `AnimationManager` контекста: его записи по `Id` egui не освобождает, и
//! поток новых `Id` панелей копил бы их без предела.
//!
//! Измерение через контекст: `animate_value_with_time(id, s, 1)` возвращает
//! `s` ровно тогда, когда записи по `id` не было; `animate_bool_with_time(id,
//! false, 1)` — `0`, если записи не было (запись со значением 1 дала бы
//! почти 1). Панели доведены до состояний, где у старых записей значения
//! были бы отличимы (раскрыты, комета видна, лупа наведена).

use std::cell::RefCell;

use egui::{Context, Id, Pos2, Rect, Ui, Vec2, Visuals};
use egui_radial::{
    Badge, Child, HexField, Node, Orbit, Radial, RadialId, RadialState, RadialStyle, Selection,
    Size,
};
use egui_test_rig::Rig;

const N: usize = 24;
const SENTINEL: f32 = -77_777.0;

fn radial(badge: u32) -> Radial<'static, u32> {
    let mut r = Radial::new();
    for i in 0..10usize {
        let mut n = Node::new(format!("N{i}"), i as u32)
            .id(("n", i))
            .child(Child::new("a", 1).id(("a", i)));
        if i == 1 {
            n = n.badge(Badge::Count(badge));
        }
        r.push(n);
    }
    r
}

/// Записей по старым `Id` (`instance.with(соль)`): значения и флаги.
fn records(ctx: &Context, instance: Id) -> usize {
    let value = |salt: &str| {
        let v = ctx.animate_value_with_time(instance.with(salt), SENTINEL, 1.0);
        usize::from(v != SENTINEL)
    };
    let flag = |id: Id| usize::from(ctx.animate_bool_with_time(id, false, 1.0) > 0.0);
    value("egui-radial.page")
        + value("egui-radial.chips")
        + value("egui-radial.chips.close")
        + value("egui-radial.comet")
        + flag(instance.with("egui-radial.expand"))
        + flag(instance.with("egui-radial.comet").with("vis"))
        + flag(instance.with("egui-radial.lens"))
        + flag(instance.with("egui-radial.parallax"))
        + flag(instance.with("egui-radial.hud").with("glide"))
}

/// Число записей animate-данных egui по `Id` панелей не растёт с числом
/// разных `Id`: `N` экземпляров каждого вида — ноль записей.
#[test]
fn panels_leave_no_egui_animation_records() {
    let rig = Rig::new([800.0, 600.0]).dt(1.0 / 60.0).warmed_up();
    let states: Vec<RefCell<RadialState>> = (0..3 * N).map(|_| RefCell::default()).collect();
    let mut instances = vec![Id::NULL; 3 * N];
    let style = RadialStyle::from_visuals(&Visuals::dark());
    let square = Rect::from_center_size(Pos2::new(400.0, 300.0), Vec2::splat(480.0));
    for st in &states {
        let mut st = st.borrow_mut();
        st.select(RadialId::new(("n", 0usize)));
        st.set_open(Some(RadialId::new(("n", 2usize))));
    }
    let mut draw = |frame: usize, ui: &mut Ui| {
        let ctx = ui.ctx().clone();
        let badge = if frame > 20 { 7 } else { 1 };
        for i in 0..N {
            let r = radial(badge);
            let out = Orbit::new(("orbit", i))
                .style(style.clone())
                .size(Size::Fixed(480.0))
                .capacity(4)
                .selection(Selection::Persistent)
                .show_in(ui, square, &r, &mut states[i].borrow_mut());
            instances[i] = out.instance;
            let out = HexField::new(("field", i))
                .style(style.clone())
                .size(Size::Fixed(480.0))
                .show_in(ui, square, &r, &mut states[N + i].borrow_mut());
            instances[N + i] = out.instance;
            let out = Orbit::new(("hud", i))
                .style(style.clone())
                .size(Size::Fixed(300.0))
                .show_hud(
                    &ctx,
                    Id::unique(("w3-hud", i)),
                    &r,
                    &mut states[2 * N + i].borrow_mut(),
                );
            instances[2 * N + i] = out.instance;
        }
    };
    for frame in 0..60 {
        if frame == 10 {
            for st in &states {
                let mut st = st.borrow_mut();
                st.set_page(1);
                st.collapsed = false;
            }
        }
        if frame == 15 {
            for st in &states[2 * N..] {
                st.borrow_mut().collapsed = true;
            }
        }
        // Указатель над полем — лупа и параллакс.
        let ev = vec![egui::Event::PointerMoved(Pos2::new(430.0, 280.0))];
        let _ = rig.frame(ev, |ui| draw(frame, ui));
    }
    let total: usize = instances.iter().map(|&id| records(rig.ctx(), id)).sum();
    assert_eq!(
        total,
        0,
        "записей animate_* по Id панелей: {total} на {} экземпляров",
        3 * N
    );
}

/// Страж исходников: в крейте нет вызовов `animate_bool*` / `animate_value*`
/// контекста (комментарии не в счёт).
#[test]
fn sources_do_not_call_egui_animate() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("src") {
            let p = e.expect("запись").path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.len() > 20);
    let mut hits = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).expect("чтение");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if code.contains(".animate_bool") || code.contains(".animate_value") {
                hits.push(format!("{}:{}", f.display(), n + 1));
            }
        }
    }
    assert!(hits.is_empty(), "вызовы animate_* egui: {hits:#?}");
}
