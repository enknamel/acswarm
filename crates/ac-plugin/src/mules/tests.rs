use super::*;

const HOST: &str = "play.example:9000";

fn mule(account: &str, room: Option<u32>) -> Mule {
    Mule {
        host: HOST.into(),
        account: account.into(),
        character: format!("{account} char"),
        room,
        ready: room.is_some(),
        ..Default::default()
    }
}

#[test]
fn the_mule_with_most_room_is_picked_and_a_full_or_running_one_never() {
    let roster = vec![
        mule("a", Some(40)),
        mule("b", Some(3)),
        mule("c", Some(90)),
        mule("d", Some(200)),
    ];
    assert_eq!(
        pick(&roster, HOST, &["d".into()], Shelf::Armor),
        Some(2),
        "d is logged in"
    );
    assert_eq!(
        pick(&roster, "other:9000", &[], Shelf::Armor),
        None,
        "another server's"
    );
    let full = vec![mule("b", Some(3))];
    assert_eq!(
        pick(&full, HOST, &[], Shelf::Armor),
        None,
        "a new one is made"
    );
}

#[test]
fn a_mule_never_in_the_world_counts_as_roomy() {
    let roster = vec![mule("a", Some(40)), mule("new", None)];
    assert_eq!(pick(&roster, HOST, &[], Shelf::Armor), Some(1));
}

#[test]
fn mules_are_named_after_their_character_with_letters_only() {
    assert_eq!(
        names_for("rawrtherton", "Blargerton", 1),
        ("rawrthertonmule1".into(), "Blargerton Mule A".into())
    );
    assert_eq!(
        names_for("Raw-r", "+Scn Seller", 27).1,
        "Scn Seller Mule AA"
    );
}

#[test]
fn a_password_is_long_and_never_the_same_twice() {
    let (a, b) = (password(), password());
    assert_eq!(a.len(), 20);
    assert!(a.chars().all(|c| c.is_ascii_alphanumeric()));
    assert_ne!(a, b);
}

#[test]
fn a_failed_mule_is_never_picked_and_its_number_never_used_again() {
    let mut failed = mule("rawrmule2", None);
    failed.failed = true;
    let mules = Mules {
        roster: vec![mule("rawrmule1", Some(3)), failed],
        ..Default::default()
    };
    assert_eq!(pick(&mules.roster, HOST, &[], Shelf::Armor), None);
    assert_eq!(mules.made_on(HOST), 2, "the next is rawrmule3");
}

