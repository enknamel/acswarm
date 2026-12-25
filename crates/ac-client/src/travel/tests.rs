use super::*;
use ac_world::trip;

/// A journey's goal: `place` to within [`ARRIVE`].
fn within_reach(place: Place) -> Goal {
    Goal::At {
        place,
        within: ARRIVE,
    }
}

/// A journey's goal on the map alone.
fn on_map(xy: Vec2) -> Goal {
    within_reach(Place::on_map(xy))
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn autoplays_walk_ends_when_autoplay_is_switched_off() {
    // Blargerton, autoplay switched off in the Holtburg Dungeon: the walk it had set stayed on
    // the body and walked him on after the recall, then stood 25 min on "no way".
    let now = Instant::now();
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.autoplay.config.enabled = true;
    c.tick_autoplay(now);
    let me = c.my_position().unwrap();
    let walk = crate::Goal::At {
        place: c.place_at(me + Vec3::new(10.0, 0.0, 0.0)),
        within: 1.0,
    };
    c.go(crate::Owner::Script, walk, now);
    c.autoplay.config.enabled = false;
    c.tick_autoplay(now);
    assert!(c.going.is_none(), "walked on with autoplay off");
    // A walk set with it off is the player's or a script's, and stays.
    c.go(crate::Owner::Script, walk, now);
    c.tick_autoplay(now);
    assert_eq!(c.going.map(|g| g.goal), Some(walk));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_left_behind_by_a_recall_is_let_go() {
    let now = Instant::now();
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    let me = c.my_position().unwrap();
    let near = crate::Goal::At {
        place: c.place_at(me + Vec3::new(30.0, 0.0, 0.0)),
        within: 1.0,
    };
    c.go(crate::Owner::Hand, near, now);
    c.going_to();
    assert_eq!(
        c.going.as_ref().map(|g| g.goal),
        Some(near),
        "a walk in reach is kept"
    );
    // The dungeon spot the recall left behind, 34 km from the Holtburg lifestone.
    let walk = c.going.as_mut().expect("walking");
    walk.goal = crate::Goal::At {
        place: ac_world::Place {
            at: Vec3::new(264.5, 47182.0, 0.1),
            cell: 0x01F6_0000,
        },
        within: 1.0,
    };
    c.going_to();
    assert!(c.going.is_none());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_planned_off_the_frame_is_waited_for_then_set_off_on() {
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.trip_planner.plan_in_place(false);
    let me = c.my_position().unwrap();
    let far = c.place_at(me + Vec3::new(600.0, 300.0, 0.0));
    let t0 = Instant::now();
    assert!(
        c.journey_to(far, 5.0),
        "a journey being planned is no refusal"
    );
    assert!(
        t0.elapsed() < Duration::from_millis(100),
        "the frame waited {:?}",
        t0.elapsed()
    );
    assert!(!c.traveling(), "set off before its plan was in");
    assert!(
        c.trip_planner.routing(Instant::now()).is_some(),
        "no routing shown"
    );
    let until = Instant::now() + Duration::from_secs(30);
    while !c.traveling() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
        c.trip_planner.tick();
        assert!(c.journey_to(far, 5.0), "refused while planned");
    }
    assert!(c.traveling(), "never set off once the plan was in");
    assert_eq!(
        c.trip_planner.routing(Instant::now()),
        None,
        "routing shown once in"
    );
}

#[test]
fn a_building_is_planned_from_the_ground_outside_it() {
    let upstairs = 0xA9B4_011B;
    let local = Vec3::new(152.3, 132.5, 69.0);
    let at = ac_world::landblock_origin(upstairs) + local;
    let cell = planning_cell(upstairs, at, false);
    assert_eq!(cell, ac_world::outdoor_cell(upstairs, local));
    assert!(cell & 0xFFFF < 0x100, "{cell:#x}");
    // Underground, or already outdoors, the cell stands.
    assert_eq!(planning_cell(upstairs, at, true), upstairs);
    assert_eq!(planning_cell(0xA9B4_002E, at, false), 0xA9B4_002E);
}

#[test]
fn the_dungeon_by_holtburg_is_a_walk_from_the_archmage() {
    let upstairs = 0xA9B4_011B;
    let at = ac_world::landblock_origin(upstairs) + Vec3::new(152.3, 132.5, 69.0);
    let dungeon =
        (ac_world::landblock_origin(0xA8B5_0000) + Vec3::new(126.6, 173.4, 0.0)).truncate();
    let walks = |cell| {
        let from = Place { at, cell };
        trip::plan_with(from, Place::on_map(dungeon), 0, &[], &[], Prefs::quick())
            .is_some_and(|t| t.portals() == 0)
    };
    // Planned from the shop's own cell, the door was not a way out.
    assert!(!walks(upstairs));
    assert!(walks(planning_cell(upstairs, at, false)));
}

#[test]
fn a_corpse_in_the_holtburg_dungeon_is_reached_through_its_portal() {
    // Died in the armoredillo rooms, up again at the Holtburg
    // lifestone: the way back is the dungeon's portal.
    let lifestone = ac_world::landblock_origin(0xA9B4_0019) + Vec3::new(84.0, 7.1, 94.0);
    let corpse = Vec2::new(210.0, 47185.0);
    // Its position alone reads as the landblock next door (the rooms
    // reach below the dungeon's square); its cell says where it is.
    let trip = trip::plan_with_recalls_and_gems(
        Place {
            at: lifestone,
            cell: 0xA9B4_0019,
        },
        Place {
            at: corpse.extend(0.0),
            cell: 0x01F6_0215,
        },
        5,
        &[],
        &[],
        &[],
        &[],
        &[],
        Prefs::quick(),
    );
    assert!(trip.as_ref().is_some_and(|t| t.portals() == 1), "{trip:?}");
}

/// Walk the journey the client is on for up to `seconds` of game time, frame by frame the way
/// `tick_player` does: the stretch asked of the slot, the steering along it, the player's own
/// physics. Stops when the journey ends; the last answer the slot gave its stretch. The clock
/// starts at `Client.frame_at`, which the test sets as it sets off: offline, planning takes seconds.
fn walk_the_journey(c: &mut Client, seconds: f32) -> Option<crate::did::Did> {
    walk_watching(c, seconds, |_, _| {})
}

/// [`walk_the_journey`], `each` shown the client after the slot is asked, every frame.
fn walk_watching(
    c: &mut Client,
    seconds: f32,
    mut each: impl FnMut(&mut Client, Instant),
) -> Option<crate::did::Did> {
    use crate::player::Input;
    let dt = 1.0 / 20.0;
    let t0 = c.frame_at;
    let mut last = None;
    for frame in 0..(seconds / dt) as u32 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        if !c.traveling() {
            return last;
        }
        last = c.walk_journey(now).or(last);
        each(c, now);
        let goal = c.going_to();
        let pl = c.player.as_mut().unwrap();
        let mut input = Input::default();
        pl.step_cap = None;
        match goal {
            Some((g, stop, cell)) => {
                if !crate::body::server_walk::reached(pl.world_position(), g, stop) {
                    let mut standing = crate::Standing {
                        player: pl,
                        pathfinder: &mut c.pathfinder,
                    };
                    let to = ac_world::Place { at: g, cell };
                    let aim = c.steering.steer(&mut standing, to, stop, now);
                    if let ac_nav::Aim::Go(at) = aim {
                        let d = at - pl.world_position();
                        let flat = Vec2::new(d.x, d.y);
                        if flat.length() > 1e-3 {
                            pl.heading = (-flat.x).atan2(flat.y);
                        }
                        pl.step_cap = Some(flat.length());
                        pl.pace_cap = c.steering.pace();
                        input.forward = 1.0;
                        input.run = true;
                    }
                }
            }
            None => c.steering.reset(),
        }
        pl.update(&c.assets, &input, dt);
    }
    last
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_lifestone_known_is_the_way_to_a_far_counter() {
    // Rawrtherton, south of Holtburg at 0xA87C0006 with an Arcanum Broker to sell to, walked
    // 8.5 km for 33 minutes: he had logged in, and the client had not kept where his
    // lifestone was. With it known, /lifestone and the Town Network make it a short trip.
    let mut c =
        crate::testkit::standing_in_the_field(31, 0xA87C_0006, Vec3::new(23.8, 140.4, 26.3));
    c.world.player_guid = Some(crate::testkit::ME);
    let holtburg = ac_world::landmarks::nearest_lifestone(Vec2::new(32532.0, 34567.0))
        .expect("Holtburg's lifestone");
    let at = holtburg.at;
    c.world.stats.set_recall_position(
        ac_world::recalls::position_type::SANCTUARY,
        ac_world::object::Position::new_flat(
            holtburg.cell,
            at - ac_world::landblock_origin(holtburg.cell),
        ),
    );
    assert!(c.travel_to(Vec2::new(36064.7, 30639.0)));
    let trip = c.travel.trip.as_ref().expect("a trip");
    let first = format!("{:?}", trip.steps.first());
    assert!(first.contains("/lifestone"), "first step {first}");
    assert!(trip.seconds < 600.0, "{:.0} s", trip.seconds);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_facility_hub_is_walked_down_to_its_lower_portals() {
    // Blargerton, on his way to the Tusker Barracks, landed in the Facility Hub and stood: the
    // berths of the portals on its upper floor blanked out the corridors under them, and the
    // graph had no way down to the Tusker portals 18 m below.
    let o = ac_world::landblock_origin(0x8A02_0000);
    let landed = Vec3::new(26558.4, 298.0, 6.0);
    let mut c = crate::testkit::standing_in_the_field(31, 0x8A02_0212, landed - o);
    c.world.player_guid = Some(crate::testkit::ME);
    let t0 = Instant::now();
    assert!(c.travel_to(Vec2::new(46257.1, 24399.7)));
    let dt = 0.05;
    let mut first = None;
    for frame in 0..30 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        let goal = c.step_goal(now).and_then(Goal::place).map(|p| p.at);
        first = first.or(goal);
        c.tick_player(crate::player::Input::default(), dt, now);
        let at = c.player.as_ref().unwrap().world_position();
        if goal == first && first.is_some_and(|g| at.distance(g) < 1.5) {
            return;
        }
    }
    let at = c.player.as_ref().unwrap().world_position() - o;
    panic!(
        "not at the first portal after 30 s: at {at}, it is at {:?}",
        first.map(|g| g - o)
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_stairs_up_to_a_scrivener_are_walked_down_too() {
    // Blargerton, upstairs by the Scrivener of Creature Magic in Holtburg, set off for Boddry's
    // counter and stood: the graph had the stairs up and none down, and the journey's first two
    // points lie on the block line, which the steering did not plan to.
    let mut c =
        crate::testkit::standing_in_the_field(30, 0xA9B3_0108, Vec3::new(185.5, 88.3, 119.6));
    c.world.player_guid = Some(crate::testkit::ME);
    let boddry = Vec2::new(32538.6, 34266.0);
    let t0 = Instant::now();
    assert!(c.travel_to(boddry));
    let dt = 0.05;
    for frame in 0..60 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_player(crate::player::Input::default(), dt, now);
        let at = c.player.as_ref().unwrap().world_position();
        if frame == 10 * 20 {
            assert!(at.z < 118.0, "still on the upper floor after 10 s at {at}");
        }
    }
    let at = c.player.as_ref().unwrap().world_position().truncate();
    assert!(
        at.distance(boddry) <= 2.0 * ARRIVE,
        "stopped {:.0} m short",
        at.distance(boddry)
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_out_of_a_shop_to_a_spot_outside_the_door_reaches_the_next_counter() {
    // Inside Archmage Cindrue's shop, where a scenario's mage stood four minutes: from indoors
    // the block's graph finds no way to Shopkeeper Renald 112 m off, but it does to a spot
    // outside the door, and from there the journey on is an ordinary walk.
    let mut c =
        crate::testkit::standing_in_the_field(20, 0xA9B4_0117, Vec3::new(151.8, 129.8, 66.0));
    let renald = Vec2::new(32587.2, 34578.3);
    c.frame_at = Instant::now();
    assert!(
        c.travel_to(Vec2::new(32588.0, 34691.0)),
        "8 m out, on the way in"
    );
    walk_the_journey(&mut c, 20.0);
    let cell = c.player.as_ref().unwrap().cell;
    assert!(cell & 0xFFFF < 0x100, "outdoors, not {cell:#010x}");
    c.end_trip();
    c.frame_at = Instant::now();
    assert!(c.travel_to(renald));
    walk_the_journey(&mut c, 90.0);
    let at = c.player.as_ref().unwrap().world_position().truncate();
    assert!(
        at.distance(renald) <= 2.0 * ARRIVE,
        "stopped {:.0} m short",
        at.distance(renald)
    );
}

/// Walk `c` at `target` for `seconds`, steered or straight, as `tick_player` does.
fn drive(c: &mut Client, target: Vec3, block: u32, steer: bool, seconds: f32) {
    use crate::player::Input;
    let dt = 1.0 / 20.0;
    let stop = 0.5;
    let t0 = Instant::now();
    for frame in 0..(seconds / dt) as u32 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        let pl = c.player.as_mut().unwrap();
        let aim = if steer {
            let mut standing = crate::Standing {
                player: pl,
                pathfinder: &mut c.pathfinder,
            };
            let to = ac_world::Place {
                at: target,
                cell: block,
            };
            c.steering.steer(&mut standing, to, stop, now)
        } else {
            ac_nav::Aim::Go(target)
        };
        // As `tick_player` does: stop at the goal, and otherwise walk at the aim however near.
        let mut input = Input::default();
        let there = Vec2::new(
            target.x - pl.world_position().x,
            target.y - pl.world_position().y,
        )
        .length()
            <= stop;
        if let (ac_nav::Aim::Go(at), false) = (aim, there) {
            let d = at - pl.world_position();
            let flat = Vec2::new(d.x, d.y);
            if flat.length() > 1e-3 {
                pl.heading = (-flat.x).atan2(flat.y);
            }
            pl.step_cap = Some(flat.length());
            pl.pace_cap = if steer { c.steering.pace() } else { None };
            input.forward = 1.0;
            input.run = true;
        }
        pl.update(&c.assets, &input, dt);
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_character_in_a_pocket_among_props_is_planned_out_of_it() {
    // Two pockets among props, at the Mosswart ground and beside the Academy spawn: the body
    // walked in, so a walk-tested start exists and the plan from inside leads out.
    for (block, cell, from, pocket, goal) in [
        (
            0xBAAD_0000u32,
            0xBAAD_0017u32,
            Vec3::new(58.9, 156.0, 88.9),
            Vec3::new(61.4, 148.8, 88.4),
            Vec3::new(66.1, 131.1, 88.0),
        ),
        (
            0x8602_0000,
            0x8602_01AD,
            Vec3::new(12.3, -28.5, 0.0),
            Vec3::new(14.5, -25.5, 0.0),
            Vec3::new(22.1, -19.1, 0.0),
        ),
    ] {
        let origin = ac_world::landblock_origin(block);
        let mut c = crate::testkit::standing_in_the_field(20, cell, from);
        drive(&mut c, origin + pocket, block, false, 4.0);
        c.steering.reset();
        let to = ac_world::Place {
            at: origin + goal,
            cell: block,
        };
        let plan = c.plan_walk(to, 0.5);
        assert!(
            matches!(plan, ac_nav::routing::Planned::Route(_)),
            "no plan out of the pocket in {block:#010x}: {plan:?}"
        );
        drive(&mut c, origin + goal, block, true, 30.0);
        let at = c.player.as_ref().unwrap().world_position() - origin;
        assert!(
            at.truncate().distance(goal.truncate()) <= 2.0,
            "stuck at {at:?} in {block:#010x}, short of {goal:?}"
        );
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_character_against_a_bookcase_walks_round_it() {
    // Blargerton in the Holtburg Dungeon, squeezed between a row of bookcases and a chest
    // 0.75 m apart, stood 12 min: the graph nodes nearest him were snapped out to the far sides
    // of the two, so every plan began behind the bookcases and the body never got there.
    let block = 0x01F6_0000u32;
    let origin = ac_world::landblock_origin(block);
    let from = Vec3::new(35.3157, -51.0781, 0.0);
    let corpse = Vec3::new(30.3719, -51.8906, 0.0042);
    let mut c = crate::testkit::standing_in_the_field(25, 0x01F6_0233, from);
    let to = ac_world::Place {
        at: origin + corpse,
        cell: block,
    };
    let path = match c.plan_walk(to, 0.5) {
        ac_nav::routing::Planned::Route(r) => r.points(),
        other => panic!("no way round: {other:?}"),
    };
    assert!(
        path[0].x - origin.x > 34.87,
        "starts behind the bookcases: {path:?}"
    );
    drive(&mut c, origin + corpse, block, true, 30.0);
    let at = c.player.as_ref().unwrap().world_position() - origin;
    assert!(
        at.truncate().distance(corpse.truncate()) <= 1.0,
        "stuck at {at:?}, short of {corpse:?}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_planner_answers_from_the_region() {
    // "If there's no path to the corpse, don't bother": asked once as the walk sets off. In the
    // Holtburg Dungeon, beside the bookcases, the room round them is reachable and the top of a
    // bookcase is not.
    let block = 0x01F6_0000u32;
    let origin = ac_world::landblock_origin(block);
    let mut c =
        crate::testkit::standing_in_the_field(25, 0x01F6_0224, Vec3::new(30.37, -51.89, 0.0));
    let round = Place {
        at: origin + Vec3::new(36.0, -54.0, 0.0),
        cell: 0x01F6_0233,
    };
    let planned = c.plan_walk(round, 0.25);
    assert!(
        matches!(planned, ac_nav::routing::Planned::Route(_)),
        "round the bookcases: {planned:?}"
    );
    // On top of a bookcase, 1.9 m up: the planner checks the last leg, so no route ends there.
    let on_top = Place {
        at: origin + Vec3::new(34.68, -50.7, 1.915),
        cell: 0x01F6_0224,
    };
    let planned = c.plan_walk(on_top, 2.5);
    assert!(
        matches!(planned, ac_nav::routing::Planned::NoWay(_)),
        "{planned:?}"
    );
    // Another block is past the region: the journey planner's.
    let far = Place {
        at: Vec3::new(10.0, 10.0, 0.0),
        cell: 0x0101_0001,
    };
    let planned = c.plan_walk(far, 0.25);
    assert_eq!(
        planned,
        ac_nav::routing::Planned::NoWay(ac_nav::routing::NoWay::OutOfRegion)
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_mine_is_walked_down_to_its_floor() {
    // The mine at ACB5: a door at 60 m, stairs, a ramp, and a floor at 40.4 where Small
    // Fledgling Mukkirs live. The graph found no way in or out (an overlay cell's floor over
    // the ramp, a door frame and a landing's lip the body slides past), so casters stood on
    // the hill above them "getting them in sight" and a seller stood 390 s inside.
    let block = 0xACB5_0000u32;
    let origin = ac_world::landblock_origin(block);
    let outside = Vec3::new(103.0, 162.5, 60.0);
    let bottom = Vec3::new(125.5, 134.1, 40.4);
    let mut c = crate::testkit::standing_in_the_field(21, 0xACB5_0027, outside);
    drive(&mut c, origin + bottom, 0xACB5_01E2, true, 60.0);
    let at = c.player.as_ref().unwrap().world_position() - origin;
    assert!(
        at.distance(bottom) <= 1.5,
        "stopped at {at:?}, short of the mine's floor"
    );
    c.steering.reset();
    drive(&mut c, origin + outside, block, true, 60.0);
    let at = c.player.as_ref().unwrap().world_position() - origin;
    assert!(
        at.truncate().distance(outside.truncate()) <= 2.0,
        "stopped at {at:?} on the way out"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_goal_on_a_roof_is_walked_to_on_the_roof() {
    // A Mite Sentry on the roof of a building in 0xBDAF, 4.3 m over a caster inside. The goal
    // outdoors and far above the terrain read as floating off a hillside and was dropped to the
    // ground, so the walk ended under the creature; the way up is a ramp round the back.
    let block = 0xBDAF_0000u32;
    let origin = ac_world::landblock_origin(block);
    let mut c =
        crate::testkit::standing_in_the_field(20, 0xBDAF_0103, Vec3::new(181.0, 129.6, 92.1));
    let roof = origin + Vec3::new(181.0, 129.6, 96.4);
    let me = c.my_position().unwrap();
    let assets = c.assets.clone();
    let path = match c.plan_walk(
        ac_world::Place {
            at: roof,
            cell: block,
        },
        0.5,
    ) {
        ac_nav::routing::Planned::Route(r) => r.points(),
        other => panic!("no way up: {other:?}"),
    };
    let shown = path.iter().map(|w| *w - origin).collect::<Vec<_>>();
    let end = *path.last().unwrap();
    assert!(
        end.distance(roof) <= 0.5,
        "climbs to the roof rather than stopping under it: {shown:?}"
    );
    // And the body walks every leg of the way up, the ramp included.
    let pl = c.player.as_mut().unwrap();
    let cap = pl.capsule();
    let walked = pl.on_ground(&assets, block, |ground, _| {
        let mut from = (me, 0xBDAF_0103);
        path.iter().all(|&p| {
            let walks = ground.body_reaches(from.0, from.1, p, &cap);
            from = (p, ac_scene::wayfind::locate(ground, p));
            walks
        })
    });
    assert_eq!(walked, Some(true), "{shown:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_ground_reached_through_a_one_way_portal_has_a_way_home_on_foot() {
    // Where a scenario's caster ran out of tapers: the Mosswart ground, reached from Holtburg
    // through a portal with none back, 3.5 km from town and 2.5 km from Magus Guthima.
    let mut c =
        crate::testkit::standing_in_the_field(20, 0xBAAD_0017, Vec3::new(65.4, 144.0, 88.0));
    for goal in [Vec2::new(32532.0, 34567.1), Vec2::new(38076.7, 32340.6)] {
        c.travel = Default::default();
        assert!(set_off(&mut c, on_map(goal)).fine(), "no way to {goal:?}");
        let steps = c.travel_trip().map(|t| t.steps.clone());
        assert_eq!(
            steps,
            Some(vec![Step::Walk(Place::on_map(goal))]),
            "the whole way on foot"
        );
        assert!(
            c.travel_route().is_some_and(|r| r.len() > 2),
            "routed over the terrain"
        );
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_corpse_in_the_holtburg_dungeon_is_walked_to_from_its_portal() {
    let assets = crate::testkit::game_data();
    let rooms = assets.block_collision(0x01F6_0000).unwrap();
    let mut c = Client::offline(assets.clone());
    // Both corpses recovery walked at from the arrival rooms, on the
    // local server, and never reached.
    for corpse in [
        Vec2::new(220.832_12, 47_190.047),
        Vec2::new(239.048_95, 47_221.76),
    ] {
        let (floor, cell) = rooms
            .world
            .floor_at(corpse.extend(10.0), 10.0, 60.0)
            .expect("the corpse lies on a floor of the dungeon");
        eprintln!("corpse {corpse:?}: floor {floor:.1} in {cell:#010x}");
        // Where the Holtburg Dungeon's portal drops a character.
        crate::testkit::stand(&mut c, 0x01F6_0289, Vec3::new(96.7, -10.0, 0.0));
        c.steering.reset();
        let place = Place {
            at: corpse.extend(floor),
            cell,
        };
        assert!(
            set_off(&mut c, within_reach(place)).fine(),
            "no way to {corpse:?}"
        );
        assert_eq!(
            c.travel_trip().map(|t| t.steps.clone()),
            Some(vec![Step::Walk(place)])
        );
        walk_the_journey(&mut c, 180.0);
        let pl = c.player.as_ref().unwrap();
        let at = pl.world_position();
        let origin = ac_world::landblock_origin(pl.cell);
        assert!(
            at.truncate().distance(corpse) <= 2.0 * ARRIVE,
            "stopped at {:?} in {:#010x}, {:.0} m from the corpse at {corpse:?} \
             (still travelling {})",
            at - origin,
            pl.cell,
            at.truncate().distance(corpse),
            c.traveling()
        );
        c.end_trip();
    }
}

/// Where Blargerton stood in 0x0286 on Coldeve, and his corpse on the floor below.
fn below_in_0286(c: &mut Client) -> Place {
    let rooms = c.assets.block_collision(0x0286_0000).unwrap();
    let origin = ac_world::landblock_origin(0x0286_0000);
    let start = Vec2::new(419.98, 25_673.98);
    let corpse = Vec2::new(386.725, 25_627.996);
    let (z, cell) = rooms
        .world
        .floor_at(start.extend(10.0), 10.0, 60.0)
        .unwrap();
    let below = rooms.world.floor_at(corpse.extend(z), 0.5, 60.0).unwrap();
    assert!(below.0 < z - 3.0, "a floor below: {below:?}");
    crate::testkit::stand(c, cell, (start - origin.truncate()).extend(z - origin.z));
    c.steering.reset();
    Place {
        at: corpse.extend(below.0),
        cell: below.1,
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_corpse_on_a_floor_below_in_a_dungeon_is_walked_to() {
    let mut c = Client::offline(crate::testkit::game_data());
    let below = below_in_0286(&mut c);
    let corpse = below.at.truncate();
    assert!(
        set_off(&mut c, within_reach(below)).fine(),
        "no way to the corpse"
    );
    walk_the_journey(&mut c, 180.0);
    let at = c.player.as_ref().unwrap().world_position().truncate();
    assert!(
        at.distance(corpse) <= 2.0 * ARRIVE,
        "{:.1} m short",
        at.distance(corpse)
    );
}

/// A Holtburg Dungeon room, where `c` is set down, and the ledge 9.5 m over it that nothing
/// climbs to: where it stands, and the ledge's place.
fn under_the_01f6_ledge(c: &mut Client) -> (Vec3, Place) {
    let rooms = c.assets.block_collision(0x01F6_0000).unwrap();
    let origin = ac_world::landblock_origin(0x01F6_0000);
    let start = Vec3::new(223.5, 47_158.5, 0.0);
    let (z, cell) = rooms.world.floor_at(start, 0.6, 1.5).unwrap();
    let ledge = Vec3::new(262.0, 47_182.0, 9.5);
    let (high, ledge_cell) = rooms.world.floor_at(ledge, 0.6, 1.5).unwrap();
    crate::testkit::stand(c, cell, start.with_z(z) - origin);
    c.steering.reset();
    let place = Place {
        at: ledge.with_z(high),
        cell: ledge_cell,
    };
    (start.with_z(z), place)
}

/// [`Client::set_off`] as the hand would, the frame's clock set to now.
fn set_off(c: &mut Client, goal: Goal) -> crate::did::Did {
    c.frame_at = Instant::now();
    c.set_off(crate::Owner::Hand, goal, c.frame_at)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_whose_first_walk_has_no_way_is_refused_at_once() {
    // From the room to the ledge: the first walk is planned as the journey sets off, and refused.
    // Flying, the dungeon's ledge is flown to instead (`fly_journey`); by the game's rules, not.
    let mut c = Client::offline(crate::testkit::game_data());
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let (start, ledge) = under_the_01f6_ledge(&mut c);
    let did = set_off(&mut c, within_reach(ledge));
    let why = did.because().map(|b| b.what.clone());
    assert!(
        why.as_ref().is_some_and(|w| w.contains("Planner")),
        "{did:?}"
    );
    assert!(!c.traveling(), "still travelling");
    assert!(c.going.is_none(), "a walk was left in the slot");
    assert!(!c.journey_to(ledge, ARRIVE), "set off the second time");
    let me = c.my_position().unwrap();
    assert!(me.distance(start) < 0.01, "walked to {me}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_that_loses_a_step_is_planned_again_without_it() {
    // Handed a trip whose next portal stands on the ledge, as if just arrived in the room: the
    // mouth is refused on the first frame, the trip planned again has no step at it, and the
    // journey arrives at its goal.
    // Server-safe: a body that may fly flies to a dungeon's portal instead
    // (a_dungeons_portal_no_walk_reaches_is_flown_to_where_the_body_may_fly).
    let mut c = Client::offline(crate::testkit::game_data());
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let (start, ledge) = under_the_01f6_ledge(&mut c);
    let goal = c
        .standable_near(start, 10.0)
        .expect("built offline")
        .into_iter()
        .find(|p| p.at.distance(start) > 6.0)
        .expect("floor round the start");
    let trip = Trip {
        steps: vec![
            Step::Portal {
                name: "a portal on the ledge".into(),
                mouth: ledge,
                exit: Place::on_map(Vec2::new(32_532.0, 34_567.1)),
            },
            Step::Walk(goal),
        ],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(goal));
    c.frame_at = Instant::now();
    let first = c.walk_journey(c.frame_at);
    assert!(
        matches!(first, Some(crate::did::Did::Blocked(_))),
        "{first:?}"
    );
    let again = c.walk_journey(c.frame_at);
    assert!(
        again.as_ref().is_some_and(crate::did::Did::fine),
        "{again:?}"
    );
    let steps = c.travel_trip().map(|t| t.steps.clone());
    assert_eq!(steps, Some(vec![Step::Walk(goal)]), "planned again");
    walk_the_journey(&mut c, 30.0);
    let me = c.my_position().unwrap();
    assert!(!c.traveling(), "still travelling at {me}");
    assert!(
        me.distance(goal.at) <= ARRIVE,
        "stopped at {me}, short of {goal:?}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_with_no_way_after_a_hop_is_left_out_and_the_journey_planned_again() {
    // As if just come into the Holtburg Dungeon room by a portal, the ledge the trip's last walk:
    // the walk is refused on the first frame and the journey planned again from here without it
    // (refused when nothing else reaches the ledge), never walked from here again. A body that
    // may fly flies it instead (a_walk_with_no_way_is_flown_by_a_body_that_may_fly).
    let mut c = Client::offline(crate::testkit::game_data());
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let (start, ledge) = under_the_01f6_ledge(&mut c);
    let trip = Trip {
        steps: vec![Step::Walk(ledge)],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(ledge));
    c.travel.hopped = true;
    c.frame_at = Instant::now();
    let first = c.walk_journey(c.frame_at);
    assert!(
        matches!(first, Some(crate::did::Did::Blocked(_))),
        "{first:?}"
    );
    assert!(c.traveling(), "refused, not planned again");
    assert_eq!(c.travel.refused_walks.len(), 1);
    let again = c.walk_journey(c.frame_at);
    let me = c.my_position().expect("on its feet");
    assert!(me.distance(start) < 0.01, "walked to {me}");
    match c.travel_trip() {
        Some(t) => assert_ne!(t.steps.first(), Some(&Step::Walk(ledge)), "{t:?}"),
        None => assert!(
            matches!(again, Some(crate::did::Did::Blocked(_))),
            "{again:?}"
        ),
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_with_no_way_is_flown_by_a_body_that_may_fly() {
    // Blargerton walked for Ayan Baqur's Empty Mug, refused, and went through Black Spawn Den,
    // the Panopticon, gems and recalls to walk the same way again: nothing is out of a flight's
    // reach, so the journey is flown from where the walk was refused, and arrives.
    let mut c = Client::offline(crate::testkit::game_data());
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let origin = ac_world::landblock_origin(0x1135_0000);
    crate::testkit::stand(
        &mut c,
        0x1135_0020,
        Vec3::new(3345.0, 10366.5, 2.7) - origin,
    );
    c.steering.reset();
    let mug = Place {
        at: Vec3::new(3399.17, 10064.21, 51.75),
        cell: 0x1134_002C,
    };
    let trip = Trip {
        steps: vec![Step::Walk(mug)],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(mug));
    c.travel.hopped = true;
    let mut now = Instant::now();
    for _ in 0..2400 {
        if !c.traveling() {
            break;
        }
        c.frame_at = now;
        c.tick_player(crate::player::Input::default(), 0.05, now);
        c.pathfinder.settle(Duration::from_secs(5));
        now += Duration::from_millis(50);
    }
    let me = c.my_position().unwrap();
    assert_eq!(c.travel.why_refused, None);
    assert!(
        me.distance(mug.at) <= ARRIVE,
        "stopped at {me}, short of the mug"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_refused_after_a_recall_is_not_planned_again_from_its_landing() {
    // Blargerton, Portal Recall and a walk to Archmage Sammam al-Ashiz: refused 450 m into the
    // walk, the refusal held only there, and the same recall and walk were planned again for ever.
    let mut c = Client::offline(crate::testkit::game_data());
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let (start, ledge) = under_the_01f6_ledge(&mut c);
    let landed = Place {
        at: start + Vec3::new(0.0, 100.0, 0.0),
        cell: ledge.cell,
    };
    let trip = Trip {
        steps: vec![
            Step::Recall {
                spell: 2645,
                name: "Portal Recall".into(),
                exit: landed,
            },
            Step::Walk(ledge),
        ],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(ledge));
    c.travel.step = 1;
    c.travel.hopped = true;
    c.frame_at = Instant::now();
    let first = c.walk_journey(c.frame_at);
    assert!(
        matches!(first, Some(crate::did::Did::Blocked(_))),
        "{first:?}"
    );
    let from_landing = c.planning_place(landed);
    assert!(
        c.travel
            .refused_walks
            .iter()
            .any(|w| w.from == from_landing),
        "{:?}",
        c.travel.refused_walks
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_whose_end_stands_on_no_floor_is_refused_not_planned_again() {
    // A goal its own cell holds no floor under (Ketnan's counter, 0xF784039F, lies two blocks off
    // its block): every way there ends in that one walk, so after a hop it refuses the journey.
    let mut c = Client::offline(crate::testkit::game_data());
    let (start, ledge) = under_the_01f6_ledge(&mut c);
    let nowhere = Place {
        at: ledge.at - Vec3::new(0.0, 0.0, 5.0),
        cell: ledge.cell,
    };
    let trip = Trip {
        steps: vec![Step::Walk(nowhere)],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(nowhere));
    c.travel.hopped = true;
    c.frame_at = Instant::now();
    let first = c.walk_journey(c.frame_at);
    assert!(
        matches!(first, Some(crate::did::Did::Blocked(_))),
        "{first:?}"
    );
    assert!(
        !c.traveling(),
        "planned again round a goal no floor holds: {first:?}"
    );
    let me = c.my_position().expect("on its feet");
    assert!(me.distance(start) < 0.01, "walked to {me}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_portal_in_a_hall_is_walked_to_on_its_own_floor() {
    // From Archmage Cindrue's first floor at 69, the Holtburg Meeting Hall Portal's mouth at 96:
    // the stretch is the mouth on its own floor and in its own cell.
    let hall = ac_world::portals::named("Holtburg Meeting Hall Portal")
        .into_iter()
        .find(|p| p.from_cell == 0xA9B4_017A)
        .expect("the Holtburg meeting hall portal is in the data");
    let mut c =
        crate::testkit::standing_in_the_field(20, 0xA9B4_011B, Vec3::new(152.3, 132.5, 69.0));
    let exit = Place {
        at: hall.to,
        cell: hall.to_cell,
    };
    assert!(c.journey_to(exit, ARRIVE), "no way through the hall");
    let first = c.travel_trip().and_then(|t| t.steps.first().cloned());
    assert!(matches!(first, Some(Step::Portal { .. })), "{first:?}");
    let stretch = c.going.as_ref().and_then(|g| g.goal.place());
    let stretch = stretch.expect("no stretch in the slot");
    assert_eq!(stretch.cell, 0xA9B4_017A);
    assert!((stretch.at.z - 96.0).abs() < 0.01, "{stretch:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_to_an_indoor_goal_arrives_in_its_cell() {
    // From the A9B2 platform to Archmage Cindrue upstairs (0xA9B4011B), 440 m: a corridor
    // stretch, then into the house and up the stairs, ending in that cell on that floor.
    let local = Vec3::new(78.2, 85.9, 97.5);
    let cell = ac_world::outdoor_cell(0xA9B2_0000, local);
    let mut c = crate::testkit::standing_in_the_field(20, cell, local);
    let upstairs = Place {
        at: ac_world::landblock_origin(0xA9B4_011B) + Vec3::new(152.3, 132.5, 69.0),
        cell: 0xA9B4_011B,
    };
    assert!(
        set_off(&mut c, within_reach(upstairs)).fine(),
        "no way upstairs"
    );
    assert!(c.travel_route().is_some(), "not walked by a corridor");
    walk_the_journey(&mut c, 400.0);
    let pl = c.player.as_ref().unwrap();
    let me = pl.world_position();
    assert!(!c.traveling(), "still travelling at {me}");
    assert_eq!(pl.cell, 0xA9B4_011B, "ended at {me}");
    let d = me - upstairs.at;
    assert!(
        d.truncate().length() <= ARRIVE && d.z.abs() <= crate::SAME_FLOOR,
        "{me}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_overland_walk_is_planned_a_region_at_a_time() {
    // The Mosswart ground toward Holtburg, 3.5 km on foot: each stretch ends inside the blocks
    // round where it was asked, is routed before a step, and the body keeps moving.
    let mut c =
        crate::testkit::standing_in_the_field(20, 0xBAAD_0017, Vec3::new(65.4, 144.0, 88.0));
    let holtburg = Vec2::new(32_532.0, 34_567.1);
    assert!(set_off(&mut c, on_map(holtburg)).fine(), "no way home");
    let mut stretches = Vec::new();
    let mut at = Vec::new();
    let mut last = None;
    walk_watching(&mut c, 90.0, |c, now| {
        let me = c.my_position().unwrap();
        let stretch = c.going.as_ref().and_then(|g| g.goal.place());
        if let Some(s) = stretch.filter(|_| stretch != last) {
            let (block, there) = (
                (me.truncate() / 192.0).floor(),
                (s.at.truncate() / 192.0).floor(),
            );
            assert!(
                (block - there).abs().max_element() <= 1.0,
                "{s:?} from {me}"
            );
            assert!(
                c.steering.remaining(me).is_some(),
                "not routed to {s:?} from {me}"
            );
            stretches.push(s);
        }
        last = stretch;
        if at
            .last()
            .is_none_or(|(t, _)| now.duration_since(*t) >= Duration::from_secs(10))
        {
            at.push((now, me));
        }
    });
    assert!(stretches.len() >= 2, "{stretches:?}");
    let moved: Vec<f32> = at.windows(2).map(|w| w[0].1.distance(w[1].1)).collect();
    assert!(moved.iter().all(|m| *m > 20.0), "stood: {moved:?}");
}

/// A level-20 follower in the Holtburg field on its journey after a leader 400 m east, the
/// journey then ended by a refusal whose replan found no way: the goal is left, no trip.
fn after_a_failed_replan() -> (Client, Vec2, Instant) {
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 20);
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let me = c.my_position().expect("on its feet");
    let mut leader = crate::testkit::mate(0x5000_0002, "Verity");
    leader.leader = true;
    leader.leads = true;
    leader.cell = 0xA9B4_0019;
    leader.world = me + Vec3::new(400.0, 0.0, 0.0);
    c.autoplay.team = crate::testkit::view_of(vec![leader]);
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(c.is_follow_journey(), "following planned no journey");
    let goal = c.travel_goal_xy().expect("a goal");
    c.cancel_travel_keeping_refusals();
    assert!(!c.traveling());
    assert_eq!(c.travel_goal_xy(), Some(goal));
    (c, goal, now)
}

/// Kill `c` at `now`, as the recovery sees a death.
fn die(c: &mut Client, now: Instant) {
    c.world.stats.name = "Bryn".into();
    c.world.stats.attributes[1].base = 100;
    c.world.stats.vitals[0].current = 0;
    c.tick_autoplay(now);
    assert_eq!(c.autoplay.step, Some("recover"));
}

/// Up at the lifestone with no death spot to go back to, at `t`: the recovery finishes.
fn back_from_the_dead(c: &mut Client, t: Instant) -> Instant {
    c.world.stats.vitals[0].current = 100;
    let rec = &mut c.autoplay.recovery;
    rec.phase = crate::recovery::Phase::Landed;
    rec.since = t;
    rec.death = None;
    let t = t + Duration::from_secs(5);
    c.tick_autoplay(t);
    assert!(!c.autoplay.recovery.active(), "the recovery did not finish");
    for n in 1..=5 {
        c.tick_autoplay(t + Duration::from_millis(100 * n));
    }
    t
}

#[test]
fn a_stop_after_a_failed_replan_leaves_no_goal_for_a_death_to_keep() {
    // Refused at a portal after the leader with no other way, then stopped, then dead before
    // any other journey: the recovery kept the goal left over and walked back to it after.
    let (mut c, goal, now) = after_a_failed_replan();
    c.autoplay.config.team.follow = false;
    c.tick_autoplay(now + Duration::from_millis(100));
    assert_eq!(c.travel_goal_xy(), None, "the goal outlived the stop");
    die(&mut c, now + Duration::from_millis(200));
    assert_eq!(
        c.autoplay.recovery.trip, None,
        "kept for after the recovery"
    );
    back_from_the_dead(&mut c, now + Duration::from_secs(1));
    assert!(
        !(c.traveling() && c.travel_goal_xy() == Some(goal)),
        "it set off for where the leader was when following stopped"
    );
}

#[test]
fn a_death_while_led_keeps_no_goal_left_by_a_failed_replan() {
    // Dead while still following, and stopped before the recovery hands its trip back.
    let (mut c, goal, now) = after_a_failed_replan();
    die(&mut c, now + Duration::from_millis(100));
    assert_eq!(
        c.autoplay.recovery.trip, None,
        "kept for after the recovery"
    );
    c.autoplay.config.team.follow = false;
    back_from_the_dead(&mut c, now + Duration::from_secs(1));
    assert_eq!(c.autoplay.resume_trip, None);
    assert!(
        !(c.traveling() && c.travel_goal_xy() == Some(goal)),
        "it set off for where the leader was when it died"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_put_down_for_a_fight_is_resumed_to_its_place() {
    // Bound upstairs to Archmage Cindrue from the Holtburg lifestone, a swing breaks it off:
    // picked up again, it is bound for that floor's cell, not the map point under it.
    let mut c = crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    let upstairs = Place {
        at: ac_world::landblock_origin(0xA9B4_011B) + Vec3::new(152.3, 132.5, 69.0),
        cell: 0xA9B4_011B,
    };
    assert!(c.journey_to(upstairs, ARRIVE), "no way upstairs");
    c.remember_journey();
    c.interrupt_travel("attacking");
    assert!(!c.traveling());
    assert!(c.autoplay_resume_journey(), "not taken up again");
    assert_eq!(c.journey_goal(), Some(within_reach(upstairs)));
    let end = c.travel_trip().and_then(|t| t.steps.last().cloned());
    assert_eq!(end, Some(Step::Walk(upstairs)));
}

/// The end of an autoplay tick in which `row` acted, as `tick_autoplay` closes one.
fn tick_as(c: &mut Client, row: &'static str, now: Instant) {
    c.autoplay.tick += 1;
    c.frame_at = now;
    c.autoplay.step = Some(row);
    c.settle_going();
}

/// `n` frames of the body (`tick_player`) from `now`, a twentieth of a second apart, each waiting
/// out the planner's thread as a frame's real time would; the clock after.
fn frames(c: &mut Client, now: Instant, n: u32) -> Instant {
    let mut t = now;
    for _ in 0..n {
        c.tick_player(crate::player::Input::default(), 0.05, t);
        c.pathfinder.settle(Duration::from_secs(5));
        t += Duration::from_millis(50);
    }
    t
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_stands_while_its_row_stands_aside() {
    // Grow's journey 250 m east of the Holtburg lifestone. While the fight row acts the stretch
    // leaves the slot and the body stands, trip and step kept; grow acts again and it walks on.
    let mut c = crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.enabled = true;
    let me = c.my_position().expect("on its feet");
    c.autoplay.running = Some("grow");
    let east = Place::on_map(me.truncate() + Vec2::new(250.0, 0.0));
    c.frame_at = Instant::now();
    assert!(c.journey_to(east, ARRIVE), "no way east");
    c.autoplay.running = None;
    let mut now = c.frame_at;
    for _ in 0..10 {
        tick_as(&mut c, "grow", now);
        now = frames(&mut c, now, 2);
    }
    let walked = c.my_position().expect("on its feet");
    assert!(walked.distance(me) > 2.0, "never walked");
    let (trip, step) = (c.travel_trip().cloned(), c.travel_progress());
    tick_as(&mut c, "fight", now);
    now = frames(&mut c, now, 2);
    let stood = c.my_position().expect("on its feet");
    for _ in 0..20 {
        tick_as(&mut c, "fight", now);
        now = frames(&mut c, now, 2);
        assert!(
            c.going.as_ref().is_none_or(|g| !g.journey),
            "a stretch walked"
        );
    }
    let here = c.my_position().expect("on its feet");
    assert!(
        here.distance(stood) < 0.1,
        "walked {:.1} m",
        here.distance(stood)
    );
    assert!(c.traveling(), "the journey ended");
    assert_eq!(
        (c.travel_trip().cloned(), c.travel_progress()),
        (trip, step)
    );
    let plans = c.pathfinder.plans;
    for _ in 0..10 {
        tick_as(&mut c, "grow", now);
        now = frames(&mut c, now, 2);
    }
    let stretch = c.going.as_ref().filter(|g| g.journey).map(|g| g.owner);
    assert_eq!(stretch, Some(crate::Owner::Step("grow")));
    assert_eq!(c.pathfinder.plans, plans + 1, "not one stretch planned");
    let on = c.my_position().expect("on its feet");
    assert!(on.distance(here) > 2.0, "stood on after grow acted");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_whose_row_is_passed_over_is_put_down() {
    // The town run's journey 250 m east, then town runs switched off: the row is weighed worth
    // nothing, so its journey is put down on the next tick, not held with the body standing.
    let mut c = crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.enabled = true;
    let me = c.my_position().expect("on its feet");
    c.autoplay.running = Some("town run");
    let east = Place::on_map(me.truncate() + Vec2::new(250.0, 0.0));
    c.frame_at = Instant::now();
    assert!(c.journey_to(east, ARRIVE), "no way east");
    c.autoplay.running = None;
    c.autoplay.config.growth.town_runs = false;
    c.tick_autoplay(c.frame_at);
    assert_ne!(c.autoplay.step, Some("town run"));
    assert!(!c.traveling(), "held for a row that is never run");
    assert!(c.journey_broken_off(), "put down reads as refused");
}

#[test]
fn a_journey_of_no_row_says_travelling() {
    // A script's journey, autoplay on and no row acting: the status says where it goes.
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 20);
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.enabled = true;
    let me = c.my_position().expect("on its feet");
    // Past the region, under way whatever the planner answers: offline there is no terrain.
    c.travel_to(me.truncate() + Vec2::new(400.0, 0.0));
    assert!(c.traveling(), "no journey");
    c.tick_autoplay(Instant::now());
    assert_eq!(c.autoplay.step, None, "a row acted");
    assert_eq!(c.autoplay.doing, crate::autoplay::Doing::Traveling);
    assert!(
        c.autoplay.status.starts_with("travelling to"),
        "{}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_put_down_for_a_fight_arrives_at_its_place() {
    // A script's journey from the Holtburg lifestone to Archmage Cindrue upstairs; a swing breaks
    // it off 5 s in, and the resume row walks it to her floor's cell.
    let mut c = crate::testkit::standing_in_the_field(20, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.enabled = true;
    let upstairs = Place {
        at: ac_world::landblock_origin(0xA9B4_011B) + Vec3::new(152.3, 132.5, 69.0),
        cell: 0xA9B4_011B,
    };
    c.frame_at = Instant::now();
    assert!(c.journey_to(upstairs, ARRIVE), "no way upstairs");
    let start = c.my_position().expect("on its feet");
    let set_off = c.frame_at;
    let mut now = frames(&mut c, set_off, 100);
    assert!(
        c.my_position().expect("on its feet").distance(start) > 5.0,
        "never walked"
    );
    c.autoplay.running = Some("fight");
    c.remember_journey();
    c.interrupt_travel("attacking");
    c.autoplay.running = None;
    tick_as(&mut c, "fight", now);
    assert!(!c.traveling(), "the swing left the journey under way");
    for _ in 0..600 {
        c.autoplay.running = Some("resume the journey");
        let acted = c.autoplay_resume_journey();
        c.autoplay.running = None;
        if !acted {
            break;
        }
        tick_as(&mut c, "resume the journey", now);
        now = frames(&mut c, now, 2);
    }
    let pl = c.player.as_ref().expect("on its feet");
    let me = pl.world_position();
    assert!(!c.traveling(), "still travelling at {me}");
    assert_eq!(pl.cell, 0xA9B4_011B, "ended at {me}");
    assert!(
        crate::body::server_walk::reached(me, upstairs.at, ARRIVE),
        "{me}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_portal_that_says_too_recently_is_stepped_back_from_and_walked_into_again() {
    // The Town Network passes portal to portal faster than ACE's 3.5 s allows: weenie error
    // 0x04A7. Standing in the mouth never takes the character, and waited out it was left out.
    let holtburg = 0xA9B4_0019;
    let mut c = crate::testkit::standing_at(holtburg, Vec3::new(84.0, 7.1, 94.0));
    let me = c.my_position().unwrap();
    let mouth = c.place_at(me);
    let trip = Trip {
        steps: vec![Step::Portal {
            name: "Portal to Town Network".into(),
            mouth,
            exit: Place::on_map(Vec2::new(44_170.4, 9_636.1)),
        }],
        seconds: 10.0,
    };
    let exit = Place::on_map(Vec2::new(44_170.4, 9_636.1));
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    let now = Instant::now();
    c.portal_too_soon(0x0474, now);
    assert!(
        c.travel.state.too_soon.is_none(),
        "another error is not this one"
    );
    c.portal_too_soon(0x04A7, now);
    let back = match c.step_goal(now) {
        Some(Goal::At { place, .. }) => place,
        other => panic!("{other:?}"),
    };
    let off = back.at.distance(me);
    assert!((2.0..=3.5).contains(&off), "stepped back {off:.1} m");
    match c.step_goal(now + PORTAL_COOLDOWN + Duration::from_millis(100)) {
        Some(Goal::At { place, .. }) => assert_eq!(place.at, mouth.at, "walked back in"),
        other => panic!("{other:?}"),
    }
    assert!(c.travel.state.too_soon.is_none() && c.traveling());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_portal_that_turns_us_away_is_left_out() {
    // Blargerton walked into the Castle of Baron Nuvillus portal 1146 times in four minutes:
    // "You must complete quest to use portal" (0x0474), and a stamina cast every ten seconds held
    // the journey, which reset the wait at the mouth before it could give up. Logged in standing
    // in it, its refusals were laid on the Hub's Tusker portals planned next, one by one.
    let castle = ac_world::portals::all()
        .iter()
        .find(|p| p.name == "Castle of Baron Nuvillus")
        .expect("the castle portal");
    let barracks = ac_world::portals::all()
        .iter()
        .find(|p| p.name == "Tusker Barracks" && p.from_cell >> 16 == 0x8A02)
        .expect("the Hub's Tusker Barracks portal");
    let local = castle.from - ac_world::landblock_origin(castle.from_cell);
    let mut c = crate::testkit::standing_at(castle.from_cell, local);
    let step = |p: &ac_world::portals::Portal| Step::Portal {
        name: p.name.clone(),
        mouth: Place {
            at: p.from,
            cell: p.from_cell,
        },
        exit: Place {
            at: p.to,
            cell: p.to_cell,
        },
    };
    let exit = Place::on_map(Vec2::new(17_320.0, 13_654.0));
    let trip = Trip {
        steps: vec![step(barracks)],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    c.travel.held = true;
    c.portal_turned_away(0x04A7);
    assert!(
        c.travel.refused.is_empty() && !c.travel.replan_due,
        "too recently passes"
    );
    c.portal_turned_away(0x0474);
    assert_eq!(
        c.travel.refused,
        vec![castle.from_xy()],
        "the castle, not the barracks"
    );
    assert!(!c.travel.replan_due, "the journey does not take the castle");
    // A journey that does take it is planned again without it.
    let trip = Trip {
        steps: vec![step(castle)],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    c.travel.held = true;
    c.portal_turned_away(0x0474);
    assert_eq!(c.travel.refused, vec![castle.from_xy()]);
    assert!(c.travel.replan_due, "planned again without it");
    c.portal_turned_away(0x0474);
    assert_eq!(c.travel.refused.len(), 1, "once");
}

#[test]
fn a_gem_below_its_level_is_no_way_to_go() {
    // A level-5 character used the Facility Hub Portal Gem (UseRequiresLevel 10) four times, 8 s
    // apart, "not high enough level" each time, and stood 32 s before going another way.
    const GEM: u32 = 0x80B6_F6BC;
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 5);
    crate::testkit::thing_in_the_pack(&mut c, GEM, "Facility Hub Portal Gem", 1);
    c.world.objects.get_mut(&GEM).unwrap().weenie_class_id = 49563;
    assert!(c.carried_gems().is_empty(), "planned below its level");
    c.world.stats.level = 10;
    assert_eq!(c.carried_gems().len(), 1, "left out at its level");
}

#[test]
fn a_gem_turned_away_for_level_is_left_out_at_once() {
    // A gem whose level the table does not know: the server's words leave it out at the first use.
    const GEM: u32 = 0x80B6_F6BD;
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 5);
    let exit = Place::on_map(Vec2::new(26_502.1, 312.6));
    let trip = Trip {
        steps: vec![Step::Gem {
            guid: GEM,
            name: "Facility Hub Portal Gem".into(),
            exit,
            summons: false,
        }],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    let now = Instant::now();
    // Heard before the gem is used, it answers some other use.
    c.hear_refusal("You are not high enough level to use that!", now);
    assert!(c.travel.refused_gems.is_empty() && !c.travel.replan_due);
    c.travel.state.gem_used = Some(now);
    c.hear_refusal("You are not high enough level to use that!", now);
    assert_eq!(c.travel.refused_gems, vec![GEM]);
    assert!(c.travel.replan_due, "planned again without it");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_portal_walked_into_again_after_too_recently_is_not_refused_as_stalled() {
    // Blargerton in the Town Network, off the Holtburg portal and into the Facility Hub's: turned
    // away, it stood in the mouth and the walk back in was refused, the Warden given up.
    let arrival = 0x0007_0145;
    let mut c = crate::testkit::standing_in_the_field(40, arrival, Vec3::new(70.0, -80.0, 0.0));
    let mouth = Place {
        at: Vec3::new(53.6, 1244.0, -0.1),
        cell: 0x0007_0126,
    };
    let exit = Place::on_map(Vec2::new(26_502.1, 312.6));
    let trip = Trip {
        steps: vec![Step::Portal {
            name: "Portal to Facility Hub".into(),
            mouth,
            exit,
        }],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    let mut now = Instant::now();
    let mut walked = false;
    for _ in 0..200 {
        now = frames(&mut c, now, 1);
        let at = c.my_position().expect("on its feet");
        if at.truncate().distance(mouth.at.truncate()) < 0.3 {
            walked = true;
            break;
        }
    }
    assert!(walked, "never reached the mouth");
    // The server answers a second later, as live.
    now = frames(&mut c, now, 20);
    c.portal_too_soon(0x04A7, now);
    now = frames(&mut c, now, 40);
    let back = c.my_position().expect("on its feet");
    let off = back.truncate().distance(mouth.at.truncate());
    assert!(off >= 2.0, "stood {off:.1} m off the mouth while it waited");
    let mut again = false;
    for _ in 0..80 {
        now = frames(&mut c, now, 1);
        let at = c.my_position().expect("on its feet");
        again |= at.truncate().distance(mouth.at.truncate()) < 0.3;
    }
    assert!(
        c.traveling(),
        "the journey ended: {:?}",
        c.travel.why_refused
    );
    assert!(c.travel.refused.is_empty(), "the mouth was left out");
    assert!(again, "never walked back into the mouth");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn lifestone_is_not_sent_again_while_its_first_is_still_under_way() {
    // ACE's /lifestone waits out its animation, 15.2 s on Coldeve, before the teleport: sent
    // again at 15 s, the second began in Holtburg as the first landed there.
    let mut c = crate::testkit::standing_in_the_field(40, 0x8F68_0014, Vec3::new(50.0, 50.0, 14.0));
    let exit = Place {
        at: Vec3::new(32532.0, 34567.0, 94.0),
        cell: 0xA9B4_0019,
    };
    let trip = ac_world::trip::Trip {
        steps: vec![
            ac_world::trip::Step::Recall {
                spell: ac_world::recalls::spell::FREE_LIFESTONE,
                name: "/lifestone".into(),
                exit,
            },
            ac_world::trip::Step::Walk(exit),
        ],
        seconds: 60.0,
    };
    let goal = crate::Goal::At {
        place: exit,
        within: 5.0,
    };
    crate::testkit::set_out_on(&mut c, trip, goal);
    let t0 = std::time::Instant::now();
    let at = |s: f32| t0 + std::time::Duration::from_secs_f32(s);
    c.step_goal(at(0.0));
    c.step_goal(at(1.0));
    assert_eq!(c.travel.state.recall_casts, 1, "the first /lifestone");
    c.step_goal(at(17.0));
    assert_eq!(c.travel.state.recall_casts, 1, "sent again at 16 s");
    c.step_goal(at(27.0));
    assert_eq!(c.travel.state.recall_casts, 2, "never sent again");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn lifestone_waits_for_a_spell_in_the_air_rather_than_be_turned_away_busy() {
    // Blargerton sent /lifestone 0.8 s into a Stamina to Mana cast, was told "You're too busy",
    // and stood 25 s waiting out the give-up clock before the second try.
    let mut c = crate::testkit::standing_in_the_field(40, 0x8F68_0014, Vec3::new(50.0, 50.0, 14.0));
    let exit = Place {
        at: Vec3::new(32532.0, 34567.0, 94.0),
        cell: 0xA9B4_0019,
    };
    let trip = ac_world::trip::Trip {
        steps: vec![
            ac_world::trip::Step::Recall {
                spell: ac_world::recalls::spell::FREE_LIFESTONE,
                name: "/lifestone".into(),
                exit,
            },
            ac_world::trip::Step::Walk(exit),
        ],
        seconds: 60.0,
    };
    let goal = crate::Goal::At {
        place: exit,
        within: 5.0,
    };
    crate::testkit::set_out_on(&mut c, trip, goal);
    let t0 = std::time::Instant::now();
    let at = |s: f32| t0 + std::time::Duration::from_secs_f32(s);
    c.autoplay.cast_sent = Some(at(0.0));
    c.step_goal(at(0.0));
    c.step_goal(at(1.0));
    assert_eq!(
        c.travel.state.recall_casts, 0,
        "sent behind the spell in the air"
    );
    c.autoplay.cast_sent = None;
    c.step_goal(at(1.5));
    assert_eq!(
        c.travel.state.recall_casts, 1,
        "not sent once the spell landed"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_recall_that_lands_elsewhere_than_planned_has_carried_us_off() {
    // Blargerton's Portal Recall was planned to the Tusker Guard dungeon from a stale saved
    // position and landed at the Tusker Barracks door: not "there", it was cast again 11 s later
    // and written off 15 s after that, and the next portal said "teleported too recently".
    let mut c = crate::testkit::standing_in_the_field(43, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    let planned = Place {
        at: ac_world::landblock_origin(0x5A48_01B5) + Vec3::new(40.0, -170.0, -6.0),
        cell: 0x5A48_01B5,
    };
    let trip = ac_world::trip::Trip {
        steps: vec![
            ac_world::trip::Step::Recall {
                spell: ac_world::recalls::spell::FREE_LIFESTONE,
                name: "Portal Recall".into(),
                exit: planned,
            },
            ac_world::trip::Step::Walk(planned),
        ],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(
        &mut c,
        trip,
        crate::Goal::At {
            place: planned,
            within: 5.0,
        },
    );
    let t0 = std::time::Instant::now();
    let at = |s: f32| t0 + std::time::Duration::from_secs_f32(s);
    c.step_goal(at(0.0));
    c.step_goal(at(1.0));
    assert_eq!(c.travel.state.recall_casts, 1);
    // Landed at the Barracks door, kilometres from where it was planned.
    crate::testkit::stand(&mut c, 0x8A02_0212, Vec3::new(58.6, -89.9, 6.0));
    c.step_goal(at(4.0));
    assert!(
        c.travel.replan_due,
        "the journey goes on from where it landed"
    );
    c.step_goal(at(16.0));
    assert_eq!(
        c.travel.state.recall_casts, 1,
        "cast again from where it landed"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_mines_of_despair_are_reached_through_the_portal_in_a_building() {
    // Blargerton, pursuing the Focusing Stone: "no journey reaches any place Lich Overseer is
    // found". The Mines' only way in stands in a building (0xC7210100), and the planner took
    // every indoor cell for a dungeon's, walked to only from inside its own landblock.
    let mut c = crate::testkit::standing_in_the_field(51, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    let to = |cell: u32, l: Vec3| Place {
        at: ac_world::landblock_origin(cell) + l,
        cell,
    };
    for goal in [
        to(0x0188_0307, Vec3::new(30.0, -70.0, 0.0)),
        to(0x02AB_010A, Vec3::new(0.0, -180.0, -11.995)),
        to(0x0188_010D, Vec3::new(41.1, -95.8, -24.0)),
    ] {
        let trip = c
            .plan_trip(goal, false)
            .ok()
            .flatten()
            .expect("no trip into the Mines");
        assert!(
            trip.steps
                .iter()
                .any(|s| matches!(s, Step::Portal { name, .. } if name == "Mines of Despair")),
            "{:?}",
            trip.steps
        );
    }
}

/// A portal `guid` standing `off` from the character, as a summon puts one.
fn portal_in_front(c: &mut Client, guid: u32, off: Vec3) {
    let me = c.my_position().unwrap();
    c.world.objects.insert(
        guid,
        ac_world::WorldObject {
            guid,
            name: "Singularity Bore".into(),
            item_type: ac_world::item_type::PORTAL,
            position: crate::testkit::placed(0xA9B4_0019, me + off),
            ..Default::default()
        },
    );
}

/// Where a tied portal leads: a cell of the Singularity Bore.
const BORE: Place = Place {
    at: Vec3::ZERO,
    cell: 0x0291_0100,
};

#[test]
fn one_led_uses_the_portal_its_leader_summoned() {
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 57);
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.follow = true;
    let mut him = crate::testkit::mate(0x5000_0001, "Blargerton");
    (him.leader, him.leads, him.health, him.cell) = (true, true, 1.0, 0xA9B4_0019);
    him.world = c.my_position().unwrap() + Vec3::new(2.0, 0.0, 0.0);
    him.live = Some(Default::default());
    c.autoplay.team = crate::testkit::view_of(vec![him]);
    assert!(c.followed_leader().is_some(), "the fixture follows nobody");
    const GATEWAY: u32 = 0x80E2_E596;
    let t0 = Instant::now();
    // He is still casting: nothing to use, nothing cast of its own.
    let _ = c.travel_summon_wait(1637, "Summon Primary Portal III", BORE, t0);
    assert_eq!(c.travel.state.summoned_uses, 0);
    // His portal stands: it is used, and the landing will count as this step's.
    portal_in_front(&mut c, GATEWAY, Vec3::new(3.0, 0.0, 0.0));
    c.autoplay.team.mates[0].live.as_mut().unwrap().summoned = Some(GATEWAY);
    // Hovering 80 m over him (Squad C, live): down to the portal first, nothing used from there.
    let ground = c.my_position().unwrap();
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 174.0));
    let goal = c.travel_summon_wait(1637, "Summon Primary Portal III", BORE, t0);
    assert!(
        matches!(goal, Some(Goal::Near { guid: GATEWAY, .. })),
        "{goal:?}"
    );
    assert_eq!(c.travel.state.summoned_uses, 0, "used from 80 m up");
    crate::testkit::stand(
        &mut c,
        0xA9B4_0019,
        ground - ac_world::landblock_origin(0xA9B4_0019),
    );
    let _ = c.travel_summon_wait(1637, "Summon Primary Portal III", BORE, t0);
    assert_eq!(c.travel.state.summoned_uses, 1, "his portal was not used");
    assert_eq!(c.travel.state.recall_casts, 1);
    assert_eq!(c.travel.state.gem_uses, 0, "it cast a summon of its own");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_leads_his_squad_into_the_dungeon_it_hides_in_by_his_tied_portal() {
    // Live: tied to the Bore, he planned to its portal outside, two portals and a seven-minute
    // walk; his summon lands inside, so it was a way only where it beat the road to the door.
    use crate::autoplay::{EscortJob, JobStage};
    let t0 = Instant::now();
    let (mut c, spells) = crate::testkit::a_caster_knowing(t0, &["Summon Primary Portal III"]);
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.lead = true;
    c.autoplay.config.team.role = crate::autoplay::Role::Escort;
    let mut mate = crate::testkit::mate(0x5000_0003, "Squad A");
    mate.following = true;
    c.autoplay.team = crate::testkit::view_of(vec![mate]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    c.autoplay.squad_hide = Some(BORE.cell & 0xFFFF_0000);
    assert_eq!(c.summon_into_hide(), None, "no tie");
    let kind = ac_world::recalls::position_type::LINKED_PORTAL_ONE;
    let tied = ac_world::object::Position::new_flat(BORE.cell, Vec3::new(10.0, -10.0, 0.0));
    c.world.stats.set_recall_position(kind, tied);
    let way = c.summon_into_hide().expect("his tie into it is no way in");
    assert_eq!(way.cell, BORE.cell);
    assert!(c.castable_recalls().iter().any(|r| r.spell == spells[0]));
    // Led to the way in outside, a member's errand, his journey is the summon.
    let door = crate::hunt::entrance(BORE.cell & 0xFFFF_0000, glam::Vec2::ZERO).expect("no door");
    c.autoplay.team.mates[0].squad.errand = Some(crate::autoplay::JobPlace {
        cell: door.from_cell,
        at: door.from,
        hide: true,
        ..Default::default()
    });
    for i in 0..40 {
        c.autoplay_escort(t0 + Duration::from_millis(50 * i));
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let first = c.travel_trip().map(|t| t.steps[0].clone());
    assert!(
        matches!(first, Some(Step::Recall { spell, .. }) if spell == spells[0]),
        "{first:?}"
    );
    // Tied elsewhere, or the squad hiding elsewhere: the road.
    c.autoplay.squad_hide = Some(0x5A48_0000);
    assert_eq!(c.summon_into_hide(), None, "a tie into another dungeon");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_leader_summons_his_tied_portal_and_goes_through_after_his_party() {
    let t0 = Instant::now();
    let (mut c, spells) = crate::testkit::a_caster_knowing(t0, &["Summon Primary Portal III"]);
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.lead = true;
    let me = c.my_position().unwrap();
    let mut mate = crate::testkit::mate(0x5000_0003, "Squad A");
    (mate.following, mate.cell, mate.world) = (true, 0xA9B4_0019, me + Vec3::new(40.0, 0.0, 0.0));
    c.autoplay.team = crate::testkit::view_of(vec![mate]);
    c.autoplay.team.leader = true;
    assert_eq!(c.party_mates().len(), 1, "the fixture leads nobody");
    // Tied to the Bore and leading a party, the summon is a way of the journey; alone it is not.
    let tied = ac_world::object::Position::new_flat(BORE.cell, Vec3::new(10.0, -10.0, 0.0));
    let kind = ac_world::recalls::position_type::LINKED_PORTAL_ONE;
    c.world.stats.set_recall_position(kind, tied);
    let ways = |c: &Client| c.castable_recalls().iter().any(|r| r.spell == spells[0]);
    assert!(ways(&c), "the summon is no way of a led journey");
    let party = std::mem::take(&mut c.autoplay.team.mates);
    assert!(!ways(&c), "summoned for nobody");
    c.autoplay.team.mates = party;
    let wait = |c: &mut Client, at: Instant| {
        c.travel_summon_wait(spells[0], "Summon Primary Portal III", BORE, at)
    };
    // The party not yet beside him: no cast.
    let _ = wait(&mut c, t0);
    assert_eq!(c.travel.state.gem_uses, 0, "cast with the party 40 m off");
    // One hovering out of reach over him is with him; one in the Bore already is not waited for.
    c.autoplay.team.mates[0].world = me + Vec3::new(2.0, 0.0, 80.0);
    let mut inside = crate::testkit::mate(0x5000_0004, "Squad B");
    (inside.following, inside.cell) = (true, BORE.cell);
    inside.world = me + Vec3::new(9000.0, 0.0, 0.0);
    c.autoplay.team.mates.push(inside);
    c.travel.state.faced = true;
    let _ = wait(&mut c, t0);
    assert_eq!(c.travel.state.gem_uses, 1, "{}", c.autoplay.status);
    assert!(c.summoned_for_party().is_none());
    // The portal appears: it is the party's, and he holds while one of them is this side.
    c.autoplay.cast_answered();
    const GATEWAY: u32 = 0x80E2_E596;
    portal_in_front(&mut c, GATEWAY, Vec3::new(0.0, 3.0, 0.0));
    let t1 = t0 + Duration::from_secs(3);
    let _ = wait(&mut c, t1);
    assert_eq!(c.summoned_for_party(), Some(GATEWAY));
    let _ = wait(&mut c, t1 + Duration::from_secs(20));
    assert_eq!(c.travel.state.summoned_uses, 0, "left the party behind");
    assert_eq!(
        c.travel.state.gem_uses, 1,
        "cast again with a portal standing"
    );
    // The last of them through, he follows.
    c.autoplay.team.mates[0].cell = BORE.cell;
    let _ = wait(&mut c, t1 + Duration::from_secs(21));
    assert_eq!(
        c.travel.state.summoned_uses, 1,
        "did not follow them through"
    );
    // And with one still this side, he goes 15 s before a 300 s portal ends.
    c.autoplay.team.mates[0].cell = 0xA9B4_0019;
    (c.travel.state.summoned_uses, c.travel.state.summoned_used) = (0, None);
    c.autoplay.hop_until = None;
    let _ = wait(&mut c, t1 + Duration::from_secs(280));
    assert_eq!(c.travel.state.summoned_uses, 0);
    let _ = wait(&mut c, t1 + Duration::from_secs(286));
    assert_eq!(
        c.travel.state.summoned_uses, 1,
        "let the portal close on him"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_gem_spent_from_a_stack_has_its_portal_used_not_the_gem_again() {
    // Blargerton used one of ten Celdiseth's Portal Gems: the stack stayed in the pack, so the step
    // took the gem as not taken, used it twice more ("used this item too recently") and never used
    // the Gateway in front of him.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    const GEM: u32 = 0x80B6_F6BA;
    const GATEWAY: u32 = 0x80E2_E596;
    crate::testkit::thing_in_the_pack(&mut c, GEM, "Celdiseth's Portal Gem", 10);
    let t0 = Instant::now();
    c.travel.state.gem_used = Some(t0);
    c.travel.state.gem_uses = 1;
    c.travel.state.gem_stack = c.gem_stack(GEM);
    assert_eq!(c.travel.state.gem_stack, 10);
    // Not yet answered: the stack is whole, so the gem is used again once the retry is due.
    let _ = c.travel_gem_wait(
        GEM,
        "Celdiseth's Portal Gem",
        true,
        t0 + Duration::from_secs(4),
    );
    assert_eq!(
        c.travel.state.gem_uses, 2,
        "an unanswered gem was not used again"
    );
    // Answered: one spent, and the Gateway stands three metres ahead.
    c.world.objects.get_mut(&GEM).unwrap().stack_size = 9;
    c.autoplay.cast_answered();
    let me = c.my_position().unwrap();
    c.world.objects.insert(
        GATEWAY,
        ac_world::WorldObject {
            guid: GATEWAY,
            name: "Gateway".into(),
            item_type: ac_world::item_type::PORTAL,
            position: crate::testkit::placed(0xA9B4_0019, me + Vec3::new(3.0, 0.0, 0.0)),
            ..Default::default()
        },
    );
    let _ = c.travel_gem_wait(
        GEM,
        "Celdiseth's Portal Gem",
        true,
        t0 + Duration::from_secs(5),
    );
    assert_eq!(
        c.travel.state.gem_uses, 2,
        "the gem was used again, one already spent"
    );
    assert_eq!(
        c.travel.state.summoned_uses, 1,
        "the summoned portal was not used"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_gem_at_a_dungeon_door_finds_the_floor_in_front_and_is_used() {
    // Blargerton logged in at the Copper Legion Keep's door with the Copper Ward gem: its room
    // runs past the landblock's square (y -8), the floor ahead was looked for in the landblock
    // beside it, no heading had room, and the gem -- the only way to Corcima Castle -- was left out.
    let mut c = crate::testkit::standing_at(0x0018_01C7, Vec3::new(90.0, -8.0, 0.01));
    c.world.player_guid = Some(crate::testkit::ME);
    const GEM: u32 = 0x80B6_F6BB;
    const EXIT: u32 = 0x7018_01C6;
    crate::testkit::thing_in_the_pack(&mut c, GEM, "Corcima Castle Copper Ward Portal Gem", 3);
    let mut exit = crate::testkit::creature(EXIT, "Exit Copper Legion Keep");
    exit.item_type = ac_world::item_type::PORTAL;
    let exit_at = ac_world::landblock_origin(0x0018_01C6) + Vec3::new(90.0, -3.0, 0.0);
    exit.position = crate::testkit::placed(0x0018_01C6, exit_at);
    c.world.objects.insert(EXIT, exit);
    let now = Instant::now();
    let name = "Corcima Castle Copper Ward Portal Gem";
    // A recall the hunt cast a moment ago still to land: the gem waits, else it is turned away
    // busy and the recall carries the character off.
    c.hop_sent(now, crate::autoplay::cast::HOP_LANDS);
    assert_eq!(c.travel_gem_first_use(GEM, name, true, now), None);
    assert!(c.travel.state.gem_used.is_none(), "used under a recall");
    c.hop_landed();
    c.autoplay.cast_answered();
    // A gem used a moment ago: every gem shares its 15 s cooldown, and one used inside it is
    // "used too recently", the tries spent and the gem left out.
    let clock = ac_net::packet::build(
        ac_net::packet::Header {
            flags: ac_net::packet::flags::TIME_SYNC,
            ..Default::default()
        },
        &1000.0f64.to_le_bytes(),
        &[],
        0,
    );
    c.session.receive(&clock, now);
    c.world
        .stats
        .enchantments
        .push(ac_world::stats::Enchantment {
            spell_id: 0x8000 | 1000,
            start_time: 0.0,
            duration: 15.0,
            stat_mod_type: ac_world::stats::enchantment_type::COOLDOWN,
            received: c.session.server_time(),
            ..Default::default()
        });
    assert_eq!(c.travel_gem_first_use(GEM, name, true, now), None);
    assert!(c.travel.state.gem_used.is_none(), "used in the cooldown");
    c.world.stats.enchantments.clear();
    for _ in 0..2 {
        // A pace to face open ground first, perhaps; then the gem.
        if let Some(Goal::At { place, .. }) = c.travel_gem_first_use(GEM, name, true, now) {
            let local = place.at - ac_world::landblock_origin(place.cell);
            crate::testkit::stand(&mut c, place.cell, local);
            c.stretch_answered(&Did::Done);
        }
    }
    assert!(c.travel.refused_gems.is_empty(), "no room at the door");
    assert!(c.travel.state.gem_used.is_some(), "the gem not used");
    // The keep's exit beside the door is no portal the gem summoned; the Gateway that comes is.
    assert_eq!(c.summoned_portal(&c.travel.state.portals_before), None);
    const GATEWAY: u32 = 0x7018_0999;
    let me = c.my_position().unwrap();
    let mut gateway = crate::testkit::creature(GATEWAY, "Gateway");
    gateway.item_type = ac_world::item_type::PORTAL;
    gateway.position = crate::testkit::placed(0x0018_01C7, me + Vec3::new(0.0, 3.0, 0.0));
    c.world.objects.insert(GATEWAY, gateway);
    assert_eq!(
        c.summoned_portal(&c.travel.state.portals_before),
        Some(GATEWAY)
    );
    // Blargerton walked 17 m to a
    // corpse as the portal came, and the gem was struck off for a 20-minute trip.
    let corpse = me + Vec3::new(17.0, 0.0, 0.0);
    crate::testkit::stand(
        &mut c,
        0x0018_01C7,
        corpse - ac_world::landblock_origin(0x0018_01C7),
    );
    assert_eq!(
        c.summoned_portal(&c.travel.state.portals_before),
        Some(GATEWAY),
        "the portal lost on the walk back"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_walk_from_the_invitation_landing_into_ithaencs_catacombs_is_flown_across_the_ruins() {
    // The invitation lands by Ithaenc's cathedral; the Catacombs portal hangs two metres above
    // the ruins' floor, 380 m west. The terrain's lattice is cliffs there and the walk graph has
    // no way across the ruins (not even from the catacombs' own exit): it is flown.
    let o = |cell: u32| ac_world::landblock_origin(cell);
    let landing = (o(0xF618_000C) + Vec3::new(40.0, 89.0, 182.0), 0xF618_000C);
    let inside = (o(0x02B7_02F1) + Vec3::new(70.0, -60.0, 0.0), 0x02B7_02F1);
    // Flown at a fresh character's pace and at Blargerton's, whose 1.5 m frames flew past aims.
    let flown = |t: &crate::walk_trial::Trial, run: u32| {
        let mut c = crate::walk_trial::standing_at(60, t);
        crate::testkit::trained_in(&mut c, ac_world::stats::skill::RUN, run);
        crate::walk_trial::run_on(&mut c, t)
    };
    let t = crate::walk_trial::journey(60, "invitation landing to the catacombs", landing, inside);
    // From the catacombs' own exit, 20 m off: the walk to the portal is refused first, in the
    // region, and that refusal is no bar to the journey flown.
    let exit = (o(0xF418_000B) + Vec3::new(36.0, 60.0, 191.0), 0xF418_000B);
    let from_exit = crate::walk_trial::journey(60, "the ruins exit to the catacombs", exit, inside);
    for run in [0, crate::testkit::BLARGERTONS_RUN] {
        for t in [&t, &from_exit] {
            let got = flown(t, run);
            assert!(
                matches!(got, crate::walk_trial::Outcome::Arrived { .. }),
                "{}, Run {run}: {got:?}",
                t.name
            );
        }
    }
    // Kept to the game's rules, there is no flying: the walk is refused, not pushed at a cliff.
    let ruins = o(0xF418_000B) + Vec3::new(36.0, 60.0, 191.0);
    let portal = o(0xF418_000C) + Vec3::new(36.0, 79.3, 195.0);
    let t = crate::walk_trial::named(60, "ruins to the portal", ruins, 0xF418_000B, portal);
    let mut c = crate::walk_trial::standing_at(60, &t);
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let got = crate::walk_trial::run_on(&mut c, &t);
    assert!(
        matches!(got, crate::walk_trial::Outcome::Refused { .. }),
        "{got:?}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_flown_journey_is_walked_past_its_first_hop() {
    // Flown through the Catacombs of Ithaenc's walls past the portal, the server put Blargerton
    // back four times and the hunt was given up: the flight is the ruins', not the dungeon's.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    let goal = Vec2::new(32600.0, 34600.0);
    c.travel_to(goal);
    c.travel.fly_to = Some(c.travel_goal_xy().unwrap_or(goal));
    c.travel.hopped = false;
    assert!(c.is_journey_flown(), "not flown to the hop");
    c.travel.hopped = true;
    assert!(!c.is_journey_flown(), "flown past the hop");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_portal_not_taken_is_stepped_out_of_and_flown_into_again_level() {
    // Flown to the Catacombs of Ithaenc Portal, Blargerton sank onto the mouth from 10 m up, stood
    // under it 1.1 m off, and jumped in place; never taken, the Moarsman's ground was given up.
    // Offline no portal fires: the flight comes into the mouth level, and steps out and back in.
    // At Blargerton's pace the flight back up was let go 2 m under the mouth, and fell.
    for run in [0, crate::testkit::BLARGERTONS_RUN] {
        stepped_out_and_flown_in_again(run);
    }
}

/// [`a_portal_not_taken_is_stepped_out_of_and_flown_into_again_level`] at Run `run`.
fn stepped_out_and_flown_in_again(run: u32) {
    let o = |cell: u32| ac_world::landblock_origin(cell);
    let mut c =
        crate::testkit::standing_in_the_field(60, 0xF618_000C, Vec3::new(40.0, 89.0, 182.0));
    c.world.player_guid = Some(crate::testkit::ME);
    crate::testkit::trained_in(&mut c, ac_world::stats::skill::RUN, run);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let inside = Place {
        at: o(0x02B7_02F1) + Vec3::new(70.0, -60.0, 0.0),
        cell: 0x02B7_02F1,
    };
    let mouth = o(0xF418_000C) + Vec3::new(36.0, 79.3, 197.0);
    let t0 = Instant::now();
    let dt = 0.05;
    let mut track: Vec<Vec3> = Vec::new();
    for frame in 0..90 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        if frame % 10 == 0 {
            c.journey_to(inside, ARRIVE);
        }
        c.tick_player(crate::player::Input::default(), dt, now);
        c.pathfinder.settle(Duration::from_secs(5));
        track.push(c.my_position().unwrap());
    }
    let flat = |p: &Vec3| (*p - mouth).truncate().length();
    let at_mouth = |p: &Vec3| flat(p) <= 0.6 && (p.z - mouth.z).abs() <= 1.0;
    let first = track.iter().position(at_mouth).expect("never at the mouth");
    // The last metres in were flown level at the mouth's height, not sunk onto it: a metre out
    // it was already at the mouth's height.
    let out_a_metre = track[..first]
        .iter()
        .rev()
        .find(|p| flat(p) > 1.0)
        .expect("started at the mouth");
    assert!(
        (out_a_metre.z - mouth.z).abs() <= 0.6,
        "came down onto the mouth, from {out_a_metre:?}"
    );
    // Not taken: stepped out of it, and back in.
    let out = first
        + track[first..]
            .iter()
            .position(|p| flat(p) >= 2.5)
            .expect("never stepped out of the mouth");
    assert!(
        track[out..].iter().any(at_mouth),
        "Run {run}: never came back into the mouth"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_mistress_chest_is_walked_to_from_the_catacombs_exit() {
    // The Ancient Key in hand, out of the Catacombs by the Cathedral Ruins Portal: the walk to the
    // Mistress' Chest was "OffFloor", its room 0xF4180115 having no collision (it opens only on
    // the outdoors, so no cell's portal leads in), and the chest was dropped as a source.
    let o = ac_world::landblock_origin(0xF418_0000);
    let exit = o + Vec3::new(36.0, 60.0, 191.0);
    let chest = o + Vec3::new(33.87, 18.18, 191.01);
    let t = crate::walk_trial::named(60, "catacombs exit to the chest", exit, 0xF418_000B, chest);
    assert_eq!(
        t.goal_cell, 0xF418_0115,
        "the chest's floor is not its room's"
    );
    let got = crate::walk_trial::run(60, &t);
    assert!(
        matches!(got, crate::walk_trial::Outcome::Arrived { .. }),
        "{got:?}"
    );
}

/// A caster in Holtburg with a buff due, set off on Lifestone Sending to an outdoor spot far off,
/// the cast sent at 1 s; with the spot and the time `s` seconds after the start.
fn recalling() -> (Client, Place, impl Fn(f32) -> Instant) {
    let t0 = Instant::now();
    let (mut c, known) =
        crate::testkit::a_caster_knowing(t0, &["Blade Protection Self I", "Lifestone Sending"]);
    c.autoplay.config.buffs.auto = false;
    c.autoplay.config.buffs.spells = vec!["Blade Protection Self".into()];
    let cell = 0x8A6C_002B;
    let exit = Place {
        at: ac_world::landblock_origin(cell) + Vec3::new(124.3, 56.0, 11.0),
        cell,
    };
    let spell = known[1];
    let trip = Trip {
        steps: vec![
            Step::Recall {
                spell,
                name: "Lifestone Sending".into(),
                exit,
            },
            Step::Walk(exit),
        ],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    let at = move |s: f32| t0 + Duration::from_secs_f32(s);
    c.step_goal(at(0.0));
    c.step_goal(at(1.0));
    assert_eq!(c.travel.state.recall_casts, 1, "the recall was not cast");
    (c, exit, at)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_recall_on_its_way_holds_every_act_until_the_body_lands() {
    // Impenetrability went up 2.2 s into Lifestone Sending ("too busy") and again at 4.4 s, and
    // mana stones 1-4 s in: the recall held no slot, and its UseDone comes before the teleport.
    let (mut c, exit, at) = recalling();
    const WAND: u32 = 0x8000_0102;
    let sent = c.session.actions_sent();
    let held = |c: &mut Client, s: f32| {
        let now = at(s);
        assert!(
            !c.autoplay_buff(now, true),
            "an urgent buff went up at {s} s"
        );
        assert!(!c.autoplay_buff(now, false), "a top-up went up at {s} s");
        c.autoplay_mana_stones(now);
        assert!(
            c.autoplay.cast_in_flight(now),
            "stones and vitals free at {s} s"
        );
        assert!(c.wield_must_wait(WAND, now), "a wield free at {s} s");
    };
    held(&mut c, 1.2);
    // The cast's own answer frees nothing: the teleport is still two seconds off.
    c.autoplay.cast_answered();
    held(&mut c, 4.0);
    assert_eq!(
        c.session.actions_sent(),
        sent,
        "an act went out over the recall"
    );
    let local = exit.at - ac_world::landblock_origin(exit.cell);
    crate::testkit::stand(&mut c, exit.cell, local);
    c.step_goal(at(5.5));
    assert!(
        !c.autoplay.cast_in_flight(at(5.6)),
        "still held once landed"
    );
    assert!(
        c.autoplay_buff(at(5.6), true),
        "the buff waits on after the landing"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_recall_turned_away_busy_is_cast_again_once_the_slot_is_free() {
    // Portal Recall answered "too busy" (0x1d) stood out the 15 s give-up clock before the next try.
    let (mut c, _, at) = recalling();
    c.hear_hop_refused(crate::YOURE_TOO_BUSY, at(1.15));
    c.step_goal(at(2.0));
    assert_eq!(
        c.travel.state.recall_casts, 1,
        "cast again over the busy act"
    );
    // What made the server busy is answered: the slot is free.
    c.autoplay.cast_answered();
    c.step_goal(at(2.5));
    assert_eq!(
        c.travel.state.recall_casts, 2,
        "not cast again till the give-up"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_asked_while_a_recall_flies_waits_for_the_landing() {
    // The town run set off on its own journey while grow's recall was in the air: the trip was
    // planned from the spot the recall left, and the body landed somewhere the new trip never knew.
    let (mut c, exit, at) = recalling();
    c.travel.owner = Some(Owner::Step("grow"));
    let grows = c.journey_goal();
    let me = c.my_position().unwrap();
    let counter = Goal::At {
        place: c.place_at(me + Vec3::new(10.0, 0.0, 0.0)),
        within: 1.0,
    };
    let run = Owner::Step("town run");
    let did = c.set_off(run, counter, at(1.5));
    assert!(matches!(did, Did::Waiting(_)), "set off mid-hop: {did:?}");
    let did = c.go(run, counter, at(1.6));
    assert!(matches!(did, Did::Waiting(_)), "walked mid-hop: {did:?}");
    assert!(c.refusals.is_empty(), "a refusal kept from mid-hop");
    // A goal row asking its journey mid-hop (the town run's grow_travel) is told it goes on, never
    // that there is no way: read as no way, the counter was skipped and the pursuit passed over.
    let counter_place = counter.place().unwrap();
    assert!(
        c.journey_to(counter_place, 1.0),
        "a journey mid-hop read as no way"
    );
    assert!(c.refusals.is_empty(), "a refusal kept from mid-hop");
    // Grow stands aside, then the town run acts: the recall's step is kept either way.
    c.autoplay.config.enabled = true;
    c.frame_at = at(2.0);
    c.autoplay.step = None;
    c.settle_journey();
    c.autoplay.running = Some("grow");
    c.interrupt_travel("walking to a corpse");
    assert_eq!(c.journey_goal(), grows, "the journey was replaced mid-hop");
    assert_eq!(c.travel.state.recall_casts, 1, "the recall's step was lost");
    c.autoplay.running = None;
    let local = exit.at - ac_world::landblock_origin(exit.cell);
    crate::testkit::stand(&mut c, exit.cell, local);
    c.step_goal(at(5.5));
    assert!(!c.autoplay.is_hopping(at(5.6)), "still hopping once landed");
    let did = c.set_off(run, counter, at(5.6));
    assert!(!matches!(did, Did::Waiting(_)), "still waiting: {did:?}");
    assert_eq!(c.journey_goal(), Some(counter), "not set off once landed");
    assert!(
        c.travel
            .last_seen
            .is_some_and(|s| s.distance(exit.at.truncate()) < 5.0),
        "not planned from the landing: {:?}",
        c.travel.last_seen
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_players_own_walk_is_not_held_for_a_hop() {
    // A trip cancelled by hand mid-recall held every walk the player clicked for the backstop.
    let (mut c, _, at) = recalling();
    let me = c.my_position().unwrap();
    let there = Goal::At {
        place: c.place_at(me + Vec3::new(10.0, 0.0, 0.0)),
        within: 1.0,
    };
    let did = c.go(Owner::Hand, there, at(1.5));
    assert!(!matches!(did, Did::Waiting(_)), "held for the hop: {did:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_gem_step_carried_off_elsewhere_plans_again_before_using_the_gem() {
    // A recall cast before the gem's journey landed the body far off, and the gem was used from
    // the recall's landing spot instead of planning the way from there.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    const GEM: u32 = 0x80B6_F6BA;
    crate::testkit::thing_in_the_pack(&mut c, GEM, "Celdiseth's Portal Gem", 10);
    let cell = 0x8A6C_002B;
    let far = Place {
        at: ac_world::landblock_origin(cell) + Vec3::new(124.3, 56.0, 11.0),
        cell,
    };
    let gem_exit = Place {
        at: ac_world::landblock_origin(0xC98C_0028) + Vec3::new(84.0, 84.0, 20.0),
        cell: 0xC98C_0028,
    };
    let trip = Trip {
        steps: vec![
            Step::Gem {
                guid: GEM,
                name: "Celdiseth's Portal Gem".into(),
                exit: gem_exit,
                summons: true,
            },
            Step::Walk(gem_exit),
        ],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(gem_exit));
    let t0 = Instant::now();
    let local = far.at - ac_world::landblock_origin(far.cell);
    crate::testkit::stand(&mut c, far.cell, local);
    c.step_goal(t0);
    assert_eq!(
        c.travel.state.gem_uses, 0,
        "the gem was used where it landed"
    );
    assert!(
        c.travel.replan_due,
        "not planned again from where it landed"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_asked_again_where_it_was_refused_is_not_planned_again() {
    // A refused journey asked every tick was planned every tick: 3583 "travel: cancelled" in two
    // minutes. Asked again with the body unmoved, its kept refusal answers.
    use std::sync::{Arc, Mutex};
    struct Log(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Log {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Arc::new(Mutex::new(Vec::new()));
    let into = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || Log(into.clone()))
        .with_max_level(tracing::Level::INFO)
        .finish();
    let mut c = Client::offline(crate::testkit::game_data());
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let (start, ledge) = under_the_01f6_ledge(&mut c);
    tracing::subscriber::with_default(subscriber, || {
        c.frame_at = Instant::now();
        for tick in 0..60 {
            c.frame_at += Duration::from_millis(50);
            assert!(!c.journey_to(ledge, ARRIVE), "set off at tick {tick}");
        }
    });
    let log = String::from_utf8(log.lock().unwrap().clone()).unwrap();
    assert_eq!(
        log.matches("travel: planning to").count(),
        1,
        "planned again"
    );
    assert!(c.my_position().unwrap().distance(start) < 0.01, "moved");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_ended_leaves_no_flight_behind_for_the_next_to_the_same_place() {
    // A flown journey's marker outlived it: the next journey to the same place, flown or not,
    // was flown.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    let goal = Vec2::new(32600.0, 34600.0);
    assert!(c.travel_to(goal), "no way there");
    c.travel.fly_to = c.travel_goal_xy();
    assert!(c.is_journey_flown(), "not flown");
    c.cancel_travel();
    assert!(c.travel_to(goal), "no way there the second time");
    assert!(!c.is_journey_flown(), "flown on the old journey's marker");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_refused_after_a_recall_into_a_building_is_not_planned_again() {
    // Blargerton's recall landed in a building (0x93CB0105) and the walk on from it was refused
    // from the ground outside: planned from the room, the refusal never matched, and the same
    // Portal Recall was cast for ever, a Prismatic Taper each.
    let mut c = Client::offline(crate::testkit::game_data());
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    let room = ac_world::Position::new_flat(0x93CB_0105, Vec3::new(12.0, 24.0, 101.305));
    let sanctuary = ac_world::recalls::position_type::SANCTUARY;
    c.world.stats.positions.push((sanctuary, room));
    let to = Vec3::new(150.0, 150.0, 0.0);
    let goal = Place {
        at: ac_world::landblock_origin(0x93CB_0000) + to,
        cell: ac_world::outdoor_cell(0x93CB_0000, to),
    };
    let trip = c.plan_trip(goal, true).ok().flatten().expect("a trip");
    let landing = trip
        .steps
        .iter()
        .find_map(|s| matches!(s, Step::Recall { .. }).then(|| s.exit()).flatten())
        .unwrap_or_else(|| panic!("no recall: {trip:?}"));
    // Refused as `refuse_step` does: from the ground outside the room.
    let refused = NoWalk {
        from: c.planning_place(landing),
        to: c.planning_place(goal),
    };
    c.travel.refused_walks.push(refused);
    let again = c.plan_trip(goal, true).ok().flatten();
    let walks_from_landing = again.iter().any(|t| {
        t.steps.windows(2).any(|w| {
            w[0].exit()
                .is_some_and(|e| e.at.distance(landing.at) < 30.0)
                && w[1] == Step::Walk(refused.to)
        })
    });
    assert!(!walks_from_landing, "recalled and walked again: {again:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_to_a_spot_out_at_sea_is_refused_before_setting_off() {
    // Off Marae Lassel every portal and recall was taken toward a spot at sea and each last walk
    // refused, for twenty minutes. Sea is a landblock all water (LandCell.cs:55): the middle of
    // 0x97ED, a Mosswart Mire-Witch landblock with land in it, is waded to.
    let mut c = Client::offline(crate::testkit::game_data());
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    let wade = Vec2::new(29088.0, 45600.0);
    assert!(!c.is_at_sea(wade), "its landblock has land");
    // The nearest sea, a landblock at a time, eight ways round.
    let sea = (0..8 * 12)
        .map(|i| {
            let a = (i % 8) as f32 * std::f32::consts::TAU / 8.0;
            wade + Vec2::new(a.cos(), a.sin()) * 192.0 * (1 + i / 8) as f32
        })
        .find(|at| c.is_at_sea(*at))
        .expect("the sea off Marae Lassel");
    assert!(
        !c.journey_to(Place::on_map(sea), 10.0),
        "set off out to sea"
    );
    assert!(!c.traveling());
    // Holtburg's lifestone, beside the character, is not.
    let me = c.my_position().expect("on its feet").truncate();
    assert!(!c.is_at_sea(me));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_device_fuelled_by_eyes_has_each_eye_used_before_it() {
    // Browerk's Portal Device sends nobody until its four Eyes of the Watcher have each been used
    // ("The eyes fuel the portal beacon. All must be activated."): each is walked to and used first.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    let me = c.my_position().unwrap();
    let thing = |guid: u32, wcid: u32, name: &str, at: Vec3| ac_world::WorldObject {
        weenie_class_id: wcid,
        position: crate::testkit::placed(0xA9B4_0019, at),
        use_radius: Some(1.0),
        ..crate::testkit::creature(guid, name)
    };
    let (near, far) = (
        me + Vec3::new(1.0, 0.0, 0.0),
        me + Vec3::new(30.0, 0.0, 0.0),
    );
    c.world.objects.insert(
        0x7000_0001,
        thing(0x7000_0001, 29715, "Eye of the Watcher", near),
    );
    c.world
        .objects
        .insert(0x7000_0003, thing(0x7000_0003, 29728, "Portal Device", me));
    let step = Step::Npc {
        npc: 29728,
        name: "Portal Device".into(),
        item: None,
        portal: None,
        secs: 0.0,
        first: vec![(29715, c.place_at(near)), (29716, c.place_at(far))],
        mouth: c.place_at(me),
        exit: c.place_at(me),
    };
    let t0 = Instant::now();
    assert!(c.travel_npc_wait(&step, t0).is_none());
    assert_eq!(
        c.travel.state.firsts_used,
        [29715],
        "the eye beside him was not used"
    );
    assert!(
        c.travel.state.gem_used.is_none(),
        "the device used before its eyes"
    );
    c.autoplay.cast_answered();
    // Walking off before the server answers cancels its walk to the eye: the use never lands.
    let held = c.travel_npc_wait(&step, t0 + Duration::from_millis(500));
    assert!(held.is_none(), "off before the eye answered: {held:?}");
    // A heal cast cut the server's walk to the eye: its UseDone says nothing, the eye is used again.
    c.last_used = None;
    c.use_done = Some((0, t0 + Duration::from_millis(600)));
    c.autoplay.cast_answered();
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_millis(700));
    assert_eq!(
        c.travel.state.firsts_used,
        [29715],
        "the cut use not sent again"
    );
    assert_eq!(c.last_used, Some(0x7000_0001), "the eye not used again");
    c.autoplay.cast_answered();
    c.use_done = Some((0, t0 + Duration::from_millis(800)));
    let goal = c.travel_npc_wait(&step, t0 + Duration::from_secs(1));
    assert!(
        matches!(goal, Some(Goal::At { place, .. }) if place.at.distance(far) < 1.0),
        "not off to the far eye: {goal:?}"
    );
    c.travel.state.firsts_used.push(29716);
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_secs(2));
    assert_eq!(
        c.travel.state.gem_uses, 1,
        "the device was not used once its eyes were"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_device_still_unfuelled_has_its_eyes_used_again() {
    use super::npc_step::{FIRSTS_AGAIN, FIRST_ROUNDS};
    // Blargerton's four Eye uses each had a UseDone and none took ("The portal is too weak ...
    // All must be activated."): the device sent nobody, so each Eye is used again.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    let me = c.my_position().unwrap();
    let near = me + Vec3::new(1.0, 0.0, 0.0);
    let mut eye = crate::testkit::creature(0x7000_0001, "Eye of the Watcher");
    eye.weenie_class_id = 29715;
    eye.use_radius = Some(1.0);
    eye.position = crate::testkit::placed(0xA9B4_0019, near);
    c.world.objects.insert(eye.guid, eye);
    let mut device = crate::testkit::creature(0x7000_0003, "Portal Device");
    device.weenie_class_id = 29728;
    device.position = crate::testkit::placed(0xA9B4_0019, me);
    c.world.objects.insert(device.guid, device);
    let step = Step::Npc {
        npc: 29728,
        name: "Portal Device".into(),
        item: None,
        portal: None,
        secs: 0.0,
        first: vec![(29715, c.place_at(near))],
        mouth: c.place_at(me),
        exit: c.place_at(me),
    };
    let t0 = Instant::now();
    let mut t = t0;
    for round in 0..=FIRST_ROUNDS {
        // The eye used, its UseDone heard, then the device used.
        let _ = c.travel_npc_wait(&step, t);
        assert_eq!(
            c.last_used,
            Some(0x7000_0001),
            "round {round}: the eye not used"
        );
        c.autoplay.cast_answered();
        c.use_done = Some((0, t + Duration::from_millis(500)));
        t += Duration::from_secs(1);
        let _ = c.travel_npc_wait(&step, t);
        assert!(
            c.travel.state.gem_used.is_some(),
            "round {round}: the device not used"
        );
        c.autoplay.cast_answered();
        // Not carried off.
        t += FIRSTS_AGAIN;
        let _ = c.travel_npc_wait(&step, t);
        if round < FIRST_ROUNDS {
            assert!(
                c.travel.state.firsts_used.is_empty(),
                "round {round}: eyes not used again"
            );
        }
    }
    // The rounds spent, the way is given up once the device's wait is.
    assert!(
        !c.travel.state.firsts_used.is_empty(),
        "a round past the last"
    );
    let _ = c.travel_npc_wait(&step, t + Duration::from_secs(5));
    assert!(c.is_npc_way_refused(29728), "never given up");
}

/// Faladha the Emissary two paces off in Holtburg's field, a 10,000 note carried: her NPC step.
fn by_faladha() -> (Client, Step) {
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    const NOTE: u32 = 0x8000_0741;
    crate::testkit::thing_in_the_pack(&mut c, NOTE, "Trade Note (10,000)", 1);
    c.world.objects.get_mut(&NOTE).unwrap().weenie_class_id = 2625;
    let at = c.my_position().unwrap() + Vec3::new(2.0, 0.0, 0.0);
    let mut faladha = crate::testkit::creature(0x5000_0741, "Faladha the Emissary");
    faladha.weenie_class_id = 7403;
    faladha.position = crate::testkit::placed(0xA9B4_0019, at);
    faladha.use_radius = Some(2.5);
    c.world.objects.insert(faladha.guid, faladha);
    let mouth = c.place_at(at);
    let exit = Place {
        at: ac_world::landblock_origin(0xBAE8_001D) + Vec3::new(84.0, 105.0, 26.0),
        cell: 0xBAE8_001D,
    };
    let step = Step::Npc {
        npc: 7403,
        name: "Faladha the Emissary".into(),
        item: Some(2625),
        portal: Some(7413),
        secs: 7.0,
        first: Vec::new(),
        mouth,
        exit,
    };
    (c, step)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_emissary_handed_the_note_has_the_portal_she_summons_used() {
    // Faladha's emotes run 7 s before her portal to Aerlinthe stands: not given up on meanwhile.
    let (mut c, step) = by_faladha();
    let t0 = Instant::now();
    let _ = c.travel_npc_wait(&step, t0);
    assert_eq!(c.travel.state.gem_uses, 1, "the note was not handed over");
    c.world.objects.remove(&0x8000_0741);
    c.autoplay.cast_answered();
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_secs(10));
    assert!(!c.is_npc_way_refused(7403), "given up while her emotes ran");
    assert_eq!(c.travel.state.gem_uses, 1, "the note asked for again");
    let me = c.my_position().unwrap();
    c.world.objects.insert(
        0x80E2_0741,
        ac_world::WorldObject {
            guid: 0x80E2_0741,
            name: "Aerlinthe Island Portal".into(),
            item_type: ac_world::item_type::PORTAL,
            position: crate::testkit::placed(0xA9B4_0019, me + Vec3::new(3.0, 2.0, 0.0)),
            ..Default::default()
        },
    );
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_secs(11));
    assert_eq!(c.travel.state.summoned_uses, 1, "her portal was not used");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_emissary_who_opens_nothing_is_left_out_of_the_next_plan() {
    let (mut c, step) = by_faladha();
    let t0 = Instant::now();
    let _ = c.travel_npc_wait(&step, t0);
    c.world.objects.remove(&0x8000_0741);
    c.autoplay.cast_answered();
    // Her 7 s and a gem's 8 s of waiting past them, with no portal.
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_secs(16));
    assert!(c.is_npc_way_refused(7403));
    assert!(c.travel.replan_due);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_coral_tunnels_ledge_is_flown_to_the_western_isle_portal() {
    // Through the Coral Tunnels from Aerlinthe's eastern half: a 3.3 m ledge (z 2.7 to 6.0 by
    // 0x02EC0230) had no way on foot, the step to the Western Aerlinthe Island portal was refused,
    // and the journey went back out east and round again for ever. A journey flown already, its
    // last resort, flies such a step though a hop is behind it.
    let o = |cell: u32| ac_world::landblock_origin(cell);
    let mut c =
        crate::testkit::standing_in_the_field(66, 0x02EC_031F, Vec3::new(260.0, -27.765, 6.01));
    c.world.player_guid = Some(crate::testkit::ME);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let mouth = Place {
        at: o(0x02EC_02B9) + Vec3::new(50.0, -1.7, 6.0),
        cell: 0x02EC_02B9,
    };
    let west = Place {
        at: o(0xB8E8_0103) + Vec3::new(175.8, 132.1, -1.8),
        cell: 0xB8E8_0103,
    };
    let trip = Trip {
        steps: vec![
            Step::Portal {
                name: "Western Aerlinthe Island".into(),
                mouth,
                exit: west,
            },
            Step::Walk(west),
        ],
        seconds: 120.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(west));
    // Flown, with no way left on foot, and carried in by the Coral Tunnels portal since.
    c.travel.fly_to = Some(west.at.truncate());
    c.travel.hopped = true;
    c.refuse_step("no way there: Planner(Unreached)");
    assert!(c.is_journey_flown(), "the step was not flown");
    assert!(
        c.travel.refused.is_empty(),
        "the western portal was left out"
    );
    let t0 = Instant::now();
    let dt = 0.05;
    let mut closest = f32::MAX;
    for frame in 0..120 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_player(crate::player::Input::default(), dt, now);
        c.pathfinder.settle(Duration::from_secs(5));
        closest = closest.min(c.my_position().unwrap().distance(mouth.at));
        if closest <= 1.5 {
            break;
        }
    }
    assert!(closest <= 1.5, "{closest:.1} m short of the western portal");
}

/// From the Carved Cave Portal's landing in 0x018F to the Direlands Midland Portal in 0x010A,
/// across 0x0234 (a shaft for a floor, a landing at each door), as a journey's first step.
fn journey_across_the_018f_shaft(rules: crate::player::MovementRules) -> (Client, Place) {
    let o = |cell: u32| ac_world::landblock_origin(cell);
    let mut c =
        crate::testkit::standing_in_the_field(67, 0x018F_025C, Vec3::new(70.5, -77.7, 0.01));
    c.world.player_guid = Some(crate::testkit::ME);
    c.movement_rules = rules;
    let mouth = Place {
        at: o(0x018F_010A) + Vec3::new(40.4, -52.5, -30.0),
        cell: 0x018F_010A,
    };
    let exit = Place {
        at: o(0x2E11_0031) + Vec3::new(155.5, 10.2, 56.0),
        cell: 0x2E11_0031,
    };
    let trip = Trip {
        steps: vec![
            Step::Portal {
                name: "Direlands Midland Portal".into(),
                mouth,
                exit,
            },
            Step::Walk(exit),
        ],
        seconds: 120.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    (c, mouth)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_dungeons_portal_no_walk_reaches_is_flown_to_where_the_body_may_fly() {
    // The landings of 0x0234 lie 2.7 m apart over its shaft: no way on foot, so every route to
    // Aerlinthe went another way and round again. The step is flown, not left out.
    let (mut c, mouth) = journey_across_the_018f_shaft(crate::player::MovementRules::Unrestricted);
    c.refuse_step("no way there: Planner(Unreached)");
    assert!(c.is_journey_flown(), "the step was not flown");
    assert!(c.travel.refused.is_empty(), "the portal was left out");
    let t0 = Instant::now();
    let dt = 0.05;
    let mut closest = f32::MAX;
    for frame in 0..120 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_player(crate::player::Input::default(), dt, now);
        c.pathfinder.settle(Duration::from_secs(5));
        closest = closest.min(c.my_position().unwrap().distance(mouth.at));
        if closest <= 1.5 {
            break;
        }
    }
    assert!(
        closest <= 1.5,
        "{closest:.1} m short of the Direlands portal"
    );

    // Where the body may not fly, the portal is left out and the journey planned again.
    let (mut c, _) = journey_across_the_018f_shaft(crate::player::MovementRules::ServerSafe);
    c.refuse_step("no way there: Planner(Unreached)");
    assert!(!c.is_journey_flown(), "flown against the server's rules");
    assert_eq!(c.travel.refused.len(), 1, "the portal was not left out");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_portal_that_ignores_collisions_is_used_at_its_mouth_not_jumped_into() {
    // The Colosseum's portal (34508) carries IgnoreCollisions: Blargerton stood in it jumping,
    // and a walk-in is never reported to ACE (PhysicsObj.cs:3348); a use sends (Portal.cs:269).
    let holtburg = 0xA9B4_0019;
    let mut c = crate::testkit::standing_at(holtburg, Vec3::new(84.0, 7.1, 94.0));
    let me = c.my_position().unwrap();
    let mouth = c.place_at(me);
    let exit = Place::on_map(Vec2::new(44_170.4, 9_636.1));
    let trip = Trip {
        steps: vec![Step::Portal {
            name: "The Colosseum".into(),
            mouth,
            exit,
        }],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    let cell = c.player.as_ref().unwrap().cell;
    let mut portal = crate::testkit::creature(0x7AE7_1004, "The Colosseum");
    portal.item_type = ac_world::item_type::PORTAL;
    portal.physics_state = 0x414;
    portal.position = crate::testkit::placed(cell, me);
    c.world.objects.insert(portal.guid, portal);
    let used = |c: &Client| {
        let game_action = ac_net::messages::opcode::GAME_ACTION.to_le_bytes();
        let use_ = ac_net::messages::action::USE.to_le_bytes();
        let portal = 0x7AE7_1004u32.to_le_bytes();
        c.session.queued().iter().any(|(_, m)| {
            m.starts_with(&game_action)
                && m.get(8..12) == Some(&use_)
                && m.get(12..16) == Some(&portal)
        })
    };
    let now = Instant::now();
    assert!(c.wait_at_mouth(now));
    assert!(used(&c), "not used");
    // A portal walked into as usual is not used.
    let mut c2 = crate::testkit::standing_at(holtburg, Vec3::new(84.0, 7.1, 94.0));
    let trip = Trip {
        steps: vec![Step::Portal {
            name: "Portal to Town Network".into(),
            mouth,
            exit,
        }],
        seconds: 10.0,
    };
    crate::testkit::set_out_on(&mut c2, trip, within_reach(exit));
    let mut plain = crate::testkit::creature(0x7AE7_1004, "Portal to Town Network");
    plain.item_type = ac_world::item_type::PORTAL;
    plain.physics_state = 0xC;
    plain.position = crate::testkit::placed(cell, me);
    c2.world.objects.insert(plain.guid, plain);
    assert!(c2.wait_at_mouth(now));
    assert!(!used(&c2), "a portal walked into was used");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn portal_recall_waits_out_the_servers_portal_cooldown_before_it_is_cast() {
    // Cast 0.84 s after the Tusker Barracks portal, Portal Recall was turned away as teleported
    // too recently (Portal.cs:120, asked of the recall's portal) and cast again only at 15 s.
    let t0 = Instant::now();
    let (mut c, known) = crate::testkit::a_caster_knowing(t0, &["Portal Recall"]);
    assert_eq!(known[0], ac_world::recalls::spell::PORTAL_RECALL);
    let cell = 0x8A6C_002B;
    let exit = Place {
        at: ac_world::landblock_origin(cell) + Vec3::new(124.3, 56.0, 11.0),
        cell,
    };
    let trip = Trip {
        steps: vec![
            Step::Recall {
                spell: known[0],
                name: "Portal Recall".into(),
                exit,
            },
            Step::Walk(exit),
        ],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    c.teleported_at = Some(t0);
    let at = |s: f32| t0 + Duration::from_secs_f32(s);
    c.step_goal(at(0.0));
    c.step_goal(at(1.0));
    assert_eq!(c.travel.state.recall_casts, 0, "cast inside the cooldown");
    c.step_goal(at(4.2));
    assert_eq!(c.travel.state.recall_casts, 1, "not cast once it was over");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_npc_way_with_no_walk_to_it_is_flown() {
    // Kivik Lir's Sarcophagus lies in a dungeon the Odd Looking Vine opens the way into: the walk
    // to the vine had no way on foot (Planner(Unreached)), and the journey was refused, not flown.
    let (mut c, step) = by_faladha();
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.world.stats.level = 200;
    let Step::Npc { exit, .. } = step.clone() else {
        unreachable!()
    };
    let trip = Trip {
        steps: vec![step, Step::Walk(exit)],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    c.refuse_step("no way there: Planner(Unreached)");
    assert!(c.is_journey_flown(), "the step was not flown");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_npc_step_flown_keeps_its_journey_while_planned() {
    // In Hizk Ri's Test the walk to the Strange Device had no way on foot: the journey was
    // cancelled for its flight, and the hunt read no journey while it was planned as no way.
    let (mut c, step) = by_faladha();
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.world.stats.level = 200;
    c.trip_planner.plan_in_place(false);
    let Step::Npc { exit, .. } = step.clone() else {
        unreachable!()
    };
    let trip = Trip {
        steps: vec![step, Step::Walk(exit)],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    c.refuse_step("no way there: Planner(Unreached)");
    assert!(c.traveling(), "cancelled for its flight");
    assert!(c.is_journey_flown(), "the step was not flown");
    let until = Instant::now() + Duration::from_secs(30);
    while c.travel.replan_due && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
        c.trip_planner.tick();
        let did = c.walk_journey(Instant::now());
        assert!(
            c.traveling(),
            "no journey while its flight was planned: {did:?}"
        );
    }
    assert!(c.traveling(), "the flight never set off");
    assert!(!c.travel.replan_due, "the flight never planned");
    assert!(c.is_journey_flown(), "set off on foot");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_corridor_stretch_with_no_way_on_foot_is_flown() {
    // The walk to the Halls of Metos portal met a stretch end the planner could not reach
    // (Planner(Unreached)), and the corridor was planned round it: 1.5 km became 3.5 km.
    let holtburg = 0xA9B4_0019;
    let mut c = crate::testkit::standing_at(holtburg, Vec3::new(84.0, 7.1, 94.0));
    let me = c.my_position().unwrap();
    let exit = Place::on_map(Vec2::new(44_170.4, 9_636.1));
    let mouth = Place::on_map(me.truncate() + Vec2::new(1_400.0, 0.0));
    let trip = Trip {
        steps: vec![Step::Portal {
            name: "Halls of Metos".into(),
            mouth,
            exit,
        }],
        seconds: 600.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    let blocked = Did::blocked("no way there: Planner(Unreached)");
    // A body that may not fly walks round the gap.
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    c.travel.state.stretch = Some(Place::on_map(me.truncate() + Vec2::new(200.0, 0.0)));
    c.stretch_answered(&blocked);
    assert!(!c.is_journey_flown(), "flown on a server-safe body");
    // One that may flies the step.
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let gap = Place::on_map(me.truncate() + Vec2::new(200.0, 0.0));
    c.travel.state.stretch = Some(gap);
    // The walk refused itself as it answered (`go_to`): flown, that refusal no longer stands, or
    // the step is refused at once (Kivik Lir's Odd Looking Vine, live).
    let owner = c.travel.owner.expect("the journey's owner");
    let to = Goal::At {
        place: gap,
        within: 1.0,
    };
    c.refuse(owner, to, me, gap.at, "no way there: Planner(Unreached)");
    c.stretch_answered(&blocked);
    assert!(c.is_journey_flown(), "the stretch was walked round");
    assert!(c.travel.state.stretch.is_none());
    assert!(c.refusals.is_empty(), "the flown walk still refused");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_use_the_server_walked_short_of_is_sent_again() {
    // Blargerton's Eyes on Xi Ru's island: each use sent from 3 m had its UseDone and none took
    // (the Eyes' use radius is 1 m; the server's walk the rest of the way failed while flying).
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    let me = c.my_position().unwrap();
    let spot = me + Vec3::new(2.5, 0.0, 0.0);
    let mut eye = crate::testkit::creature(0x7000_0001, "Eye of the Watcher");
    eye.weenie_class_id = 29715;
    eye.use_radius = Some(1.0);
    eye.position = crate::testkit::placed(0xA9B4_0019, spot);
    c.world.objects.insert(eye.guid, eye);
    let mut device = crate::testkit::creature(0x7000_0003, "Portal Device");
    device.weenie_class_id = 29728;
    device.position = crate::testkit::placed(0xA9B4_0019, me);
    c.world.objects.insert(device.guid, device);
    let step = Step::Npc {
        npc: 29728,
        name: "Portal Device".into(),
        item: None,
        portal: None,
        secs: 0.0,
        first: vec![(29715, c.place_at(spot))],
        mouth: c.place_at(me),
        exit: c.place_at(me),
    };
    let t0 = Instant::now();
    // 2.5 m off: walked up to first, not used from here.
    let goal = c.travel_npc_wait(&step, t0);
    assert!(matches!(goal, Some(Goal::At { .. })), "{goal:?}");
    assert!(c.travel.state.firsts_used.is_empty(), "used from 2.5 m");
    // Stood beside it: used.
    let beside = spot - Vec3::new(1.0, 0.0, 0.0);
    crate::testkit::stand(
        &mut c,
        0xA9B4_0019,
        beside - ac_world::landblock_origin(0xA9B4_0019),
    );
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_secs(1));
    assert_eq!(c.travel.state.firsts_used, [29715]);
    c.autoplay.cast_answered();
    // Its UseDone heard stood 4 m off (the server's walk went nowhere): not used, sent again.
    let off = spot - Vec3::new(4.0, 0.0, 0.0);
    crate::testkit::stand(
        &mut c,
        0xA9B4_0019,
        off - ac_world::landblock_origin(0xA9B4_0019),
    );
    c.use_done = Some((0, t0 + Duration::from_millis(1500)));
    let _ = c.travel_npc_wait(&step, t0 + Duration::from_secs(2));
    assert!(
        c.travel.state.firsts_used.is_empty(),
        "a use short of it counted"
    );
    assert!(
        c.travel.state.gem_used.is_none(),
        "the device used unfuelled"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn kivik_lirs_gallery_is_reached_through_the_haven_and_trial_devices() {
    // Blargerton (level 120) hunting Coglock: "~1440 min", no way into 0x0277. Only the Trials'
    // Strange Device sends there, and only a Haven's device into the Trials, each after its Eyes.
    let goal = Place {
        at: ac_world::landblock_origin(0x0277_0129) + Vec3::new(30.0, -40.0, 0.045),
        cell: 0x0277_0129,
    };
    for (cell, local) in [
        (0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0)),
        (0x0272_0136, Vec3::new(60.0, -80.0, 0.005)),
    ] {
        let mut c = crate::testkit::standing_in_the_field(120, cell, local);
        let trip = c
            .plan_trip(goal, false)
            .ok()
            .flatten()
            .expect("no trip to Coglock");
        assert!(trip.seconds < 3_600.0, "{} s", trip.seconds);
        let npcs: Vec<(u32, Vec<u32>, u32)> = trip
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Npc {
                    npc, first, exit, ..
                } => Some((*npc, first.iter().map(|f| f.0).collect(), exit.cell)),
                _ => None,
            })
            .collect();
        let devices = &npcs[npcs.len() - 2..];
        assert_eq!(devices[0].0, 28399, "from {cell:08X}: {npcs:?}");
        assert_eq!(devices[0].1, [28402, 28403, 28404, 28405]);
        assert_eq!(devices[0].2, 0x0276_0372, "into the Trials");
        assert_eq!(devices[1].0, 28400, "from {cell:08X}: {npcs:?}");
        assert_eq!(devices[1].1, [28406, 28407, 28408, 28409]);
        assert_eq!(devices[1].2, 0x0277_01DC, "level 120's gallery (3418)");
        assert!(
            matches!(trip.steps.last(), Some(Step::Walk(p)) if p.cell == goal.cell),
            "{:?}",
            trip.steps
        );
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_npc_not_yet_sent_is_waited_for_at_its_spot() {
    // Kivik Lir's Guardian: flown through the Halls' walls, the body stood at its spot before the
    // server had sent it, and the way was given up in that frame.
    use super::npc_step::NPC_LOOK;
    let (mut c, step) = by_faladha();
    let faladha = c.world.objects.remove(&0x5000_0741).expect("Faladha");
    let t0 = Instant::now();
    let _ = c.travel_npc_wait(&step, t0);
    let _ = c.travel_npc_wait(&step, t0 + NPC_LOOK / 2);
    assert!(!c.is_npc_way_refused(7403), "given up before she was sent");
    // Sent: the step goes on with her.
    c.world.objects.insert(faladha.guid, faladha);
    let _ = c.travel_npc_wait(&step, t0 + NPC_LOOK / 2 + Duration::from_secs(1));
    assert_eq!(c.travel.state.gem_uses, 1, "the note was not handed over");
    // One never sent is given up once the wait is spent.
    let (mut c, step) = by_faladha();
    c.world.objects.remove(&0x5000_0741);
    let _ = c.travel_npc_wait(&step, t0);
    let _ = c.travel_npc_wait(&step, t0 + NPC_LOOK);
    assert!(c.is_npc_way_refused(7403), "never given up");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn hizk_ris_temple_is_planned_on_through_the_strange_device_and_guardian() {
    // Blargerton (level 121) passed over hizkrisarcophagus: "no journey reaches any place Jrvik
    // is found". The device asks four flags its Eyes stamp; read as held first, it was no way on,
    // so the Phial the way in takes was never wanted (`gem_way`). Zixki is the 100+ band's.
    let goal = Place {
        at: ac_world::landblock_origin(0x5F51_01B1) + Vec3::new(70.0, -80.0, 0.0),
        cell: 0x5F51_01B1,
    };
    let mut c =
        crate::testkit::standing_in_the_field(121, 0x5F4B_05A9, Vec3::new(80.0, -70.0, -5.99));
    let trip = c
        .plan_trip(goal, false)
        .ok()
        .flatten()
        .expect("no trip on to Zixki");
    let npcs: Vec<(u32, Vec<u32>)> = trip
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Npc { npc, first, .. } => Some((*npc, first.iter().map(|f| f.0).collect())),
            _ => None,
        })
        .collect();
    assert_eq!(
        npcs,
        [(27936, vec![27941, 27942, 27943, 27944]), (27959, vec![])],
        "the device after its Eyes, then the sewer's Guardian"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_npc_step_on_a_flown_journey_is_flown_to_not_walked_over_the_terrain() {
    // Blargerton, landed by Primary Portal Recall 800 m off Hizk Ri's Pillar: the step was flown,
    // then its walk planned over the terrain again (no corridor into the crater) and refused.
    let mut c = crate::testkit::standing_at(0x2E43_000C, Vec3::new(33.0, 80.0, 7.5));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.world.stats.level = 121;
    let mouth = Place {
        at: ac_world::landblock_origin(0x2A3F_010A) + Vec3::new(108.0, 27.0, -11.99),
        cell: 0x2A3F_010A,
    };
    let exit = Place {
        at: ac_world::landblock_origin(0x5C4C_039E) + Vec3::new(70.0, 0.0, 0.0),
        cell: 0x5C4C_039E,
    };
    let step = Step::Npc {
        npc: 27963,
        name: "Pillar".into(),
        item: Some(27926),
        portal: None,
        secs: 7.0,
        first: Vec::new(),
        mouth,
        exit,
    };
    let trip = Trip {
        steps: vec![step, Step::Walk(exit)],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(exit));
    c.travel.state.flown = true;
    let goal = c.step_goal(Instant::now()).and_then(Goal::place);
    assert_eq!(goal, Some(mouth), "not flown to the Pillar");
    assert!(c.travel.trip.is_some(), "the journey refused");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_step_flown_past_a_hop_forgets_its_walks_refusal_on_foot() {
    // Through Hizk Ri's Pillar on a flown journey, the walk to the Guardian 24 m down was refused
    // (Planner(Apart)) and the step flown; the walk's kept refusal answered 19 ms on, and the
    // journey was refused.
    let mut c = crate::testkit::standing_at(0x5C4C_039E, Vec3::new(70.0, 0.0, 0.01));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.world.stats.level = 121;
    let mouth = Place {
        at: ac_world::landblock_origin(0x5C4C_0112) + Vec3::new(135.04, -120.0, -53.99),
        cell: 0x5C4C_0112,
    };
    let exit = Place {
        at: ac_world::landblock_origin(0x5C4F_0605) + Vec3::new(70.0, -73.04, 0.0),
        cell: 0x5C4F_0605,
    };
    let step = Step::Npc {
        npc: 27952,
        name: "Guardian".into(),
        item: None,
        portal: None,
        secs: 0.0,
        first: Vec::new(),
        mouth,
        exit,
    };
    let trip = Trip {
        steps: vec![step, Step::Walk(exit)],
        seconds: 60.0,
    };
    let goal = within_reach(exit);
    crate::testkit::set_out_on(&mut c, trip, goal);
    c.flown_to_a_hop(goal);
    let me = c.my_position().unwrap();
    let owner = c.travel.owner.expect("the journey's owner");
    let to = Goal::At {
        place: mouth,
        within: 1.5,
    };
    c.refuse(owner, to, me, mouth.at, "no way there: Planner(Apart)");
    c.refuse_step("no way there: Planner(Apart)");
    assert!(c.is_journey_flown(), "the step was not flown");
    assert!(c.refusals.is_empty(), "the walk's refusal still stands");
    assert!(c.travel.trip.is_some(), "the journey refused");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_eye_flown_up_to_is_used_in_the_air_once_stopped() {
    // Hizk Ri's four Eyes, some up the walls: flown into reach, the body landed first and dropped
    // out of reach; then, flying, each use went out the frame the walk arrived, ahead of the
    // position that stopped it, and the server did nothing. Stopped and used flying, by hand,
    // each took.
    let mut c = crate::testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_limits();
    c.player.as_mut().unwrap().set_limits(limits);
    let me = c.my_position().unwrap();
    let spot = me + Vec3::new(1.0, 0.0, 0.0);
    let mut eye = crate::testkit::creature(0x7000_0001, "Eye of the Watcher");
    eye.weenie_class_id = 27941;
    eye.use_radius = Some(1.0);
    eye.position = crate::testkit::placed(0xA9B4_0019, spot);
    c.world.objects.insert(eye.guid, eye);
    let mut device = crate::testkit::creature(0x7000_0003, "Strange Device");
    device.weenie_class_id = 27936;
    device.position = crate::testkit::placed(0xA9B4_0019, me + Vec3::new(0.0, 10.0, 0.0));
    c.world.objects.insert(device.guid, device);
    let step = Step::Npc {
        npc: 27936,
        name: "Strange Device".into(),
        item: None,
        portal: None,
        secs: 0.0,
        first: vec![(27941, c.place_at(spot))],
        mouth: c.place_at(me + Vec3::new(0.0, 10.0, 0.0)),
        exit: c.place_at(me),
    };
    assert!(c.set_noclip(true), "flying");
    // Just moved: the server has the body where it last reported, so the use waits a frame.
    let t0 = Instant::now();
    let goal = c.travel_npc_wait(&step, t0);
    assert!(matches!(goal, Some(Goal::At { .. })), "{goal:?}");
    assert!(c.travel.state.firsts_used.is_empty(), "used while moving");
    // A still frame, its stop reported: used, flying.
    let t1 = t0 + Duration::from_millis(50);
    c.tick_player(crate::player::Input::default(), 0.05, t1);
    let _ = c.travel_npc_wait(&step, t1);
    assert_eq!(c.travel.state.firsts_used, [27941], "not used");
    assert!(c.noclip(), "landed to use it");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn liazk_itzis_halls_are_planned_on_through_a_strange_device_and_its_eyes() {
    // Blargerton (level 121), in Hizk Ri's crypt, passed over receivedliazkarmor: "no journey
    // reaches any place Burun Ruuk Adherent Overseer is found". The devices into the Halls (0x6246)
    // ask TempleLiazkA-C on the fellowship, which each Eye's use stamps whatever it holds.
    let goal = Place {
        at: ac_world::landblock_origin(0x6246_0102) + Vec3::new(70.0, -330.0, 0.0),
        cell: 0x6246_0102,
    };
    let mut c =
        crate::testkit::standing_in_the_field(121, 0x5C4C_03A8, Vec3::new(150.0, -0.56, 0.005));
    // Out of the crypt by /lifestone: Blargerton's recalls stand in for the cast ones.
    let holtburg = ac_world::landmarks::nearest_lifestone(Vec2::new(32532.0, 34567.0))
        .expect("Holtburg's lifestone");
    c.world.stats.set_recall_position(
        ac_world::recalls::position_type::SANCTUARY,
        ac_world::object::Position::new_flat(
            holtburg.cell,
            holtburg.at - ac_world::landblock_origin(holtburg.cell),
        ),
    );
    let trip = c
        .plan_trip(goal, false)
        .ok()
        .flatten()
        .expect("no trip on to the Overseer");
    let npcs: Vec<(u32, Vec<u32>)> = trip
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Npc { npc, first, .. } => Some((*npc, first.iter().map(|f| f.0).collect())),
            _ => None,
        })
        .collect();
    assert!(
        npcs.iter()
            .any(|(n, f)| (27170..=27173).contains(n) && f == &[27157, 27158, 27159]),
        "{npcs:?}"
    );
}

#[test]
fn a_way_asking_a_fellowship_quest_is_open_once_the_fellowship_holds_it() {
    // The Defender of Liazk Itzi's Crypt sends a fellowship that beat a Halls boss into the
    // crypt (fellow:liazkbeaten): only the character's own flags were read, so it never was.
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 121);
    let defenders = |c: &Client| {
        let ways = c.standing_ways();
        ways.npcs.iter().filter(|w| w.npc == 27169).count()
    };
    c.world.fellowship = Some(ac_world::Fellowship {
        name: "acreborn".into(),
        leader: crate::testkit::ME,
        ..Default::default()
    });
    assert_eq!(defenders(&c), 0, "no boss beaten, no sending");
    c.autoplay.growth.fellow_earned = vec!["liazkbeaten".into()];
    assert_eq!(defenders(&c), 4, "each of the four Defenders sends him in");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_trips_planned_badly_live_are_short_ones_over_the_real_landmasses() {
    // Planned live 2026-12-08 as 13 portals (Yaraq to the Brier Wasp Hive) and as 5 km on foot
    // from Baishi (Holtburg to the Escaped Thief): `a_portal_is_taken_from_the_cheapest_exit`.
    let mut c = crate::testkit::character_of_level(crate::testkit::game_data(), 125);
    crate::testkit::stand(&mut c, 0x7D64_001D, glam::Vec3::new(84.0, 84.0, 20.0));
    assert!(c.travel_terrain().is_some(), "no world grid");
    c.tell_building_cells();
    assert!(ac_world::trip::landmasses_known());
    use ac_world::trip::{plan_with, Prefs};
    let on = |x: f32, y: f32| ac_world::Place::on_map(glam::Vec2::new(x, y));
    let hive = plan_with(
        on(24086.6, 19305.3),
        on(35037.0, 14097.0),
        125,
        &[],
        &[],
        Prefs::quick(),
    )
    .expect("no way to the hive");
    assert!(
        hive.portals() <= 3 && hive.seconds < 250.0,
        "{}",
        hive.summary()
    );
    let thief = plan_with(
        on(32532.0, 34567.0),
        on(12410.0, 41505.0),
        125,
        &[],
        &[],
        Prefs::far(),
    )
    .expect("no way to the thief");
    assert!(
        thief.portals() <= 3 && thief.seconds < 330.0,
        "{}",
        thief.summary()
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_held_aloft_is_not_given_up() {
    // Flying a job's walk he hovered 20 s healing the squad, and the walk taken up again was
    // given up and flown straight across, the squad left behind on his route (2026-12-18).
    let mut c = crate::testkit::character_of_level(crate::testkit::game_data(), 120);
    crate::testkit::stand(&mut c, 0xF67B_000C, glam::Vec3::new(26.259, 84.692, -0.09));
    c.world.player_guid = Some(0x5000_0001);
    let (at, cell) = crate::walk_trial::on_floor(&mut c, glam::Vec3::new(46244.1, 22092.5, 500.0));
    c.autoplay.running = Some("keep to the area");
    assert!(c.journey_to(ac_world::Place { at, cell }, 3.0));
    c.autoplay.running = None;
    let mut now = std::time::Instant::now();
    let dt = std::time::Duration::from_millis(50);
    let mut left_held = 0.0;
    for i in 0..34 * 20 {
        now += dt;
        // Up and on his way 6 s in, another row acts for 24 s; then the walk is taken up again.
        c.travel.held = (6 * 20..30 * 20).contains(&i);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(std::time::Duration::from_secs(5));
        // A walk given up is answered in its own frame: the journey flown across says so.
        assert!(!c.is_journey_flown(), "given up after {i} frames");
        if i == 30 * 20 - 1 {
            assert!(c.is_held_aloft(), "not held in the air");
            left_held = c.my_position().unwrap().truncate().distance(at.truncate());
        }
    }
    let left = c.my_position().unwrap().truncate().distance(at.truncate());
    assert!(
        left < left_held - 20.0,
        "{left} m left, {left_held} m when held"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_flown_stretch_down_onto_higher_ground_goes_on_to_its_portal() {
    // Live 2026-12-19, Green Mire Grave's portal: the flown stretch came down 4 m short of it, the
    // ground there 0.24 m over the portal's height; set down on it he was never "at" the waypoint,
    // stood 47 s short of the portal and flew up and down again at each replan.
    let portal = Vec3::new(41648.2, 17789.0, 13.0);
    let from = portal + Vec3::new(-60.0, 0.0, 500.0);
    let cell_of = |at: Vec3| {
        let block = crate::player::block_of(at);
        ac_world::outdoor_cell(block, at - ac_world::landblock_origin(block))
    };
    let cell = cell_of(from);
    let local = from - ac_world::landblock_origin(cell);
    let mut c = crate::testkit::standing_in_the_field(121, cell, local);
    let (at, cell) = crate::walk_trial::on_floor(&mut c, from);
    crate::testkit::stand(&mut c, cell, at - ac_world::landblock_origin(cell));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let mouth = Place {
        at: portal,
        cell: cell_of(portal),
    };
    let trip = Trip {
        steps: vec![Step::Walk(mouth)],
        seconds: 60.0,
    };
    crate::testkit::set_out_on(&mut c, trip, within_reach(mouth));
    c.travel.state.flown = true;
    crate::walk_trial::play(&mut c, Instant::now(), 30.0);
    let me = c.my_position().unwrap();
    let short = me.truncate().distance(portal.truncate());
    assert!(
        short < 3.0,
        "stood {short:.1} m short of the portal at {me}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_hunter_tied_into_his_dungeon_recalls_into_it() {
    // Live 2026-12-24: back from a town run alone, tied to the Bore, he took the Caul recall, a
    // portal and an eight-minute walk to its door; his own recall lands inside it.
    let t0 = Instant::now();
    let (mut c, spells) = crate::testkit::a_caster_knowing(t0, &["Primary Portal Recall"]);
    c.autoplay.config.enabled = true;
    c.autoplay.config.fight.enabled = true;
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "sing".into(),
        shape: crate::hunt::Shape::Dungeon {
            landblock: BORE.cell & 0xFFFF_0000,
            rooms: vec![],
        },
    });
    let kind = ac_world::recalls::position_type::LINKED_PORTAL_ONE;
    let tied = ac_world::object::Position::new_flat(BORE.cell, Vec3::new(10.0, -10.0, 0.0));
    c.world.stats.set_recall_position(kind, tied);
    c.autoplay.running = Some("keep to the area");
    for i in 0..40 {
        c.autoplay_keep_to_area(t0 + Duration::from_millis(50 * i));
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let first = c.travel_trip().map(|t| t.steps[0].clone());
    assert!(
        matches!(first, Some(Step::Recall { spell, .. }) if spell == spells[0]),
        "{first:?} visiting {:?}",
        c.visiting()
    );
}
