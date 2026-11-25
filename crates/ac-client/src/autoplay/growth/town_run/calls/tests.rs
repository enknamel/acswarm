use super::*;
use crate::autoplay::growth::tests::run_to;
use crate::testkit::{character_of_level, no_data, stand, thing_in_the_pack, with_a_pack};

const HOLTBURG: u32 = 0xA9B4_0019;

/// A Red Rat Tail hand-in to a giver standing in `cell`, worth `xp`.
fn tail_to(cell: u32, xp: u64) -> HandIn {
    let row = ac_world::quests::rows_of("give:3684:2470").next().unwrap();
    HandIn {
        row,
        at: Place {
            at: ac_world::landblock_origin(cell),
            cell,
        },
        xp,
        pursued: false,
    }
}

/// Legs between points on a line, a metre a second; a stop at `nowhere` has no way in.
fn legs_on_a_line(from: f32, calls: &[f32], end: f32, nowhere: Option<f32>) -> Legs {
    Legs::plan(from, calls, Some(end), |a, b| {
        (Some(b) != nowhere).then_some((a - b).abs())
    })
}

fn counter_in(cell: u32) -> Place {
    Place {
        at: ac_world::landblock_origin(cell),
        cell,
    }
}

#[test]
fn four_stops_are_made_in_the_fastest_order_and_a_giver_may_come_before_the_counter() {
    // The counter at 100, givers at 50 and 150 in its town, one at 120 in the next landblock but
    // a 20-second leg off; the ground at 200.
    let legs = legs_on_a_line(0.0, &[100.0, 50.0, 150.0, 120.0], 200.0, None);
    let hand_ins = [
        tail_to(HOLTBURG, 1_000),
        tail_to(0xA9B4_0163, 1_000),
        tail_to(0xAAB4_0001, 1_000),
    ];
    let planned = plan_calls(&legs, &[counter_in(HOLTBURG)], &hand_ins, None);
    assert_eq!(planned.order, [1, 0, 3, 2]);
    assert!(planned.refused.is_empty());
}

#[test]
fn a_far_giver_waits_for_a_run_that_passes_unless_its_xp_beats_the_detour() {
    // 9,600 seconds out of the way, for 10,000 XP.
    let legs = legs_on_a_line(0.0, &[100.0, 5_000.0], 200.0, None);
    let far = [tail_to(0x1234_0001, 10_000)];
    let counter = [counter_in(HOLTBURG)];
    let unmeasured = plan_calls(&legs, &counter, &far, None);
    assert_eq!(unmeasured.order, [0], "joined with no rate measured");
    assert!(unmeasured.refused.is_empty(), "waiting is not refused");
    assert_eq!(plan_calls(&legs, &counter, &far, Some(7_200.0)).order, [0]);
    assert_eq!(
        plan_calls(&legs, &counter, &far, Some(3_600.0)).order,
        [0, 1]
    );
}

#[test]
fn a_giver_a_long_way_out_is_not_on_the_round_however_cheap_the_way_back() {
    // From the counter 900 s out; from the giver anywhere 30 s, a recall.
    let legs = Legs::plan(0.0, &[100.0, 1_000.0], Some(200.0), |a: f32, b: f32| {
        Some(if a == 1_000.0 { 30.0 } else { (a - b).abs() })
    });
    let far = [tail_to(0x1234_0001, 1_000)];
    assert_eq!(
        plan_calls(&legs, &[counter_in(HOLTBURG)], &far, None).order,
        [0]
    );
}

#[test]
fn a_giver_no_journey_reaches_is_refused_when_the_run_is_planned() {
    let legs = legs_on_a_line(0.0, &[100.0, 90.0, 400.0], 200.0, Some(400.0));
    let hand_ins = [tail_to(HOLTBURG, 1_000), tail_to(0x1234_0001, 1_000_000)];
    let planned = plan_calls(&legs, &[counter_in(HOLTBURG)], &hand_ins, Some(1.0));
    assert_eq!(planned.refused, [1]);
    assert_eq!(planned.order, [1, 0], "the reachable giver still goes");
}

