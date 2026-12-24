use std::time::{Duration, Instant};

use glam::Vec3;

use super::*;
use crate::autoplay::team::assign::Assignment;
use crate::autoplay::{EscortJob, JobStage, Role};
use crate::testkit;

/// The Holtburg field, where every character here stands.
const HOLTBURG: u32 = 0xA9B4_0019;

/// A job on its Work stage for one member, Squad A.
fn working() -> EscortJob {
    EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    }
}

/// A floor pickup at world `at` in the Holtburg field.
fn pickup(at: Vec3) -> JobPlace {
    JobPlace {
        cell: HOLTBURG,
        at,
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
        hide: false,
    }
}

#[test]
fn an_escort_at_a_pickup_fights_only_what_is_on_him_and_it_is_clear_once_none_fights_us() {
    // At the Tamian note Bloods kept respawning about it and nobody came down for 7 minutes; the
    // user (2026-11-29): only what fights him or a member counts, idle ones about it do not.
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.role = Role::Escort;
    let me = c.my_position().expect("on its feet");
    let warlock = warlock(&mut c, 0x8000_0002, 20.0);
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.squad.errand = Some(pickup(me + Vec3::new(5.0, 0.0, 0.0)));
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.job = Some(working());
    assert_eq!(c.squad_word().clearing, None, "an idle Warlock 15 m off it");
    let cfg = c.autoplay.config.fight.clone();
    assert_eq!(c.pick_target(&cfg, Instant::now()), None, "fought one idle");
    // On him: his to fight, and the squad waits for it.
    c.world.objects.get_mut(&warlock).unwrap().pursuing = c.world.player_guid;
    assert!(
        c.squad_word().clearing.is_some(),
        "one on him let them down"
    );
    assert_eq!(c.pick_target(&cfg, Instant::now()), Some(warlock));
    // On a member: the same.
    c.world.objects.get_mut(&warlock).unwrap().pursuing = Some(0x5000_0002);
    assert!(
        c.squad_word().clearing.is_some(),
        "one on Squad A let them down"
    );
    c.world.objects.remove(&warlock);
    assert_eq!(c.squad_word().clearing, None, "nothing left about it");
}

#[test]
fn a_member_hovers_out_of_reach_above_the_errand_being_cleared_and_flies_down_once_clear() {
    let mut c = testkit::character_of_level(testkit::no_data(), 5);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let me = c.my_position().expect("on its feet");
    let errand = pickup(me + Vec3::new(30.0, 0.0, 0.0));
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = errand.at;
    him.cell = HOLTBURG;
    him.squad.job = Some(working());
    him.squad.clearing = Some(errand.clone());
    let name = c.world.stats.name.clone();
    let hover = Assignment::Hover {
        errand: errand.clone(),
    };
    him.squad.assigned = vec![(name.clone(), hover)];
    c.autoplay.team = testkit::view_of(vec![him]);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    let run = |c: &mut Client, now: &mut Instant, secs: u32| {
        for _ in 0..secs * 20 {
            *now += dt;
            c.tick_autoplay(*now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), *now);
        }
    };
    // Up at the flight's climb (`CLIMB_RATE` of the run speed).
    run(&mut c, &mut now, 90);
    let at = c.my_position().unwrap();
    let up = errand.at + Vec3::Z * HOVER_ABOVE;
    assert!(at.distance(up) < 3.0, "hovers at {at}, not {up}");
    assert!(c.squad_word().hovering, "said it hovers");
    // He says it clear and sends it down: it flies down to the errand, not dropped from the height.
    c.autoplay.team.mates[0].squad.clearing = None;
    let down = Assignment::Errand {
        errand: errand.clone(),
    };
    c.autoplay.team.mates[0].squad.assigned = vec![(name, down)];
    run(&mut c, &mut now, 1);
    assert!(c.flies_freely(), "let fall from {:?}", c.my_position());
    // Down at the flight's run: no ground here to stand on
    // afterwards, so it is read where the descent ends.
    for _ in 0..10 * 20 {
        if c.autoplay.hover.is_none() {
            break;
        }
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
    }
    assert!(c.autoplay.hover.is_none(), "still coming down");
    let at = c.my_position().unwrap();
    // Down on the errand, beside him.
    assert!(
        at.distance(errand.at) < 6.0,
        "came down at {at}, not {}",
        errand.at
    );
    assert!(!c.squad_word().hovering);
}

#[test]
fn a_member_told_to_hover_mid_flight_on_a_route_flies_on_up_and_never_stops_flying() {
    // Live 2026-11-29: off the journey's flown-high leg the hover's walk was steered as a route, its
    // first leg on foot, so the route turned flying off 117 m up and the body went down to die.
    let mut c = testkit::character_of_level(testkit::no_data(), 5);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 134.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    // Flying the journey's leg: the route turned flying on.
    let rules = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(rules);
    assert!(c.set_noclip(true));
    c.steering.flying = true;
    let me = c.my_position().expect("in the world");
    let errand = pickup(Vec3::new(me.x + 30.0, me.y, 94.0));
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = errand.at;
    him.cell = HOLTBURG;
    him.squad.job = Some(working());
    him.squad.clearing = Some(errand.clone());
    let hover = Assignment::Hover {
        errand: errand.clone(),
    };
    him.squad.assigned = vec![(c.world.stats.name.clone(), hover)];
    c.autoplay.team = testkit::view_of(vec![him]);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for i in 0..60 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        assert!(
            c.noclip(),
            "flying turned off at frame {i}, {:?}",
            c.my_position()
        );
    }
    let at = c.my_position().unwrap();
    let up = errand.at + Vec3::Z * HOVER_ABOVE;
    assert!(at.distance(up) < 3.0, "hovers at {at}, not {up}");
}

#[test]
fn a_member_with_its_own_town_run_under_way_still_hovers_where_its_escort_sends_it() {
    // Live 2026-11-29: Squads D and E picked up their Tamian notes and set off to hand them in; under
    // his Hover the town run may not act, and following stood aside for it: both waited 30 minutes.
    let mut c = testkit::character_of_level(testkit::no_data(), 5);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let me = c.my_position().expect("on its feet");
    let errand = pickup(me + Vec3::new(30.0, 0.0, 0.0));
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = errand.at;
    him.cell = HOLTBURG;
    him.squad.job = Some(working());
    him.squad.clearing = Some(errand.clone());
    let hover = Assignment::Hover {
        errand: errand.clone(),
    };
    him.squad.assigned = vec![(c.world.stats.name.clone(), hover)];
    c.autoplay.team = testkit::view_of(vec![him]);
    let mut now = Instant::now();
    let far = glam::Vec2::new(me.x + 5000.0, me.y);
    let run = crate::autoplay::growth::tests::run_to(far, now);
    c.autoplay.growth.set_run(run);
    let dt = Duration::from_millis(50);
    for _ in 0..90 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
    }
    let at = c.my_position().unwrap();
    let up = errand.at + Vec3::Z * HOVER_ABOVE;
    assert!(at.distance(up) < 3.0, "at {at}, not hovering at {up}");
}

/// A Warlock of the Blood (sees a player 18 m off, scans for one) `metres` east of `c`.
fn warlock(c: &mut Client, guid: u32, metres: f32) -> u32 {
    testkit::standing_by(c, guid, "Warlock of the Blood", metres);
    c.world.objects.get_mut(&guid).unwrap().weenie_class_id = 20633;
    // Its kind hits him now: one after him holds the squad off only while it does.
    let hit = ("Warlock of the Blood".to_string(), Instant::now());
    c.autoplay.hit_by.mark(hit.0, hit.1);
    guid
}

/// Blargerton at work on [`working`] in the Holtburg field, Squad A hovering above its pickup at
/// `off` metres east of him; a level-120 escort that may fly.
fn escort_with_pickup(off: f32) -> (Client, JobPlace) {
    escort_with_pickup_in(testkit::no_data(), off)
}

