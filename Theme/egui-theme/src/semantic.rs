//! Смысловые токены потребителя: категориальные цвета, «особая» роль,
//! подложки уровней журнала.
//!
//! Пак публикует [`SemanticTokens`] (`categorical`, `special`) константой
//! `SEMANTIC` — это **кэш** результата [`ThemePalette::derived_semantic`]:
//! тест каждого пака сверяет константу с выводом (`PACK::SEMANTIC ==
//! palette.derived_semantic()`), поэтому значения не расходятся. Для
//! собственных палитр — [`derive_categorical`] / [`derive_special`]:
//! детерминированный вывод из фонов палитры.

use crate::{Rgba8, ThemePalette, contrast_ratio, mix, readable_on};

/// Порог контраста категориальных цветов и `special` с фонами (WCAG 1.4.11,
/// нетекстовые элементы).
pub const CATEGORICAL_MIN_CONTRAST: f32 = 3.0;

/// Минимальное попарное различие ([`delta_e`]) среди
/// `categorical` + `special`, которое держат паки.
pub const CATEGORICAL_MIN_DELTA_E: f32 = 18.0;

/// Уровень записи журнала для [`ThemePalette::level_tint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// Все уровни от тихого к громкому.
    pub const ALL: [Self; 5] = [
        Self::Trace,
        Self::Debug,
        Self::Info,
        Self::Warn,
        Self::Error,
    ];
}

/// Цветовое различие CIE76 (ΔE\*ab, D65) двух непрозрачных цветов: ≈ 2.3 —
/// едва заметная разница, ≥ 18 — уверенно разные цвета на плашках
/// диаграммы. Альфа игнорируется.
#[must_use]
pub fn delta_e(a: Rgba8, b: Rgba8) -> f32 {
    let (la, lb) = (lab(a), lab(b));
    ((la[0] - lb[0]).powi(2) + (la[1] - lb[1]).powi(2) + (la[2] - lb[2]).powi(2)).sqrt()
}

