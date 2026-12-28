//! Цветовые утилиты по WCAG 2.x: относительная яркость, контраст и выбор
//! читаемых «чернил» для текста на заливке; плюс мелкие операции смешения
//! ([`blend_opaque`], [`with_alpha`], [`mix_toward`]), которые раньше
//! дублировались в `egui-listing`, `egui-window` и `egui-graph`.
//!
//! Контраст раньше считали свои копии в `egui-vtable`, `egui-tabs` и
//! `egui-modal`, и часть выбирала чернила по порогу яркости ITU-R BT.601 — это не то же
//! самое, что контраст: на средних заливках (красный, небесно-синий) порог
//! давал 3–4:1 вместо достижимых ≥ 4.5:1. Здесь чернила выбираются по
//! **максимальному контрасту**.
//!
//! Функции контраста работают с непрозрачной версией цвета: альфа
//! игнорируется, каналы берутся как есть (для premultiplied [`Color32`]
//! это «цвет поверх чёрного»). Полупрозрачную заливку сначала наложите на фон
//! (`Color32::blend`).

use egui::Color32;

/// Тёмные чернила по умолчанию: почти чёрный, чуть мягче `#000`.
pub const DARK_INK: Color32 = Color32::from_rgb(20, 20, 20);
/// Светлые чернила по умолчанию.
pub const LIGHT_INK: Color32 = Color32::WHITE;

/// Порог WCAG AA для обычного текста.
pub const AA_TEXT: f32 = 4.5;
/// Порог WCAG для крупного текста и нетекстовых элементов.
pub const AA_NON_TEXT: f32 = 3.0;

/// Относительная яркость по WCAG 2.x (`0.0..=1.0`).
#[must_use]
pub fn relative_luminance(c: Color32) -> f32 {
    let lin = egui::ecolor::linear_f32_from_gamma_u8;
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Контраст по WCAG 2.x `(L1 + 0.05) / (L2 + 0.05)`: `1.0..=21.0`,
/// симметричен по аргументам.
#[must_use]
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Самый контрастный к `bg` цвет из `candidates` (при равенстве — первый).
/// Пустой список — [`contrast_ink`].
#[must_use]
pub fn best_ink(bg: Color32, candidates: &[Color32]) -> Color32 {
    best_ink_on(&[bg], candidates)
}

/// Кандидат с наибольшим **худшим** контрастом по всем заливкам `bgs` —
/// для кнопки, чьи чернила не должны «мигать» между покоем и hover.
/// Пустой список кандидатов — [`DARK_INK`]/[`LIGHT_INK`]; пустой список
/// фонов — первый кандидат.
#[must_use]
pub fn best_ink_on(bgs: &[Color32], candidates: &[Color32]) -> Color32 {
    let defaults = [DARK_INK, LIGHT_INK];
    let candidates = if candidates.is_empty() {
        &defaults[..]
    } else {
        candidates
    };
    let worst = |ink: Color32| {
        bgs.iter()
            .map(|&bg| contrast_ratio(ink, bg))
            .fold(f32::INFINITY, f32::min)
    };
    let mut best = candidates[0];
    let mut best_score = worst(best);
    for &c in &candidates[1..] {
        let s = worst(c);
        if s > best_score {
            best = c;
            best_score = s;
        }
    }
    best
}

/// Чернила для текста/галочки на заливке `bg`: [`DARK_INK`] или
/// [`LIGHT_INK`] — что контрастнее.
#[must_use]
pub fn contrast_ink(bg: Color32) -> Color32 {
    best_ink(bg, &[DARK_INK, LIGHT_INK])
}

/// Цвет текста на заливке `fill`: `preferred`, если его контраст не ниже
/// `min`, иначе контрастнейший из `dark_ink` / `light_ink`.
#[must_use]
pub fn readable_on(
    fill: Color32,
    preferred: Color32,
    min: f32,
    dark_ink: Color32,
    light_ink: Color32,
) -> Color32 {
    if contrast_ratio(preferred, fill) >= min {
        preferred
    } else {
        best_ink(fill, &[dark_ink, light_ink])
    }
}

// ─── Смешение ────────────────────────────────────────────────────────

/// Непрозрачный результат наложения `over` на `base`: каналы
/// `base·(1 − a) + over·a`, где `a` — альфа `over` в долях, альфа
/// результата — 255. `over` с нулевой альфой — `base` без изменений (и без
/// принудительной непрозрачности).
///
/// Каналы `over` берутся как хранятся (premultiplied), поэтому для
/// полупрозрачного `over` это не классическое premultiplied-«over»
/// (`Color32::blend` в egui), а смешение «в долях альфы»: так подсветки
/// тем (`from_white_alpha`, `from_black_alpha`) дают предсказуемый
/// непрозрачный тон на любой подложке.
#[must_use]
pub fn blend_opaque(base: Color32, over: Color32) -> Color32 {
    if over.a() == 0 {
        return base;
    }
    let a = f32::from(over.a()) / 255.0;
    let inv = 1.0 - a;
    let mix = |b: u8, o: u8| ((f32::from(b) * inv) + (f32::from(o) * a)).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(base.r(), over.r()),
        mix(base.g(), over.g()),
        mix(base.b(), over.b()),
        255,
    )
}

