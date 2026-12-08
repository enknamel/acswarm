use std::time::{Duration, Instant};

use ac_world::object::MoveTarget;
use glam::Vec3;

use super::*;
use crate::testkit::{self, standing_at, ME};
use crate::walk_trial;

/// By the Holtburg lifestone, on the open ground.
fn at_holtburg() -> Client {
    let mut c = standing_at(0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(ME);
    c
}

/// The Tusker ground's floor, and a Female Tusker's ledge 6 m up the wall above it.
fn under_the_ledge() -> (Client, Place) {
    let t = walk_trial::named(
        20,
        "5C49 Tusker on a ledge over the room",
        Vec3::new(17_744.8, 13_910.7, 0.0),
        0x5C49_012A,
        Vec3::new(17_754.0, 13_929.0, 6.0),
    );
    let mut c = walk_trial::standing_at(20, &t);
    c.world.player_guid = Some(ME);
    let ledge = Place {
        at: t.goal,
        cell: t.goal_cell,
    };
    (c, ledge)
}

fn east(c: &Client, metres: f32) -> Goal {
    let me = c.my_position().expect("standing");
    Goal::At {
        place: c.place_at(me + Vec3::new(metres, 0.0, 0.0)),
        within: 1.0,
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_with_no_way_is_blocked_on_its_first_ask() {
    let (mut c, ledge) = under_the_ledge();
    let now = Instant::now();
    let goal = Goal::At {
        place: ledge,
        within: 1.5,
    };
    let did = c.go(Owner::Hand, goal, now);
    let why = did.because().map(|b| b.what.clone()).unwrap_or_default();
    assert!(matches!(did, Did::Blocked(_)), "{did:?}");
    assert!(why.starts_with("no way there"), "{why}");
    // Asked again, it is told the same without planning again.
    let plans = c.pathfinder.plans;
    assert_eq!(c.go(Owner::Hand, goal, now), did);
    assert_eq!(c.pathfinder.plans, plans);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn asking_again_for_the_same_goal_plans_nothing() {
    let mut c = at_holtburg();
    let t0 = Instant::now();
    let goal = east(&c, 30.0);
    let plans = c.pathfinder.plans;
    for i in 0..10 {
        let now = t0 + Duration::from_millis(100 * i);
        assert_eq!(c.go(Owner::Hand, goal, now), Did::Acting);
    }
    assert_eq!(c.pathfinder.plans, plans + 1, "ten asks, one plan");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_taken_by_another_owner_says_so_once() {
    let mut c = at_holtburg();
    let now = Instant::now();
    let (loot, fight) = (Owner::Step("loot"), Owner::Step("fight"));
    let (corpse, target) = (east(&c, 20.0), east(&c, -20.0));
    assert_eq!(c.go(loot, corpse, now), Did::Acting);
    assert_eq!(c.go(fight, target, now), Did::Acting);
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(fight));
    assert_eq!(c.go(loot, corpse, now), Did::waiting("taken by fight"));
    // Asked after that, it is a request like any other, and takes the walk back.
    assert_eq!(c.go(loot, corpse, now), Did::Acting);
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(loot));
    assert_eq!(c.go(fight, target, now), Did::waiting("taken by loot"));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_steps_walk_ends_the_tick_it_is_not_asked_for() {
    // A hunting field 40 m east: keeping to the area walks there, then the field is let go.
    let mut c = at_holtburg();
    let me = c.my_position().expect("standing");
    let (x, y) = (me.x + 40.0, me.y);
    c.autoplay.config.enabled = true;
    let fight = &mut c.autoplay.config.fight;
    fight.enabled = true;
    fight.area = Some(crate::hunt::HuntArea {
        name: "the field".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![[x, y], [x + 30.0, y], [x + 30.0, y + 30.0], [x, y + 30.0]],
        },
    });
    let dt = 0.05;
    let mut now = Instant::now();
    for _ in 0..20 {
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt, now);
        now += Duration::from_secs_f32(dt);
    }
    let keep = Owner::Step("keep to the area");
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(keep));
    let walked = c.my_position().expect("standing");
    assert!(
        walked.distance(me) > 2.0,
        "walked {:.1} m",
        walked.distance(me)
    );
    // The step stops asking: its walk ends that tick, and the body stands the next frame.
    c.autoplay.config.fight.area = None;
    c.tick_autoplay(now);
    assert!(c.going.as_ref().is_none_or(|g| g.owner != keep));
    c.tick_player(crate::player::Input::default(), dt, now);
    assert!(c.walk_frame.is_none(), "still steered: {:?}", c.walk_frame);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_without_progress_is_given_up_after_twenty_seconds() {
    // Planned, but the body is never moved along it.
    let mut c = at_holtburg();
    let t0 = Instant::now();
    let goal = east(&c, 30.0);
    assert_eq!(c.go(Owner::Hand, goal, t0), Did::Acting);
    let later = t0 + Duration::from_secs(10);
    assert_eq!(c.go(Owner::Hand, goal, later), Did::Acting);
    let past = t0 + GIVE_UP_AFTER + Duration::from_secs(1);
    let did = c.go(Owner::Hand, goal, past);
    assert_eq!(did, Did::blocked("no way there: no progress"));
    assert!(c.going_to().is_none(), "the body stands");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_goal_a_storey_up_is_not_arrived_at_from_below() {
    let mut c = at_holtburg();
    let now = Instant::now();
    let me = c.my_position().expect("standing");
    let above = Goal::At {
        place: c.place_at(me + Vec3::new(0.0, 0.0, 3.0)),
        within: 1.5,
    };
    assert_ne!(c.go(Owner::Hand, above, now), Did::Done);
    let here = Goal::At {
        place: c.place_at(me),
        within: 1.5,
    };
    assert_eq!(c.go(Owner::Hand, here, now), Did::Done);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_goal_out_of_the_region_is_a_journey() {
    // A corpse in the Holtburg Dungeon's rooms, from the lifestone: through the dungeon's portal.
    let mut c = at_holtburg();
    let now = Instant::now();
    let corpse = Place {
        at: Vec3::new(210.0, 47185.0, 0.0),
        cell: 0x01F6_0215,
    };
    assert!(!c.is_in_region(corpse));
    let goal = Goal::At {
        place: corpse,
        within: 1.0,
    };
    // A journey under way to somewhere else is not this one.
    assert!(c.travel_to(c.my_position().expect("standing").truncate() + glam::Vec2::X * 150.0));
    assert_eq!(c.go(Owner::Hand, goal, now), Did::Acting);
    assert!(c.traveling(), "a journey");
    assert_eq!(c.travel_goal_xy(), Some(corpse.at.truncate()));
    // The slot walks the journey's first stretch, not the hand's goal.
    let owner = c.going.as_ref().map(|g| g.owner);
    assert!(owner.is_none_or(|o| o == Owner::Journey), "{owner:?}");
    // A goal on the next block is a walk.
    let next = c.place_at(c.my_position().expect("standing") + Vec3::new(200.0, 0.0, 0.0));
    assert!(c.is_in_region(next));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_refused_server_walk_is_let_go_at_once() {
    // The server walks the character at a Female Tusker on its ledge: no walk gets there.
    let (mut c, ledge) = under_the_ledge();
    let now = Instant::now();
    let guid = 0x8000_0101;
    let mut tusker = testkit::creature(guid, "Female Tusker");
    tusker.position = testkit::placed(ledge.cell, ledge.at);
    c.world.objects.insert(guid, tusker);
    c.move_to = Some(MoveTarget::Object(guid));
    c.move_to_since = now;
    c.tick_player(crate::player::Input::default(), 0.05, now);
    assert_eq!(c.move_to, None, "the server walk is let go");
    assert_eq!(c.server_walk_refused, Some(guid));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_scripts_walk_is_its_own_and_its_stop_ends_only_that() {
    let mut c = at_holtburg();
    let me = c.my_position().expect("standing");
    let there = me + Vec3::new(10.0, 0.0, 0.0);
    assert!(c.go_to(Owner::Script, there, 1.0).acting());
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(Owner::Script));
    c.stop_going(Some(Owner::Hand), "not the script's");
    assert!(
        c.going.is_some(),
        "another owner's stop ended the script's walk"
    );
    c.stop_going(Some(Owner::Script), "walk_stop");
    assert!(c.going.is_none());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_set_off_frees_the_slot_for_its_leg() {
    // A script's walk arrived is kept in the slot until let go; a journey asked for takes the slot.
    let mut c = at_holtburg();
    let me = c.my_position().expect("standing");
    assert_eq!(c.go_to(Owner::Script, me, 1.0), Did::Done);
    c.frame_at = Instant::now();
    assert!(c.travel_to(me.truncate() + glam::Vec2::new(150.0, 0.0)));
    assert_eq!(
        c.going.as_ref().map(|g| g.owner),
        Some(Owner::Journey),
        "the arrived walk held the journey back"
    );
    let leg = c.walk_journey(c.frame_at);
    assert!(leg.as_ref().is_some_and(Did::fine), "{leg:?}");
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(Owner::Journey));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_refusal_stands_while_another_goal_holds_the_slot() {
    // Each tick the salvager under the ledge is refused, and the fight's walk on the floor goes on.
    let (mut c, ledge) = under_the_ledge();
    let now = Instant::now();
    let (salvage, fight) = (Owner::Step("salvage"), Owner::Step("fight"));
    let up = Goal::At {
        place: ledge,
        within: 1.5,
    };
    let me = c.my_position().expect("standing");
    let place = c
        .standable_near(me, 8.0)
        .expect("built offline")
        .into_iter()
        .find(|p| p.at.distance(me) > 3.0)
        .expect("floor round the start");
    let floor = Goal::At { place, within: 1.0 };
    let mut plans = None;
    for tick in 0..6 {
        c.autoplay.tick = tick;
        assert!(matches!(c.go(salvage, up, now), Did::Blocked(_)));
        assert_eq!(c.go(fight, floor, now), Did::Acting, "tick {tick}");
        assert_eq!(c.going.as_ref().map(|g| g.owner), Some(fight));
        assert_eq!(*plans.get_or_insert(c.pathfinder.plans), c.pathfinder.plans);
    }
    // One owner asking for both, as the quartermaster's hand-out round does: the ledge planned
    // once, the floor's walk the fight's, taken over as planned, not planned again.
    let qm = Owner::Step("quartermaster");
    for tick in 6..12 {
        c.autoplay.tick = tick;
        assert!(matches!(c.go(qm, up, now), Did::Blocked(_)));
        assert_eq!(c.go(qm, floor, now), Did::Acting, "tick {tick}");
    }
    assert_eq!(c.pathfinder.plans, plans.unwrap_or(0) + 1);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_already_arrived_leaves_the_slot_alone() {
    // Back at the way in already: the explorer's walk is not taken, so it is not told so.
    let mut c = at_holtburg();
    let now = Instant::now();
    let (keep, explore) = (Owner::Step("keep to the area"), Owner::Step("explore"));
    let room = east(&c, 20.0);
    let here = east(&c, 0.0);
    for tick in 0..4 {
        c.autoplay.tick = tick;
        assert_eq!(c.go(keep, here, now), Did::Done);
        assert_eq!(c.go(explore, room, now), Did::Acting, "tick {tick}");
    }
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(explore));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_flown_walk_goes_straight_whatever_the_planner_says() {
    let (mut c, ledge) = under_the_ledge();
    if let Some(p) = c.player.as_mut() {
        p.noclip = true;
    }
    let goal = Goal::At {
        place: ledge,
        within: 1.5,
    };
    let later = Instant::now() + GIVE_UP_AFTER * 2;
    assert_eq!(c.go(Owner::Hand, goal, Instant::now()), Did::Acting);
    assert_eq!(c.go(Owner::Hand, goal, later), Did::Acting);
    assert_eq!(c.going_to().map(|(at, ..)| at), Some(ledge.at));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_arrived_walk_holds_no_journey_back() {
    // A script's walk 10 m east, arrived at and never let go; a journey planned from inside.
    let mut c = at_holtburg();
    let me = c.my_position().expect("standing");
    assert!(c.go_to(Owner::Script, me + Vec3::X * 10.0, 1.0).acting());
    testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(94.0, 7.1, 94.0));
    let far = ac_world::Place::on_map(me.truncate() + glam::Vec2::X * 150.0);
    let far = Goal::At {
        place: far,
        within: crate::travel::ARRIVE,
    };
    let now = Instant::now();
    assert_eq!(c.set_off(Owner::Hand, far, now), Did::Acting);
    // Set off, its first stretch took the slot from the arrived walk.
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(Owner::Journey));
    let leg = c.walk_journey(now);
    assert!(leg.as_ref().is_some_and(Did::fine), "{leg:?}");
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(Owner::Journey));
}

/// Whether a capsule standing on `feet` touches the sphere `(centre, radius)`.
fn touches(feet: Vec3, cap: &ac_scene::collision::Capsule, sphere: (Vec3, f32)) -> bool {
    let (c, r) = sphere;
    let low = feet.z + cap.radius;
    let high = feet.z + (cap.height - cap.radius).max(cap.radius);
    let axis = Vec3::new(feet.x, feet.y, c.z.clamp(low, high));
    axis.distance(c) < r + cap.radius
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_past_a_buff_stripping_plate_flies_over_it_and_never_touches_it() {
    // Nullify All Magic Other strips every buff from whoever the server sweeps over its plate;
    // the walk flies the stretch, its capsule never meeting the sphere, and lands to walk on.
    let mut tried = 0;
    let plates = ac_world::traps::all()
        .iter()
        .filter(|t| t.spells.contains("Nullify All Magic Other") && t.scale == 1.0);
    for t in plates {
        for dir in [Vec3::X, Vec3::Y, -Vec3::X, -Vec3::Y] {
            let trial = walk_trial::named(
                40,
                "past a plate",
                t.at - dir * 6.0,
                t.cell,
                t.at + dir * 6.0,
            );
            // Each end on its floor and clear of every plate: a row's next plate is no goal.
            let clear = |p: Vec3| {
                let at = Place {
                    at: p,
                    cell: t.cell,
                };
                (p.z - t.at.z).abs() < 0.5 && !ac_nav::fly_over::is_on_trap(at, 0.48)
            };
            if !clear(trial.start) || !clear(trial.goal) {
                continue;
            }
            let mut c = walk_trial::standing_at(40, &trial);
            c.world.player_guid = Some(ME);
            c.movement_rules = crate::player::MovementRules::Unrestricted;
            let goal = Goal::At {
                place: Place {
                    at: trial.goal,
                    cell: trial.goal_cell,
                },
                within: 1.0,
            };
            let dt = 0.05;
            let mut now = Instant::now();
            if !c.go(Owner::Hand, goal, now).acting() {
                continue;
            }
            tried += 1;
            let cap = c.player.as_ref().unwrap().capsule();
            let (mut flew, mut arrived) = (false, false);
            for frame in 0..600 {
                if frame % 6 == 0 && c.go(Owner::Hand, goal, now) == Did::Done {
                    arrived = true;
                    break;
                }
                c.tick_player(crate::player::Input::default(), dt, now);
                c.pathfinder.settle(Duration::from_secs(5));
                now += Duration::from_secs_f32(dt);
                let me = c.my_position().unwrap();
                flew |= c.noclip();
                assert!(
                    !touches(me, &cap, t.sphere()),
                    "touched the plate at {:?} from {me:?} (frame {frame})",
                    t.at
                );
            }
            if !arrived {
                continue;
            }
            assert!(flew, "walked past the plate at {:?} without flying", t.at);
            // There, the walk is let go: the next frame's body lands.
            c.tick_player(crate::player::Input::default(), dt, now);
            assert!(!c.noclip(), "still flying at the goal");
            return;
        }
        if tried >= 12 {
            break;
        }
    }
    panic!("no walk past a Nullify plate arrived ({tried} tried)");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_crossing_put_down_over_a_plate_flies_on_to_its_landing() {
    // Explore let go of its walk above the Catacombs of Ithaenc's plate and the body dropped on it;
    // a walk asked meanwhile was planned from the air and refused.
    for t in ac_world::traps::all()
        .iter()
        .filter(|t| t.spells.contains("Nullify All Magic Other") && t.scale == 1.0)
    {
        let trial = walk_trial::named(
            40,
            "past a plate",
            t.at - Vec3::X * 6.0,
            t.cell,
            t.at + Vec3::X * 6.0,
        );
        let clear = |p: Vec3| {
            let at = Place {
                at: p,
                cell: t.cell,
            };
            (p.z - t.at.z).abs() < 0.5 && !ac_nav::fly_over::is_on_trap(at, 0.48)
        };
        if !clear(trial.start) || !clear(trial.goal) {
            continue;
        }
        let mut c = walk_trial::standing_at(40, &trial);
        c.world.player_guid = Some(ME);
        c.movement_rules = crate::player::MovementRules::Unrestricted;
        let place = |at: Vec3| Place {
            at,
            cell: trial.goal_cell,
        };
        let goal = Goal::At {
            place: place(trial.goal),
            within: 1.0,
        };
        let mut now = Instant::now();
        if !c.go(Owner::Hand, goal, now).acting() {
            continue;
        }
        let cap = c.player.as_ref().unwrap().capsule();
        let mut put_down = false;
        for _ in 0..400 {
            c.tick_player(crate::player::Input::default(), 0.05, now);
            c.pathfinder.settle(Duration::from_secs(5));
            now += Duration::from_millis(50);
            let me = c.my_position().unwrap();
            assert!(
                !touches(me, &cap, t.sphere()),
                "touched the plate at {:?} from {me:?}",
                t.at
            );
            if !put_down && c.is_crossing_trap() {
                put_down = true;
                c.stop_going(None, "put down");
                // Asked from the air, a walk waits for the landing: nothing planned, nothing refused.
                let plans = c.pathfinder.plans;
                let back = Goal::At {
                    place: place(trial.start),
                    within: 1.0,
                };
                assert_eq!(c.go(Owner::Hand, back, now), Did::waiting("in the air"));
                assert_eq!(c.pathfinder.plans, plans);
                assert!(c.refusals.is_empty(), "refused from the air");
            }
        }
        if !put_down {
            continue;
        }
        let me = c.my_position().unwrap();
        assert!(!c.noclip(), "still flying at {me:?}");
        let at = Place {
            at: me,
            cell: c.player.as_ref().unwrap().cell,
        };
        assert!(
            !ac_nav::fly_over::is_over_trap(at, cap.radius),
            "landed by the plate at {me:?}"
        );
        return;
    }
    panic!("no crossing over a Nullify plate was put down");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_spot_in_the_dungeon_is_named_by_its_room() {
    // Blargerton landed in the Ancient Empyrean Grotto and saw an Olthoi Legionary by the hunt
    // spot; named by its block alone, the walk to it went out the Surface Exit and back for ever.
    let mut c = testkit::standing_in_the_field(63, 0x027C_01B0, Vec3::new(40.0, 0.0, 0.105));
    c.world.player_guid = Some(ME);
    let legionary = c.place_at(Vec3::new(606.9, 23_635.9, -6.0));
    assert!(legionary.is_indoors(), "{:#010x}", legionary.cell);
    assert_eq!(legionary.cell & 0xFFFF_0000, 0x027C_0000);
    let trip = c.plan_trip(legionary, true).ok().flatten().expect("a way");
    let portals = trip
        .steps
        .iter()
        .filter(|s| matches!(s, ac_world::trip::Step::Portal { .. }));
    assert_eq!(portals.count(), 0, "{trip:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_flown_walk_lands_though_its_goal_is_in_reach_from_the_air() {
    // Blargerton flew a corpse walk across Matron Hive's floorless doorway into 0x227 and hung
    // 2 m over the corpse: in reach from there, the walk was steered no more, the crossing never
    // came down, and every goal waited for the landing.
    let o = ac_world::landblock_origin(0x6146_0000);
    let mut c = testkit::standing_in_the_field(121, 0x6146_0226, Vec3::new(138.02, -82.26, -19.65));
    let corpse = o + Vec3::new(135.17, -88.77, -18.0);
    assert!(c.go_to(Owner::Hand, corpse, 1.0).acting());
    walk_trial::play(&mut c, Instant::now(), 8.0);
    let at = c.my_position().unwrap();
    assert!(
        !c.is_aloft() && (at.z - corpse.z).abs() < 0.1,
        "hung at {:?} over the corpse",
        at - o
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_asked_again_by_another_row_is_taken_over_not_planned_again() {
    // Catch up handed the walk to the leader to follow at 10 m, on the hillside 2A920008's slope:
    // planned again from there, no node stood under the body (Stranded), and the follower flew.
    let (mut c, _) = under_the_ledge();
    let now = Instant::now();
    let me = c.my_position().expect("standing");
    let place = c
        .standable_near(me, 8.0)
        .expect("built offline")
        .into_iter()
        .find(|p| p.at.distance(me) > 3.0)
        .expect("floor round the start");
    let goal = Goal::At { place, within: 1.0 };
    let (catch_up, follow) = (Owner::Step("catch up"), Owner::Step("follow"));
    assert_eq!(c.go(catch_up, goal, now), Did::Acting);
    let plans = c.pathfinder.plans;
    assert_eq!(c.go(follow, goal, now), Did::Acting);
    assert_eq!(c.pathfinder.plans, plans, "planned again");
    assert_eq!(c.going.as_ref().map(|g| g.owner), Some(follow));
    assert!(
        matches!(c.go(catch_up, goal, now), Did::Waiting(_)),
        "the walk's first row is not told it was taken"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_flight_straight_up_climbs_at_the_run_not_the_walk() {
    // The squad's hover climbed straight up at its walk, 1.3 m/s, and spent 20 s at the Tamian
    // note's height among the Blood before three of them died.
    let flown = |up: bool| {
        let mut c = at_holtburg();
        c.movement_rules = crate::player::MovementRules::Unrestricted;
        let limits = c.movement_rules.limits();
        c.player.as_mut().unwrap().set_limits(limits);
        assert!(c.set_noclip(true), "flying refused");
        let me = c.my_position().unwrap();
        let to = me + if up { Vec3::Z * 60.0 } else { Vec3::X * 60.0 };
        let goal = Goal::At {
            place: c.place_at(to),
            within: 1.0,
        };
        let mut now = Instant::now();
        assert!(c.go(Owner::Hand, goal, now).acting());
        let dt = Duration::from_millis(50);
        for _ in 0..20 {
            now += dt;
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        }
        c.my_position().unwrap().distance(me)
    };
    let (across, up) = (flown(false), flown(true));
    // A climb is `CLIMB_RATE` (0.6) of the flight's pace across.
    assert!(
        up >= 0.6 * across * 0.9,
        "{up:.1} m up in 1 s, {across:.1} m across"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_flight_comes_level_with_a_goal_under_a_metre_above_it() {
    // Live 2026-11-29: Squad A hovered 0.77 m under the Dungeon Maggreth Portal's mouth for minutes;
    // the flight climbed only to within 1 m, and a mouth is taken only level with it.
    let mut c = at_holtburg();
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "flying refused");
    let me = c.my_position().unwrap();
    let to = me + Vec3::new(5.0, 0.0, 0.8);
    let goal = Goal::At {
        place: c.place_at(to),
        within: 0.0,
    };
    let mut now = Instant::now();
    assert!(c.go(Owner::Hand, goal, now).acting());
    let dt = Duration::from_millis(50);
    for _ in 0..4 * 20 {
        now += dt;
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
    }
    let at = c.my_position().unwrap();
    assert!(
        (at.z - to.z).abs() < 0.05,
        "at {:.2} m under it",
        to.z - at.z
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_teleport_ends_the_walk_planned_where_it_began() {
    // Live: Squad C went through a dungeon's Surface Portal mid-walk to it and flew on at the
    // mouth's dungeon point as a map point, 33 km off under the ground.
    let mut c = at_holtburg();
    let now = Instant::now();
    let goal = east(&c, 30.0);
    assert_eq!(c.go(Owner::Step("catch up"), goal, now), Did::Acting);
    assert!(c.going.is_some());
    c.dodge_to = Some((goal.place().unwrap().at, now));
    c.hear_teleport(now);
    assert!(c.dodge_to.is_none(), "a sidestep aimed where it left");
    assert!(
        c.going.is_none(),
        "still walking to a point of the place it left"
    );
}
