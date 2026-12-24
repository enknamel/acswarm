use std::time::{Duration, Instant};

use glam::Vec3;

use super::*;
use crate::autoplay::team::escort::{EscortJob, JobPlace, SquadWord};
use crate::autoplay::Duty;
use crate::hunt::{HuntArea, Shape};
use crate::testkit;

/// The Holtburg field, where the escort stands on the map.
const HOLTBURG: u32 = 0xA9B4_0019;

/// A dungeon ground a portal outdoors leads into, which lets a level 1 in.
fn open_dungeon() -> u32 {
    let open = |g: &&ac_world::hunting::Ground| {
        g.is_dungeon()
            && ac_world::quest_chain::can_enter(g.landblock, 1, &[])
            && crate::hunt::entrance(g.landblock << 16, glam::Vec2::ZERO).is_some()
    };
    let ground = ac_world::hunting::all().iter().find(open);
    ground.expect("no open dungeon in the data").landblock << 16
}

fn dungeon_area(block: u32) -> HuntArea {
    HuntArea {
        name: "his dungeon".into(),
        shape: Shape::Dungeon {
            landblock: block,
            rooms: Vec::new(),
        },
    }
}

/// An escort parked with no job to take, his stone 500 m off, a sworn squad of two on the board.
fn parked_escort() -> Client {
    let mut c = testkit::character_of_level(testkit::no_data(), 120);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = "Blargerton".into();
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = Role::Escort;
    team.lead = true;
    team.jobs = Vec::new();
    let me = c.my_position().expect("on its feet");
    let member = |guid: u32, name: &str| {
        let mut m = testkit::mate(guid, name);
        m.following = true;
        m.health = 1.0;
        m.world = me;
        m.squad.sworn = true;
        m.squad.level = 60;
        m
    };
    c.autoplay.team = testkit::view_of(vec![
        member(0x5000_0002, "Squad A"),
        member(0x5000_0003, "Squad B"),
    ]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into(), "Squad B".into()],
        stage: JobStage::Park {
            cell: HOLTBURG,
            at: me + Vec3::X * 500.0,
        },
    });
    c
}

fn orders(c: &Client) -> Vec<Assignment> {
    c.assignments().into_iter().map(|(_, a)| a).collect()
}

#[test]
fn a_hide_spot_is_past_the_widest_creature_awareness_from_every_point_of_the_dungeon() {
    // ACE notices a player within a creature's awareness, 75 m at most, in 3D
    // (Monster_Awareness.cs:288, 382): past that of every room, nothing in one starts on it.
    let (lo, hi) = (Vec3::new(10.0, -70.0, -48.0), Vec3::new(150.0, 96.0, 6.0));
    let spot = hide_spot(lo, hi);
    let nearest = spot.clamp(lo, hi);
    assert!(spot.distance(nearest) > 75.0, "{spot} from {nearest}");
    assert!(
        spot.z > hi.z,
        "hidden under it: a flight down sets down on each floor"
    );
    assert!((lo.x..=hi.x).contains(&spot.x) && (lo.y..=hi.y).contains(&spot.y));
}

/// The way into the dungeon of `block`, as a member outside it says it.
fn way_in(block: u32) -> JobPlace {
    let portal = crate::hunt::entrance(block, glam::Vec2::ZERO).expect("no way in");
    JobPlace {
        cell: portal.from_cell,
        at: portal.from,
        hide: true,
        ..Default::default()
    }
}

