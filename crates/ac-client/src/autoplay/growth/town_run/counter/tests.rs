use super::*;
use crate::autoplay::growth::tests::{a_run_at_cindrue, run_to};
use crate::testkit::{
    a_counter, coin_in_the_pack, pea_in_the_pack, standing_at, vendor_beside, window_of,
    window_stocked_as, with_a_pack,
};
use ac_world::item_type;

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_follower_on_its_own_town_run_is_not_pulled_back_to_its_leader() {
    // A party restocking with everyone going: each follower makes its
    // own run while the leader goes on leading. Following ranks above
    // the run, so each time the follower closed to its following
    // distance the walk after the leader ended the run's journey, the
    // run planned it again, and the walk after the leader ended it
    // again, for the run's four minutes.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    team.follow_distance = 4.0;
    let leader_off = |metres: f32| crate::autoplay::Mate {
        name: "Leader".into(),
        leader: true,
        leads: true,
        world: me + glam::Vec3::new(metres, 0.0, 0.0),
        cell: holtburg,
        ..Default::default()
    };
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    let counter = Vec2::new(me.x + 250.0, me.y);
    assert!(
        c.grow_travel(ac_world::Place::on_map(counter), crate::travel::ARRIVE),
        "no way to the counter"
    );
    c.autoplay.growth.run = Some(run_to(counter, now));

    // The leader walks off and stops, and walks off again: the
    // follower keeps to its own walk.
    for (tick, metres) in [12.0, 3.0, 12.0, 3.0, 30.0, 3.0].into_iter().enumerate() {
        c.autoplay.team.mates = vec![leader_off(metres)];
        let plan = c.plan_now(now);
        assert!(!plan.has_goal("catch up"), "caught up at tick {tick}");
        assert!(!plan.has_goal("follow"), "followed at tick {tick}");
        assert!(
            c.traveling(),
            "its walk to the counter ended at tick {tick}"
        );
        assert!(c.grow_run_step(now, &cfg).goes_on());
        assert!(c.traveling());
    }

    // A corpse on the way does break the walk off, and the run walks
    // on once it is dealt with. Broken off again straight away, the run
    // waits a moment before planning it once more.
    c.interrupt_travel("walking to a corpse");
    assert!(c.journey_broken_off());
    assert!(c.grow_run_step(now, &cfg).goes_on());
    assert!(c.traveling(), "the run did not walk on after a corpse");
    c.interrupt_travel("walking to a corpse");
    let soon = now + Duration::from_secs(1);
    assert!(c.grow_run_step(soon, &cfg).goes_on());
    assert!(!c.traveling(), "planned again straight away");
    assert!(c.grow_run_step(now + WALK_ON_EVERY, &cfg).goes_on());
    assert!(c.traveling());

    // With no run of its own the leader is followed. The walk after it
    // ends the journey without breaking it off: nothing is to pick that
    // journey up again.
    c.autoplay.growth.run = None;
    c.autoplay.team.mates = vec![leader_off(12.0)];
    assert!(c.autoplay_follow(now, false));
    assert!(!c.traveling());
    assert!(!c.journey_broken_off());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_followers_own_town_run_goes_on_through_following_and_a_fight() {
    // Going with the leader leaves a follower's own run alone: following waits it out, the steps
    // that step aside for a leader do not step aside from it, and following beginning mid-run
    // drops none of the run's own plans.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.world.stats.level = 20;
    c.autoplay.config.enabled = true;
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let counter = Vec2::new(me.x + 250.0, me.y);
    assert!(
        c.grow_travel(ac_world::Place::on_map(counter), crate::travel::ARRIVE),
        "no way to the counter"
    );
    c.autoplay.growth.run = Some(run_to(counter, now));
    let bound_for = |c: &Client| c.traveling() && c.travel_goal_xy() == Some(counter);
    // Following begins, the leader thirty metres the other way.
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    c.autoplay.team.mates = vec![crate::autoplay::Mate {
        name: "Leader".into(),
        leader: true,
        leads: true,
        world: me - glam::Vec3::new(30.0, 0.0, 0.0),
        cell: holtburg,
        ..Default::default()
    }];
    c.tick_autoplay(now);
    assert!(bound_for(&c), "following pulled it off its run");
    // A fight breaks the walk off; once it is over the run walks on, taken up as it would be alone:
    // by "resume the journey", which steps aside for a leader only off a run of its own.
    c.remember_journey();
    c.interrupt_travel("a fight");
    let mut t = now + Duration::from_millis(100);
    c.tick_autoplay(t);
    assert_eq!(c.autoplay.step, Some("resume the journey"));
    for _ in 0..4 {
        t += Duration::from_millis(100);
        c.tick_autoplay(t);
    }
    assert!(bound_for(&c), "the run did not walk on after the fight");
    assert!(c.autoplay.growth.town_run_under_way());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_shopping_rules_start_every_counter_fresh() {
    // The rules remember what a trip offered, what was refused and
    // whether it is done, and were made afresh only when a trip
    // closed its counter. Asked once with no window open they call
    // the trip done, and a run dropped part-way leaves them where
    // they were; either way the next counter opened was closed at
    // once, with nothing sold. Now they are started fresh as each
    // counter's selling begins.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(0x5000_0001);
    let me = c.player.as_ref().unwrap().world_position();
    let now = Instant::now();
    let cfg = c.autoplay.config.growth.clone();
    // Done, and with a count from some earlier counter.
    let snap = c.vendor_snapshot(&cfg);
    c.autoplay.growth.shop.step(&snap, now);
    assert_eq!(c.autoplay.growth.shop.phase, ac_vendor::Phase::Done);
    c.autoplay.growth.shop.sold = 7;

    // A run at the counter with the pack looked over. Nothing goes
    // out on the way from there to selling, so a Step goes on
    // through it to the first act of the selling.
    let mut run = run_to(Vec2::new(me.x, me.y), now);
    run.phase = Phase::Appraising;
    run.since = now - SETTLE * 3;
    c.autoplay.growth.run = Some(run);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Selling { .. }
    ));
    assert_eq!(
        c.autoplay.growth.shop.phase,
        ac_vendor::Phase::Walking,
        "the rules were not started fresh"
    );
    assert_eq!(c.autoplay.growth.shop.sold, 0);
    assert_eq!(c.town_run_view(now).unwrap().sold, 0);

    // Waiting for a window is a wait; asking again after the
    // counter's time is up is an act.
    let mut run = run_to(Vec2::new(me.x, me.y), now);
    run.phase = Phase::Opening {
        guid: 0x8000_0001,
        tries: 1,
        busy: None,
        asked_over: 0,
    };
    c.autoplay.growth.run = Some(run);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    assert_eq!(c.town_run_view(now).unwrap().phase, "Opening");
    let later = now + VENDOR_OPEN_TIMEOUT + Duration::from_secs(1);
    assert_eq!(c.grow_run_step(later, &cfg), Turn::Acted);
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Opening { tries: 2, .. }
    ));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_that_buys_none_of_the_loot_is_walked_past_on_a_run_to_sell() {
    // At the counter, with the window open, the pack looked over
    // and nothing on the sale list: the run used to stand there and
    // sell nothing, say "sold 0 item(s)", and walk home with the
    // peas. It says who would not buy them and goes on to who will.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    with_a_pack(&mut c, 20);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Lead Pea", 8329, 500);
    let cfg = c.autoplay.config.growth.clone();
    assert_eq!(c.salables(&cfg).len(), 2, "the peas are for a counter");
    let me = c.player.as_ref().unwrap().world_position();
    let me = Vec2::new(me.x, me.y);
    let now = Instant::now();
    let rakk = 0x8000_0002;
    vendor_beside(
        &mut c,
        rakk,
        "Rakk the Peddler",
        glam::Vec3::new(1.0, 0.0, 0.0),
    );
    // A tailor's window: armour and clothing, no components.
    let mut window = window_of(rakk);
    window.item_types = item_type::ARMOR | item_type::CLOTHING;
    c.world.open_vendor = Some(window);
    assert!(c.sale_list(&cfg).is_empty(), "Rakk buys peas");

    let mut run = run_to(me, now);
    run.vendor = "Rakk the Peddler".into();
    run.phase = Phase::Appraising;
    run.since = now - SETTLE * 3;
    // Its third counter already: a fourth is made, as runs have no cap on stops.
    run.stops = 3;
    c.autoplay.growth.run = Some(run);
    c.grow_run_step(now, &cfg);
    assert!(
        c.autoplay
            .status
            .contains("Rakk the Peddler buys none of this"),
        "{}",
        c.autoplay.status
    );
    assert!(c.world.open_vendor.is_none(), "the window was left open");
    assert!(
        c.autoplay.growth.skip_vendors.held(&spot(me), now),
        "Rakk is not left alone"
    );
    // And left alone past the next run, which follows with no wait: on the half minute a
    // blocked counter gets, tidied away at the end of the run, Rakk was chosen again.
    assert!(
        c.autoplay
            .growth
            .skip_vendors
            .held(&spot(me), now + BUYS_NONE_HOLD - Duration::from_secs(1)),
        "Rakk is the next run's counter"
    );
    // Not standing at Rakk's counter selling nothing: on to a
    // counter that buys peas, of which Holtburg has one.
    let on = c
        .autoplay
        .growth
        .run
        .as_ref()
        .expect("walked home with the peas");
    assert_eq!(on.vendor, "Archmage Cindrue");
    assert_eq!(on.stops, 4);
    assert_eq!(on.errand, Errand::Sell);
    assert!(c.traveling());

    // A run made to buy stays and shops: the counter is the one the
    // player opened, or the one with the tapers on the shelf.
    c.town_run_stop(now);
    c.world.open_vendor = Some({
        let mut w = window_of(rakk);
        w.item_types = item_type::ARMOR;
        w
    });
    let mut run = run_to(me, now);
    run.vendor = "Rakk the Peddler".into();
    run.errand = Errand::Buy;
    run.phase = Phase::Appraising;
    run.since = now - SETTLE * 3;
    c.autoplay.growth.run = Some(run);
    c.grow_run_step(now, &cfg);
    let stayed = c.autoplay.growth.run.as_ref().expect("the run ended");
    assert_eq!(stayed.vendor, "Rakk the Peddler");
    assert!(matches!(stayed.phase, Phase::Selling { .. }));
}

