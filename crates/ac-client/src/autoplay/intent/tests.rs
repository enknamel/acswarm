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