/// A character beside a Collector, `tails` Red Rat Tails in its pack, on a run handing them in.
fn at_a_collector(tails: u32, now: Instant) -> (Client, &'static Row) {
    let mut c = character_of_level(no_data(), 20);
    with_a_pack(&mut c, 50);
    stand(&mut c, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    let row = ac_world::quests::rows_of("give:3684:2470").next().unwrap();
    let giver = 0x7000_0001;
    let me = c.player.as_ref().unwrap().world_position();
    c.world.objects.insert(
        giver,
        ac_world::WorldObject {
            guid: giver,
            name: row.giver.to_string(),
            item_type: ac_world::item_type::CREATURE,
            position: Some(ac_world::object::Position::new_flat(
                HOLTBURG,
                me + glam::Vec3::X - ac_world::landblock_origin(HOLTBURG),
            )),
            ..Default::default()
        },
    );
    for k in 0..tails {
        thing_in_the_pack(&mut c, 0x8000_0100 + k, "Red Rat Tail", 1);
        c.world
            .objects
            .get_mut(&(0x8000_0100 + k))
            .unwrap()
            .weenie_class_id = 3684;
    }
    let at = row.places[0];
    let mut run = run_to(at.at.truncate(), now);
    run.phase = Phase::HandingIn {
        row,
        at,
        giver,
        taken: 0,
        last: None,
        stalls: 0,
    };
    c.autoplay.growth.run = Some(run);
    (c, row)
}

#[test]
fn a_give_turned_away_mid_emote_is_given_again_once_it_is_over() {
    // Jilsaya bint Dah greeted Blargerton as the Stamped Lytelthorpe Lucky Gold Letter went over:
    // "AI refuse item during emote" three times in her nine-second greeting, read as three stalls,
    // and "would not take it" passed the quest over.
    let t0 = Instant::now();
    let (mut c, _) = at_a_collector(1, t0);
    let cfg = c.autoplay.config.growth.clone();
    let mut now = t0;
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted, "the first give");
    let gives = c.session.actions_sent();
    // Nine of a squad handing in at once kept Astara Duskshield emoting past ten refusals, and
    // five gave up with "would not take it": given again till taken (the user, 2026-11-25).
    for _ in 0..30 {
        c.hear_refusal("AI refuse item during emote", now);
        now += std::time::Duration::from_secs(4);
        assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted, "not given again");
    }
    assert!(c.session.actions_sent() > gives, "no give went out again");
    assert!(c.autoplay.growth.run.is_some(), "the hand-in was given up");
    // Over, it takes the tail.
    c.world.objects.remove(&0x8000_0100);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Over);
}

#[test]
fn a_give_its_refuse_emote_looked_over_and_kept_none_is_not_given_again() {
    // Cara the Apprentice examines a mana stone short of five fields (TradeAiRefuseEmote) and
    // hands it back: given three times a run, then the same again on the next run.
    let t0 = Instant::now();
    let (mut c, row) = at_a_collector(1, t0);
    let cfg = c.autoplay.config.growth.clone();
    assert_eq!(c.grow_run_step(t0, &cfg), Turn::Acted, "the first give");
    let gives = c.session.actions_sent();
    c.move_refused
        .insert(0x8000_0100, (crate::giving::REFUSE_EMOTE, Instant::now()));
    let now = t0 + std::time::Duration::from_secs(4);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Over, "the call goes on");
    assert_eq!(c.session.actions_sent(), gives, "given again");
    assert!(c.is_giver_refused(row, &row.places[0], now), "not left out");
}

#[test]
fn a_collector_is_handed_every_tail_one_at_a_time_and_the_run_ends_when_none_is_left() {
    let now = Instant::now();
    let (mut c, _) = at_a_collector(2, now);
    let cfg = c.autoplay.config.growth.clone();
    let phase = |c: &Client| c.autoplay.growth.run.as_ref().map(|r| r.phase.clone());

    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert!(
        matches!(
            phase(&c),
            Some(Phase::HandingIn {
                taken: 0,
                last: Some((_, 2)),
                ..
            })
        ),
        "{:?}",
        phase(&c)
    );
    assert!(c.quest_asked.is_some(), "the giver's answer is not watched");
    // Not taken yet: the next waits for it.
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    // The server took one: the second goes.
    c.world.objects.remove(&0x8000_0100);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert!(
        matches!(
            phase(&c),
            Some(Phase::HandingIn {
                taken: 1,
                last: Some((_, 1)),
                ..
            })
        ),
        "{:?}",
        phase(&c)
    );
    c.world.objects.remove(&0x8000_0101);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Over);
    assert!(c.autoplay.growth.run.is_none());
    assert!(
        c.autoplay.growth.run_was_futile,
        "handing in sells and buys nothing: the next run waits as after any futile one"
    );
}

