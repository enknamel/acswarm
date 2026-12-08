use std::time::Instant;

use glam::Vec3;

use super::*;
use crate::autoplay::team::assign::Assignment;
use crate::autoplay::{EscortJob, JobStage};
use crate::testkit;

/// A level-1 squad member in the Holtburg field following an escort beside it on `job`.
fn member_on(job: EscortJob) -> Client {
    let mut c = testkit::character_of_level(testkit::no_data(), 1);
    testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let me = c.my_position().unwrap();
    let mut escort = testkit::mate(0x5000_0002, "Blargerton");
    escort.leader = true;
    escort.leads = true;
    escort.health = 1.0;
    escort.role = Role::Escort;
    escort.world = me + Vec3::new(3.0, 0.0, 0.0);
    escort.cell = 0xA9B4_0019;
    let name = c.world.stats.name.clone();
    escort.squad.assigned = vec![(name, Assignment::of_stage(&job.stage))];
    escort.squad.job = Some(job);
    c.autoplay.team = testkit::view_of(vec![escort]);
    c
}

/// Its escort's word of the stage he is now at, assigned as the stage alone says.
fn restage(c: &mut Client, stage: JobStage) {
    let name = c.world.stats.name.clone();
    let him = &mut c.autoplay.team.mates[0].squad;
    him.assigned = vec![(name, Assignment::of_stage(&stage))];
    him.job.as_mut().expect("a job").stage = stage;
}

/// Its escort assigns `who` its goal `a` (`assign`), as his job says it on the board.
fn assign(c: &mut Client, who: &str, a: crate::autoplay::team::assign::Assignment) {
    let all = &mut c.autoplay.team.mates[0].squad.assigned;
    all.retain(|(n, _)| n != who);
    all.push((who.into(), a));
}

fn sworn(c: &mut Client) {
    c.world.allegiance = Some(ac_world::allegiance::Allegiance {
        patron: Some(Default::default()),
        ..Default::default()
    });
}

fn working(quest: &str) -> EscortJob {
    EscortJob {
        quest: quest.into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    }
}

#[test]
fn a_member_takes_up_its_escorts_job_only_once_sworn_and_lets_it_go_when_parked() {
    // Rule 9: sworn before the first hand-in, so the passup flows from it.
    let now = Instant::now();
    let mut c = member_on(working("sword"));
    c.autoplay_take_job(now);
    assert!(
        c.autoplay.config.quests.pursue.is_empty(),
        "taken up unsworn"
    );
    sworn(&mut c);
    c.autoplay_take_job(now);
    assert!(c.autoplay.config.quests.is_pursued("sword"));
    let me = c.my_position().unwrap();
    c.autoplay.team.mates[0].squad.job.as_mut().unwrap().stage = JobStage::Park {
        cell: 0xA9B4_0019,
        at: me,
    };
    c.autoplay_take_job(now);
    assert!(
        c.autoplay.config.quests.pursue.is_empty(),
        "kept while parked"
    );
}

#[test]
fn a_member_says_its_running_timers_its_oath_and_nothing_of_a_job() {
    let mut c = member_on(working("sword"));
    let unix = crate::holdings::unix_now();
    c.quest_log.waits.insert("running".into(), unix + 600);
    c.quest_log.waits.insert("over".into(), unix - 600);
    sworn(&mut c);
    let word = c.squad_word();
    assert_eq!(word.waits, vec![("running".to_string(), unix + 600)]);
    assert!(word.sworn && word.job.is_none());
}

#[test]
fn a_parked_squad_stands_at_the_lifestone_rather_than_following() {
    let mut c = member_on(working("sword"));
    let stone = c.my_position().unwrap();
    c.autoplay.team.mates[0].world = stone + Vec3::new(40.0, 0.0, 0.0);
    let at = stone;
    restage(
        &mut c,
        JobStage::Park {
            cell: 0xA9B4_0019,
            at,
        },
    );
    let now = Instant::now();
    assert!(c.autoplay_follow(now, true), "it went after the escort");
    assert!(!c.is_walking());
    assert!(
        c.autoplay.status.contains("lifestone"),
        "{}",
        c.autoplay.status
    );
}

