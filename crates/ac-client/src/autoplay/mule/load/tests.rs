use super::*;
use crate::testkit::{a_loot_profile, character_of_level, no_data, stand, thing_in_the_pack};
use ac_world::item_type as kind;

const HOLTBURG: u32 = 0xA9B4_0019;
const MULE: u32 = 0x5000_0002;

/// A character of a 4-slot pack at Holtburg, judging by a profile of its own.
fn hunter() -> Client {
    let mut c = character_of_level(no_data(), 75);
    crate::testkit::with_a_pack(&mut c, 4);
    c.world.stats.name = "Hunter".into();
    stand(&mut c, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    a_loot_profile(&mut c, "mule-load-test");
    c.autoplay.config.growth.mule_runs = true;
    c
}

/// `name` of `item_type` in the pack, appraised, tagged `tag`.
fn carried(c: &mut Client, guid: u32, name: &str, item_type: u32, tag: LootAction) {
    thing_in_the_pack(c, guid, name, 1);
    c.world.objects.get_mut(&guid).unwrap().item_type = item_type;
    c.appraisals.insert(
        guid,
        ac_net::messages::Appraisal {
            guid,
            success: true,
            ..Default::default()
        },
    );
    let stats = c.stats_of(guid).unwrap();
    c.autoplay.ledger.remember(&stats, tag);
}

/// The mule, `metres` east, in view.
fn mule_at(c: &mut Client, metres: f32) -> ac_world::Place {
    let me = c.player.as_ref().unwrap().world_position();
    let at = me + glam::Vec3::X * metres;
    c.world.objects.insert(
        MULE,
        ac_world::WorldObject {
            guid: MULE,
            name: "Mule".into(),
            object_desc_flags: ac_world::object_desc_flags::PLAYER,
            position: Some(ac_world::object::Position::new_flat(
                HOLTBURG,
                at - ac_world::landblock_origin(HOLTBURG),
            )),
            ..Default::default()
        },
    );
    ac_world::Place { at, cell: HOLTBURG }
}

#[test]
fn what_is_kept_goes_to_a_mule_but_never_what_is_tinkered_inscribed_worn_or_a_tool() {
    let mut c = hunter();
    let (kept, tinkered, inscribed, sold, worn, kit) = (
        0x8000_0001,
        0x8000_0002,
        0x8000_0003,
        0x8000_0004,
        0x8000_0005,
        0x8000_0006,
    );
    carried(&mut c, kept, "Breastplate", kind::ARMOR, LootAction::Keep);
    carried(
        &mut c,
        tinkered,
        "Tinkered Gauntlets",
        kind::ARMOR,
        LootAction::Keep,
    );
    c.appraisals.get_mut(&tinkered).unwrap().ints = vec![(171, 3)];
    carried(
        &mut c,
        inscribed,
        "Inscribed Ring",
        kind::JEWELRY,
        LootAction::Keep,
    );
    c.appraisals.get_mut(&inscribed).unwrap().strings = vec![(7, "For Bryn".into())];
    carried(
        &mut c,
        sold,
        "Rusty Mace",
        kind::MELEE_WEAPON,
        LootAction::Sell,
    );
    carried(&mut c, worn, "Worn Helm", kind::ARMOR, LootAction::Keep);
    let w = c.world.objects.get_mut(&worn).unwrap();
    w.container = None;
    w.wielder = c.world.player_guid;
    carried(&mut c, kit, "Odd Kit", kind::MISC, LootAction::Keep);
    c.world.objects.get_mut(&kit).unwrap().usable = 0x0010_0008;
    assert_eq!(c.mule_load(), vec![kept]);
}

#[test]
fn what_the_player_picked_goes_to_a_mule_now_whatever_its_tag_but_never_what_is_worn() {
    let mut c = hunter();
    c.autoplay.config.growth.mule_runs = false;
    let (sold, tinkered, delivered, worn, kept) = (
        0x8000_0041,
        0x8000_0042,
        0x8000_0043,
        0x8000_0044,
        0x8000_0045,
    );
    carried(
        &mut c,
        sold,
        "Rusty Mace",
        kind::MELEE_WEAPON,
        LootAction::Sell,
    );
    carried(
        &mut c,
        tinkered,
        "Tinkered Gauntlets",
        kind::ARMOR,
        LootAction::Sell,
    );
    c.appraisals.get_mut(&tinkered).unwrap().ints = vec![(171, 3)];
    carried(
        &mut c,
        delivered,
        "Old Scroll",
        kind::WRITABLE,
        LootAction::Keep,
    );
    c.set_mule_kept(vec![delivered]);
    carried(&mut c, worn, "Worn Helm", kind::ARMOR, LootAction::Keep);
    let w = c.world.objects.get_mut(&worn).unwrap();
    w.container = None;
    w.wielder = c.world.player_guid;
    carried(&mut c, kept, "Breastplate", kind::ARMOR, LootAction::Keep);
    // Nothing picked, room in the pack, mule runs off: no mule.
    assert!(c.mule_load().is_empty() || c.mule_load() == vec![kept]);
    assert!(!c.is_mule_wanted(), "a mule with nothing picked");

    c.set_mule_asked(vec![sold, tinkered, delivered, worn]);
    let mut load = c.mule_load();
    load.retain(|g| *g != kept);
    load.sort_unstable();
    assert_eq!(load, vec![sold, tinkered, delivered]);
    assert!(c.is_mule_wanted(), "the pick starts a load at once");
    assert!(c.mule_shelf_wanted().is_some());

    // Given, the pick is let go of; called off, no mule is wanted.
    for g in [sold, tinkered, delivered] {
        c.world.objects.remove(&g);
    }
    c.autoplay.muling.loading = false;
    assert!(!c.is_mule_wanted(), "a mule for what was given");
    assert_eq!(
        c.mule_asked(),
        &[] as &[u32],
        "the worn one is no pick either"
    );
}

#[test]
fn a_spare_wand_and_a_kept_letter_go_to_a_mule_and_a_scroll_stays() {
    // Twelve spare sceptres and ten Lucky Gold Letters filled his pack (2026-12-17): a loot wand's
    // Usable (0x600004, wielded on a target) read as a tool's, and Writable was no kind loaded.
    let mut c = hunter();
    let (wand, letter, scroll, best) = (0x8000_0061, 0x8000_0062, 0x8000_0063, 0x8000_0064);
    // Two alike: the best for the magic stance stays in the pack, the spare goes.
    for g in [wand, best] {
        carried(
            &mut c,
            g,
            "Slashing Sceptre",
            kind::CASTER,
            LootAction::Keep,
        );
        c.world.objects.get_mut(&g).unwrap().usable = 0x0060_0004;
    }
    carried(
        &mut c,
        letter,
        "Lucky Gold Letter",
        kind::WRITABLE,
        LootAction::Keep,
    );
    carried(
        &mut c,
        scroll,
        "Scroll of Blade Arc VI",
        kind::WRITABLE,
        LootAction::Keep,
    );
    c.world.objects.get_mut(&scroll).unwrap().spell_id = 2758;
    let load = c.mule_load();
    let wands = load.iter().filter(|g| [wand, best].contains(g)).count();
    assert_eq!(wands, 1, "the spare wand stays: {load:x?}");
    assert!(load.contains(&letter), "the letter stays: {load:x?}");
    assert!(!load.contains(&scroll), "the scroll goes: {load:x?}");
}

#[test]
fn a_full_bag_of_salvage_goes_to_a_mule_and_a_part_bag_stays_to_be_topped_up() {
    let mut c = hunter();
    let (full, part) = (0x8000_0011, 0x8000_0012);
    for (g, units) in [(full, 100), (part, 40)] {
        carried(
            &mut c,
            g,
            "Salvaged Steel",
            kind::TINKERING_MATERIAL,
            LootAction::Salvage,
        );
        let o = c.world.objects.get_mut(&g).unwrap();
        o.structure = units;
        // Salvage is used on an item, as a kit is (weenie 20993's Usable).
        o.usable = 0x0008_0008;
    }
    assert_eq!(c.mule_load(), vec![full]);
}

#[test]
fn a_summoning_essence_kept_stays_with_the_summoner() {
    let mut c = hunter();
    let (essence, ring) = (0x8000_0021, 0x8000_0022);
    carried(
        &mut c,
        essence,
        "Fire Phyntos Wasp Essence (50)",
        kind::MISC,
        LootAction::Keep,
    );
    c.world.objects.get_mut(&essence).unwrap().max_structure = 50;
    carried(&mut c, ring, "Ring", kind::JEWELRY, LootAction::Keep);
    assert_eq!(c.mule_load(), vec![ring]);
}

#[test]
fn what_the_player_picked_is_taken_to_the_mule_and_given_with_autoplay_off() {
    let now = Instant::now();
    let mut c = hunter();
    c.autoplay.config.enabled = false;
    c.autoplay.config.growth.mule_runs = false;
    carried(
        &mut c,
        0x8000_0051,
        "Rusty Mace",
        kind::MELEE_WEAPON,
        LootAction::Sell,
    );
    c.set_mule_asked(vec![0x8000_0051]);
    assert!(c.is_mule_wanted(), "the pick wants a mule");
    let place = mule_at(&mut c, 2.0);
    c.set_mule_meet(Some(Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    }));
    c.tick_autoplay(now);
    assert_eq!(
        c.giving.as_ref().map(|g| g.to),
        Some(MULE),
        "nothing was given: {:?}",
        c.autoplay.status
    );
    assert!(
        c.autoplay.status.contains("loading"),
        "the status was wiped"
    );
}

