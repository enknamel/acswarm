use std::time::{Duration, Instant};

use glam::Vec3;

use super::*;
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
    }
}

#[test]
fn an_escort_clears_a_pickup_of_what_stands_about_it_attacking_nobody() {
    // At the Tamian note Warlocks of the Blood stood about it; one that has attacked nobody yet is
    // still his to kill before the squad comes down (the user's rule, 2026-11-21).
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.role = Role::Escort;
    let me = c.my_position().expect("on its feet");
    let warlock = testkit::standing_by(&mut c, 0x8000_0002, "Warlock of the Blood", 20.0).guid;
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.squad.errand = Some(pickup(me + Vec3::new(5.0, 0.0, 0.0)));
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.job = Some(working());
    assert!(c.squad_word().clearing.is_some(), "a Warlock 15 m off it");
    let cfg = c.autoplay.config.fight.clone();
    assert_eq!(c.pick_target(&cfg, Instant::now()), Some(warlock));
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
    // Up at the flight's climb (`CLIMB_RATE` of the run speed): a test body's run is the slow one.
    run(&mut c, &mut now, 90);
    let at = c.my_position().unwrap();
    let up = errand.at + Vec3::Z * HOVER_ABOVE;
    assert!(at.distance(up) < 3.0, "hovers at {at}, not {up}");
    assert!(c.squad_word().hovering, "said it hovers");
    // He says it clear: it flies down to the errand, not dropped from the height.
    c.autoplay.team.mates[0].squad.clearing = None;
    run(&mut c, &mut now, 1);
    assert!(c.flies_freely(), "let fall from {:?}", c.my_position());
    run(&mut c, &mut now, 90);
    let at = c.my_position().unwrap();
    // Down, it follows him again, standing on the errand: its follow distance (4 m) off it.
    assert!(
        at.distance(errand.at) < 6.0,
        "came down at {at}, not {}",
        errand.at
    );
    assert!(!c.squad_word().hovering);
}
