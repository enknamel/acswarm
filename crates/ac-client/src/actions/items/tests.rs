use super::*;
use ac_net::messages::{SalvageResult, SalvageYield};

#[test]
fn salvage_text_lists_materials() {
    let res = SalvageResult {
        skill: 40,
        skipped: vec![1],
        yields: vec![
            SalvageYield {
                material: 0x4B,
                workmanship: 8.0,
                units: 3,
            },
            SalvageYield {
                material: 0x3D,
                workmanship: 5.5,
                units: 1,
            },
        ],
        bonus_percent: 0,
    };
    assert_eq!(
            salvage_text(&res),
            "You obtain 3 Oak (workmanship 8.00), 1 Iron (workmanship 5.50) using your Salvaging skill. 1 item(s) could not be salvaged."
        );
    let mut w = ac_net::wire::Writer::new();
    w.u32(28).u32(0).u32(1).u32(0x40).f64(3.0).u32(2).u32(0);
    let parsed = SalvageResult::parse(&w.finish()).unwrap();
    assert_eq!(parsed.skill, 28);
    assert_eq!(parsed.yields[0].units, 2);
    assert_eq!(
        salvage_text(&parsed),
        "You obtain 2 Steel (workmanship 3.00) using your Weapon Tinkering skill."
    );
}

