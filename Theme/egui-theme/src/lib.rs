//! Shared theme tokens and an `egui::Visuals` applicator.
//!
//! Concrete packs (Night Rider, Dark Outlet, Day Rider, …) publish a
//! [`ThemePalette`] constant, optional canvas PNG bytes, and a thin
//! `apply(ctx)` wrapper.

#[cfg(feature = "canvas")]
pub mod canvas;

#[cfg(feature = "canvas")]
pub use canvas::Canvas;

use egui::{Color32, CornerRadius, Stroke, Style, ThemePreference, Visuals};

/// RGBA8 token used by theme packs (same shape as vpn-gui `Tokens`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba8(pub u8, pub u8, pub u8, pub u8);

impl Rgba8 {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b, 255)
    }

    pub const fn alpha(self, a: u8) -> Self {
        Self(self.0, self.1, self.2, a)
    }

    pub fn to_color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.0, self.1, self.2, self.3)
    }
}

/// Semantic palette for an egui app chrome (dark or light).
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    /// Deepest window / panel fill.
    pub ground: Rgba8,
    /// Raised panels, cards, sidebars.
    pub surface: Rgba8,
    /// Recessed fields (edit, combo, list).
    pub well: Rgba8,
    /// Thin borders / hairlines.
    pub hair: Rgba8,
    /// Primary text.
    pub ink: Rgba8,
    /// Secondary text.
    pub ink_dim: Rgba8,
    /// Muted / disabled text.
    pub muted: Rgba8,
    /// Accent (progress, selection, active chrome).
    pub accent: Rgba8,
    /// Primary CTA fill.
    pub cta: Rgba8,
    /// Text on CTA.
    pub cta_ink: Rgba8,
    pub ok: Rgba8,
    pub warn: Rgba8,
    pub danger: Rgba8,
    /// Widget corner radius (egui points).
    pub corner: f32,
    /// When `true`, apply as a dark theme; otherwise light.
    pub is_dark: bool,
}

/// A named theme pack: palette plus its optional tileable backdrop.
///
/// Every pack crate exposes one `pub static PACK: ThemePack`, so hosts can
/// keep `&'static ThemePack` in settings, list packs in a picker and switch at
/// runtime without matching on crate names.
#[derive(Debug, Clone, Copy)]
pub struct ThemePack {
    /// Stable identifier for settings files (`"night-rider"`).
    pub id: &'static str,
    /// Display name for pickers (`"Night Rider"`).
    pub name: &'static str,
    pub palette: ThemePalette,
    /// Tileable backdrop PNG, if the pack ships one.
    pub canvas_png: Option<&'static [u8]>,
}

/// Packs are identified by [`ThemePack::id`]: comparing two packs compares
/// identity, not the (float-carrying) palette.
impl PartialEq for ThemePack {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ThemePack {}

impl std::hash::Hash for ThemePack {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl ThemePack {
    /// Apply this pack's palette to the context.
    pub fn apply(&self, ctx: &egui::Context) {
        apply(ctx, &self.palette);
    }

    /// Build `Visuals` without touching the context.
    #[must_use]
    pub fn visuals(&self) -> Visuals {
        visuals(&self.palette)
    }

    #[must_use]
    pub fn is_dark(&self) -> bool {
        self.palette.is_dark
    }
}

/// Apply palette to the egui context (theme preference + widget visuals).
pub fn apply(ctx: &egui::Context, t: &ThemePalette) {
    let mut style = Style::default();
    style.visuals = visuals(t);
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(8);
    style.interaction.tooltip_delay = 0.3;

    ctx.set_theme(if t.is_dark {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    });
    ctx.all_styles_mut(|s| *s = style.clone());
}

/// Build egui [`Visuals`] from a palette (no context mutation).
pub fn visuals(t: &ThemePalette) -> Visuals {
    let mut v = if t.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let ground = t.ground.to_color32();
    let surface = t.surface.to_color32();
    let well = t.well.to_color32();
    let hair = t.hair.to_color32();
    let ink = t.ink.to_color32();
    let ink_dim = t.ink_dim.to_color32();
    let muted = t.muted.to_color32();
    let accent = t.accent.to_color32();
    let radius = CornerRadius::same(t.corner.round().clamp(0.0, 8.0) as u8);
    let sel_a = if t.is_dark { 70 } else { 48 };

    v.dark_mode = t.is_dark;
    // No global `override_text_color`: it would flatten text over every widget
    // state (hover/active/disabled look identical) and shadow the per-state
    // `fg_stroke` set below. Plain text comes from `noninteractive`, "weak"
    // text from `weak_text_color`.
    v.override_text_color = None;
    v.weak_text_color = Some(muted);
    v.panel_fill = ground;
    v.window_fill = ground;
    v.window_stroke = Stroke::new(1.0, hair);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;
    v.extreme_bg_color = well;
    v.faint_bg_color = surface;
    v.code_bg_color = well;
    v.hyperlink_color = accent;
    v.warn_fg_color = t.warn.to_color32();
    v.error_fg_color = t.danger.to_color32();
    v.selection.bg_fill = t.accent.alpha(sel_a).to_color32();
    v.selection.stroke = Stroke::new(1.0, accent);

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
        w.fg_stroke = Stroke::new(1.0, ink);
        w.bg_fill = surface;
        w.weak_bg_fill = surface;
        w.bg_stroke = Stroke::new(1.0, hair);
    }