#[test]
fn a_member_following_its_escort_still_works_out_its_pursuit() {
    // Its errand is what he leads to: held "following", it would have none to lead to.
    let mut c = member_on(working("give:32847"));
    assert!(c.is_led());
    assert_eq!(c.pursuit_leader(), None);
    c.autoplay.team.mates[0].role = Role::Fighter;
    assert_eq!(c.pursuit_leader(), Some("Blargerton".to_string()));
}

#[test]
fn a_member_calls_on_its_giver_only_with_its_escort_standing_there() {
    let c = member_on(working("sword"));
    assert!(!c.may_call_on_giver(), "no errand, nothing to call for");
    let mut alone = c;
    alone.autoplay.config.team.enabled = false;
    assert!(alone.may_call_on_giver(), "on its own, as before");
}

#[test]
fn a_buff_with_no_end_is_said_as_a_number_the_board_can_carry() {
    // `category_left` is infinity for one that never ends (an admin's `@god`); JSON writes that
    // as null, and a row with a null in it is not read.
    let mut c = member_on(working("sword"));
    let clock = ac_net::packet::build(
        ac_net::packet::Header {
            flags: ac_net::packet::flags::TIME_SYNC,
            ..Default::default()
        },
        &100.0f64.to_le_bytes(),
        &[],
        0,
    );
    c.session.receive(&clock, Instant::now());
    assert!(c.session.server_time().is_some(), "the clock was not taken");
    c.world
        .stats
        .enchantments
        .push(ac_world::stats::Enchantment {
            spell_id: 1,
            category: 7,
            duration: -1.0,
            received: Some(100.0),
            ..Default::default()
        });
    let word = c.squad_word();
    assert!(
        word.buffs.iter().all(|(_, left)| left.is_finite()),
        "{:?}",
        word.buffs
    );
    assert!(serde_json::from_value::<SquadWord>(serde_json::to_value(&word).unwrap()).is_ok());
}

#[test]
fn a_member_released_at_its_errand_goes_to_pick_it_up() {
    // Let go at the Log Book while the escort stands there, it walks to it.
    let mut c = member_on(working("give:32847"));
    sworn(&mut c);
    // As the Squad role leaves it: a party restock would hold an empty pack in town.
    c.autoplay.config.team.restock.together = false;
    let me = c.my_position().unwrap();
    let book = me + Vec3::new(0.0, 60.0, 0.0);
    c.autoplay.team.mates[0].world = book;
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "give:32847".into(),
        title: "Lord Marsan's Log Book".into(),
        step: crate::autoplay::PursuitStep::PickUp {
            wcid: 32847,
            name: "Lord Marsan's Log Book".into(),
            at: ac_world::Place {
                at: book,
                cell: 0xA9B4_0019,
            },
        },
        working: true,
        via: None,
    }];
    // He stands at it, clear, and sends it down to it.
    let name = c.world.stats.name.clone();
    let errand = c.errand().expect("its errand");
    assign(&mut c, &name, Assignment::Errand { errand });
    assert!(c.is_released());
    for _ in 0..3 {
        c.tick_autoplay(Instant::now());
    }
    assert!(c.is_walking() || c.traveling(), "{}", c.autoplay.status);
}