#[test]
fn a_low_pack_wants_a_mule_goes_to_it_loads_it_and_lets_it_go() {
    let now = Instant::now();
    let mut c = hunter();
    for g in 0..4 {
        carried(
            &mut c,
            0x8000_0020 + g,
            "Breastplate",
            kind::ARMOR,
            LootAction::Keep,
        );
    }
    assert!(
        !c.autoplay_mule(now),
        "nothing goes before a mule is wanted"
    );
    assert!(
        c.is_mule_wanted(),
        "a full pack of kept things wants a mule"
    );
    assert!(
        !c.autoplay_mule(now),
        "nowhere to go before the mule stands somewhere"
    );
    let place = mule_at(&mut c, 60.0);
    c.set_mule_meet(Some(Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    }));
    assert!(c.autoplay_mule(now), "set off for the mule");
    assert!(c.giving.is_none(), "nothing given out of reach");
    mule_at(&mut c, 2.0);
    assert!(c.autoplay_mule(now), "loading the mule");
    assert_eq!(c.giving.as_ref().map(|g| g.to), Some(MULE));
    // All of it taken.
    c.giving = None;
    for g in 0..4 {
        c.world.objects.remove(&(0x8000_0020 + g));
    }
    assert!(!c.autoplay_mule(now));
    assert!(!c.is_mule_wanted(), "loaded: the mule may log off");
    assert!(!c.is_mule_full());
}