    // Plain labels and panel text.
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, ink);
    // Idle interactive widgets are a touch dimmer, hover/active go full ink.
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, ink_dim);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, ink);
    v.widgets.active.fg_stroke = Stroke::new(1.0, ink);
    v.widgets.open.fg_stroke = Stroke::new(1.0, ink);
    v.widgets.hovered.bg_fill = mix(surface, accent, if t.is_dark { 0.12 } else { 0.08 });
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.accent.alpha(160).to_color32());
    v.widgets.active.bg_fill = mix(surface, accent, if t.is_dark { 0.22 } else { 0.14 });
    v.widgets.active.bg_stroke = Stroke::new(1.0, accent);
    v.widgets.open.bg_stroke = Stroke::new(1.0, accent);

    v
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 { ((x as f32) * (1.0 - t) + (y as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        255,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(is_dark: bool) -> ThemePalette {
        ThemePalette {
            ground: Rgba8::rgb(0, 0, 0),
            surface: Rgba8::rgb(0, 0, 0),
            well: Rgba8::rgb(0, 0, 0),
            hair: Rgba8::rgb(0, 0, 0),
            ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
            ink_dim: Rgba8::rgb(0xAA, 0xAA, 0xAA),
            muted: Rgba8::rgb(0x66, 0x66, 0x66),
            accent: Rgba8::rgb(0, 0, 0xFF),
            cta: Rgba8::rgb(0, 0, 0xFF),
            cta_ink: Rgba8::rgb(0xFF, 0xFF, 0xFF),
            ok: Rgba8::rgb(0, 0xFF, 0),
            warn: Rgba8::rgb(0xFF, 0xFF, 0),
            danger: Rgba8::rgb(0xFF, 0, 0),
            corner: 2.0,
            is_dark,
        }
    }

    #[test]
    fn ink_tokens_wired_into_widget_states() {
        let t = sample(true);
        let v = visuals(&t);
        // Обычный текст панелей — ink, покой интерактивных — ink_dim,
        // приглушённый (`ui.weak`) — muted.
        assert_eq!(v.widgets.noninteractive.fg_stroke.color, t.ink.to_color32());
        assert_eq!(v.widgets.inactive.fg_stroke.color, t.ink_dim.to_color32());
        assert_eq!(v.weak_text_color, Some(t.muted.to_color32()));
    }

    #[test]
    fn packs_compare_by_id() {
        let a = ThemePack {
            id: "x",
            name: "X",
            palette: sample(true),
            canvas_png: None,
        };
        let b = ThemePack {
            name: "другое имя",
            palette: sample(false),
            ..a
        };
        assert_eq!(a, b, "идентичность пака — это id");
        let c = ThemePack { id: "y", ..a };
        assert_ne!(a, c);
    }

    #[test]
    fn text_colors_react_to_widget_state() {
        let t = sample(true);
        let v = visuals(&t);
        // Нет глобального override: иначе текст одинаков во всех состояниях.
        assert!(v.override_text_color.is_none());
        assert_eq!(v.text_color(), t.ink.to_color32(), "обычный текст — ink");
        assert_eq!(v.weak_text_color(), t.muted.to_color32(), "weak — muted");
        assert_eq!(v.widgets.inactive.text_color(), t.ink_dim.to_color32());
        assert_eq!(v.widgets.hovered.text_color(), t.ink.to_color32());
        assert_eq!(v.strong_text_color(), t.ink.to_color32());
        assert_ne!(
            v.widgets.inactive.text_color(),
            v.widgets.hovered.text_color(),
            "hover должен отличаться от покоя"
        );
    }

    #[test]
    fn light_mode_flag() {
        let v = visuals(&sample(false));
        assert!(!v.dark_mode);
    }
}
