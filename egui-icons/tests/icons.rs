use egui::{Color32, FontDefinitions, FontFamily, FontId};
use egui_icons::icons::{ICON_ADD, ICON_CLOSE, ICON_DELETE, ICON_SAVE, ICON_UNDO};
use egui_icons::{Icon, IconRole, IconTheme};
use egui_test_rig::Rig;

fn has(ctx: &egui::Context, family: FontFamily, icon: Icon) -> bool {
    let font = FontId::new(18.0, family);
    let c = icon.codepoint.chars().next().unwrap();
    let mut found = false;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        found = ui.fonts_mut(|f| f.has_glyph(&font, c));
    });
    // Без рендерера: атлас глифов некому применить.
    out.textures_delta.clear();
    found
}

#[test]
fn constants_follow_the_codepoint_table() {
    let table = include_str!("../assets/MaterialSymbolsRounded.codepoints");
    let code = |name: &str| {
        table
            .lines()
            .find_map(|l| {
                let mut p = l.split_whitespace();
                (p.next() == Some(name)).then(|| p.next()).flatten()
            })
            .and_then(|hex| char::from_u32(u32::from_str_radix(hex, 16).ok()?))
            .unwrap()
    };
    for (icon, name) in [
        (ICON_ADD, "add"),
        (ICON_DELETE, "delete"),
        (ICON_CLOSE, "close"),
    ] {
        let chars: Vec<char> = icon.codepoint.chars().collect();
        assert_eq!(chars, [code(name)], "{name}");
    }
    let names: std::collections::HashSet<_> = table
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    assert!(names.len() > 3000, "{}", names.len());
}

#[test]
fn installed_font_draws_icons_in_every_text_family() {
    let ctx = egui::Context::default();
    assert!(
        !has(&ctx, Icon::family(), ICON_ADD),
        "до install значков нет"
    );
    egui_icons::install(&ctx);
    egui_icons::install(&ctx); // повтор — без второго провайдера
    for family in [
        Icon::family(),
        FontFamily::Proportional,
        FontFamily::Monospace,
    ] {
        for icon in [ICON_ADD, ICON_DELETE, ICON_SAVE, ICON_UNDO] {
            assert!(has(&ctx, family.clone(), icon), "{family:?} {icon:?}");
        }
    }
}

#[test]
fn icons_survive_a_full_set_fonts() {
    let ctx = egui::Context::default();
    egui_icons::install(&ctx);
    assert!(has(&ctx, Icon::family(), ICON_ADD));
    // Приложение ставит свои шрифты после значков — порядок неважен.
    ctx.set_fonts(FontDefinitions::default());
    assert!(has(&ctx, Icon::family(), ICON_ADD));
    assert!(has(&ctx, FontFamily::Proportional, ICON_ADD));
}

#[test]
fn icons_stay_behind_configured_text_fonts() {
    let ctx = egui::Context::default();
    egui_icons::install(&ctx);
    // Латиница берётся из настроенного шрифта, а не из шрифта значков.
    let mut width = (0.0, 0.0);
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let p = ui.painter();
        width.0 = p
            .layout_no_wrap("Ag".into(), FontId::proportional(18.0), Color32::WHITE)
            .size()
            .x;
        width.1 = p
            .layout_no_wrap(
                "Ag".into(),
                FontId::new(18.0, Icon::family()),
                Color32::WHITE,
            )
            .size()
            .x;
    });
    out.textures_delta.clear();
    assert!(width.0 > 0.0 && width.0 != width.1, "{width:?}");
}

#[test]
fn roles_follow_the_icon_and_neutral_icons_have_none() {
    assert_eq!(ICON_ADD.role(), Some(IconRole::Create));
    assert_eq!(ICON_SAVE.role(), Some(IconRole::Edit));
    assert_eq!(ICON_UNDO.role(), Some(IconRole::Revert));
    assert_eq!(ICON_DELETE.role(), Some(IconRole::Danger));
    assert_eq!(ICON_CLOSE.role(), None);
}

#[test]
fn colors_come_from_the_theme_in_the_context() {
    let rig = Rig::new([200.0, 100.0]).warmed_up();
    let ctx = rig.ctx();
    egui_icons::install(ctx);
    assert_eq!(ICON_DELETE.color(ctx), None, "без темы — цвет текста");
    let theme = IconTheme {
        create: Color32::GREEN,
        edit: Color32::BLUE,
        revert: Color32::YELLOW,
        danger: Color32::RED,
    };
    theme.install(ctx);
    assert_eq!(IconTheme::get(ctx), Some(theme));
    assert_eq!(ICON_DELETE.color(ctx), Some(Color32::RED));
    assert_eq!(ICON_CLOSE.color(ctx), None);
    // Кнопка рисует значок цветом роли.
    let out = rig.frame(vec![], |ui| {
        let _ = egui_icons::icon_button(ui, ICON_DELETE);
    });
    let red = out.flat_clipped().iter().any(|(_, shape)| match shape {
        egui::Shape::Text(t) => t
            .galley
            .job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::RED),
        _ => false,
    });
    assert!(red, "значок удаления — цветом danger");
}

#[test]
fn theme_from_visuals_uses_their_semantic_colors() {
    let v = egui::Visuals::dark();
    let t = IconTheme::from_visuals(&v);
    assert_eq!(t.danger, v.error_fg_color);
    assert_eq!(t.revert, v.warn_fg_color);
    assert_eq!(t.edit, v.hyperlink_color);
    assert_ne!(
        t.create,
        IconTheme::from_visuals(&egui::Visuals::light()).create
    );
}