/// [`escort_with_pickup`] over `data`; over game data, him and the pickup on its ground.
fn escort_with_pickup_in(data: std::rc::Rc<ac_scene::Assets>, off: f32) -> (Client, JobPlace) {
    let mut c = testkit::character_of_level(data, 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    let mut me = c.my_position().expect("on its feet");
    let mut at = me + Vec3::new(off, 0.0, 0.0);
    if c.assets.block_collision(HOLTBURG & 0xFFFF_0000).is_ok() {
        let cell;
        (me, cell) = crate::walk_trial::on_floor(&mut c, me);
        testkit::stand(&mut c, cell, me - ac_world::landblock_origin(cell));
        (at, _) = crate::walk_trial::on_floor(&mut c, at);
    }
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.autoplay.config.enabled = true;
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.role = Role::Escort;
    let errand = pickup(at);
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.job = Some(working());
    (c, errand)
}

#[test]
fn a_members_body_is_let_down_to_only_once_nothing_fights_us_about_it() {
    // The user (2026-11-28): not without Blargerton making sure it's safe. Its body is its errand,
    // cleared and let down to as any pickup.
    let (mut c, errand) = escort_with_pickup(5.0);
    let body = JobPlace {
        corpse: true,
        hide: false,
        ..errand.clone()
    };
    c.autoplay.team.mates[0].squad.errand = Some(body.clone());
    assert_eq!(c.job_errand(), Some(body), "led elsewhere");
    let w = warlock(&mut c, 0x8000_0002, 15.0);
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    assert!(
        c.errand_to_clear().is_some(),
        "a Warlock on him 10 m off it"
    );
    assert_eq!(c.member_let_down(), None, "let down while one is on him");
    c.world.objects.get_mut(&w).unwrap().pursuing = None;
    assert_eq!(
        c.member_let_down().as_deref(),
        Some("Squad A"),
        "idle, it is safe"
    );
}

#[test]
fn members_with_bodies_at_one_spot_go_down_to_them_together() {
    // The user (2026-12-24): in parallel where the bodies are close together. Live, three members
    // had bodies at two spots and went down one at a time, him flying between the spots for each.
    let (mut c, errand) = escort_with_pickup(0.0);
    let body = |off: Vec3| JobPlace {
        corpse: true,
        at: errand.at + off,
        ..errand.clone()
    };
    // A's on the ground at his feet; B's 10 m off, recorded 80 m up where it died hovering.
    c.autoplay.team.mates[0].squad.errand = Some(body(Vec3::ZERO));
    let mut b = c.autoplay.team.mates[0].clone();
    b.name = "Squad B".into();
    b.guid += 1;
    b.squad.errand = Some(body(Vec3::new(10.0, 0.0, 80.0)));
    // C's body lies at another spot, 100 m off: it waits its turn.
    let mut far = b.clone();
    far.name = "Squad C".into();
    far.guid += 1;
    far.squad.errand = Some(body(Vec3::new(100.0, 0.0, 0.0)));
    c.autoplay.team.mates.extend([b, far]);
    let down = |c: &Client| {
        let sent =
            |(n, a): (String, Assignment)| matches!(a, Assignment::Errand { .. }).then_some(n);
        c.assignments()
            .into_iter()
            .filter_map(sent)
            .collect::<Vec<_>>()
    };
    assert_eq!(down(&c), ["Squad A", "Squad B"]);
    let b_sent = c.assignments().remove(1).1;
    let own = c.autoplay.team.mates[1].squad.errand.clone().unwrap();
    assert_eq!(b_sent, Assignment::Errand { errand: own }, "its own body");
    // Not clear, none goes down.
    let w = warlock(&mut c, 0x8000_0002, 15.0);
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    assert!(down(&c).is_empty(), "{:?}", down(&c));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_off_the_errand_he_clears_flies_back_to_it_and_lands() {
    // Off the note's roof he fought from below and walked the hill round; the user: fly back.
    // On real ground: his flight ends over a floor (`settle_on_spot`).
    let (mut c, errand) = escort_with_pickup_in(testkit::game_data(), 60.0);
    let warlock = warlock(&mut c, 0x8000_0002, 0.0);
    let beside = errand.at + Vec3::new(0.0, 15.0, 0.0) - ac_world::landblock_origin(HOLTBURG);
    c.world.objects.get_mut(&warlock).unwrap().position =
        Some(ac_world::object::Position::new_flat(HOLTBURG, beside));
    c.world.objects.get_mut(&warlock).unwrap().pursuing = c.world.player_guid;
    // His spells reach it from there (Shock Arc VII reached 70 m at the note).
    c.autoplay.config.fight.radius = 100.0;
    let mut now = Instant::now();
    c.a_fight_in_sight(now);
    assert!(c.escort_due(now), "left to the fight from 60 m off");
    let dt = Duration::from_millis(50);
    let mut flew = false;
    for _ in 0..60 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        flew |= c.noclip();
        let me = c.my_position().unwrap();
        if !c.noclip() && reached(me, errand.at, crate::travel::ARRIVE) {
            break;
        }
    }
    let me = c.my_position().unwrap();
    assert!(flew, "walked back");
    assert!(
        reached(me, errand.at, crate::travel::ARRIVE),
        "at {me}, not {}",
        errand.at
    );
    assert!(!c.noclip(), "still flying on the errand");
}

#[test]
fn a_dangerous_errand_is_judged_from_the_gathering_and_a_squad_hovering_over_it_is_gathered() {
    // At the Tamian note the squad stood 20 s by the Blood while he gathered it; the user: the
    // group says the errand is dangerous from the gathering on, and the squad goes up then.
    let (mut c, errand) = escort_with_pickup(5.0);
    c.autoplay.team.leader = true;
    let me = c.my_position().unwrap();
    c.autoplay.job.as_mut().unwrap().stage = JobStage::Gather {
        cell: HOLTBURG,
        at: me,
    };
    let warlock = warlock(&mut c, 0x8000_0002, 0.0);
    let beside = errand.at + Vec3::new(15.0, 0.0, 0.0) - ac_world::landblock_origin(HOLTBURG);
    c.world.objects.get_mut(&warlock).unwrap().position =
        Some(ac_world::object::Position::new_flat(HOLTBURG, beside));
    c.world.objects.get_mut(&warlock).unwrap().pursuing = c.world.player_guid;
    assert_eq!(
        c.squad_word().clearing,
        Some(errand),
        "said while gathering"
    );
    c.autoplay_escort_job(Instant::now());
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert_eq!(
        *stage,
        JobStage::Work,
        "Squad A hovers over the errand: gathered"
    );
}

#[test]
fn a_member_at_the_gathering_waits_there_for_its_escort_and_never_goes_after_him() {
    // Live 2026-11-27: the squad stood at the gathering while he came to it through a dungeon's
    // portal; within 100 m of it they flew after him and went for his portal, back and forth.
    let mut c = testkit::character_of_level(testkit::no_data(), 5);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let me = c.my_position().expect("on its feet");
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = me + Vec3::new(60.0, 0.0, 0.0);
    him.cell = HOLTBURG;
    him.on_its_way = true;
    let mut job = working();
    job.stage = JobStage::Gather {
        cell: HOLTBURG,
        at: me + Vec3::new(3.0, 0.0, 0.0),
    };
    him.squad.job = Some(job);
    let stage = &him.squad.job.as_ref().expect("a job").stage;
    him.squad.assigned = vec![(c.world.stats.name.clone(), Assignment::of_stage(stage))];
    c.autoplay.team = testkit::view_of(vec![him]);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..3 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
    }
    let at = c.my_position().unwrap();
    assert!(!c.flies_freely(), "flew off after him to {at}");
    assert!(at.distance(me) < 4.0, "went from {me} to {at}");
    assert!(
        c.autoplay.status.contains("waiting at the gathering"),
        "{}",
        c.autoplay.status
    );
}