#[test]
fn a_mule_that_took_no_more_is_let_go_before_another_is_wanted() {
    // A mule at its burden wall refused every give (error 0, Player_Inventory.cs:3335); the next
    // ask wanted a mule again at once, so its host never read it full and he went back to it.
    let now = Instant::now();
    let mut c = hunter();
    let load: Vec<u32> = (0..4).map(|g| 0x8000_0020 + g).collect();
    for &g in &load {
        carried(&mut c, g, "Breastplate", kind::ARMOR, LootAction::Keep);
    }
    assert!(c.is_mule_wanted());
    let place = mule_at(&mut c, 2.0);
    c.set_mule_meet(Some(Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    }));
    assert!(c.autoplay_mule(now), "loading the mule");
    c.tick_giving(now);
    for &g in &load {
        c.move_refused.insert(g, (0, Instant::now()));
    }
    c.tick_giving(Instant::now());
    assert!(c.giving.is_none(), "the refusal ended the gives");
    assert!(!c.autoplay_mule(now), "done with the mule");
    assert!(!c.is_mule_wanted(), "the full mule wanted again");
    assert!(c.is_mule_full(), "its host never hears it is full");
    c.set_mule_meet(None);
    assert!(c.is_mule_wanted(), "let go: another mule may take the rest");
}

#[test]
fn a_character_fetching_a_delivery_goes_to_the_mule_and_waits_by_it() {
    let now = Instant::now();
    let mut c = hunter();
    let place = mule_at(&mut c, 60.0);
    c.set_mule_fetch(Some(Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    }));
    assert!(c.autoplay_mule(now), "set off for the mule");
    assert!(c.autoplay.status.contains("for a delivery"));
    mule_at(&mut c, 2.0);
    assert!(c.autoplay_mule(now), "stands by while it hands things over");
    assert!(c.autoplay.status.contains("taking a delivery from Mule"));
    c.set_mule_fetch(None);
    assert!(!c.autoplay_mule(now), "all come: nothing more to do");
}

