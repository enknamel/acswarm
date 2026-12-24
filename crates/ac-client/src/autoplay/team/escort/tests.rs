use std::time::{Duration, Instant};

use glam::Vec3;

use super::*;
use crate::testkit;

/// Two quests with timers of their own, from the data.
fn two_timed() -> (String, String) {
    let mut ids: Vec<&str> = Vec::new();
    for r in ac_world::quests::all() {
        let fresh = ids.iter().all(|i| timers_of(i) != timers_of(r.id));
        if !r.timer.is_empty() && fresh && !ids.contains(&r.id) {
            ids.push(r.id);
        }
        if ids.len() == 2 {
            break;
        }
    }
    (ids[0].to_string(), ids[1].to_string())
}

fn waiting_on(id: &str, until: u64) -> Vec<(String, u64)> {
    timers_of(id)
        .into_iter()
        .map(|t| (t.to_string(), until))
        .collect()
}

#[test]
fn a_job_new_to_the_squad_is_taken_only_when_it_is_due_for_every_member() {
    // The squad does every quest together, so its timers stay in step (squad-design.md section 10).
    let (first, second) = two_timed();
    let jobs = vec![first.clone(), second.clone()];
    let now = 1_000_000;
    let fresh: Vec<(String, u64)> = Vec::new();
    let busy = waiting_on(&first, now + 3600);
    assert_eq!(
        choose_job(&jobs, &[&fresh, &fresh], now),
        Some(first.as_str())
    );
    assert_eq!(
        choose_job(&jobs, &[&busy, &busy], now),
        Some(second.as_str()),
        "every member's timer runs: the next job"
    );
    let over = waiting_on(&first, now - 1);
    assert_eq!(choose_job(&jobs, &[&over], now), Some(first.as_str()));
    let both: Vec<(String, u64)> = busy
        .iter()
        .cloned()
        .chain(waiting_on(&second, now + 60))
        .collect();
    assert_eq!(choose_job(&jobs, &[&both, &both], now), None);
}

#[test]
fn a_job_some_of_the_squad_have_done_is_finished_by_the_rest_before_a_new_one() {
    // Live 2026-11-27: four had handed the note in, five had not; the note was due for no one
    // and nothing for all, so the escort hunted alone and the five never handed theirs in.
    let (first, second) = two_timed();
    let jobs = vec![first.clone(), second.clone()];
    let now = 1_000_000;
    let fresh: Vec<(String, u64)> = Vec::new();
    let busy = waiting_on(&second, now + 3600);
    assert_eq!(
        choose_job(&jobs, &[&fresh, &busy], now),
        Some(second.as_str()),
        "the fresh one went on to a new job, the other's left undone"
    );
    let both: Vec<(String, u64)> = busy
        .iter()
        .cloned()
        .chain(waiting_on(&first, now + 60))
        .collect();
    assert_eq!(
        choose_job(&jobs, &[&both, &busy], now),
        Some(first.as_str())
    );
}

#[test]
fn the_squad_is_led_to_an_errand_where_he_stands_then_a_hand_in_then_a_hunt_then_a_fetch() {
    let hunt = JobPlace {
        cell: 0x0001_0000,
        hunt: vec![28849],
        ..Default::default()
    };
    let giver = JobPlace {
        cell: 0x0002_0000,
        hand_in: true,
        ..Default::default()
    };
    let other = JobPlace {
        cell: 0x0003_0000,
        hand_in: true,
        ..Default::default()
    };
    let book = JobPlace {
        cell: 0x0004_0000,
        ..Default::default()
    };
    let away = 0x0009_0000;
    // Live: Squads A, E and H held Tamian's notes; the rest, due again, were led to pick theirs
    // up first. The notes are handed in first.
    assert_eq!(
        errand_of(&[("C", &hunt), ("B", &giver)], away),
        Some(&giver),
        "one holds its item: handed in before anyone hunts"
    );
    assert_eq!(
        errand_of(&[("C", &other), ("B", &giver)], away),
        Some(&giver)
    );
    assert_eq!(
        errand_of(&[("A", &book), ("B", &giver)], away),
        Some(&giver),
        "one holds its item: handed in before anyone picks up"
    );
    assert_eq!(
        errand_of(&[("B", &book), ("C", &hunt)], away),
        Some(&hunt),
        "none to hand in: one still hunts"
    );
    // At the source, the rest take theirs there before he leads the one that has it away.
    assert_eq!(
        errand_of(&[("A", &giver), ("B", &book)], book.cell | 0x13),
        Some(&book),
        "led away from the source with one still to pick up there"
    );
    assert_eq!(errand_of(&[("B", &book)], away), Some(&book));
    // A member's body comes before all of it: the group recovers its dead first (the user).
    let body = JobPlace {
        cell: 0x0005_0000,
        corpse: true,
        hide: false,
        ..Default::default()
    };
    let all = [("A", &book), ("B", &giver), ("C", &hunt), ("D", &body)];
    assert_eq!(
        errand_of(&all, book.cell | 0x13),
        Some(&body),
        "a body left"
    );
    assert_eq!(errand_of(&[], away), None);
}