#[test]
fn a_member_says_its_job_cannot_go_on_once_its_pursuit_is_worked_out() {
    let now = Instant::now();
    let mut c = member_on(working("give:32847"));
    sworn(&mut c);
    c.autoplay_take_job(now);
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "give:32847".into(),
        title: "Lord Marsan's Log Book".into(),
        step: crate::autoplay::PursuitStep::Stuck {
            why: "no way to do it is known".into(),
        },
        working: false,
        via: None,
    }];
    assert_eq!(
        c.squad_word().stuck,
        None,
        "not worked out since it was taken"
    );
    c.quest_board_at = Some(now + std::time::Duration::from_millis(10));
    let said = c.squad_word().stuck.expect("stuck");
    assert!(
        said.contains("Log Book") && said.contains("no way"),
        "{said}"
    );
}

#[test]
fn a_session_with_no_escort_says_nothing_of_squads() {
    let mut c = member_on(working("sword"));
    c.autoplay.team.mates[0].role = Role::Fighter;
    c.quest_log
        .waits
        .insert("running".into(), crate::holdings::unix_now() + 600);
    sworn(&mut c);
    assert_eq!(c.squad_word(), SquadWord::default());
}

#[test]
fn a_member_let_go_to_its_errand_weighs_no_town_run_but_its_givers_call() {
    let mut c = member_on(working("give:32847"));
    sworn(&mut c);
    c.autoplay.config.team.restock.together = false;
    c.autoplay.config.growth.town_runs = true;
    let me = c.my_position().unwrap();
    let book = me + Vec3::new(0.0, 60.0, 0.0);
    c.autoplay.team.mates[0].world = book;
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "give:32847".into(),
        title: "Lord Marsan's Log Book".into(),
        step: crate::autoplay::PursuitStep::PickUp {
            wcid: 32847,
            name: "Lord Marsan's Log Book".into(),
            at: ac_world::Place {
                at: book,
                cell: 0xA9B4_0019,
            },
        },
        working: true,
        via: None,
    }];
    let name = c.world.stats.name.clone();
    let errand = c.errand().expect("its errand");
    assign(&mut c, &name, Assignment::Errand { errand });
    let now = Instant::now();
    assert_eq!(c.duty(now), crate::autoplay::Duty::MemberOnErrand);
    let goals = c.plan_now(now);
    assert!(goals.has_goal("grow"), "its pursuit does the errand");
    assert!(!goals.has_goal("town run"), "no sale or restock on a job");
}

#[test]
fn a_member_holds_where_it_is_while_its_escort_comes_back_from_a_death() {
    let mut c = member_on(working("give:32847"));
    sworn(&mut c);
    let me = c.my_position().unwrap();
    c.autoplay.team.mates[0].world = me + Vec3::new(300.0, 0.0, 0.0);
    c.autoplay.team.mates[0].squad.returning = true;
    let name = c.world.stats.name.clone();
    assign(&mut c, &name, Assignment::Hold);
    assert!(c.autoplay_follow(Instant::now(), false), "holds the tick");
    assert!(!c.is_walking() && !c.traveling(), "{}", c.autoplay.status);
    assert!(
        c.autoplay.status.contains("comes back"),
        "{}",
        c.autoplay.status
    );
}

#[test]
fn a_member_holds_only_while_its_escort_fights_not_for_a_target_kept_from_before_the_job() {
    // Live 2026-11-24: a Champion he fought while parked stayed his target through the gather,
    // where he fights nothing; two members 2.5 km off held for it and the gather never ended.
    let mut c = member_on(working("give:32847"));
    sworn(&mut c);
    let me = c.my_position().unwrap();
    c.autoplay.team.mates[0].world = me + Vec3::new(30.0, 0.0, 0.0);
    c.autoplay.team.mates[0].target = Some(0x8000_0001);
    c.autoplay_follow(Instant::now(), false);
    assert!(
        !c.autoplay.status.contains("clears ahead"),
        "held for a target he is not fighting: {}",
        c.autoplay.status
    );
    c.autoplay.team.mates[0].squad.fighting = true;
    assert!(c.autoplay_follow(Instant::now(), false));
    assert!(
        c.autoplay.status.contains("clears ahead"),
        "{}",
        c.autoplay.status
    );
}