#[test]
fn a_squad_flies_out_of_reach_after_its_escort_overland_and_stays_over_him_once_he_stands() {
    // Live, hovering above the Tamian note the squad came down once he walked off out of sight of
    // it, and walked after him through Champions of the Blood: four died.
    let mut c = testkit::character_of_level(testkit::no_data(), 5);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let me = c.my_position().expect("on its feet");
    let errand = pickup(me);
    let up = errand.at + Vec3::Z * HOVER_ABOVE;
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0 + HOVER_ABOVE));
    c.autoplay.hover = Some(errand.clone());
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = me + Vec3::new(60.0, 0.0, 0.0);
    him.cell = HOLTBURG;
    him.on_its_way = true;
    him.squad.job = Some(working());
    let stage = &him.squad.job.as_ref().expect("a job").stage;
    him.squad.assigned = vec![(c.world.stats.name.clone(), Assignment::of_stage(stage))];
    c.autoplay.team = testkit::view_of(vec![him]);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    let run = |c: &mut Client, now: &mut Instant, secs: u32| {
        for _ in 0..secs * 20 {
            *now += dt;
            c.tick_autoplay(*now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), *now);
        }
    };
    assert!(
        c.my_position().unwrap().distance(up) < 1.0,
        "starts above it"
    );
    run(&mut c, &mut now, 5);
    let at = c.my_position().unwrap();
    assert!(
        c.autoplay.hover.is_none(),
        "still hovering over the errand he left"
    );
    assert!(c.flies_freely(), "came down at {at}");
    assert!(at.z > up.z - 5.0, "down to {at}, under his road");
    assert!(at.x > me.x + 5.0, "not after him: {at}");
    // He stands: never down beside him, only to its own errand once he sends it (the user,
    // 2026-12-02): over him, out of reach.
    c.autoplay.team.mates[0].on_its_way = false;
    run(&mut c, &mut now, 60);
    let at = c.my_position().unwrap();
    let his = c.autoplay.team.mates[0].world;
    assert!(c.flies_freely(), "came down at {at}");
    assert!(
        at.z > his.z + HOVER_ABOVE - 5.0,
        "down to {at}, him at {his}"
    );
    let flat = at.truncate().distance(his.truncate());
    assert!(flat < 10.0, "not over him: {at}, him at {his}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_goes_to_an_errand_by_the_planners_route_flown_high_and_lands_on_it() {
    // The user (2026-11-24): he flies too; he walked the road to the Tamian note through what
    // stood on it. And (2026-11-25): always the planner's route, flown above the ground.
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let (me, cell) = {
        let at = Vec3::new(84.0, 84.0, 500.0) + ac_world::landblock_origin(HOLTBURG);
        testkit::stand(&mut c, HOLTBURG, at - ac_world::landblock_origin(HOLTBURG));
        crate::walk_trial::on_floor(&mut c, at)
    };
    testkit::stand(&mut c, cell, me - ac_world::landblock_origin(cell));
    c.world.player_guid = Some(0x5000_0001);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let (at, cell) = crate::walk_trial::on_floor(&mut c, me + Vec3::new(400.0, 0.0, 500.0));
    let errand = JobPlace { cell, ..pickup(at) };
    let mut a = testkit::mate_played_here(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let (mut journey, mut high) = (false, f32::MIN);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..40 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        journey |= c.travel_trip().is_some();
        let p = c.my_position().unwrap();
        let ground = c.travel_terrain().unwrap().0.height_at(p.truncate());
        high = high.max(p.z - ground);
    }
    let p = c.my_position().unwrap();
    assert!(journey, "no journey planned: {}", c.autoplay.status);
    assert!(high > 70.0, "flew {high:.0} m over the ground");
    let off = p.truncate().distance(errand.at.truncate());
    assert!(
        off < 5.0,
        "at {p}, {off:.0} m off {}: {}",
        errand.at,
        c.autoplay.status
    );
    assert!(!c.noclip(), "still flying at {p}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_walk_back_to_the_area_with_no_job_is_flown_high_and_lands_at_its_end() {
    // Parked, hunting alone, he walked 2.8 km of Tusker Island to the Lacuna through every pack
    // on it (2026-12-17): the walk back to the area is flown high, not a job's journeys only.
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let (me, cell) = {
        let at = Vec3::new(84.0, 84.0, 500.0) + ac_world::landblock_origin(HOLTBURG);
        testkit::stand(&mut c, HOLTBURG, at - ac_world::landblock_origin(HOLTBURG));
        crate::walk_trial::on_floor(&mut c, at)
    };
    testkit::stand(&mut c, cell, me - ac_world::landblock_origin(cell));
    c.world.player_guid = Some(0x5000_0001);
    let (at, cell) = crate::walk_trial::on_floor(&mut c, me + Vec3::new(400.0, 0.0, 500.0));
    c.autoplay.running = Some("keep to the area");
    assert!(c.journey_to(ac_world::Place { at, cell }, 3.0));
    c.autoplay.running = None;
    let mut high = f32::MIN;
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..40 * 20 {
        now += dt;
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        let p = c.my_position().unwrap();
        let ground = c.travel_terrain().unwrap().0.height_at(p.truncate());
        high = high.max(p.z - ground);
    }
    let p = c.my_position().unwrap();
    assert!(high > 70.0, "flew {high:.0} m over the ground");
    let off = p.truncate().distance(at.truncate());
    assert!(off < 5.0, "at {p}, {off:.0} m off {at}");
    assert!(!c.noclip(), "still flying at {p}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_walks_a_job_leg_under_twenty_metres_never_flown_high() {
    // A 3 m walk back to the gathering took him up to 190 m and down; the user (2026-11-28):
    // a leg under 20 m is walked, longer ones flown high.
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let (me, cell) = {
        let at = Vec3::new(84.0, 84.0, 500.0) + ac_world::landblock_origin(HOLTBURG);
        testkit::stand(&mut c, HOLTBURG, at - ac_world::landblock_origin(HOLTBURG));
        crate::walk_trial::on_floor(&mut c, at)
    };
    testkit::stand(&mut c, cell, me - ac_world::landblock_origin(cell));
    c.world.player_guid = Some(0x5000_0001);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let (at, cell) = crate::walk_trial::on_floor(&mut c, me + Vec3::new(12.0, 0.0, 50.0));
    let errand = JobPlace { cell, ..pickup(at) };
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let mut high = f32::MIN;
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..20 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        let p = c.my_position().unwrap();
        let ground = c.travel_terrain().unwrap().0.height_at(p.truncate());
        high = high.max(p.z - ground);
    }
    let p = c.my_position().unwrap();
    assert!(
        high < 10.0,
        "flew {high:.0} m over the ground for a 12 m leg"
    );
    let off = p.truncate().distance(errand.at.truncate());
    assert!(
        off < 3.0,
        "at {p}, {off:.0} m off {}: {}",
        errand.at,
        c.autoplay.status
    );
}

#[test]
fn a_clear_errand_takes_its_squad_down_one_at_a_time_and_clear_is_nothing_fighting_us() {
    // At the Tamian note the squad hovered while he stood on it; the user: they fly in to pick it
    // up one at a time, and (2026-11-29) clear is nothing on him or a member, idle ones aside.
    let (mut c, errand) = escort_with_pickup(5.0);
    let mut b = c.autoplay.team.mates[0].clone();
    b.guid = 0x5000_0003;
    b.name = "Squad B".into();
    c.autoplay.team.mates.push(b);
    assert_eq!(c.errand_to_clear(), None, "nothing about it");
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"));
    // A has it: B next.
    let hand_in = JobPlace {
        hand_in: true,
        ..pickup(errand.at + Vec3::new(500.0, 0.0, 0.0))
    };
    c.autoplay.team.mates[0].squad.errand = Some(hand_in);
    assert_eq!(c.member_let_down().as_deref(), Some("Squad B"));
    // A Warlock idle on the ridge above the way down: still clear; on Squad A above, nobody comes.
    let w = warlock(&mut c, 0x8000_0002, 0.0);
    let ridge = errand.at + Vec3::new(15.0, 0.0, 30.0) - ac_world::landblock_origin(HOLTBURG);
    c.world.objects.get_mut(&w).unwrap().position =
        Some(ac_world::object::Position::new_flat(HOLTBURG, ridge));
    assert_eq!(c.member_let_down().as_deref(), Some("Squad B"), "idle");
    c.world.objects.get_mut(&w).unwrap().pursuing = Some(0x5000_0002);
    assert!(c.errand_to_clear().is_some(), "one on Squad A");
    assert_eq!(c.member_let_down(), None);
}

/// ACE's UpdateMotion for creature `guid` in combat stance (0x3C): `kind` 7 a move to a position,
/// 8 a turn to the object `rest` starts with.
fn monster_motion(guid: u32, kind: u8, rest: &[u8]) -> Vec<u8> {
    let mut w = ac_net::wire::Writer::new();
    w.u32(ac_net::messages::opcode::MOVEMENT_EVENT)
        .u32(guid)
        .u16(1)
        .u16(2)
        .u16(3)
        .u8(0);
    w.align4().u8(kind).u8(0).u16(0x3C).bytes(rest);
    w.finish()
}

#[test]
fn a_member_is_let_down_to_its_body_hung_high_in_the_air_by_an_escort_flying_at_it() {
    // Squad D, live: dead hovering 80 m up, its body's errand has no floor to land on; he flew to
    // it and, never landed, let no one down: the whole squad hovered over him for good.
    let (mut c, errand) = escort_with_pickup(0.0);
    assert!(c.set_noclip(true), "flying");
    assert_eq!(
        c.member_let_down(),
        None,
        "flying over a floor he can land on"
    );
    let spot = c.errand_stood_on(errand.at);
    assert_eq!(spot, errand.at, "no floor under it");
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"));
}

#[test]
fn a_monster_the_server_sent_home_no_longer_holds_the_squad_off_the_errand() {
    // Live 2026-12-01 at the Tamian note: 17 min "clearing" it, quiet spells and all, the squad
    // hovering; a Warlock that once faced him counted as on him for as long as it lived.
    let (mut c, errand) = escort_with_pickup(5.0);
    let w = warlock(&mut c, 0x8000_0002, 25.0);
    let me = c.world.player_guid.expect("in the world");
    let mut turn = ac_net::wire::Writer::new();
    turn.u32(me).f32(0.0).u32(0).f32(1.0).f32(90.0);
    c.world.apply(&monster_motion(w, 8, &turn.finish()));
    assert!(c.errand_to_clear().is_some(), "it turned to cast at him");
    assert_eq!(c.member_let_down(), None);
    // ACE gives up on him and walks it home (MoveToHome, Monster_Navigation.cs:467).
    let home = errand.at + Vec3::new(40.0, 0.0, 0.0) - ac_world::landblock_origin(HOLTBURG);
    let mut walk = ac_net::wire::Writer::new();
    walk.u32(HOLTBURG).f32(home.x).f32(home.y).f32(home.z);
    walk.u32(0)
        .f32(0.6)
        .f32(0.0)
        .f32(f32::MAX)
        .f32(1.0)
        .f32(15.0)
        .f32(0.0)
        .f32(1.0);
    c.world.apply(&monster_motion(w, 7, &walk.finish()));
    assert_eq!(c.errand_to_clear(), None, "gone home, after no one");
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"));
}

#[test]
fn what_he_cannot_hit_back_from_the_note_leaves_it_safe_enough_for_one_to_run_in() {
    // Live 2026-12-01: Bloods shot him from where he had no shot from the note, respawning faster
    // than he cleared them; the user: safe enough once nothing he can hit back from there is on him.
    let (mut c, _) = escort_with_pickup(5.0);
    let w = warlock(&mut c, 0x8000_0002, 17.0);
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    let now = c.frame_at;
    c.autoplay
        .attacked_by("Warlock of the Blood", Instant::now());
    assert!(c.errand_to_clear().is_some(), "on him, his to fight");
    assert_eq!(c.member_let_down(), None);
    c.give_up_target(w, "no shot from the errand", now);
    assert_eq!(c.errand_to_clear(), None, "left alone: safe enough");
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"));
    // Come down onto him and swinging, he can hit it back: it holds the squad off again.
    let me = c.my_position().unwrap() - ac_world::landblock_origin(HOLTBURG);
    c.world.objects.get_mut(&w).unwrap().position = Some(ac_world::object::Position::new_flat(
        HOLTBURG,
        me + Vec3::new(1.0, 0.0, 0.0),
    ));
    assert!(c.errand_to_clear().is_some(), "in reach and attacking");
    assert_eq!(c.member_let_down(), None);
}

#[test]
fn a_member_sent_down_runs_in_for_it_whatever_turns_on_it_and_is_called_up_once_it_has_it() {
    // The user, 2026-12-01: safe enough, run in one at a time, then evacuate after getting it.
    let (mut c, errand) = escort_with_pickup(5.0);
    c.autoplay.team.leader = true;
    let now = c.frame_at;
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.running_in.as_deref(),
        Some("Squad A"),
        "sent down, clear"
    );
    let w = warlock(&mut c, 0x8000_0002, 17.0);
    c.world.objects.get_mut(&w).unwrap().pursuing = Some(0x5000_0002);
    assert!(
        c.errand_to_clear().is_some(),
        "one turned on Squad A on its way down"
    );
    c.autoplay_escort_job(now);
    assert_eq!(
        c.member_let_down().as_deref(),
        Some("Squad A"),
        "kept running in"
    );
    // It has the note: its errand is the hand-in now; up out of reach with the rest.
    c.autoplay.team.mates[0].squad.errand = Some(JobPlace {
        hand_in: true,
        ..pickup(errand.at + Vec3::new(500.0, 0.0, 0.0))
    });
    c.autoplay_escort_job(now);
    assert_eq!(c.autoplay.running_in, None);
    let up = (c.assignments().into_iter()).find(|(n, _)| n == "Squad A");
    assert!(matches!(up, Some((_, Assignment::Hover { .. }))), "{up:?}");
}