#[test]
fn the_squad_parks_at_the_lifestone_he_is_bound_to() {
    // Live 2026-12-18: logged in at the Tusker grounds, the squad was parked at the stone outside
    // Dryreach among Tumerok Priests, every one of them bound in Holtburg.
    let now = Instant::now();
    let mut c = escort_of(&["Squad A"]);
    testkit::stand(&mut c, 0xF478_000B, Vec3::new(36.8, 67.5, 55.1));
    c.autoplay_escort_job(now);
    let stage = c.autoplay.job.as_ref().map(|j| j.stage.clone());
    let at = ac_world::landblock_origin(0xA9B4_0019) + Vec3::new(84.0, 7.1, 94.0);
    let park = JobStage::Park {
        cell: 0xA9B4_0019,
        at,
    };
    assert_eq!(stage, Some(park));
}

/// Bound at the Holtburg lifestone, as every character past the Academy is.
fn bound_in_holtburg(c: &mut Client) {
    let bound = ac_world::Position::new_flat(0xA9B4_0019, Vec3::new(84.0, 7.1, 94.0));
    let kind = ac_world::recalls::position_type::SANCTUARY;
    c.world.stats.set_recall_position(kind, bound);
}

/// A level-120 escort in the Holtburg field leading `squad`, each following and alive beside him.
fn escort_of(squad: &[&str]) -> Client {
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    bound_in_holtburg(&mut c);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    team.jobs = Vec::new();
    let me = c.my_position().unwrap();
    let mates = (0x5000_0002..)
        .zip(squad)
        .map(|(guid, name)| {
            let mut m = testkit::mate(guid, name);
            m.following = true;
            m.health = 1.0;
            m.world = me + Vec3::new(3.0, 0.0, 0.0);
            m.squad.sworn = true;
            m
        })
        .collect();
    c.autoplay.team = testkit::view_of(mates);
    c.autoplay.team.leader = true;
    c
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_supply_run_out_parks_the_squad_with_a_body_out_and_never_gathers_it_again() {
    // Live 2026-12-01: tapers urgent at the Tamian note parked the job, but Squad A's body out
    // gathered it there again, and the two swapped every tick for 57 minutes till he died.
    let now = Instant::now();
    let mut c = testkit::standing_in_the_field(120, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    bound_in_holtburg(&mut c);
    testkit::with_a_pack(&mut c, 20);
    testkit::with_a_buy_list(&mut c, &[("Prismatic Taper", 1000, 200)]);
    testkit::thing_in_the_pack(&mut c, 0x8000_0040, "Prismatic Taper", 2);
    c.count_supplies(now);
    assert!(!c.has_supplies_for_job(), "tapers urgent");
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    a.squad.sworn = true;
    a.squad.errand = Some(JobPlace {
        cell: 0xA953_001D,
        at: Vec3::new(32532.0, 16043.0, 149.0),
        corpse: true,
        hide: false,
        ..Default::default()
    });
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    for _ in 0..3 {
        c.autoplay_escort_job(now);
        let stage = &c.autoplay.job.as_ref().unwrap().stage;
        assert!(matches!(stage, JobStage::Park { .. }), "{stage:?}");
    }
}

#[test]
fn a_sworn_squad_is_gathered_for_a_job_due_and_parked_with_none() {
    let (first, _) = two_timed();
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    c.autoplay_escort_job(now);
    assert!(
        matches!(
            c.autoplay.job.as_ref().unwrap().stage,
            JobStage::Park { .. }
        ),
        "no jobs listed: parked"
    );
    c.autoplay.config.team.jobs = vec![first.clone()];
    c.autoplay.team.mates[1].squad.sworn = false;
    c.autoplay_escort_job(now);
    assert!(
        matches!(
            c.autoplay.job.as_ref().unwrap().stage,
            JobStage::Park { .. }
        ),
        "one unsworn: rule 9"
    );
    c.autoplay.team.mates[1].squad.sworn = true;
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert_eq!(job.quest, first);
    assert!(matches!(job.stage, JobStage::Gather { .. }), "{job:?}");
    assert_eq!(
        job.squad,
        vec!["Squad A".to_string(), "Squad B".to_string()]
    );
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Work,
        "gathered"
    );
}

#[test]
fn a_member_dead_comes_back_by_itself_and_one_gone_from_the_board_halts_the_job() {
    // Live, he waited for Squad E at its lifestone, then walked back for it: a dead member flies
    // back to the job itself. One gone returns the group to wait for a human (section 10).
    let (first, _) = two_timed();
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    c.autoplay.job = Some(EscortJob {
        quest: first.clone(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage: JobStage::Work,
    });
    c.autoplay.team.mates[1].health = 0.0;
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Work,
        "went back for the dead"
    );
    c.autoplay.team.mates.pop();
    c.autoplay_escort_job(now);
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert!(
        matches!(stage, JobStage::Halt { why, .. } if why.contains("Squad B")),
        "{stage:?}"
    );
    c.autoplay
        .team
        .mates
        .push(testkit::mate(0x5000_0003, "Squad B"));
    c.autoplay_escort_job(now);
    assert!(
        matches!(
            c.autoplay.job.as_ref().unwrap().stage,
            JobStage::Halt { .. }
        ),
        "a halt waits for a human"
    );
}

#[test]
fn a_job_every_member_handed_in_parks_the_squad_when_nothing_else_is_due() {
    let (first, _) = two_timed();
    let now = Instant::now();
    let unix = crate::holdings::unix_now();
    let mut c = escort_of(&["Squad A"]);
    c.autoplay.config.team.jobs = vec![first.clone()];
    c.autoplay.job = Some(EscortJob {
        quest: first.clone(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Work,
        "not handed in"
    );
    c.autoplay.team.mates[0].squad.waits = waiting_on(&first, unix + 72_000);
    c.autoplay_escort_job(now);
    assert!(matches!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Park { .. }
    ));
}

#[test]
fn a_body_out_between_jobs_is_a_job_of_its_own_before_parking_or_a_new_quest() {
    // The user (2026-11-28): between quests a body out is fetched first, made safe, before the
    // squad parks or sets off on a quest; else it waited for a job's Work and could rot.
    let (first, _) = two_timed();
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    let body = JobPlace {
        cell: 0xA9B4_0020,
        at: Vec3::new(32600.0, 34600.0, 80.0),
        corpse: true,
        hide: false,
        ..Default::default()
    };
    c.autoplay.team.mates[1].squad.errand = Some(body.clone());
    // Parked, and with a quest due: the body first either way.
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert!(job.quest.is_empty(), "a quest's job: {job:?}");
    assert!(matches!(job.stage, JobStage::Gather { .. }), "{job:?}");
    c.autoplay.config.team.jobs = vec![first.clone()];
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Work,
        "gathered"
    );
    assert!(c.autoplay.job.as_ref().unwrap().quest.is_empty());
    c.autoplay_escort_job(now);
    assert!(
        c.autoplay.job.as_ref().unwrap().quest.is_empty(),
        "the body still out"
    );
    // Its body back: on to the quest due.
    c.autoplay.team.mates[1].squad.errand = None;
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().quest,
        first,
        "the body back"
    );
}

