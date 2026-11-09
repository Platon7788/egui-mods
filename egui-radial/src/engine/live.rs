//! Живые значения (спека §7.6): бейдж, кольцо прогресса, индикатор и статус
//! хаба меняются на экране **только при смене данных приложения**.
//!
//! Память — один отсортированный по ключу `Vec` записей в памяти экземпляра
//! (`Memory` по `Id` экземпляра; ни `Box`, ни `HashMap` на узел). Запись —
//! последнее **увиденное** значение кольца и бейджа узла или хаба:
//! - кольцо (прогресс, индикатор) — развёртка к новому значению с
//!   **постоянной скоростью** ([`fill_secs`]: длительность пропорциональна
//!   величине изменения, полный круг — `LiveTimes::ring`, не короче десятой
//!   его доли), `ease-out`; новая цель посреди развёртки продолжает с
//!   показанного значения (без рестарта и скачка), откат — так же. Кадры
//!   просит сама развёртка (`request_repaint`), только пока идёт. При первой
//!   встрече узла и после «значения нет» (`None` → `Some`) значение
//!   рисуется сразу, без развёртки от нуля;
//! - бейдж — смена бейджа (число, вид, появление) у уже виденного узла
//!   запускает одно затухающее значение «подпрыгивания» `1 → 0` (локальный
//!   переход записи, A3: закон `animate_value_with_time`); пока оно не дошло
//!   до нуля, кадры просит запись, потом — ни одного.
//!
//! Таймеров и пульсаций нет: неизменные данные — ноль кадров. Сравнение
//! идёт только у нарисованного: узел на другой странице, под фильтром или в
//! свёрнутой панели запись хранит, и при возвращении изменившееся за это
//! время значение анимируется от того, что пользователь видел последним.
//! Записи узлов, которых в модели больше нет, вычищаются при росте буфера.

use egui::Context;
use egui::emath::easing;

use crate::anim;

use crate::model::{Badge, Radial, RadialId};

/// Изменения кольца меньше этой доли считаются шумом данных (пересчёт
/// плавающих чисел у приложения не должен будить кадры). 1/1000 круга узла
/// Ø 50 — 0,16 pt.
const RING_EPS: f32 = 1.0e-3;

/// Полный круг развёртки прогресса — во столько раз длиннее `anim_secs`
/// стиля (1,2 с при 0,55 с и скорости 1).
pub(crate) const FILL_FULL_K: f32 = 1.2 / 0.55;
/// Нижняя граница развёртки — доля полного круга (0,12 с при 1,2 с).
pub(crate) const FILL_MIN_FRAC: f32 = 0.1;

/// Длительность развёртки прогресса на изменение `delta` (доля круга) при
/// полном круге `full` секунд: `|Δ| · full`, зажатая в `full/10 ..= full`
/// (скорость заполнения постоянна; маленький шаг — быстро, большой скачок —
/// дольше). Нулевое изменение и `full <= 0` (анимация выключена) — `0`;
/// не конечное `delta` — как полный круг, мусорное `full` — `0`.
#[must_use]
pub(crate) fn fill_secs(delta: f32, full: f32) -> f32 {
    if !(full.is_finite() && full > 0.0) {
        return 0.0;
    }
    let d = if delta.is_finite() {
        delta.abs().min(1.0)
    } else {
        1.0
    };
    if d == 0.0 {
        return 0.0;
    }
    (d * full).clamp(full * FILL_MIN_FRAC, full)
}

/// Чей живой элемент.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum LiveKey {
    /// Статус хаба (бейдж и прогресс `Hub`).
    Hub,
    /// Узел кольца.
    Node(RadialId),
}

/// Последнее увиденное значение.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    key: LiveKey,
    /// Цель кольца (с поправкой на `RING_EPS`).
    ring: Option<f32>,
    badge: Option<Badge>,
    /// Идёт «подпрыгивание» бейджа (анимация ещё не дошла до нуля) и само
    /// значение `1 → 0`.
    bumping: bool,
    bump: anim::Tween,
    /// Развёртка кольца к цели: откуда, начало (`input.time`), длительность;
    /// `None` — стоит на цели.
    sweep: Option<Sweep>,
}

