use std::time::Duration;

use chrono::{TimeDelta, TimeZone, Utc};

use super::{next_idle_wait, sleep_before_next_pass, IDLE_POLL, MAX_IDLE_POLL};

#[test]
fn idle_wait_doubles_to_five_minutes_and_resets_on_activity() {
    let mut wait = IDLE_POLL;
    let mut seen = Vec::new();
    for _ in 0..10 {
        wait = next_idle_wait(wait, false);
        seen.push(wait.as_secs());
    }
    assert_eq!(seen, vec![4, 8, 16, 32, 64, 128, 256, 300, 300, 300]);
    assert_eq!(next_idle_wait(MAX_IDLE_POLL, true), IDLE_POLL);
    assert_eq!(next_idle_wait(Duration::ZERO, false), IDLE_POLL);
}

#[test]
fn a_due_delivery_cuts_the_idle_wait_short() {
    let now = Utc.with_ymd_and_hms(2026, 11, 29, 3, 0, 0).unwrap();
    let idle = MAX_IDLE_POLL;
    assert_eq!(sleep_before_next_pass(idle, None, now), idle);
    assert_eq!(
        sleep_before_next_pass(idle, Some(now + TimeDelta::seconds(40)), now),
        Duration::from_secs(40)
    );
    assert_eq!(
        sleep_before_next_pass(idle, Some(now + TimeDelta::hours(1)), now),
        idle
    );
}

#[test]
fn an_overdue_delivery_never_spins_the_loop() {
    let now = Utc.with_ymd_and_hms(2026, 11, 29, 3, 0, 0).unwrap();
    // A delivery the claim skipped, such as one still leased elsewhere, is already due.
    assert_eq!(
        sleep_before_next_pass(MAX_IDLE_POLL, Some(now - TimeDelta::seconds(30)), now),
        IDLE_POLL
    );
    assert_eq!(
        sleep_before_next_pass(IDLE_POLL, Some(now + TimeDelta::milliseconds(200)), now),
        IDLE_POLL
    );
}
