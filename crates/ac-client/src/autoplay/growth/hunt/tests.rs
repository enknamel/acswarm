use super::*;
use crate::testkit::standing_at;

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_quiet_ground_is_read_off_the_world_and_not_off_the_status_line() {
    // The roam clock counted only the frames where the engine had
    // found nothing to do, and put itself back to nothing the moment
    // anything ran. Asking a corpse that would not open is something
    // running, so nine characters queueing at one body restarted it
    // every couple of seconds: in ten minutes it never once reached
    // its minute, and they worked a 40 x 32 m corner of a
    // 197 x 192 m field.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 84.0, 94.0));
    let s = Duration::from_secs;
    let now = Instant::now();
    c.world.stats.level = 20;

    // Nothing about: the clock starts.
    c.autoplay_watch_the_ground(now);
    assert_eq!(c.autoplay.growth.quiet_since, Some(now));

    // And keeps running through everything the character does
    // meanwhile. This is the whole of the fix.
    c.autoplay
        .say(crate::autoplay::Doing::Looting, "opening a corpse");
    c.autoplay_watch_the_ground(now + s(5));
    assert_eq!(
        c.autoplay.growth.quiet_since,
        Some(now),
        "a corpse put the clock back to nothing"
    );

    // Something worth fighting inside the radius stops it.
    let guid = 0x8000_0001;
    let me = c.player.as_ref().unwrap().world_position();
    c.world.objects.insert(
        guid,
        ac_world::WorldObject {
            guid,
            weenie_class_id: 8592,
            name: "Revenant".into(),
            item_type: ac_world::item_type::CREATURE,
            object_desc_flags: ac_world::object_desc_flags::ATTACKABLE,
            health: Some(1.0),
            position: Some(ac_world::object::Position::new_flat(
                holtburg,
                me + glam::Vec3::new(5.0, 0.0, 0.0) - ac_world::landblock_origin(holtburg),
            )),
            ..Default::default()
        },
    );
    c.autoplay_watch_the_ground(now + s(6));
    assert_eq!(c.autoplay.growth.quiet_since, None);

    // A dead one is no fight, and the clock starts again from there.
    c.world.objects.get_mut(&guid).unwrap().health = Some(0.0);
    c.autoplay_watch_the_ground(now + s(7));
    assert_eq!(c.autoplay.growth.quiet_since, Some(now + s(7)));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_body_is_noted_when_it_appears_and_not_when_the_looting_gets_round_to_it() {
    // The bodies used to be noted inside the looting. A character
    // the claim tie-break tells to stand off scores that body
    // nothing, so its loot goal is never run, so it never notes the
    // body -- and a body it never noted is for ever "newly fallen",
    // which is exactly when the tie-break governs. One mate that
    // could not loot locked every body near it away from the other
    // eight for good.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 84.0, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let s = Duration::from_secs;
    let now = Instant::now();
    let body = 0x8000_0001;
    c.world.objects.insert(
        body,
        ac_world::WorldObject {
            guid: body,
            name: "Corpse of Drudge Slave".into(),
            object_desc_flags: object_desc_flags::CORPSE,
            position: Some(ac_world::object::Position::new_flat(
                holtburg,
                me - ac_world::landblock_origin(holtburg),
            )),
            ..Default::default()
        },
    );
    // No loot profile, so nothing this character does will ever
    // reach past the first line of the looting step.
    c.autoplay.config.loot.profile = String::new();
    c.autoplay_watch_the_ground(now);
    assert_eq!(
        c.autoplay.corpse_seen.since(&body),
        Some(now),
        "a body nobody looted was never noted"
    );
    // Noted once, not restamped every tick: the age is what the
    // tie-break and the rotting order both read.
    c.autoplay_watch_the_ground(now + s(5));
    assert_eq!(c.autoplay.corpse_seen.since(&body), Some(now));
    assert_eq!(c.autoplay.corpse_seen.len(), 1);
    // Forgotten once emptied, so the list stays the size of what is
    // on the ground.
    c.autoplay.looted.push(body, now + s(5));
    c.autoplay_watch_the_ground(now + s(6));
    assert!(c.autoplay.corpse_seen.is_empty());
}

#[test]
fn a_hunting_area_is_walked_about_sooner_than_a_whole_new_ground_is_chosen() {
    // Moving on inside an area costs only the walk; moving on without
    // one means picking a whole new ground and travelling to it,
    // which is worth being slow about.
    let mut cfg = Growth::default();
    assert_eq!(quiet_before_move(&cfg, false), cfg.idle_before_move);
    assert_eq!(quiet_before_move(&cfg, true), PATROL_AFTER);
    assert!(PATROL_AFTER < cfg.idle_before_move);
    // A player who asked for less still gets less.
    cfg.idle_before_move = 4.0;
    assert_eq!(quiet_before_move(&cfg, true), 4.0);
    assert_eq!(quiet_before_move(&cfg, false), 4.0);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn only_the_one_leading_walks_the_area_looking_for_a_fight() {
    // Nine characters each picking their own corner of an outline
    // scatter the party across two hundred metres instead of moving
    // it. The followers keep to their leader and it takes them.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let cfg = Growth::default();
    c.world.stats.level = 20;
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "test".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![
                [me.x - 40.0, me.y - 5.0],
                [me.x + 40.0, me.y - 5.0],
                [me.x + 40.0, me.y + 60.0],
                [me.x - 40.0, me.y + 60.0],
            ],
        },
    });
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    c.autoplay.team.mates = vec![crate::autoplay::Mate {
        name: "Leader".into(),
        leader: true,
        leads: true,
        world: me,
        cell: holtburg,
        ..Default::default()
    }];
    // Quiet for long enough that the patrol would go.
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(60));
    assert!(!c.grow_hunt(now, &cfg), "a follower wandered off");
    assert!(!c.traveling());

    // The one leading walks it.
    c.autoplay.team.mates.clear();
    c.autoplay.team.leader = true;
    assert!(c.grow_hunt(now, &cfg), "the leader stayed put");
    assert!(
        c.is_walking() || c.traveling(),
        "the leader's patrol does not move"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_follower_with_no_hunting_area_does_not_go_looking_for_a_ground_of_its_own() {
    // The guard that keeps a follower from walking an area of its
    // own covered the roam as well, but not the tail below it: a
    // party with no area configured had its followers fail the roam
    // on the first quiet minute and fall straight through to picking
    // a landblock and travelling to it -- which is the scattering
    // the guard was added to stop, only sooner than before.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let cfg = Growth::default();
    c.world.stats.level = 20;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    // A leader with no ground of its own to take, so nothing below
    // the roam can be following anybody.
    c.autoplay.team.mates = vec![crate::autoplay::Mate {
        name: "Leader".into(),
        leader: true,
        leads: true,
        world: me,
        cell: holtburg,
        ..Default::default()
    }];
    // Standing on the ground it is hunting, quiet long enough to
    // move on, and past its roams so the roam itself is refused.
    c.autoplay.growth.hunting_at = Some(holtburg >> 16);
    c.autoplay.growth.roams = ROAMS;
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(600));
    assert!(!c.grow_hunt(now, &cfg), "a follower went hunting alone");
    assert!(!c.traveling());
    assert_eq!(
        c.autoplay.growth.bound, None,
        "bound for a ground of its own"
    );

    // The one leading still moves the party on.
    c.autoplay.team.mates.clear();
    c.autoplay.team.leader = true;
    assert!(c.grow_hunt(now, &cfg), "the leader stayed put");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_to_a_ground_broken_off_by_a_corpse_is_walked_on() {
    // A body on the road -- a fellow's kill, shared -- took the
    // character off its walk to the ground, and walking to a corpse
    // ends a journey. Once the body was looted the hunting step found
    // no journey under way, took that for a walk that could not get
    // there, put the ground on the skip list and set off for another.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    c.world.player_guid = Some(0x5000_0001);
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let cfg = Growth::default();
    let at = Vec2::new(me.x + 250.0, me.y);
    let lb = (((at.x / 192.0) as u32) << 8) | (at.y / 192.0) as u32;
    assert!(
        c.grow_travel(ac_world::Place::on_map(at), crate::travel::ARRIVE),
        "no way to the ground"
    );
    c.autoplay.growth.bound = Some((lb, at, "Drudge".into()));

    c.interrupt_travel("walking to a corpse");
    assert!(c.grow_hunt(now, &cfg), "gave the walk up after a corpse");
    assert!(c.traveling(), "and did not walk on");
    assert!(c.autoplay.growth.bound.is_some());
    assert!(c.autoplay.growth.skip.is_empty(), "the ground was skipped");

    // Broken off again as soon as it is planned, it waits a moment
    // before planning the walk once more.
    c.interrupt_travel("walking to a corpse");
    assert!(c.grow_hunt(now + Duration::from_secs(1), &cfg));
    assert!(!c.traveling(), "planned again straight away");
    assert!(c.grow_hunt(now + WALK_ON_EVERY, &cfg));
    assert!(c.traveling());

    // A walk that ended by itself short of the ground still could not
    // get there.
    c.cancel_travel();
    assert!(!c.grow_hunt(now + WALK_ON_EVERY, &cfg));
    assert_eq!(c.autoplay.growth.bound, None);
    assert!(c.autoplay.growth.skip.iter().any(|(g, _)| *g == lb));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_to_a_ground_put_down_while_grow_stands_aside_is_walked_on() {
    // Grow stands aside (the party restocking, a creature in sight) and its journey is put down;
    // when grow looks again the walk is taken up, not read as a ground it could not reach.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    c.world.player_guid = Some(0x5000_0001);
    c.autoplay.config.enabled = true;
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let cfg = Growth::default();
    let at = Vec2::new(me.x + 250.0, me.y);
    let lb = (((at.x / 192.0) as u32) << 8) | (at.y / 192.0) as u32;
    c.autoplay.running = Some(crate::autoplay::growth::GROW_ROW);
    assert!(
        c.grow_travel(ac_world::Place::on_map(at), crate::travel::ARRIVE),
        "no way to the ground"
    );
    c.autoplay.running = None;
    c.autoplay.growth.bound = Some((lb, at, "Drudge".into()));

    c.autoplay.tick += 1;
    c.journey_row_aside(crate::autoplay::growth::GROW_ROW);
    c.autoplay.step = None;
    c.settle_going();
    assert!(
        !c.traveling(),
        "the journey outlived its row standing aside"
    );
    c.autoplay.running = Some(crate::autoplay::growth::GROW_ROW);
    assert!(c.grow_hunt(now, &cfg), "gave the walk up");
    c.autoplay.running = None;
    assert!(c.traveling(), "and did not walk on");
    assert!(c.autoplay.growth.skip.is_empty(), "the ground was skipped");
}

#[test]
fn a_walk_to_its_own_ground_is_let_go_once_it_follows() {
    // Going with the leader: a follower has no ground of its own to walk to. One it was bound for
    // goes when following begins, and one set while it follows (a town run ends with one) goes
    // when the hunting step next looks.
    let now = Instant::now();
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 20);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    c.autoplay.config.growth.town_runs = false;
    let me = c.my_position().expect("on its feet");
    let ground = (
        0xA9B3_0000,
        Vec2::new(me.x, me.y - 200.0),
        "south".to_string(),
    );
    c.autoplay.growth.bound = Some(ground.clone());
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let mut leader = crate::testkit::mate(0x5000_0002, "Verity");
    leader.leader = true;
    leader.leads = true;
    leader.world = me + glam::Vec3::new(8.0, 0.0, 0.0);
    c.autoplay.team = crate::testkit::view_of(vec![leader]);
    c.tick_autoplay(now);
    assert_eq!(c.autoplay.step, Some("follow"));
    assert_eq!(
        c.autoplay.growth.bound, None,
        "the walk to its ground outlived following"
    );
    // Beside the leader, with nothing else to do, the hunting step looks.
    c.autoplay.team.mates[0].world = me + glam::Vec3::new(2.0, 0.0, 0.0);
    c.autoplay.growth.bound = Some(ground);
    c.tick_autoplay(now + Duration::from_millis(100));
    assert_eq!(
        c.autoplay.growth.bound, None,
        "a follower kept a ground walk of its own"
    );
    assert!(!c.traveling(), "it set off for a ground of its own");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_camp_nothing_comes_to_is_looked_about() {
    // An outdoor ground crowded enough to be held rather than walked; held for good, a character
    // stood at it doing nothing while none came.
    let ground = ac_world::hunting::all()
        .iter()
        .find(|g| g.entrance.is_none() && g.suggested_tactic() == ac_world::hunting::Tactic::Camp)
        .expect("an outdoor camp");
    let block = ground.landblock << 16;
    let origin = ac_world::landblock_origin(block).truncate();
    let local = ground.at - origin;
    let outside = glam::Vec3::new(local.x, local.y, 0.0);
    let mut c = standing_at(ac_world::outdoor_cell(block, outside), outside);
    c.world.stats.level = ground.level as i32;
    c.autoplay.growth.hunting_at = Some(block >> 16);
    let cfg = Growth::default();
    let now = Instant::now();
    // Inside its quiet minute the spot is held.
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(30));
    assert!(!c.grow_hunt(now, &cfg), "held for the quiet minute");
    assert!(!c.traveling());
    // Past it, nothing is coming: the ground is looked about.
    let later = now + Duration::from_secs(40);
    assert!(
        c.grow_hunt(later, &cfg),
        "stood on at a camp nothing came to: {} {:#x} {:?}: {}",
        ground.name,
        ground.landblock,
        ground.at,
        c.autoplay.status
    );
    assert!(
        c.is_walking() || c.traveling(),
        "the look about does not move"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_camp_is_not_held_from_inside_a_building() {
    // The same ground's spot, the average of its spawn points, falls inside a building (cell
    // 0xA9B2011A): a character arriving there stood 134 s where no creature comes.
    let block = 0xA9B2_0000;
    let mut c = standing_at(0xA9B2_011A, glam::Vec3::new(74.0, 83.0, 94.0));
    c.world.stats.level = 7;
    c.autoplay.growth.hunting_at = Some(block >> 16);
    let cfg = Growth::default();
    let now = Instant::now();
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(12));
    assert!(c.grow_hunt(now, &cfg), "stood in the building");
    assert!(c.traveling());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_character_off_any_ground_goes_to_one_at_once() {
    // After a town run four characters stood 40-47 s in Holtburg's shops before choosing a ground:
    // the quiet minute is for a ground going quiet, and nothing spawns in town to wait for.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    assert_eq!(c.autoplay.growth.hunting_at, None);
    let cfg = Growth::default();
    let now = Instant::now();
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(1));
    assert!(c.grow_hunt(now, &cfg), "stood about in town");
    assert!(c.traveling());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_level_35_in_holtburg_sets_off_for_a_dungeon_and_keeps_moving() {
    // The easiest XP at 35 is a dungeon of Tuskers or Olthoi, 80-150 creatures at the step's XP,
    // not the five Armoredillos two kilometres out that the nearest ground was.
    let mut c =
        crate::testkit::standing_in_the_field(35, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let cfg = Growth::default();
    let t0 = Instant::now();
    // The Facility Hub's portal flags already earned, so a ground behind one plans straight.
    for u in ac_world::unlocks::earnable(35, &[]) {
        c.travel.quests_done.push(u.flag.clone());
    }
    c.autoplay.growth.quiet_since = Some(t0 - Duration::from_secs(1));
    assert!(c.grow_hunt(t0, &cfg), "stood about in town");
    let (lb, _, name) = c.autoplay.growth.bound.clone().expect("bound for a ground");
    let g = ac_world::hunting::at(lb).expect("a ground");
    println!(
        "bound for {name} {lb:#06x}: {:?}",
        c.travel_trip().map(|t| t.summary())
    );
    assert!(g.is_dungeon(), "{name} {lb:#06x} is open ground");
    let survived = c.proven_tier() + 1;
    assert!(
        g.tier().is_some_and(|t| t <= survived),
        "{g:?} past tier {survived}"
    );
    // And the journey is walked: never ten seconds in one place on the way to its first portal
    // (offline, nothing takes the character through it).
    let mouth = c
        .travel_trip()
        .and_then(|t| {
            t.steps.iter().find_map(|s| match s {
                ac_world::trip::Step::Portal { mouth, .. } => Some(mouth.at.truncate()),
                _ => None,
            })
        })
        .expect("a portal on the way");
    let dt = 0.05;
    let mut last = (c.my_position().unwrap(), t0);
    for frame in 0..90 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_player(crate::player::Input::default(), dt, now);
        let at = c.my_position().unwrap();
        if at.truncate().distance(mouth) < 2.0 {
            return;
        }
        if at.distance(last.0) > 2.0 {
            last = (at, now);
        }
        assert!(
            now.duration_since(last.1) < Duration::from_secs(10),
            "stood at {at} for 10 s, the portal at {mouth}"
        );
    }
    panic!("not at the portal at {mouth} after 90 s");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_dungeon_ground_is_arrived_at_underground_and_walked_by_the_explorer() {
    // Tusker Cave, where its portal lands. Arriving is being in the dungeon, not near its spot
    // in world xy; and with it quiet the rooms are explored rather than a roam aimed at the
    // surface above.
    let cave = ac_world::hunting::at(0x5B46).expect("Tusker Cave");
    let e = cave.entrance.expect("a way in");
    let p = ac_world::portals::all()
        .iter()
        .find(|p| p.to_cell == e.cell)
        .expect("the portal");
    let o = ac_world::landblock_origin(e.cell);
    let mut c = crate::testkit::standing_in_the_field(30, e.cell, p.to - o);
    let cfg = Growth::default();
    let now = Instant::now();
    c.autoplay.growth.bound = Some((cave.landblock, cave.at, cave.name.clone()));
    assert!(c.underground(), "the landing is not in the dungeon");
    assert!(!c.grow_hunt(now, &cfg));
    assert_eq!(c.autoplay.growth.hunting_at, Some(0x5B46));
    // The explorer, a step above the ground's, walks the rooms.
    assert!(
        c.autoplay_explore(now),
        "the explorer does not walk Tusker Cave"
    );
    // And should the hunt rules be asked with it quiet past the patrol's ten seconds, no roam
    // aims at the surface over the cave.
    let mut c2 = crate::testkit::standing_in_the_field(30, e.cell, p.to - o);
    c2.autoplay.growth.hunting_at = Some(0x5B46);
    c2.autoplay.growth.quiet_since = Some(now - Duration::from_secs(30));
    c2.grow_hunt(now, &cfg);
    assert_ne!(
        c2.autoplay.status,
        "nothing in sight; looking about the ground"
    );
}

/// Autoplay and the body, ticked together for up to `seconds` until a journey is under way; the
/// notes said on the way.
fn play_noting_till_travelling(c: &mut Client, t0: Instant, seconds: u32) -> Vec<String> {
    let dt = 0.05;
    let mut notes = Vec::new();
    for frame in 0..seconds * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt, now);
        for e in std::mem::take(&mut c.autoplay.announced) {
            if let crate::Event::Noted(n) = e {
                notes.push(n);
            }
        }
        if c.traveling() {
            break;
        }
    }
    notes
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_dungeon_crossed_on_the_way_to_a_ground_is_not_explored_in_its_place() {
    // Blargerton, bound for the Hea Hunters of the Tumerok Cave through Mountain Keep, was drawn
    // into a fight there; the journey ended, and the explorer, a step above the ground's, walked
    // Mountain Keep instead of taking the walk up again, round three rooms with no way into them.
    let mut c =
        crate::testkit::standing_in_the_field(35, 0x01D2_0309, glam::Vec3::new(57.5, -70.0, 12.0));
    c.autoplay.config.enabled = true;
    c.autoplay.config.fight.enabled = true;
    let cave = ac_world::hunting::at(0x0286).expect("the Tumerok Cave");
    let t0 = Instant::now();
    c.autoplay.growth.bound = Some((cave.landblock, cave.at, cave.name.clone()));
    // Until the walk is taken up: offline no portal takes the character on, and one reached
    // down the drops leaves it below with only the explorer's rooms to walk.
    let notes = play_noting_till_travelling(&mut c, t0, 30);
    let round = notes.iter().filter(|n| n.contains("no way into")).count();
    println!(
        "{notes:#?}\nstep {:?} status {:?} travelling {} bound {:?}",
        c.autoplay.step_name(),
        c.autoplay.status,
        c.traveling(),
        c.autoplay.growth.bound_landblock()
    );
    assert!(round <= 3, "went round Mountain Keep's rooms {round} times");
    assert!(c.traveling(), "the walk was never taken up again");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_dungeon_portal_below_its_landing_is_walked_down_to_by_its_drops() {
    // Mountain Keep's "Holtburg" portal, 18 m under its landing: no stairs lead down, the drops
    // off its ledges do. The journey takes it along that plan only, and the walk arrives.
    let mut c =
        crate::testkit::standing_in_the_field(35, 0x01D2_02F7, glam::Vec3::new(47.9, -69.9, 12.0));
    let cave = ac_world::hunting::at(0x0286).expect("the Tumerok Cave");
    // The clock the first walk is planned on: offline, planning takes seconds.
    let t0 = Instant::now();
    assert!(
        c.journey_to(cave.place(), crate::travel::ARRIVE),
        "no journey at all"
    );
    let o = ac_world::landblock_origin(0x01D2_0000);
    let inner = o + glam::Vec3::new(80.1, -57.5, -6.0);
    let first = c.travel_trip().and_then(|t| {
        t.steps.iter().find_map(|s| match s {
            ac_world::trip::Step::Portal { mouth, .. } => Some(mouth.at.truncate()),
            _ => None,
        })
    });
    assert!(
        first.is_some_and(|m| m.distance(inner.truncate()) < 3.0),
        "not bound for the portal below: {first:?}"
    );
    let dt = 0.05;
    let mut dropped = false;
    for frame in 0..30 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_player(crate::player::Input::default(), dt, now);
        dropped |= c.steering.route.as_ref().is_some_and(|r| {
            r.waypoints
                .iter()
                .any(|w| w.kind == ac_scene::nav::EdgeKind::Drop)
        });
        let at = c.player.as_ref().unwrap().world_position();
        if at.distance(inner) < 1.5 {
            assert!(dropped, "came down by no planned drop");
            return;
        }
    }
    let at = c.player.as_ref().unwrap().world_position() - o;
    panic!("not at the portal below after 30 s: at {at}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_better_ground_further_off_is_chosen() {
    // A level 37 by the Hea dungeon's portal: the Tusker dungeons pay more, and a journey of
    // minutes against a stay of hours is not worth less XP an hour.
    let mut c = crate::testkit::standing_in_the_field(
        37,
        0x17B2_0038,
        glam::Vec3::new(4465.6 - 4416.0, 34254.7 - 34176.0, 0.0),
    );
    // Tusker Guards killed: tier 4 survived, so the Tusker dungeons are in reach.
    c.autoplay.growth.proven_tier = 4;
    let (best, _) = c
        .best_ground(37, &[], Instant::now())
        .ok()
        .flatten()
        .expect("a ground");
    println!("chose {} {:#06x}", best.name, best.landblock);
    assert_ne!(best.landblock, 0x0286, "the nearer Hea dungeon");
    let hea = ac_world::hunting::at(0x0286).expect("the Hea dungeon");
    assert!(best.worth() >= hea.worth(), "{best:?}");
    assert!(best.tier().is_some_and(|t| t <= 5), "{best:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_character_beside_a_warden_takes_no_flag_its_ground_does_not_need() {
    // Hunter's Leap's Warden is in reach at a level his flag is earned, but the ground chosen
    // needs none: the character goes to hunt and is not flagged.
    let mut c = crate::quest_flags::tests::beside_the_warden(20);
    let cfg = Growth::default();
    let now = Instant::now();
    c.autoplay.growth.quiet_since = Some(now - std::time::Duration::from_secs(1));
    let (g, earn) = c
        .best_ground(20, &[], now)
        .ok()
        .flatten()
        .expect("a ground");
    assert!(earn.is_none(), "{} asks for {earn:?}", g.name);
    assert!(c.grow_hunt(now, &cfg));
    assert!(c.visiting().is_none(), "{}", c.autoplay.status);
    assert!(!c.holds_quest_flag("fachubhuntersleapportal_flag"));
    assert!(
        c.autoplay.growth.bound_landblock().is_some(),
        "{}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_kill_task_taken_up_sends_the_character_to_hunt_its_creature() {
    // A level 15 in Holtburg with San Ming's Blood Shreth task taken up, every other quest off.
    let shreth = "killtaskbloodshreth";
    let mut c =
        crate::testkit::standing_in_the_field(15, 0xA9B4_0019, glam::Vec3::new(83.3, 14.04, 94.0));
    let (plain, _) = c
        .best_ground(15, &[], Instant::now())
        .ok()
        .flatten()
        .expect("a ground");
    let mut off: Vec<String> = ac_world::quests::all()
        .iter()
        .map(|r| r.id.to_string())
        .collect();
    off.retain(|id| id != shreth);
    off.dedup();
    c.autoplay.config.quests = crate::autoplay::Quests {
        on: true,
        off,
        ..Default::default()
    };
    c.quest_log.note_kills(shreth, 0);
    c.refresh_quests(Instant::now());
    let (drawn, _) = c
        .best_ground(15, &[], Instant::now())
        .ok()
        .flatten()
        .expect("a ground");
    let want = ac_world::quests::Want::Kill(shreth.into());
    let spawns_shreth = ac_world::quests::sources_of(&want)
        .any(|s| s.landblocks.iter().any(|&(lb, _)| lb == drawn.landblock));
    println!(
        "chose {} {:#06x}, not {} {:#06x}",
        drawn.name, drawn.landblock, plain.name, plain.landblock
    );
    assert!(spawns_shreth, "{drawn:?}");
    assert_ne!(drawn.landblock, plain.landblock);
}

/// `c` pursuing the Engorged Eater Jaw, its hunt worked at `lb`, a journey ending at `place`.
fn pursuing_the_jaw(c: &mut Client, lb: u32, place: Place) {
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "engorgedeaterjaw".into(),
        title: "Engorged Eater Jaw".into(),
        step: crate::autoplay::PursuitStep::Hunt {
            landblock: lb,
            creature: "Engorged Eater".into(),
            place: "Remote Empyrean Vault".into(),
            more: 1,
        },
        working: true,
        via: None,
    }];
    c.autoplay.growth.pursuit_grounds = vec![(lb, place)];
    c.autoplay.growth.pursuit_sought = vec![28849];
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_banderling_blade_is_walked_into_through_a_cave_with_no_warden_flag() {
    // From Holtburg at 45, the Banderling Blade dungeon (0x018B): its "A Cave" portal stands in a
    // cell at 0xB59D0100 reached from the ground outside, so the Facility Hub's Dangerous Cave
    // portal and its Mosswart Warden's flag are only a shortcut (a flag earned first is
    // a_flag_a_warden_gives_is_earned_first).
    let mut c =
        crate::testkit::standing_in_the_field(45, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let g = ac_world::hunting::at(0x018B).expect("the Banderling Blade ground");
    let (_, earn) = c
        .journey_way(g.place())
        .ok()
        .flatten()
        .expect("a way there");
    assert!(earn.is_none(), "{earn:?} asked for");
    let held = c.travel.quests_done.clone();
    let trip = c
        .journey_plan(g.place(), &held)
        .ok()
        .flatten()
        .expect("a trip");
    assert!(
        trip.steps
            .iter()
            .any(|s| matches!(s, ac_world::trip::Step::Portal { name, .. } if name == "A Cave")),
        "{:?}",
        trip.steps
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pursued_jaw_sends_the_character_to_its_dungeon_with_grounds_off() {
    // The jaw's Engorged Eaters are in the Remote Empyrean Vault (0x0001), level 80 against 85.
    let mut c =
        crate::testkit::standing_in_the_field(85, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.growth.hunt_grounds = false;
    let vault = ac_world::hunting::at(0x0001).expect("the vault's ground");
    let now = Instant::now();
    assert!(!c.autoplay_grow(now), "grounds off, nothing pursued");
    pursuing_the_jaw(&mut c, 0x0001, vault.place());
    assert!(c.autoplay_grow(now), "{}", c.autoplay.status);
    assert_eq!(c.autoplay.growth.bound_landblock(), Some(0x0001));
    assert!(c.traveling());
    assert!(
        c.autoplay.status.contains("for Engorged Eater Jaw"),
        "{}",
        c.autoplay.status
    );
}

#[test]
fn on_the_pursued_ground_the_character_stays() {
    let holtburg = 0xA9B4_0019;
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 85);
    crate::testkit::stand(&mut c, holtburg, glam::Vec3::new(84.0, 84.0, 94.0));
    let here = Place {
        at: c.my_position().unwrap(),
        cell: holtburg,
    };
    pursuing_the_jaw(&mut c, holtburg >> 16, here);
    let cfg = Growth::default();
    let now = Instant::now();
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(3_600));
    c.autoplay.growth.roams = u32::MAX;
    // Looked over, then waited at: with no spawn spot known its place is stood at.
    c.grow_hunt(now, &cfg);
    c.grow_hunt(now + Duration::from_secs(16), &cfg);
    assert_eq!(c.autoplay.growth.hunting_at, Some(holtburg >> 16));
    assert_eq!(
        c.autoplay.growth.bound_landblock(),
        None,
        "left for another ground"
    );
}

#[test]
fn no_way_to_any_source_holds_the_pursuit_with_its_reason() {
    // Nothing leads into 0x0024 (no portal, NPC way or gem in the data): no journey ends there.
    // 0x0003 has the Niffis Fighting Pits gem, which a shop sells; a Crude Statue opens 0x000B.
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 85);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    let nowhere = Place {
        at: ac_world::landblock_origin(0x0024_0100),
        cell: 0x0024_0100,
    };
    pursuing_the_jaw(&mut c, 0x0024, nowhere);
    let now = Instant::now();
    assert!(!c.grow_hunt(now, &Growth::default()));
    let held = c.autoplay.growth.pursuit_held.get("engorgedeaterjaw");
    assert_eq!(
        held.map(|(why, _)| why.as_str()),
        Some("no journey reaches any place Engorged Eater is found")
    );
    assert!(
        c.quest_board_at.is_none(),
        "the board is not worked out again"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_level_40_whose_ground_needs_no_flag_visits_no_warden() {
    // Holding no Facility Hub flag, a quiet level 40 in Holtburg goes straight to its ground: a
    // Warden is visited only when the way to the ground chosen runs through the portal of one.
    let mut c =
        crate::testkit::standing_in_the_field(40, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let cfg = Growth::default();
    let t0 = Instant::now();
    c.autoplay.growth.quiet_since = Some(t0 - Duration::from_secs(1));
    let (g, earn) = c.best_ground(40, &[], t0).ok().flatten().expect("a ground");
    assert!(earn.is_none(), "{} asks for {earn:?}", g.name);
    assert!(c.grow_hunt(t0, &cfg), "stood about in town");
    assert_eq!(c.visiting(), None, "off to a Warden for {}", g.name);
    let (lb, _, _) = c.autoplay.growth.bound.clone().expect("bound for a ground");
    assert_eq!(lb, g.landblock);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_put_down_while_the_player_steers_is_walked_on_once_the_keys_are_let_go() {
    // Live (Blargerton, 0x9BE0, autoplay on): a movement key held cancelled each journey the
    // tick it was planned, every row read that as no way, and nine grounds were skipped 20 min.
    use ac_world::object::Position;
    use ac_world::recalls::position_type;
    let cell = 0x9BE0_0012;
    let at = glam::Vec3::new(29_808.307, 43_045.4, 145.142);
    let mut c =
        crate::testkit::standing_in_the_field(41, cell, at - ac_world::landblock_origin(cell));
    let lifestone = Position::new_flat(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.learn_recall_position(position_type::SANCTUARY, lifestone);
    c.autoplay.config.enabled = true;
    let t0 = Instant::now();
    c.autoplay.growth.quiet_since = Some(t0 - Duration::from_secs(600));
    let keys = crate::player::Input {
        forward: 1.0,
        run: true,
        ..Default::default()
    };
    let mut t = t0;
    for frame in 0..40 {
        t += Duration::from_millis(50);
        c.tick_autoplay(t);
        let input = if frame < 20 { keys } else { Default::default() };
        let _ = c.tick_player(input, 0.05, t);
    }
    let skipped: Vec<u32> = c.autoplay.growth.skip.iter().map(|(g, _)| *g).collect();
    assert!(
        skipped.is_empty(),
        "grounds skipped as unreachable: {skipped:x?}"
    );
    assert!(
        c.autoplay.growth.bound.is_some() && c.traveling(),
        "not walked on"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pursued_ground_left_by_switching_autoplay_off_is_gone_back_to() {
    // Blargerton, set off for Tusker Barracks (2 min, 54 Tusker Guards), was switched off a second
    // later: the journey went, the ground was struck off as unreachable, and on again he set off
    // for one 13 min away.
    let mut c =
        crate::testkit::standing_in_the_field(85, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.growth.hunt_grounds = false;
    let vault = ac_world::hunting::at(0x0001).expect("the vault's ground");
    pursuing_the_jaw(&mut c, 0x0001, vault.place());
    let now = Instant::now();
    assert!(c.autoplay_grow(now), "{}", c.autoplay.status);
    assert!(
        c.autoplay.status.contains("Remote Empyrean Vault"),
        "{}",
        c.autoplay.status
    );
    assert!(c.autoplay_grow(now), "{}", c.autoplay.status);
    assert!(
        c.autoplay.status.contains("step 1 of"),
        "metres to a dungeon's cells: {}",
        c.autoplay.status
    );
    c.autoplay.was_on = true;
    c.autoplay.config.enabled = false;
    c.tick_autoplay(now);
    assert!(!c.traveling(), "travelled on with autoplay off");
    c.autoplay.config.enabled = true;
    let later = now + Duration::from_secs(2);
    c.autoplay_grow(later);
    assert!(
        c.autoplay.growth.skip.since(&0x0001).is_none(),
        "struck off as unreachable"
    );
    assert!(c.autoplay_grow(later), "{}", c.autoplay.status);
    assert_eq!(c.autoplay.growth.bound_landblock(), Some(0x0001));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_mage_hunts_where_it_kills_fastest() {
    // Blargerton at 50, five hundred Tusker Guards behind him (tier 4), was sent to Tumerok
    // Lieutenants (tier 2-3) because a level window ruled the guards out. No level decides it:
    // up to a tier past what he survived, by XP per cast of his own fastest kill.
    let now = Instant::now();
    let (mut c, _) = crate::testkit::a_caster_knowing(
        now,
        &[
            "Force Bolt VI",
            "Flame Bolt VI",
            "Frost Bolt VI",
            "Piercing Vulnerability Other VI",
        ],
    );
    for skill in [33, 34] {
        crate::testkit::trained_in(&mut c, skill, 350);
    }
    c.world.stats.level = 50;
    c.autoplay.growth.proven_tier = 4;
    let (best, _) = c
        .best_ground(50, &[], now)
        .ok()
        .flatten()
        .expect("a ground");
    println!(
        "chose {} {:#06x}, tier {:?}",
        best.name,
        best.landblock,
        best.tier()
    );
    assert!(best.tier().is_some_and(|t| t <= 5), "{best:?}");
    assert_ne!(best.landblock, 0x5643, "the Tumerok Lieutenants");
}

/// At the Catacombs of Ithaenc's landing, hunting the Putrid Moarsman that carries the Ancient
/// Key for Recall the Sanctuary: the character, and its room.
fn landed_for_the_moarsman() -> (Client, Place) {
    let lb = 0x02B7;
    let want = ac_world::quests::Want::Item(8511);
    let room = ac_world::quest_chain::source_grounds(&want)
        .into_iter()
        .find(|g| g.landblock == lb)
        .and_then(|g| g.place)
        .expect("the Moarsman's room");
    // The key's own Putrid Moarsman (8866), not one of its thirteen namesakes (4248).
    assert_eq!(room.cell, 0x02B7_0103, "{room:?}");
    let mut c =
        crate::testkit::standing_in_the_field(60, 0x02B7_02F1, glam::Vec3::new(70.0, -60.0, 0.005));
    c.world.player_guid = Some(crate::testkit::ME);
    c.autoplay.config.enabled = true;
    c.autoplay.config.fight.enabled = true;
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "learn:2023".into(),
        title: "Recall the Sanctuary".into(),
        step: crate::autoplay::PursuitStep::Hunt {
            landblock: lb,
            creature: "Putrid Moarsman".into(),
            place: "Catacombs of Ithaenc".into(),
            more: 1,
        },
        working: true,
        via: None,
    }];
    c.autoplay.growth.pursuit_grounds = vec![(lb, room)];
    // What drops the key, as the pursuit seeks it.
    c.autoplay.growth.pursuit_sought = ac_world::quests::sources_of(&want)
        .filter(|s| s.kind.is_hunted())
        .map(|s| s.wcid)
        .collect();
    (c, room)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pursued_creatures_room_is_walked_into_from_its_dungeons_landing() {
    // Blargerton, landed in the Catacombs of Ithaenc for the Putrid Moarsman: the journey ended
    // 21 m short of its room, explore paced the landing's rooms, and 32 m off the ground was
    // given up as "could not reach the Putrid Moarsman ground".
    let (mut c, room) = landed_for_the_moarsman();
    let lb = 0x02B7;
    let t0 = Instant::now();
    let dt = 0.05;
    let mut nearest = f32::MAX;
    for frame in 0..60 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt, now);
        let me = c.my_position().unwrap();
        nearest = nearest.min(me.truncate().distance(room.at.truncate()));
    }
    assert!(
        nearest <= ROOM_REACH + 0.5,
        "came within {nearest:.1} m of {room:?}"
    );
    assert_eq!(
        c.autoplay.growth.hunting_at,
        Some(lb),
        "{}",
        c.autoplay.status
    );
    assert!(
        c.autoplay.growth.skip.since(&lb).is_none(),
        "the ground was given up"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pursued_creatures_one_room_is_held_not_the_dungeon_explored() {
    // Once in the Moarsman's room the explorer took the Catacombs and walked them to the bottom:
    // the key's Moarsman spawns in one room, 54 m down past a wall the walk graph has no way
    // through, which is flown to and waited in.
    let (mut c, room) = landed_for_the_moarsman();
    c.autoplay.growth.hunting_at = Some(0x02B7);
    // Through the Catacombs portal after flying the ruins to it, for this same room: that flight
    // is no bar to the dungeon's (live: "no way left, and no flying it", every tick).
    c.flown_to_a_hop(crate::Goal::At {
        place: room,
        within: ROOM_REACH,
    });
    let t0 = Instant::now();
    let dt = 0.05;
    for frame in 0..90 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt, now);
        assert!(
            c.autoplay.room_bound.is_none(),
            "exploring: {}",
            c.autoplay.status
        );
    }
    let me = c.my_position().unwrap();
    assert!(
        me.distance(room.at) <= ROOM_HELD,
        "{:.1} m from the room: {}",
        me.distance(room.at),
        c.autoplay.status
    );
    assert!(
        c.autoplay
            .status
            .contains("waiting for the Putrid Moarsman"),
        "{}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_body_in_the_air_plans_nothing_and_skips_no_ground() {
    // Planned from mid-air, every way was no way and every row read that as a ground it could not
    // reach: nine grounds skipped in 2 s. From the air nothing is planned; landed, it sets off.
    use ac_world::object::Position;
    use ac_world::recalls::position_type;
    let cell = 0x9BE0_0012;
    let at = glam::Vec3::new(29_808.307, 43_045.4, 145.142);
    let up = at - ac_world::landblock_origin(cell) + glam::Vec3::Z * 20.0;
    let mut c = crate::testkit::standing_in_the_field(41, cell, up);
    let lifestone = Position::new_flat(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.learn_recall_position(position_type::SANCTUARY, lifestone);
    c.autoplay.config.enabled = true;
    let t0 = Instant::now();
    c.autoplay.growth.quiet_since = Some(t0 - Duration::from_secs(600));
    let airborne = |c: &Client| c.player.as_ref().is_some_and(|p| p.is_airborne());
    // Let go 20 m up, as a flight put down drops the body.
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true) && c.set_noclip(false), "flying refused");
    assert!(airborne(&c), "not falling");
    let mut t = t0;
    let plans = c.pathfinder.plans;
    let mut fell = 0;
    for _ in 0..200 {
        t += Duration::from_millis(50);
        let aloft = airborne(&c);
        c.tick_autoplay(t);
        if aloft {
            fell += 1;
            assert!(!c.traveling(), "set off from the air");
            assert_eq!(c.pathfinder.plans, plans, "planned from the air");
        } else if c.traveling() {
            break;
        }
        let _ = c.tick_player(crate::player::Input::default(), 0.05, t);
    }
    assert!(fell > 5, "fell for {fell} ticks");
    let skipped: Vec<u32> = c.autoplay.growth.skip.iter().map(|(g, _)| *g).collect();
    assert!(
        skipped.is_empty(),
        "grounds skipped from the air: {skipped:x?}"
    );
    assert!(
        c.refusals.is_empty(),
        "refused from the air: {:?}",
        c.refusals
    );
    assert!(c.traveling(), "never set off once landed");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn outdoors_the_pursued_creatures_spawn_spots_are_gone_round() {
    // Outdoors the ground said "nothing in sight; looking about the ground" and roamed: its
    // creature's own spawn spots are gone to, nearest first, as a dungeon's rooms are.
    let outdoors = |lb: u32| {
        ac_world::spawns::in_block(lb << 16)
            .iter()
            .filter(|s| !s.indoors())
            .collect::<Vec<_>>()
    };
    let ground = ac_world::hunting::all()
        .iter()
        .find(|g| !g.is_dungeon() && outdoors(g.landblock).len() > 1)
        .expect("an outdoor ground with spawns");
    let place = ground.place();
    let origin = ac_world::landblock_origin(place.cell);
    let mut c = crate::testkit::standing_in_the_field(30, place.cell, place.at - origin);
    let me = c.my_position().unwrap();
    let spawn = outdoors(ground.landblock)
        .into_iter()
        .filter(|s| s.at.truncate().distance(me.truncate()) > 20.0)
        .min_by(|a, b| a.at.distance(me).total_cmp(&b.at.distance(me)))
        .expect("a spawn spot away from the ground's place")
        .clone();
    let here = Place {
        at: me,
        cell: place.cell,
    };
    pursuing_the_jaw(&mut c, place.cell >> 16, here);
    c.autoplay.growth.pursuit_sought = vec![spawn.wcid];
    let now = Instant::now();
    assert_eq!(c.grow_pursuit(now), Some(true), "{}", c.autoplay.status);
    assert!(
        c.autoplay.status.contains("spawn spot"),
        "{}",
        c.autoplay.status
    );
    let goal = c.travel_goal_xy().expect("walking");
    let nearest = ac_world::spawns::in_block(place.cell & 0xFFFF_0000)
        .iter()
        .filter(|s| s.wcid == spawn.wcid && s.at.truncate().distance(me.truncate()) > 8.0)
        .map(|s| s.at.truncate().distance(me.truncate()))
        .fold(f32::MAX, f32::min);
    assert!(
        (goal.distance(me.truncate()) - nearest).abs() < 5.0,
        "not the nearest spot: {goal:?}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_search_that_found_no_ground_is_made_again_on_the_retry_clock_not_every_tick() {
    // Off any ground with none to be had, the search (pack walks and up to six journey plans)
    // ran on every idle tick: its siblings each wait RETRY_AFTER.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let now = Instant::now();
    for g in ac_world::hunting::all() {
        c.autoplay.growth.skip.mark(g.landblock, now);
    }
    let cfg = Growth::default();
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(1));
    assert!(!c.grow_hunt(now, &cfg), "{}", c.autoplay.status);
    assert!(!c.traveling());
    let next = c.autoplay.growth.next_hunt;
    assert!(next.is_some_and(|t| t > now), "searched again next tick");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_ground_stood_on_over_its_landblock_s_edge_is_waited_at_not_left() {
    // The Gotrok Obeloths' ground (A911) has its spot 9 m from the landblock east of it: arrived
    // at from there, the quiet wait read the landblock stood in and chose another ground at once.
    let mut c = standing_at(0xAA11_0002, glam::Vec3::new(5.0, 30.0, 60.0));
    c.world.stats.level = 30;
    c.autoplay.growth.hunting_at = Some(0xA911);
    let cfg = Growth::default();
    let now = Instant::now();
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(1));
    assert!(!c.grow_hunt(now, &cfg), "{}", c.autoplay.status);
    assert!(!c.traveling(), "left: {}", c.autoplay.status);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_patrol_of_an_area_swapped_out_is_let_go() {
    // Its point in the old area "test", the area now "test2": the patrol walked out, keeping to
    // the area walked back, six times a second.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let cfg = Growth::default();
    c.world.stats.level = 20;
    let square = |x: f32| crate::hunt::Shape::Outline {
        points: vec![
            [x - 20.0, me.y - 20.0],
            [x + 20.0, me.y - 20.0],
            [x + 20.0, me.y + 20.0],
            [x - 20.0, me.y + 20.0],
        ],
    };
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "test2".into(),
        shape: square(me.x),
    });
    let old = glam::Vec2::new(me.x + 120.0, me.y);
    c.autoplay.growth.looking_to = Some((old, "nothing in sight; looking about test".into()));
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(60));
    c.grow_hunt(now, &cfg);
    assert_ne!(
        c.autoplay.growth.looking_to.as_ref().map(|l| l.0),
        Some(old),
        "still walking the old area's patrol"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_hunting_area_is_never_left_for_a_better_ground_while_a_quest_is_pursued() {
    // Blargerton, Matron Hive East his area, with a pursued quest waiting out its timer: the pursuit
    // set the area aside, handed the hunt back, and the level table sent him 6.8 km to Brier Wasps.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let now = Instant::now();
    let cfg = Growth::default();
    c.world.stats.level = 120;
    c.autoplay.growth.proven_tier = 7;
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "matron".into(),
        shape: crate::hunt::Shape::Dungeon {
            landblock: 0x6146_0000,
            rooms: Vec::new(),
        },
    });
    c.pursuit = vec![crate::autoplay::growth::pursuit::PursuitLine {
        id: "stipendtimer".into(),
        title: "Stipend".into(),
        step: crate::autoplay::growth::pursuit::PursuitStep::Waiting { until: u64::MAX },
        working: true,
        via: None,
    }];
    assert!(c.is_pursuing() && c.hunting_area().is_none());
    c.autoplay.growth.hunting_at = Some(holtburg >> 16);
    c.autoplay.growth.roams = ROAMS;
    c.autoplay.growth.quiet_since = Some(now - Duration::from_secs(600));
    assert!(!c.grow_hunt(now, &cfg), "{}", c.autoplay.status);
    assert_eq!(c.autoplay.growth.bound, None, "bound for another ground");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_to_a_ground_held_for_a_buff_is_no_ground_out_of_reach() {
    // Blargerton, just dead with every bane down: the journey to Coglock's ground was held for
    // the buffs (`held_for_buffs`), never set off, and the next look read that as a ground out of
    // reach; a vendor run and a portal gem for the "unreachable" ground followed, each the same.
    let now = Instant::now();
    let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(now);
    c.autoplay.config.enabled = true;
    let cfg = Growth::default();
    let me = c.player.as_ref().unwrap().world_position();
    let at = Vec2::new(me.x + 250.0, me.y);
    let lb = (((at.x / 192.0) as u32) << 8) | (at.y / 192.0) as u32;
    assert!(
        c.grow_travel(ac_world::Place::on_map(at), crate::travel::ARRIVE),
        "the held journey read as no way"
    );
    assert!(!c.traveling(), "set off with a buff down");
    c.autoplay.growth.bound = Some((lb, at, "Coglock".into()));
    assert!(c.grow_hunt(now, &cfg), "gave the ground up while buffing");
    assert!(c.autoplay.growth.bound.is_some());
    assert!(c.autoplay.growth.skip.is_empty(), "the ground was skipped");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_ground_whose_plan_comes_in_between_ticks_is_walked_to() {
    // Blargerton in Hizk Ri's sewer: the plan to Jrvik's ground came in off the frame between two
    // ticks, the next look found no journey, none broken off and none planning, and struck the
    // ground off as out of reach; every ground went so, and the quest went back for the Philter.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    c.trip_planner.plan_in_place(false);
    let cfg = Growth::default();
    let me = c.player.as_ref().unwrap().world_position();
    let at = Vec2::new(me.x + 250.0, me.y);
    let lb = (((at.x / 192.0) as u32) << 8) | (at.y / 192.0) as u32;
    assert!(c.grow_travel(ground_place(lb, at), c.ground_reach(lb)));
    assert!(!c.traveling(), "planned on the frame");
    c.autoplay.growth.bound = Some((lb, at, "Jrvik".into()));
    // The answer in, taken off the line by the frame's tick before the hunt looks again.
    let asked = Instant::now();
    while c.trip_planner.routing(Instant::now()).is_some() {
        assert!(asked.elapsed() < Duration::from_secs(30), "no plan came");
        std::thread::sleep(Duration::from_millis(5));
        c.trip_planner.tick();
    }
    assert!(c.grow_hunt(Instant::now(), &cfg), "gave the ground up");
    assert!(
        c.autoplay.growth.skip.is_empty(),
        "the ground was struck off"
    );
    assert!(c.traveling(), "the plan in was not taken");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_boss_absent_from_its_room_is_looked_for_in_its_others_under_blows() {
    // Blargerton stood in the Liazk Itzi Overseer's first room fighting Adherents for minutes; the
    // Overseer spawns in one of three rooms, as do the three other bosses whose kill counts.
    let room = glam::Vec3::new(72.1, -328.2, -24.0);
    let mut c = crate::testkit::standing_in_the_field(121, 0x6246_0102, room);
    c.autoplay.config.enabled = true;
    let me = c.my_position().unwrap();
    pursuing_the_jaw(
        &mut c,
        0x6246,
        Place {
            at: me,
            cell: 0x6246_0102,
        },
    );
    c.autoplay.growth.pursuit_sought = vec![27131, 27132, 27133, 27134];
    let rooms: Vec<Place> = ac_world::spawns::in_block(0x6246_0000)
        .iter()
        .filter(|s| c.autoplay.growth.pursuit_sought.contains(&s.wcid))
        .map(|s| Place {
            at: s.at,
            cell: s.cell,
        })
        .collect();
    let others = |at: glam::Vec3| {
        rooms
            .iter()
            .filter(|r| r.cell != 0x6246_0102)
            .map(|r| r.at.distance(at))
            .fold(f32::MAX, f32::min)
    };
    let start = others(me);
    let dt = 0.05;
    let t0 = Instant::now();
    let mut fought = 0;
    let mut nearest = start;
    for frame in 0..120 * 20 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        // An Adherent at his heels, hitting him, all the way.
        let pl = c.player.as_ref().unwrap();
        let (cell, at) = (pl.cell, pl.world_position());
        let mut adherent = crate::testkit::creature(0x8000_0002, "Burun Ruuk Adherent");
        adherent.weenie_class_id = 27130;
        adherent.object_desc_flags = ac_world::object_desc_flags::ATTACKABLE;
        adherent.position = Some(ac_world::object::Position::new_flat(
            cell,
            at + glam::Vec3::new(2.0, 0.0, 0.0) - ac_world::landblock_origin(cell),
        ));
        c.world.objects.insert(adherent.guid, adherent);
        crate::testkit::appraised_as(&mut c, 0x8000_0002, Some(110), 900);
        c.autoplay.attacked_by("Burun Ruuk Adherent", now);
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt, now);
        // Fought only once round its rooms, the rule's own word (is_going_round): before, never.
        if c.autoplay.step == Some("fight") && c.is_going_round(0x6246, now) {
            fought += 1;
        }
        nearest = nearest.min(others(c.my_position().unwrap()));
    }
    // Unfixed he fought it 22 s, till "no damage in a while" let go one that never dies; in the
    // Halls each dies and the next comes.
    assert_eq!(fought, 0, "stood fighting an Adherent with rooms left");
    assert!(
        nearest < 8.0,
        "no other room reached: {start:.0} m -> {nearest:.0} m, {}",
        c.autoplay.status
    );
}