#[test]
fn an_escort_says_he_fights_only_where_his_stage_lets_him() {
    let now = Instant::now();
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = "Blargerton".into();
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0003, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.cell = 0xA9B4_0019;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.attack_target = Some(0x8000_0001);
    c.autoplay.job = Some(EscortJob {
        stage: JobStage::Gather {
            cell: 0xA9B4_0019,
            at: me,
        },
        ..working("give:32847")
    });
    assert!(!c.squad_word().fighting, "fighting at the gather");
    // Standing there he fights back, and the squad on its way to him holds not for it.
    assert_eq!(c.duty(now), crate::autoplay::Duty::EscortStanding);
    assert!(!c.squad_word().fighting, "fighting back at the gather spot");
    c.autoplay.job = None;
    assert_eq!(c.duty(now), crate::autoplay::Duty::Free);
    assert!(c.squad_word().fighting, "parked and hunting, he fights");
}

#[test]
fn a_member_near_its_errand_waits_above_it_for_its_escort() {
    // The user (2026-11-24): the squad and the escort go to the one errand each their own way; he
    // clears it and the squad swoops in. Following him overland it was hammered on the ground.
    let mut c = member_on(working("give:32847"));
    sworn(&mut c);
    c.autoplay.config.team.restock.together = false;
    let me = c.my_position().unwrap();
    let book = me + Vec3::new(0.0, 80.0, 0.0);
    c.autoplay.team.mates[0].on_its_way = true;
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "give:32847".into(),
        title: "Lord Marsan's Log Book".into(),
        step: crate::autoplay::PursuitStep::PickUp {
            wcid: 32847,
            name: "Lord Marsan's Log Book".into(),
            at: ac_world::Place {
                at: book,
                cell: 0xA9B4_0019,
            },
        },
        working: true,
        via: None,
    }];
    // He sends the squad to it, the one member's (`assign`).
    let book_errand = c.errand().expect("its errand");
    let name = c.world.stats.name.clone();
    let hover = Assignment::Hover {
        errand: book_errand.clone(),
    };
    assign(&mut c, &name, hover.clone());
    let mut now = Instant::now();
    let dt = std::time::Duration::from_millis(50);
    let mut run = |c: &mut Client, secs: u32| {
        for _ in 0..secs * 20 {
            now += dt;
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        }
    };
    run(&mut c, 60);
    let at = c.my_position().unwrap();
    let up = book + Vec3::Z * super::super::hover::HOVER_ABOVE;
    assert!(c.squad_word().hovering, "{}", c.autoplay.status);
    assert!(at.distance(up) < 3.0, "at {at}, not above the book at {up}");
    // He stands at it with nothing about, letting another down first: it waits above.
    c.world.stats.name = "Squad B".into();
    c.autoplay.team.mates[0].world = book;
    c.autoplay.team.mates[0].on_its_way = false;
    let down = Assignment::Errand {
        errand: book_errand.clone(),
    };
    assign(&mut c, "Squad A", down.clone());
    assign(&mut c, "Squad B", hover);
    assert!(!c.is_released(), "Squad A goes down first");
    run(&mut c, 2);
    assert!(c.squad_word().hovering, "{}", c.autoplay.status);
    let at = c.my_position().unwrap();
    assert!(at.distance(up) < 3.0, "left {up} for {at}");
    // Its turn: it comes down to it.
    assign(
        &mut c,
        "Squad A",
        Assignment::Hover {
            errand: book_errand,
        },
    );
    assign(&mut c, "Squad B", down);
    assert!(c.is_released());
    run(&mut c, 1);
    assert!(c.flies_freely(), "dropped from {:?}", c.my_position());
    assert!(
        c.autoplay.status.contains("coming down"),
        "{}",
        c.autoplay.status
    );
}