/// The GameAction numbers queued so far, in order.
fn actions_sent(c: &Client) -> Vec<u32> {
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    c.session
        .queued()
        .iter()
        .filter(|(_, b)| b.len() >= 12 && word(b, 0) == 0xF7B1)
        .map(|(_, b)| word(b, 8))
        .collect()
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_use_of_something_in_the_world_reports_the_stop_before_the_use() {
    use ac_net::messages::action::{MOVE_TO_STATE, USE};
    let mut c = crate::testkit::standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    // Moving, as far as the server knows: a stop is owed.
    c.held_run = true;
    let npc = crate::testkit::creature(0x8000_1234, "Boddry the Chancy");
    c.world.objects.insert(npc.guid, npc);
    assert!(c.use_object(0x8000_1234));
    let sent = actions_sent(&c);
    let stop = sent.iter().position(|a| *a == MOVE_TO_STATE);
    let used = sent
        .iter()
        .position(|a| *a == USE)
        .expect("the use goes out");
    assert!(
        stop.is_some_and(|s| s < used),
        "the stop goes out before the use: {sent:x?}"
    );
}

#[test]
fn a_thing_in_a_side_pack_can_be_dropped() {
    // The server finds it there (Player_Inventory.cs:1380); refusing sent nothing, and a script's
    // drop of fifteen caps in a side pack did nothing fifteen times.
    use ac_net::messages::action::DROP_ITEM;
    let mut c = crate::testkit::offline_client();
    c.world.player_guid = Some(crate::testkit::ME);
    let me = c.world.player_guid;
    let (pack, cap, far) = (0x8000_0010, 0x8000_0011, 0x8000_0012);
    for (guid, name, container) in [
        (pack, "Pack", me),
        (cap, "Leather Cap", Some(pack)),
        (far, "Leather Cap", None),
    ] {
        c.world.objects.insert(
            guid,
            ac_world::WorldObject {
                guid,
                name: name.into(),
                container,
                ..Default::default()
            },
        );
    }
    assert!(c.drop_item(cap));
    assert_eq!(actions_sent(&c), vec![DROP_ITEM]);
    assert!(!c.drop_item(far), "not ours to drop");
}

#[test]
fn whatever_the_server_has_no_such_object_of_is_forgotten() {
    // ACE answers a bare guid only for an object it does not have (Player.cs:267-273); one it let go
    // of out of sight goes with no delete, and a body like that was asked at again and again.
    let mut c = crate::testkit::offline_client();
    let now = std::time::Instant::now();
    let (gone, drudge, there) = (0x8000_0a01, 0x8000_0a03, 0x8000_0a02);
    for g in [gone, there] {
        c.world
            .objects
            .insert(g, crate::testkit::corpse(g, "Corpse of Tusker Guard"));
    }
    c.world
        .objects
        .insert(drudge, crate::testkit::creature(drudge, "Drudge Skulker"));
    c.autoplay
        .take_up_corpse(gone, now, std::time::Duration::from_secs(3));
    let answer = |guid: u32, success: u32, ints: &[(u32, i32)]| {
        let mut w = ac_net::wire::Writer::new();
        let flags = if ints.is_empty() {
            0
        } else {
            ac_net::messages::Appraisal::FLAG_INT
        };
        w.u32(guid).u32(flags).u32(success);
        if !ints.is_empty() {
            w.u16(ints.len() as u16).u16(16);
            for (k, v) in ints {
                w.u32(*k).i32(*v);
            }
        }
        w.finish()
    };
    c.appraisal(&answer(gone, 0, &[]));
    c.appraisal(&answer(drudge, 0, &[]));
    // A failed appraisal of one it has still carries its properties: it stays.
    c.appraisal(&answer(there, 0, &[(25, 5)]));
    assert!(
        !c.world.objects.contains_key(&gone),
        "the body is gone from the world"
    );
    assert!(!c.autoplay.is_at_corpse(gone), "and let go of");
    assert!(!c.world.objects.contains_key(&drudge), "not only bodies");
    assert!(
        c.world.objects.contains_key(&there),
        "one the server has stays"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_pickup_while_flying_lands_first() {
    // Blargerton hovered 0.7 m over the Empty Water Skin with flying left on: the server's walk to
    // it never arrived and all three pickups were cancelled (0x36).
    let mut c = crate::testkit::standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    let skin = ac_world::WorldObject {
        guid: 0x8000_0101,
        name: "Empty Water Skin".into(),
        position: Some(ac_world::Position::new_flat(
            0xA9B4_0019,
            glam::Vec3::new(85.0, 7.1, 94.0),
        )),
        ..Default::default()
    };
    c.world.objects.insert(skin.guid, skin);
    c.player.as_mut().unwrap().noclip = true;
    assert!(c.pick_up(0x8000_0101));
    assert!(!c.noclip(), "still flying");
    // Double-clicked by hand, the same.
    c.player.as_mut().unwrap().noclip = true;
    c.interact(0x8000_0101);
    assert!(!c.noclip(), "still flying");
}

#[test]
fn a_wand_is_wielded_or_taken_off_with_another_thing_selected_never_used_on_it() {
    // Blargerton's Slashing Baton, double-clicked with his wielded baton selected, was "used on"
    // it: "You must wield the Slashing Baton to use it", and never went into his hand.
    use ac_net::messages::action::{GET_AND_WIELD_ITEM, PUT_ITEM_IN_CONTAINER, USE_WITH_TARGET};
    use ac_world::{equip, item_type, usable};
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 5);
    let me = crate::testkit::ME;
    let wand = |guid: u32, wielder: Option<u32>| ac_world::WorldObject {
        guid,
        name: "Slashing Baton".into(),
        item_type: item_type::CASTER,
        usable: usable::TARGET_REMOTE | usable::TARGET_VIEWED | 2,
        valid_locations: equip::HELD,
        container: wielder.is_none().then_some(me),
        wielder,
        ..Default::default()
    };
    c.world.objects.insert(0x8000_0201, wand(0x8000_0201, None));
    c.world
        .objects
        .insert(0x8000_0202, wand(0x8000_0202, Some(me)));
    c.selected = Some(0x8000_0202);
    c.interact(0x8000_0201);
    // Asked of the hands' one owner, which wields it once the hand is empty.
    assert_eq!(c.autoplay.pending_wield, Some(0x8000_0201));
    assert!(!actions_sent(&c).contains(&USE_WITH_TARGET));
    c.world.objects.insert(0x8000_0202, wand(0x8000_0202, None));
    c.autoplay_pending_wield(std::time::Instant::now());
    let sent = actions_sent(&c);
    assert!(sent.contains(&GET_AND_WIELD_ITEM), "{sent:x?}");
    assert!(!sent.contains(&USE_WITH_TARGET), "{sent:x?}");
    c.autoplay.pending_wield = None;
    c.world
        .objects
        .insert(0x8000_0202, wand(0x8000_0202, Some(me)));
    // The one in his hand, the other selected, comes off: it was "used on" that one too.
    let before = sent.len();
    c.selected = Some(0x8000_0201);
    c.interact(0x8000_0202);
    let sent = actions_sent(&c)[before..].to_vec();
    assert_eq!(sent, [PUT_ITEM_IN_CONTAINER], "{sent:x?}");
}

#[test]
fn a_wand_in_hand_is_never_put_away_with_no_free_slot_for_it() {
    // ACE takes it out of the hand first, and one no pack then has a slot for is in none and
    // gone (Player_Inventory.cs:1302, :1319-1343): two imbued casters went this way.
    use ac_net::messages::action::PUT_ITEM_IN_CONTAINER;
    use ac_world::item_type::{CASTER, CONTAINER};
    let mut c = crate::testkit::offline_client();
    crate::testkit::with_a_pack(&mut c, 2);
    let me = crate::testkit::ME;
    let (wand, side) = (0x8000_0020, 0x8000_0030);
    crate::testkit::a_weapon(&mut c, wand, CASTER, "Slashing Baton", true);
    crate::testkit::thing_in_the_pack(&mut c, 0x8000_0021, "Gorget", 1);
    crate::testkit::thing_in_the_pack(&mut c, 0x8000_0022, "Armet", 1);
    assert!(!c.can_stow_weapons());
    assert!(!c.put_in_container(wand, me), "asked into a full pack");
    assert_eq!(actions_sent(&c), Vec::<u32>::new());
    // A side pack with a slot takes it; the main pack, once one is free there.
    c.world.objects.insert(
        side,
        ac_world::WorldObject {
            guid: side,
            name: "Pack".into(),
            item_type: CONTAINER,
            items_capacity: 1,
            container: Some(me),
            ..Default::default()
        },
    );
    assert_eq!(c.stow_place(me), Some(side));
    assert!(c.can_stow_weapons());
    assert!(c.put_in_container(wand, me));
    assert_eq!(actions_sent(&c), vec![PUT_ITEM_IN_CONTAINER]);
    let sent = c.session.queued().last().unwrap().1.clone();
    let into = u32::from_le_bytes(sent[sent.len() - 8..sent.len() - 4].try_into().unwrap());
    assert_eq!(into, side, "sent into the pack with no slot");
}
