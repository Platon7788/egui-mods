//! Живые значения (спека §7.6): бейдж, кольцо прогресса, индикатор и статус
//! хаба меняются на экране **только при смене данных приложения**.
//!
//! Память — один отсортированный по ключу `Vec` записей в памяти экземпляра
//! (`Memory` по `Id` экземпляра; ни `Box`, ни `HashMap` на узел). Запись —
//! последнее **увиденное** значение кольца и бейджа узла или хаба:
//! - кольцо (прогресс, индикатор) — `animate_value_with_time` к новому
//!   значению; при первой встрече узла и после «значения нет» (`None` →
//!   `Some`) значение рисуется сразу, без развёртки от нуля;
//! - бейдж — смена бейджа (число, вид, появление) у уже виденного узла
//!   запускает одно затухающее значение «подпрыгивания» `1 → 0`
//!   (`animate_value_with_time`); пока оно не дошло до нуля, кадры просит
//!   egui, потом — ни одного.
//!
//! Таймеров и пульсаций нет: неизменные данные — ноль кадров. Сравнение
//! идёт только у нарисованного: узел на другой странице, под фильтром или в
//! свёрнутой панели запись хранит, и при возвращении изменившееся за это
//! время значение анимируется от того, что пользователь видел последним.
//! Записи узлов, которых в модели больше нет, вычищаются при росте буфера.

use egui::{Context, Id};

use crate::model::{Badge, Radial, RadialId};

/// Изменения кольца меньше этой доли считаются шумом данных (пересчёт
/// плавающих чисел у приложения не должен будить кадры). 1/1000 круга узла
/// Ø 50 — 0,16 pt.
const RING_EPS: f32 = 1.0e-3;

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
    /// Идёт «подпрыгивание» бейджа (анимация ещё не дошла до нуля).
    bumping: bool,
    /// Идёт развёртка кольца к новому значению.
    sweeping: bool,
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
    /// Развёртка кольца к новому значению.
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

fn ring_id(instance: Id, key: LiveKey) -> Id {
    instance.with(("egui-radial.live.ring", key))
}

fn bump_id(instance: Id, key: LiveKey) -> Id {
    instance.with(("egui-radial.live.bump", key))
}

impl LiveMemory {
    /// Элемент `key` нарисован с данными `ring`/`badge`: сравнить с прошлым
    /// увиденным и вернуть значения кадра.
    pub(crate) fn see(
        &mut self,
        ctx: &Context,
        instance: Id,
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
                        sweeping: false,
                    },
                );
                (i, true)
            }
        };
        let e = &mut self.entries[i];

        let ring = ring.filter(|v| v.is_finite()).map(|v| {
            let (target, secs) = match e.ring {
                // Первая встреча или «значения не было»: сразу итоговое.
                None => (v, 0.0),
                Some(old) if (v - old).abs() < RING_EPS => (old, times.ring),
                Some(_) => (v, times.ring),
            };
            if e.ring != Some(target) && secs > 0.0 {
                e.sweeping = true;
            }
            e.ring = Some(target);
            // Вне развёртки — нулевое время: egui отдаёт ровно цель. С
            // ненулевым временем сразу после скачка он интерполирует
            // `lerp(v, v, t)`, а это может дать `v ± ulp` — и лишние кадры.
            let secs = if e.sweeping { secs } else { 0.0 };
            let r = ctx.animate_value_with_time(ring_id(instance, key), target, secs);
            e.sweeping = r != target;
            r
        });
        if ring.is_none() {
            e.ring = None;
            e.sweeping = false;
        }

        // Сравнивается видимое: `Count(150)` и `Count(151)` оба «99+».
        let changed = !first && badge.is_some() && shown(badge) != shown(e.badge);
        e.badge = badge;
        let bid = bump_id(instance, key);
        let bump = if changed && times.bump > 0.0 {
            e.bumping = true;
            let _ = ctx.animate_value_with_time(bid, 1.0, 0.0);
            ctx.animate_value_with_time(bid, 0.0, times.bump)
        } else if e.bumping {
            let b = ctx.animate_value_with_time(bid, 0.0, times.bump);
            e.bumping = b > 0.0;
            b
        } else {
            0.0
        };
        Live {
            ring,
            bump: if badge.is_some() { bump } else { 0.0 },
        }
    }

    /// Вычистить записи узлов, которых в модели больше нет. Дёшево в покое:
    /// проход по модели — только когда записей заметно больше узлов и детей
    /// (у чипов свои записи).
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
        let id = Id::unique("live-test");
        let k = LiveKey::Hub;
        let _ = m.see(&ctx, id, k, None, Some(Badge::Count(150)), t);
        let l = m.see(&ctx, id, k, None, Some(Badge::Count(151)), t);
        assert_eq!(l.bump, 0.0, "оба «99+» — без подпрыгивания");
        let l = m.see(&ctx, id, k, None, Some(Badge::Count(5)), t);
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
                sweeping: false,
            });
        }
        m.entries.push(Entry {
            key: LiveKey::Node(RadialId::new("a")),
            ring: None,
            badge: None,
            bumping: false,
            sweeping: false,
        });
        m.entries.insert(
            0,
            Entry {
                key: LiveKey::Hub,
                ring: None,
                badge: None,
                bumping: false,
                sweeping: false,
            },
        );
        m.entries.sort_by_key(|e| e.key);
        m.prune(&radial);
        assert_eq!(m.entries.len(), 2);
        assert!(m.entries.iter().any(|e| e.key == LiveKey::Hub));
    }
}