#[test]
fn a_parked_escort_hunting_a_dungeon_has_his_squad_in_it_hide_and_hunts_on() {
    // The user (2026-12-17): the squad hides outside the dungeon's bounds while the escort hunts
    // normally. He does not go back to the stone for one hidden in it.
    let block = open_dungeon();
    let now = Instant::now();
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    for m in &mut c.autoplay.team.mates {
        m.cell = block | 0x0120;
    }
    c.autoplay_escort_job(now);
    let hide = Assignment::Hide { cell: block };
    assert_eq!(orders(&c), vec![hide.clone(), hide], "{:?}", c.autoplay.job);
    assert!(!c.escort_due(now), "he went back to the stone for them");
    assert_eq!(c.duty(now), Duty::Free, "he hunts as one alone");
    // A quest's job due leaves Park: the order ends with it.
    let me = c.my_position().unwrap();
    for m in &mut c.autoplay.team.mates {
        m.cell = HOLTBURG;
    }
    let job = c.autoplay.job.as_mut().unwrap();
    job.quest = "a quest".into();
    job.stage = JobStage::Gather {
        cell: HOLTBURG,
        at: me,
    };
    c.autoplay_escort_job(now);
    assert_eq!(c.autoplay.job.as_ref().unwrap().stage, JobStage::Work);
    assert_eq!(c.squad_hide(), None, "hidden on a job");
}

#[test]
fn a_member_outside_his_dungeon_is_stood_at_the_stone() {
    // Live 2026-12-19: every session dropped; logged back in, hidden, each member's oath unheard
    // for a moment, all were stood at the stone and recalled out, then sent to the door alone.
    let block = open_dungeon();
    let now = Instant::now();
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    c.autoplay.team.mates[0].cell = block | 0x0120;
    c.autoplay.team.mates[0].squad.sworn = false;
    c.autoplay.team.mates[0].squad.level = 0;
    c.autoplay_escort_job(now);
    let said = orders(&c);
    assert_eq!(said[0], Assignment::Hide { cell: block }, "recalled out");
    assert!(
        matches!(said[1], Assignment::Stand { .. }),
        "sent to the dungeon alone: {:?}",
        said[1]
    );
    assert!(c.escort_due(now), "he hunts on with one out of hiding");
}

#[test]
fn a_member_out_of_hiding_is_gathered_buffed_and_led_in() {
    // The user (2026-12-19): one not safely parked travels buffed, with him, never alone.
    let block = open_dungeon();
    let now = Instant::now();
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    c.autoplay.team.mates[0].cell = block | 0x0120;
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_word().hide, Some(block), "he names no dungeon");
    // Hearing it, the one outside says its way in.
    c.autoplay.team.mates[1].squad.errand = Some(way_in(block));
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert!(matches!(job.stage, JobStage::Gather { .. }), "{job:?}");
    let said = orders(&c);
    assert_eq!(said[0], Assignment::Hide { cell: block }, "the hidden one");
    assert!(
        matches!(said[1], Assignment::Gather { .. }),
        "{:?}",
        said[1]
    );
    // Beside him with his protections up, it is led to the way in and hovers over it.
    c.autoplay_escort_job(now);
    assert_eq!(c.autoplay.job.as_ref().unwrap().stage, JobStage::Work);
    assert_eq!(c.job_errand(), Some(way_in(block)));
    let said = orders(&c);
    assert_eq!(said[0], Assignment::Hide { cell: block });
    let hover = Assignment::Hover {
        errand: way_in(block),
    };
    assert_eq!(said[1], hover);
    assert!(c.squad_behind(now).iter().all(|s| s.name != "Squad A"));
    // In, it hides: the job is done and he hunts on.
    let bound = ac_world::Position::new_flat(HOLTBURG, Vec3::new(84.0, 7.1, 94.0));
    let kind = ac_world::recalls::position_type::SANCTUARY;
    c.world.stats.set_recall_position(kind, bound);
    c.autoplay.team.mates[1].cell = block | 0x0120;
    c.autoplay.team.mates[1].squad.errand = None;
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert!(matches!(job.stage, JobStage::Park { .. }), "{job:?}");
    let hide = Assignment::Hide { cell: block };
    assert_eq!(orders(&c), vec![hide.clone(), hide]);
    assert!(!c.escort_due(now), "he went back to the stone");
}