#[test]
fn every_member_goes_to_the_gathering_spot_at_its_height_flying_or_not() {
    // Live 2026-11-27: a spot 110 m up; the seven on foot stopped below it, the two flying went
    // up to it, and the escort counted those two 110 m away for ever.
    for (stands_at, spot_above) in [(94.0, 110.0), (94.0 + 110.0, -110.0)] {
        let mut c = testkit::character_of_level(testkit::no_data(), 5);
        testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, stands_at));
        c.movement_rules = crate::player::MovementRules::Unrestricted;
        c.autoplay.config.enabled = true;
        let team = &mut c.autoplay.config.team;
        team.enabled = true;
        team.follow = true;
        team.lead = false;
        let me = c.my_position().expect("in the world");
        let spot = me + Vec3::new(1.0, 0.0, spot_above);
        let mut him = testkit::mate(0x5000_0001, "Escort");
        him.leader = true;
        him.leads = true;
        him.health = 1.0;
        him.role = Role::Escort;
        him.world = me + Vec3::new(60.0, 0.0, 0.0);
        him.cell = HOLTBURG;
        him.on_its_way = true;
        let mut job = working();
        job.stage = JobStage::Gather {
            cell: HOLTBURG,
            at: spot,
        };
        him.squad.job = Some(job);
        let stage = &him.squad.job.as_ref().expect("a job").stage;
        him.squad.assigned = vec![(c.world.stats.name.clone(), Assignment::of_stage(stage))];
        c.autoplay.team = testkit::view_of(vec![him]);
        let mut now = Instant::now();
        let dt = Duration::from_millis(50);
        for _ in 0..30 * 20 {
            now += dt;
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        }
        let at = c.my_position().unwrap();
        assert!(
            reached(at, spot, crate::travel::ARRIVE),
            "from {me} to {at}, not the spot {spot}"
        );
        assert!(
            c.autoplay.status.contains("waiting at the gathering"),
            "{}",
            c.autoplay.status
        );
    }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_flown_down_onto_the_tamian_notes_tower_stays_on_its_top() {
    // Live: flown down onto the tower top by the note, he walked off its edge to the ground 110 m
    // below, flew back up and down again, over and over.
    const TOWER: u32 = 0xA953_001D;
    let note = Vec3::new(32531.7, 16043.11, 148.62);
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let high = note + Vec3::new(0.0, -40.0, 60.0);
    testkit::stand(&mut c, TOWER, high - ac_world::landblock_origin(TOWER));
    let (note, cell) = crate::walk_trial::on_floor(&mut c, note);
    testkit::stand(&mut c, TOWER, high - ac_world::landblock_origin(TOWER));
    c.world.player_guid = Some(0x5000_0001);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "flying");
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let errand = JobPlace {
        cell,
        ..pickup(note)
    };
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.cell = cell;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    // A Warlock of the Blood where one stood live, on the rise 17 m east, on him: he clears it.
    let w = warlock(&mut c, 0x8000_0002, 0.0);
    let rise = Vec3::new(32548.3, 16037.6, 152.5) - ac_world::landblock_origin(TOWER);
    c.world.objects.get_mut(&w).unwrap().position =
        Some(ac_world::object::Position::new_flat(TOWER, rise));
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    c.autoplay.config.fight.radius = 5.0;
    let (mut on_top, mut low) = (false, f32::MAX);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..40 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        let p = c.my_position().unwrap();
        on_top |= !c.noclip() && reached(p, errand.at, crate::travel::ARRIVE);
        if on_top {
            low = low.min(p.z);
        }
    }
    let p = c.my_position().unwrap();
    assert!(
        on_top,
        "never came down onto it: at {p}, {}",
        c.autoplay.status
    );
    assert!(
        low > note.z - 6.0,
        "fell to {low:.0} off the top at {:.0}: at {p}, {}",
        note.z,
        c.autoplay.status
    );
    assert!(
        reached(p, errand.at, crate::travel::ARRIVE),
        "at {p}, off {}",
        errand.at
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_inside_the_tower_under_the_note_gets_back_onto_it() {
    // Live: walked off the top through its gap after a corpse, he stood inside under the note and
    // flew straight up into the floor above it, dropped back and flew up again for 95 minutes.
    const TOWER: u32 = 0xA953_001D;
    let note = Vec3::new(32531.7, 16043.11, 148.62);
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let high = note + Vec3::new(0.0, -40.0, 60.0);
    testkit::stand(&mut c, TOWER, high - ac_world::landblock_origin(TOWER));
    let (note, cell) = crate::walk_trial::on_floor(&mut c, note);
    let inside = Vec3::new(32531.69, 16043.11, 119.5);
    testkit::stand(&mut c, TOWER, inside - ac_world::landblock_origin(TOWER));
    let (inside, under) = crate::walk_trial::on_floor(&mut c, inside);
    testkit::stand(&mut c, under, inside - ac_world::landblock_origin(under));
    assert!(
        note.z - inside.z > 20.0,
        "not under the note: {inside} in {under:08X}"
    );
    c.world.player_guid = Some(0x5000_0001);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let errand = JobPlace {
        cell,
        ..pickup(note)
    };
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.cell = cell;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let w = warlock(&mut c, 0x8000_0002, 0.0);
    let rise = Vec3::new(32548.3, 16037.6, 152.5) - ac_world::landblock_origin(TOWER);
    c.world.objects.get_mut(&w).unwrap().position =
        Some(ac_world::object::Position::new_flat(TOWER, rise));
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    c.autoplay.config.fight.radius = 5.0;
    let mut on_top = false;
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..60 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        let p = c.my_position().unwrap();
        on_top |= !c.noclip() && reached(p, errand.at, crate::travel::ARRIVE);
        if on_top {
            break;
        }
    }
    let p = c.my_position().unwrap();
    assert!(
        on_top,
        "never got back onto it: at {p}, {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_fights_walk_in_the_slot_is_steered_while_the_held_journey_is_aloft() {
    // Live: gathered at the foot of the Tamian tower, a Warlock on it shooting him, he stood for
    // minutes saying "getting Warlock of the Blood in sight", never moving: his flown journey to
    // the gathering was held for the fight, and its hover held the fight's own walk too.
    const FOOT: u32 = 0xA953_001E;
    const TOP: u32 = 0xA953_001D;
    // A war mage, as he is: a wand, a bolt and its components.
    let (mut c, _) = testkit::a_caster_knowing(Instant::now(), &["Flame Bolt I"]);
    c.world.stats.level = 120;
    let spot = Vec3::new(32531.299, 16057.385, 117.42303);
    testkit::stand(&mut c, FOOT, spot - ac_world::landblock_origin(FOOT));
    let (spot, cell) = crate::walk_trial::on_floor(&mut c, spot);
    testkit::stand(&mut c, cell, spot - ac_world::landblock_origin(cell));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    // Squad A is still on its way: the job stays gathering, him at its spot.
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = spot + Vec3::new(600.0, 0.0, 0.0);
    a.cell = cell;
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Gather { cell, at: spot },
    });
    let up = warlock(&mut c, 0x8000_0002, 0.0);
    let top = Vec3::new(32529.775, 16048.347, 137.79) - ac_world::landblock_origin(TOP);
    c.world.objects.get_mut(&up).unwrap().position =
        Some(ac_world::object::Position::new_flat(TOP, top));
    c.world.objects.get_mut(&up).unwrap().pursuing = c.world.player_guid;
    let (mut still, mut longest) = (0u32, 0u32);
    let mut was = c.my_position().unwrap();
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..20 * 20 {
        now += dt;
        // It hits him all the while (`hit_lately_by` reads the wall clock).
        c.autoplay
            .attacked_by("Warlock of the Blood", Instant::now());
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        let p = c.my_position().unwrap();
        // Another row's walk in the slot, the journey held: it is steered, never stood in.
        let others = (c.going.as_ref()).is_some_and(|g| !g.journey) && c.is_journey_held();
        still = if others && p.distance(was) < 0.01 {
            still + 1
        } else {
            0
        };
        longest = longest.max(still);
        was = p;
    }
    assert!(
        longest < 40,
        "stood {:.1} s with the fight's walk in the slot: {}",
        longest as f32 * dt.as_secs_f32(),
        c.autoplay.status
    );
}