#[test]
fn a_use_turned_away_for_our_own_cast_is_sent_over_not_given_up() {
    use OnOpening::*;
    let (open, shut) = (true, false);
    let (flying, landed) = (true, false);
    let soon = Duration::from_secs(1);
    let long = VENDOR_OPEN_TIMEOUT + Duration::from_secs(1);
    // An open window ends the wait whatever else is going on.
    assert_eq!(on_opening(open, Some(soon), flying, 0, long, 2), Opened);
    // Turned away as busy: wait for our own cast, then a cast's
    // length more (the counter's UseDone frees the slot early), then
    // ask over -- and the retry is not spent, however long it took.
    assert_eq!(on_opening(shut, Some(soon), flying, 0, soon, 1), Wait);
    assert_eq!(on_opening(shut, Some(soon), landed, 0, soon, 1), Wait);
    assert_eq!(on_opening(shut, Some(soon), flying, 0, long, 1), Wait);
    assert_eq!(
        on_opening(shut, Some(BUSY_REASK), landed, 0, long, 1),
        AskOver
    );
    assert_eq!(
        on_opening(shut, Some(BUSY_REASK), landed, 0, long, 2),
        AskOver
    );
    // A counter that keeps saying busy with nothing of ours in the
    // air is taken at its word: the ordinary silence rules apply.
    assert_eq!(
        on_opening(shut, Some(BUSY_REASK), landed, BUSY_ASKS, soon, 1),
        Wait
    );
    assert_eq!(
        on_opening(shut, Some(BUSY_REASK), landed, BUSY_ASKS, long, 1),
        AskAgain
    );
    assert_eq!(
        on_opening(shut, Some(BUSY_REASK), landed, BUSY_ASKS, long, 2),
        GiveUp
    );
    // Silence: one more ask, then the counter is given up.
    assert_eq!(on_opening(shut, None, landed, 0, soon, 1), Wait);
    assert_eq!(on_opening(shut, None, landed, 0, long, 1), AskAgain);
    assert_eq!(on_opening(shut, None, landed, 0, long, 2), GiveUp);
}