#[test]
fn a_squad_waits_in_town_when_told_to_or_on_open_ground_or_unsworn_or_flying_is_refused() {
    let block = open_dungeon();
    let now = Instant::now();
    let stands = |c: &Client| (orders(c).iter()).all(|a| matches!(a, Assignment::Stand { .. }));
    // The setting: wait in town.
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    c.autoplay.config.team.while_hunting = SquadIdle::WaitInTown;
    c.autoplay_escort_job(now);
    assert!(stands(&c), "{:?}", orders(&c));
    assert!(
        c.escort_due(now),
        "he stays at the stone till they stand there"
    );
    // Open ground: as ever.
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(HuntArea {
        name: "a field".into(),
        shape: Shape::Outline {
            points: vec![[0.0, 0.0], [50.0, 0.0], [0.0, 50.0]],
        },
    });
    c.autoplay_escort_job(now);
    assert!(stands(&c), "{:?}", orders(&c));
    // One not sworn: the oath is sent from beside the patron, at the stone.
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    c.autoplay.team.mates[1].squad.sworn = false;
    c.autoplay_escort_job(now);
    assert!(stands(&c), "{:?}", orders(&c));
    // Flying not allowed: nowhere to hide.
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    c.autoplay_escort_job(now);
    assert!(stands(&c), "{:?}", orders(&c));
}

#[test]
fn a_hunting_area_changed_on_the_job_leading_the_squad_in_moves_the_hide_with_it() {
    // Blargerton's area set to the Singularity Bore while he led the squad back in: his area
    // reads as none on a job, so the squad was led on to the Tusker Barracks he had left.
    let mut open = ac_world::hunting::all().iter().filter(|g| {
        g.is_dungeon()
            && ac_world::quest_chain::can_enter(g.landblock, 1, &[])
            && crate::hunt::entrance(g.landblock << 16, glam::Vec2::ZERO).is_some()
    });
    let (was, now_at) = (
        open.next().unwrap(),
        open.next().expect("two open dungeons"),
    );
    let (was, now_at) = (was.landblock << 16, now_at.landblock << 16);
    let now = Instant::now();
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(was));
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_hide(), Some(was));
    // The questless job that leads them in, on its road.
    c.autoplay.job.as_mut().unwrap().stage = JobStage::Work;
    c.autoplay.config.fight.area = Some(dungeon_area(now_at));
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_hide(), Some(now_at), "still led to the old one");
}

#[test]
fn a_dungeon_whose_portal_keeps_one_member_out_hides_none_of_the_squad() {
    // By the game's rules (`quest_chain::can_enter`): the order is one for all.
    let kept_out = |g: &&ac_world::hunting::Ground| {
        let lb = g.landblock;
        g.is_dungeon()
            && crate::hunt::entrance(lb << 16, glam::Vec2::ZERO).is_some()
            && !ac_world::quest_chain::can_enter(lb, 1, &[])
            && ac_world::quest_chain::can_enter(lb, 60, &[])
    };
    let ground = ac_world::hunting::all().iter().find(kept_out);
    let block = ground
        .expect("no level-gated dungeon in the data")
        .landblock
        << 16;
    let now = Instant::now();
    let mut c = parked_escort();
    c.autoplay.config.fight.area = Some(dungeon_area(block));
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_hide(), Some(block), "both at 60 are let in");
    c.autoplay.team.mates[1].squad.level = 1;
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_hide(), None, "Squad B, level 1, is kept out");
    assert!(matches!(orders(&c)[0], Assignment::Stand { .. }));
}

#[test]
fn a_squad_stays_hidden_between_his_grounds_and_leaves_once_he_hunts_open_ground() {
    // Dead or between grounds he has none chosen: the squad is not walked to town and back.
    let block = open_dungeon();
    let now = Instant::now();
    let mut c = parked_escort();
    c.autoplay.growth.hunting_at = Some(block >> 16);
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_hide(), Some(block), "his ground is a dungeon");
    c.autoplay.growth.hunting_at = None;
    c.autoplay_escort_job(now);
    assert_eq!(
        c.squad_hide(),
        Some(block),
        "no ground chosen: the last stands"
    );
    let field = (ac_world::hunting::all().iter()).find(|g| !g.is_dungeon());
    c.autoplay.growth.hunting_at = Some(field.expect("no open ground").landblock);
    c.autoplay_escort_job(now);
    assert_eq!(c.squad_hide(), None, "he hunts open ground now");
}

