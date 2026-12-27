use super::*;
use crate::autoplay::growth::needs::NeedKind;
use crate::autoplay::growth::tests::{need, run_to};
use crate::logistics;
use crate::testkit::{
    coin_in_the_pack, pea_in_the_pack, shop_named, standing_at, thing_in_the_pack, with_a_buy_list,
    with_a_pack,
};

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_town_run_between_journeys_is_not_taken_exploring_or_back_to_the_area() {
    // Underground, a corpse on the way ends the run's journey, and
    // exploring ranks above the run: a room chosen then kept the tick
    // for good, so the run never planned its walk again and its clock
    // was never read. Keeping to a hunting area ranks above the run as
    // well, and would have walked the character back to it.
    let renald = Vec2::new(32_587.2, 34_578.3);
    let now = Instant::now();

    // Where the Holtburg Dungeon's portal drops a character.
    let mut c = standing_at(0x01F6_0289, glam::Vec3::new(96.7, -10.0, 0.0));
    c.autoplay.growth.run = Some(run_to(renald, now));
    assert!(!c.traveling());
    c.autoplay.config.enabled = true;
    assert!(
        !c.plan_now(now).has_goal("explore"),
        "went exploring on a run to town"
    );
    // With no run, the same dungeon is explored.
    c.autoplay.growth.run = None;
    assert!(c.plan_now(now).has_goal("explore"));
    assert!(c.autoplay_explore(now));

    // Outdoors by the Holtburg lifestone, a field to hunt 40 m off.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let (x, y) = (me.x + 40.0, me.y);
    let fight = &mut c.autoplay.config.fight;
    fight.enabled = true;
    fight.area = Some(crate::hunt::HuntArea {
        name: "the field".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![[x, y], [x + 30.0, y], [x + 30.0, y + 30.0], [x, y + 30.0]],
        },
    });
    c.autoplay.growth.run = Some(run_to(renald, now));
    assert!(
        !c.plan_now(now).has_goal("keep to the area"),
        "walked back to the area on a run to town"
    );
    assert!(c.going.is_none());
    // With no run, outside the field, it goes back to it.
    c.autoplay.growth.run = None;
    assert!(c.autoplay_keep_to_area(now));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pursued_quest_leaves_the_area() {
    // Blargerton, set off for Qin Xikit's Crown, was walked back to his area "test2" mid-journey.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let me = c.player.as_ref().unwrap().world_position();
    let (x, y) = (me.x + 40.0, me.y);
    let fight = &mut c.autoplay.config.fight;
    fight.enabled = true;
    fight.area = Some(crate::hunt::HuntArea {
        name: "the field".into(),
        shape: crate::hunt::Shape::Outline {
            points: vec![[x, y], [x + 30.0, y], [x + 30.0, y + 30.0], [x, y + 30.0]],
        },
    });
    let mut line = crate::autoplay::PursuitLine {
        id: "qinxikitcomplete".into(),
        title: "You've received the reward for the Qin Xikit Temple.".into(),
        step: crate::autoplay::PursuitStep::Hunt {
            landblock: 0x00F2,
            creature: "Burun Ruuk Fiend".into(),
            place: "dungeon 00F2".into(),
            more: 1,
        },
        working: true,
        via: None,
    };
    c.pursuit = vec![line.clone()];
    let now = Instant::now();
    assert!(
        !c.plan_now(now).has_goal("keep to the area"),
        "walked back mid-quest"
    );
    // Passed over, it is not worked: back to the area.
    line.working = false;
    c.pursuit = vec![line];
    assert!(c.autoplay_keep_to_area(now));
}