#[test]
fn the_counter_is_stood_at_from_the_use_to_the_window_closing() {
    let opening = Phase::Opening {
        guid: 1,
        tries: 1,
        busy: None,
        asked_over: 0,
    };
    let selling = Phase::Selling { sent: Vec::new() };
    assert_eq!(
        counter_asked(Some(&Phase::Going), Some(2)),
        None,
        "still walking: a window open now is one left over"
    );
    assert_eq!(counter_asked(Some(&opening), None), Some(1));
    assert_eq!(counter_asked(Some(&Phase::Appraising), Some(1)), Some(1));
    assert_eq!(counter_asked(Some(&selling), Some(1)), Some(1));
    assert_eq!(
        counter_asked(None, Some(2)),
        Some(2),
        "a window open by hand"
    );
    assert_eq!(counter_asked(None, None), None);
}

#[test]
fn only_the_mmd_is_ever_made_into_notes() {
    // Blargerton bought 209 X notes (1,000s) at a counter without an MMD: the largest note on a
    // shelf was taken for the counter's note. Only the MMD is bought, by its own weenie.
    let mut c = crate::testkit::offline_client();
    with_a_pack(&mut c, 20);
    for (n, amount) in [25_000; 8].into_iter().chain([1_307]).enumerate() {
        coin_in_the_pack(&mut c, 0x8000_0100 + n as u32, amount);
    }
    let cfg = c.autoplay.config.growth.clone();
    // Sedor Wystan shelves the 100, 500 and 1,000 notes, no MMD: no notes.
    let sedor = 0x7a9b_4026;
    c.world.open_vendor = Some(window_stocked_as(sedor, "Sedor Wystan the Blacksmith"));
    let snap = c.vendor_snapshot(&cfg);
    let counter = snap.counter.as_ref().expect("no counter");
    assert_eq!((counter.note_face, counter.note_wcid), (None, None));
    let next = ac_vendor::Run::new().step(&snap, Instant::now());
    assert!(
        !matches!(next.act, Some(ac_vendor::Act::Buy { .. })),
        "{:?} -- {}",
        next.act,
        next.saying
    );
    // Archmage Cindrue shelves the MMD: 301,307 of takings go into one, and the purchase names
    // its line.
    for n in 9..13 {
        coin_in_the_pack(&mut c, 0x8000_0100 + n, 25_000);
    }
    let cindrue = 0x7a9b_4027;
    c.world.open_vendor = Some(window_stocked_as(cindrue, "Archmage Cindrue"));
    let snap = c.vendor_snapshot(&cfg);
    let counter = snap.counter.as_ref().expect("no counter");
    assert_eq!(counter.note_wcid, Some(ac_world::shops::MMD));
    let next = ac_vendor::Run::new().step(&snap, Instant::now());
    let Some(ac_vendor::Act::Buy { wcid, count }) = next.act else {
        panic!("no MMD made: {:?} -- {}", next.act, next.saying);
    };
    assert_eq!(wcid, ac_world::shops::MMD);
    assert_eq!(count, 1, "{}", next.saying);
    let line = c.world.open_vendor.as_ref().and_then(|v| {
        v.items
            .iter()
            .find(|w| w.desc.weenie_class_id == ac_world::shops::MMD)
            .map(|w| w.guid)
    });
    assert!(c.do_vendor_act(&ac_vendor::Act::Buy { wcid, count }, &next.saying));
    let (_, msg) = c.session.queued().last().expect("nothing went out");
    let line = line.expect("no MMD on the shelf").to_le_bytes();
    assert!(
        msg.windows(4).any(|w| w == line),
        "the purchase did not name the MMD's line"
    );
}