/// A squad member of level 60 at `local` in `cell`, its escort parked and ordering it to hide in
/// the dungeon of `block`.
fn ordered_to_hide(mut c: Client, block: u32) -> Client {
    c.world.stats.name = "Squad A".into();
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    let me = c.my_position().expect("on its feet");
    let mut him = testkit::mate(0x5000_0001, "Blargerton");
    him.leader = true;
    him.leads = true;
    him.health = 1.0;
    him.role = Role::Escort;
    him.world = me + Vec3::X * 300.0;
    him.cell = HOLTBURG;
    him.squad.job = Some(EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into()],
        stage: JobStage::Park {
            cell: HOLTBURG,
            at: him.world,
        },
    });
    him.squad.assigned = vec![("Squad A".into(), Assignment::Hide { cell: block })];
    him.squad.hide = Some(block);
    c.autoplay.team = testkit::view_of(vec![him]);
    c
}

#[test]
fn a_member_outside_the_dungeon_says_its_way_in_as_its_errand_and_goes_in_only_when_sent() {
    let block = open_dungeon();
    let mut c = testkit::character_of_level(testkit::no_data(), 60);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    let mut c = ordered_to_hide(c, block);
    let stone = c.autoplay.team.mates[0].world;
    let stand = Assignment::Stand {
        cell: HOLTBURG,
        at: stone,
    };
    c.autoplay.team.mates[0].squad.assigned = vec![("Squad A".into(), stand)];
    let errand = c.errand().expect("no errand said");
    assert!(errand.hide, "{errand:?}");
    let portal = crate::hunt::entrance(block, c.my_position().unwrap().truncate()).unwrap();
    assert_eq!((errand.cell, errand.at), (portal.from_cell, portal.from));
    let now = Instant::now();
    c.tick_autoplay(now);
    assert!(
        !c.autoplay.status.contains(&portal.name),
        "set off alone: {}",
        c.autoplay.status
    );
    assert_eq!(c.squad_hideout(), None);
    // Sent down to it by him, the way in is taken; no pursuit's errand, it is not released.
    let sent = Assignment::Errand { errand };
    c.autoplay.team.mates[0].squad.assigned = vec![("Squad A".into(), sent)];
    assert_eq!(c.squad_hideout(), Some(block));
    assert!(!c.is_released());
    c.tick_autoplay(now);
    let said = c.autoplay.status.clone();
    assert!(said.contains(&portal.name), "{said}");
}