fn lab(c: Rgba8) -> [f32; 3] {
    fn lin(v: u8) -> f32 {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    fn f(t: f32) -> f32 {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    }
    let (r, g, b) = (lin(c.0), lin(c.1), lin(c.2));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// HSL → sRGB (`h` в градусах, `s`, `l` в `0..=1`).
fn hsl(h: f32, s: f32, l: f32) -> Rgba8 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgba8::rgb(q(r), q(g), q(b))
}

/// Цвет тона `hue` (градусы), у которого светлота подобрана так, чтобы
/// контраст с каждым из `bgs` был не ниже [`CATEGORICAL_MIN_CONTRAST`]
/// (с запасом 0.15 на округление).
fn hue_on(hue: f32, bgs: &[Rgba8], is_dark: bool) -> Rgba8 {
    let worst = |c: Rgba8| {
        bgs.iter()
            .map(|&bg| contrast_ratio(c, bg))
            .fold(f32::INFINITY, f32::min)
    };
    let need = CATEGORICAL_MIN_CONTRAST + 0.15;
    // Тёмный фон — светлота растёт от середины (до 0.90), светлый — падает
    // (до 0.08); за пределы `0..=1` поиск не выходит.
    (0..=40)
        .map(|i| {
            let step = i as f32 * 0.01;
            hsl(hue, 0.62, if is_dark { 0.50 + step } else { 0.48 - step })
        })
        .find(|&c| worst(c) >= need)
        .unwrap_or_else(|| readable_on(hsl(hue, 0.62, 0.5), bgs, need))
}

/// Тона категорий (градусы): красный, оранжевый, жёлтый, зелёный, бирюзовый,
/// голубой, синий, фиолетовый. Тон `special` (пурпур) — вне этого набора.
const CATEGORICAL_HUES: [f32; 8] = [4.0, 30.0, 54.0, 122.0, 172.0, 200.0, 232.0, 268.0];
/// Тон «особой» роли.
const SPECIAL_HUE: f32 = 316.0;

/// Вывести 8 категориальных цветов из фонов палитры: фиксированные тона,
/// светлота подбирается под контраст ≥ 3:1 со всеми `bgs`. Детерминирован.
///
/// Контраст ≥ 3:1 и попарное различие ΔE ([`CATEGORICAL_MIN_DELTA_E`])
/// проверены тестами **только на поставляемых паках**. Для произвольных
/// фонов (например, средне-серых, где ни светлота вверх, ни вниз не даёт
/// 3:1) подбор откатывается на [`readable_on`], и цвета разных тонов могут
/// выродиться в близкие или совпасть — проверяйте свою палитру.
#[must_use]
pub fn derive_categorical(bgs: &[Rgba8], is_dark: bool) -> [Rgba8; 8] {
    CATEGORICAL_HUES.map(|h| hue_on(h, bgs, is_dark))
}

/// Вывести цвет «особой» роли (пурпур) — см. [`derive_categorical`].
#[must_use]
pub fn derive_special(bgs: &[Rgba8], is_dark: bool) -> Rgba8 {
    hue_on(SPECIAL_HUE, bgs, is_dark)
}

impl ThemePalette {
    /// Подложка и чернила строки журнала уровня `level`: `(bg, fg)`.
    ///
    /// `bg` — `surface` со смесью статусного цвета (trace — `muted`, debug —
    /// `accent`, info — `ok`, warn — `warn`, error — `danger`; чем громче
    /// уровень, тем сильнее смесь); `fg` — `ink`, сдвинутый до 4.5:1 на этом
    /// `bg` ([`readable_on`]; обычно это сам `ink`). Оба непрозрачны.
    #[must_use]
    pub fn level_tint(&self, level: LogLevel) -> (Rgba8, Rgba8) {
        let (status, t) = match level {
            LogLevel::Trace => (self.muted, 0.08),
            LogLevel::Debug => (self.accent, 0.14),
            LogLevel::Info => (self.ok, 0.14),
            LogLevel::Warn => (self.warn, 0.22),
            LogLevel::Error => (self.danger, 0.24),
        };
        let c = mix(self.surface, status, t);
        let bg = Rgba8::rgb(c.r(), c.g(), c.b());
        (bg, readable_on(self.ink, &[bg], 4.5))
    }
}

/// Смысловые токены потребителя, которых нет в [`ThemePalette`]: 8
/// категориальных цветов (агенты, метки, серии) и «особая» роль (пурпур,
/// например «упаковано» в IDA/x64dbg).
///
/// Каждый цвет держит >= 3:1 ([`CATEGORICAL_MIN_CONTRAST`]) на
/// `ground`/`surface`/`well` своего пака, все девять попарно различимы
/// (ΔE >= [`CATEGORICAL_MIN_DELTA_E`]). Поля палитры не менялись — литералы
/// `ThemePalette` потребителей остаются рабочими. Паки публикуют явные
/// константы (`PACK_CRATE::SEMANTIC`, в kit — `egui_theme_kit::semantic_of`
/// как канонический источник); они сверены с [`Self::derive`] тестами, для
/// остальных палитр используйте [`Self::derive`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticTokens {
    pub categorical: [Rgba8; 8],
    pub special: Rgba8,
}

impl SemanticTokens {
    /// Детерминированный вывод из палитры ([`derive_categorical`] /
    /// [`derive_special`] по `ground`/`surface`/`well`).
    #[must_use]
    pub fn derive(p: &ThemePalette) -> Self {
        let bgs = [p.ground, p.surface, p.well];
        Self {
            categorical: derive_categorical(&bgs, p.is_dark),
            special: derive_special(&bgs, p.is_dark),
        }
    }

    /// Все девять цветов: категории и `special` последним.
    #[must_use]
    pub fn all(&self) -> [Rgba8; 9] {
        let c = self.categorical;
        [c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], self.special]
    }
}

impl ThemePalette {
    /// Токены потребителя, **выведенные** из этой палитры
    /// ([`SemanticTokens::derive`]). Для поставляемого пака каноническое
    /// значение — `egui_theme_kit::semantic_of` / `PACK::SEMANTIC`.
    #[must_use]
    pub fn derived_semantic(&self) -> SemanticTokens {
        SemanticTokens::derive(self)
    }

    /// 8 категориальных цветов, **выведенных** из палитры (не обязательно
    /// равны явным цветам пака — см. `semantic_of`).
    #[must_use]
    pub fn categorical(&self) -> [Rgba8; 8] {
        self.derived_semantic().categorical
    }

    /// Цвет «особой» роли, **выведенный** из палитры (см. `semantic_of`).
    #[must_use]
    pub fn special(&self) -> Rgba8 {
        self.derived_semantic().special
    }
}
