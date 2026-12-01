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

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_kept_quest_waited_on_is_not_walked_back_to_the_area() {
    // Blargerton, the Philter not there in 5C4F, recalled to his area "test2" 20 ms after.
    for keep in [true, false] {
        let (mut c, now) = passed_over(keep);
        let me = c.player.as_ref().unwrap().world_position();
        let (x, y) = (me.x + 40.0, me.y);
        let fight = &mut c.autoplay.config.fight;
        fight.enabled = true;
        fight.area = Some(crate::hunt::HuntArea {
            name: "the field".into(),
            shape: crate::hunt::Shape::Outline {
                points: vec![[x, y], [x + 30.0, y], [x + 30.0, y + 30.0], [x, y + 30.0]],
            },
        });
        let back = c.plan_now(now).has_goal("keep to the area") && c.autoplay_keep_to_area(now);
        assert_eq!(back, !keep, "kept {keep}");
    }
}
