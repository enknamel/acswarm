//! Quests kept (`Quests::keep_pursuing`): a stuck pursuit is waited on where the body stands.

use super::*;

/// The Necklace pursuit passed over, with quests kept or not.
fn passed_over(keep: bool) -> (Client, Instant) {
    let (mut c, line) = fetching(|at| PursuitStep::PickUp {
        wcid: 1,
        name: "a thing".into(),
        at,
    });
    c.autoplay.config.quests.keep_pursuing = keep;
    let now = Instant::now();
    c.hold_pursuit(&line.id, "no way to a thing".into(), now);
    c.pursuit[0].working = false;
    (c, now)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_kept_quest_passed_over_is_waited_on_where_it_stands_and_tried_again_soon() {
    let (mut c, now) = passed_over(true);
    assert_eq!(c.pursuit_retry(), KEEP_RETRY);
    let why = c.kept_waiting().expect("waited on");
    assert!(why.contains("no way to a thing"), "{why}");
    assert!(c.autoplay_grow(now), "the grow step stands still");
    assert!(
        c.autoplay.status.contains("quest kept"),
        "{}",
        c.autoplay.status
    );
    assert!(
        !c.traveling() && c.autoplay.growth.bound.is_none(),
        "set off"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_quest_not_kept_passed_over_is_left_for_ten_minutes() {
    let (c, _) = passed_over(false);
    assert_eq!(c.pursuit_retry(), PURSUIT_RETRY);
    assert_eq!(c.kept_waiting(), None);
}
