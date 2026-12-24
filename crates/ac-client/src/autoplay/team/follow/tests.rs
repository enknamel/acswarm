use glam::{Vec2, Vec3};

use super::*;
use crate::autoplay::Mate;
use crate::testkit;

/// The leader's own guid.
const LEADER: u32 = 0x5000_0002;
/// The Holtburg field, where every character here stands.
const HOLTBURG: u32 = 0xA9B4_0019;

#[test]
fn following_rows_are_rows_of_the_table() {
    for row in FOLLOW_ROWS {
        assert!(crate::steps::named(row).is_some(), "{row} is no STEPS row");
    }
}

#[test]
fn a_follower_strays_no_further_than_twice_its_distance() {
    assert_eq!(follow_break(4.0), 10.0);
    assert_eq!(follow_break(8.0), 16.0);
}

/// A leader called Verity, `away` metres east of the character.
fn leader_off(c: &Client, away: f32) -> Mate {
    let me = c.my_position().expect("on its feet");
    Mate {
        health: 1.0,
        world: me + Vec3::new(away, 0.0, 0.0),
        cell: HOLTBURG,
        leader: true,
        leads: true,
        ..testkit::mate(LEADER, "Verity")
    }
}

/// A level-20 character playing on its own in the Holtburg field, following a leader `away`
/// metres east.
fn following(away: f32) -> Client {
    following_over(testkit::no_data(), away)
}

/// [`following`] over `assets`: the game's, for a walk the region planner must hold.
fn following_over(assets: std::rc::Rc<ac_scene::Assets>, away: f32) -> Client {
    let mut c = testkit::character_of_level(assets, 20);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let leader = leader_off(&c, away);
    c.autoplay.team = testkit::view_of(vec![leader]);
    c
}

/// Where the leader stands on the map.
fn leader_xy(c: &Client) -> Vec2 {
    c.autoplay.team.mates[0].world.truncate()
}

/// Ticks of the rules, a tenth of a second apart from `now`.
fn ticks(c: &mut Client, now: Instant, n: u32) -> Instant {
    let mut t = now;
    for _ in 0..n {
        t += Duration::from_millis(100);
        c.tick_autoplay(t);
    }
    t
}

/// Whether the character still makes for `at`: a walk there, or a journey there under way.
fn makes_for(c: &Client, at: Vec2) -> bool {
    let walk = c
        .going
        .as_ref()
        .and_then(|g| g.goal.place())
        .is_some_and(|p| p.at.truncate().distance(at) < 0.5);
    let trip = c.traveling() && c.travel_goal_xy().is_some_and(|g| g.distance(at) < 0.5);
    walk || trip
}

#[test]
fn stopping_following_ends_the_walk_after_the_leader() {
    let mut c = following(30.0);
    let now = Instant::now();
    c.tick_autoplay(now);
    let at = leader_xy(&c);
    assert!(makes_for(&c, at), "it never set off after its leader");
    c.autoplay.config.team.follow = false;
    ticks(&mut c, now, 5);
    assert!(c.going.is_none(), "it walked on after it was stopped");
    assert!(!c.traveling());
}