#[test]
fn a_member_ordered_to_hide_outside_its_dungeon_waits_to_be_led_in_on_the_follow_rows_alone() {
    // Live 2026-12-20: put at the lifestone by a login, under his word to hide from before it,
    // a member set off for the Tusker Barracks alone for nine seconds.
    let block = open_dungeon();
    let mut c = testkit::character_of_level(testkit::no_data(), 60);
    testkit::stand(&mut c, HOLTBURG, Vec3::new(84.0, 84.0, 94.0));
    let mut c = ordered_to_hide(c, block);
    let now = Instant::now();
    assert_eq!(c.duty(now), Duty::MemberFollowing);
    assert!(!c.duty(now).allows("town run"), "a town run from hiding");
    assert!(c.is_job_flown_high(), "its way there is flown high");
    c.tick_autoplay(now);
    let portal = crate::hunt::entrance(block, c.my_position().unwrap().truncate()).unwrap();
    let said = c.autoplay.status.clone();
    assert_eq!(c.autoplay.step, Some("catch up"), "{said}");
    assert!(!said.contains(&portal.name), "set off alone: {said}");
    assert!(said.contains("to lead it in"), "{said}");
    assert!(!c.is_walking() && !c.traveling(), "it moved: {said}");
    // Told to stand again (a job, the setting): the stone, as ever.
    let stone = c.autoplay.team.mates[0].world;
    c.autoplay.team.mates[0].squad.assigned = vec![(
        "Squad A".into(),
        Assignment::Stand {
            cell: HOLTBURG,
            at: stone,
        },
    )];
    assert_eq!(c.duty(now), Duty::MemberStanding);
    assert_eq!(c.squad_hideout(), None);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_member_in_the_dungeon_flies_up_out_past_its_bounds_and_holds_there_in_a_cell_of_it() {
    // The whole loop, autoplay and body at 20 Hz: up through the ceiling and held, still indoors
    // in the dungeon's landblock as the server reads its cell (Fellowship.cs:650-655).
    let block = 0x01F6_0000;
    let c = testkit::standing_in_the_field(60, 0x01F6_01FA, Vec3::new(91.0, -60.0, -6.0));
    let mut c = ordered_to_hide(c, block);
    let assets = c.assets.clone();
    let world = (c.player.as_mut().unwrap())
        .collision(&assets, block)
        .expect("the dungeon's collision");
    assert!(world.dungeon, "0x01F6 is no dungeon block");
    let (lo, hi) = world.bounds().expect("its bounds");
    let spot = hide_spot(lo, hi);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    let mut hidden = None;
    for tick in 0..400 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        let at = c.my_position().unwrap();
        if reached(at, spot, crate::travel::ARRIVE) && hidden.is_none() {
            hidden = Some(tick);
        }
        // Held: a minute on, it has not moved off.
        if hidden.is_some_and(|t| tick > t + 60 * 20) {
            break;
        }
    }
    let at = c.my_position().unwrap();
    assert!(
        hidden.is_some(),
        "never hid: at {at}, spot {spot}, {}",
        c.autoplay.status
    );
    assert!(
        reached(at, spot, crate::travel::ARRIVE),
        "drifted to {at} from {spot}"
    );
    assert!(
        at.distance(at.clamp(lo, hi)) > 75.0,
        "{at} within reach of {lo}..{hi}"
    );
    assert!(c.noclip(), "let fall");
    let pl = c.player.as_ref().unwrap();
    assert!(
        pl.is_indoors() && pl.landblock() == block,
        "cell {:#010x}",
        pl.cell
    );
    assert!(
        c.autoplay.status.contains("hidden"),
        "{}",
        c.autoplay.status
    );
    // A job due: he gathers the squad where he stands in the dungeon, and it comes down to him.
    let him = ac_world::landblock_origin(block) + Vec3::new(91.0, -60.0, -6.0);
    let gather = JobStage::Gather {
        cell: 0x01F6_01FA,
        at: him,
    };
    let escort = &mut c.autoplay.team.mates[0];
    (escort.world, escort.cell) = (him, 0x01F6_01FA);
    escort.squad.job.as_mut().unwrap().stage = gather.clone();
    escort.squad.assigned = vec![("Squad A".into(), Assignment::of_stage(&gather))];
    for _ in 0..120 * 20 {
        now += dt;
        c.tick_autoplay(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        if reached(c.my_position().unwrap(), him, crate::travel::ARRIVE) {
            break;
        }
    }
    let at = c.my_position().unwrap();
    assert!(
        reached(at, him, crate::travel::ARRIVE),
        "still out at {at}: {}",
        c.autoplay.status
    );
    assert_eq!(c.autoplay.hide, None);
}

#[test]
fn a_hide_order_crosses_the_board_whole() {
    // A row with a number JSON cannot carry is silently unheard: the order is a landblock alone.
    let hide = Assignment::Hide { cell: 0x01F6_0000 };
    let said = serde_json::to_string(&hide).expect("said");
    assert_eq!(said, r#"{"Hide":{"cell":32899072}}"#);
    let word = SquadWord {
        assigned: vec![("Squad A".into(), hide)],
        ..Default::default()
    };
    let json = serde_json::to_string(&word).expect("said");
    assert_eq!(
        serde_json::from_str::<SquadWord>(&json).expect("heard"),
        word
    );
}

#[test]
fn the_squads_idle_order_defaults_to_hide_and_leech_and_reads_from_a_saved_config() {
    use crate::autoplay::Team;
    assert_eq!(Team::default().while_hunting, SquadIdle::HideAndLeech);
    let old: Team = serde_json::from_str(r#"{"enabled":true}"#).expect("a config saved before");
    assert_eq!(old.while_hunting, SquadIdle::HideAndLeech);
    let town: Team = serde_json::from_str(r#"{"while_hunting":"WaitInTown"}"#).expect("set");
    assert_eq!(town.while_hunting, SquadIdle::WaitInTown);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_hidden_member_told_to_stand_in_town_flies_back_in_to_the_dungeons_way_out() {
    // The order ended (the setting, open ground, a halt): its journey to the stone is planned
    // from past the bounds, and it flies to the portal out.
    let block = 0x01F6_0000;
    let c = testkit::standing_in_the_field(60, 0x01F6_01FA, Vec3::new(91.0, -60.0, -6.0));
    let mut c = ordered_to_hide(c, block);
    let mut now = Instant::now();
    let dt = Duration::from_millis(50);
    let mut run = |c: &mut Client, secs: u32| {
        for _ in 0..secs * 20 {
            now += dt;
            c.tick_autoplay(now);
            c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        }
    };
    run(&mut c, 30);
    assert!(c.autoplay.hide.is_some(), "{}", c.autoplay.status);
    let stone = ac_world::landblock_origin(HOLTBURG) + Vec3::new(84.0, 84.0, 94.0);
    let stand = Assignment::Stand {
        cell: HOLTBURG,
        at: stone,
    };
    c.autoplay.team.mates[0].squad.assigned = vec![("Squad A".into(), stand)];
    run(&mut c, 15);
    let at = c.my_position().unwrap();
    let Some(ac_world::trip::Step::Portal { mouth, .. }) = c.travel_step().cloned() else {
        panic!("no way out planned: {}", c.autoplay.status);
    };
    assert!(
        mouth.at.distance(at) < 5.0,
        "at {at}, the way out at {}",
        mouth.at
    );
    assert_eq!(c.autoplay.hide, None);
}

#[test]
fn a_squad_member_with_no_lifestone_learnt_recalls_to_its_escorts() {
    // Squad B and D to I, live: no lifestone on file, so five portals unbuffed to the gathering
    // where Squad C, its own learnt, typed /lifestone.
    let block = open_dungeon();
    let mut c = ordered_to_hide(testkit::standing_at(block | 0x0120, Vec3::ZERO), block);
    assert!(c.free_recalls().is_empty(), "his is not read yet");
    // What he shows a follower of himself (`Client::live`): his own, learnt.
    let mut him = testkit::standing_at(HOLTBURG, Vec3::ZERO);
    let kind = ac_world::recalls::position_type::SANCTUARY;
    let bound = ac_world::object::Position::new_flat(HOLTBURG, Vec3::new(84.0, 7.1, 94.0));
    him.world.stats.set_recall_position(kind, bound);
    let stone = him.live(true).stone.expect("his stone is not shown");
    c.autoplay.team.mates[0].live = Some(crate::autoplay::team::view::Live {
        stone: Some(stone),
        ..Default::default()
    });
    let free = c.free_recalls();
    assert_eq!(free.len(), 1, "{free:?}");
    assert_eq!(free[0].exit, stone);
    // Its own, once learnt, is the one.
    let own = ac_world::object::Position::new_flat(block | 0x0120, Vec3::ZERO);
    c.world.stats.set_recall_position(kind, own);
    assert_eq!(c.free_recalls()[0].exit.cell, block | 0x0120);
}

#[test]
fn a_member_at_the_gathering_takes_its_escorts_summoned_portal_into_the_dungeon() {
    // Live 2026-12-24: he summoned his tied portal at the lifestone and held it 45 s for eight
    // members standing beside him; none took the hop.
    let block = open_dungeon();
    let mut c = ordered_to_hide(
        testkit::standing_at(HOLTBURG, Vec3::new(84.0, 7.1, 94.0)),
        block,
    );
    let me = c.my_position().unwrap();
    let door = crate::hunt::entrance(block, glam::Vec2::ZERO).unwrap();
    let way_in = JobPlace {
        cell: door.from_cell,
        at: door.from,
        hide: true,
        ..Default::default()
    };
    let exit = ac_world::Place {
        at: ac_world::landblock_origin(block) + Vec3::new(10.0, -10.0, 0.0),
        cell: block | 0x0120,
    };
    let hop = ac_world::trip::Step::Recall {
        spell: 157,
        name: "Summon Primary Portal I".into(),
        exit,
    };
    use crate::autoplay::team::view::Live;
    let mut now = Instant::now();
    let mut follow = |c: &mut Client| {
        for _ in 0..5 {
            now += std::time::Duration::from_millis(100);
            c.autoplay_follow(now, true);
            c.autoplay_follow(now, false);
        }
    };
    // Sent to the gathering it stands at, while he is far off and recalls to it.
    let gather = Assignment::Gather {
        cell: HOLTBURG,
        at: me,
    };
    let sending = ac_world::trip::Step::Recall {
        spell: ac_world::recalls::spell::LIFESTONE_SENDING,
        name: "Lifestone Sending".into(),
        exit: ac_world::Place {
            at: me,
            cell: HOLTBURG,
        },
    };
    let him = &mut c.autoplay.team.mates[0];
    him.world = me + Vec3::X * 9000.0;
    him.squad.job.as_mut().unwrap().stage = JobStage::Gather {
        cell: HOLTBURG,
        at: me,
    };
    him.squad.assigned = vec![("Squad A".into(), gather)];
    him.live = Some(Live {
        hop: Some(sending),
        ..Default::default()
    });
    follow(&mut c);
    let him = &mut c.autoplay.team.mates[0];
    him.world = me + Vec3::X * 3.0;
    him.live = Some(Live {
        teleported_at: Some(Instant::now()),
        ..Default::default()
    });
    follow(&mut c);
    // Gathered: the job's road, begun with his summon.
    let him = &mut c.autoplay.team.mates[0];
    him.squad.job.as_mut().unwrap().stage = JobStage::Work;
    him.squad.assigned = vec![("Squad A".into(), Assignment::Hover { errand: way_in })];
    him.live.as_mut().unwrap().hop = Some(hop.clone());
    follow(&mut c);
    let step = c.travel_trip().map(|t| t.steps[0].clone());
    assert_eq!(step, Some(hop), "{}", c.autoplay.status);
}

#[test]
fn a_member_hovering_over_its_escort_on_the_road_takes_his_summoned_portal() {
    // Live 2026-12-24 at Danby's Outpost: he summoned beside the bodies just done, the squad 80 m
    // over him; each hovered on over him till he was through, then took the hop with no portal.
    let block = open_dungeon();
    let mut c = ordered_to_hide(
        testkit::standing_at(HOLTBURG, Vec3::new(84.0, 84.0, 174.0)),
        block,
    );
    let limits = c.movement_rules.limits();
    c.player.as_mut().unwrap().set_limits(limits);
    assert!(c.set_noclip(true), "flying");
    assert!(c.flies_freely(), "the fixture cannot fly");
    let me = c.my_position().unwrap();
    let door = crate::hunt::entrance(block, glam::Vec2::ZERO).unwrap();
    let way_in = JobPlace {
        cell: door.from_cell,
        at: door.from,
        hide: true,
        ..Default::default()
    };
    let hop = ac_world::trip::Step::Recall {
        spell: 157,
        name: "Summon Primary Portal I".into(),
        exit: ac_world::Place {
            at: ac_world::landblock_origin(block) + Vec3::new(10.0, -10.0, 0.0),
            cell: block | 0x0120,
        },
    };
    let him = &mut c.autoplay.team.mates[0];
    him.world = me - Vec3::Z * 80.0;
    him.squad.job.as_mut().unwrap().stage = JobStage::Work;
    him.squad.assigned = vec![("Squad A".into(), Assignment::Hover { errand: way_in })];
    him.live = Some(crate::autoplay::team::view::Live {
        hop: Some(hop.clone()),
        ..Default::default()
    });
    let mut now = Instant::now();
    for _ in 0..5 {
        now += std::time::Duration::from_millis(100);
        c.autoplay_follow(now, true);
        c.autoplay_follow(now, false);
    }
    let step = c.travel_trip().map(|t| t.steps[0].clone());
    assert_eq!(step, Some(hop), "{}", c.autoplay.status);
}