#[test]
fn every_default_job_is_a_quest_with_a_timer() {
    // Section 10: one with no timer never shows a member as done.
    for q in JOBS {
        assert!(!timers_of(q).is_empty(), "{q}");
    }
    let team = crate::autoplay::config::Team::default();
    assert_eq!(team.jobs.len(), JOBS.len());
}

#[test]
fn a_job_behind_a_ward_too_high_for_a_member_is_not_taken() {
    // The Copper Medallion's Castellan stands behind Corcima Castle's Copper Ward, level 50 up.
    let copper = "copperknightmedallion";
    let at = |level| Reach {
        level,
        held: &[],
        lockpick: 0,
    };
    assert!(!can_reach(copper, &at(1)));
    assert!(can_reach(copper, &at(50)));
    assert!(
        can_reach("give:32847", &at(1)),
        "the Log Book lies outdoors"
    );
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    c.autoplay.config.team.jobs = vec![copper.to_string(), "give:32847".to_string()];
    for m in &mut c.autoplay.team.mates {
        m.squad.level = 50;
    }
    c.autoplay.team.mates[1].squad.level = 1;
    c.autoplay_escort_job(now);
    assert_eq!(c.autoplay.job.as_ref().unwrap().quest, "give:32847");
}

#[test]
fn each_default_job_is_open_only_to_a_squad_the_game_lets_reach_its_source() {
    let at = |level, held: &'static [&'static str], lockpick| {
        move |q: &str| {
            let held: Vec<String> = held.iter().map(|f| f.to_string()).collect();
            can_reach(
                q,
                &Reach {
                    level,
                    held: &held,
                    lockpick,
                },
            )
        }
    };
    let fresh = at(1, &[], 0);
    let open: Vec<&str> = JOBS.into_iter().filter(|q| fresh(q)).collect();
    assert_eq!(
        open,
        [
            "gottamiannote4award",
            "give:42111",
            "olthoihunting6",
            "olthoihunting2",
            "give:32832:32769",
            "give:32847"
        ],
        "a fresh squad"
    );
    // Tian Li Quan gives the journal only to one that spoke with Delton.
    assert!(at(1, &["spokewithdelton"], 0)("gottamianjournalaward"));
    // The Insignia Badge's part of 0x0033 is the Icy Hideout's.
    assert!(at(1, &["icyhideout"], 0)("give:31725"));
    // The Reinforced Door before the Radiant Mana Infusion: one picking 700 opens it for all.
    assert!(!at(1, &[], 699)("give:40090"));
    assert!(at(1, &[], 700)("give:40090"));
    // Scout Luzumin past the Deeper Catacombs, whose ways in ask 30 and up.
    assert!(at(30, &[], 0)("give:24259"));
}