/// Тот же цвет (sRGB без премультипликации) с альфой `alpha`.
#[must_use]
pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// Сдвинуть каналы `c` к `target` на долю `t`: `c·(1 − t) + target·t`
/// покомпонентно (premultiplied, как хранятся), альфа `c` сохраняется.
///
/// `t ≤ 0` и `NaN` — `c` без изменений, `t > 1` — как `1`. С фоном в
/// качестве `target` это «приглушение», с `Color32::WHITE` — осветление.
#[must_use]
pub fn mix_toward(c: Color32, target: Color32, t: f32) -> Color32 {
    if t.is_nan() || t <= 0.0 {
        return c;
    }
    let k = t.min(1.0);
    let f = |a: u8, b: u8| (f32::from(a) * (1.0 - k) + f32::from(b) * k).round() as u8;
    Color32::from_rgba_premultiplied(
        f(c.r(), target.r()),
        f(c.g(), target.g()),
        f(c.b(), target.b()),
        c.a(),
    )
}

/// Умножить каналы цвета на `factor` с насыщением, альфа сохраняется —
/// подсветка крестика при наведении (`egui-modal`, `egui-toast`). Рассчитано
/// на непрозрачные цвета; неконечный или отрицательный множитель — `c` без
/// изменений.
#[must_use]
pub fn brighten(c: Color32, factor: f32) -> Color32 {
    if !factor.is_finite() || factor < 0.0 {
        return c;
    }
    let f = |v: u8| (f32::from(v) * factor).round().min(255.0) as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_opaque_edges() {
        let base = Color32::from_rgb(10, 20, 30);
        assert_eq!(blend_opaque(base, Color32::TRANSPARENT), base);
        let red = Color32::from_rgb(200, 0, 0);
        assert_eq!(blend_opaque(base, red), red, "непрозрачный over");
        let half = blend_opaque(Color32::BLACK, Color32::from_white_alpha(128));
        assert_eq!(half.a(), 255);
        assert!(half.r() > 60 && half.r() < 70, "{half:?}");
    }

    #[test]
    fn with_alpha_keeps_rgb() {
        let c = with_alpha(Color32::from_rgb(88, 156, 240), 120);
        assert_eq!(c.to_srgba_unmultiplied()[3], 120);
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        assert!(r.abs_diff(88) <= 1 && g.abs_diff(156) <= 1 && b.abs_diff(240) <= 1);
    }

    #[test]
    fn mix_toward_is_nan_safe_and_clamped() {
        let c = Color32::from_rgb(100, 50, 0);
        assert_eq!(mix_toward(c, Color32::WHITE, f32::NAN), c);
        assert_eq!(mix_toward(c, Color32::WHITE, -1.0), c);
        assert_eq!(mix_toward(c, Color32::WHITE, 0.0), c);
        assert_eq!(mix_toward(c, Color32::WHITE, 5.0), Color32::WHITE);
        let m = mix_toward(c, Color32::BLACK, 0.5);
        assert_eq!(m, Color32::from_rgb(50, 25, 0));
        let a = Color32::from_rgba_premultiplied(40, 40, 40, 128);
        assert_eq!(mix_toward(a, Color32::WHITE, 0.5).a(), 128, "альфа своя");
    }

    #[test]
    fn brighten_saturates_and_ignores_bad_factors() {
        let c = Color32::from_rgb(220, 90, 90);
        assert_eq!(brighten(c, 1.2), Color32::from_rgb(255, 108, 108));
        assert_eq!(brighten(c, 1.0), c);
        for bad in [f32::NAN, f32::INFINITY, -1.0] {
            assert_eq!(brighten(c, bad), c);
        }
    }

    #[test]
    fn reference_values() {
        assert!((contrast_ratio(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 1e-3);
        assert!((contrast_ratio(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 1e-6);
        // Эталон WCAG: #767676 на белом — 4.54:1.
        let gray = Color32::from_rgb(0x76, 0x76, 0x76);
        assert!((contrast_ratio(gray, Color32::WHITE) - 4.54).abs() < 0.01);
        assert_eq!(
            contrast_ratio(gray, Color32::WHITE),
            contrast_ratio(Color32::WHITE, gray)
        );
    }

    #[test]
    fn ink_flips_by_contrast_not_brightness_threshold() {
        assert_eq!(contrast_ink(Color32::from_rgb(20, 40, 80)), LIGHT_INK);
        assert_eq!(contrast_ink(Color32::from_rgb(240, 230, 140)), DARK_INK);
        // Чистый красный: порог BT.601 (76 < 150) давал белый — 4.0:1;
        // тёмные чернила — 4.6:1.
        let red = Color32::from_rgb(255, 0, 0);
        assert_eq!(contrast_ink(red), DARK_INK);
        assert!(contrast_ratio(contrast_ink(red), red) >= AA_TEXT);
    }

    #[test]
    fn best_ink_on_maximizes_worst_case() {
        let a = Color32::from_rgb(0x3B, 0x7A, 0xB2);
        let b = Color32::from_rgb(0x30, 0x6A, 0x9E);
        let ink = best_ink_on(&[a, b], &[DARK_INK, LIGHT_INK]);
        assert_eq!(ink, LIGHT_INK);
        assert_eq!(
            best_ink(a, &[]),
            contrast_ink(a),
            "пустой список — по умолчанию"
        );
        assert_eq!(best_ink_on(&[], &[DARK_INK, LIGHT_INK]), DARK_INK);
    }

    #[test]
    fn readable_on_keeps_preferred_when_enough() {
        let (dark, light) = (DARK_INK, LIGHT_INK);
        let yellow = Color32::from_rgb(240, 220, 60);
        let navy = Color32::from_rgb(20, 30, 90);
        assert_eq!(readable_on(yellow, light, 3.0, dark, light), dark);
        assert_eq!(readable_on(navy, light, 3.0, dark, light), light);
        assert_eq!(readable_on(navy, dark, 1.0, dark, light), dark);
    }
}
