use std::time::Instant;

use glam::Vec3;

use crate::autoplay::team::escort::{EscortJob, JobStage};
use crate::autoplay::team::view::{Live, Mate};
use crate::autoplay::Role;
use crate::did::Did;
use crate::{testkit, Client, Goal, Owner};

const HOLTBURG: u32 = 0xA9B4_0011;

/// A level 120 escort that may fly, on `stage` of a job with one level 5 member following him,
/// heard live in this process when `here`, else only on the board.
fn escort_with_member(stage: JobStage, here: bool) -> Client {
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let member = Mate {
        following: true,
        level: 5,
        live: here.then(|| Live {
            quests_done: vec!["shared".into()],
            ..Default::default()
        }),
        ..testkit::mate(0x5000_0003, "Squad A")
    };
    c.autoplay.team = testkit::view_of(vec![member]);
    c.autoplay.team.leader = true;
    c.travel.quests_done = vec!["shared".into(), "his own".into()];
    c.autoplay.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage,
    });
    c
}

#[test]
fn a_gathered_squad_and_its_escort_plan_with_what_every_one_of_them_can_use() {
    let c = escort_with_member(JobStage::Work, true);
    let means = c.party_means();
    assert_eq!((means.low, means.high), (5, 120), "the party's level range");
    assert_eq!(
        means.quests,
        vec!["shared".to_string()],
        "only flags all hold"
    );
    let prefs = c.travel_prefs();
    assert_eq!(prefs.top_level, 120);
    // Still on his way to them, he travels on his own means.
    let gather = JobStage::Gather {
        cell: HOLTBURG,
        at: Vec3::new(84.0, 84.0, 94.0),
    };
    let c = escort_with_member(gather, true);
    let means = c.party_means();
    assert_eq!(
        (means.low, means.high),
        (120, 0),
        "alone on his way to them"
    );
    assert_eq!(means.quests.len(), 2);
}

#[test]
fn a_gathered_party_is_flown_whoever_is_in_it() {
    // The user (2026-12-01): "all can always fly. its always fine to fly". One heard only on the
    // board, its settings unknown, keeps no flight from the party.
    let goal = Goal::At {
        place: ac_world::Place {
            at: Vec3::new(84.0, 140.0, 94.0),
            cell: HOLTBURG,
        },
        within: 1.0,
    };
    let no_flying = |did: &Did| matches!(did, Did::Blocked(b) if b.what.contains("no flying it"));
    for here in [true, false] {
        let mut c = escort_with_member(JobStage::Work, here);
        let did = c.fly_journey(Owner::Step("escort"), goal, Instant::now());
        assert!(
            !no_flying(&did),
            "not flown, the member played here {here}: {did:?}"
        );
        assert!(
            c.travel_prefs().flies,
            "planned on foot, the member played here {here}"
        );
    }
}