#[test]
fn an_escort_clearing_his_errand_loots_only_bodies_within_five_metres_of_it() {
    // The design's Work row (docs/squad-design.md 12.2): loot, bodies within 5 m. A Warlock body
    // 24 m off walked him through the Tamian tower's roof gap (2026-11-30).
    let (mut c, errand) = escort_with_pickup(0.0);
    let now = Instant::now();
    let room = c.room_for_loot();
    let me = c.my_position().expect("on its feet");
    let lay = |c: &mut Client, guid: u32, off: Vec3| {
        let at = errand.at + off;
        let mut body = testkit::corpse(guid, "Corpse of Warlock of the Blood");
        body.position = testkit::placed(HOLTBURG, at);
        c.world.objects.insert(guid, body);
        c.autoplay.kill_spots.push((at, now));
        c.world.objects[&guid].clone()
    };
    let near = lay(&mut c, 0x8000_0101, Vec3::new(3.0, 0.0, 0.0));
    let far = lay(&mut c, 0x8000_0102, Vec3::new(0.0, 24.0, 0.0));
    assert!(
        c.corpse_for_us(&near, me, now, room),
        "the body on the errand"
    );
    assert!(
        !c.corpse_for_us(&far, me, now, room),
        "a body 24 m off the errand"
    );
}

#[test]
fn an_escort_waiting_for_one_behind_never_tells_it_he_is_fighting() {
    // A target still held while he stood for a straggler told the squad "fighting", and it held
    // where it was: each waited on the other for ever (the decider's catalogue, 2026-11-30).
    let (mut c, _) = escort_with_pickup(0.0);
    c.autoplay.team.leader = true;
    let me = c.my_position().expect("on its feet");
    let a = &mut c.autoplay.team.mates[0];
    a.squad.hovering = false;
    a.world = me + Vec3::new(150.0, 0.0, 0.0);
    // A hunt errand: the squad follows him to it, none sent to hover (`assignments`).
    let errand = a.squad.errand.as_mut().expect("an errand");
    errand.hunt = vec![20633];
    let it = warlock(&mut c, 0x8000_0007, 30.0);
    c.attack_target = Some(it);
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(
        !c.squad_behind(now).is_empty(),
        "Squad A is not behind: {:?} {:?} {:?}",
        c.autoplay.job,
        c.autoplay.team.mates[0].squad,
        c.assignments()
    );
    assert!(
        !c.squad_word().fighting,
        "fighting while he stands for the squad: {}",
        c.autoplay.status
    );
}