#[test]
fn a_give_waits_for_the_busy_slot_and_has_it_next() {
    // A give sent over a cast in the air is turned away busy, and the top-ups took every slot
    // that freed before it.
    let now = Instant::now();
    let (mut c, _) = at_a_collector(1, now);
    let cfg = c.autoplay.config.growth.clone();
    c.autoplay.cast_sent = Some(now);
    let sent = c.session.actions_sent();
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    assert_eq!(c.session.actions_sent(), sent, "given into the busy slot");
    assert!(c.autoplay.is_slot_wanted(now), "the wait was not marked");
    c.autoplay.cast_answered();
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert_eq!(c.session.actions_sent(), sent + 1, "the give did not go");
}

#[test]
fn a_giver_that_never_takes_the_item_is_not_called_on_again_for_a_while() {
    let now = Instant::now();
    let (mut c, row) = at_a_collector(1, now);
    let cfg = c.autoplay.config.growth.clone();
    let mut t = now;
    while c.autoplay.growth.run.is_some() && t < now + Duration::from_secs(60) {
        c.grow_run_step(t, &cfg);
        t += GIVE_PAUSE;
    }
    assert!(c.autoplay.growth.run.is_none(), "the call never ended");
    let key = (row.giver_wcid, row.places[0].cell);
    assert!(c
        .autoplay
        .growth
        .givers_refused
        .within(&key, t, GIVER_RETRY));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_giver_in_a_dungeon_is_priced_and_called_on_with_its_cell() {
    // A Warden in the Facility Hub, from the Holtburg lifestone.
    let mut c =
        crate::testkit::standing_in_the_field(25, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    let row = ac_world::quests::rows_of("fachubfolthid")
        .find(|r| r.kind == Kind::Item)
        .unwrap();
    let at = row.places[0];
    assert!(at.is_indoors());
    let legs = c.plan_legs(&[at]).unwrap();
    assert!(
        legs.leg(Stop::Start, Stop::Call(0)).is_some(),
        "no journey to the Warden"
    );
    let hand_in = [HandIn {
        row,
        at,
        xp: 100_000,
        pursued: false,
    }];
    assert_eq!(plan_calls(&legs, &[], &hand_in, Some(1.0)).order, [0]);
    let now = Instant::now();
    let mut run = run_to(Vec2::new(32_587.2, 34_578.3), now);
    c.autoplay.running = Some("town run");
    assert!(c.make_call(&mut run, giver_call(row, at), now));
    c.autoplay.running = None;
    assert_eq!(run.phase, Phase::ToGiver { row, at, tries: 1 });
    let goal = c.journey_goal().and_then(crate::Goal::place);
    assert_eq!(goal.map(|p| p.cell), Some(at.cell), "{goal:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_giver_visit_set_off_after_the_runs_journey() {
    // Blargerton's run went to Holtburg for Boddry the Chancy with a hand-in to Shoichi due too:
    // the visit to Shoichi waited out that journey, and once it ended stood 15 minutes, set off
    // only from the player's tick, where no row runs.
    let mut c =
        crate::testkit::standing_in_the_field(25, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    let row = ac_world::quests::rows_of("fachubfolthid")
        .find(|r| r.kind == Kind::Item)
        .unwrap();
    let at = row.places[0];
    let now = Instant::now();
    let mut run = run_to(Vec2::new(32_587.2, 34_578.3), now);
    c.autoplay.running = Some("town run");
    // Boddry the Chancy's counter, where the live run went.
    let boddry = Place {
        at: glam::Vec3::new(32_538.6, 34_266.0, 94.0),
        cell: 0xA9B2_010B,
    };
    let counter = crate::Goal::At {
        place: boddry,
        within: 2.0,
    };
    let set = c.set_off(crate::Owner::Step("town run"), counter, now);
    assert!(c.traveling(), "{set:?}");
    assert!(c.make_call(&mut run, giver_call(row, at), now));
    let goal = c.journey_goal().and_then(crate::Goal::place);
    assert_ne!(
        goal.map(|p| p.cell),
        Some(at.cell),
        "the case: the run's journey first"
    );
    // That journey over, the run's next turn sets the visit off to the Warden.
    c.end_trip();
    c.autoplay.running = None;
    c.tick_visit(now);
    c.autoplay.running = Some("town run");
    let _ = c.giver_step(run, now, &c.autoplay.config.growth.clone());
    c.autoplay.running = None;
    let goal = c.journey_goal().and_then(crate::Goal::place);
    assert_eq!(goal.map(|p| p.cell), Some(at.cell), "{goal:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_ready_talk_in_the_counters_town_joins_the_run_and_one_switched_off_does_not() {
    // Alcott stands in Holtburg, where the run's counter is.
    let mut c =
        crate::testkit::standing_in_the_field(5, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    c.autoplay.config.quests.on = true;
    let line = crate::quest_log::QuestLine {
        id: "tothebarkeep".into(),
        title: "Sent to the Barkeep".into(),
        kind: Kind::Talk,
        state: QuestState::Ready,
        xp: 7_000,
        xp_most: 7_000,
        givers: 1,
        giver: "Alcott".into(),
        on: true,
        every_way: false,
    };
    c.quest_board = vec![line.clone()];
    let now = Instant::now();
    let renald = Vec2::new(32_587.2, 34_578.3);
    c.autoplay.growth.run = Some(run_to(renald, now));
    c.autoplay.running = Some("town run");
    c.add_hand_ins(now);
    let run = c.autoplay.growth.run.clone().expect("the run");
    let givers: Vec<&str> = std::iter::once(&run.vendor)
        .map(String::as_str)
        .chain(run.calls.iter().filter_map(|k| match &k.on {
            CallOn::Giver { row } => Some(row.giver),
            CallOn::Counter { .. } | CallOn::Gift(_) => None,
        }))
        .filter(|n| *n == "Alcott")
        .collect();
    assert_eq!(givers, ["Alcott"], "{run:?}");
    // Switched off, it is not on the board as ready, and the run is the counter's alone.
    c.quest_board = vec![crate::quest_log::QuestLine {
        on: false,
        state: QuestState::Off,
        ..line
    }];
    c.autoplay.growth.run = Some(run_to(renald, now));
    c.add_hand_ins(now);
    c.autoplay.running = None;
    assert!(c.autoplay.growth.run.as_ref().unwrap().calls.is_empty());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_quest_not_taken_up_is_a_talk_to_whoever_starts_it_and_once_heard_it_is_begun() {
    // Lieutenant Grenlin starts the Bronze Gauntlet Trooper kill count: a talk that pays nothing
    // and stamps its counter, from level 30. Not taken up, the kills never count.
    let cell = 0x8755_0016;
    let mut c =
        crate::testkit::standing_in_the_field(35, cell, glam::Vec3::new(60.0, 124.0, 10.01));
    c.autoplay.config.quests.on = true;
    c.quest_board = vec![crate::quest_log::QuestLine {
        id: "bronzegauntlettrooperkilltask".into(),
        title: "Bronze Gauntlet Trooper kill task".into(),
        kind: Kind::Kill,
        state: QuestState::NotTaken {
            from: "Lieutenant Grenlin".into(),
            flag: "bronzegauntlettrooperkillcount".into(),
        },
        xp: 20_000,
        xp_most: 20_000,
        givers: 1,
        giver: "Lieutenant Grenlin".into(),
        on: true,
        every_way: false,
    }];
    let now = Instant::now();
    let me = c.my_position().unwrap().truncate();
    let calls = c.ready_hand_ins(&[me], 5, now);
    let HandIn { row: start, at, .. } = calls.first().expect("a talk to take it up").clone();
    assert_eq!(
        (start.kind, start.giver),
        (Kind::Start, "Lieutenant Grenlin")
    );
    assert_eq!(calls[0].xp, 20_000);
    // Givers share names: a talk is the one stamping the quest's flag, else none.
    if let QuestState::NotTaken { flag, .. } = &mut c.quest_board[0].state {
        *flag = "nosuchflag".into();
    }
    assert!(c.ready_hand_ins(&[me], 5, now).is_empty());
    // Switched off, nothing is offered.
    c.quest_board[0].on = false;
    assert!(c.ready_hand_ins(&[me], 5, now).is_empty());
    // Heard with no XP: the counter is held, and the giver is not taken for refusing.
    c.ask_giver(start, at, now);
    c.watch_quest_answer(now + Duration::from_secs(11));
    assert!(c.holds_quest_flag("bronzegauntlettrooperkillcount"));
    // Its kills count from nothing: the board hunts it, and does not send it back to talk.
    let counter = "bronzegauntlettrooperkillcount";
    assert_eq!(c.quest_log.kills.get(counter), Some(&0));
    let mut facts = c.quest_facts();
    facts.level = 80; // the Troopers' own, so only the counter decides
    let board = crate::quest_log::quest_board(ac_world::quests::rows_of(counter), &facts);
    assert!(
        matches!(board[0].state, QuestState::Needs { .. }),
        "{:?}",
        board[0].state
    );
    let key = (start.giver_wcid, at.cell);
    assert!(!c
        .autoplay
        .growth
        .givers_refused
        .within(&key, now, GIVER_RETRY));
}

#[test]
fn a_jaw_for_a_quest_paying_no_xp_is_handed_in_only_once_chosen() {
    // Fiun Rehlyun (Fiun Outpost, outdoors) takes the Insatiable Eater Jaw for a flag, no XP.
    let id = "augmentationprovinggroundaccess";
    let fiun = ac_world::quests::rows_of(id)
        .find(|r| r.kind == Kind::Item)
        .unwrap();
    let at = fiun.places[0];
    let mut c = character_of_level(no_data(), 150);
    with_a_pack(&mut c, 50);
    stand(&mut c, at.cell, at.at - ac_world::landblock_origin(at.cell));
    thing_in_the_pack(&mut c, 0x8000_0100, "Insatiable Eater Jaw", 1);
    c.world
        .objects
        .get_mut(&0x8000_0100)
        .unwrap()
        .weenie_class_id = 28719;
    c.autoplay.config.quests.on = true;
    let now = Instant::now();
    let me = c.my_position().unwrap().truncate();
    let to_fiun = |c: &Client| {
        let calls = c.ready_hand_ins(&[me], 5, now);
        calls.iter().filter(|h| h.row.id == id).count()
    };
    c.refresh_quests(now);
    assert_eq!(to_fiun(&c), 0, "never offered unchosen");
    c.autoplay.config.quests.switch_on(id);
    c.refresh_quests(now + Duration::from_millis(1));
    assert_eq!(to_fiun(&c), 1, "{:?}", c.quest_board);
}

#[test]
fn a_field_the_stone_is_used_in_is_never_a_call_however_ready() {
    // The Aligned Mana Stone carried makes the north field ready; nobody is handed it.
    let id = "efulnorthmanafieldused";
    let field = ac_world::quests::rows_of(id).next().unwrap();
    let at = field.places[0];
    let mut c = character_of_level(no_data(), 150);
    with_a_pack(&mut c, 50);
    stand(&mut c, at.cell, at.at - ac_world::landblock_origin(at.cell));
    thing_in_the_pack(&mut c, 0x8000_0100, "Aligned Mana Stone", 1);
    c.world
        .objects
        .get_mut(&0x8000_0100)
        .unwrap()
        .weenie_class_id = 42710;
    c.autoplay.config.quests.pursue_quest(id, false, 0);
    let now = Instant::now();
    c.refresh_quests(now);
    let line = c
        .quest_board
        .iter()
        .find(|l| l.id == id)
        .expect("on the board");
    assert_eq!(line.state, crate::quest_log::QuestState::Ready);
    let me = c.my_position().unwrap().truncate();
    let calls = c.ready_hand_ins(&[me], 5, now);
    assert!(calls.iter().all(|h| h.row.id != id), "{calls:?}");
}

#[test]
fn a_pursued_hand_in_rides_an_ordinary_run() {
    // 9,600 seconds out of the way for no XP: a pursued quest's giver is called on all the same.
    let legs = legs_on_a_line(0.0, &[100.0, 5_000.0], 200.0, None);
    let mut far = [tail_to(0x1234_0001, 0)];
    let counter = [counter_in(HOLTBURG)];
    assert_eq!(plan_calls(&legs, &counter, &far, Some(3_600.0)).order, [0]);
    far[0].pursued = true;
    assert_eq!(
        plan_calls(&legs, &counter, &far, Some(3_600.0)).order,
        [0, 1]
    );
}

/// Beside Clemenza with the Engorged Eater Jaw, its quest pursued and town runs off.
fn beside_clemenza_with_the_jaw() -> (Client, &'static Row) {
    let row = ac_world::quests::rows_of("engorgedeaterjaw")
        .next()
        .unwrap();
    let at = row.places[0];
    let mut c = character_of_level(no_data(), 85);
    with_a_pack(&mut c, 50);
    stand(&mut c, at.cell, at.at - ac_world::landblock_origin(at.cell));
    thing_in_the_pack(&mut c, 0x8000_0100, "Engorged Eater Jaw", 1);
    c.world
        .objects
        .get_mut(&0x8000_0100)
        .unwrap()
        .weenie_class_id = 28725;
    c.autoplay.config.growth.town_runs = false;
    c.autoplay.config.quests.pursue_quest(row.id, true, 0);
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: row.id.into(),
        title: row.title.into(),
        step: crate::autoplay::PursuitStep::HandIn { row, at },
        working: true,
        via: None,
    }];
    (c, row)
}

#[test]
fn a_pursued_jaw_carried_starts_a_call_on_its_giver_at_once() {
    let (mut c, row) = beside_clemenza_with_the_jaw();
    let now = Instant::now();
    // A futile run just now would hold an ordinary run back five minutes.
    c.autoplay.growth.last_run = Some(now);
    c.autoplay.growth.run_was_futile = true;
    c.autoplay.running = Some("town run");
    assert!(c.autoplay_town_run(now), "{}", c.autoplay.status);
    c.autoplay.running = None;
    let run = c.autoplay.growth.run.clone().expect("a call on Clemenza");
    assert!(run.for_quest);
    assert!(
        matches!(run.phase, Phase::ToGiver { row: r, .. } if std::ptr::eq(r, row)),
        "{:?}",
        run.phase
    );
    assert_eq!(run.reason, "for Engorged Eater Jaw");
}

#[test]
fn a_pursued_hand_in_its_giver_just_refused_is_not_called_on_again() {
    // Cara the Apprentice would not take the stone: the run ended, and the pursuit's step, not
    // yet worked out again, set the same call off at once and she was handed it three times more.
    let (mut c, row) = beside_clemenza_with_the_jaw();
    let now = Instant::now();
    let at = c.pursuit_call().expect("a call on Clemenza").1;
    let key = (row.giver_wcid, at.cell);
    c.autoplay.growth.givers_refused.mark(key, now);
    c.autoplay.running = Some("town run");
    c.autoplay_town_run(now);
    assert!(c.autoplay.growth.run.is_none(), "called on again");
}

#[test]
fn a_call_goes_on_while_its_quest_is_off_on_the_board_and_ends_once_the_server_says_it_waits() {
    // Blargerton, quests off, pursuing Diamond Scarabs: the heart's hand-in was Off on the board,
    // read as not due, and the call was made and dropped several times a second for minutes.
    let (mut c, row) = beside_clemenza_with_the_jaw();
    let now = Instant::now();
    let line = |state| crate::quest_log::QuestLine {
        id: row.id.into(),
        title: row.title.into(),
        kind: row.kind,
        state,
        xp: 0,
        xp_most: 0,
        givers: 1,
        giver: row.giver.into(),
        on: false,
        every_way: false,
    };
    let cfg = c.autoplay.config.growth.clone();
    c.quest_board = vec![line(QuestState::Off)];
    assert!(c.start_quest_call(row, row.places[0], now));
    let run = c.autoplay.growth.run.take().expect("a call");
    c.giver_step(run, now, &cfg);
    assert!(
        c.autoplay.growth.run.is_some(),
        "kept: {}",
        c.autoplay.status
    );
    c.quest_board = vec![line(QuestState::Waiting { until: u64::MAX })];
    let run = c.autoplay.growth.run.take().expect("still a call");
    c.giver_step(run, now, &cfg);
    assert!(c.autoplay.growth.run.is_none(), "let be once it waits");
}

#[test]
fn a_quest_call_is_kept_with_town_runs_off_and_is_not_futile() {
    let (mut c, row) = beside_clemenza_with_the_jaw();
    let now = Instant::now();
    assert!(c.start_quest_call(row, row.places[0], now));
    assert!(c.autoplay.growth.is_quest_run());
    // Town runs off: an ordinary run is let go, this one kept.
    assert!(c
        .autoplay
        .growth
        .drop_what_is_turned_off(false, false)
        .is_none());
    assert!(c.autoplay.growth.run.is_some());
    // Over with nothing sold or bought, the next run need not wait.
    let run = c.autoplay.growth.run.take().unwrap();
    let cfg = c.autoplay.config.growth.clone();
    c.end_run(run, now, &cfg, &[], false, None);
    assert!(!c.autoplay.growth.run_was_futile);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_talk_taking_a_quest_up_is_heard_once_made_and_not_made_again_however_soon_it_is_called_for() {
    // Live (Blargerton, San Ming): each new call on the giver re-asked within the ten seconds an
    // answer is waited for, so the talk was never heard and San Ming was used 516 times in 50 s.
    let start = ac_world::quests::rows_of("killtaskbloodshreth")
        .find(|r| r.kind == Kind::Start)
        .expect("San Ming's talk");
    let at = start.places[0];
    let local = at.at - ac_world::landblock_origin(at.cell);
    let mut c =
        crate::testkit::standing_in_the_field(30, at.cell, local + glam::Vec3::new(1.0, 0.0, 0.0));
    crate::testkit::standing_by(&mut c, 0x8000_0900, start.giver, 1.0);
    let now = Instant::now();
    assert!(c.start_quest_call(start, at, now));
    let run = c.autoplay.growth.run.take().expect("a call on San Ming");
    c.visits.current = None;
    c.visits.finished = true;
    let cfg = c.autoplay.config.growth.clone();
    c.giver_step(run, now, &cfg);
    // Not heard until San Ming speaks: Blargerton left Shoichi 18 ms after the use and the quest
    // was never taken up (a_talk_taking_a_quest_up_is_heard_once_made_and_not_made_again_however_soon_it_is_called_for).
    assert_eq!(c.quest_log.kills.get("killtaskbloodshreth"), None);
    assert!(
        c.autoplay.status.starts_with("waiting for"),
        "{}",
        c.autoplay.status
    );
    let run = c
        .autoplay
        .growth
        .run
        .take()
        .expect("still calling on San Ming");
    c.npc_spoke = Some(0x8000_0900);
    c.giver_step(run, now + Duration::from_millis(400), &cfg);
    // Heard once he spoke: the counter starts, and the talk is let be however soon it is called for.
    assert_eq!(c.quest_log.kills.get("killtaskbloodshreth"), Some(&0));
    assert!(c.quest_asked.is_none());
    let heard = now + Duration::from_millis(400);
    assert!(c.is_giver_refused(start, &at, heard + Duration::from_millis(50)));
    assert!(!c.is_giver_refused(start, &at, heard + TALK_AGAIN));
    // The hand-in to the same giver is another talk, not held back by this one.
    let hand_in = ac_world::quests::rows_of("killtaskbloodshreth")
        .find(|r| r.kind == Kind::Kill)
        .unwrap();
    assert!(!c.is_giver_refused(hand_in, &at, now));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_quest_call_waits_for_the_servers_quest_log() {
    // Blargerton at every login: the board, worked out before `@myquests` answered, had the
    // stipend due, and he was off to Monroe 0.3 s before the server said it waits two days.
    let mut c =
        crate::testkit::standing_in_the_field(51, 0xC6A9_001C, glam::Vec3::new(80.0, 90.0, 42.0));
    c.autoplay.config.quests.on = true;
    c.autoplay
        .config
        .quests
        .pursue_quest("stipendtimer_0812", true, 0);
    c.server_quests_read = false;
    let now = Instant::now();
    c.server_quests_asked = Some(now);
    c.refresh_quests(now);
    assert!(c.pursuit_call().is_some(), "due on the board alone");
    let cfg = c.autoplay.config.growth.clone();
    c.grow_town_run(now, &cfg);
    assert!(
        c.autoplay.growth.run.is_none(),
        "set off before the server's log"
    );
    let unix = crate::holdings::unix_now();
    c.hear_server_quest(&format!(
        "stipendtimer_0812 - 1 solves ({})\"Amount of stipends received.\" -1 518400",
        unix - 60
    ));
    c.refresh_quests(now + Duration::from_secs(3));
    assert!(c.pursuit_call().is_none(), "{:?}", c.pursuit);
    c.grow_town_run(now + Duration::from_secs(3), &cfg);
    assert!(c.autoplay.growth.run.is_none(), "off to Monroe on cooldown");
}

#[test]
fn a_pursued_hand_in_is_made_once_however_many_are_carried() {
    // "Nooooo it used multiple stamped lucky gold letters! Just do the quest once." -- the player.
    let now = Instant::now();
    let (mut c, row) = at_a_collector(2, now);
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: row.id.into(),
        title: row.title.into(),
        step: crate::autoplay::PursuitStep::HandIn {
            row,
            at: row.places[0],
        },
        working: true,
        via: None,
    }];
    let cfg = c.autoplay.config.growth.clone();
    assert_eq!(
        c.grow_run_step(now, &cfg),
        Turn::Acted,
        "the first is given"
    );
    c.world.objects.remove(&0x8000_0100);
    let sent = c.session.actions_sent();
    c.grow_run_step(now, &cfg);
    assert_eq!(c.session.actions_sent(), sent, "the second was given too");
    assert!(
        c.world.objects.contains_key(&0x8000_0101),
        "the second is kept"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_guardian_teleporting_you_to_the_tomb_has_answered() {
    // Live (Blargerton): the reward Guardian stamped QinXikitBeaten and teleported him to the
    // tomb; the call read that as out of reach and the quest was dropped beside the sarcophagus.
    let beaten = ac_world::quests::rows_of("qinxikitbeaten")
        .next()
        .expect("the Guardian's talk");
    let at = beaten.places[0];
    let local = at.at - ac_world::landblock_origin(at.cell);
    let mut c =
        crate::testkit::standing_in_the_field(120, at.cell, local + glam::Vec3::new(1.0, 0.0, 0.0));
    crate::testkit::standing_by(&mut c, 0x8000_0900, beaten.giver, 1.0);
    let now = Instant::now();
    assert!(c.start_quest_call(beaten, at, now));
    let run = c
        .autoplay
        .growth
        .run
        .take()
        .expect("a call on the Guardian");
    c.visits.current = None;
    c.visits.finished = true;
    let cfg = c.autoplay.config.growth.clone();
    c.giver_step(run, now, &cfg);
    assert!(
        c.autoplay.status.starts_with("waiting for"),
        "{}",
        c.autoplay.status
    );
    // The answer: off to the tomb, the Guardian left behind.
    let then = now + Duration::from_millis(300);
    c.last_used = Some(0x8000_0900);
    c.teleported_at = Some(then);
    c.world.objects.remove(&0x8000_0900);
    let run = c.autoplay.growth.run.take().expect("still calling");
    c.giver_step(run, then, &cfg);
    assert!(
        !c.is_giver_refused(beaten, &at, then + Duration::from_secs(60 * 60)),
        "refused as out of reach"
    );
    assert!(c.autoplay.growth.run.is_none(), "{}", c.autoplay.status);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_talk_answered_with_gifts_and_no_word_is_heard_and_made_once() {
    // Blargerton at the Sarcophagus of Hizk Ri: it gave the gauntlets and boots in lines of no
    // speaker's, the talk waited for a word, used it three times more, and asked after the gifts.
    let row = ac_world::quests::rows_of("hizkrisarcophagus")
        .find(|r| r.min_level == 100)
        .expect("the Sarcophagus's band from 100");
    let at = row.places[0];
    let local = at.at - ac_world::landblock_origin(at.cell);
    let mut c =
        crate::testkit::standing_in_the_field(121, at.cell, local + glam::Vec3::new(1.0, 0.0, 0.0));
    crate::testkit::standing_by(&mut c, 0x8000_0901, row.giver, 1.0);
    let now = Instant::now();
    assert!(c.start_quest_call(row, at, now));
    let run = c
        .autoplay
        .growth
        .run
        .take()
        .expect("a call on the Sarcophagus");
    c.visits.current = None;
    c.visits.finished = true;
    let cfg = c.autoplay.config.growth.clone();
    c.giver_step(run, now, &cfg);
    assert!(c.is_awaiting_answer(row.id), "asked as the wait began");
    // The gauntlets come, no word with them.
    let me = c.world.player_guid.unwrap();
    let (wcid, _) = row.gives[0];
    c.world.objects.insert(
        0x8000_0902,
        ac_world::WorldObject {
            guid: 0x8000_0902,
            name: "Ancient Armored Gauntlets".into(),
            weenie_class_id: wcid,
            stack_size: 1,
            container: Some(me),
            ..Default::default()
        },
    );
    let later = now + Duration::from_millis(300);
    c.watch_quest_answer(later);
    assert!(!c.is_awaiting_answer(row.id), "paid");
    let run = c.autoplay.growth.run.take().expect("still calling");
    c.giver_step(run, later, &cfg);
    assert!(c.autoplay.growth.run.is_none(), "{}", c.autoplay.status);
    assert!(!c.is_awaiting_answer(row.id), "asked again");
    assert_eq!(
        c.quest_log.done.get(row.id).map(|d| d.times),
        Some(1),
        "done once"
    );
}
