use std::time::Instant;

use glam::Vec3;

use super::*;
use crate::autoplay::{EscortJob, Role};
use crate::testkit;

/// The Holtburg field, where every character here stands.
const HOLTBURG: u32 = 0xA9B4_0019;

/// Blargerton, an escort that may fly, at `stage` with Squads A and B beside him.
fn escort_at(stage: JobStage) -> Client {
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mates = (0x5000_0002..)
        .zip(["Squad A", "Squad B"])
        .map(|(guid, name)| {
            let mut m = testkit::mate_played_here(guid, name);
            m.following = true;
            m.health = 1.0;
            m.world = me + Vec3::new(3.0, 0.0, 0.0);
            m
        })
        .collect();
    c.autoplay.team = testkit::view_of(mates);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage,
    });
    c
}

fn of(c: &Client, name: &str) -> Assignment {
    let all = c.assignments();
    let found = all.iter().find(|(n, _)| n == name);
    found.map(|(_, a)| a.clone()).expect("assigned")
}

#[test]
fn every_member_is_given_its_goal_by_the_escorts_job() {
    // The user (2026-11-29): a central controller tells the agents what their goals are.
    let me = Vec3::new(84.0, 84.0, 94.0) + ac_world::landblock_origin(HOLTBURG);
    let stone = Vec3::new(10.0, 10.0, 0.0);
    let mut c = escort_at(JobStage::Gather {
        cell: HOLTBURG,
        at: me,
    });
    let gather = Assignment::Gather {
        cell: HOLTBURG,
        at: me,
    };
    assert_eq!(of(&c, "Squad A"), gather);
    assert_eq!(of(&c, "Squad B"), gather, "one gathering spot for all");
    c.autoplay.job.as_mut().unwrap().stage = JobStage::Park {
        cell: HOLTBURG,
        at: stone,
    };
    let stand = Assignment::Stand {
        cell: HOLTBURG,
        at: stone,
    };
    assert_eq!(of(&c, "Squad A"), stand, "parked");
    c.autoplay.job.as_mut().unwrap().stage = JobStage::Work;
    assert_eq!(
        of(&c, "Squad A"),
        Assignment::Follow,
        "no errand: after him"
    );
    c.autoplay.escort_returning = true;
    assert_eq!(
        of(&c, "Squad B"),
        Assignment::Hold,
        "coming back from his death"
    );
}

#[test]
fn at_work_the_squad_hovers_over_his_errand_and_only_its_owner_is_sent_down() {
    // Live, Squad A had its note and its own errand the hand-in 12 km off; on a tick he cleared
    // nothing it set off alone and was carried into the Facility Hub. The errand is his choice.
    let mut c = escort_at(JobStage::Work);
    let me = c.my_position().unwrap();
    let note = JobPlace {
        cell: HOLTBURG,
        at: me + Vec3::new(5.0, 0.0, 0.0),
        ..JobPlace::default()
    };
    let hand_in = JobPlace {
        cell: HOLTBURG,
        at: me + Vec3::new(0.0, -2000.0, 0.0),
        hand_in: true,
        ..JobPlace::default()
    };
    c.autoplay.team.mates[0].squad.errand = Some(hand_in);
    c.autoplay.team.mates[1].squad.errand = Some(note.clone());
    c.autoplay.team.mates[0].world = note.at + Vec3::Z * crate::autoplay::HOVER_ABOVE;
    c.autoplay.team.mates[1].world = note.at + Vec3::Z * crate::autoplay::HOVER_ABOVE;
    let hover = Assignment::Hover {
        errand: note.clone(),
    };
    assert_eq!(of(&c, "Squad A"), hover, "sent to its own errand");
    assert_eq!(
        of(&c, "Squad B"),
        Assignment::Errand { errand: note },
        "at its errand, clear: down to it"
    );
    // One of the party heard only on the board, whose flying is unknown: none goes up, all walk
    // his route (the party's one journey, `can_party_fly`).
    c.autoplay.team.mates[1].live = None;
    assert_eq!(of(&c, "Squad A"), Assignment::Follow, "one may not fly");
    c.autoplay.team.mates[1].live = c.autoplay.team.mates[0].live.clone();
    // Flying refused: nobody is sent out of reach, they walk his route.
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    assert_eq!(of(&c, "Squad A"), Assignment::Follow, "flying refused");
}

#[test]
fn a_member_hovers_over_the_errand_it_is_assigned_not_its_own() {
    // Its own errand 2 km off, assigned his: it goes up over his, nowhere else.
    let mut c = testkit::character_of_level(testkit::no_data(), 45);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.world.stats.name = "Squad A".into();
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let me = c.my_position().unwrap();
    let here = JobPlace {
        cell: HOLTBURG,
        at: me + Vec3::new(30.0, 0.0, 0.0),
        ..JobPlace::default()
    };
    let mut him = testkit::mate(0x5000_0001, "Escort");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = here.at;
    him.cell = HOLTBURG;
    him.squad.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    c.autoplay.team = testkit::view_of(vec![him.clone()]);
    let now = Instant::now();
    // Nothing assigned it yet on a job: it holds where it is.
    assert!(c.autoplay_follow(now, false));
    assert!(
        c.autoplay.status.contains("holding for word"),
        "{}",
        c.autoplay.status
    );
    let assigned = Assignment::Hover {
        errand: here.clone(),
    };
    c.autoplay.team.mates[0].squad.assigned = vec![("Squad A".into(), assigned)];
    let dt = std::time::Duration::from_millis(50);
    let mut t = now;
    for _ in 0..20 {
        t += dt;
        c.tick_autoplay(t);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), t);
    }
    assert_eq!(c.autoplay.hover, Some(here), "{}", c.autoplay.status);
}

#[test]
fn a_gathering_among_creatures_is_held_out_of_their_reach_above_it() {
    // Live: the squad logged in hovering over the Tamian tower; the gathering came out as his own
    // spot on it, Warlocks of the Blood about, and Squad F waited there under fire. The user
    // (2026-11-28): gather in the air above it.
    const TOWER: u32 = 0xA953_0014;
    let spot = Vec3::new(32518.703, 16029.954, 152.157);
    let mut c = escort_at(JobStage::Gather {
        cell: TOWER,
        at: spot,
    });
    testkit::stand(&mut c, TOWER, spot - ac_world::landblock_origin(TOWER));
    let up = spot + Vec3::Z * crate::autoplay::HOVER_ABOVE;
    for m in c.autoplay.team.mates.iter_mut() {
        m.world = up + Vec3::new(13.0, 13.0, -4.0);
        m.cell = 0xA953_001D;
    }
    // Clear about: there, on the tower, beside him.
    let at_spot = Assignment::Gather {
        cell: TOWER,
        at: spot,
    };
    assert_eq!(of(&c, "Squad B"), at_spot, "nothing about");
    // A Warlock of the Blood 12 m off, shooting him (sees a player 18 m off, scans for one).
    testkit::standing_by(&mut c, 0x8000_0002, "Warlock of the Blood", 12.0);
    let w = c.world.objects.get_mut(&0x8000_0002).unwrap();
    w.weenie_class_id = 20633;
    w.turned_to = c.world.player_guid;
    let above = Assignment::Gather {
        cell: TOWER,
        at: up,
    };
    assert_eq!(of(&c, "Squad B"), above, "gathered among the Bloods");
    assert_eq!(of(&c, "Squad A"), above, "one gathering spot for all");
    // Up there, the squad is gathered with him: the job goes to work.
    c.autoplay_escort_job(Instant::now());
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert_eq!(*stage, JobStage::Work, "still gathering");
}