#[test]
fn what_an_escort_may_fight_is_decided_by_his_place_on_the_job() {
    use crate::autoplay::decide::FightScope;
    // At his pickup: what is on him or a member there, held to the errand.
    let (c, errand) = escort_with_pickup(0.0);
    let limits = c.limits();
    assert_eq!(limits.errand, Some(errand.at));
    assert!(matches!(
        limits.fight,
        FightScope::Errand { pickup: true, .. }
    ));
    // On the road to it, a landblock off: nothing (rule 1).
    let (mut c, _) = escort_with_pickup(400.0);
    let errand = c.autoplay.team.mates[0]
        .squad
        .errand
        .as_mut()
        .expect("an errand");
    errand.cell = 0xABB4_0019;
    assert_eq!(c.limits().fight, FightScope::Nothing);
}

/// Blargerton restocked at Master Celdiseth's counter, his job at Gather by the squad's stone
/// 4.5 km off, played `secs` at 200 ms frames (ten sessions, as live) with his body held where it
/// stands for the first `pinned` seconds; how far he got.
fn escort_from_the_master_mage(secs: u32, pinned: f32) -> (f32, String) {
    const COUNTER: u32 = 0x9AEB_0102;
    let stone = Vec3::new(28706.2, 41187.0, 100.0);
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let inside = Vec3::new(29652.8, 45251.4, 19.2);
    testkit::stand(
        &mut c,
        COUNTER,
        inside - ac_world::landblock_origin(COUNTER),
    );
    let (inside, cell) = crate::walk_trial::on_floor(&mut c, inside);
    testkit::stand(&mut c, cell, inside - ac_world::landblock_origin(cell));
    c.world.player_guid = Some(0x5000_0001);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = stone;
    a.cell = 0x95D6_0000;
    a.squad.sworn = true;
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Gather {
            cell: 0x95D6_0000,
            at: stone,
        },
    });
    let mut now = Instant::now();
    let dt = Duration::from_millis(200);
    let mut furthest = 0.0f32;
    let mut held: Option<(u32, Vec3)> = None;
    for tick in 0..secs * 5 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        if (tick as f32) * 0.2 < pinned {
            // Held where it stood (out of the door), as live: the flight never rose.
            let (cell, at) = *held.get_or_insert_with(|| {
                let pl = c.player.as_ref().unwrap();
                (pl.cell, pl.world_position())
            });
            testkit::stand(&mut c, cell, at - ac_world::landblock_origin(cell));
        }
        let p = c.my_position().unwrap();
        furthest = furthest.max(p.truncate().distance(inside.truncate()));
    }
    (furthest, c.autoplay.status.clone())
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_at_the_master_mages_counter_sets_off_for_his_gathering() {
    // Live (2026-12-01): restocked at Master Celdiseth's, the job moved to Gather at the squad's
    // stone 4.5 km off.
    let (furthest, status) = escort_from_the_master_mage(60, 0.0);
    assert!(furthest > 100.0, "never got going: {furthest} m, {status}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_stalled_flight_is_planned_again_from_here_never_refused() {
    // Live: his flight out stalled, the journey was refused and the refusal kept while he stood,
    // so he stood "waiting" on "no way" for good. The planner plans it again from where he stands.
    let (furthest, status) = escort_from_the_master_mage(60, 4.0);
    assert!(
        furthest > 100.0,
        "stood after a stalled flight: {furthest} m, {status}"
    );
}

/// A member hovering 80 m over the errand Squad A had, its escort played here walking from beside
/// it with `his` leg next (flown or not), `off` metres east.
fn member_aloft_with_escort_here(kind: ac_scene::nav::EdgeKind, off: f32) -> (Client, Vec3) {
    let mut c = testkit::character_of_level(testkit::no_data(), 5);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0 + HOVER_ABOVE));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let rules = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(rules);
    assert!(c.set_noclip(true));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let me = c.my_position().expect("aloft");
    let ground = me - Vec3::Z * HOVER_ABOVE;
    let mut him = testkit::mate(0x5000_0001, "Escort");
    (him.leader, him.leads, him.health) = (true, true, 1.0);
    him.role = Role::Escort;
    him.cell = HOLTBURG;
    him.on_its_way = true;
    him.squad.job = Some(working());
    let stage = &him.squad.job.as_ref().expect("a job").stage;
    him.squad.assigned = vec![(c.world.stats.name.clone(), Assignment::of_stage(stage))];
    let point = |at: Vec3| ac_nav::routing::Waypoint {
        place: ac_world::Place { at, cell: HOLTBURG },
        kind,
        floor: None,
    };
    let start = ground + Vec3::new(off, 0.0, 0.0);
    him.world = match kind {
        ac_scene::nav::EdgeKind::Fly => start + Vec3::Z * HOVER_ABOVE,
        _ => start,
    };
    let far = him.world + Vec3::new(300.0, 0.0, 0.0);
    him.live = Some(crate::autoplay::Live {
        course: Some(crate::autoplay::team::view::LiveCourse {
            planned: Instant::now(),
            start,
            waypoints: vec![point(him.world), point(far)],
            next: 1,
        }),
        ..Default::default()
    });
    c.autoplay.team = testkit::view_of(vec![him]);
    (c, ground)
}

#[test]
fn a_member_aloft_flies_on_along_its_escorts_flown_route_never_dropped() {
    // The user (2026-12-01): once gathered, one travel plan for all of them. Hovering over the
    // errand it joins his route in the air where his leg is flown: never turned to the ground.
    let (mut c, _) = member_aloft_with_escort_here(ac_scene::nav::EdgeKind::Fly, 2.0);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for i in 0..20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        assert!(c.noclip(), "dropped at frame {i}: {}", c.autoplay.status);
    }
    assert!(c.steering.flying, "flying free, not his route's flight");
    assert!(c.steering.led, "not on his route: {}", c.autoplay.status);
}