/// `c`'s body out 40 m east of it, rotting in an hour.
fn body_out(c: &mut Client) -> Vec3 {
    let at = c.my_position().unwrap() + Vec3::new(40.0, 0.0, 0.0);
    let rots = crate::holdings::unix_now() + 3600;
    let cell = 0xA9B4_0019;
    (c.autoplay.recovery.bodies).push(crate::recovery::Body {
        at: at.into(),
        cell,
        rots,
    });
    at
}

#[test]
fn an_escorted_member_goes_for_no_body_of_its_own_till_he_has_it_safe() {
    // Live, Squad I flew back alone for its body and died on the way; the user (2026-11-28):
    // squadies can't recover their corpses without Blargerton making sure it's safe.
    let now = Instant::now();
    let mut c = member_on(working("give:32847"));
    let body = body_out(&mut c);
    let e = c.errand().expect("its body is its errand");
    assert!(e.corpse && e.at == body, "{e:?}");
    assert!(c.is_corpse_run_held(), "on the job");
    assert!(!c.autoplay_recover(now), "set off for it alone on the job");
    assert_eq!(c.autoplay.recovery.phase, crate::recovery::Phase::None);
    // With no job too: never alone under an escort.
    c.autoplay.team.mates[0].squad.job = None;
    assert!(c.is_corpse_run_held(), "no job");
    assert!(!c.autoplay_recover(now), "set off for it alone with no job");
    // He stands at it, clear, and lets it down: it goes for it.
    c.autoplay.team.mates[0].squad.job = Some(working("give:32847"));
    c.autoplay.team.mates[0].world = body;
    let name = c.world.stats.name.clone();
    let down = Assignment::Errand { errand: e };
    assign(&mut c, &name, down);
    assert!(c.is_released(), "not let down to its body");
    c.autoplay_recover(now);
    assert_ne!(
        c.autoplay.recovery.phase,
        crate::recovery::Phase::None,
        "let down to it, it held back"
    );
}

#[test]
fn a_member_never_sets_off_for_its_own_errand_unless_sent() {
    // Live, Squad A had its note and its own errand the hand-in far off; on a tick its escort
    // cleared nothing it set off for it alone, by its gem, into the Facility Hub's void.
    let mut c = member_on(working("gottamiannote4award"));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    sworn(&mut c);
    c.autoplay.config.team.restock.together = false;
    let me = c.my_position().unwrap();
    let far = me + Vec3::new(0.0, 2000.0, 0.0);
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "gottamiannote4award".into(),
        title: "A Note".into(),
        step: crate::autoplay::PursuitStep::PickUp {
            wcid: 23517,
            name: "A Note".into(),
            at: ac_world::Place {
                at: far,
                cell: 0xA9B4_0019,
            },
        },
        working: true,
        via: None,
    }];
    let now = Instant::now();
    c.autoplay_follow(now, false);
    assert!(
        !c.autoplay.status.contains("errand ahead"),
        "set off for its own errand: {}",
        c.autoplay.status
    );
    assert!(c.travel_trip().is_none(), "a journey of its own");
}

