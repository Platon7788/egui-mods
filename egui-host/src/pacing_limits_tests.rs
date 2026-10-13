//! Регрессии темпа: непредставимый фоновый пол не паникует и не будит раньше.
use super::*;

fn huge_background() -> (Pacer, Instant) {
    let mut p = Pacer::new(&PacingConfig {
        background_interval: Duration::MAX,
    });
    let now = Instant::now();
    p.begin_paint(now);
    p.set_focused(false, now);
    (p, now)
}

#[test]
fn unrepresentable_background_floor_does_not_panic_or_schedule_early_paint() {
    let (mut p, now) = huge_background();
    p.request(Duration::ZERO, now);
    assert_eq!(p.deadline(), None);
    assert!(!p.take_due(now + Duration::from_secs(3600)));
    p.set_focused(true, now);
    p.request(Duration::ZERO, now);
    assert_eq!(p.deadline(), now.checked_add(p.floor()));
}

#[test]
fn unchanged_retiming_respects_unrepresentable_background_floor() {
    let mut p = Pacer::new(&PacingConfig {
        background_interval: Duration::MAX,
    });
    let now = Instant::now();
    p.begin_paint(now);
    p.request(Duration::ZERO, now);
    p.set_focused(false, now);
    p.note_unchanged();
    assert_eq!(p.deadline(), None);
    assert!(!p.take_due(now + Duration::from_secs(3600)));
}

#[test]
fn deferred_deadline_cannot_bypass_huge_floor_and_survives_focus_return() {
    let (mut p, now) = huge_background();
    let original = now + Duration::from_secs(1);
    p.request_deadline(original);
    assert_eq!(
        p.deadline(),
        None,
        "no representable eligible background frame"
    );
    assert!(!p.take_due(original));
    p.set_focused(true, original);
    assert_eq!(p.deadline(), Some(original));
    assert!(p.take_due(original));
    assert!(!p.take_due(original));
}

#[test]
fn already_requested_frame_does_not_escape_huge_floor_on_focus_loss() {
    let mut p = Pacer::new(&PacingConfig {
        background_interval: Duration::MAX,
    });
    let now = Instant::now();
    p.begin_paint(now);
    p.request(Duration::ZERO, now);
    assert!(p.deadline().is_some());
    p.set_focused(false, now);
    assert_eq!(p.deadline(), None);
    assert!(!p.take_due(now + Duration::from_secs(3600)));
}

#[test]
fn modern_refresh_rates_drive_prediction_and_focused_floor_without_sixty_hz_cap() {
    let mut p = Pacer::new(&PacingConfig::default());
    for hz in [60, 120, 144, 165, 240, 360, 480, 600, 1000] {
        let interval = Duration::from_secs_f64(1.0 / f64::from(hz));
        p.set_refresh(interval);
        assert_eq!(p.refresh(), interval, "{hz} Hz");
        assert_eq!(p.predicted_dt(), interval);
        assert_eq!(p.floor(), interval * 3 / 4);
    }
    let valid = p.refresh();
    for invalid in [Duration::ZERO, Duration::from_micros(500), Duration::MAX] {
        p.set_refresh(invalid);
        assert_eq!(p.refresh(), valid);
    }
}