#[test]
fn a_run_that_could_not_get_there_is_tried_again_once_its_wait_is_up() {
    // A run that really cannot reach its counter comes home with
    // nothing, so it is futile, and the counter is left alone for a
    // while. Neither is for good: the next run is due once the wait
    // between runs is up, and the counter can be chosen again by then.
    let t0 = Instant::now();
    let renald = spot(Vec2::new(32_587.2, 34_578.3));
    let mut skip = crate::did::Patience::new();
    skip.note(
        renald,
        &crate::did::Did::blocked("that counter was no use"),
        t0,
    );
    let wait = wait_between_runs(true);
    assert!(wait > Duration::ZERO, "straight back to the same counter");
    assert!(
        !skip.held(&renald, t0 + wait),
        "the counter is still skipped when the next run is due"
    );
    // One that did buy or sell something may go again at once: a recall makes the trip.
    assert_eq!(wait_between_runs(false), Duration::ZERO);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_full_pack_goes_only_to_a_counter_that_helps() {
    // Blargerton sold at the archmage and his pack stayed full of what he keeps: the run went on
    // round the nearest counters, grocer, barkeepers and a Wedding Planner, doing nothing at each.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 2 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    crate::testkit::thing_in_the_pack(&mut c, 0x8000_0011, "Keepsake", 1);
    let cfg = c.autoplay.config.growth.clone();
    assert!(c.pack_low_on_room());
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    // The peas sold; the keepsake keeps the pack full, and there is nothing to sell or buy.
    c.world.objects.remove(&0x8000_0010);
    with_a_pack(&mut c, 1 + keep);
    assert!(c.pack_low_on_room());
    assert!(c.salables(&cfg).is_empty());
    let run = c.autoplay.growth.run.take().expect("no run");
    let first = run.vendor.clone();
    c.grow_run_next(run, now, &cfg, None);
    let next = c.autoplay.growth.run.as_ref().map(|r| r.vendor.clone());
    assert!(
        next.is_none() || next.as_deref() == Some(first.as_str()),
        "on to {next:?}, with nothing to sell or buy there"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn loot_for_a_counter_alone_never_sends_a_roomy_pack_to_town() {
    // The user's rule: a run is for a full pack, too much weight or supplies to buy. Ten
    // thousand pyreals of peas in a roomy pack, nothing short, an hour on: still hunting.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    with_a_pack(&mut c, 50);
    for (k, guid) in (0x8000_0010..0x8000_0014).enumerate() {
        pea_in_the_pack(&mut c, guid, "Iron Pea", 8328, 2_500 + k as u32);
    }
    let cfg = c.autoplay.config.growth.clone();
    assert!(!c.pack_low_on_room() && !c.laden(&cfg));
    let now = Instant::now();
    for later in [now, now + Duration::from_secs(60 * 60)] {
        assert!(!c.grow_town_run(later, &cfg));
        assert!(
            c.autoplay
                .growth
                .held_back
                .contains("4 thing(s) for a counter, sold on the next run"),
            "{}",
            c.autoplay.growth.held_back
        );
    }
    // The pack running low on room is a reason, and the peas go with it.
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 4 + keep);
    assert!(c.pack_low_on_room());
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.as_ref().expect("no run");
    assert_eq!(run.errand, Errand::Sell);
    assert_eq!(run.reason, "the pack is full");
    assert_eq!(run.vendor, "Archmage Cindrue");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pack_full_of_what_it_keeps_is_no_reason_to_go_to_town() {
    // The user's rule: sell when there is something to sell, buy when something is needed.
    // Blargerton's pack filled with scrolls and armour the profile keeps; every corpse put it back
    // under the line and he went to town for one 399-pyreal thing, or for nothing.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 4 + keep);
    for guid in 0x8000_0010..0x8000_0014 {
        crate::testkit::thing_in_the_pack(&mut c, guid, "Pathwarden Helm", 1);
    }
    let cfg = c.autoplay.config.growth.clone();
    assert!(c.pack_low_on_room());
    assert!(
        !c.grow_town_run(Instant::now(), &cfg),
        "went to town to sell nothing"
    );
    assert!(c.autoplay.growth.run.is_none());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_urgent_need_comes_before_the_loot_and_the_loot_is_sold_on_the_way() {
    // An archer out of arrows with an armful of cheap peas. Ranked
    // for the sale first, the run went to the archmage and the
    // arrows waited on a second stop that may not reach the bowyer;
    // the supply comes first, and the peas are sold on the way at
    // the counter a hundred metres on, not carried home for a run
    // of their own.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    with_a_pack(&mut c, 50);
    for i in 0..8 {
        pea_in_the_pack(&mut c, 0x8000_0010 + i, "Lead Pea", 8329, 100);
    }
    coin_in_the_pack(&mut c, 0x8000_0030, 1_000);
    // Arrowshafts by their full name: a want called "Arrow" is
    // answered by the archmage's Yarrow.
    with_a_buy_list(&mut c, &[("Bundle of Arrowshafts", 10, 5)]);
    let cfg = c.autoplay.config.growth.clone();
    assert_eq!(c.salables(&cfg).len(), 8, "an armful for a counter");
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.take().expect("no run");
    assert_eq!(run.errand, Errand::Buy);
    assert!(
        run.reason.contains("short of Bundle of Arrowshafts"),
        "{}",
        run.reason
    );
    assert!(
        shop_named(&run.vendor)
            .stocks("Bundle of Arrowshafts")
            .is_some(),
        "{} has no arrowshafts",
        run.vendor
    );
    assert_ne!(run.vendor, "Archmage Cindrue");
    // Done at the bowyer, the arrows bought: on to the one counter in town that takes the peas,
    // on the same run.
    thing_in_the_pack(&mut c, 0x8000_0040, "Bundle of Arrowshafts", 10);
    c.cancel_travel();
    assert!(c.grow_run_next(run, now, &cfg, None), "went home");
    let on = c
        .autoplay
        .growth
        .run
        .as_ref()
        .expect("went home with the peas");
    assert_eq!(on.vendor, "Archmage Cindrue");
    assert_eq!(on.errand, Errand::Sell);
    assert_eq!(on.stops, 2);
    // Said for what this stop is for, not the bowyer's arrowshafts.
    assert!(!on.reason.contains("Arrowshafts"), "{}", on.reason);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_counter_with_no_room_to_pay_ends_the_run() {
    // Full of kept things and coin, no counter could pay Blargerton for one Pyreal Pea, and the
    // run went on to the next that buys peas, through the Mountain Sewer: it ends, still full.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 2 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.take().expect("no run");
    c.cancel_travel();
    // Paid, the peas go on to the next counter that buys them.
    c.grow_run_next(run.clone(), now, &cfg, None);
    assert!(
        c.autoplay.growth.run.is_some(),
        "a counter that pays not gone on to"
    );
    c.autoplay.growth.run = None;
    c.cancel_travel();
    // Unpaid for want of room: the run ends, and says it ended full.
    c.autoplay.growth.unpaid = true;
    c.grow_run_next(run, now, &cfg, None);
    assert!(
        c.autoplay.growth.run.is_none(),
        "went on to another counter that cannot pay"
    );
    assert!(c.autoplay.growth.left_full, "ended full, the mule not told");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_ends_packing_its_coin_into_notes() {
    // Blargerton sold at the Pawn Shopkeep, which stocks no MMDs, and walked off with 383,151 in
    // coin: sixteen slots of a pack the run was made to empty.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 4 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0012, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0013, "Iron Pea", 8328, 2_500);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.take().expect("no run");
    // Sold: the peas gone, the coin in.
    for g in 0x8000_0010..=0x8000_0013 {
        c.world.objects.remove(&g);
    }
    coin_in_the_pack(&mut c, 0x8000_0030, 383_151);
    c.cancel_travel();
    assert!(
        c.grow_run_next(run, now, &cfg, None),
        "went home with the coin"
    );
    let on = c.autoplay.growth.run.clone().expect("no stop for notes");
    assert_eq!(on.errand, Errand::Notes, "{}", on.reason);
    assert!(
        shop_named(&on.vendor).stocks_wcid(ac_world::shops::MMD),
        "{} stocks no MMDs",
        on.vendor
    );
    // That stop made, the run ends whatever coin is left: never a tour for notes.
    c.cancel_travel();
    assert!(!c.grow_run_next(on, now, &cfg, None) || c.autoplay.growth.run.is_none());
}

/// Every counter within `reach` of the character that would pay for
/// a pea, held off.
pub(super) fn nobody_near_buys_peas(c: &mut Client, reach: f32, now: Instant) -> usize {
    use ac_world::item_type::SPELL_COMPONENTS;
    let me = c.player.as_ref().unwrap().world_position();
    let me = Vec2::new(me.x, me.y);
    let buyers: Vec<Vec2> = ac_world::shops::all()
        .iter()
        .filter(|s| s.xy().distance(me) <= reach)
        .filter(|s| s.pays_for(SPELL_COMPONENTS, 500).is_some())
        .map(|s| s.xy())
        .collect();
    for at in &buyers {
        c.autoplay
            .growth
            .skip_vendors
            .hold(spot(*at), Duration::from_secs(60 * 60), now);
    }
    buyers.len()
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn every_stop_is_chosen_by_one_rule() {
    // The first stop and the ones after were chosen by two sets of rules, and the log read as two
    // planners disagreeing: "nowhere sells what is wanted", then "2 of 2 on the shelf".
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    with_a_pack(&mut c, 50);
    let cfg = c.autoplay.config.growth.clone();
    let urgent = need(NeedKind::Named("Prismatic Taper".into()), 100);
    let mut topping_up = urgent.clone();
    topping_up.urgent = false;
    // Nothing to do: the nearest counter, as the panel's button always had it.
    assert_eq!(c.errands_for(&cfg, &[]), vec![Errand::Buy]);
    assert_eq!(
        c.errands_for(&cfg, std::slice::from_ref(&urgent)),
        vec![Errand::Buy]
    );
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    // A supply run out first, the loot sold on the way.
    assert_eq!(
        c.errands_for(&cfg, &[urgent]),
        vec![Errand::Buy, Errand::Sell]
    );
    // Topping up too: the list first, the loot sold where it is bought and on after.
    assert_eq!(
        c.errands_for(&cfg, &[topping_up]),
        vec![Errand::Buy, Errand::Sell]
    );
    assert_eq!(c.errands_for(&cfg, &[]), vec![Errand::Sell]);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_supply_run_goes_straight_after_the_last_one() {
    // Out of tapers just after a run that sold something: no wait, a recall makes the trip.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.world.stats.level = 20;
    with_a_pack(&mut c, 50);
    coin_in_the_pack(&mut c, 0x8000_0030, 5_000);
    with_a_buy_list(&mut c, &[("Prismatic Taper", 100, 5)]);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    c.autoplay.growth.last_run = Some(now);
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.as_ref().expect("no run");
    assert!(
        run.reason.contains("short of Prismatic Taper"),
        "{}",
        run.reason
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_due_run_leaves_the_walk_to_a_ground_for_town() {
    // A pack low on room, on the walk out to a hunting ground: that walk held the run back as
    // "busy" until the ground was reached. Only a fight in hand does now.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 2 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    let me = c.player.as_ref().unwrap().world_position();
    let ground = Vec2::new(me.x + 200.0, me.y);
    assert!(
        c.grow_travel(ac_world::Place::on_map(ground), crate::travel::ARRIVE),
        "no walk to the ground"
    );
    c.autoplay.growth.bound = Some((holtburg, ground, "the field".into()));

    let it = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Skulker", 3.0);
    c.attack_target = Some(it.guid);
    assert!(
        !c.plan_now(now).has_goal("town run"),
        "a run planned in a fight"
    );

    c.attack_target = None;
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    assert!(
        c.autoplay.growth.bound.is_none(),
        "the walk to the ground is let go"
    );
    let run = c.autoplay.growth.run.as_ref().expect("no run");
    assert_eq!(run.vendor, "Archmage Cindrue");
    assert!(c.traveling());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_due_run_leaves_a_quests_walk_for_town() {
    // Blargerton, logged back in mid-run, walking to a quest's chest: "no town run: on a journey
    // growth did not plan", though growing set it off.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 2 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    let me = c.player.as_ref().unwrap().world_position();
    let chest = ac_world::Place::on_map(Vec2::new(me.x + 200.0, me.y));
    c.autoplay.running = Some("grow");
    assert!(c.journey_to(chest, 1.5), "no walk to the chest");
    c.autoplay.running = None;
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    assert!(c.autoplay.growth.run.is_some(), "no run");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_due_run_leaves_the_walk_back_to_the_area_for_town() {
    // Blargerton, done loading a mule laden with things to sell: the walk back to his area went
    // up first and held the run as "on a journey growth did not plan", so he hunted on unsold.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 2 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    let me = c.player.as_ref().unwrap().world_position();
    let area = ac_world::Place::on_map(Vec2::new(me.x + 200.0, me.y));
    c.autoplay.running = Some("keep to the area");
    assert!(c.journey_to(area, 1.5), "no walk back to the area");
    c.autoplay.running = None;
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    assert!(c.autoplay.growth.run.is_some(), "no run");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_to_sell_goes_to_whoever_buys_however_far() {
    // A pack low on room, its loot a Lead Pea nobody in the town buys: a recall makes any trip,
    // so the run goes to a counter that does.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 1 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Lead Pea", 8329, 500);
    with_a_buy_list(&mut c, &[]);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    let town = 600.0;
    assert!(nobody_near_buys_peas(&mut c, town, now) > 0);
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.as_ref().expect("no run");
    assert_eq!(run.errand, Errand::Sell);
    let me = c.player.as_ref().unwrap().world_position();
    assert!(
        run.at.distance(Vec2::new(me.x, me.y)) > town,
        "{}",
        run.vendor
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_party_run_sells_what_this_character_carries_first() {
    // Two on a team that restocks together, the party gone shopping
    // for a mate's full pack, and this one carrying two Iron Peas.
    // The party's run was always a run to buy, so its first stop
    // was whichever counter had the most of the list, with the
    // peas along for the walk; its own pack decides its errand.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    with_a_pack(&mut c, 50);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    with_a_buy_list(&mut c, &[]);
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.restock.together = true;
    c.autoplay.team.mates = vec![crate::autoplay::Mate {
        name: "+Brynith".into(),
        guid: 0x5000_0002,
        ..Default::default()
    }];
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    // Loot alone is nothing to tell the party: the mate's full pack is the reason.
    assert!(!c.supplies(&cfg).pack_full);
    c.autoplay.growth.mode = logistics::GroupMode::Restocking(Stage::Shopping);
    c.autoplay.growth.mode_because = "+Brynith's pack is full".into();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.as_ref().expect("no run");
    assert_eq!(run.reason, "+Brynith's pack is full");
    assert_eq!(run.errand, Errand::Sell);
    assert_eq!(run.vendor, "Archmage Cindrue");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_short_of_coin_goes_hunting_not_round_the_shops() {
    // A fresh mage with 12 coins and Lead to Copper Scarabs on its list bought one Lead Scarab
    // at an archmage, then walked 12 km to the next for the rest, and the next: it died twice.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 5;
    with_a_pack(&mut c, 50);
    coin_in_the_pack(&mut c, 0x8000_0030, 12);
    with_a_buy_list(
        &mut c,
        &[("Lead Scarab", 50, 10), ("Copper Scarab", 50, 10)],
    );
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let mut run = c.autoplay.growth.run.take().expect("no run");
    // The counter had both and the purse paid for neither in full.
    run.short_with = Some(12);
    c.cancel_travel();
    c.grow_run_next(run.clone(), now, &cfg, None);
    assert!(c.autoplay.growth.run.is_none(), "went on round the shops");
    assert!(
        c.autoplay.growth.run_was_futile,
        "the next run went at once"
    );
    // With more coin since (loot sold on the way), the buying goes on.
    coin_in_the_pack(&mut c, 0x8000_0031, 5_000);
    c.autoplay.growth.run_was_futile = false;
    c.cancel_travel();
    assert!(
        c.grow_run_next(run, now, &cfg, None),
        "went home with coin to spend"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_line_stocked_on_a_run_is_not_shopped_for_again_on_it() {
    // Blargerton filled his tapers at one archmage, burned one recalling home to sell, and went
    // 28 km on to Mayoi's archmage for it.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 5;
    with_a_pack(&mut c, 50);
    coin_in_the_pack(&mut c, 0x8000_0030, 5_000);
    with_a_buy_list(&mut c, &[("Prismatic Taper", 50, 10)]);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let mut run = c.autoplay.growth.run.take().expect("no run");
    run.errand = Errand::Sell;
    crate::testkit::tapers_in_the_pack(&mut c, 0x8000_0040, 49);
    c.cancel_travel();
    // One short of a line no counter has filled yet is bought on the way home.
    assert!(
        c.grow_run_next(run.clone(), now, &cfg, None),
        "the fixture shops for nothing"
    );
    c.autoplay.growth.run = None;
    c.cancel_travel();
    run.stocked = vec!["Prismatic Taper".into()];
    assert!(
        !c.grow_run_next(run, now, &cfg, None),
        "went on to another counter for one taper: {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_line_ordered_in_full_at_a_counter_is_stocked_before_the_goods_are_counted() {
    // Blargerton left Celdiseth 0.6 s after ordering 38 tapers, ahead of their count, burned one
    // flying to the blacksmith and went 28 km on to Mayoi's archmage for it.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 5;
    with_a_pack(&mut c, 50);
    coin_in_the_pack(&mut c, 0x8000_0030, 5_000);
    with_a_buy_list(&mut c, &[("Prismatic Taper", 50, 10)]);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let mut run = c.autoplay.growth.run.take().expect("no run");
    run.errand = Errand::Sell;
    crate::testkit::tapers_in_the_pack(&mut c, 0x8000_0040, 49);
    c.cancel_travel();
    c.autoplay.growth.shop.filled = vec!["Prismatic Taper".into()];
    assert!(
        !c.leave_counter(run, now, &cfg, None),
        "went on to another counter for one taper: {}",
        c.autoplay.status
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn coin_given_after_a_futile_run_ends_the_wait() {
    // Blargerton, with 1 coin and nothing to sell, found the trip not worth it and waited; handed
    // 181,000 coins, he still walked off to hunt with no Copper Scarabs, waiting out the clock.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 5;
    with_a_pack(&mut c, 50);
    coin_in_the_pack(&mut c, 0x8000_0030, 1);
    with_a_buy_list(&mut c, &[("Copper Scarab", 50, 10)]);
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(!c.grow_town_run(now, &cfg), "set off with 1 coin");
    assert!(
        c.autoplay.growth.run_was_futile,
        "no wait after a futile look"
    );
    let later = now + Duration::from_secs(10);
    assert!(!c.grow_town_run(later, &cfg), "the wait did not hold");
    coin_in_the_pack(&mut c, 0x8000_0031, 181_000);
    assert!(
        c.grow_town_run(later, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_buys_first_where_the_whole_list_is() {
    // Blargerton in Hebian-to, short of tapers and three scarabs with loot to sell: the run sold at
    // Master Sonji Pan's and Archmage Le-Ai Ren's (tapers, a scarab) and went on to Archmage
    // Sammam al-Ashiz, who has the whole list at 1.55: one stop, at the cheapest whole list.
    let mut c = standing_at(0xB470_001D, glam::Vec3::new(88.0, 100.0, 56.0));
    c.world.stats.level = 51;
    with_a_pack(&mut c, 50);
    for i in 0..3 {
        pea_in_the_pack(&mut c, 0x8000_0010 + i, "Lead Pea", 8329, 100);
    }
    for i in 0..8 {
        coin_in_the_pack(&mut c, 0x8000_0030 + i, 25_000);
    }
    with_a_buy_list(
        &mut c,
        &[
            ("Prismatic Taper", 1000, 500),
            ("Copper Scarab", 50, 25),
            ("Pyreal Scarab", 10, 5),
            ("Gold Scarab", 10, 5),
        ],
    );
    let cfg = c.autoplay.config.growth.clone();
    let needs = c.grow_needs(&cfg);
    let errands = c.errands_for(&cfg, &needs);
    assert_eq!(errands, vec![Errand::Buy, Errand::Sell]);
    let me = c.my_position().unwrap();
    let ways = c.ways_out(Vec2::new(me.x, me.y));
    let (errand, vendor, _, look) = c
        .choose_stop(&cfg, &needs, &ways, &errands, &[], Instant::now())
        .ok()
        .flatten()
        .expect("no stop");
    assert_eq!(errand, Errand::Buy);
    let shop = shop_named(&vendor);
    for want in [
        "Prismatic Taper",
        "Copper Scarab",
        "Pyreal Scarab",
        "Gold Scarab",
    ] {
        assert!(
            shop.stocks(want).is_some(),
            "{vendor} has no {want}: {}",
            look.tell()
        );
    }
    let sammam = shop_named("Archmage Sammam al-Ashiz");
    assert!(
        shop.sell_rate < sammam.sell_rate,
        "{vendor} at {}",
        shop.sell_rate
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_whose_recall_is_still_going_up_waits_for_it_not_crossing_the_counter_off() {
    // Lifestone Sending sent, the journey cancelled before it landed: each tick the run took the
    // counter for one it fell short of and went on to the next, twenty counters in 0.3 s.
    let renald = Vec2::new(32_587.2, 34_578.3);
    let now = Instant::now();
    let mut c = standing_at(0x0908_0008, glam::Vec3::new(0.4, 187.1, 14.4));
    c.autoplay.growth.run = Some(run_to(renald, now));
    c.hop_sent(now, Duration::from_secs(20));
    assert!(!c.traveling());
    let cfg = c.autoplay.config.growth.clone();
    c.grow_run_step(now + Duration::from_secs(2), &cfg);
    let run = c.autoplay.growth.run.as_ref().expect("the run goes on");
    assert_eq!(run.vendor, "Shopkeeper Renald the Elder");
    assert_eq!(run.phase, Phase::Going);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_stands_aside_for_the_mule() {
    // A run under way and a mule to load took the journey from each other every few seconds, and
    // the recall each planned never went up.
    let holtburg = 0xA9B4_0019;
    let now = Instant::now();
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    let renald = Vec2::new(32_587.2, 34_578.3);
    c.autoplay.growth.run = Some(run_to(renald, now));
    assert!(c.rank_of("town run", now) > 0.0, "a run under way goes on");
    let me = c.player.as_ref().unwrap().world_position();
    c.autoplay.muling.loading = true;
    c.autoplay.muling.meet = Some(crate::autoplay::Meet {
        name: "Mule".into(),
        place: ac_world::Place {
            at: me - glam::Vec3::X * 60.0,
            cell: holtburg,
        },
        shelf: None,
    });
    assert_eq!(
        c.rank_of("town run", now),
        0.0,
        "the run took the journey from the mule"
    );
    assert!(c.rank_of("mule", now) > 0.0);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pursued_quest_is_left_for_town_only_when_it_cannot_go_on() {
    // Blargerton recalled to sell three crowns the moment he used an Eye of the Watcher.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 2 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Iron Pea", 8328, 2_500);
    pea_in_the_pack(&mut c, 0x8000_0011, "Iron Pea", 8328, 2_500);
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "templereceivedshirt".into(),
        title: "Player has obtained the Falatacot shirt".into(),
        step: crate::autoplay::PursuitStep::Hunt {
            landblock: 0x6545,
            creature: "Guardian of the High Matriarch".into(),
            place: "dungeon 6545".into(),
            more: 1,
        },
        working: true,
        via: None,
    }];
    let cfg = c.autoplay.config.growth.clone();
    let now = Instant::now();
    assert!(!c.grow_town_run(now, &cfg), "set off to sell mid-quest");
    assert!(c.autoplay.growth.held_back.contains("quest"));
    // Out of a supply its spells burn, it cannot go on.
    coin_in_the_pack(&mut c, 0x8000_0030, 1_000);
    with_a_buy_list(&mut c, &[("Bundle of Arrowshafts", 10, 5)]);
    c.autoplay.growth.needs_seen = None;
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_to_a_counter_ended_short_is_planned_again_before_the_counter_is_crossed_off() {
    use crate::autoplay::growth::road::WALK_ON_EVERY;
    use counter::SHORT_ENDS;
    // Healing through an Eye's drain, Blargerton's recall and gem were cut short three times and
    // each counter crossed off in turn, till only the Mayoi archmage was left.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    let keep = c.autoplay.config.team.restock.money_slots;
    with_a_pack(&mut c, 1 + keep);
    pea_in_the_pack(&mut c, 0x8000_0010, "Lead Pea", 8329, 500);
    with_a_buy_list(&mut c, &[]);
    let cfg = c.autoplay.config.growth.clone();
    let mut now = Instant::now();
    assert!(nobody_near_buys_peas(&mut c, 600.0, now) > 0);
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let at = c.autoplay.growth.run.as_ref().unwrap().at;
    for n in 1..=SHORT_ENDS {
        c.cancel_travel();
        now += WALK_ON_EVERY;
        c.grow_run_step(now, &cfg);
        let run = c.autoplay.growth.run.as_ref().expect("the run ended");
        assert_eq!(run.at, at, "crossed off after {n} short end(s)");
        assert_eq!(run.short_ends, n);
        assert!(c.traveling(), "not planned again after {n}");
    }
    c.cancel_travel();
    now += WALK_ON_EVERY;
    c.grow_run_step(now, &cfg);
    let next = c.autoplay.growth.run.as_ref().map(|r| (r.at, r.short_ends));
    assert_ne!(next, Some((at, SHORT_ENDS)), "never crossed off");
}

const MULE_GUID: u32 = 0x5000_0002;

/// `name` of `item_type` in the pack, appraised, tagged `tag`.
fn kept_or_sold(
    c: &mut Client,
    guid: u32,
    name: &str,
    item_type: u32,
    tag: crate::profile::LootAction,
) {
    thing_in_the_pack(c, guid, name, 1);
    c.world.objects.get_mut(&guid).unwrap().item_type = item_type;
    let appraisal = ac_net::messages::Appraisal {
        guid,
        success: true,
        ..Default::default()
    };
    c.appraisals.insert(guid, appraisal);
    let stats = c.stats_of(guid).unwrap();
    c.autoplay.ledger.remember(&stats, tag);
}

/// A mule called "Mule" 2 m east, in view.
fn mule_beside(c: &mut Client) -> ac_world::Place {
    let cell = 0xA9B4_0019;
    let at = c.player.as_ref().unwrap().world_position() + glam::Vec3::X * 2.0;
    let position =
        ac_world::object::Position::new_flat(cell, at - ac_world::landblock_origin(cell));
    let mule = ac_world::WorldObject {
        guid: MULE_GUID,
        name: "Mule".into(),
        object_desc_flags: ac_world::object_desc_flags::PLAYER,
        position: Some(position),
        ..Default::default()
    };
    c.world.objects.insert(MULE_GUID, mule);
    ac_world::Place { at, cell }
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_asked_for_from_the_panel_loads_the_mule_first_then_sells() {
    // The user, 2026-12-27: vendoring and muling on demand, to clear the pack before playing by
    // hand. The press alone called no mule: it set straight off for a counter.
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(75, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let keep = c.autoplay.config.team.restock.money_slots;
    crate::testkit::with_a_pack(&mut c, 20 + keep);
    crate::testkit::a_loot_profile(&mut c, "run-on-demand-test");
    c.autoplay.config.enabled = true;
    c.autoplay.config.growth.town_runs = true;
    c.autoplay.config.growth.mule_runs = true;
    kept_or_sold(
        &mut c,
        0x8000_0041,
        "Breastplate",
        ac_world::item_type::ARMOR,
        crate::profile::LootAction::Keep,
    );
    kept_or_sold(
        &mut c,
        0x8000_0043,
        "Dagger",
        ac_world::item_type::MELEE_WEAPON,
        crate::profile::LootAction::Sell,
    );
    c.world.objects.get_mut(&0x8000_0043).unwrap().value = 500;
    let cfg = c.autoplay.config.growth.clone();
    assert!(!c.pack_low_on_room());
    c.town_run_by_hand(now).expect("the ask was refused");
    assert!(c.autoplay.growth.run.is_none(), "off before the mule");
    assert!(c.is_mule_wanted(), "the ask called no mule");
    let place = mule_beside(&mut c);
    c.set_mule_meet(Some(crate::autoplay::Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    }));
    assert!(c.autoplay_mule(now), "the mule not loaded");
    // Loaded: the run asked for goes.
    c.giving = None;
    c.world.objects.remove(&0x8000_0041);
    assert!(!c.autoplay_mule(now));
    assert!(!c.is_mule_wanted());
    c.set_mule_meet(None);
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    assert!(c.autoplay.growth.run.is_some(), "no run after the mule");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_to_sell_loads_the_mule_first_then_sells() {
    // The player's rule: he sold two things and went back to the mule three minutes later; a run
    // that sells loads the mule first, for room for the pyreal, and sells after.
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(75, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let keep = c.autoplay.config.team.restock.money_slots;
    crate::testkit::with_a_pack(&mut c, 3 + keep);
    crate::testkit::a_loot_profile(&mut c, "mule-before-sale-test");
    c.autoplay.config.growth.mule_runs = true;
    for g in 0..2 {
        kept_or_sold(
            &mut c,
            0x8000_0041 + g,
            "Breastplate",
            ac_world::item_type::ARMOR,
            crate::profile::LootAction::Keep,
        );
    }
    kept_or_sold(
        &mut c,
        0x8000_0043,
        "Dagger",
        ac_world::item_type::MELEE_WEAPON,
        crate::profile::LootAction::Sell,
    );
    c.world.objects.get_mut(&0x8000_0043).unwrap().value = 500;
    let cfg = c.autoplay.config.growth.clone();
    assert!(c.pack_low_on_room() && !c.salables(&cfg).is_empty());
    assert!(!c.grow_town_run(now, &cfg), "off to sell before the mule");
    assert!(c.autoplay.growth.run.is_none());
    assert!(c.is_mule_wanted(), "a run to sell called no mule");
    let place = mule_beside(&mut c);
    c.set_mule_meet(Some(crate::autoplay::Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    }));
    assert!(c.autoplay_mule(now), "the mule not loaded");
    assert_eq!(c.giving.as_ref().map(|g| g.to), Some(MULE_GUID));
    // All of it taken: the pack reads full no more, and the run goes all the same.
    c.giving = None;
    for g in 0..2 {
        c.world.objects.remove(&(0x8000_0041 + g));
    }
    assert!(!c.autoplay_mule(now));
    assert!(!c.is_mule_wanted(), "loaded: the mule may log off");
    c.set_mule_meet(None);
    assert!(!c.pack_low_on_room());
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    assert!(
        c.autoplay.growth.run.is_some(),
        "no run to sell after the mule"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_run_to_sell_with_no_mule_to_be_had_sells_without() {
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(75, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let keep = c.autoplay.config.team.restock.money_slots;
    crate::testkit::with_a_pack(&mut c, 3 + keep);
    crate::testkit::a_loot_profile(&mut c, "mule-missed-test");
    c.autoplay.config.growth.mule_runs = true;
    kept_or_sold(
        &mut c,
        0x8000_0041,
        "Breastplate",
        ac_world::item_type::ARMOR,
        crate::profile::LootAction::Keep,
    );
    kept_or_sold(
        &mut c,
        0x8000_0043,
        "Dagger",
        ac_world::item_type::MELEE_WEAPON,
        crate::profile::LootAction::Sell,
    );
    c.world.objects.get_mut(&0x8000_0043).unwrap().value = 500;
    let cfg = c.autoplay.config.growth.clone();
    assert!(!c.grow_town_run(now, &cfg));
    assert!(c.is_mule_wanted());
    // Its host gave the mule up.
    c.set_mule_meet(None);
    assert!(!c.is_mule_wanted(), "still looking for a mule");
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    assert!(c.autoplay.growth.run.is_some());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_with_a_supply_at_its_urgent_level_parks_his_job_for_a_town_run() {
    // Live: Blargerton cast his 128 Prismatic Tapers away on one two-hour job and fought on with
    // weaker spells; no town run on a job. The user (2026-11-30): restock between jobs, and
    // break off at urgent.
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(120, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    bound_in_holtburg(&mut c);
    let keep = c.autoplay.config.team.restock.money_slots;
    crate::testkit::with_a_pack(&mut c, 10 + keep);
    coin_in_the_pack(&mut c, 0x8000_0030, 50_000);
    with_a_buy_list(&mut c, &[("Prismatic Taper", 1000, 200)]);
    c.autoplay.config.enabled = true;
    let quest = (ac_world::quests::all().iter())
        .find(|r| !r.timer.is_empty())
        .map(|r| r.id.to_string())
        .unwrap();
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    team.jobs = vec![quest.clone()];
    // The role turns the party restock off (docs/squad-design.md), as his config has it.
    team.restock.together = false;
    let me = c.my_position().unwrap();
    let mut a = crate::testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me + glam::Vec3::new(3.0, 0.0, 0.0);
    a.squad.sworn = true;
    c.autoplay.team = crate::testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    // A pursued quest of his own under way, as his was live.
    c.pursuit = vec![crate::autoplay::PursuitLine {
        id: "templereceivedshirt".into(),
        title: "Player has obtained the Falatacot shirt".into(),
        step: crate::autoplay::PursuitStep::Hunt {
            landblock: 0x6545,
            creature: "Guardian of the High Matriarch".into(),
            place: "dungeon 6545".into(),
            more: 1,
        },
        working: true,
        via: None,
    }];
    thing_in_the_pack(&mut c, 0x8000_0040, "Prismatic Taper", 150);
    c.perceive(now);
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert!(
        matches!(job.stage, crate::autoplay::JobStage::Park { .. }),
        "took up a job short of tapers: {job:?}"
    );
    let cfg = c.autoplay.config.growth.clone();
    assert!(
        c.grow_town_run(now, &cfg),
        "{}",
        c.autoplay.growth.held_back
    );
    let run = c.autoplay.growth.run.take().expect("no run");
    assert!(run.reason.contains("Prismatic Taper"), "{}", run.reason);
    c.cancel_travel();
    // On a job, the same: it breaks off and parks.
    c.autoplay.job = Some(crate::autoplay::EscortJob {
        quest: quest.clone(),
        squad: vec!["Squad A".into()],
        stage: crate::autoplay::JobStage::Work,
    });
    c.perceive(now);
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert!(
        matches!(job.stage, crate::autoplay::JobStage::Park { .. }),
        "worked on short of tapers: {job:?}"
    );
    // Restocked, the job is taken up again.
    c.world.objects.get_mut(&0x8000_0040).unwrap().stack_size = 1000;
    let later = now + Duration::from_secs(60);
    c.perceive(later);
    c.autoplay_escort_job(later);
    let job = c.autoplay.job.clone().unwrap();
    assert_eq!(job.quest, quest);
    assert!(
        matches!(job.stage, crate::autoplay::JobStage::Gather { .. }),
        "{job:?}"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_with_loot_to_sell_and_his_pack_low_takes_up_no_job_till_a_town_run() {
    // The user (2026-11-23): he always has room to loot; a job waits for a town run between jobs.
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(120, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    bound_in_holtburg(&mut c);
    let keep = c.autoplay.config.team.restock.money_slots;
    crate::testkit::with_a_pack(&mut c, 3 + keep);
    crate::testkit::a_loot_profile(&mut c, "escort-room-test");
    // Nothing to buy: a supply short holds a job too
    // (an_escort_with_a_supply_at_its_urgent_level_parks_his_job_for_a_town_run).
    with_a_buy_list(&mut c, &[]);
    c.autoplay.config.enabled = true;
    let quest = (ac_world::quests::all().iter())
        .find(|r| !r.timer.is_empty())
        .map(|r| r.id.to_string())
        .unwrap();
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    team.jobs = vec![quest.clone()];
    let me = c.my_position().unwrap();
    let mut a = crate::testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.world = me + glam::Vec3::new(3.0, 0.0, 0.0);
    a.squad.sworn = true;
    c.autoplay.team = crate::testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    for g in 0..2 {
        kept_or_sold(
            &mut c,
            0x8000_0041 + g,
            "Breastplate",
            ac_world::item_type::ARMOR,
            crate::profile::LootAction::Keep,
        );
    }
    assert!(
        c.has_room_for_job(),
        "low on keepers alone: no counter would help"
    );
    kept_or_sold(
        &mut c,
        0x8000_0043,
        "Dagger",
        ac_world::item_type::MELEE_WEAPON,
        crate::profile::LootAction::Sell,
    );
    c.world.objects.get_mut(&0x8000_0043).unwrap().value = 500;
    let cfg = c.autoplay.config.growth.clone();
    assert!(c.pack_low_on_room() && !c.salables(&cfg).is_empty());
    c.perceive(now);
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert!(
        matches!(job.stage, crate::autoplay::JobStage::Park { .. }),
        "{job:?}"
    );
    c.world.objects.remove(&0x8000_0043);
    c.perceive(now);
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    assert_eq!(job.quest, quest);
    assert!(
        matches!(job.stage, crate::autoplay::JobStage::Gather { .. }),
        "{job:?}"
    );
}

/// `c` bound to Holtburg's lifestone, where its squad parks.
fn bound_in_holtburg(c: &mut Client) {
    let bound = ac_world::Position::new_flat(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    let sanctuary = ac_world::recalls::position_type::SANCTUARY;
    c.world.stats.set_recall_position(sanctuary, bound);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_parked_for_a_supply_at_its_urgent_level_runs_to_town_before_going_to_the_stone() {
    // Live (2026-11-30): out of tapers at the Master Mage, Blargerton set off for the Park stone
    // 4 km off ahead of the run, its journey waiting for a buff the counter held; his whole tick.
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(120, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    bound_in_holtburg(&mut c);
    let keep = c.autoplay.config.team.restock.money_slots;
    crate::testkit::with_a_pack(&mut c, 10 + keep);
    coin_in_the_pack(&mut c, 0x8000_0030, 50_000);
    with_a_buy_list(&mut c, &[("Prismatic Taper", 1000, 200)]);
    c.autoplay.config.enabled = true;
    let quest = (ac_world::quests::all().iter())
        .find(|r| !r.timer.is_empty())
        .map(|r| r.id.to_string())
        .unwrap();
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    team.jobs = vec![quest.clone()];
    team.restock.together = false;
    let mut a = crate::testkit::mate(0x5000_0002, "Squad A");
    a.following = true;
    a.health = 1.0;
    a.squad.sworn = true;
    c.autoplay.team = crate::testkit::view_of(vec![a]);
    c.autoplay.team.leader = true;
    thing_in_the_pack(&mut c, 0x8000_0040, "Prismatic Taper", 2);
    c.autoplay.job = Some(crate::autoplay::EscortJob {
        quest,
        squad: vec!["Squad A".into()],
        stage: crate::autoplay::JobStage::Work,
    });
    c.perceive(now);
    c.autoplay_escort_job(now);
    let job = c.autoplay.job.clone().unwrap();
    let crate::autoplay::JobStage::Park { at: stone, .. } = job.stage else {
        panic!("worked on short of tapers: {job:?}");
    };
    // The squad on its way to the stone, 41 m short of it as live; him far from it.
    c.autoplay.team.mates[0].world = stone + glam::Vec3::new(41.0, 0.0, 0.0);
    for i in 0..20 {
        c.tick_autoplay(now + Duration::from_millis(100 * i));
        if c.autoplay.growth.run.is_some() {
            break;
        }
    }
    assert!(
        c.autoplay.growth.run.is_some(),
        "no town run: step {:?}, {}",
        c.autoplay.step,
        c.autoplay.status
    );
}
