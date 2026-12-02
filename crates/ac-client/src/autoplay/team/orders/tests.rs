use std::time::{Duration, Instant};

use super::*;
use crate::autoplay::CLAIM_SETTLE;
use crate::testkit::{looter, view_of};

#[test]
fn a_body_the_plan_deals_is_the_dealt_ones_while_the_plan_is_fresh_and_from_the_leader() {
    use crate::plan::{Order, Plan, ORDERS_LAST};
    let t0 = Instant::now();
    let (body, at) = (0x8000_0001, glam::Vec3::ZERO);
    let (me, other) = (2, 3);
    let mut ap = Autoplay::default();
    ap.config.enabled = true;
    ap.config.team.enabled = true;
    let mut leader = looter(1, at, None, Duration::ZERO);
    leader.leader = true;
    ap.team = view_of(vec![leader, looter(other, at, None, Duration::ZERO)]);
    ap.team.me = Some(looter(me, at, None, Duration::ZERO));
    ap.corpse_seen.mark(body, t0);
    let plan = |to: u32| {
        let mut p = Plan {
            leader: "Bryn01".into(),
            ..Default::default()
        };
        p.orders.insert(
            to,
            Order {
                target: None,
                body: Some(body),
            },
        );
        p
    };
    // Dealt to another: left to it, and the log says whose it is.
    ap.take_orders(plan(other), t0);
    assert!(!ap.ours_to_open(body, at, me, at, t0));
    assert_eq!(ap.whose_turn(body, at, me, at, t0), Some("Bryn03"));
    // Still the other's once the turns would have let anyone free
    // take it (see `CLAIM_SETTLE`): the deal is the leader's word.
    let settled = t0 + CLAIM_SETTLE * 2;
    assert!(!ap.ours_to_open(body, at, me, at, settled));
    // Dealt to this character: its own.
    ap.take_orders(plan(me), t0);
    assert!(ap.ours_to_open(body, at, me, at, t0));
    // The leader gone quiet: the plan lapses and the turns say again.
    ap.take_orders(plan(other), t0);
    let late = t0 + ORDERS_LAST + CLAIM_SETTLE * 2;
    assert!(
        ap.ours_to_open(body, at, me, at, late),
        "a stale plan held a body"
    );
    // A plan signed by one not leading is nobody's to obey.
    let mut theirs = plan(other);
    theirs.leader = "Bryn03".into();
    ap.take_orders(theirs, late);
    assert!(ap.ours_to_open(body, at, me, at, late));
    // And a mate's standing claim on the body outranks a deal to us:
    // the deal is a plan, the claim is a body already in hand.
    ap.take_orders(plan(me), late);
    ap.team.mates[1].looting = Some(body);
    ap.team.mates[1].looting_for = Duration::from_secs(2);
    assert!(!ap.ours_to_open(body, at, me, at, late));
    // Off the team, no plan is obeyed at all.
    ap.team.mates[1].looting = None;
    ap.config.team.enabled = false;
    assert_eq!(ap.body_dealt_to(body, late), None);
}

#[test]
fn a_leader_holds_the_next_fight_for_a_body_it_dealt_to_another_while_it_lies_there() {
    use crate::plan::{Order, Plan, ORDERS_LAST};
    let t0 = Instant::now();
    let (me, other) = (1, 2);
    let (body, gone) = (0x8000_0001, 0x8000_0002);
    let mut ap = Autoplay::default();
    ap.config.enabled = true;
    ap.config.team.enabled = true;
    ap.team = view_of(vec![looter(other, glam::Vec3::ZERO, None, Duration::ZERO)]);
    ap.team.leader = true;
    ap.team.me = Some(looter(me, glam::Vec3::ZERO, None, Duration::ZERO));
    // Nothing dealt: nothing held.
    assert_eq!(ap.body_dealt_to_another(me, t0, |_| true), None);
    // A plan dealing one body to the other, one to this character.
    let mut plan = Plan {
        leader: "Bryn01".into(),
        ..Default::default()
    };
    plan.orders.insert(
        other,
        Order {
            target: None,
            body: Some(body),
        },
    );
    plan.orders.insert(
        me,
        Order {
            target: None,
            body: Some(gone),
        },
    );
    ap.planner.dealt(
        &crate::plan::Dealt {
            deals: vec![(body, other), (gone, me)],
            ..Default::default()
        },
        t0,
        DEAL_WINDOW,
    );
    ap.take_orders(plan, t0);
    assert_eq!(
        ap.body_dealt_to_another(me, t0, |_| true),
        Some((body, other)),
        "the other's body holds the leader; its own is its own to loot"
    );
    // Gone from the ground (rotted, or out of reach): nothing to hold for.
    assert_eq!(ap.body_dealt_to_another(me, t0, |g| g != body), None);
    // Said emptied by the one it went to: done with.
    ap.shut_by.insert((body, other, 0));
    assert_eq!(ap.body_dealt_to_another(me, t0, |_| true), None);
    ap.shut_by.clear();
    // A leader that has stopped planning holds nothing.
    assert_eq!(
        ap.body_dealt_to_another(me, t0 + ORDERS_LAST, |_| true),
        None
    );
}