#[test]
fn a_delivery_asked_for_is_taken_once_and_keeps_only_items_on_mules() {
    let mut board = crate::Blackboard::default();
    let ask = |board: &mut crate::Blackboard, items: Vec<Wanted>| {
        let mut asked: Vec<Request> = board
            .get(DELIVER_KEY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        asked.push(Request {
            to: "rawrtherton".into(),
            items,
        });
        board.set_local(DELIVER_KEY, serde_json::to_value(asked).unwrap());
    };
    let w = |account: &str, guid: u32| Wanted {
        account: account.into(),
        guid,
    };
    ask(&mut board, vec![w("a", 1), w("stranger", 2)]);
    ask(&mut board, vec![w("a", 1), w("b", 3)]);
    let mut mules = Mules {
        roster: vec![mule("a", Some(40)), mule("b", Some(90))],
        ..Default::default()
    };
    let mut settings = crate::Settings::new();
    let mut icons = crate::IconCache::default();
    let mut cx = crate::Ctx {
        clients: Vec::new(),
        index: 0,
        board: &mut board,
        settings: &mut settings,
        icons: &mut icons,
        dt: 0.05,
        now: std::time::Instant::now(),
        chat: Vec::new(),
        activate: None,
        quit: false,
        pick_data_dir: false,
        start_sessions: Vec::new(),
        stop_sessions: Vec::new(),
    };
    mules.take_requests(&mut cx);
    assert_eq!(mules.deliveries.len(), 1, "one receiver, one delivery");
    assert_eq!(
        mules.deliveries[0].items,
        vec![("a".to_string(), 1), ("b".to_string(), 3)],
        "the stranger's is no mule's, and the repeat is asked once"
    );
    assert_eq!(mules.wanted(), vec!["a".to_string(), "b".to_string()]);
    mules.take_requests(&mut cx);
    assert_eq!(
        mules.deliveries[0].items.len(),
        2,
        "a request is taken once"
    );
}

/// A mule session on `account`, Str 10 (a wall of 4500), carrying `burden`, a 102-slot pack.
fn mule_session(account: &str, burden: i32) -> Client {
    let mut c = Client::offline(std::rc::Rc::new(ac_scene::Assets::empty()));
    c.config.host = HOST.into();
    c.config.account = account.into();
    let me = 0x5000_0001;
    c.world.player_guid = Some(me);
    c.world.objects.insert(
        me,
        ac_world::WorldObject {
            guid: me,
            is_player: true,
            items_capacity: 102,
            ..Default::default()
        },
    );
    c.world.stats.attributes[0].base = 10;
    // ENCUMBRANCE_VAL, what the server says is carried.
    c.world.stats.ints.push((5, burden));
    c
}

#[test]
fn a_mule_logged_off_full_is_not_picked_again() {
    // Blargerton Mule B, 44886 of 45000 with 17 slots free, refused every give; logged off, its
    // room was counted by slots alone and it was picked again, and refused again.
    let now = std::time::Instant::now();
    let mut board = crate::Blackboard::default();
    let mut settings = crate::Settings::new();
    let mut icons = crate::IconCache::default();
    let (mut heavy, mut light) = (mule_session("a", 4_450), mule_session("b", 0));
    assert!(heavy.room_anywhere() >= ROOM_LEAST, "slots to spare");
    let mut mules = Mules {
        // b: a load just ended with it full, by the server's word (`tend_loading`).
        roster: vec![mule("a", Some(1)), mule("b", Some(0))],
        started: vec![("a".into(), now), ("b".into(), now)],
        ..Default::default()
    };
    let mut cx = crate::Ctx {
        clients: vec![&mut heavy, &mut light],
        index: 0,
        board: &mut board,
        settings: &mut settings,
        icons: &mut icons,
        dt: 0.05,
        now,
        chat: Vec::new(),
        activate: None,
        quit: false,
        pick_data_dir: false,
        start_sessions: Vec::new(),
        stop_sessions: Vec::new(),
    };
    mules.keep_sessions(&mut cx);
    assert_eq!(
        cx.stop_sessions,
        vec![0, 1],
        "nothing wants them: logged off"
    );
    assert_eq!(mules.roster[0].room, Some(0), "counted by slots alone");
    assert_eq!(mules.roster[1].room, Some(0), "the server's no forgotten");
    assert_eq!(
        pick(&mules.roster, HOST, &[], Shelf::Armor),
        None,
        "a full one picked"
    );
}

#[test]
fn a_shelf_takes_its_own_mules_first_then_one_with_no_shelf_never_another_shelfs() {
    // The user (2026-11-23): mules are one pool, organised by kind.
    let shelved = |account: &str, room: u32, shelf: Option<Shelf>| Mule {
        shelf,
        ..mule(account, Some(room))
    };
    let roster = vec![
        shelved("salvage", 50, Some(Shelf::Salvage)),
        shelved("weapons", 80, Some(Shelf::Weapons)),
        shelved("old", 200, None),
    ];
    assert_eq!(pick(&roster, HOST, &[], Shelf::Salvage), Some(0));
    assert_eq!(pick(&roster, HOST, &[], Shelf::Weapons), Some(1));
    assert_eq!(
        pick(&roster, HOST, &[], Shelf::Armor),
        Some(2),
        "one with no shelf yet"
    );
    let taken = vec![shelved("weapons", 80, Some(Shelf::Weapons))];
    assert_eq!(
        pick(&taken, HOST, &[], Shelf::Salvage),
        None,
        "a new one is made"
    );
}

/// A character with a full salvage bag and a kept breastplate in a pack of two slots, its mule
/// runs on: a mule is wanted, for two shelves.
fn hunter_of_two_shelves() -> Client {
    use ac_client::testkit;
    use ac_world::item_type as kind;
    let mut c = testkit::character_of_level(testkit::no_data(), 75);
    testkit::with_a_pack(&mut c, 2);
    c.config.host = HOST.into();
    c.config.account = "hunter".into();
    c.world.stats.name = "Hunter".into();
    testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    testkit::a_loot_profile(&mut c, "mule-shelf-test");
    c.autoplay.config.growth.mule_runs = true;
    let things = [
        (0x8000_0011, "Salvaged Steel", kind::TINKERING_MATERIAL),
        (0x8000_0012, "Breastplate", kind::ARMOR),
    ];
    for (guid, name, item_type) in things {
        testkit::thing_in_the_pack(&mut c, guid, name, 1);
        let o = c.world.objects.get_mut(&guid).unwrap();
        o.item_type = item_type;
        o.structure = 100;
        if item_type == kind::TINKERING_MATERIAL {
            o.usable = 0x0008_0008;
        }
        let appraisal = ac_net::messages::Appraisal {
            guid,
            success: true,
            ..Default::default()
        };
        c.appraisals.insert(guid, appraisal);
        let stats = c.stats_of(guid).unwrap();
        c.autoplay
            .ledger
            .remember(&stats, ac_client::autoplay::LootAction::Keep);
    }
    c
}

#[test]
fn a_hunter_loads_a_shelf_onto_its_mule_then_the_next_shelf_onto_the_next() {
    // The user (2026-11-23): mules are one pool, salvage, keys, armor and weapons kept apart.
    let now = std::time::Instant::now();
    let mut board = crate::Blackboard::default();
    let mut settings = crate::Settings::new();
    let mut icons = crate::IconCache::default();
    let mut hunter = hunter_of_two_shelves();
    assert!(hunter.is_mule_wanted(), "a low pack of kept things");
    let shelved = |account: &str, shelf: Shelf| Mule {
        shelf: Some(shelf),
        ..mule(account, Some(50))
    };
    let mut mules = Mules {
        roster: vec![
            shelved("arm", Shelf::Armor),
            shelved("salv", Shelf::Salvage),
        ],
        ..Default::default()
    };
    let mut cx = crate::Ctx {
        clients: vec![&mut hunter],
        index: 0,
        board: &mut board,
        settings: &mut settings,
        icons: &mut icons,
        dt: 0.05,
        now,
        chat: Vec::new(),
        activate: None,
        quit: false,
        pick_data_dir: false,
        start_sessions: Vec::new(),
        stop_sessions: Vec::new(),
    };
    mules.send_for(&mut cx);
    let l = mules.loading.clone().expect("a mule sent for");
    assert_eq!((l.mule.as_str(), l.shelf), ("salv", Shelf::Salvage));
    // The bag given: the salvage mule is let go, the loading going on for the breastplate.
    cx.clients[0].world.objects.remove(&0x8000_0011);
    mules.tend_loading(&mut cx, &l);
    assert!(mules.loading.is_none(), "the salvage mule let go");
    assert!(cx.clients[0].is_mule_wanted(), "still loading");
    mules.send_for(&mut cx);
    let l = mules.loading.clone().expect("the next mule sent for");
    assert_eq!((l.mule.as_str(), l.shelf), ("arm", Shelf::Armor));
}