#[test]
fn a_character_with_no_escort_goes_back_for_its_body_alone() {
    let now = Instant::now();
    let mut c = member_on(working("give:32847"));
    c.autoplay.team = Default::default();
    body_out(&mut c);
    assert!(!c.is_corpse_run_held());
    c.autoplay_recover(now);
    assert_ne!(
        c.autoplay.recovery.phase,
        crate::recovery::Phase::None,
        "held with no escort"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_member_goes_to_an_errand_past_its_region_by_the_planners_route_flown_high() {
    // The user (2026-11-25): always the planner's route, flown above the ground for safety; flown
    // straight 12 km from the Tamian note to Astara, they took three times its 400 s.
    let mut c = testkit::standing_at(0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.world.player_guid = Some(0x5000_0001);
    c.world.stats.name = "Squad A".into();
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    let me = c.my_position().unwrap();
    let mut escort = testkit::mate(0x5000_0002, "Blargerton");
    escort.leader = true;
    escort.leads = true;
    escort.health = 1.0;
    escort.role = Role::Escort;
    escort.world = me + Vec3::new(3.0, 0.0, 0.0);
    escort.cell = 0xA9B4_0019;
    escort.on_its_way = true;
    escort.squad.job = Some(working("give:32847"));
    c.autoplay.team = testkit::view_of(vec![escort]);
    sworn(&mut c);
    c.autoplay.config.team.restock.together = false;
    let note = me + Vec3::new(0.0, -2000.0, 0.0);
    let cell = crate::player::block_of(note);
    let cell = ac_world::outdoor_cell(cell, note - ac_world::landblock_origin(cell));
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "give:32847".into(),
        title: "A Note".into(),
        step: crate::autoplay::PursuitStep::PickUp {
            wcid: 32847,
            name: "A Note".into(),
            at: ac_world::Place { at: note, cell },
        },
        working: true,
        via: None,
    }];
    let name = c.world.stats.name.clone();
    let hover = Assignment::Hover {
        errand: c.errand().expect("its errand"),
    };
    assign(&mut c, &name, hover);
    let mut now = Instant::now();
    let dt = std::time::Duration::from_millis(50);
    let (mut journey, mut high) = (false, f32::MIN);
    for _ in 0..30 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(std::time::Duration::from_secs(5));
        journey |= c.travel_trip().is_some();
        let at = c.my_position().unwrap();
        let ground = c.travel_terrain().unwrap().0.height_at(at.truncate());
        high = high.max(at.z - ground);
    }
    let at = c.my_position().unwrap();
    assert!(journey, "no journey planned: {}", c.autoplay.status);
    assert!(high > 70.0, "flew {high:.0} m over the ground, at {at}");
    // On its way by the route's first walk, wherever that leads: not hovering where it stood.
    let gone = at.truncate().distance(me.truncate());
    assert!(gone > 50.0, "{gone:.0} m from where it stood, at {at}");
}

#[test]
fn a_member_sent_down_for_a_note_is_released_no_more_once_it_has_it() {
    // Live: Squad C, sent down for Tamian's note, had it and its pursuit moved on to the hand-in
    // while its escort's word still said its errand: it called on the giver, off alone.
    let mut c = member_on(working("gottamiannote4award"));
    sworn(&mut c);
    let me = c.my_position().unwrap();
    let note = ac_world::Place {
        at: me + Vec3::new(0.0, 5.0, 0.0),
        cell: 0xA9B4_0019,
    };
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "gottamiannote4award".into(),
        title: "Got Tamian Note4 award".into(),
        step: crate::autoplay::PursuitStep::PickUp {
            wcid: 23517,
            name: "A Note from Tamian Wilmot".into(),
            at: note,
        },
        working: true,
        via: None,
    }];
    let name = c.world.stats.name.clone();
    let errand = c.errand().expect("its errand");
    assign(&mut c, &name, Assignment::Errand { errand });
    assert!(c.is_released(), "sent down for the note");
    // Picked up: on to the hand-in, far off, the word unchanged yet.
    let row = (ac_world::quests::rows_of("gottamiannote4award").next()).expect("the quest");
    let giver = ac_world::Place {
        at: Vec3::new(38461.65, 26946.56, 22.0),
        cell: 0xC88C_0013,
    };
    c.pursuit[0].step = crate::autoplay::PursuitStep::HandIn { row, at: giver };
    assert!(!c.is_released(), "still released for the note it has");
    assert!(!c.duty(Instant::now()).allows("town run"));
}