/// The leader's own guid.
const LEADER: u32 = 0x5000_0002;

/// A level-20 character playing on its own in the Holtburg field, fighting beside a leader called
/// Verity three metres off, with focus fire on.
fn beside_the_leader() -> Client {
    beside_the_leader_over(crate::testkit::no_data())
}

/// [`beside_the_leader`] over `assets`: the game's, for a fight that walks up to swing.
fn beside_the_leader_over(assets: std::rc::Rc<ac_scene::Assets>) -> Client {
    let mut c = crate::testkit::character_of_level(assets, 20);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.focus_fire = true;
    let me = c.my_position().expect("on its feet");
    let mut leader = crate::testkit::mate(LEADER, "Verity");
    leader.leader = true;
    leader.leads = true;
    leader.world = me + glam::vec3(3.0, 0.0, 0.0);
    c.autoplay.team = view_of(vec![leader]);
    c
}

/// Verity's plan, heard at `now`, ordering this character onto `target`.
fn ordered_onto(c: &mut Client, target: u32, now: Instant) {
    use crate::plan::{Order, Plan};
    let mut plan = Plan {
        leader: "Verity".into(),
        ..Default::default()
    };
    let me = c.world.player_guid.expect("a guid");
    plan.orders.insert(
        me,
        Order {
            target: Some(target),
            body: None,
        },
    );
    c.autoplay.take_orders(plan, now);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn neither_the_order_nor_the_board_puts_a_follower_on_a_creature_it_avoids() {
    // The round-3 failure: the order's check refused the avoided creature, and the fight fell
    // straight back to the leader's own target on the board -- in focus fire the same creature --
    // asked only whether it was alive and off the road.
    let now = Instant::now();
    let mut c = beside_the_leader_over(crate::testkit::game_data());
    let avoided = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Slinker", 4.0).guid;
    let other = crate::testkit::standing_by(&mut c, 0x8000_0002, "Revenant", 8.0).guid;
    let mut cfg = c.autoplay.config.fight.clone();
    cfg.avoid = vec!["Slinker".into()];
    c.autoplay.config.fight = cfg.clone();
    c.autoplay.team.mates[0].target = Some(avoided);
    // The board alone, then the order and the board together.
    assert!(c.autoplay_fight_as(now, &cfg));
    assert_eq!(
        crate::testkit::went_for(&c),
        Some(other),
        "the board's target was taken"
    );
    let mut c2 = beside_the_leader_over(crate::testkit::game_data());
    crate::testkit::standing_by(&mut c2, avoided, "Drudge Slinker", 4.0);
    crate::testkit::standing_by(&mut c2, other, "Revenant", 8.0);
    c2.autoplay.config.fight = cfg.clone();
    c2.autoplay.team.mates[0].target = Some(avoided);
    ordered_onto(&mut c2, avoided, now);
    assert!(c2.autoplay_fight_as(now, &cfg));
    assert_eq!(
        crate::testkit::went_for(&c2),
        Some(other),
        "the ordered target was taken"
    );
    // And the order does not pull it off the fight it picked instead.
    let underground = c2.underground();
    assert!(!c2.ordered_elsewhere(other, &cfg, underground, now));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_order_outside_the_hunting_area_is_not_taken_and_dropped_each_tick() {
    // Taken, the order's creature was let go again the next tick by `fight_target_gone` (outside
    // the area), and taken again, for as long as the plan named it.
    let now = Instant::now();
    let mut c = beside_the_leader_over(crate::testkit::game_data());
    let me = c.my_position().expect("on its feet");
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "test".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![
                [me.x - 15.0, me.y - 15.0],
                [me.x + 15.0, me.y - 15.0],
                [me.x + 15.0, me.y + 15.0],
                [me.x - 15.0, me.y + 15.0],
            ],
        },
    });
    let outside = crate::testkit::standing_by(&mut c, 0x8000_0001, "Revenant", 20.0).guid;
    let inside = crate::testkit::standing_by(&mut c, 0x8000_0002, "Revenant", 6.0).guid;
    assert!(c.fight_target_gone(outside, false), "not outside the area");
    ordered_onto(&mut c, outside, now);
    c.autoplay.team.mates[0].target = Some(outside);
    let cfg = c.autoplay.config.fight.clone();
    assert!(c.autoplay_fight_as(now, &cfg));
    assert_eq!(
        crate::testkit::went_for(&c),
        Some(inside),
        "the order out there was taken"
    );
    // The fight in hand stands, tick after tick, with no swing sent at it again.
    assert!(!c.ordered_elsewhere(inside, &cfg, false, now));
    let sent = c.session.actions_sent();
    for n in 1..4 {
        let t = now + Duration::from_secs(2 * n);
        assert!(c.autoplay_fight_as(t, &cfg));
        assert_eq!(
            crate::testkit::went_for(&c),
            Some(inside),
            "let go at tick {n}"
        );
    }
    assert_eq!(c.session.actions_sent(), sent, "let go and taken again");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_creature_given_up_on_is_not_taken_again_off_the_board() {
    let now = Instant::now();
    let mut c = beside_the_leader_over(crate::testkit::game_data());
    let stuck = crate::testkit::standing_by(&mut c, 0x8000_0001, "Revenant", 4.0).guid;
    let other = crate::testkit::standing_by(&mut c, 0x8000_0002, "Revenant", 8.0).guid;
    c.autoplay.team.mates[0].target = Some(stuck);
    let cfg = c.autoplay.config.fight.clone();
    c.give_up_target(stuck, "no damage in a while", now);
    assert!(c.autoplay_fight_as(now, &cfg));
    assert_eq!(
        crate::testkit::went_for(&c),
        Some(other),
        "the given-up one was taken again"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_vitae_keeps_a_follower_off_what_it_picks_not_off_the_partys_fight() {
    // `shy_of` holds a character with high vitae off its killer when it picks. An order or the
    // board is the party's fight, and asked it too a follower stood and took its killer's blows.
    let now = Instant::now();
    let shy = |c: &mut Client| {
        c.autoplay.config.survive.vitae_above = 0.0;
        c.autoplay.recovery.killer = Some("Revenant".into());
    };
    let mut c = beside_the_leader_over(crate::testkit::game_data());
    shy(&mut c);
    let killer = crate::testkit::standing_by(&mut c, 0x8000_0001, "Revenant", 4.0);
    let cfg = c.autoplay.config.fight.clone();
    assert!(c.shy_of(&killer));
    assert!(
        !c.would_fight(&killer, &cfg, false, now),
        "alone it takes it on"
    );
    // Hitting it, and ordered onto it.
    c.autoplay.attacked_by("Revenant", Instant::now());
    ordered_onto(&mut c, killer.guid, now);
    assert!(c.autoplay_fight_as(now, &cfg));
    assert_eq!(
        crate::testkit::went_for(&c),
        Some(killer.guid),
        "no swing back at it"
    );
    // Not hitting it, on the leader's board: the party's fight all the same.
    let mut c = beside_the_leader_over(crate::testkit::game_data());
    shy(&mut c);
    crate::testkit::standing_by(&mut c, killer.guid, "Revenant", 4.0);
    c.autoplay.team.mates[0].target = Some(killer.guid);
    assert!(c.autoplay_fight_as(now, &cfg));
    assert_eq!(
        crate::testkit::went_for(&c),
        Some(killer.guid),
        "the board's target left"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_caster_takes_no_order_on_a_creature_it_avoids() {
    // The spell path's own join, through the same gate as the swing's.
    let now = Instant::now();
    let (mut c, _) = crate::testkit::a_caster_knowing(now, &["Flame Bolt I"]);
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.focus_fire = true;
    let me = c.my_position().expect("on its feet");
    let mut leader = crate::testkit::mate(LEADER, "Verity");
    leader.leader = true;
    leader.leads = true;
    leader.world = me + glam::vec3(3.0, 0.0, 0.0);
    c.autoplay.team = view_of(vec![leader]);
    let avoided = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Slinker", 6.0).guid;
    let mut cfg = c.autoplay.config.fight.clone();
    cfg.avoid = vec!["Slinker".into()];
    ordered_onto(&mut c, avoided, now);
    c.autoplay_fight_as(now, &cfg);
    assert_eq!(
        c.autoplay.casting_at(),
        None,
        "a spell went at the avoided one"
    );
}

/// `c` as the team's debuffer of Imperil Other I, avoiding Slinkers, with `target` on the
/// leader's board.
fn debuffing(c: &mut Client, target: u32) {
    let team = &mut c.autoplay.config.team;
    team.role = crate::autoplay::Role::Debuffer;
    team.debuffs = vec!["Imperil Other I".into()];
    c.autoplay.config.fight.avoid = vec!["Slinker".into()];
    c.autoplay.team.mates[0].target = Some(target);
}

#[test]
fn a_debuffer_leaves_what_its_rules_bar_marked_so_nobody_waits_on_it() {
    // A hostile cast is an attack: ACE sets the creature on the caster (Player_Monster.cs:50).
    // Refused, it is still marked debuffed, or the debuffer came back to it every tick.
    let now = Instant::now();
    let mut c = beside_the_leader();
    let avoided = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Slinker", 6.0).guid;
    debuffing(&mut c, avoided);
    assert!(!c.autoplay_team(now), "it went on at the avoided one");
    assert!(
        c.autoplay.debuffed.contains(&avoided),
        "left for the party to wait on"
    );
    // Outside its hunting area, likewise.
    let mut c = beside_the_leader();
    let me = c.my_position().expect("on its feet");
    let out = crate::testkit::standing_by(&mut c, 0x8000_0002, "Revenant", 25.0).guid;
    debuffing(&mut c, out);
    c.autoplay.config.fight.area = Some(crate::hunt::HuntArea {
        name: "test".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![
                [me.x - 15.0, me.y - 15.0],
                [me.x + 15.0, me.y - 15.0],
                [me.x + 15.0, me.y + 15.0],
                [me.x - 15.0, me.y + 15.0],
            ],
        },
    });
    assert!(!c.autoplay_team(now));
    assert!(c.autoplay.debuffed.contains(&out));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_debuffer_goes_down_its_list_by_the_fights_record_of_what_is_on() {
    // ["Imperil", "Magic Yield"]: every pass began at the head of the list, so Imperil went on
    // the same creature till it died and the rest of the list never went out.
    let now = Instant::now();
    let spells = ["Imperil Other I", "Fire Vulnerability Other II"];
    let (mut c, ids) = crate::testkit::a_caster_knowing(now, &spells);
    c.autoplay.config.enabled = true;
    c.autoplay.config.team.enabled = true;
    let me = c.my_position().expect("on its feet");
    let mut leader = crate::testkit::mate(LEADER, "Verity");
    leader.leader = true;
    leader.world = me + glam::vec3(3.0, 0.0, 0.0);
    c.autoplay.team = view_of(vec![leader]);
    let it = crate::testkit::standing_by(&mut c, 0x8000_0001, "Revenant", 6.0).guid;
    debuffing(&mut c, it);
    c.autoplay.config.team.debuffs = spells.iter().map(|s| s.to_string()).collect();
    assert!(c.autoplay_team(now), "{}", c.autoplay.status);
    assert!(c.is_debuff_on(it, ids[0]), "{}", c.autoplay.status);
    assert!(!c.autoplay_team(now), "cast over the one in the air");
    let later = now + Duration::from_secs(2);
    c.autoplay.cast_sent = None;
    assert!(c.autoplay_team(later), "{}", c.autoplay.status);
    assert!(
        c.autoplay.status.starts_with("casting Fire Vulnerability"),
        "{}",
        c.autoplay.status
    );
    assert!(c.is_debuff_on(it, ids[1]));
    assert!(c.autoplay.debuffed.contains(&it), "the list done");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_debuffer_casts_at_the_boards_target_but_not_at_one_it_avoids() {
    let now = Instant::now();
    let caster = |target_name: &str| {
        let (mut c, _) = crate::testkit::a_caster_knowing(now, &["Imperil Other I"]);
        c.autoplay.config.enabled = true;
        let team = &mut c.autoplay.config.team;
        team.enabled = true;
        team.follow = true;
        let me = c.my_position().expect("on its feet");
        let mut leader = crate::testkit::mate(LEADER, "Verity");
        leader.leader = true;
        leader.leads = true;
        leader.world = me + glam::vec3(3.0, 0.0, 0.0);
        c.autoplay.team = view_of(vec![leader]);
        let it = crate::testkit::standing_by(&mut c, 0x8000_0001, target_name, 6.0).guid;
        debuffing(&mut c, it);
        (c, it)
    };
    let (mut c, _) = caster("Revenant");
    assert!(c.autoplay_team(now), "no debuff at the board's target");
    assert!(c.autoplay.status.starts_with("casting Imperil Other I"));
    let (mut c, avoided) = caster("Drudge Slinker");
    assert!(!c.autoplay_team(now), "{}", c.autoplay.status);
    assert!(
        c.autoplay.last_debuff.is_none(),
        "a debuff went at the avoided creature"
    );
    assert!(c.autoplay.debuffed.contains(&avoided));
}

#[test]
fn a_team_order_never_takes_a_fight_off_the_pursued_source() {
    // The planner put Blargerton on each Stockpile Guardian and trooper after him, and the order
    // let the Dull Aetherium Ore Stockpile (70701) go the tick after it was picked.
    let now = Instant::now();
    let mut c = beside_the_leader_over(crate::testkit::no_data());
    let trooper = crate::testkit::standing_by(&mut c, 0x8000_0001, "Copper Cog Trooper", 3.0).guid;
    let pile =
        crate::testkit::standing_by(&mut c, 0x8000_0002, "Dull Aetherium Ore Stockpile", 6.0);
    c.world.objects.get_mut(&pile.guid).unwrap().weenie_class_id = 70701;
    ordered_onto(&mut c, trooper, now);
    let cfg = c.autoplay.config.fight.clone();
    assert!(
        c.ordered_elsewhere(pile.guid, &cfg, false, now),
        "nothing sought"
    );
    c.autoplay.growth.pursuit_sought = vec![70701];
    assert!(
        !c.ordered_elsewhere(pile.guid, &cfg, false, now),
        "the Stockpile let go for the order"
    );
    assert!(!c.can_take_on(trooper, &cfg, false, now), "the order taken");
    assert!(c.can_take_on(pile.guid, &cfg, false, now));
}

#[test]
fn an_escort_waits_for_one_of_its_squad_more_than_twenty_metres_behind() {
    // Rule 2 (docs/squad-design.md section 9): 20 m, not a leader's four following
    // distances, and only on a job: a parked squad is not waited for.
    let now = Instant::now();
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 120);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    let me = c.my_position().expect("on its feet");
    let mut a = crate::testkit::mate_played_here(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me + glam::Vec3::new(18.0, 0.0, 0.0);
    c.autoplay.team = view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(crate::autoplay::EscortJob {
        quest: "sword".into(),
        squad: vec!["Squad A".into()],
        stage: crate::autoplay::JobStage::Work,
    });
    assert!(c.squad_behind(now).is_empty(), "18 m is not behind");
    // Hovering out of reach over the errand he clears, however far: with the job, not behind.
    c.movement_rules = crate::player::MovementRules::Unrestricted;
    let far = me + glam::Vec3::new(300.0, 0.0, 0.0);
    c.autoplay.team.mates[0].world = far;
    c.autoplay.team.mates[0].squad.hovering = true;
    assert!(
        c.squad_behind(now).is_empty(),
        "waited for one hovering over the errand"
    );
    // Sent to his errand (`assign`), it walks his route there, the party's one journey (the user,
    // 2026-12-01): 300 m back on it, it is behind.
    c.autoplay.team.mates[0].squad.hovering = false;
    c.autoplay.team.mates[0].squad.errand = Some(crate::autoplay::JobPlace {
        cell: 0xA9B4_0019,
        at: far,
        ..Default::default()
    });
    assert!(c.is_sent_to_errand("Squad A"));
    assert!(
        !c.squad_behind(now).is_empty(),
        "one on his route left behind"
    );
    c.autoplay.team.mates[0].squad.errand = None;
    c.autoplay.team.mates[0].world = me + glam::Vec3::new(25.0, 0.0, 0.0);
    assert!(c.autoplay_escort(now));
    assert!(
        c.autoplay.status.contains("Squad A (25 m off)"),
        "{}",
        c.autoplay.status
    );
    let row = crate::steps::named("escort").expect("a STEPS row");
    assert!(c.rank_of(row.name, now) > 0.0);
    c.autoplay.job.as_mut().unwrap().stage = crate::autoplay::JobStage::Park {
        cell: 0xA9B4_0019,
        at: me,
    };
    assert!(
        c.squad_behind(now).is_empty(),
        "a parked squad was waited for"
    );
    c.autoplay.job.as_mut().unwrap().stage = crate::autoplay::JobStage::Work;
    c.autoplay.config.team.role = crate::autoplay::Role::Fighter;
    assert!(
        c.squad_behind(now).is_empty(),
        "a fighter stood for its party"
    );
}

#[test]
fn an_escort_hunting_alone_waits_for_no_squad_parked_at_the_stone() {
    // Live 2026-11-25: the job done, the squad stood at the lifestone for him while he, hunting,
    // stood 338 m off waiting for it as stragglers, 30 s at a time, for ever.
    let now = Instant::now();
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 120);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    let me = c.my_position().expect("on its feet");
    let stone = me + glam::Vec3::new(338.0, 0.0, 0.0);
    let mut a = crate::testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = stone;
    a.squad.sworn = true;
    c.autoplay.team = view_of(vec![a]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(crate::autoplay::EscortJob {
        quest: String::new(),
        squad: vec!["Squad A".into()],
        stage: crate::autoplay::JobStage::Park {
            cell: 0xA9B4_0019,
            at: stone,
        },
    });
    assert!(
        !c.waits_for_stragglers(now),
        "waited for its parked squad: {}",
        c.autoplay.status
    );
    // A leader who is no escort still waits for its party.
    c.autoplay.config.team.role = crate::autoplay::Role::Fighter;
    assert!(c.waits_for_stragglers(now), "a party left behind");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_waiting_for_its_squad_stands_still() {
    // Rule 2: a journey under way walks the body on by itself; waiting puts it down. Flying
    // refused, the squad is assigned to follow him (`assign`): one behind is a straggler.
    let mut c =
        crate::testkit::standing_in_the_field(120, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    let me = c.my_position().expect("on its feet");
    let mut a = crate::testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me;
    c.autoplay.team = view_of(vec![a]);
    c.autoplay.team.leader = true;
    let book = me + glam::Vec3::new(0.0, -60.0, 0.0);
    c.autoplay.job = Some(crate::autoplay::EscortJob {
        quest: "give:32847".into(),
        squad: vec!["Squad A".into()],
        stage: crate::autoplay::JobStage::Work,
    });
    c.autoplay.team.mates[0].squad.errand = Some(crate::autoplay::JobPlace {
        cell: 0xA9B4_0019,
        at: book,
        ..Default::default()
    });
    let t0 = Instant::now();
    let dt = std::time::Duration::from_millis(50);
    let mut now = t0;
    for _ in 0..40 {
        now += dt;
        let here = c.my_position().unwrap();
        c.autoplay.team.mates[0].world = here;
        c.autoplay_escort(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(std::time::Duration::from_secs(5));
    }
    assert!(c.is_walking(), "it set off: {}", c.autoplay.status);
    // The squad's one is now 30 m behind him: he stands for it.
    let here = c.my_position().unwrap();
    c.autoplay.team.mates[0].world = here + glam::Vec3::new(0.0, 30.0, 0.0);
    for _ in 0..40 {
        now += dt;
        c.autoplay_escort(now);
        c.tick_player(crate::player::Input::default(), dt.as_secs_f32(), now);
        c.pathfinder.settle(std::time::Duration::from_secs(5));
    }
    let moved = c.my_position().unwrap().distance(here);
    assert!(
        moved < 2.0,
        "walked {moved:.1} m while waiting: {}",
        c.autoplay.status
    );
}

#[test]
fn a_leader_deals_no_body_to_one_its_duty_keeps_off_bodies_and_says_what_it_left_undealt() {
    // Live 2026-11-23: the escort dealt bodies to a squad walking the road, where its stage lets
    // it loot nothing; every deal lapsed ("did not come for the body"), and six then raced one.
    let now = Instant::now();
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 20);
    let cell = 0xA9B4_0019;
    crate::testkit::stand(&mut c, cell, glam::Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = "Bryn01".into();
    c.autoplay.config.team.enabled = true;
    let me = c.my_position().expect("on its feet");
    let (a, b, body) = (0x5000_0002, 0x5000_0003, 0x8000_0001);
    let mut on_the_road = looter(a, me + glam::Vec3::X, None, Duration::ZERO);
    on_the_road.kept_off_bodies = true;
    let free = looter(b, me + glam::Vec3::Y * 2.0, None, Duration::ZERO);
    c.autoplay.team = view_of(vec![on_the_road, free]);
    c.autoplay.team.leader = true;
    let mut dead = crate::testkit::corpse(body, "Corpse of Drudge Skulker");
    dead.position = crate::testkit::placed(cell, me);
    c.world.objects.insert(body, dead);
    let plan = c.plan_for_team(now);
    assert_eq!(
        plan.body_dealt_to(body),
        Some(b),
        "dealt to the nearer mate its duty keeps off bodies"
    );
    assert!(!plan.is_undealt(body));
    // A second body while the free one has the first: dealt to nobody, and said so, so nobody
    // takes it before the next deal.
    let second = 0x8000_0002;
    let mut dead = crate::testkit::corpse(second, "Corpse of Drudge Skulker");
    dead.position = crate::testkit::placed(cell, me);
    c.world.objects.insert(second, dead);
    let plan = c.plan_for_team(now + Duration::from_secs(1));
    assert_eq!(plan.body_dealt_to(body), Some(b));
    assert_eq!(plan.body_dealt_to(second), None);
    assert!(plan.is_undealt(second));
    // Both kept off: nobody to wait for, and the turns say whose it is.
    c.autoplay.team.mates[1].kept_off_bodies = true;
    let plan = c.plan_for_team(now + Duration::from_secs(2));
    assert!(!plan.is_undealt(second));
}

#[test]
fn a_body_the_leaders_fresh_plan_left_undealt_is_nobodys_until_it_is_dealt() {
    use crate::plan::{Plan, ORDERS_LAST};
    let t0 = Instant::now();
    let (body, at, me) = (0x8000_0001, glam::Vec3::ZERO, 2);
    let mut ap = Autoplay::default();
    ap.config.enabled = true;
    ap.config.team.enabled = true;
    let mut leader = looter(1, at, None, Duration::ZERO);
    leader.leader = true;
    ap.team = view_of(vec![leader]);
    ap.team.me = Some(looter(me, at, None, Duration::ZERO));
    ap.corpse_seen.mark(body, t0);
    let settled = t0 + CLAIM_SETTLE * 2;
    assert!(
        ap.ours_to_open(body, at, me, at, settled),
        "free for all before"
    );
    let plan = Plan {
        leader: "Bryn01".into(),
        undealt: vec![body],
        ..Default::default()
    };
    ap.take_orders(plan, settled);
    assert!(
        !ap.ours_to_open(body, at, me, at, settled),
        "taken from under the leader's deal"
    );
    // The leader gone quiet: the turns say again.
    let late = settled + ORDERS_LAST;
    assert!(ap.ours_to_open(body, at, me, at, late));
}

#[test]
fn an_escort_never_waits_for_one_of_its_squad_standing_on_him() {
    // Live: Squad D, flown over him rather than along his route, said it was 253 m behind him
    // along it while it stood on him; he went back for it where he stood, the squad still for good.
    let now = Instant::now();
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 120);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.autoplay.config.enabled = true;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    let me = c.my_position().expect("on its feet");
    let mut d = crate::testkit::mate_played_here(0x5000_0002, "Squad D");
    d.following = true;
    d.health = 1.0;
    d.world = me;
    d.live.as_mut().expect("played here").behind = Some(253.0);
    c.autoplay.team = view_of(vec![d]);
    c.autoplay.team.leader = true;
    c.autoplay.job = Some(crate::autoplay::EscortJob {
        quest: String::new(),
        squad: vec!["Squad D".into()],
        stage: crate::autoplay::JobStage::Work,
    });
    let behind = c.squad_behind(now);
    assert!(behind.is_empty(), "waited for it on him: {behind:?}");
}