#[test]
fn a_job_a_member_cannot_go_on_with_halts_for_a_human() {
    // The whole group returns and pauses for a human (squad-design.md section 10), not another
    // job in its place.
    let (first, second) = two_timed();
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    c.autoplay.config.team.jobs = vec![first.clone(), second];
    c.autoplay.job = Some(EscortJob {
        quest: first.clone(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage: JobStage::Work,
    });
    c.autoplay.team.mates[1].squad.stuck = Some("Its Item: nobody known gives the x flag".into());
    c.autoplay_escort_job(now);
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert!(
        matches!(stage, JobStage::Halt { why, .. }
            if why.contains("Squad B") && why.contains(&first) && why.contains("nobody known")),
        "{stage:?}"
    );
}

#[test]
fn a_job_with_no_timer_is_never_taken() {
    // The Lugian Commander's Insignia is handed in any time: nothing would show it done.
    let (first, _) = two_timed();
    assert!(timers_of("give:31346").is_empty());
    let now = Instant::now();
    let mut c = escort_of(&["Squad A"]);
    c.autoplay.config.team.jobs = vec!["give:31346".into(), first.clone()];
    c.autoplay_escort_job(now);
    assert_eq!(c.autoplay.job.as_ref().unwrap().quest, first);
}

#[test]
fn a_member_fetched_but_still_lost_is_waited_on_not_flapped() {
    let (first, _) = two_timed();
    let now = Instant::now();
    let mut c = escort_of(&["Squad A"]);
    c.autoplay.job = Some(EscortJob {
        quest: first,
        squad: vec!["Squad A".into()],
        stage: JobStage::Fetch {
            who: "Squad A".into(),
        },
    });
    c.autoplay.team.mates[0].squad.lost = true;
    c.autoplay_escort_job(now);
    assert!(
        matches!(
            c.autoplay.job.as_ref().unwrap().stage,
            JobStage::Fetch { .. }
        ),
        "near but its word still lost"
    );
    c.autoplay.team.mates[0].squad.lost = false;
    c.autoplay_escort_job(now);
    assert_eq!(c.autoplay.job.as_ref().unwrap().stage, JobStage::Work);
}

#[test]
fn a_timer_stamped_at_pickup_is_not_done_till_the_hand_in() {
    // Lord Marsan's Log Book: its row's timer is the book's pickup stamp (Player_Inventory.cs:1249-1262).
    let quest = "give:32847".to_string();
    let now = Instant::now();
    let unix = crate::holdings::unix_now();
    let mut c = escort_of(&["Squad A"]);
    c.autoplay.config.team.jobs = vec![quest.clone()];
    c.autoplay.job = Some(EscortJob {
        quest: quest.clone(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    let giver = JobPlace {
        cell: 0x4AB5_0019,
        at: Vec3::new(85.0, 15.0, 240.0),
        hunt: Vec::new(),
        hand_in: true,
        corpse: false,
        hide: false,
    };
    let m = &mut c.autoplay.team.mates[0].squad;
    m.waits = waiting_on(&quest, unix + 72_000);
    m.errand = Some(giver);
    c.autoplay_escort_job(now);
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Work,
        "picked up, the hand-in still to go"
    );
    c.autoplay.team.mates[0].squad.errand = None;
    c.autoplay_escort_job(now);
    assert!(matches!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Park { .. }
    ));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_puts_a_protection_on_a_member_whose_own_is_running_out() {
    // Rule 4: by what the member says of its enchantments, before they lapse; one already up for
    // longer than the top-up window is left.
    let now = Instant::now();
    let (mut c, known) = testkit::a_caster_knowing(now, &["Armor Other I"]);
    for v in c.world.stats.vitals.iter_mut() {
        v.base = 200;
        v.current = 200;
    }
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    let seen = testkit::creature(0x5000_0002, "Squad A");
    c.world.objects.insert(seen.guid, seen);
    c.autoplay.job = Some(EscortJob {
        quest: "sword".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    let category = c
        .assets
        .spell_table()
        .unwrap()
        .get(known[0])
        .unwrap()
        .category;
    let lead = c.autoplay.config.buffs.top_up_within;
    c.autoplay.team.mates[0].squad.buffs = vec![(category, lead + 60.0)];
    assert!(!c.autoplay_buff_squad(now), "cast on one well covered");
    c.autoplay.team.mates[0].squad.buffs = vec![(category, lead - 60.0)];
    assert!(c.autoplay_buff_squad(now), "{}", c.autoplay.status);
    assert!(c.autoplay.status.contains("protecting Squad A"));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_member_within_the_protections_reach_is_protected_however_far_behind() {
    // Live 2026-12-01: he protected only members within 20 m, so a squad held off from him on a
    // job went unprotected for its whole length; a spell's reach is the server's only limit.
    let now = Instant::now();
    let (mut c, known) = testkit::a_caster_knowing(now, &["Armor Other I"]);
    for v in c.world.stats.vitals.iter_mut() {
        v.base = 200;
        v.current = 200;
    }
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    let reach = c.attack_range(crate::dodge::How::Spell(known[0]));
    assert!(reach > 30.0, "reach {reach} m");
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me + Vec3::new(0.0, 0.0, reach + 1.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    let seen = testkit::creature(0x5000_0002, "Squad A");
    c.world.objects.insert(seen.guid, seen);
    c.autoplay.job = Some(EscortJob {
        quest: "sword".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Work,
    });
    assert!(!c.autoplay_buff_squad(now), "past its reach");
    c.autoplay.team.mates[0].world = me + Vec3::new(0.0, 0.0, reach - 1.0);
    assert!(c.autoplay_buff_squad(now), "{}", c.autoplay.status);
    assert!(c.autoplay.status.contains("protecting Squad A"));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_member_is_protected_with_the_best_level_known_though_named_apart() {
    // Live 2026-11-29: Blargerton cast only Other VI on the squad; picked by name, "Armor Other"
    // never found Armor Other VII, which is named apart (Executor's Boon).
    let now = Instant::now();
    let (c, _) = testkit::a_caster_knowing(now, &["Armor Other VI", "Executor's Boon"]);
    let m = testkit::mate(0x5000_0002, "Squad A");
    let table = c.assets.spell_table().unwrap();
    let cast: Vec<&str> = (c.protections_short(&m).iter())
        .filter_map(|(_, spell, _)| table.get(*spell).map(|s| s.name.as_str()))
        .collect();
    assert_eq!(cast, ["Executor's Boon"]);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_mate_risen_from_the_dead_is_protected() {
    // Live: Squads B and C died beside him at the gathering and rose; his world kept them dead (the
    // server's PlayerKilled, no word of the rising), so no protection went out while the gather
    // waited on theirs: six minutes standing still.
    let now = Instant::now();
    let (mut c, known) = testkit::a_caster_knowing(now, &["Armor Other I"]);
    for v in c.world.stats.vitals.iter_mut() {
        v.base = 200;
        v.current = 200;
    }
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    let me = c.my_position().unwrap();
    let mut b = testkit::mate(0x5000_0002, "Squad B");
    b.following = true;
    b.health = 0.8;
    b.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![b]);
    let mut seen = testkit::creature(0x5000_0002, "Squad B");
    seen.health = Some(0.0);
    c.world.objects.insert(seen.guid, seen);
    let cell = c.player.as_ref().unwrap().cell;
    c.autoplay.job = Some(EscortJob {
        quest: "sword".into(),
        squad: vec!["Squad B".into()],
        stage: JobStage::Gather { cell, at: me },
    });
    assert!(
        !c.protections_short(&c.autoplay.team.mates[0]).is_empty(),
        "known"
    );
    c.take_in_mates_alive();
    assert!(c.autoplay_buff_squad(now), "{}", c.autoplay.status);
    assert!(c.autoplay.status.contains("protecting Squad B"));
    let _ = known;
}

#[test]
fn a_parked_escort_stays_at_the_lifestone_until_the_squad_there_is_sworn() {
    // Rule 9: an oath is sent from beside the patron, so he hunts alone only once all are sworn.
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    let me = c.my_position().unwrap();
    c.autoplay.job = Some(EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage: JobStage::Park {
            cell: 0xA9B4_0019,
            at: me,
        },
    });
    assert!(!c.escort_due(now), "all parked and sworn: he hunts alone");
    c.autoplay.team.mates[1].squad.sworn = false;
    assert!(c.escort_due(now), "he left one unsworn");
    assert!(c.autoplay_escort(now), "{}", c.autoplay.status);
    c.autoplay.team.mates[1].squad.sworn = true;
    c.autoplay.team.mates[1].world = me + Vec3::new(60.0, 0.0, 0.0);
    assert!(c.escort_due(now), "one not at the stone yet");
}

#[test]
fn an_escorts_job_crosses_the_board() {
    // The board is JSON between sessions: a row that will not read back is never heard.
    let mut m = testkit::mate(0x5000_0002, "Blargerton");
    m.squad.job = Some(EscortJob {
        quest: "sword".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Park {
            cell: 0xA9B4_0019,
            at: Vec3::new(1.0, 2.0, 3.0),
        },
    });
    m.squad.waits = vec![("timer".into(), 7)];
    m.squad.buffs = vec![(2, f32::MAX)];
    let said = serde_json::to_value(&m).unwrap();
    let heard: Mate =
        serde_json::from_value(said.clone()).unwrap_or_else(|e| panic!("{e}: {said}"));
    assert_eq!(heard, m);
}

/// [`escort_of`] at work on a job, `squad` each `off` metres east of him in his cell.
fn working_with(squad: &[&str], off: f32) -> Client {
    let (first, _) = two_timed();
    let mut c = escort_of(squad);
    c.autoplay.job = Some(EscortJob {
        quest: first,
        squad: squad.iter().map(|n| n.to_string()).collect(),
        stage: JobStage::Work,
    });
    let cell = c.player.as_ref().unwrap().cell;
    for m in &mut c.autoplay.team.mates {
        m.cell = cell;
    }
    squad_off(&mut c, off);
    c
}

/// Every member `off` metres east of the escort.
fn squad_off(c: &mut Client, off: f32) {
    let me = c.my_position().unwrap();
    for m in &mut c.autoplay.team.mates {
        m.world = me + Vec3::new(off, 0.0, 0.0);
    }
}

#[test]
fn a_waiting_escort_walks_on_only_once_the_squad_is_well_inside_the_limit() {
    // Rule 2 at one 20 m line: a squad a little slower than him crossed it every second or two,
    // and he stopped, turned and went each time, stalling them behind him.
    let now = Instant::now();
    let mut c = working_with(&["Squad A", "Squad B"], 21.0);
    let inner = c.squad_inner();
    assert_eq!(
        inner, 10.0,
        "the follow distance's break at the default 4 m"
    );
    let waits_at = |c: &mut Client, off: f32| {
        squad_off(c, off);
        c.autoplay_escort_job(now);
        !c.squad_behind(now).is_empty()
    };
    assert!(waits_at(&mut c, 21.0), "past the limit");
    assert!(
        waits_at(&mut c, 19.0),
        "back inside the limit, not inside the follow break"
    );
    assert!(waits_at(&mut c, 11.0));
    assert!(!waits_at(&mut c, 9.0), "all well inside: on");
    assert!(!waits_at(&mut c, 19.0), "walking, held to the limit");
    assert!(waits_at(&mut c, 21.0));
    assert_eq!(c.autoplay.job.as_ref().unwrap().stage, JobStage::Work);
}

#[test]
fn a_member_beside_him_when_its_row_was_heard_is_not_behind() {
    // At the one run rate (30 m/s) a row a board round old (500 ms) is 15 m stale: live, members
    // 3-8 m behind him read 17-23 m, and he stopped every few seconds to wait for them.
    let t0 = Instant::now();
    let mut c = working_with(&["Squad A"], -3.0);
    c.keep_trail(t0);
    c.autoplay.team.mates[0].heard = Some(t0);
    // Half a second on, he has run 18 m east; the row still says where it stood then.
    testkit::stand(&mut c, 0xA9B4_0019, Vec3::new(102.0, 84.0, 94.0));
    let t1 = t0 + Duration::from_millis(500);
    c.keep_trail(t1);
    assert!(c.squad_behind(t1).is_empty(), "{:?}", c.squad_behind(t1));
    // A row heard now is measured where he stands now.
    c.autoplay.team.mates[0].heard = Some(t1);
    assert!(!c.squad_behind(t1).is_empty(), "21 m off, not waited for");
}

#[test]
fn a_member_on_its_way_is_waited_for_and_only_one_stuck_is_fetched() {
    // Squad A's follow said "no way" between steps while it closed on him at its pace, and he
    // went back for it every second or two (live, dungeon 0x0007).
    let t0 = Instant::now();
    let mut c = working_with(&["Squad A"], 25.0);
    c.autoplay.team.mates[0].squad.lost = true;
    let mut off = 25.0;
    let mut t = t0;
    for _ in 0..10 {
        squad_off(&mut c, off);
        c.autoplay_escort_job(t);
        let stage = &c.autoplay.job.as_ref().unwrap().stage;
        assert_eq!(*stage, JobStage::Work, "fetched {off:.2} m off, closing");
        off -= 0.75;
        t += Duration::from_millis(500);
    }
    // It stops gaining: stuck once STUCK_FOR passes without a metre, and fetched.
    let stood = t;
    while t < stood + STUCK_FOR + Duration::from_secs(1) {
        c.autoplay_escort_job(t);
        t += Duration::from_millis(500);
    }
    assert_eq!(
        c.autoplay.job.as_ref().unwrap().stage,
        JobStage::Fetch {
            who: "Squad A".into()
        }
    );
}

#[test]
fn a_squad_sworn_in_the_roster_lets_him_hunt_alone_and_gathers_for_a_job_due() {
    // A process started again: the squad swore the night before, the fealty roster says so, and
    // the server has said nothing of an allegiance (ACE answers only an update request).
    let (first, _) = two_timed();
    let now = Instant::now();
    let member = |sworn: bool| {
        let mut m = testkit::character_of_level(testkit::no_data(), 5);
        let team = &mut m.autoplay.config.team;
        team.enabled = true;
        team.follow = true;
        team.lead = false;
        let mut escort = testkit::mate(0x5000_0001, "Blargerton");
        escort.role = Role::Escort;
        escort.leader = true;
        escort.leads = true;
        m.autoplay.team = testkit::view_of(vec![escort]);
        m.autoplay.roster_sworn = sworn;
        assert!(m.world.allegiance.is_none());
        m.squad_word()
    };
    assert!(!member(false).sworn);
    let word = member(true);
    assert!(word.sworn, "sworn by the roster");
    // The escort parked at the stone, both members beside him saying so.
    let mut c = escort_of(&["Squad A", "Squad B"]);
    for m in &mut c.autoplay.team.mates {
        m.squad = word.clone();
    }
    let me = c.my_position().unwrap();
    c.autoplay.job = Some(EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage: JobStage::Park {
            cell: 0xA9B4_0019,
            at: me,
        },
    });
    assert!(!c.escort_due(now), "he hunts alone");
    c.autoplay.config.team.jobs = vec![first.clone()];
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert_eq!(job.quest, first);
    assert!(matches!(job.stage, JobStage::Gather { .. }), "{job:?}");
}

#[test]
fn an_escort_taking_the_squad_on_is_on_its_way_with_or_without_a_journey() {
    // The loot row reads `on_its_way`; read off the journey alone, a body beside the road and the
    // escort row took turns every tick, each putting the other's walk down.
    let mut c = working_with(&["A"], 3.0);
    let me = c.my_position().unwrap();
    c.autoplay.team.mates[0].squad.errand = Some(JobPlace {
        cell: 0xA9B3_0001,
        at: me + Vec3::new(0.0, -300.0, 0.0),
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
        hide: false,
    });
    assert!(!c.traveling());
    assert!(
        c.on_its_way(),
        "short of the errand with no journey, not on its way"
    );
    c.autoplay.team.mates[0].squad.errand.as_mut().unwrap().at = me;
    c.autoplay.team.mates[0].squad.errand.as_mut().unwrap().cell = c.player.as_ref().unwrap().cell;
    assert!(!c.on_its_way(), "at the errand, still on its way");
}

#[test]
fn an_escort_at_its_source_hands_no_tick_to_a_fight_it_will_not_pick() {
    // Below the Tamian note a creature in sight but no job's made him stand aside for the fight
    // row, which picked nothing: he stood at the landblock line, walking a step each way.
    let now = Instant::now();
    let mut c = working_with(&["Squad A"], 3.0);
    let me = c.my_position().unwrap();
    let cell = c.player.as_ref().unwrap().cell;
    c.autoplay.team.mates[0].squad.errand = Some(JobPlace {
        cell,
        at: me + Vec3::new(0.0, 90.0, 0.0),
        hunt: Vec::new(),
        hand_in: false,
        corpse: false,
        hide: false,
    });
    testkit::standing_by(&mut c, 0x8000_0002, "Warlock of the Blood", 25.0);
    assert!(c.is_at_source());
    c.a_fight_in_sight(now);
    assert!(c.autoplay.nearest_fight.is_some(), "a fight in sight");
    assert!(
        c.escort_due(now),
        "handed to a fight row that picks nothing"
    );
    // The job's own creature is the fight row's.
    c.autoplay.team.mates[0].squad.errand.as_mut().unwrap().hunt = vec![8592];
    c.a_fight_in_sight(now);
    assert!(!c.escort_due(now), "the source's creature left to him");
}

#[test]
fn a_job_due_gathers_the_squad_where_it_stands_not_at_a_stone_it_is_not_at() {
    // After a restart he parked at the stone nearest and the squad, together beside him, was
    // walked 2.6 km to it before the job.
    let (first, _) = two_timed();
    let now = Instant::now();
    let mut c = escort_of(&["Squad A", "Squad B"]);
    let me = c.my_position().unwrap();
    let stone = me + Vec3::new(0.0, 2600.0, 0.0);
    c.autoplay.job = Some(EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage: JobStage::Park {
            cell: 0xA9B4_0019,
            at: stone,
        },
    });
    c.autoplay.config.team.jobs = vec![first];
    c.autoplay_escort_job(now);
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    let JobStage::Gather { at, .. } = stage else {
        panic!("{stage:?}");
    };
    assert!(at.distance(me) < 20.0, "gathered at the stone {stage:?}");
}

#[test]
fn an_escort_dead_on_a_job_goes_back_to_the_squad_which_holds_where_it_is() {
    // The user (2026-11-23): the squad holds where it is till he is within 20 m again.
    let now = Instant::now();
    let mut c = working_with(&["Squad A"], 3.0);
    c.autoplay_escort_job(now);
    assert!(!c.autoplay.escort_returning);
    // An Endurance to draw a maximum from, then health at zero.
    c.world.stats.name = "Blargerton".into();
    c.world.stats.attributes[1].base = 100;
    c.world.stats.vitals[0].current = 0;
    assert!(c.is_dead(), "not dead");
    c.autoplay_escort_job(now);
    assert!(c.autoplay.escort_returning, "dead on a job");
    // Up at his lifestone, 300 m off: still on his way back, and the squad not waited for.
    c.world.stats.vitals[0].current = 50;
    squad_off(&mut c, 300.0);
    c.autoplay_escort_job(now);
    assert!(c.autoplay.escort_returning, "300 m off");
    c.autoplay_escort(now);
    assert!(
        !c.autoplay.status.contains("waiting"),
        "{}",
        c.autoplay.status
    );
    squad_off(&mut c, 10.0);
    c.autoplay_escort_job(now);
    assert!(!c.autoplay.escort_returning, "back with them");
}

#[test]
fn an_escort_names_the_first_of_his_squad_by_name_to_found_its_fellowship() {
    // Levels heard, and none he shares XP with: the squad's own.
    let mut c = escort_of(&["Squad B", "Squad A"]);
    (c.autoplay.team.mates.iter_mut()).for_each(|m| m.squad.level = 5);
    assert_eq!(c.squad_word().founder.as_deref(), Some("Squad A"));
}

#[test]
fn a_squad_gathers_where_most_stand() {
    // Live, a job gathered at Squad A's spot: 2.5 km from him and the six above the errand beside
    // him, who walked there through Champions of the Blood.
    let me = Vec3::new(1000.0, 1000.0, 20.0);
    let mine = ac_world::Place {
        at: me,
        cell: 0xA953_001D,
    };
    let far = me + Vec3::new(-800.0, 2400.0, 0.0);
    let mate = |guid: u32, name: &str, at: Vec3| {
        let mut m = testkit::mate(guid, name);
        m.world = at;
        m.cell = 0xA260_002B;
        m
    };
    let mut squad = vec![
        mate(0x5000_0002, "Squad A", far),
        mate(0x5000_0003, "Squad B", far + Vec3::new(2.0, 0.0, 0.0)),
        mate(0x5000_0004, "Squad C", me + Vec3::new(5.0, 0.0, 0.0)),
        mate(
            0x5000_0005,
            "Squad D",
            me + Vec3::new(0.0, 5.0, crate::autoplay::team::hover::HOVER_ABOVE),
        ),
    ];
    squad[3].squad.hovering = true;
    assert_eq!(gather_spot(mine, &squad, None).at, me, "him, C and D above");
    // Most elsewhere, without him: there, on the ground.
    squad[3].world = far + Vec3::new(0.0, 3.0, 0.0);
    squad[3].squad.hovering = false;
    assert_eq!(gather_spot(mine, &squad, None).at, far);
    // A tie: his own spot.
    squad[3].world = me;
    squad[0].world = far + Vec3::new(0.0, 50.0, 0.0);
    assert_eq!(gather_spot(mine, &squad, None).at, me);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_gathered_squad_sets_off_only_with_his_protections_up() {
    // Live, he set off with the squad buff naked and cast on them on the road, stopping each time.
    let now = Instant::now();
    let (mut c, known) = testkit::a_caster_knowing(now, &["Armor Other I"]);
    for v in c.world.stats.vitals.iter_mut() {
        v.base = 200;
        v.current = 200;
    }
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    let me = c.my_position().unwrap();
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.squad.sworn = true;
    a.world = me + Vec3::new(3.0, 0.0, 0.0);
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    let cell = c.player.as_ref().unwrap().cell;
    c.autoplay.job = Some(EscortJob {
        quest: "sword".into(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Gather { cell, at: me },
    });
    let category = (c.assets.spell_table().unwrap().get(known[0]).unwrap()).category;
    c.autoplay_escort_job(now);
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert!(
        matches!(stage, JobStage::Gather { .. }),
        "set off: {stage:?}"
    );
    let lead = c.autoplay.config.buffs.top_up_within;
    c.autoplay.team.mates[0].squad.buffs = vec![(category, lead + 60.0)];
    c.autoplay_escort_job(now);
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert_eq!(*stage, JobStage::Work, "protected, still gathering");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_escort_goes_up_to_a_gathering_spot_in_the_air_and_the_squad_is_gathered() {
    // Live 2026-11-27: he walked to the ground under a spot 110 m up, where two of the squad
    // waited, and planned the walk there again every tick, "arrived" each time, never at it.
    let (first, _) = two_timed();
    let mut c = testkit::standing_in_the_field(120, 0xA9B4_0019, Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    team.jobs = Vec::new();
    let me = c.my_position().unwrap();
    let spot = me + Vec3::new(1.0, 0.0, 110.0);
    let mut a = testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = spot;
    a.cell = 0xA9B4_0019;
    a.squad.sworn = true;
    c.autoplay.team = testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: first,
        squad: vec!["Squad A".to_string()],
        stage: JobStage::Gather {
            cell: 0xA9B4_0019,
            at: spot,
        },
    });
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    for _ in 0..30 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
    }
    let at = c.my_position().unwrap();
    let stage = &c.autoplay.job.as_ref().unwrap().stage;
    assert_eq!(*stage, JobStage::Work, "from {me} to {at}, the spot {spot}");
}

#[test]
fn an_escort_back_with_the_member_he_came_to_stops_returning_though_another_holds_apart() {
    // Each holds where it is, so all were never within 20 m of him at once: back from a death he
    // stood by the first for good, the rest holding (review 2026-12-07).
    let now = Instant::now();
    let mut c = working_with(&["Squad A", "Squad B"], 3.0);
    c.world.stats.name = "Blargerton".into();
    c.world.stats.attributes[1].base = 100;
    c.world.stats.vitals[0].current = 0;
    c.autoplay_escort_job(now);
    assert!(c.autoplay.escort_returning, "dead on a job");
    c.world.stats.vitals[0].current = 50;
    let me = c.my_position().unwrap();
    c.autoplay.team.mates[1].world = me + Vec3::new(200.0, 0.0, 0.0);
    c.autoplay_escort_job(now);
    assert!(!c.autoplay.escort_returning, "beside A, B 200 m off");
}

#[test]
fn an_escort_whose_squad_all_hovers_has_none_to_go_back_to() {
    let now = Instant::now();
    let mut c = working_with(&["Squad A"], 300.0);
    c.world.stats.name = "Blargerton".into();
    c.world.stats.attributes[1].base = 100;
    c.world.stats.vitals[0].current = 0;
    c.autoplay_escort_job(now);
    c.world.stats.vitals[0].current = 50;
    c.autoplay.team.mates[0].squad.hovering = true;
    c.autoplay_escort_job(now);
    assert!(!c.autoplay.escort_returning, "one hovering 300 m off");
}

#[test]
fn a_body_on_the_landblock_he_stands_on_is_led_to_before_one_elsewhere() {
    // Live: led by name alone, he flew between two spots 100 m apart once per member.
    let body = |cell: u32| JobPlace {
        cell,
        corpse: true,
        ..Default::default()
    };
    let (here, there) = (body(0x5A9C_0032), body(0x5B9C_0011));
    let errands = [("G", &there), ("H", &here)];
    assert_eq!(errand_of(&errands, 0x5A9C_0001), Some(&here));
    assert_eq!(errand_of(&errands, 0xA9B4_0019), Some(&there), "by name");
}