#[test]
fn stopping_following_ends_the_journey_after_the_leader() {
    let mut c = following(400.0);
    let now = Instant::now();
    c.tick_autoplay(now);
    let at = leader_xy(&c);
    assert!(c.traveling(), "no journey after a leader 400 m off");
    assert!(makes_for(&c, at));
    c.autoplay.config.team.follow = false;
    ticks(&mut c, now, 5);
    assert!(!c.traveling(), "the journey after the leader went on");
    assert!(!makes_for(&c, at));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_stop_leaves_no_old_aim_behind_when_a_fight_broke_the_journey_off() {
    // The round-3 failure. A fight breaks the journey after a far leader off and puts it aside for
    // "resume the journey"; following, above that row, re-aims at the leader's new spot; the
    // player stops following. The copy put aside named where the leader had been, a stop keyed
    // on the new aim missed it, and the character set off for the old spot.
    let mut c = following_over(testkit::game_data(), 400.0);
    let now = Instant::now();
    c.tick_autoplay(now);
    let first = leader_xy(&c);
    assert!(c.traveling(), "no journey after a leader 400 m off");
    // A fight breaks it off, as `autoplay_fight_as` does.
    c.remember_journey();
    c.interrupt_travel("a fight");
    assert_eq!(
        c.autoplay.resume_trip, None,
        "following's own journey was put aside to be picked up again"
    );
    // The leader comes back nearer, and following re-aims at it.
    let me = c.my_position().expect("on its feet");
    c.autoplay.team.mates[0].world = me + Vec3::new(30.0, 0.0, 0.0);
    let t = ticks(&mut c, now, 1);
    assert!(makes_for(&c, leader_xy(&c)), "following did not re-aim");
    // Stopped: nothing makes for either spot, then or later.
    c.autoplay.config.team.follow = false;
    let t = ticks(&mut c, t, 1);
    assert!(
        c.going.is_none() && !c.traveling(),
        "it went on after the stop"
    );
    ticks(&mut c, t, 20);
    assert!(
        !makes_for(&c, first),
        "it set off for where the leader had been"
    );
    assert!(c.going.is_none() && !c.traveling());
}

#[test]
fn a_stop_with_autoplay_off_still_lets_the_leader_go() {
    // Played by hand the team rules still follow (`autoplay_by_hand`), and a stop reaches them.
    for away in [30.0, 400.0] {
        let mut c = following(away);
        c.autoplay.config.enabled = false;
        let now = Instant::now();
        c.tick_autoplay(now);
        let at = leader_xy(&c);
        assert!(makes_for(&c, at), "not following by hand at {away} m");
        c.autoplay.config.team.follow = false;
        ticks(&mut c, now, 3);
        assert!(!makes_for(&c, at), "it went on after the stop at {away} m");
    }
}

#[test]
fn every_way_following_ends_lets_the_leader_go() {
    // No switch but the follow switch is a stop's own, and the board ends it with no switch at all.
    for why in [
        "team off",
        "lead on",
        "made leader",
        "leader stops leading",
        "leader gone",
    ] {
        for away in [30.0, 400.0] {
            let mut c = following(away);
            let now = Instant::now();
            c.tick_autoplay(now);
            let at = leader_xy(&c);
            assert!(makes_for(&c, at), "not following at {away} m ({why})");
            match why {
                "team off" => c.autoplay.config.team.enabled = false,
                "lead on" => c.autoplay.config.team.lead = true,
                "made leader" => c.autoplay.team.leader = true,
                "leader stops leading" => c.autoplay.team.mates[0].leads = false,
                _ => c.autoplay.team.mates.clear(),
            }
            ticks(&mut c, now, 3);
            assert!(!makes_for(&c, at), "{why}: it went on at {away} m");
        }
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_another_goal_planted_after_following_outlives_the_stop() {
    // The slot is shared: looting, visits and town runs walk in it too. Following walked first,
    // and a walk by another owner took the slot from it; a stop ends following's only.
    let mut c = following_over(testkit::game_data(), 30.0);
    c.autoplay.config.enabled = false;
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(
        matches!(
            c.going.as_ref().map(|g| g.owner),
            Some(crate::Owner::Step(_))
        ),
        "following walked nowhere"
    );
    let me = c.my_position().expect("on its feet");
    let corpse = me + Vec3::new(0.0, 12.0, 0.0);
    let goal = crate::Goal::At {
        place: c.place_at(corpse),
        within: 1.0,
    };
    assert!(c.go(crate::Owner::Hand, goal, now).acting());
    c.autoplay.config.team.follow = false;
    c.tick_autoplay(now + Duration::from_millis(100));
    assert!(
        c.going.as_ref().and_then(|g| g.goal.place()).map(|p| p.at) == Some(corpse),
        "the stop took the walk to the corpse"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_leader_the_region_holds_is_walked_to_however_far() {
    // 150 m east, over the next block: a walk of following's own, not a journey.
    let mut c = following_over(testkit::game_data(), 150.0);
    c.autoplay.team.mates[0].cell = 0;
    c.tick_autoplay(Instant::now());
    assert!(
        matches!(
            c.going.as_ref().map(|g| g.owner),
            Some(crate::Owner::Step(row)) if FOLLOW_ROWS.contains(&row)
        ),
        "not walked: {:?}",
        c.going.as_ref().map(|g| g.owner)
    );
    assert!(!c.traveling(), "a journey after a leader the region holds");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_follower_with_no_walk_to_its_leader_is_refused_a_journey_too() {
    // The leader up on the Tusker ground's ledge (0x5C49), which no walk reaches: the follower is
    // told so on its first ask, and the journey it tries instead is refused as it sets off, its
    // first walk planned whole. Nothing walks at the wall. (Flying, the ledge is flown to.)
    let (mut c, ledge) = testkit::under_the_ledge(20);
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    c.autoplay.team = testkit::view_of(vec![Mate {
        health: 1.0,
        world: ledge.at,
        cell: ledge.cell,
        leader: true,
        leads: true,
        ..testkit::mate(LEADER, "Verity")
    }]);
    let now = Instant::now();
    assert!(!c.autoplay_follow(now, false), "it walks at the leader");
    assert!(!c.is_walking(), "the slot walks at the ledge");
    assert!(!c.traveling(), "a journey at the ledge");
    // Asked again, both refusals stand: nothing is planned.
    let plans = c.pathfinder.plans;
    assert!(!c.autoplay_follow(now + Duration::from_millis(100), false));
    assert!(!c.traveling());
    assert_eq!(c.pathfinder.plans, plans, "the walk was planned again");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_carried_by_another_row_is_claimed() {
    // Catch up sets off after a leader 400 m off; the follow row, running next, takes the journey
    // over, and its stretches are walked for "follow".
    let mut c = following_over(testkit::game_data(), 400.0);
    c.autoplay.running = Some("catch up");
    assert!(c.autoplay_follow(Instant::now(), true), "no catching up");
    assert_eq!(c.journey_row(), Some("catch up"));
    c.autoplay.running = Some("follow");
    assert!(c.autoplay_follow(Instant::now(), false), "no following");
    c.autoplay.running = None;
    assert_eq!(c.journey_row(), Some("follow"), "not claimed");
    let start = c.my_position().expect("on its feet");
    let t0 = Instant::now();
    for frame in 0..100 {
        let now = t0 + Duration::from_millis(50 * frame);
        c.tick_player(crate::player::Input::default(), 0.05, now);
    }
    let stretch = c.going.as_ref().filter(|g| g.journey).map(|g| g.owner);
    assert_eq!(stretch, Some(crate::Owner::Step("follow")));
    let moved = c.my_position().expect("on its feet").distance(start);
    assert!(moved > 10.0, "walked {moved:.1} m in 5 s");
}

#[test]
fn a_journey_another_goal_planned_after_following_outlives_the_stop() {
    // A town run's journey, say, planned over the one after the leader.
    let mut c = following(400.0);
    c.autoplay.config.enabled = false;
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(c.is_follow_journey(), "following planned no journey");
    let me = c.my_position().expect("on its feet").truncate();
    let counter = me + Vec2::new(0.0, 300.0);
    // Under way whatever the planner answers: offline it cannot route the first walk.
    c.travel_to(counter);
    assert!(makes_for(&c, counter), "no journey to the counter");
    c.autoplay.config.team.follow = false;
    c.tick_autoplay(now + Duration::from_millis(100));
    assert_eq!(c.autoplay.follow_trip, None, "the record outlived the stop");
    assert!(
        makes_for(&c, counter),
        "the stop took the journey to the counter"
    );
}

#[test]
fn a_flying_leader_past_a_walk_is_followed_by_a_journey_a_stop_ends() {
    // The slot plans a journey of its own past the region: following's for a stop.
    let mut c = following(400.0);
    c.autoplay.team.mates[0].flying = true;
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(
        c.is_follow_journey(),
        "the journey after a flying leader is not on the record"
    );
    c.autoplay.config.team.follow = false;
    ticks(&mut c, now, 2);
    assert!(!c.traveling(), "it flew on after the stop");
}

#[test]
fn a_member_chasing_its_leader_up_on_his_route_keeps_flying() {
    // Live 2026-12-19: hovering beside an escort who waited, each member had its flying turned
    // off 80 m up the moment he flew on by his route (his flight the route's, not free), and fell.
    let mut c = following(400.0);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.set_noclip(true);
    assert!(c.flies_freely(), "it may fly");
    c.autoplay.team.mates[0].flying = false;
    c.autoplay.team.mates[0].aloft = true;
    c.tick_autoplay(Instant::now());
    assert!(
        c.noclip(),
        "its flying was turned off under a leader in the air"
    );
    // Him on the ground, it lands as he did.
    c.autoplay.team.mates[0].aloft = false;
    c.tick_autoplay(Instant::now() + Duration::from_millis(100));
    assert!(!c.noclip(), "it flew on over a leader on the ground");
}

#[test]
fn a_death_on_the_way_after_the_leader_keeps_no_journey_for_afterwards() {
    // The recovery puts the journey under way at death aside to resume once it is done; following's
    // own is planned again by following, and kept it outlived a stop the same way.
    let mut c = following(400.0);
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(c.is_follow_journey(), "following planned no journey");
    // Dead, with an Endurance to draw a maximum from.
    c.world.stats.name = "Bryn".into();
    c.world.stats.attributes[1].base = 100;
    c.world.stats.vitals[0].current = 0;
    c.tick_autoplay(now + Duration::from_millis(100));
    assert_eq!(c.autoplay.step, Some("recover"));
    assert_eq!(
        c.autoplay.recovery.trip, None,
        "the journey after the leader was kept"
    );
}

#[test]
fn a_follower_does_not_walk_back_into_its_area_away_from_its_leader() {
    // Going with the leader: the hunting area limits what a follower fights, not where it goes, so
    // "keep to the area" (70) no longer outranks "follow" (50).
    let mut c = following(8.0);
    let me = c.my_position().expect("on its feet");
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "the north field".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![
                [me.x - 20.0, me.y + 100.0],
                [me.x + 20.0, me.y + 100.0],
                [me.x + 20.0, me.y + 140.0],
                [me.x - 20.0, me.y + 140.0],
            ],
        },
    });
    let now = Instant::now();
    c.tick_autoplay(now);
    assert_eq!(c.autoplay.step, Some("follow"));
    assert!(makes_for(&c, leader_xy(&c)), "it made for its area");
    // Beside its leader, it stands there.
    c.autoplay.team.mates[0].world = me + Vec3::new(2.0, 0.0, 0.0);
    ticks(&mut c, now, 3);
    assert!(
        c.going.is_none() && !c.traveling(),
        "it walked off to its area"
    );
}

/// A level-20 follower in the Holtburg field over the game data, hunting the Holtburg Dungeon with
/// town runs off; its leader stands in `cell`.
fn hunting_the_dungeon_led_from(cell: u32) -> Client {
    let mut c = testkit::character_of_level(testkit::game_data(), 20);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    c.autoplay.config.growth.town_runs = false;
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "the Holtburg Dungeon".into(),
        shape: crate::hunt::Shape::Dungeon {
            landblock: 0x01F6_0000,
            rooms: Vec::new(),
        },
    });
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let mut leader = leader_off(&c, 0.0);
    leader.cell = cell;
    leader.world = ac_world::landblock_origin(cell) + Vec3::new(96.7, -10.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![leader]);
    c
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_follower_goes_into_its_dungeon_after_a_leader_already_in_it() {
    // A party hunting a dungeon gets its followers in by "keep to the area" (70): following waits
    // outside a dungeon the leader stands in, so with the area stepped aside nobody went in.
    let mut c = hunting_the_dungeon_led_from(0x01F6_0289);
    let mut t = Instant::now();
    for n in 0..6 {
        t = ticks(&mut c, t, 1);
        assert_eq!(c.autoplay.step, Some("keep to the area"), "tick {n}");
    }
    assert_eq!(
        c.visiting(),
        Some("Holtburg Dungeon"),
        "the follower stayed outside its dungeon"
    );
    // A leader in some other dungeon is waited for outside, as before: the area does not lead.
    let mut c = hunting_the_dungeon_led_from(0x01F7_0105);
    ticks(&mut c, Instant::now(), 3);
    assert_ne!(c.autoplay.step, Some("keep to the area"));
    assert_eq!(c.visiting(), None, "it went into its own dungeon alone");
}

#[test]
fn a_journey_put_aside_before_following_is_not_taken_up_after_a_stop() {
    // A journey a fight broke off while the character played alone, then following switched on:
    // "follow" (50) has every tick while the leader is eight metres off, so "resume the journey"
    // (40) never sees the copy -- and after a stop it would have set off on it.
    let mut c = following(8.0);
    c.autoplay.config.team.enabled = false;
    let me = c.my_position().expect("on its feet").truncate();
    let away = me + Vec2::new(0.0, 300.0);
    c.travel_to(away);
    c.remember_journey();
    c.interrupt_travel("a fight");
    assert_eq!(
        c.autoplay.resume_trip.and_then(crate::Goal::place),
        Some(ac_world::Place::on_map(away)),
        "nothing was put aside"
    );
    c.autoplay.config.team.enabled = true;
    let now = Instant::now();
    let t = ticks(&mut c, now, 3);
    assert_eq!(c.autoplay.step, Some("follow"));
    assert_eq!(c.autoplay.resume_trip, None, "kept through following");
    c.autoplay.config.team.follow = false;
    ticks(&mut c, t, 5);
    assert!(
        !makes_for(&c, away),
        "it set off on the journey from before"
    );
}

#[test]
fn a_follower_takes_up_no_journey_of_its_own_beside_its_leader() {
    // One left from before it was led -- its own town run's, say -- is let go by "resume the
    // journey", not walked off on and not kept for after a stop.
    let mut c = following(2.0);
    let now = Instant::now();
    let t = ticks(&mut c, now, 1);
    let me = c.my_position().expect("on its feet").truncate();
    let away = me + Vec2::new(0.0, 300.0);
    c.autoplay.resume_trip = Some(crate::Goal::At {
        place: ac_world::Place::on_map(away),
        within: crate::travel::ARRIVE,
    });
    ticks(&mut c, t, 3);
    assert!(!makes_for(&c, away), "it set off on a journey of its own");
    assert_eq!(c.autoplay.resume_trip, None);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_broken_off_while_following_is_not_taken_up_after_a_stop() {
    // Nothing is put aside while led: a journey another planted -- a script's, say -- that a fight
    // breaks off while "follow" (50) has every tick would be walked off on once following stopped.
    let mut c = following_over(testkit::game_data(), 8.0);
    let t = ticks(&mut c, Instant::now(), 1);
    let me = c.my_position().expect("on its feet").truncate();
    let away = me + Vec2::new(0.0, 300.0);
    c.travel_to(away);
    assert!(makes_for(&c, away), "no journey to put aside");
    c.remember_journey();
    c.interrupt_travel("a fight");
    assert_eq!(c.autoplay.resume_trip, None, "put aside while led");
    let t = ticks(&mut c, t, 3);
    assert_eq!(c.autoplay.step, Some("follow"));
    c.autoplay.config.team.follow = false;
    ticks(&mut c, t, 5);
    assert!(
        !makes_for(&c, away),
        "it set off on the journey after the stop"
    );
}

#[test]
fn a_follower_back_from_the_dead_takes_up_no_trip_it_had() {
    // The recovery hands back the trip under way at death once it is done. Led, none is taken up,
    // and none is left for "resume the journey" to walk off on after a stop.
    let mut c = following(8.0);
    let t = ticks(&mut c, Instant::now(), 1);
    let me = c.my_position().expect("on its feet").truncate();
    let away = me + Vec2::new(0.0, 300.0);
    // Landed at the lifestone with no death spot to go back to: the next step finishes.
    let rec = &mut c.autoplay.recovery;
    rec.phase = crate::recovery::Phase::Landed;
    rec.since = t;
    rec.trip = Some(crate::Goal::At {
        place: ac_world::Place::on_map(away),
        within: crate::travel::ARRIVE,
    });
    let t = ticks(&mut c, t + Duration::from_secs(5), 1);
    assert!(!c.autoplay.recovery.active(), "the recovery did not finish");
    assert_eq!(c.autoplay.resume_trip, None, "the trip was handed back");
    let t = ticks(&mut c, t, 3);
    c.autoplay.config.team.follow = false;
    ticks(&mut c, t, 5);
    assert!(
        !makes_for(&c, away),
        "it set off on the trip from before its death"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_follower_in_a_dungeon_keeps_to_its_leader_rather_than_exploring() {
    // Where the Holtburg Dungeon's portal drops a character, with rooms to walk: alone it explores,
    // following it stays beside its leader.
    let mut c = testkit::standing_at(0x01F6_0289, Vec3::new(96.7, -10.0, 0.0));
    c.world.player_guid = Some(testkit::ME);
    c.world.stats.level = 10;
    c.autoplay.config.enabled = true;
    let now = Instant::now();
    c.tick_autoplay(now);
    assert_eq!(c.autoplay.step, Some("explore"), "alone it did not explore");
    let mut c = testkit::standing_at(0x01F6_0289, Vec3::new(96.7, -10.0, 0.0));
    c.world.player_guid = Some(testkit::ME);
    c.world.stats.level = 10;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let mut leader = leader_off(&c, 2.0);
    leader.cell = 0x01F6_0289;
    c.autoplay.team = testkit::view_of(vec![leader]);
    ticks(&mut c, now, 3);
    assert_ne!(c.autoplay.step, Some("explore"));
    assert!(
        c.going.is_none() && !c.traveling(),
        "it walked off to a room"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_leader_on_the_floor_above_is_walked_up_to_not_stood_under() {
    // The jeweler's deck at F682 stands 11.5 m over the ground below it, the same spot on the map:
    // a leader up there is not beside a follower standing under it.
    let t = crate::walk_trial::named(
        20,
        "under the F682 deck",
        Vec3::new(47_313.9, 24_988.56, 51.93),
        0xF682_001A,
        Vec3::new(47_313.904, 24_988.559, 63.4465),
    );
    let mut c = crate::walk_trial::standing_at(20, &t);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let leader = Mate {
        health: 1.0,
        world: t.goal,
        cell: t.goal_cell,
        leader: true,
        leads: true,
        ..testkit::mate(LEADER, "Verity")
    };
    c.autoplay.team = testkit::view_of(vec![leader]);
    let t0 = Instant::now();
    c.tick_autoplay(t0);
    assert!(c.going.is_some(), "it stood under its leader");
    let dt = Duration::from_millis(50);
    let mut now = t0;
    // Ticked a while past arriving: it stays up beside its leader.
    while now < t0 + Duration::from_secs(40) {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let me = c.my_position().expect("on its feet");
    assert!(
        crate::body::server_walk::reached(me, t.goal, 4.0),
        "not up beside its leader: at {me}, the leader at {}",
        t.goal
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_squad_goes_into_the_dungeon_after_its_escort() {
    // Rule 3 (docs/squad-design.md section 9): an escort clears its dungeon with its squad behind
    // it, so its followers take the portal in; any other leader indoors elsewhere is waited for.
    let follower = |role| {
        let mut c = following_over(testkit::game_data(), 0.0);
        let leader = &mut c.autoplay.team.mates[0];
        leader.role = role;
        leader.cell = 0x01F6_0289;
        leader.world = ac_world::landblock_origin(0x01F6_0289) + Vec3::new(96.7, -10.0, 0.0);
        c
    };
    let mut c = follower(crate::autoplay::Role::Escort);
    ticks(&mut c, Instant::now(), 3);
    assert_eq!(
        c.visiting(),
        Some("Holtburg Dungeon"),
        "{}",
        c.autoplay.status
    );
    let mut c = follower(crate::autoplay::Role::Fighter);
    ticks(&mut c, Instant::now(), 3);
    assert_eq!(c.visiting(), None, "it went in after a fighter");
    // Left four portals behind (live: at the Holtburg lifestone, he through his summoned portal
    // into the Singularity Bore), it is not sent alone: it holds for him.
    let mut c = follower(crate::autoplay::Role::Escort);
    let leader = &mut c.autoplay.team.mates[0];
    leader.cell = 0x0291_0352;
    leader.world = ac_world::landblock_origin(0x0291_0352) + Vec3::new(210.0, -120.0, 6.0);
    ticks(&mut c, Instant::now(), 3);
    assert_eq!(c.visiting(), None, "sent alone to the Bore's door");
    assert!(!c.traveling(), "{}", c.autoplay.status);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_squad_left_in_the_town_network_takes_its_portal_after_its_escort() {
    // Its escort through the Town Network's Facility Hub portal ahead of it: no mouth in the open
    // leads there, so the portal on from the hub it stands in is taken, never waited under.
    let mut c = following_over(testkit::game_data(), 0.0);
    testkit::stand(&mut c, 0x0007_0135, Vec3::new(56.7, -97.7, 0.0));
    let leader = &mut c.autoplay.team.mates[0];
    leader.role = crate::autoplay::Role::Escort;
    leader.cell = 0x8A02_0212;
    leader.world = ac_world::landblock_origin(0x8A02_0212) + Vec3::new(58.6, -89.9, 6.0);
    ticks(&mut c, Instant::now(), 3);
    assert_eq!(
        c.visiting(),
        Some("Portal to Facility Hub"),
        "{}",
        c.autoplay.status
    );
}

#[test]
fn a_leader_beside_it_when_its_row_was_heard_is_not_caught_up_with() {
    // Running beside its leader at 30 m/s, a row a board round old (500 ms) says the leader 12 m
    // back: measured against where it stood when the row was heard, the leader is 3 m off.
    let t0 = Instant::now();
    let mut c = following(3.0);
    c.keep_trail(t0);
    c.autoplay.team.mates[0].heard = Some(t0);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(99.0, 84.0, 94.0));
    let t1 = t0 + Duration::from_millis(500);
    c.keep_trail(t1);
    assert!(
        !c.autoplay_follow(t1, true),
        "caught up with a leader beside it"
    );
}

#[test]
fn a_leader_played_here_is_seen_where_his_body_stands_not_where_he_was_said() {
    // His board row is up to a round (500 ms) old and the server's relay of him (UpdatePosition)
    // a 250 ms report behind: at the one run rate 15 m and 7.5 m. Played here, his own body says.
    let mut c = following(30.0);
    let mut him = testkit::character_of_level(testkit::no_data(), 20);
    testkit::stand(&mut him, HOLTBURG, Vec3::new(120.0, 90.0, 94.0));
    him.world.player_guid = Some(LEADER);
    let said = c.autoplay.team.mates[0].clone();
    // The server last put him back where the row says.
    let o = ac_world::WorldObject {
        position: Some(ac_world::object::Position {
            cell: HOLTBURG,
            local: said.world - ac_world::landblock_origin(HOLTBURG),
            rotation: glam::Quat::IDENTITY,
        }),
        ..testkit::creature(LEADER, "Verity")
    };
    c.world.objects.insert(LEADER, o);
    let mut seen = said.clone();
    seen.see_live(&him, Instant::now(), true);
    let body = him.my_position().unwrap();
    assert_eq!(seen.world, body, "read off the row, {}", said.world);
    let goal = c.mate_goal(&seen, 4.0);
    assert_eq!(goal.place().map(|p| p.at), Some(body), "{goal:?}");
}

#[test]
fn a_squad_holds_where_it_is_while_its_escort_clears_ahead() {
    // Rule 6 (docs/squad-design.md section 9): the escort fighting (his word), its squad stands at
    // the last spot cleared, catch up and follow both; with the fight over it follows again.
    let mut c = following(30.0);
    c.autoplay.team.mates[0].role = crate::autoplay::Role::Escort;
    c.autoplay.team.mates[0].target = Some(0x8000_0001);
    c.autoplay.team.mates[0].squad.fighting = true;
    let now = Instant::now();
    assert!(c.autoplay_follow(now, true), "catch up let go");
    assert!(c.autoplay_follow(now, false), "follow let go");
    assert!(!c.is_walking(), "it walked into the fight");
    assert!(
        c.autoplay.status.contains("holding"),
        "{}",
        c.autoplay.status
    );
    c.autoplay.team.mates[0].target = None;
    c.autoplay.team.mates[0].squad.fighting = false;
    c.autoplay_follow(now, false);
    assert!(
        !c.autoplay.status.contains("holding"),
        "{}",
        c.autoplay.status
    );
    // A fighter's followers go with it into its fight, as before.
    let mut c = following(30.0);
    c.autoplay.team.mates[0].target = Some(0x8000_0001);
    c.autoplay_follow(now, false);
    assert!(
        !c.autoplay.status.contains("holding"),
        "{}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_leader_on_a_hillside_too_steep_to_stand_is_followed_to_its_foot() {
    // The hillside at 2A920008, on the road to Lord Marsan's Log Book, is too steep to stand
    // (rise 1.67): a leader slid 5 m up it is followed to its foot, within 4 m.
    let start = Vec3::new(8071.87, 28160.19, 30.0);
    let t = crate::walk_trial::Trial {
        name: "the hillside by the Log Book".into(),
        start,
        start_cell: 0x2A92_0006,
        goal: Vec3::new(8086.67, 28215.41, 34.99),
        goal_cell: 0x2A92_0008,
        stop: 4.0,
        limit: 60.0,
    };
    let mut c = crate::walk_trial::standing_at(5, &t);
    let (planned, _) = crate::walk_trial::plan_first(&mut c, &t);
    assert!(planned.is_ok(), "{planned:?}");
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let leader = Mate {
        health: 1.0,
        world: t.goal,
        cell: t.goal_cell,
        leader: true,
        leads: true,
        ..testkit::mate(LEADER, "Sqd Lead")
    };
    c.autoplay.team = testkit::view_of(vec![leader]);
    let t0 = Instant::now();
    let dt = Duration::from_millis(50);
    let mut now = t0;
    while now < t0 + Duration::from_secs(30) {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let me = c.my_position().expect("on its feet");
    assert!(!c.autoplay.lost_leader, "it found no way to its leader");
    let flat = (me - t.goal).truncate().length();
    assert!(
        flat <= 4.0,
        "at {me}, {flat:.1} m from the leader at {}",
        t.goal
    );
}

/// What `c` says of itself on the board every round (`ac_plugin::team`): the fields an escort
/// and its squad read of each other.
fn said_on_board(c: &Client, session: usize) -> Mate {
    let pl = c.player.as_ref().expect("on its feet");
    let cfg = &c.autoplay.config.team;
    Mate {
        name: c.world.stats.name.clone(),
        guid: c.world.player_guid.unwrap_or(0),
        session,
        world: pl.world_position(),
        health: 1.0,
        role: cfg.role,
        leads: cfg.lead,
        following: cfg.enabled && cfg.follow && !cfg.lead,
        flying: c.flies_freely(),
        aloft: c.noclip(),
        cell: pl.cell,
        level: c.world.stats.level,
        autoplay: c.autoplay.config.enabled,
        on_its_way: c.on_its_way(),
        squad: c.squad_word(),
        ..Default::default()
    }
}

/// `c` carried to the exit of `portal` once it touches the mouth, as the server carries anyone who
/// walks into one (`Portal.cs:103`), its teleport stamped at `now`; whether it was.
fn carried_through(c: &mut Client, portal: &Step, now: Instant) -> bool {
    let Step::Portal { mouth, exit, .. } = portal else {
        return false;
    };
    let me = c.my_position().expect("on its feet");
    let d = me - mouth.at;
    if d.truncate().length() > 1.0 || d.z.abs() > crate::SAME_FLOOR {
        return false;
    }
    testkit::stand(
        c,
        exit.cell,
        exit.at - ac_world::landblock_origin(exit.cell),
    );
    c.steering.reset();
    c.teleported_at = Some(now);
    true
}

/// Metres from `p` to the polyline `trail` on the flat.
fn off_trail(p: Vec2, trail: &[Vec2]) -> f32 {
    let seg = |a: Vec2, b: Vec2| {
        let ab = b - a;
        let t = if ab.length_squared() > 1e-6 {
            ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a + ab * t).distance(p)
    };
    match trail {
        [] => f32::INFINITY,
        [one] => one.distance(p),
        _ => trail
            .windows(2)
            .map(|w| seg(w[0], w[1]))
            .fold(f32::INFINITY, f32::min),
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_squad_walks_its_escorts_route_through_his_portal_at_the_one_pace() {
    through_his_portal(false, false);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_squad_and_its_escort_take_his_portal_to_an_errand_flying_high_over_its_walks() {
    // The user (2026-11-25): always the planner's route, flown above the ground for safety; flown
    // straight 12 km from the Tamian note to Astara, they took three times its 400 s.
    through_his_portal(true, false);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_that_waited_aloft_flies_on_at_its_height() {
    // Live 2026-12-18: after a wait for the squad he flew on with his flight no route's, sank to
    // the ground and ran it, 20 m ahead of a squad taking off: 68 waits in 15 minutes.
    through_his_portal(true, true);
}

/// The squad after its escort through his portal to an errand past it, on foot at his pace and
/// never waited for (`may_fly` false: a server's rules refuse flying); flying, the same route
/// flown high over its walks. `held_up`: the squad is set 40 m back once he is up, and he waits.
fn through_his_portal(may_fly: bool, held_up: bool) {
    // Live, the road east of 0xA360 to the South Uzis Villas portal at the one run rate (30 m/s):
    // chasing his position, a board round old, the squad fell 17-23 m back every few seconds and
    // he waited each time. On his own route, read off his body each tick, it keeps its distance.
    let assets = testkit::game_data();
    // Held up: out of the Tamian note's exit (0xA9540018), 2.3 km short of his portal.
    let start = match held_up {
        true => Vec3::new(32503.75, 16297.7, 0.0),
        false => Vec3::new(31302.0, 18519.0, 0.0),
    };
    let offsets = [(-2.0, 1.5), (-2.5, -1.5), (1.0, 2.5), (-3.5, 0.0)];
    let mut squad: Vec<Client> = Vec::new();
    for i in 0..=offsets.len() {
        let (dx, dy) = if i == 0 { (0.0, 0.0) } else { offsets[i - 1] };
        let at = start + Vec3::new(dx, dy, 500.0);
        let block = crate::player::block_of(at);
        let cell = ac_world::outdoor_cell(block, at - ac_world::landblock_origin(block));
        let mut c = testkit::character_of_level(assets.clone(), if i == 0 { 120 } else { 40 });
        if !may_fly {
            c.movement_rules = crate::player::MovementRules::ServerSafe;
        }
        testkit::stand(&mut c, cell, at - ac_world::landblock_origin(cell));
        let (at, cell) = crate::walk_trial::on_floor(&mut c, at);
        testkit::stand(&mut c, cell, at - ac_world::landblock_origin(cell));
        c.world.player_guid = Some(0x5000_0010 + i as u32);
        c.world.stats.name = if i == 0 {
            "Escort".into()
        } else {
            format!("Squad {i}")
        };
        c.autoplay.config.enabled = true;
        let team = &mut c.autoplay.config.team;
        team.enabled = true;
        team.follow = i > 0;
        team.lead = i == 0;
        if i == 0 {
            team.role = crate::autoplay::Role::Escort;
            team.jobs = Vec::new();
        }
        squad.push(c);
    }
    let keep = squad[1].autoplay.config.team.follow_distance;
    // Past the portal (exit 0xA4540005), round a 38 degree turn south-west of it.
    let past = match held_up {
        true => Vec3::new(38461.65, 26946.56, 560.0),
        false => Vec3::new(31508.8 - 60.0, 16225.5 - 30.0, 560.0),
    };
    let (at, cell) = {
        let block = crate::player::block_of(past);
        let local = past - ac_world::landblock_origin(block);
        let mut c = testkit::standing_in_the_field(5, ac_world::outdoor_cell(block, local), local);
        crate::walk_trial::on_floor(&mut c, past)
    };
    let errand = super::super::escort::JobPlace {
        cell,
        at,
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
        hide: false,
    };
    let quest = (ac_world::quests::all().iter())
        .find(|q| !q.timer.is_empty())
        .expect("a timed quest")
        .id
        .to_string();
    let names = squad[1..]
        .iter()
        .map(|c| c.world.stats.name.clone())
        .collect();
    squad[0].autoplay.job = Some(super::super::escort::EscortJob {
        quest,
        squad: names,
        stage: super::super::escort::JobStage::Work,
    });
    let t0 = Instant::now();
    let dt = Duration::from_millis(50);
    // The board: each says its row every 500 ms, a frame apart (`ac_plugin::team`).
    let said = |c: &Client, i: usize, at: Instant| {
        let mut row = said_on_board(c, i);
        if i > 0 {
            row.squad.sworn = true;
            row.squad.errand = Some(errand.clone());
        }
        (at, row)
    };
    let mut board: Vec<(Instant, Mate)> = (squad.iter().enumerate())
        .map(|(i, c)| said(c, i, t0 + Duration::from_millis(50 * i as u64)))
        .collect();
    // The controller speaks before anyone sets off: his first word assigns each member (`assign`).
    squad[0].autoplay.team = testkit::view_of(board[1..].iter().map(|(_, m)| m.clone()).collect());
    squad[0].autoplay.team.leader = true;
    board[0] = said(&squad[0], 0, t0);
    // His walked trail on each side of his portal, and each member's side.
    let mut trails: Vec<Vec<Vec2>> = vec![vec![squad[0].my_position().unwrap().truncate()]];
    let mut sides = vec![0usize; squad.len()];
    // Whether each has joined his route from where it stood: within a waypoint's reach of it.
    let mut joined = vec![false; squad.len()];
    let (mut waits, mut fetched, mut worst_gap, mut worst_off) =
        (0, false, (0.0f32, String::new()), (0.0f32, String::new()));
    let mut was_waiting = false;
    let mut portal: Option<Step> = None;
    // His highest on the way to his portal.
    let mut high = f32::MIN;
    // Held up: when the squad was set back, and his lowest on his side of the portal after it.
    let (mut set_back, mut low_after) = (None, f32::MAX);
    // Held up: the first member seen with its flying off well above the ground it set off from.
    let mut dropped: Option<String> = None;
    let ground = squad[1].my_position().unwrap().z;
    let mut now = t0;
    let secs = match (held_up, may_fly) {
        (true, _) => 40,
        (_, true) => 150,
        (_, false) => 60,
    };
    while now < t0 + Duration::from_secs(secs) {
        now += dt;
        for (i, c) in squad.iter().enumerate() {
            if now >= board[i].0 + Duration::from_millis(500) {
                board[i] = said(c, i, now);
            }
        }
        for i in 0..squad.len() {
            // The others as the plugin shows them: their rows, each seen where its body stands.
            let mut mates: Vec<Mate> = Vec::new();
            for (j, (_, row)) in board.iter().enumerate().filter(|(j, _)| *j != i) {
                let mut m = Mate {
                    leader: j == 0,
                    ..row.clone()
                };
                m.see_live(&squad[j], now, j == 0);
                // A member's errand is the test's to say: these have no pursuit of their own.
                m.squad.errand = row.squad.errand.clone();
                mates.push(m);
            }
            let c = &mut squad[i];
            let mut view = testkit::view_of(mates);
            view.leader = i == 0;
            view.settled = true;
            view.me = Some(board[i].1.clone());
            c.autoplay.team = view;
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
            if i == 0 {
                let step = c.travel_step().filter(|s| matches!(s, Step::Portal { .. }));
                portal = step.cloned().or(portal);
            }
            let through = portal.as_ref().is_some_and(|p| carried_through(c, p, now));
            if through {
                sides[i] += 1;
                if i == 0 {
                    trails.push(Vec::new());
                }
            }
            c.pathfinder.settle(Duration::from_secs(5));
        }
        let secs = (now - t0).as_secs_f32();
        if sides[0] == 0 {
            high = high.max(squad[0].my_position().unwrap().z);
        }
        if held_up && set_back.is_none() && secs >= 12.0 {
            for c in squad.iter_mut().skip(1) {
                // Moved as it flies: its flying and its walk are kept.
                c.player.as_mut().unwrap().local += Vec3::new(30.0, 30.0, 0.0);
            }
            set_back = Some(squad[0].my_position().unwrap());
        }
        // Till he is well on from where he waited: his flight down to his portal is the route's.
        if let Some(waited) = set_back.filter(|_| sides[0] == 0) {
            let at = squad[0].my_position().unwrap();
            if at.truncate().distance(waited.truncate()) < 300.0 {
                low_after = low_after.min(at.z);
            }
        }
        for c in squad
            .iter()
            .skip(1)
            .filter(|_| set_back.is_some() && sides[0] == 0)
        {
            let over = c.my_position().unwrap().z - ground;
            if dropped.is_none() && !c.noclip() && over > 30.0 {
                let (who, doing) = (&c.world.stats.name, &c.autoplay.status);
                dropped = Some(format!("{who} {over:.0} m up at {secs:.2}s ({doing})"));
            }
        }
        let waiting = squad[0].autoplay.status.starts_with("waiting for");
        if waiting && !was_waiting {
            waits += 1;
        }
        was_waiting = waiting;
        let job = &squad[0].autoplay.job.as_ref().unwrap().stage;
        fetched |= matches!(job, super::super::escort::JobStage::Fetch { .. });
        let him = squad[0].my_position().unwrap().truncate();
        trails[sides[0]].push(him);
        for (i, c) in squad.iter().enumerate().skip(1) {
            // At the errand: out of reach above it, or sent down to it (docs/squad-design.md 11).
            let sent = matches!(
                c.assignment(),
                Some(super::super::assign::Assignment::Errand { .. })
            );
            if c.autoplay.hover.is_some() || sent {
                continue;
            }
            let me = c.my_position().unwrap().truncate();
            // Through the portal ahead of him, on its own way to the errand he sends it to: on no
            // side of his trail yet.
            let Some(trail) = trails.get(sides[i]) else {
                continue;
            };
            // Along his way: to him on his side of the portal, else to the mouth and from the exit.
            let gap = if sides[i] == sides[0] {
                me.distance(him)
            } else {
                me.distance(*trail.last().unwrap()) + trails[sides[0]][0].distance(him)
            };
            let off = off_trail(me, trail);
            joined[i] |= off <= ac_nav::steering::ARRIVE;
            let off = if joined[i] { off } else { 0.0 };
            let who = format!("{} at {secs:.2}s", c.world.stats.name);
            if gap > worst_gap.0 {
                worst_gap = (gap, who.clone());
            }
            if off > worst_off.0 {
                worst_off = (off, who);
            }
        }
    }
    if held_up {
        let waited = set_back.expect("the squad was set back");
        assert_eq!(waits, 1, "he waited for the squad set back, once");
        let sank = waited.z - low_after;
        assert!(sank < 5.0, "he sank {sank:.0} m after his wait at {waited}");
        assert_eq!(dropped, None, "a member stopped flying in the air");
        return;
    }
    let him = squad[0].my_position().unwrap();
    assert!(
        him.truncate().distance(errand.at.truncate()) < 10.0,
        "the escort stands at {him}, short of {} ({})",
        errand.at,
        squad[0].autoplay.status
    );
    assert!(!fetched, "he went back for one");
    if may_fly {
        // The planner's route, his portal taken, its walk flown out of every creature's reach.
        assert_eq!(sides[0], 1, "he did not take his portal");
        let ground = squad[0]
            .travel_terrain()
            .unwrap()
            .0
            .height_at(start.truncate());
        let over = high - ground;
        assert!(over > 70.0, "flew {over:.0} m over the ground");
        // No pursuit of their own here: each comes to him at it, flying.
        for c in &squad[1..] {
            let at = c.my_position().unwrap();
            let off = at.truncate().distance(errand.at.truncate());
            let name = &c.world.stats.name;
            assert!(off < 30.0, "{name} at {at}: {}", c.autoplay.status);
        }
    }
    // One journey for the whole party, flown or not (the user, 2026-12-01): his route, his portal.
    assert_eq!(
        sides,
        vec![1; squad.len()],
        "not all went through his portal"
    );
    assert_eq!(waits, 0, "he waited {waits} times; worst {worst_gap:?}");
    let margin = 2.0;
    // Flown, its climbs and descents are his within the follow break, never broken off him.
    let most = match may_fly {
        true => crate::autoplay::follow_break(keep),
        false => keep + margin,
    };
    assert!(worst_gap.0 <= most, "{worst_gap:?} behind him");
    assert!(worst_off.0 <= margin, "{worst_off:?} off his route");
    assert!(
        joined.iter().skip(1).all(|j| *j),
        "not all joined his route: {joined:?}"
    );
}

/// A recall step landing at `exit` in the Holtburg field (`local` there).
fn recall_to(spell: u32, local: Vec3) -> Recall {
    Recall {
        spell,
        name: format!("spell {spell}"),
        exit: Place {
            at: ac_world::landblock_origin(HOLTBURG) + local,
            cell: HOLTBURG,
        },
    }
}

/// `c`'s lifestone (its sanctuary, where /lifestone lands) at `local` in the Holtburg field.
fn attuned_at(c: &mut Client, local: Vec3) {
    let p = ac_world::object::Position {
        cell: HOLTBURG,
        local,
        rotation: glam::Quat::IDENTITY,
    };
    c.world
        .stats
        .set_recall_position(ac_world::recalls::position_type::SANCTUARY, p);
}

#[test]
fn a_followed_leader_plans_only_the_recalls_its_followers_can_take_after_it() {
    // Live, Blargerton cast Lifestone Sending 18 km to Holtburg on the way to the squad's job;
    // none of them could, and each ran its own 5 minute way round after him.
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.lead = true;
    let stone = Vec3::new(84.0, 7.0, 94.0);
    let sending = recall_to(ac_world::recalls::spell::LIFESTONE_SENDING, stone);
    let elsewhere = recall_to(2645, Vec3::new(20.0, 150.0, 94.0));
    let mine = vec![sending.clone(), elsewhere.clone()];
    let follower = |recalls: Option<Vec<Recall>>| Mate {
        following: true,
        live: recalls.map(|recalls| Live {
            recalls,
            ..Default::default()
        }),
        ..testkit::mate(0x5000_0003, "Squad A")
    };
    // Its own /lifestone lands at the same stone, a few metres off where his does.
    let free = ac_world::recalls::spell::FREE_LIFESTONE;
    let own = recall_to(free, stone + Vec3::new(3.0, 2.0, 0.0));
    c.autoplay.team = testkit::view_of(vec![follower(Some(vec![own]))]);
    c.autoplay.team.leader = true;
    let (recalls, _) = c.followable_hops(mine.clone(), Vec::new());
    assert_eq!(recalls, vec![sending], "only the stone they share");
    // One heard only on the board, its ways unknown, follows him through none.
    c.autoplay.team = testkit::view_of(vec![follower(None)]);
    c.autoplay.team.leader = true;
    let (recalls, _) = c.followable_hops(mine.clone(), Vec::new());
    assert!(recalls.is_empty(), "{recalls:?}");
    // Followed by nobody, all of his own.
    c.autoplay.team = testkit::view_of(Vec::new());
    c.autoplay.team.leader = true;
    let (recalls, _) = c.followable_hops(mine.clone(), Vec::new());
    assert_eq!(recalls, mine);
}

#[test]
fn a_followed_leader_plans_the_summon_of_his_tied_portal_where_its_portal_takes_them_all() {
    // Blargerton, tied to the Singularity Bore, flew the squad the whole way round: a portal he
    // summons stands for every one of them, as none of his recalls does.
    let mut c = testkit::character_of_level(testkit::no_data(), 129);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.lead = true;
    let bore = (ac_world::portals::all().iter())
        .find(|p| p.name == "Singularity Bore" && p.min_level == 50)
        .expect("the Bore's portal");
    let exit = Place {
        at: bore.to,
        cell: bore.to_cell,
    };
    let summon = Recall {
        spell: 1637,
        name: "Summon Primary Portal III".into(),
        exit,
    };
    let recall = Recall {
        spell: ac_world::recalls::spell::PRIMARY_PORTAL_RECALL,
        name: "Primary Portal Recall".into(),
        exit,
    };
    let follower = |level: i32| Mate {
        following: true,
        level,
        live: Some(Live::default()),
        ..testkit::mate(0x5000_0003, "Squad A")
    };
    c.autoplay.team = testkit::view_of(vec![follower(57)]);
    c.autoplay.team.leader = true;
    let mine = vec![summon.clone(), recall];
    let (recalls, _) = c.followable_hops(mine.clone(), Vec::new());
    assert_eq!(recalls, vec![summon.clone()], "the summon, not his recall");
    // Under the portal's own level (50) one of them is turned away: no summon.
    c.autoplay.team = testkit::view_of(vec![follower(57), follower(40)]);
    c.autoplay.team.leader = true;
    let (recalls, _) = c.followable_hops(mine, Vec::new());
    assert!(recalls.is_empty(), "{recalls:?}");
    // And one led takes the step as it is: his portal, used.
    let step = Step::Recall {
        spell: summon.spell,
        name: summon.name,
        exit,
    };
    assert_eq!(c.own_hop(&step), Some(step));
}

#[test]
fn a_follower_hovering_over_its_leader_takes_his_summon_as_its_hop() {
    // Squad C, live: gathered 80 m over Blargerton, it was no party to his summon, and he waited.
    let mut c = following(3.0);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 174.0));
    let hop = Step::Recall {
        spell: 157,
        name: "Summon Primary Portal I".into(),
        exit: Place {
            at: Vec3::ZERO,
            cell: 0x0291_0100,
        },
    };
    c.autoplay.team.mates[0].live = Some(Live {
        hop: Some(hop.clone()),
        ..Default::default()
    });
    ticks(&mut c, Instant::now(), 3);
    let step = c.travel_trip().map(|t| t.steps[0].clone());
    assert_eq!(step, Some(hop));
}

#[test]
fn a_follower_beside_its_leader_casts_its_own_recall_with_his_and_waits_where_it_lands() {
    let stone = Vec3::new(84.0, 7.0, 94.0);
    let his = recall_to(ac_world::recalls::spell::LIFESTONE_SENDING, stone);
    let hop = Step::Recall {
        spell: his.spell,
        name: his.name.clone(),
        exit: his.exit,
    };
    let casting = |c: &mut Client| {
        c.autoplay.team.mates[0].live = Some(Live {
            hop: Some(hop.clone()),
            ..Default::default()
        });
    };
    // Attuned elsewhere, it has no recall landing with his: it casts nothing.
    let mut c = following(3.0);
    attuned_at(&mut c, Vec3::new(20.0, 150.0, 94.0));
    casting(&mut c);
    let now = ticks(&mut c, Instant::now(), 3);
    assert!(c.travel_step().is_none(), "{:?}", c.travel_step());
    // Attuned at his stone: its own /lifestone, begun as he casts.
    let mut c = following(3.0);
    attuned_at(&mut c, stone + Vec3::new(3.0, 2.0, 0.0));
    casting(&mut c);
    let now = ticks(&mut c, now, 3);
    let step = c.travel_trip().map(|t| t.steps[0].clone());
    let free = ac_world::recalls::spell::FREE_LIFESTONE;
    assert!(
        matches!(step, Some(Step::Recall { spell, .. }) if spell == free),
        "{step:?}"
    );
    // Landed before him (his spell still in the air), it walks nowhere: not back to him.
    c.cancel_travel();
    testkit::stand(&mut c, HOLTBURG, stone + Vec3::new(3.0, 2.0, 0.0));
    c.teleported_at = Some(now);
    let now = ticks(&mut c, now, 5);
    assert!(
        c.going.is_none() && !c.traveling(),
        "{:?}",
        c.going.as_ref().map(|g| &g.goal)
    );
    // He lands: his way on starts there.
    let at = c.my_position().unwrap() + Vec3::new(2.0, 0.0, 0.0);
    let him = &mut c.autoplay.team.mates[0];
    him.world = at;
    him.live = Some(Live {
        teleported_at: Some(now),
        ..Default::default()
    });
    ticks(&mut c, now, 2);
    let track = c.autoplay.lead_track.as_ref().expect("his route");
    assert_eq!(track.stretches.len(), 1, "{:?}", track.stretches);
    let first = track.stretches[0].points.first().map(|w| w.place.at);
    assert!(first.is_some_and(|p| p.distance(at) < 1.0), "{first:?}");
}

#[test]
fn a_leader_held_in_the_air_ends_his_route_with_a_flown_leg_to_him() {
    // Waiting for a member up there, he hovers where his course was put down: the route to him is
    // flown, or a follower walking it is brought down under him and never counts itself with him.
    let start = Vec3::new(84.0, 84.0, 94.0);
    let up = start + Vec3::new(0.0, 0.0, 30.0);
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.cell = 0xA9B4_0019;
    him.world = start;
    let course = super::super::view::LiveCourse {
        planned: Instant::now(),
        start,
        waypoints: vec![point(
            Place {
                at: up,
                cell: him.cell,
            },
            EdgeKind::Fly,
        )],
        next: 1,
    };
    let mut live = Live {
        course: Some(course),
        aloft: true,
        ..Default::default()
    };
    let mut track = LeadTrack::of(&him, &live);
    track.see(&him, &live);
    // Up 30 m at its end, his course put down: he hovers there.
    him.world = up;
    live.course = None;
    track.see(&him, &live);
    let last = track
        .stretches
        .back()
        .and_then(|s| s.points.last())
        .copied();
    let last = last.expect("a point where he hovers");
    assert_eq!(last.place.at, up);
    assert_eq!(last.kind, EdgeKind::Fly, "walked to him in the air");
}

#[test]
fn a_follower_on_its_leaders_route_keeps_to_it_however_far_behind() {
    // One journey for the party (the user, 2026-12-01): fallen behind on his route, it walks on
    // along it, never a walk of its own after him (one taken mid-flight let it down off his).
    let mut c = following(6.0);
    let me = c.my_position().unwrap();
    let planned = Instant::now();
    let course = |next| super::super::view::LiveCourse {
        planned,
        start: me,
        waypoints: [0.0, 20.0, 60.0]
            .map(|x| {
                point(
                    Place {
                        at: me + Vec3::new(x, 0.0, 0.0),
                        cell: HOLTBURG,
                    },
                    EdgeKind::Walk,
                )
            })
            .to_vec(),
        next,
    };
    c.autoplay.team.mates[0].live = Some(Live {
        course: Some(course(1)),
        ..Default::default()
    });
    let now = ticks(&mut c, planned, 3);
    let led = |c: &Client| c.going.as_ref().is_some_and(|g| g.led);
    assert!(led(&c), "not on his route: {}", c.autoplay.status);
    // He walks on along it, 36 m ahead of where it stood.
    c.autoplay.team.mates[0].world = me + Vec3::new(36.0, 0.0, 0.0);
    c.autoplay.team.mates[0].live.as_mut().unwrap().course = Some(course(2));
    ticks(&mut c, now, 3);
    assert!(
        led(&c),
        "a walk of its own after him: {}",
        c.autoplay.status
    );
}

#[test]
fn a_follower_on_its_leaders_route_flies_where_it_does_not_where_he_hovers() {
    // Waiting up there, he hovers flying free. Following his flight then, it flew straight at him,
    // off his route: its place on it never moved, it never counted itself with him, he waited on.
    let mut c = following(6.0);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let rules = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(rules);
    let me = c.my_position().unwrap();
    let planned = Instant::now();
    let course = super::super::view::LiveCourse {
        planned,
        start: me,
        waypoints: [0.0, 20.0, 60.0]
            .map(|x| {
                point(
                    Place {
                        at: me + Vec3::new(x, 0.0, 0.0),
                        cell: HOLTBURG,
                    },
                    EdgeKind::Walk,
                )
            })
            .to_vec(),
        next: 1,
    };
    c.autoplay.team.mates[0].live = Some(Live {
        course: Some(course),
        ..Default::default()
    });
    let now = ticks(&mut c, planned, 3);
    assert!(c.going.as_ref().is_some_and(|g| g.led), "not on his route");
    // His course put down, he hovers 8 m ahead and 10 m up, flying free.
    let him = &mut c.autoplay.team.mates[0];
    him.world = me + Vec3::new(8.0, 0.0, 10.0);
    him.flying = true;
    let live = him.live.as_mut().unwrap();
    (live.course, live.aloft) = (None, true);
    ticks(&mut c, now, 3);
    assert!(
        !c.flies_freely(),
        "flying free at him: {}",
        c.autoplay.status
    );
}

#[test]
fn a_member_through_more_of_his_portals_than_it_saw_follows_on_from_where_it_landed() {
    // Live 2026-12-01: out of the Town Network by its own planner, the squad dropped one of his two
    // portals and flew from Uziz for the network's Uziz portal at (9.9, 1257.5), dungeon metres
    // taken for the map's, away from him over the whole map.
    let uziz = 0xA260_003C;
    let landed = Vec3::new(182.9, 87.9, 20.0);
    let mut c = testkit::character_of_level(testkit::no_data(), 40);
    testkit::stand(&mut c, uziz, landed);
    let here = c.my_position().unwrap();
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.cell = uziz;
    him.world = here + Vec3::new(5.0, 0.0, 0.0);
    let then = Instant::now();
    let live = Live {
        teleported_at: Some(then),
        ..Default::default()
    };
    let stretch = |cell: u32, pts: &[Vec3]| Stretch {
        points: (pts.iter())
            .map(|&at| point(Place { at, cell }, EdgeKind::Walk))
            .collect(),
        hop: None,
    };
    let mut track = LeadTrack::of(&him, &live);
    track.stretches = VecDeque::from([
        stretch(0xA9B4_0003, &[Vec3::new(32462.4, 34615.6, 78.2)]),
        stretch(
            0x0007_0143,
            &[Vec3::new(69.5, 1283.7, 0.0), Vec3::new(9.9, 1257.5, -0.1)],
        ),
        stretch(uziz, &[here]),
    ]);
    track.teleported_at = Some(then);
    track.my_teleport = None;
    c.teleported_at = Some(then);
    c.autoplay.lead_track = Some(track);
    c.see_lead(&him, &live);
    let track = c.autoplay.lead_track.as_ref().expect("his route");
    assert_eq!(track.stretches.len(), 1, "{:?}", track.stretches);
    assert_eq!(track.hop_mouth(), None);
}

#[test]
fn a_leader_carried_off_by_no_hop_of_his_journey_leaves_no_way_of_his_from_before() {
    // A death or a recall by hand was welded onto his stretch as one straight leg, kilometres
    // long, for whoever walked his route (review 2026-12-07).
    let mut him = testkit::mate(LEADER, "Verity");
    him.world = Vec3::new(1000.0, 1000.0, 50.0);
    him.cell = HOLTBURG;
    let mut live = crate::autoplay::team::view::Live::default();
    let mut track = LeadTrack::of(&him, &live);
    // He moves with no course: where he stood is on his way.
    him.world += Vec3::new(30.0, 0.0, 0.0);
    track.see(&him, &live);
    him.world += Vec3::new(30.0, 0.0, 0.0);
    track.see(&him, &live);
    assert!(!track.stretches[0].points.is_empty(), "nothing tracked");
    // Carried 20 km off, no hop in hand.
    live.teleported_at = Some(Instant::now());
    him.world = Vec3::new(21000.0, 1000.0, 50.0);
    track.see(&him, &live);
    assert_eq!(track.stretches.len(), 1);
    let near = |w: &Waypoint| w.place.at.distance(him.world) < 5.0;
    let points = &track.stretches[0].points;
    assert!(
        points.iter().all(near),
        "his way before it kept: {points:?}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_put_back_up_over_his_portal_comes_down_to_it_without_a_climb() {
    // Live 2026-12-21, Holtburg's Town Network portal: the server's own copy of him came down
    // slower than he did and he was put back up to it, 21 m over the mouth and 4 m short; the
    // stretch planned again from there climbed to its cruise, 70 minutes of up and down.
    use ac_world::trip::{Step, Trip};
    let portal = Vec3::new(32462.4, 34615.6, 78.2);
    let stone = Vec3::new(32532.0, 34567.1, 94.005);
    let cell_of = |at: Vec3| {
        let block = crate::player::block_of(at);
        ac_world::outdoor_cell(block, at - ac_world::landblock_origin(block))
    };
    let cell = cell_of(stone);
    let mut c = testkit::standing_in_the_field(121, cell, stone - ac_world::landblock_origin(cell));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let mouth = ac_world::Place {
        at: portal,
        cell: cell_of(portal),
    };
    let trip = Trip {
        steps: vec![Step::Walk(mouth)],
        seconds: 60.0,
    };
    let goal = crate::Goal::At {
        place: mouth,
        within: 3.0,
    };
    testkit::set_out_on(&mut c, trip, goal);
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.role = crate::autoplay::Role::Escort;
    c.autoplay.job = Some(super::super::escort::EscortJob {
        quest: String::new(),
        squad: Vec::new(),
        stage: super::super::escort::JobStage::Work,
    });
    assert!(c.is_walk_flown_high(), "the stretch is not flown high");
    // Up, across and on his way down, then put back up as the server's correction does it
    // (`Applied::PlayerMoved`): stood where it says, the route forgotten.
    let t0 = Instant::now();
    crate::walk_trial::play(&mut c, t0, 13.0);
    let put = c.my_position().unwrap().with_z(99.388);
    assert!(
        put.truncate().distance(portal.truncate()) < 6.0,
        "not over it yet: {put}"
    );
    let pl = c.player.as_mut().unwrap();
    pl.local.z = put.z;
    c.steering.reset();
    let frames = crate::walk_trial::play(&mut c, t0 + Duration::from_secs(13), 30.0);
    let high = (frames.iter().filter_map(|f| f.at)).fold(f32::MIN, |h, a| h.max(a.z));
    assert!(high < put.z + 1.0, "climbed to {high} from {}", put.z);
    let me = c.my_position().unwrap();
    assert!(
        crate::body::server_walk::reached(me, portal, 3.0),
        "short of the portal at {me}"
    );
}