#[test]
fn an_order_changed_ends_the_journey_the_old_one_set_going() {
    // Parked for five seconds at his login, a member beside him planned a recall to the stone and
    // cast it after he had said gather: 29 km off for the job (live 2026-12-02).
    let mut c = member_on(working("sword"));
    let me = c.my_position().unwrap();
    let at = me + Vec3::new(3000.0, 0.0, 0.0);
    restage(
        &mut c,
        JobStage::Park {
            cell: 0xA9B4_0019,
            at,
        },
    );
    let now = Instant::now();
    c.autoplay.running = Some("follow");
    assert!(c.autoplay_follow(now, false));
    assert!(c.traveling(), "no journey to the stone to end");
    restage(
        &mut c,
        JobStage::Gather {
            cell: 0xA9B4_0019,
            at: me,
        },
    );
    // Lost under the old order, and waiting to plan again for it.
    c.autoplay.lost_leader = true;
    c.autoplay.next_follow_plan = Some(now + std::time::Duration::from_secs(10));
    c.autoplay_follow(now, false);
    assert!(!c.traveling(), "still on its way to the stone");
    assert!(!c.autoplay.lost_leader, "still saying it lost him");
    assert!(c.autoplay.next_follow_plan.is_none(), "the old wait kept");
}

#[test]
fn an_escort_played_here_is_heard_by_his_word_this_tick() {
    let mut him = testkit::character_of_level(testkit::no_data(), 20);
    testkit::stand(&mut him, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    him.autoplay.config.team.role = Role::Escort;
    him.autoplay.job = Some(working("sword"));
    // His row, a board round old, still says he is parked.
    let mut seen = testkit::mate(0x5000_0002, "Blargerton");
    seen.squad.job = Some(EscortJob {
        stage: JobStage::Park {
            cell: 0xA9B4_0019,
            at: Vec3::ZERO,
        },
        ..working("sword")
    });
    seen.see_live(&him, Instant::now(), true);
    assert_eq!(seen.squad.job, him.autoplay.job, "his row's stage, not his");
}

#[test]
fn a_member_played_here_is_read_by_what_it_does_now_not_by_its_row() {
    // He let the next one down a board round late, each member, each errand: its row still said
    // its errand undone and its health whole.
    let mut c = member_on(working("sword"));
    c.autoplay.hover = Some(JobPlace {
        cell: 0xA9B4_0019,
        at: c.my_position().unwrap(),
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
    });
    c.world.stats.vitals[0].base = 300;
    c.world.stats.vitals[0].current = 90;
    let mut seen = testkit::mate(0x5000_0003, "Squad A");
    seen.health = 1.0;
    assert!(!seen.squad.hovering);
    seen.see_live(&c, Instant::now(), false);
    assert!(seen.squad.hovering, "its row's word, not its own");
    assert!(seen.health < 0.6, "its row's health, {}", seen.health);
}

#[test]
fn a_member_on_an_order_of_its_own_keeps_no_track_of_his_route_from_before() {
    // Its track kept through a hover, it read as far behind on a stretch he had long left and
    // planned its own trips after him (review 2026-12-07).
    let mut c = member_on(working("sword"));
    let me = c.my_position().unwrap();
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    let name = c.world.stats.name.clone();
    // Walking after him: a track of his route is kept.
    let now = Instant::now();
    c.autoplay.running = Some("follow");
    let mut him = testkit::character_of_level(testkit::no_data(), 20);
    testkit::stand(&mut him, 0xA9B4_0019, Vec3::new(114.0, 84.0, 94.0));
    c.autoplay.team.mates[0].see_live(&him, now, true);
    assign(&mut c, &name, Assignment::Follow);
    c.autoplay.team.mates[0].squad.job = Some(working("sword"));
    c.autoplay_follow(now, false);
    assert!(c.autoplay.lead_track.is_some(), "no track kept following");
    // Sent to hover over an errand beside it: the track goes.
    let errand = JobPlace {
        cell: 0xA9B4_0019,
        at: me,
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
    };
    assign(&mut c, &name, Assignment::Hover { errand });
    assert!(c.autoplay_follow(now, false));
    assert!(c.autoplay.lead_track.is_none(), "kept through the hover");
}