#[test]
fn a_member_aloft_stays_out_of_reach_over_its_escort_standing_and_never_falls() {
    // Local ACE: waiting on the tower top for a straggler he had the squad come down beside him,
    // Champions of the Blood about; Squad H died. Down only to its own errand (the user, 2026-12-02).
    let (mut c, ground) = member_aloft_with_escort_here(ac_scene::nav::EdgeKind::Walk, 6.0);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for i in 0..20 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        assert!(c.noclip(), "dropped at frame {i}: {}", c.autoplay.status);
    }
    let at = c.my_position().unwrap();
    assert!(
        at.z > ground.z + HOVER_ABOVE - 5.0,
        "down to {at}: {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_member_let_down_short_of_protections_holds_within_his_reach_till_he_has_them_up() {
    // Live 2026-12-01 at the Tamian note: Squads A and B dropped from 80 m unprotected, out of his
    // reach (75 m at most), and a Warlock killed each before his casts landed; the user: keep them
    // buffed or they die at once.
    let now = Instant::now();
    let (mut c, known) = testkit::a_caster_knowing(now, &["Armor Other I"]);
    for v in c.world.stats.vitals.iter_mut() {
        v.base = 200;
        v.current = 200;
    }
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.role = Role::Escort;
    let errand = pickup(c.my_position().unwrap());
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    let seen = testkit::creature(0x5000_0002, "Squad A");
    c.world.objects.insert(seen.guid, seen);
    c.autoplay.job = Some(working());
    let assigned = |c: &Client| (c.assignments().into_iter()).find(|(n, _)| n == "Squad A");
    let Some((_, Assignment::Protect { above, .. })) = assigned(&c) else {
        panic!("dropped unprotected: {:?}", assigned(&c));
    };
    let reach = c.attack_range(crate::dodge::How::Spell(known[0]));
    assert!(
        above < HOVER_ABOVE && above + ON_ERRAND < reach,
        "{above} m, reach {reach} m"
    );
    assert!(!c.autoplay_buff_squad(now), "out of his reach at the hover");
    c.autoplay.team.mates[0].world = errand.at + Vec3::Z * above;
    assert!(c.autoplay_buff_squad(now), "{}", c.autoplay.status);
    assert!(c.autoplay.status.contains("protecting Squad A"));
    // Its own word says it has it: sent on down.
    let table = c.assets.spell_table().unwrap();
    let category = table.get(known[0]).unwrap().category;
    c.autoplay.team.mates[0].squad.buffs = vec![(category, 1800.0)];
    assert!(
        matches!(assigned(&c), Some((_, Assignment::Errand { .. }))),
        "{:?}",
        assigned(&c)
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_flown_onto_a_hand_in_on_open_ground_comes_down_and_lets_one_down() {
    // Live: flown onto the hand-in for Tamian's fourth note (open ground at 0xC88C0013), he stood
    // 2 m off it still flying, so let no member down; the squad hovered over him for good.
    const FIELD: u32 = 0xC88C_0013;
    let spot = Vec3::new(38461.65, 26946.56, 22.0);
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let live = Vec3::new(38463.547, 26947.541, 22.0);
    testkit::stand(&mut c, FIELD, live - ac_world::landblock_origin(FIELD));
    c.world.player_guid = Some(0x5000_0001);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "flying");
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let errand = JobPlace {
        cell: FIELD,
        hand_in: true,
        ..pickup(spot)
    };
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.cell = FIELD;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..20 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let p = c.my_position().unwrap();
    assert!(!c.noclip(), "still flying at {p}: {}", c.autoplay.status);
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"), "at {p}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_at_a_body_left_aloft_over_the_tower_comes_down_under_it() {
    // Local ACE: Squad A died hovering 3.25 m over the tower top, so its body's errand hung in the
    // air; flown to it, he stayed flying beside it, a Warlock on him, and neither fought nor landed.
    const TOWER: u32 = 0xA953_001D;
    let body = Vec3::new(32531.707, 16043.105, 151.87);
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let beside = Vec3::new(32531.2, 16043.2, 150.1);
    testkit::stand(&mut c, TOWER, beside - ac_world::landblock_origin(TOWER));
    c.world.player_guid = Some(0x5000_0001);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "flying");
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let errand = JobPlace {
        cell: TOWER,
        corpse: true,
        hide: false,
        ..pickup(body)
    };
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.cell = TOWER;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let w = warlock(&mut c, 0x8000_0002, 0.0);
    let rise = Vec3::new(32548.3, 16037.6, 152.5) - ac_world::landblock_origin(TOWER);
    c.world.objects.get_mut(&w).unwrap().position =
        Some(ac_world::object::Position::new_flat(TOWER, rise));
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..20 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let p = c.my_position().unwrap();
    assert!(!c.noclip(), "still flying at {p}: {}", c.autoplay.status);
    assert!(p.z > 147.0, "off the top at {p}");
    assert!(
        c.errand_off().is_none(),
        "off the errand at {p}: {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_member_recalled_off_its_escorts_trip_plans_its_own_way_back_never_flies_straight() {
    // Live: Squad C, recalled to the Holtburg lifestone by hand, flew straight at him 10 km
    // across the land, "flying to Blargerton on his route"; off his trip it plans one of its own.
    let mut c = testkit::character_of_level(testkit::game_data(), 50);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(0x5000_0002);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let rules = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(rules);
    assert!(c.set_noclip(true));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    const FAR: u32 = 0xC184_0009;
    let mut him = testkit::mate(0x5000_0001, "Escort");
    (him.leader, him.leads, him.health) = (true, true, 1.0);
    him.role = Role::Escort;
    him.cell = FAR;
    him.world = Vec3::new(37102.0, 25355.0, 49.0);
    him.on_its_way = true;
    him.squad.job = Some(working());
    let stage = &him.squad.job.as_ref().expect("a job").stage;
    him.squad.assigned = vec![(c.world.stats.name.clone(), Assignment::of_stage(stage))];
    let point = |at: Vec3| ac_nav::routing::Waypoint {
        place: ac_world::Place { at, cell: FAR },
        kind: ac_scene::nav::EdgeKind::Fly,
        floor: None,
    };
    him.live = Some(crate::autoplay::Live {
        course: Some(crate::autoplay::team::view::LiveCourse {
            planned: Instant::now(),
            start: him.world,
            waypoints: vec![
                point(him.world),
                point(him.world + Vec3::new(-300.0, 0.0, 0.0)),
            ],
            next: 1,
        }),
        aloft: true,
        ..Default::default()
    });
    c.autoplay.team = testkit::view_of(vec![him]);
    let start = c.my_position().unwrap();
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for i in 0..10 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        assert!(
            !c.autoplay.status.contains("on his route"),
            "frame {i}: {}",
            c.autoplay.status
        );
    }
    let gone = c.my_position().unwrap().distance(start);
    assert!(
        c.traveling(),
        "off {gone:.0} m with no journey: {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_at_a_body_by_the_south_uzis_villas_portal_lands_and_lets_one_down() {
    // Live: Squad C died landing by the South Uzis Villas portal, its body 4.9 m over the ground;
    // flown there, he hung 3 m up flying and let no one down for 4 minutes.
    const MOUTH: u32 = 0xA460_001C;
    let body = Vec3::new(31560.102, 18507.186, 28.897);
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    let live = Vec3::new(31560.0, 18505.0, 27.0);
    testkit::stand(&mut c, MOUTH, live - ac_world::landblock_origin(MOUTH));
    c.world.player_guid = Some(0x5000_0001);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "flying");
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let errand = JobPlace {
        cell: MOUTH,
        corpse: true,
        hide: false,
        ..pickup(body)
    };
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = errand.at + Vec3::Z * HOVER_ABOVE;
    a.cell = MOUTH;
    a.squad.hovering = true;
    a.squad.errand = Some(errand.clone());
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..30 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
    }
    let p = c.my_position().unwrap();
    assert!(!c.noclip(), "still flying at {p}: {}", c.autoplay.status);
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"), "at {p}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_flying_two_metres_over_the_ground_by_a_body_lands_and_lets_one_down() {
    // Live: arrived 2.0 m over the ground under Squad C's body, on the edge of a floor at his feet
    // (`SAME_FLOOR`), he neither landed nor flew lower, and stood there flying; every height checked.
    const MOUTH: u32 = 0xA460_0014;
    let body = Vec3::new(31560.102, 18507.186, 28.897);
    for z in [24.6, 25.0, 25.5, 26.0, 26.5, 27.0, 28.0, 29.0] {
        let mut c = testkit::character_of_level(testkit::game_data(), 120);
        let live = Vec3::new(31559.9, 18506.8, z);
        testkit::stand(&mut c, MOUTH, live - ac_world::landblock_origin(MOUTH));
        c.world.player_guid = Some(0x5000_0001);
        c.movement_rules = crate::player::MovementRules::Unrestricted;
        let limits = c.movement_rules.limits();
        c.player.as_mut().unwrap().set_limits(limits);
        assert!(c.set_noclip(true), "flying");
        c.autoplay.config.enabled = true;
        let team = &mut c.autoplay.config.team;
        team.enabled = true;
        team.role = Role::Escort;
        team.lead = true;
        let errand = JobPlace {
            cell: 0xA460_001C,
            corpse: true,
            hide: false,
            ..pickup(body)
        };
        let mut a = testkit::mate(0x5000_0002, "Squad A");
        a.following = true;
        a.health = 1.0;
        a.world = errand.at + Vec3::Z * HOVER_ABOVE;
        a.cell = 0xA460_001C;
        a.squad.hovering = true;
        a.squad.errand = Some(errand.clone());
        c.autoplay.team = testkit::view_of(vec![a]);
        c.autoplay.team.leader = true;
        c.autoplay.job = Some(working());
        let mut now = Instant::now();
        let dt = Duration::from_millis(50);
        for _ in 0..30 * 20 {
            now += dt;
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
            c.pathfinder.settle(Duration::from_secs(5));
        }
        let p = c.my_position().unwrap();
        assert!(
            !c.noclip(),
            "from {z}: still flying at {p}: {}",
            c.autoplay.status
        );
        let down = c.member_let_down();
        assert_eq!(down.as_deref(), Some("Squad A"), "from {z}: at {p}");
    }
}

#[test]
fn a_monster_after_him_that_lands_no_blow_holds_no_one_off_the_errand() {
    // Live at the Tamian note: a Champion of the Blood 15 m off was after him for two minutes, never
    // hitting him, his shots at it missing, and no one was let down; the user: clear enough.
    let (mut c, _) = escort_with_pickup(0.0);
    let w = warlock(&mut c, 0x8000_0002, 15.0);
    c.world.objects.get_mut(&w).unwrap().pursuing = c.world.player_guid;
    assert!(c.errand_to_clear().is_some(), "hitting him");
    c.autoplay.hit_by = Default::default();
    assert_eq!(c.errand_to_clear(), None, "after him, landing nothing");
    assert_eq!(c.member_let_down().as_deref(), Some("Squad A"));
    // After a member, it holds the rest off at once, hit or not.
    c.world.objects.get_mut(&w).unwrap().pursuing = Some(0x5000_0002);
    assert!(c.errand_to_clear().is_some(), "on Squad A");
}

#[test]
fn a_member_hovering_over_one_errand_takes_his_route_to_the_next_never_flies_straight() {
    // Live: with their notes, eight members flew straight from over the tower at the next errand's
    // hover point, 12 km overland, while he took the portals.
    let (mut c, ground) = member_aloft_with_escort_here(ac_scene::nav::EdgeKind::Walk, 6.0);
    c.autoplay.hover = Some(pickup(ground));
    let next = pickup(ground + Vec3::new(6000.0, 9000.0, 0.0));
    let name = c.world.stats.name.clone();
    let hover = Assignment::Hover { errand: next };
    c.autoplay.team.mates[0].squad.assigned = vec![(name, hover)];
    let leader = c.autoplay.team.mates[0].clone();
    assert!(!c.hover_for_escort(&leader, Instant::now()), "flown at it");
    assert!(
        c.autoplay.hover.is_none(),
        "still hovering for the errand left"
    );
}

#[test]
fn an_escort_hit_at_his_errand_while_waiting_for_one_behind_hits_back() {
    // Live: waiting at the Storage Box errand for Squads B and F, a Phalanx's lightning took him
    // from 290 to 181 health and he stood there, the escort row's wait his every tick.
    let (mut c, _) = escort_with_pickup(0.0);
    c.autoplay.team.leader = true;
    let me = c.my_position().expect("on its feet");
    let a = &mut c.autoplay.team.mates[0];
    a.squad.hovering = false;
    a.world = me + Vec3::new(150.0, 0.0, 0.0);
    let it = warlock(&mut c, 0x8000_0007, 2.0);
    c.autoplay.hit_by = Default::default();
    c.world.objects.get_mut(&it).unwrap().pursuing = c.world.player_guid;
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(!c.squad_behind(now).is_empty(), "Squad A is not behind");
    assert!(c.escort_due(now), "not hit: he waits for it");
    c.autoplay.attacked_by("Warlock of the Blood", now);
    c.tick_autoplay(now);
    assert!(!c.escort_due(now), "hit, and still only waiting");
    let said = &c.autoplay.status;
    assert!(!said.starts_with("waiting for"), "{said}");
}

#[test]
fn an_escort_hit_below_his_heal_line_at_his_errand_goes_up_out_of_reach_till_he_is_whole() {
    // Live: landed on the Storage Box errand he stood and took a Knight's lightning, 265 to 74
    // health, and died; the user: never sit and take hits, stay in the air there.
    let (mut c, errand) = escort_with_pickup(0.0);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.autoplay.team.leader = true;
    c.world.stats.attributes[1].base = 100;
    let max = c.world.stats.vital_max_current(0);
    assert!(max > 0, "no health to lose");
    let it = warlock(&mut c, 0x8000_0007, 2.0);
    c.world.objects.get_mut(&it).unwrap().pursuing = c.world.player_guid;
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    let mut run = |c: &mut Client, secs: u32| {
        for _ in 0..secs * 20 {
            now += dt;
            c.autoplay.attacked_by("Warlock of the Blood", now);
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        }
    };
    // Hit but hale: he stays down and fights.
    c.world.stats.vitals[0].current = max;
    run(&mut c, 2);
    assert!(!c.autoplay.retreating && !c.noclip(), "up while hale");
    // Under his heal line: up over the errand, out of reach.
    c.world.stats.vitals[0].current = max / 4;
    run(&mut c, 12);
    let at = c.my_position().unwrap();
    assert!(c.autoplay.retreating, "{}", c.autoplay.status);
    assert!(at.z > errand.at.z + HOVER_ABOVE - 5.0, "only up to {at}");
    // Past his heal line but not whole: he stays up.
    c.world.stats.vitals[0].current = max * 7 / 10;
    run(&mut c, 1);
    assert!(c.autoplay.retreating, "down at 70%");
    // Whole again: the retreat is over, and the errand his again.
    c.world.stats.vitals[0].current = max;
    run(&mut c, 1);
    assert!(!c.autoplay.retreating, "still up, whole");
}

#[test]
fn a_member_held_while_he_comes_back_keeps_its_hover() {
    // Its hover put down by the hold, it no longer said it hovered, and he waited on it for good.
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 1);
    crate::testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.follow = true;
    let me = c.my_position().unwrap();
    let mut him = crate::testkit::mate(0x5000_0002, "Blargerton");
    (him.leader, him.leads, him.health, him.role) =
        (true, true, 1.0, crate::autoplay::Role::Escort);
    him.world = me;
    him.cell = 0xA9B4_0019;
    let name = c.world.stats.name.clone();
    him.squad.assigned = vec![(name, Assignment::Hold)];
    c.autoplay.team = crate::testkit::view_of(vec![him.clone()]);
    let errand = JobPlace {
        cell: 0xA9B4_0019,
        at: me,
        ..Default::default()
    };
    c.autoplay.hover = Some(errand);
    assert!(!c.hover_for_escort(&him, Instant::now()));
    assert!(c.autoplay.hover.is_some(), "the hold put its hover down");
}