/// Развёртка кольца: от `from` к цели записи за `secs` с начала `start`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sweep {
    from: f32,
    start: f64,
    secs: f32,
}

impl Sweep {
    /// Показанное значение в момент `now` по пути к `to` (`ease-out`) и
    /// «дошла».
    fn at(self, to: f32, now: f64) -> (f32, bool) {
        let t = ((now - self.start) / f64::from(self.secs)) as f32;
        // NaN (нулевая длительность) — тоже «дошла».
        if t.is_nan() || t >= 1.0 {
            return (to, true);
        }
        let k = easing::cubic_out(t.max(0.0));
        (self.from + (to - self.from) * k, false)
    }
}

/// Память живых значений экземпляра.
#[derive(Clone, Debug, Default)]
pub(crate) struct LiveMemory {
    /// Отсортированы по `key`.
    entries: Vec<Entry>,
}

/// Длительности анимаций, секунды (`0` — без анимации).
#[derive(Clone, Copy, Debug)]
pub(crate) struct LiveTimes {
    /// Полный круг развёртки кольца (закон [`fill_secs`]).
    pub(crate) ring: f32,
    /// Затухание «подпрыгивания» бейджа.
    pub(crate) bump: f32,
}

/// Что рисовать в этом кадре.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Live {
    /// Анимированное значение кольца.
    pub(crate) ring: Option<f32>,
    /// «Подпрыгивание» бейджа `0..=1` (затухает к нулю).
    pub(crate) bump: f32,
}

impl LiveMemory {
    /// Элемент `key` нарисован с данными `ring`/`badge`: сравнить с прошлым
    /// увиденным и вернуть значения кадра.
    pub(crate) fn see(
        &mut self,
        ctx: &Context,
        key: LiveKey,
        ring: Option<f32>,
        badge: Option<Badge>,
        times: LiveTimes,
    ) -> Live {
        let (i, first) = match self.entries.binary_search_by(|e| e.key.cmp(&key)) {
            Ok(i) => (i, false),
            Err(i) => {
                self.entries.insert(
                    i,
                    Entry {
                        key,
                        ring: None,
                        badge: None,
                        bumping: false,
                        bump: anim::Tween::default(),
                        sweep: None,
                    },
                );
                (i, true)
            }
        };
        let e = &mut self.entries[i];

        let (now, pdt) = ctx.input(|i| (i.time, i.predicted_dt));
        let ring = ring.filter(|v| v.is_finite()).map(|v| {
            match e.ring {
                // Первая встреча или «значения не было»: сразу итоговое.
                None => {
                    e.ring = Some(v);
                    e.sweep = None;
                }
                Some(old) if (v - old).abs() < RING_EPS => {}
                Some(old) => {
                    // Новая цель: с показанного сейчас значения (посреди
                    // развёртки — с её текущей точки), длительность — по
                    // величине оставшегося пути.
                    let cur = e.sweep.map_or(old, |sw| sw.at(old, now).0);
                    let secs = fill_secs(v - cur, times.ring);
                    e.sweep = (secs > 0.0).then_some(Sweep {
                        from: cur,
                        start: now,
                        secs,
                    });
                    e.ring = Some(v);
                }
            }
            let target = e.ring.unwrap_or(v);
            match e.sweep {
                Some(sw) => {
                    let (r, done) = sw.at(target, now);
                    if done {
                        e.sweep = None;
                    } else {
                        // Кадры — только пока идёт развёртка.
                        ctx.request_repaint();
                    }
                    r
                }
                None => target,
            }
        });
        if ring.is_none() {
            e.ring = None;
            e.sweep = None;
        }

        // Сравнивается видимое: `Count(150)` и `Count(151)` оба «99+».
        let changed = !first && badge.is_some() && shown(badge) != shown(e.badge);
        e.badge = badge;
        let bump = if changed && times.bump > 0.0 {
            e.bumping = true;
            e.bump.restart(1.0, 0.0, now);
            e.bump.get(now, pdt, times.bump)
        } else if e.bumping {
            let b = e.bump.get(now, pdt, times.bump);
            e.bumping = b > 0.0;
            b
        } else {
            0.0
        };
        if bump != 0.0 {
            // Кадры — только пока бейдж «подпрыгивает».
            ctx.request_repaint();
        }
        Live {
            ring,
            bump: if badge.is_some() { bump } else { 0.0 },
        }
    }

