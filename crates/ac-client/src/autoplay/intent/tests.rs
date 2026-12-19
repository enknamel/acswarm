use glam::Vec3;

use super::*;
use crate::autoplay::team::escort::JobPlace;
use crate::testkit;

/// The Holtburg field, where every character here stands.
const HOLTBURG: u32 = 0xA9B4_0019;

/// A job on its Work stage for Squad A.
fn working() -> EscortJob {
    EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    }
}

/// A character called `name` in the Holtburg field, autoplay on.
fn named(name: &str) -> Client {
    let mut c = testkit::character_of_level(testkit::no_data(), 50);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = name.into();
    c.autoplay.config.enabled = true;
    c
}

#[test]
fn an_escort_on_a_job_names_the_job_his_team_and_his_stage() {
    let mut c = named("Blargerton");
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    assert_eq!(c.intent_path().to_string(), "Blargerton: escort (no job)");
    c.autoplay.job = Some(working());
    assert_eq!(
        c.intent_path().to_string(),
        "escort job gottamiannote4award (work) / escorts / Blargerton: escort (on the road)"
    );
}

#[test]
fn a_squad_member_sits_under_its_escorts_job_and_hovers_when_told() {
    let mut c = named("Squad A");
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let mut him = testkit::mate(0x5000_0001, "Blargerton");
    him.leader = true;
    him.leads = true;
    him.role = Role::Escort;
    him.squad.job = Some(working());
    c.autoplay.team = testkit::view_of(vec![him]);
    let under = "escort job gottamiannote4award (work) / squad / Squad A: squad member";
    assert_eq!(c.intent_path().to_string(), format!("{under} (follow)"));
    let me = c.my_position().unwrap();
    c.autoplay.hover = Some(JobPlace {
        cell: HOLTBURG,
        at: me,
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
        hide: false,
    });
    assert_eq!(c.intent_path().to_string(), format!("{under} (hover)"));
}

#[test]
fn a_follower_of_a_leader_who_is_no_escort_hunts_with_him() {
    let mut c = named("Fletch");
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let mut him = testkit::mate(0x5000_0001, "Verity");
    him.leader = true;
    him.leads = true;
    c.autoplay.team = testkit::view_of(vec![him]);
    assert_eq!(
        c.intent_path().to_string(),
        "hunt with Verity / Fletch: follow Verity (follow)"
    );
}

#[test]
fn a_character_alone_is_its_own_whole_path() {
    let mut c = named("Fletch");
    assert_eq!(c.intent_path().to_string(), "Fletch: hunt (hunt)");
    c.autoplay.config.mule = true;
    assert_eq!(c.intent_path().to_string(), "Fletch: mule (hold)");
    c.autoplay.config.enabled = false;
    assert_eq!(c.intent_path().to_string(), "Fletch: by hand");
}

#[test]
fn every_row_a_duty_names_is_a_goal_row() {
    let duties = [
        Duty::EscortLeading,
        Duty::EscortStanding,
        Duty::EscortAtErrand,
        Duty::MemberStanding,
        Duty::MemberFollowing,
        Duty::MemberAtHunt,
        Duty::MemberOnErrand,
    ];
    for row in duties.iter().flat_map(|d| d.rows().unwrap()) {
        let step = crate::steps::named(row).unwrap_or_else(|| panic!("no row {row}"));
        assert_eq!(step.layer, crate::steps::Layer::Goal, "{row}");
    }
}

/// An escort leading Squad A on its job's Work stage, the squad beside him and no errand said.
fn escort_on_the_road() -> Client {
    let mut c = named("Blargerton");
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.cell = HOLTBURG;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    c
}

#[test]
fn an_escort_leading_his_squad_weighs_no_row_of_a_hunters_own() {
    let now = std::time::Instant::now();
    let mut alone = named("Fletch");
    let goals = alone.plan_now(now);
    assert!(goals.has_goal("grow") && goals.has_goal("read scrolls"));
    let mut c = escort_on_the_road();
    assert_eq!(c.duty(now), Duty::EscortLeading);
    let goals = c.plan_now(now);
    for row in [
        "grow",
        "explore",
        "read scrolls",
        "salvage",
        "give",
        "keep to the area",
    ] {
        assert!(
            !goals.has_goal(row),
            "{row} weighed for an escort on the road"
        );
    }
}