#[test]
fn a_retreat_is_not_over_under_a_heal_line_set_above_its_end() {
    // A heal line of 95% over the retreat's 90%: at 92% it began and ended tick about.
    let (mut c, _) = escort_with_pickup(0.0);
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    c.autoplay.team.leader = true;
    c.autoplay.config.survive.heal_below = 0.95;
    c.world.stats.attributes[1].base = 100;
    let max = c.world.stats.vital_max_current(0);
    c.world.stats.vitals[0].current = max * 92 / 100;
    let now = Instant::now();
    c.autoplay.attacked_by("Warlock of the Blood", now);
    c.autoplay_escort_job(now);
    assert!(c.autoplay.retreating, "not begun under his heal line");
    c.autoplay_escort_job(now);
    assert!(c.autoplay.retreating, "over at once, to begin again");
    // No escort any more: no retreat left set for his heals to run to.
    c.autoplay.team.leader = false;
    c.autoplay_escort_job(now);
    assert!(!c.autoplay.retreating, "left set with no escort");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_takeoff_held_long_is_no_stall() {
    // Out of the Tusker Abode he stood 7 min at its exit, each takeoff's wait called a stall
    // and planned again on foot, which began the wait anew (2026-12-18).
    let mut c = testkit::character_of_level(testkit::game_data(), 120);
    testkit::stand(&mut c, 0xF67B_000C, Vec3::new(26.259, 84.692, -0.09));
    c.world.player_guid = Some(0x5000_0001);
    let me = c.my_position().unwrap();
    let (at, cell) = crate::walk_trial::on_floor(&mut c, Vec3::new(46244.1, 22092.5, 500.0));
    c.autoplay.running = Some("keep to the area");
    assert!(c.journey_to(ac_world::Place { at, cell }, 3.0));
    c.autoplay.running = None;
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for i in 0..8 * 20 {
        now += dt;
        // The wait begun again 0.8 s in, as a step on its feet or a portal's exit begins it.
        if i == 16 {
            c.player.as_mut().unwrap().restart_takeoff_hold();
        }
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(Duration::from_secs(5));
        let no = c.steering.unreachable(at);
        assert!(no.is_none(), "{no:?} after {i} frames");
    }
    let p = c.my_position().unwrap();
    assert!(p.z > me.z + 50.0, "at {p}, from {me}");
}