    /// Вычистить записи узлов, которых в модели больше нет. Дёшево в покое:
    /// проход по модели — только когда записей заметно больше узлов и детей
    /// (у чипов свои записи).
    /// Забыть увиденное (следующая встреча — как первая); ёмкость остаётся.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn prune<A>(&mut self, radial: &Radial<'_, A>) {
        if self.entries.len() <= 2 * radial.total_len() + 16 {
            return;
        }
        self.entries.retain(|e| match e.key {
            LiveKey::Hub => true,
            LiveKey::Node(id) => radial.contains(id),
        });
    }
}

/// Бейдж в том виде, в каком его видно: числа больше 99 рисуются «99+».
fn shown(b: Option<Badge>) -> Option<Badge> {
    match b {
        Some(Badge::Count(n)) if n > 99 => Some(Badge::Count(100)),
        other => other,
    }
}

/// Множитель размера бейджа по «подпрыгиванию» `b`: плавный горб от 1 к
/// `1 + amp` и обратно к 1, пока `b` затухает от 1 до 0.
#[must_use]
pub(crate) fn bump_scale(b: f32, amp: f32) -> f32 {
    if b > 0.0 && b <= 1.0 {
        1.0 + amp * (std::f32::consts::PI * (1.0 - b)).sin()
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Закон длительности: пропорциональна |Δ|, границы, мусор.
    #[test]
    fn fill_secs_is_proportional_and_bounded() {
        let full = 1.2;
        assert!(
            fill_secs(0.05, full) < fill_secs(0.7, full),
            "малое быстрее"
        );
        assert!((fill_secs(0.5, full) - 0.6).abs() < 1e-6);
        assert!((fill_secs(-0.5, full) - 0.6).abs() < 1e-6, "откат так же");
        assert!(
            (fill_secs(0.01, full) - 0.12).abs() < 1e-6,
            "нижняя граница"
        );
        assert!((fill_secs(1.0, full) - full).abs() < 1e-6);
        assert!(
            (fill_secs(3.0, full) - full).abs() < 1e-6,
            "верхняя граница"
        );
        assert_eq!(fill_secs(0.0, full), 0.0);
        assert!((fill_secs(f32::NAN, full) - full).abs() < 1e-6);
        assert!((fill_secs(f32::INFINITY, full) - full).abs() < 1e-6);
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(fill_secs(0.5, bad), 0.0, "full={bad}");
        }
        // Скорость анимаций делит полный круг: 0,1..5.
        for speed in [0.1_f32, 0.5, 1.0, 2.0, 5.0] {
            let f = 0.55 * FILL_FULL_K / speed;
            let s = fill_secs(0.25, f);
            assert!((s - 0.25 * f).abs() < 1e-5, "speed={speed}: {s}");
        }
    }

    /// Новая цель посреди развёртки — с показанного значения, без скачка;
    /// после конца — ни кадра.
    #[test]
    fn retarget_continues_from_shown_value() {
        use egui_test_rig::Rig;
        let rig = Rig::new([100.0, 100.0]).dt(0.05);
        let mut m = LiveMemory::default();
        let t = LiveTimes {
            ring: 1.2,
            bump: 0.0,
        };
        let k = LiveKey::Hub;
        let mut see = |v: f32| {
            let mut out = 0.0;
            let fo = rig.frame(vec![], |ui| {
                out = m
                    .see(ui.ctx(), k, Some(v), None, t)
                    .ring
                    .unwrap_or(f32::NAN);
            });
            (out, fo.repaint_delay())
        };
        assert_eq!(see(0.0).0, 0.0, "первая встреча — сразу");
        let (a, _) = see(0.8);
        assert_eq!(a, 0.0, "развёртка начинается с показанного");
        let mut last = a;
        for _ in 0..4 {
            let (v, d) = see(0.8);
            assert!(v > last && v < 0.8, "растёт: {v}");
            assert_eq!(d, std::time::Duration::ZERO);
            last = v;
        }
        // Перенацеливание вниз: первый кадр — то же показанное значение.
        let (b, _) = see(0.1);
        assert!((b - last).abs() < 0.08, "без скачка: {last} → {b}");
        let mut prev = b;
        let mut idle = false;
        for _ in 0..60 {
            let (v, d) = see(0.1);
            assert!(v <= prev + 1e-6, "откат монотонен");
            prev = v;
            if d == std::time::Duration::MAX {
                idle = true;
                assert_eq!(v, 0.1);
                break;
            }
        }
        assert!(idle, "после конца развёртки — простой");
    }

    #[test]
    fn bump_scale_is_a_hump_back_to_one() {
        assert_eq!(bump_scale(0.0, 0.3), 1.0);
        assert!((bump_scale(1.0, 0.3) - 1.0).abs() < 1e-5);
        assert!((bump_scale(0.5, 0.3) - 1.3).abs() < 1e-5);
        assert_eq!(bump_scale(f32::NAN, 0.3), 1.0);
    }

    #[test]
    fn badge_over_99_does_not_bump_when_display_is_same() {
        assert_eq!(
            shown(Some(Badge::Count(150))),
            shown(Some(Badge::Count(151)))
        );
        assert_ne!(
            shown(Some(Badge::Count(99))),
            shown(Some(Badge::Count(100)))
        );
        assert_eq!(shown(Some(Badge::Dot)), Some(Badge::Dot));
        let ctx = Context::default();
        let mut m = LiveMemory::default();
        let t = LiveTimes {
            ring: 0.3,
            bump: 0.3,
        };
        let k = LiveKey::Hub;
        let _ = m.see(&ctx, k, None, Some(Badge::Count(150)), t);
        let l = m.see(&ctx, k, None, Some(Badge::Count(151)), t);
        assert_eq!(l.bump, 0.0, "оба «99+» — без подпрыгивания");
        let l = m.see(&ctx, k, None, Some(Badge::Count(5)), t);
        assert!(l.bump > 0.0, "видимое изменилось — подпрыгивание");
    }

    #[test]
    fn prune_keeps_hub_and_model_nodes() {
        let radial: Radial<'_, u32> = Radial::new().node(crate::model::Node::new("A", 1).id("a"));
        let mut m = LiveMemory::default();
        for k in 0..40u64 {
            m.entries.push(Entry {
                key: LiveKey::Node(RadialId(k)),
                ring: None,
                badge: None,
                bumping: false,
                bump: anim::Tween::default(),
                sweep: None,
            });
        }
        m.entries.push(Entry {
            key: LiveKey::Node(RadialId::new("a")),
            ring: None,
            badge: None,
            bumping: false,
            bump: anim::Tween::default(),
            sweep: None,
        });
        m.entries.insert(
            0,
            Entry {
                key: LiveKey::Hub,
                ring: None,
                badge: None,
                bumping: false,
                bump: anim::Tween::default(),
                sweep: None,
            },
        );
        m.entries.sort_by_key(|e| e.key);
        m.prune(&radial);
        assert_eq!(m.entries.len(), 2);
        assert!(m.entries.iter().any(|e| e.key == LiveKey::Hub));
    }
}