/// The GameActions queued so far, by action code, oldest first.
fn actions_queued(c: &Client) -> Vec<u32> {
    let game_action = ac_net::messages::opcode::GAME_ACTION.to_le_bytes();
    c.session
        .queued()
        .iter()
        .filter(|(_, m)| m.starts_with(&game_action))
        .filter_map(|(_, m)| Some(u32::from_le_bytes(m.get(8..12)?.try_into().ok()?)))
        .collect()
}

/// A scroll in the pack, taken to sell: an archmage buys those.
fn scroll_to_sell(c: &mut Client, guid: u32) {
    let me = c.world.player_guid.unwrap();
    c.world.objects.insert(
        guid,
        ac_world::WorldObject {
            guid,
            name: "Scroll of Focus Other VI".into(),
            weenie_class_id: 2678,
            item_type: item_type::WRITABLE,
            value: 640,
            stack_size: 1,
            max_stack_size: 1,
            container: Some(me),
            ..Default::default()
        },
    );
    let stats = c.stats_of(guid).unwrap();
    c.autoplay.tag(&stats, crate::autoplay::LootAction::Sell);
}

/// A run selling at Archmage Cindrue's open window (she shelves the MMD), two slots free, with
/// 300,000 in coin and a cap to sell.
fn selling_at_cindrue(now: Instant) -> Client {
    let here = glam::Vec3::new(84.0, 7.1, 94.0);
    let mut c = standing_at(0xA9B4_0019, here);
    with_a_pack(&mut c, 15);
    for n in 0..12 {
        coin_in_the_pack(&mut c, 0x8000_0100 + n, 25_000);
    }
    scroll_to_sell(&mut c, 0x8000_0200);
    let cindrue = 0x7a9b_4027;
    let name = "Archmage Cindrue";
    a_counter(&mut c, cindrue, name, here);
    c.world.open_vendor = Some(window_stocked_as(cindrue, name));
    let me = c.player.as_ref().unwrap().world_position();
    let mut run = run_to(Vec2::new(me.x, me.y), now);
    run.vendor = name.into();
    run.phase = Phase::Selling { sent: Vec::new() };
    c.autoplay.growth.run = Some(run);
    c
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_purchase_the_counter_refused_is_not_sent_again() {
    // The server turns a purchase down in words and then sends its UseDone, which frees the
    // run to ask again of a pack that has not changed: told of the words, the rules go on to
    // the selling instead of sending the same purchase on every answer.
    let now = Instant::now();
    let mut c = selling_at_cindrue(now);
    let cfg = c.autoplay.config.growth.clone();
    assert_eq!(c.vendor_snapshot(&cfg).slots_free, 2);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert_eq!(
        actions_queued(&c).last(),
        Some(&ac_net::messages::action::BUY),
        "{}",
        c.autoplay.growth.last_saying
    );
    c.hear_refusal("You do not have enough pack space to buy that!", now);
    c.autoplay.cast_answered();
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert_eq!(
        actions_queued(&c).last(),
        Some(&ac_net::messages::action::SELL),
        "{}",
        c.autoplay.growth.last_saying
    );
    for _ in 0..20 {
        c.autoplay.cast_answered();
        c.grow_run_step(now, &cfg);
    }
    let buys = actions_queued(&c)
        .into_iter()
        .filter(|a| *a == ac_net::messages::action::BUY)
        .count();
    assert_eq!(buys, 1, "the refused purchase went out again");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_selling_at_a_counter_ends_on_its_own_clock() {
    // An act the counter keeps turning down without a word the rules read is asked again on
    // every answer. The selling's clock runs from its first act, and the acts along the way do
    // not wind it back: once it runs out the run leaves the counter, saying why.
    let now = Instant::now();
    let mut c = selling_at_cindrue(now);
    let cfg = c.autoplay.config.growth.clone();
    let soon = now + Duration::from_secs(10);
    assert_eq!(c.grow_run_step(soon, &cfg), Turn::Acted);
    let run = c.autoplay.growth.run.as_ref().expect("the run ended");
    assert_eq!(run.since, now, "an act wound the clock back");
    let at = run.at;
    c.autoplay.cast_answered();
    let late = now + SELLING_TIMEOUT + Duration::from_secs(1);
    let sent = c.session.actions_sent();
    c.grow_run_step(late, &cfg);
    assert_eq!(c.session.actions_sent(), sent, "asked the counter again");
    assert!(c.world.open_vendor.is_none(), "the window was left open");
    assert!(
        c.autoplay.growth.run.as_ref().is_none_or(|r| r.at != at),
        "still at the counter"
    );
    assert!(
        c.autoplay.growth.skip_vendors.held(&spot(at), late),
        "the counter is not left alone"
    );
    assert!(
        c.autoplay
            .noted
            .iter()
            .any(|(t, _)| t.contains("taking too long to trade with")),
        "{:?}",
        c.autoplay.noted
    );
}

/// A weenie error as the server sends it, as a game event body.
fn weenie_error(code: u32) -> Vec<u8> {
    let mut w = ac_net::wire::Writer::new();
    w.u32(0x5000_0001)
        .u32(0)
        .u32(ac_net::messages::event::WEENIE_ERROR)
        .u32(code);
    w.finish()
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_that_said_busy_is_asked_again_once_the_cast_lands() {
    // +Vesperi's Use of Archmage Cindrue went out with a protection
    // still going up, ACE turned it away as YoureTooBusy, and the
    // run read the counter's silence as a counter that would not
    // trade: one retry spent on the same refusal, then the counter
    // held off as no use, the peas still in the pack.
    let holtburg = 0xA9B4_0019;
    let here = glam::Vec3::new(84.0, 7.1, 94.0);
    let mut c = standing_at(holtburg, here);
    c.world.player_guid = Some(0x5000_0001);
    let me = c.player.as_ref().unwrap().world_position();
    let cfg = Growth::default();
    let now = Instant::now();
    let cindrue = 0x7a9b_4033;
    a_counter(&mut c, cindrue, "Archmage Cindrue", here);
    let mut run = run_to(Vec2::new(me.x, me.y), now);
    run.vendor = "Archmage Cindrue".into();
    run.phase = Phase::Opening {
        guid: cindrue,
        tries: 1,
        busy: None,
        asked_over: 0,
    };
    c.autoplay.growth.run = Some(run);
    // A cast is in the air, and the counter says so.
    c.autoplay.cast_sent = Some(now);
    c.chat_message(
        ac_net::messages::opcode::GAME_EVENT,
        &weenie_error(crate::YOURE_TOO_BUSY),
    );
    assert!(
        matches!(
            c.autoplay.growth.run.as_ref().unwrap().phase,
            Phase::Opening { busy: Some(_), .. }
        ),
        "the refusal was not heard as ours"
    );
    let sent = c.session.actions_sent();
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    assert!(
        c.town_run_view(now)
            .unwrap()
            .saying
            .contains("turned the Use away"),
        "the wait is not said"
    );
    // The counter's own UseDone frees the slot a moment after the
    // refusal, with the cast still going up: the ask waits a cast's
    // length after the refusal as well as for the slot.
    c.autoplay.cast_sent = None;
    let soon = now + Duration::from_secs(1);
    assert_eq!(c.grow_run_step(soon, &cfg), Turn::Waited);
    assert_eq!(
        c.session.actions_sent(),
        sent,
        "the Use went out into the cast"
    );
    // Long past the counter's time, with a cast in the air again:
    // no retry is spent and nothing is given up.
    let late = now + VENDOR_OPEN_TIMEOUT + Duration::from_secs(1);
    c.autoplay.cast_sent = Some(late);
    assert_eq!(c.grow_run_step(late, &cfg), Turn::Waited);
    assert_eq!(
        c.session.actions_sent(),
        sent,
        "the Use went out into the cast"
    );
    // The cast lands: the Use goes out again.
    c.autoplay.cast_sent = None;
    let landed = late;
    assert_eq!(c.grow_run_step(landed, &cfg), Turn::Acted);
    assert_eq!(
        c.session.actions_sent(),
        sent + 1,
        "the Use was not sent over"
    );
    let run = c.autoplay.growth.run.as_ref().expect("the run goes on");
    assert!(
        matches!(
            run.phase,
            Phase::Opening {
                tries: 1,
                busy: None,
                asked_over: 1,
                ..
            }
        ),
        "the retry was spent, or the refusal kept: {:?}",
        run.phase
    );
    assert_eq!(run.since, landed, "the counter's time did not start over");
    assert!(
        !c.autoplay.growth.skip_vendors.held(&spot(run.at), landed),
        "the counter was held off as no use"
    );
    // Silence from here on is the counter's own: the ordinary
    // retry, then given up.
    let quiet = landed + VENDOR_OPEN_TIMEOUT + Duration::from_secs(1);
    assert_eq!(c.grow_run_step(quiet, &cfg), Turn::Acted);
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Opening { tries: 2, .. }
    ));
    let quieter = quiet + VENDOR_OPEN_TIMEOUT + Duration::from_secs(1);
    c.grow_run_step(quieter, &cfg);
    assert!(
        c.autoplay
            .growth
            .skip_vendors
            .held(&spot(Vec2::new(me.x, me.y)), quieter),
        "a counter that never answered was not held off"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_use_waits_for_a_cast_on_the_walk_in_to_land() {
    // The first Use went out the moment the character stood at
    // the counter, whatever was in the air: a protection put back
    // on the walk in met it with its recoil, and the counter turned
    // the Use away for it.
    let now = Instant::now();
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(0x5000_0001);
    let cfg = Growth::default();
    a_run_at_cindrue(&mut c, Phase::Going, now);
    c.autoplay.cast_sent = Some(now);
    let sent = c.session.actions_sent();
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    assert_eq!(
        c.session.actions_sent(),
        sent,
        "the Use went out into the cast"
    );
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Going
    ));
    // The cast lands: the counter is asked.
    c.autoplay.cast_sent = None;
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert_eq!(c.session.actions_sent(), sent + 1, "the Use was not sent");
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Opening { .. }
    ));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_counter_waiting_on_the_slot_gets_it_before_a_top_up() {
    // Live the run stood 31-55 s at the counter: each time the slot freed, the urgent pass's
    // top-up took it first, and the Use waited on that cast.
    let now = Instant::now();
    let (mut c, spell) = crate::testkit::a_caster_with_a_buff_due(now);
    c.autoplay.config.enabled = true;
    let sp = c.assets.spell_table().unwrap().get(spell).unwrap().clone();
    // Up with 200 s left: inside top_up_within, past never_below.
    c.world.stats.enchantments = vec![ac_world::stats::Enchantment {
        spell_id: spell as u16,
        category: sp.category as u16,
        power: sp.power,
        start_time: 0.0,
        duration: 200.0,
        received: Some(1000.0),
        ..Default::default()
    }];
    assert!(c.due_buff(300.0, now).is_some(), "no top-up due");
    a_run_at_cindrue(&mut c, Phase::Going, now);
    c.autoplay.cast_sent = Some(now);
    c.tick_autoplay(now);
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Going
    ));
    // The cast lands: the counter is asked, and the top-up waits its turn.
    c.autoplay.cast_answered();
    let freed = now + Duration::from_millis(200);
    c.tick_autoplay(freed);
    let use_ = ac_net::messages::action::USE;
    assert_eq!(
        actions_queued(&c).last(),
        Some(&use_),
        "the slot went to {:?}",
        c.autoplay.step
    );
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Opening { .. }
    ));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_swing_in_the_air_does_not_hold_the_ask() {
    // ACE is never busy for a swing, and a swing's answer can go
    // missing: read raw, one lost AttackDone parked a busy wait in
    // Opening with no clock at all.
    let now = Instant::now();
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(0x5000_0001);
    let cfg = Growth::default();
    let cindrue = 0x7a9b_4033;
    a_run_at_cindrue(
        &mut c,
        Phase::Opening {
            guid: cindrue,
            tries: 1,
            busy: Some(now),
            asked_over: 0,
        },
        now,
    );
    c.attack_pending = true;
    c.autoplay.cast_sent = None;
    let sent = c.session.actions_sent();
    let later = now + BUSY_REASK;
    assert_eq!(
        c.grow_run_step(later, &cfg),
        Turn::Acted,
        "the ask waited on a swing"
    );
    assert_eq!(
        c.session.actions_sent(),
        sent + 1,
        "the Use was not sent over"
    );
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Opening {
            busy: None,
            asked_over: 1,
            ..
        }
    ));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_no_journey_reaches_is_passed_at_once() {
    // On the way to a counter, the journey's last walk (up to the Tusker ledge, which no walk
    // reaches) is refused on its first frame: the run goes on past it on the next turn, with no
    // walk clock.
    let now = Instant::now();
    // A body that may not fly: one that may flies the walk (a_walk_with_no_way_is_flown_by_a_body_that_may_fly).
    let (mut c, ledge) = crate::testkit::under_the_ledge(20);
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let cfg = Growth::default();
    let far = ledge.at.truncate() + Vec2::new(2_000.0, 0.0);
    let mut run = crate::autoplay::growth::tests::run_to(far, now);
    run.vendor = "Far Trader".into();
    c.autoplay.growth.run = Some(run);
    let trip = ac_world::trip::Trip {
        steps: vec![ac_world::trip::Step::Walk(ledge)],
        seconds: 5.0,
    };
    let goal = crate::Goal::At {
        place: ledge,
        within: 1.5,
    };
    c.start_trip(crate::Owner::Step("town run"), trip, goal);
    let walked = c.walk_journey(now);
    assert!(matches!(walked, Some(Did::Blocked(_))), "{walked:?}");
    assert!(!c.traveling(), "the journey was not refused");
    c.autoplay.running = Some("town run");
    c.grow_run_step(now, &cfg);
    assert_ne!(
        c.autoplay.growth.run.as_ref().map(|r| r.vendor.as_str()),
        Some("Far Trader"),
        "still on the way: {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_with_no_way_up_to_it_is_given_up() {
    // A walk up that gets nowhere is given up by the slot's one clock, and the run goes on.
    let now = Instant::now();
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(0x5000_0001);
    let cfg = Growth::default();
    a_run_at_cindrue(&mut c, Phase::Going, now);
    // She stands 5 m off, past the counter's reach, and the character never gets nearer.
    let cindrue = 0x7a9b_4033;
    c.world
        .objects
        .get_mut(&cindrue)
        .unwrap()
        .position
        .as_mut()
        .unwrap()
        .local = glam::Vec3::new(89.0, 7.1, 94.0);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Acted);
    assert_eq!(c.autoplay.status, "walking up to Archmage Cindrue");
    let later = now + crate::GIVE_UP_AFTER + Duration::from_secs(1);
    c.grow_run_step(later, &cfg);
    assert_ne!(
        c.autoplay.growth.run.as_ref().map(|r| r.vendor.as_str()),
        Some("Archmage Cindrue"),
        "still walking up to her"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_no_walk_reaches_is_passed_at_once() {
    // A counter up on the Tusker ground's ledge, which no walk reaches: refused on the first ask,
    // and the run goes on to its next counter in the same tick.
    let now = Instant::now();
    let (mut c, ledge) = crate::testkit::under_the_ledge(20);
    let cfg = Growth::default();
    let vendor = 0x7a9b_4099;
    crate::testkit::a_counter(&mut c, vendor, "Ledge Trader", ledge.at);
    c.world.objects.get_mut(&vendor).unwrap().position =
        crate::testkit::placed(ledge.cell, ledge.at);
    let mut run = crate::autoplay::growth::tests::run_to(ledge.at.truncate(), now);
    run.vendor = "Ledge Trader".into();
    c.autoplay.growth.run = Some(run);
    c.grow_run_step(now, &cfg);
    assert_ne!(
        c.autoplay.growth.run.as_ref().map(|r| r.vendor.as_str()),
        Some("Ledge Trader"),
        "still on the walk up: {}",
        c.autoplay.status
    );
    assert!(
        c.walk_frame.is_none() && !c.is_walking(),
        "walked at the ledge"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_on_a_deck_up_a_ramp_is_walked_up_to() {
    // Oolutanga's Refuge: the Jeweler stands on a deck 11.5 m over the ground, reached by a
    // ramp 1.4 m wide 90 m off and the decks' bridges. A character under him used him from there.
    use glam::Vec3;
    let o = ac_world::landblock_origin(0xF682_0000);
    let mut c =
        crate::testkit::standing_in_the_field(37, 0xF682_001A, Vec3::new(81.9, 28.56, 51.93));
    let jeweler = 0x7F68_2008;
    crate::testkit::a_counter(
        &mut c,
        jeweler,
        "Jeweler",
        Vec3::new(81.9037, 28.5586, 63.4465),
    );
    c.world
        .objects
        .get_mut(&jeweler)
        .unwrap()
        .position
        .as_mut()
        .unwrap()
        .cell = 0xF682_001A;
    let at = o + Vec3::new(81.9037, 28.5586, 63.4465);
    let t0 = Instant::now();
    let mut run = crate::autoplay::growth::tests::run_to(at.truncate(), t0);
    run.vendor = "Jeweler".into();
    c.autoplay.growth.run = Some(run);
    let cfg = crate::autoplay::growth::Growth::default();
    let dt = 0.05;
    for frame in 0..(90.0 / dt) as u32 {
        let now = t0 + std::time::Duration::from_secs_f32(frame as f32 * dt);
        if frame % 6 == 0 {
            c.grow_town_run(now, &cfg);
        }
        c.tick_player(crate::player::Input::default(), dt, now);
        let me = c.my_position().unwrap();
        if let Some(used) = c.last_used {
            assert_eq!(used, jeweler);
            assert!(
                me.distance(at) <= COUNTER_REACH,
                "used from {:.1?}, {:.1} m off",
                me - o,
                me.distance(at)
            );
            return;
        }
    }
    let me = c.my_position().unwrap();
    panic!(
        "never got to him: at {:.1?}, {:.1} m off; {}",
        me - o,
        me.distance(at),
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_not_yet_seen_on_arrival_is_waited_for_before_it_is_not_here() {
    // Blargerton came out of a portal by Archmage Philomon, the one with Pyreal Scarabs: 0.2 s
    // later, nothing described round the landing yet, the run called him "not here" and ended.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.my_position().unwrap();
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    let mut run = run_to(Vec2::new(me.x + 5.0, me.y), now);
    run.vendor = "Archmage Philomon".into();
    c.autoplay.growth.run = Some(run);
    assert_eq!(c.grow_run_step(now, &cfg), Turn::Waited);
    let waits = |c: &Client| {
        c.autoplay
            .growth
            .run
            .as_ref()
            .is_some_and(|r| r.vendor == "Archmage Philomon")
    };
    assert!(waits(&c), "not here at once");
    let soon = now + Duration::from_secs(5);
    assert_eq!(c.grow_run_step(soon, &cfg), Turn::Waited);
    assert!(waits(&c), "not here in 5 s");
    let later = now + DESCRIBED_WITHIN + Duration::from_secs(1);
    c.grow_run_step(later, &cfg);
    let gone = c
        .autoplay
        .growth
        .run
        .as_ref()
        .is_none_or(|r| r.vendor != "Archmage Philomon");
    assert!(gone, "waited for ever for a counter that is not there");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_out_of_sight_is_walked_to_and_no_other_vendor_stands_in() {
    // Martine's Retreat: the journey stops 35 m from Sialla Jiro, out of the server's sight, with
    // Ichi Ji described 8 m off behind his own counter. The run walked up to Ichi Ji and gave up.
    use glam::Vec3;
    let o = ac_world::landblock_origin(0x5660_0000);
    let mut c = crate::testkit::standing_in_the_field(
        50,
        0x5660_0167,
        Vec3::new(16_631.414, 18_412.508, 0.0) - o,
    );
    let (ichi, sialla) = (0x7566_000D, 0x7566_000E);
    let vendor = |guid: u32, name: &str, cell: u32, local: Vec3| {
        let mut v = crate::testkit::creature(guid, name);
        v.object_desc_flags = ac_world::object_desc_flags::VENDOR;
        v.position = Some(ac_world::object::Position::new_flat(cell, local));
        v
    };
    let ichi_ji = vendor(ichi, "Ichi Ji", 0x5660_0176, Vec3::new(127.3, -27.5, 0.0));
    c.world.objects.insert(ichi, ichi_ji);
    let at = o + Vec3::new(87.2, -32.7, 0.0);
    let t0 = Instant::now();
    let mut run = crate::autoplay::growth::tests::run_to(at.truncate(), t0);
    run.vendor = "Sialla Jiro".into();
    c.autoplay.growth.run = Some(run);
    let cfg = crate::autoplay::growth::Growth::default();
    let dt = 0.05;
    for frame in 0..(60.0 / dt) as u32 {
        let now = t0 + Duration::from_secs_f32(frame as f32 * dt);
        let me = c.my_position().unwrap();
        // The server describes her once her cell is in sight: here, once near.
        if me.distance(at) < 15.0 && !c.world.objects.contains_key(&sialla) {
            let her = vendor(sialla, "Sialla Jiro", 0x5660_0156, at - o);
            c.world.objects.insert(sialla, her);
        }
        if frame % 6 == 0 {
            c.grow_town_run(now, &cfg);
        }
        c.tick_player(crate::player::Input::default(), dt, now);
        if let Some(used) = c.last_used {
            assert_eq!(used, sialla, "asked another counter");
            return;
        }
        assert!(
            c.autoplay.growth.run.is_some(),
            "the run ended: {}",
            c.autoplay.status
        );
    }
    let me = c.my_position().unwrap();
    panic!(
        "never got to her: {:.1} m off; {}",
        me.distance(at),
        c.autoplay.status
    );
}