#[test]
fn a_squad_member_runs_its_pursuit_only_once_let_go_to_its_errand() {
    let now = std::time::Instant::now();
    let mut c = named("Squad A");
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let mut him = testkit::mate(0x5000_0001, "Blargerton");
    him.leader = true;
    him.leads = true;
    him.role = Role::Escort;
    him.squad.job = Some(working());
    c.autoplay.team = testkit::view_of(vec![him]);
    assert_eq!(c.duty(now), Duty::MemberFollowing);
    let goals = c.plan_now(now);
    assert!(!goals.has_goal("grow") && !goals.has_goal("read scrolls"));
    c.autoplay.team.mates[0].squad.job.as_mut().unwrap().stage = JobStage::Park {
        cell: HOLTBURG,
        at: Vec3::ZERO,
    };
    assert_eq!(c.duty(now), Duty::MemberStanding);
    assert!(!c.plan_now(now).has_goal("grow"));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escorts_journey_walks_on_when_no_row_acts_and_is_put_down_only_off_duty() {
    // At the source the escort row stood aside for a fight it would not pick, nothing acted, and
    // his journey to the errand was put down and planned again tick after tick.
    let mut c = testkit::standing_at(HOLTBURG, Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.name = "Blargerton".into();
    c.world.player_guid = Some(0x5000_0001);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.cell = HOLTBURG;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let there = ac_world::Place::on_map(me.truncate() + glam::Vec2::new(250.0, 0.0));
    c.autoplay.running = Some("escort");
    assert!(
        c.journey_to(there, crate::travel::ARRIVE),
        "no way 250 m east"
    );
    c.autoplay.running = None;
    let settle = |c: &mut Client, step: Option<&'static str>| {
        c.autoplay.tick += 1;
        c.journey_row_aside("escort");
        c.autoplay.step = step;
        c.settle_going();
    };
    settle(&mut c, Some("buffs"));
    assert!(c.is_journey_held(), "held while a buff goes up");
    settle(&mut c, None);
    assert!(
        c.traveling() && !c.is_journey_held(),
        "walks on with no row acting"
    );
    // Off duty (no job), a row's journey goes as before: put down when its row stands aside.
    c.autoplay.job = None;
    settle(&mut c, None);
    assert!(!c.traveling(), "put down off duty");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_held_aloft_hovers() {
    // Live, flying a leg of his road he cast a buff, and the hold let his walk go: the flight
    // ended and he dropped to the ground among what he was flying over.
    let mut c = testkit::standing_at(HOLTBURG, Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.name = "Blargerton".into();
    c.world.player_guid = Some(0x5000_0001);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.cell = HOLTBURG;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(working());
    let there = ac_world::Place::on_map(me.truncate() + glam::Vec2::new(250.0, 0.0));
    c.autoplay.running = Some("escort");
    assert!(
        c.journey_to(there, crate::travel::ARRIVE),
        "no way 250 m east"
    );
    c.autoplay.running = None;
    // Up on a flown leg, 30 m over the field.
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 7.1, 124.0));
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "may fly");
    c.steering.flying = true;
    let up = c.my_position().unwrap();
    c.autoplay.tick += 1;
    c.journey_row_aside("escort");
    c.autoplay.step = Some("buffs");
    c.settle_going();
    assert!(c.is_journey_held(), "held while a buff goes up");
    let mut now = std::time::Instant::now();
    for _ in 0..40 {
        now += std::time::Duration::from_millis(50);
        c.tick_player(crate::player::Input::default(), 0.05, now);
    }
    let at = c.my_position().unwrap();
    assert!(c.noclip(), "landed to cast, at {at}");
    assert!(at.distance(up) < 0.5, "moved from {up} to {at} while held");
    assert!(c.traveling(), "the journey was put down");
}