#[test]
fn what_a_mule_delivered_is_never_loaded_back() {
    let mut c = hunter();
    carried(
        &mut c,
        0x8000_0031,
        "Breastplate",
        kind::ARMOR,
        LootAction::Keep,
    );
    carried(
        &mut c,
        0x8000_0032,
        "Breastplate",
        kind::ARMOR,
        LootAction::Keep,
    );
    c.set_mule_kept(vec![0x8000_0031]);
    assert_eq!(c.mule_load(), vec![0x8000_0032]);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_trip_to_the_mule_is_not_taken_back_to_the_area() {
    // Keeping to the area (70) took the journey to the mule, worth 15 once under way, every
    // other tick: the two rows passed it back and forth.
    let now = Instant::now();
    let mut c = crate::testkit::standing_at(HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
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
    let place = mule_at(&mut c, -60.0);
    c.autoplay.muling.loading = true;
    c.autoplay.muling.meet = Some(Meet {
        name: "Mule".into(),
        place,
        shelf: None,
    });
    assert!(
        !c.plan_now(now).has_goal("keep to the area"),
        "walked back to the area on the way to the mule"
    );
    c.autoplay.muling.loading = false;
    assert!(c.autoplay_keep_to_area(now));
}

#[test]
fn a_pack_heavy_with_kept_things_wants_a_mule_with_slots_to_spare() {
    // 93% of his capacity in salvage bags and 42 slots free: the weight sent him to town, which
    // sells none of it, and the mule was never called.
    let mut c = character_of_level(no_data(), 75);
    crate::testkit::with_a_pack(&mut c, 100);
    stand(&mut c, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    a_loot_profile(&mut c, "mule-load-test");
    c.autoplay.config.growth.mule_runs = true;
    carried(
        &mut c,
        0x8000_0031,
        "Breastplate",
        kind::ARMOR,
        LootAction::Keep,
    );
    assert!(!c.pack_low_on_room());
    assert!(!c.is_mule_wanted(), "light, with room: no mule");
    // Strength 60, capacity 9000; ENCUMBRANCE_VAL (5), what the server says is carried, at the
    // wall of three times that.
    c.world.stats.attributes[0].base = 60;
    let (_, capacity) = c.burden();
    assert_eq!(capacity, 9_000);
    c.world.stats.ints.retain(|(k, _)| *k != 5);
    c.world.stats.ints.push((5, (capacity * 3) as i32));
    assert!(!c.pack_low_on_room(), "slots to spare");
    assert!(
        c.is_mule_wanted(),
        "heavy with kept things and no mule called"
    );
}

#[test]
fn a_heavy_pack_with_loot_to_sell_leaves_the_mule_to_the_run() {
    // Heavy with twelve things for a counter, he called the mule, gave it one bag, came back under
    // the line and never sold: the run to sell calls the mule (a_run_to_sell_loads_the_mule_first_then_sells).
    let mut c = character_of_level(no_data(), 75);
    crate::testkit::with_a_pack(&mut c, 100);
    stand(&mut c, HOLTBURG, glam::Vec3::new(84.0, 7.1, 94.0));
    a_loot_profile(&mut c, "mule-sell-first-test");
    c.autoplay.config.growth.mule_runs = true;
    carried(
        &mut c,
        0x8000_0031,
        "Breastplate",
        kind::ARMOR,
        LootAction::Keep,
    );
    carried(
        &mut c,
        0x8000_0032,
        "Dagger",
        kind::MELEE_WEAPON,
        LootAction::Sell,
    );
    c.world.objects.get_mut(&0x8000_0032).unwrap().value = 500;
    c.world.stats.attributes[0].base = 60;
    let (_, capacity) = c.burden();
    c.world.stats.ints.retain(|(k, _)| *k != 5);
    c.world.stats.ints.push((5, (capacity * 3) as i32));
    let cfg = c.autoplay.config.growth.clone();
    assert!(!c.salables(&cfg).is_empty(), "nothing for a counter");
    assert!(!c.is_mule_wanted(), "the mule called with loot to sell");
    // Sold, and still heavy with what he keeps: the mule.
    c.world.objects.remove(&0x8000_0032);
    assert!(c.is_mule_wanted(), "sold down and still heavy, no mule");
}

#[test]
fn each_kind_has_its_shelf_by_item_type() {
    use crate::autoplay::Shelf;
    assert_eq!(Shelf::of(kind::TINKERING_MATERIAL, 0), Shelf::Salvage);
    assert_eq!(Shelf::of(kind::KEY, 0), Shelf::Keys);
    assert_eq!(Shelf::of(kind::ARMOR, 0), Shelf::Armor);
    assert_eq!(Shelf::of(kind::CLOTHING, 0), Shelf::Armor);
    assert_eq!(Shelf::of(kind::MELEE_WEAPON, 0), Shelf::Weapons);
    assert_eq!(Shelf::of(kind::MISSILE_WEAPON, 0), Shelf::Weapons);
    assert_eq!(Shelf::of(kind::CASTER, 0), Shelf::Weapons);
    assert_eq!(Shelf::of(kind::JEWELRY, 0), Shelf::Other);
    assert_eq!(Shelf::of(kind::GEM, 0), Shelf::Other);
}

#[test]
fn a_bag_of_salvage_and_a_breastplate_go_to_two_mules_a_shelf_each() {
    // The user (2026-11-23): mules are one pool, salvage, keys, armor and weapons kept apart.
    use crate::autoplay::Shelf;
    let now = Instant::now();
    let mut c = hunter();
    let (bag, plate) = (0x8000_0011, 0x8000_0012);
    carried(
        &mut c,
        bag,
        "Salvaged Steel",
        kind::TINKERING_MATERIAL,
        LootAction::Salvage,
    );
    let o = c.world.objects.get_mut(&bag).unwrap();
    o.structure = 100;
    o.usable = 0x0008_0008;
    carried(&mut c, plate, "Breastplate", kind::ARMOR, LootAction::Keep);
    let mut load = c.mule_load();
    load.sort_unstable();
    assert_eq!(load, vec![bag, plate]);
    c.autoplay.muling.loading = true;
    assert_eq!(c.mule_shelf_wanted(), Some(Shelf::Salvage));
    let place = mule_at(&mut c, 2.0);
    c.set_mule_meet(Some(Meet {
        name: "Mule".into(),
        place,
        shelf: Some(Shelf::Salvage),
    }));
    assert!(c.autoplay_mule(now), "loading the salvage mule");
    assert_eq!(c.giving.as_ref().map(|g| g.items.clone()), Some(vec![bag]));
    c.giving = None;
    c.world.objects.remove(&bag);
    assert!(!c.autoplay_mule(now), "done with the salvage mule");
    assert!(
        c.autoplay.muling.loading,
        "still loading: the breastplate's shelf"
    );
    assert_eq!(c.mule_shelf_wanted(), Some(Shelf::Armor));
}

#[test]
fn every_legendary_key_goes_to_the_keys_mules_and_other_keys_stay() {
    // The user (2026-11-23): all types of legendary keys go to key mules.
    use crate::autoplay::Shelf;
    let mut c = hunter();
    let keys = [
        (0x8000_0021, 48747, "Legendary Key", kind::KEY),
        (0x8000_0022, 51954, "Durable Legendary Key", kind::KEY),
        (0x8000_0023, 48908, "Shattered Legendary Key", kind::MISC),
        (0x8000_0024, 6876, "Sturdy Iron Key", kind::KEY),
    ];
    for (guid, wcid, name, item_type) in keys {
        carried(&mut c, guid, name, item_type, LootAction::Keep);
        let o = c.world.objects.get_mut(&guid).unwrap();
        o.weenie_class_id = wcid;
        // Used on a chest: a tool.
        o.usable = 0x0020_0008;
        let stats = c.stats_of(guid).unwrap();
        c.autoplay.ledger.remember(&stats, LootAction::Keep);
    }
    let mut load = c.mule_load();
    load.sort_unstable();
    assert_eq!(load, vec![0x8000_0021, 0x8000_0022, 0x8000_0023]);
    c.autoplay.muling.loading = true;
    assert_eq!(c.mule_shelf_wanted(), Some(Shelf::Keys));
    let o = &c.world.objects[&0x8000_0023];
    assert_eq!(Shelf::of(o.item_type, o.weenie_class_id), Shelf::Keys);
}
