use super::*;

fn cells(r: &Row) -> Vec<u32> {
    r.places.iter().map(|p| p.cell).collect()
}

fn row(id: &str, kind: Kind, giver: &str) -> &'static Row {
    rows_of(id)
        .find(|r| r.kind == kind && r.giver == giver)
        .unwrap_or_else(|| panic!("{id}: no {kind:?} row from {giver}"))
}

#[test]
fn san_mings_blood_shreth_kill_task_loads_as_the_design_works_it() {
    let start = row("killtaskbloodshreth", Kind::Start, "San Ming");
    assert_eq!(start.stamps, ["killtaskbloodshreth"]);
    assert_eq!(start.reward.xp_at(1_000_000), 0);
    let kill = row("killtaskbloodshreth", Kind::Kill, "San Ming");
    assert_eq!(kill.title, "Blood Shreth Kill Task");
    assert_eq!((kill.giver_wcid, cells(kill)), (31641, vec![0xDA55_001D]));
    assert_eq!(kill.want, Want::Kill("killtaskbloodshreth".into()));
    assert_eq!(kill.count, 10);
    assert_eq!(kill.repeat, Repeat::After(72_000));
    assert_eq!(kill.timer, "killtaskbloodshrethwait");
    assert_eq!(kill.needs, ["killtaskbloodshreth"]);
    assert_eq!(kill.gives, [(31617, 1)]);
    assert_eq!(kill.reward.share, Share::Allegiance);
    // 1.33 of the XP to the next level, capped at 120,000.
    assert_eq!(kill.reward.xp_at(10_000), 13_300);
    assert_eq!(kill.reward.xp_at(1_000_000), 120_000);
    let shreth: Vec<&Source> = sources_of(&kill.want).collect();
    assert!(shreth
        .iter()
        .any(|s| s.wcid == 4110 && s.kind == Yield::Kill && s.level == 8));
    assert!(shreth[0].landblocks.contains(&(0x162, 17)));
}

#[test]
fn a_red_rat_tail_is_one_quest_per_reward_for_any_of_its_givers() {
    // Nine Collector weenies, one row each, in fourteen places (three a generator puts out) give
    // Stamina Elixirs; Wa Shi Pyreals.
    let rows: Vec<&Row> = rows_of("give:3684:2470").collect();
    assert_eq!(rows.len(), 9);
    assert_eq!(rows.iter().map(|r| r.places.len()).sum::<usize>(), 14);
    assert!(rows
        .iter()
        .all(|r| r.title == "Red Rat Tail for Stamina Elixir"));
    assert_eq!(
        row("give:3684:273", Kind::Item, "Wa Shi").gives,
        [(273, 900)]
    );
    let yukara = row("give:3684:2470", Kind::Item, "Yukara Miko the Collector");
    assert_eq!(cells(yukara), [0x2B11_0112]);
    assert_eq!(yukara.hand, Handing::Give);
    assert_eq!((yukara.want.clone(), yukara.count), (Want::Item(3684), 1));
    assert_eq!(yukara.reward.xp_at(5_000_000), 1_000);
    assert_eq!(yukara.reward.share, Share::None);
    assert_eq!(yukara.gives, [(2470, 10)]);
    assert_eq!(yukara.repeat, Repeat::Any);
    let tail = yukara.item.as_ref().expect("the wanted item");
    assert_eq!(
        (tail.name, tail.item_type, tail.value),
        ("Red Rat Tail", 0x80, 2)
    );
    let rat = sources_of(&Want::Item(3684))
        .find(|s| s.wcid == 949)
        .expect("the Red Rat drops it");
    assert_eq!((rat.kind, rat.level, rat.chance), (Yield::Drop, 15, 0.15));
}

#[test]
fn holtburgs_barkeep_and_pathwarden_talks_chain() {
    let alcott = row("tothebarkeep", Kind::Talk, "Alcott");
    assert_eq!(cells(alcott), [0xA9B4_0019]);
    assert_eq!(alcott.reward.xp_at(0), 7_000);
    assert_eq!(alcott.repeat, Repeat::Once);
    assert_eq!(alcott.stamps, ["lifestonefound1111", "tothebarkeep"]);
    assert!(alcott.needs.is_empty());
    let buck = row("topathwarden", Kind::Talk, "Buckminster");
    assert_eq!(buck.title, "Sent to the Pathwarden");
    assert_eq!(buck.reward.xp_at(0), 9_300);
    assert_eq!(buck.gives, [(273, 500)]);
    // Buckminster pays with ToTheBarkeep held or not (sets 62063 and 62066), so it asks nothing.
    assert!(buck.needs.is_empty());
    let thorolf = row("pathwardenfound1111", Kind::Talk, "Pathwarden Thorolf");
    assert_eq!(thorolf.reward.xp_at(0), 12_500);
    assert_eq!(thorolf.needs, ["topathwarden"]);
    assert!(stamped_by("ToPathwarden").any(|r| r.giver == "Buckminster"));
}

#[test]
fn every_row_says_what_it_does_and_asks_its_own_kind_of_thing() {
    // Every quest is in, XP or not: a need nobody stamps or an item nothing drops stays a row
    // (the board says it can't yet), so only the row's own shape is checked.
    assert!(all().len() > 10_000, "{} rows", all().len());
    for r in all() {
        assert!(!r.does.is_empty(), "{}: does nothing", r.id);
        let fits = match r.kind {
            Kind::Kill => matches!(r.want, Want::Kill(_)),
            Kind::Item => matches!(r.want, Want::Item(_)),
            Kind::Talk | Kind::Start => r.want == Want::Nothing,
        };
        assert!(fits, "{}: {:?} asks {:?}", r.id, r.kind, r.want);
        assert_eq!(r.random, r.unread.contains(&"a random reply") && r.random);
    }
}

#[test]
fn sir_ginazio_stamps_the_eater_pit_flag() {
    let gin = stamped_by("Eaterpit")
        .find(|r| r.giver == "Sir Ginazio")
        .expect("Sir Ginazio stamps eaterpit");
    assert_eq!(
        (gin.id, gin.kind, gin.giver_wcid),
        ("ginsword", Kind::Talk, 29488)
    );
    assert_eq!(cells(gin), [0x2AEE_002C]);
    assert!(!gin.has_xp());
}

#[test]
fn fiun_rehlyun_takes_the_insatiable_jaw_for_augmentation_access() {
    let fiun = row(
        "augmentationprovinggroundaccess",
        Kind::Item,
        "Fiun Rehlyun",
    );
    assert_eq!(
        (fiun.want.clone(), fiun.hand),
        (Want::Item(28719), Handing::Give)
    );
    assert_eq!(fiun.stamps, ["augmentationprovinggroundaccess"]);
    assert!(!fiun.has_xp() && !fiun.has_unread());
    assert_eq!(fiun.does, ["flag", "takes"]);
    assert!(sources_of(&Want::Item(28719)).any(|s| s.wcid == 28848));
    // The Blank Augmentation Gem is one quest per trainer's gem, the player's choice, and one
    // for Nalicana's luminance on a check the client cannot read.
    let mut gems: Vec<&str> = all().iter().map(|r| r.id).collect();
    gems.retain(|id| id.starts_with("give:29295:"));
    gems.dedup();
    assert!(gems.len() > 20, "{} gems", gems.len());
    let piersanti = row("give:29295:29269", Kind::Item, "Piersanti Linante");
    assert_eq!(
        piersanti.title,
        "Blank Augmentation Gem for Critical Protection"
    );
    assert_eq!(rows_of("give:29295:29269").count(), 1);
    assert!(rows_of("give:29295:none").any(|r| r.does.contains(&"luminance") && r.has_unread()));
}

#[test]
fn a_random_reply_is_one_row_listing_every_reward() {
    let r = all()
        .iter()
        .find(|r| r.random && r.gives.len() > 3)
        .expect("a random reply with several rewards");
    assert!(r.unread.contains(&"a random reply"), "{}", r.id);
    assert!(!r.has_xp() || r.has_unread());
}

#[test]
fn every_line_of_both_files_parses_and_givers_stand_in_the_world() {
    assert_eq!(lines(QUESTS).count(), all().len());
    assert_eq!(lines(GIVERS).count(), givers().places.len());
    let from_file = sources().iter().filter(|s| s.kind != Yield::Vendor);
    assert_eq!(lines(SOURCES).count(), from_file.count());
    for s in sources().iter().filter(|s| !s.kind.is_hunted()) {
        assert_eq!(s.places.len(), s.landblocks.len(), "{} {}", s.wcid, s.name);
    }
    for s in sources().iter().filter(|s| s.kind.is_hunted()) {
        assert_eq!(s.rates.len(), s.landblocks.len(), "{} {}", s.wcid, s.name);
    }
    for r in all() {
        assert!(
            !r.places.is_empty() || r.hand == Handing::Read,
            "{}: nowhere",
            r.id
        );
    }
    for p in &givers().places {
        let (x, y) = (p.cell >> 24, (p.cell >> 16) & 0xFF);
        assert!(x < 0xFF && y < 0xFF, "cell {:08X}", p.cell);
        let local = p.at - crate::landblock_origin(p.cell);
        assert!(
            p.is_indoors() || (0.0..=192.0).contains(&local.x),
            "{:08X}",
            p.cell
        );
    }
}

#[test]
fn level_proportional_xp_rounds_half_to_even_as_dotnet_does() {
    let half = Reward {
        xp: 0,
        xp_level: 0.5,
        xp_min: 0,
        xp_max: 0,
        share: Share::Allegiance,
    };
    assert_eq!(half.xp_at(5), 2, "2.5 rounds to 2");
    assert_eq!(half.xp_at(7), 4, "3.5 rounds to 4");
    let floored = Reward {
        xp_min: 100,
        ..half
    };
    assert_eq!(floored.xp_at(10), 100);
}

#[test]
fn a_giver_in_a_quest_only_dungeon_is_locked_until_the_flag_is_held() {
    let shut = all().iter().find_map(|r| r.locked_by(&[]).map(|f| (r, f)));
    if let Some((r, flag)) = shut {
        assert_eq!(r.locked_by(&[flag.to_string()]), None, "{}", r.id);
    }
    assert_eq!(
        row("tothebarkeep", Kind::Talk, "Alcott").locked_by(&[]),
        None
    );
}

#[test]
fn an_items_own_pickup_limit_and_a_level_ladder_are_read_into_the_rows() {
    // Southern Tumerok Insignia: one looted a 20 h wait (Player_Inventory.cs:1249-1262).
    let ufet = rows_of("give:43419").next().expect("Ufet's insignia");
    assert_eq!(ufet.repeat, Repeat::After(72_000));
    assert_eq!(ufet.timer, "southerntumerokinsignia");
    // Carpenter Wasp Wing: CarpWing allows one pickup ever.
    assert!(rows_of("waspwingdone").all(|r| r.repeat == Repeat::Once));
    // Rat King's Tail asks the flag its pickup is restricted to (QuestRestriction).
    let tail = row("ratcatcherquestcompleted", Kind::Item, "Lo Raen");
    assert!(tail.needs.contains(&"ratcatcherquestacquired".to_string()));
    // Syltyn Rillon's bands, each read from the failure of the one before (sets 48828-48837).
    // Her talk that hands the sword over (no XP, another quest's wait unread) is a row too.
    let bands: Vec<(u32, u32)> = rows_of("gotfrozenfuryaward")
        .filter(|r| r.kind == Kind::Item)
        .map(|r| (r.min_level, r.max_level))
        .collect();
    assert_eq!(bands, [(1, 49), (50, 64), (65, 79), (80, 0)]);
    // Archmage Ichihiri's start talk asks her 20 h wait; the hand-in carries it.
    let blood = row("tuskerbloodcollectionwait", Kind::Item, "Archmage Ichihiri");
    assert_eq!(blood.repeat, Repeat::After(72_000));
}

#[test]
fn a_keys_pickup_limit_is_known_by_its_stamp() {
    // The Ancient Key (keyadja) a Putrid Moarsman drops: one a 20 h wait, kept under NovQuest1.
    let key = pickup_limit(8511).expect("the Ancient Key");
    assert_eq!((key.stamp, key.wait, key.solves), ("novquest1", 72_000, -1));
    assert_eq!(pickup_limit(1), None);
}

#[test]
fn a_chests_guardians_spawn_nowhere() {
    // Arwic's Legendary Chests (0xC6A9) hold a generator put in them (where_Create Contain): the
    // creatures it lists come only for whoever opens one, so Arwic is no Blood Shreth spawn.
    assert!(crate::hunting::at(0xC6A9).is_none(), "a ground in Arwic");
    let shreth = Want::Kill("killtaskbloodshreth".into());
    let at: Vec<u32> = sources_of(&shreth)
        .flat_map(|s| s.landblocks.iter().map(|&(lb, _)| lb))
        .collect();
    assert!(!at.contains(&0xC6A9), "{at:x?}");
    assert!(at.contains(&0xCE4E), "{at:x?}");
}

#[test]
fn the_necklace_of_leerargh_comes_from_a_locked_chest_whose_key_a_scamp_drops() {
    // magicitemtraining3: Bleeargh takes the necklace (27902), which only chest 27890 holds
    // (its generator), locked with KeyMosswartNecklaceLeerargh; the Smelly Key (27896) opens it.
    let hand_in = rows_of("magicitemtraining3").find(|r| r.kind == Kind::Item);
    assert_eq!(hand_in.map(|r| &r.want), Some(&Want::Item(27902)));
    let from: Vec<&Source> = sources_of(&Want::Item(27902)).collect();
    assert_eq!(from.len(), 1, "{from:?}");
    let chest = from[0];
    assert_eq!((chest.kind, chest.wcid), (Yield::Container, 27890));
    assert_eq!(chest.landblocks, [(0x0177_0297, 1)]);
    let local = chest.places[0].at - crate::landblock_origin(0x0177_0297);
    assert!(
        local.distance(Vec3::new(20.37, -271.08, 24.0)) < 0.1,
        "{local}"
    );
    assert_eq!(chest.keys, [(27896, "A Smelly Key".to_string())]);
    let key: Vec<&Source> = sources_of(&Want::Item(27896)).collect();
    assert!(
        key.iter()
            .any(|s| s.kind == Yield::Drop && s.wcid == 27892 && s.landblocks == [(0x177, 1)]),
        "{key:?}"
    );
    let grounds = crate::quest_chain::source_grounds(&Want::Item(27896));
    assert!(
        grounds.first().is_some_and(|g| g.place.is_some()),
        "{grounds:?}"
    );
}

#[test]
fn the_imbued_focusing_stone_is_made_by_using_the_plain_one_on_the_vortex() {
    // Le-Ai Rea takes the imbued stone (8904); recipe 1838 makes it from the plain Focusing Stone
    // (8903) used on the Vortex (8907), placed once at 0x02AB010A; a Lich Overseer drops 8903.
    let hand_in = rows_of("give:8904").find(|r| r.kind == Kind::Item);
    assert_eq!(hand_in.map(|r| r.giver_wcid), Some(4122));
    let from: Vec<&Source> = sources_of(&Want::Item(8904)).collect();
    assert_eq!(from.len(), 1, "{from:?}");
    let vortex = from[0];
    assert_eq!((vortex.kind, vortex.wcid), (Yield::Use, 8907));
    assert_eq!(vortex.name, "Vortex");
    assert_eq!(vortex.landblocks, [(0x02AB_010A, 1)]);
    let local = vortex.places[0].at - crate::landblock_origin(0x02AB_010A);
    assert!(
        local.distance(Vec3::new(0.0, -180.0, -12.0)) < 0.1,
        "{local}"
    );
    assert_eq!(vortex.keys, [(8903, "Focusing Stone".to_string())]);
    let stone: Vec<&Source> = sources_of(&Want::Item(8903)).collect();
    assert!(
        stone
            .iter()
            .any(|s| s.kind == Yield::Drop && s.wcid == 4124 && s.landblocks == [(0x188, 1)]),
        "{stone:?}"
    );
}

#[test]
fn a_shop_selling_a_wanted_item_is_a_source_of_it() {
    let sold = sources()
        .iter()
        .find(|s| s.kind == Yield::Vendor)
        .expect("a shop source");
    let Want::Item(w) = sold.want else {
        panic!("{sold:?}")
    };
    let shop = crate::shops::all()
        .iter()
        .find(|s| s.wcid == sold.wcid)
        .expect("its shop");
    assert!(shop.stocks_wcid(w));
    assert_eq!(sold.places.len(), 1);
}

#[test]
fn the_stamped_rithwic_letter_is_made_by_using_the_town_stamp_on_a_lucky_gold_letter() {
    // Recipe 1777: the Rithwic Town Stamp (8738) used on a carried Lucky Gold Letter (45875).
    let from: Vec<&Source> = sources_of(&Want::Item(70307)).collect();
    let combine = from
        .iter()
        .find(|s| s.kind == Yield::Combine)
        .expect("no combine");
    let keys: Vec<u32> = combine.keys.iter().map(|k| k.0).collect();
    assert_eq!(keys, [8738, 45875], "the stamp used on the letter");
    assert!(combine.landblocks.is_empty());
}

#[test]
fn a_gift_punished_with_harm_is_no_quest_and_a_recall_scroll_is_one_to_read() {
    // The Healer's Heart handed to the temple Guardian is met with Soul Dissolution.
    assert_eq!(rows_of("give:8552").count(), 0);
    // What players go for is the scroll beside it in the Mistress' Chest.
    let learn: Vec<&Row> = rows_of("learn:2023").collect();
    assert_eq!(learn.len(), 1);
    let r = learn[0];
    assert_eq!(
        (r.hand, &r.want, r.teaches(), r.repeat),
        (Handing::Read, &Want::Item(8530), Some(2023), Repeat::Once)
    );
    assert!(r.places.is_empty() && r.giver.is_empty());
    let chest = sources_of(&Want::Item(8530)).next().expect("a source");
    assert_eq!(
        (chest.kind, chest.name.as_str()),
        (Yield::Container, "Mistress' Chest")
    );
    assert!(chest.keys.iter().any(|k| k.0 == 8511));
    assert!(
        sources_of(&Want::Item(8511)).any(|s| s.kind == Yield::Drop && s.name == "Putrid Moarsman")
    );
}

#[test]
fn a_portal_gem_comes_from_its_shop_or_its_drop() {
    // The invitation to Ithaenc is bought; the Copper Ward gem drops from Captain Ramelle.
    assert!(sources_of(&Want::Item(14915))
        .any(|s| s.kind == Yield::Vendor && s.name == "Wedding Planner"));
    assert!(sources_of(&Want::Item(29444))
        .any(|s| s.kind == Yield::Drop && s.name == "Captain Ramelle" && s.chance == 1.0));
}

#[test]
fn the_mire_witch_is_a_rare_spawn_and_the_key_moarsman_a_sure_one() {
    // 0.49% of a Marae Lassel shore generator's rolls put out her camp; the Catacombs of Ithaenc's
    // key-carrying Putrid Moarsman stands on a generator that always makes him.
    assert!(spawn_share(9163) < 0.05, "{}", spawn_share(9163));
    assert_eq!(spawn_share(8866), 1.0);
    // A creature the table does not name is taken for a sure one.
    assert_eq!(spawn_share(u32::MAX), 1.0);
}

#[test]
fn a_portal_source_and_a_watched_kill_with_its_deaths_column_parse() {
    let portal = "flag:accessboss3,portal,34518,Arena 3,0,1,00B00169:1,30 -1546 0,,,,,";
    let s = parse_source(portal).expect("a portal row");
    assert_eq!(
        (s.kind, s.want),
        (Yield::Portal, Want::Flag("accessboss3".into()))
    );
    assert_eq!(s.places.len(), 1);
    let revealed = portal.replace(",portal,", ",revealed,");
    assert_eq!(
        parse_source(&revealed).map(|s| s.kind),
        Some(Yield::Revealed)
    );
    let heard = "event:stonefistsbossstart,kill,199,Magma Golem,100,1,B6:2,,,1,4:0,,,8";
    let s = parse_source(heard).expect("a watched kill with its deaths");
    assert_eq!(
        (s.kind, s.landblocks.as_slice()),
        (Yield::Kill, &[(0xB6, 2)][..])
    );
}

#[test]
fn the_stone_fists_watcher_hears_eight_golem_deaths_in_its_own_arena() {
    // Each Magma and Crystal Golem signals as it dies; the watcher in 0xB6 starts the boss once
    // it has heard eight (EmoteManager.cs:666-676, 1287-1290). Golems elsewhere are not heard.
    let want = Want::Event("stonefistsbossstart".into());
    let mut heard: Vec<(u32, Vec<u32>)> = sources_of(&want)
        .filter(|s| s.kind == Yield::Kill)
        .map(|s| (s.wcid, s.landblocks.iter().map(|l| l.0).collect()))
        .collect();
    heard.sort();
    assert_eq!(heard, [(199, vec![0xB6]), (14800, vec![0xB6])]);
    assert_eq!(deaths_heard("stonefistsbossstart", 199), 8);
    assert_eq!(deaths_heard("stonefistsbossstart", 14800), 8);
    assert_eq!(deaths_heard("aerfallegen", 199), 1);
}

#[test]
fn the_rates_column_is_read_beside_its_landblocks() {
    let s =
        parse_source("6876,drop,10815,Virindi Inquisitor,100,0.8,2AE:19;2AF:37,,,1,19:225;37:435")
            .expect("a row with rates");
    assert_eq!(s.rates.len(), 2);
    let inner = s.rate_at(0x02AF);
    assert_eq!((inner.load, inner.per_hour), (37.0, 435.0));
    // An empty column is unknown: the entries are taken for the load, and none an hour.
    let s = parse_source("6876,drop,10815,Virindi Inquisitor,100,0.8,2AE:19;2AF:37,,,1,")
        .expect("a row with no rates");
    assert!(s.rates.is_empty());
    assert_eq!(
        s.rate_at(0x02AE),
        SpawnRate {
            load: 19.0,
            ..SpawnRate::default()
        }
    );
    // A third figure is what clearing kills: a shore's Mire-Witch camp, a share of a region roll.
    let s = parse_source("9117,drop,9163,Mosswart Mire-Witch,80,1,4497:1,,,0.0049,0:3:84")
        .expect("a row with a clearing");
    assert_eq!(s.rate_at(0x4497).others, 84.0);
    // Rates not one a landblock are no row.
    assert!(
        parse_source("6876,drop,10815,Virindi Inquisitor,100,0.8,2AE:19;2AF:37,,,1,19:225")
            .is_none()
    );
}

#[test]
fn a_generator_that_fills_only_on_demand_holds_nothing_at_load() {
    // With no RegenerationInterval only a container or an event generator fills by itself
    // (WorldObject_Generators.cs:487-491; WorldObject_Tick.cs:77-78): the Mukkir's at 0x0076
    // and the arena's at 0x00B0 wait on a use, so nothing stands there till then.
    let rate = |want: u32, wcid: u32, lb: u32| {
        sources_of(&Want::Item(want))
            .find(|s| s.wcid == wcid && s.kind == Yield::Drop)
            .map(|s| s.rate_at(lb))
            .expect("a dropper")
    };
    let mukkir = rate(34277, 31898, 0x0076);
    assert_eq!((mukkir.load, mukkir.per_hour), (0.0, 0.0), "{mukkir:?}");
    let annihilator = rate(11692, 35160, 0x00B0);
    assert_eq!(annihilator.load, 0.0, "{annihilator:?}");
    // Its other ground fills by itself.
    assert!(rate(34277, 31898, 0x0098).load > 0.0);
}

#[test]
fn the_chakron_holds_its_inquisitors_at_load() {
    // The Chakron's linked placements are sure spawns: every Virindi Inquisitor stands there once
    // the landblock loads, and its slots come back in minutes. A Dark Inferno's open camp is a
    // rare roll of a region generator: next to none at load.
    let key = Want::Item(6876);
    let rate = |wcid: u32, lb: u32| {
        sources_of(&key)
            .find(|s| s.wcid == wcid && s.kind == Yield::Drop)
            .map(|s| s.rate_at(lb))
            .expect("a key dropper")
    };
    let chakron = rate(10815, 0x02AF);
    assert!(chakron.load >= 30.0, "{chakron:?}");
    assert!(chakron.per_hour > 100.0, "{chakron:?}");
    let camp = rate(12023, 0x252D);
    assert!(camp.load < 1.0 && camp.per_hour < 5.0, "{camp:?}");
}

#[test]
fn an_item_a_spawned_objects_use_gives_has_that_object_for_its_source() {
    // His Master's Voice asks Tomb Rubble (70024), handed out by using the Tomb Rubble a
    // generator puts in the tomb while its event runs; only placed objects were looked at.
    let rubble = sources_of(&Want::Item(70024))
        .find(|s| s.wcid == 80066)
        .expect("the Tomb Rubble a source");
    assert_eq!(rubble.kind, Yield::Npc);
    assert_eq!(rubble.event.as_deref(), Some("tombrubbleevent"));
    assert!(!rubble.places.is_empty());
}

#[test]
fn the_font_guardian_starts_the_hidden_crowns_event_once_the_four_valves_have() {
    let crown = crate::portals::event_portals()
        .iter()
        .find(|e| e.wcid == 29788)
        .expect("Qin Xikit's Hidden Crown");
    assert_eq!(
        (
            crown.way.to_cell >> 16,
            crown.way.quest.as_str(),
            crown.event.as_str()
        ),
        (0x00F2, "OnBrowerkQuest", "eventfontbrowerkstopgap")
    );
    let want = Want::Event(crown.event.clone());
    let guardian = sources_of(&want).find(|s| s.kind == Yield::Start);
    let guardian = guardian.expect("the Font Guardian starts it");
    assert_eq!(guardian.wcid, 29730);
    assert_eq!(
        guardian.needs,
        [
            "eventheatfont1",
            "eventheatfont2",
            "eventheatfont3",
            "eventheatfont4"
        ]
    );
    assert_eq!(
        guardian.event, None,
        "the Font Guardian stands, not put out by an event"
    );
}

#[test]
fn the_aetheria_fields_are_used_with_the_aligned_stone_after_their_wisps_die() {
    // A side field hears the stone used inside it once its four wisps' events are on.
    let north = row(
        "efulnorthmanafieldused",
        Kind::Item,
        "Upper Level North Aetheria Mana Field",
    );
    assert_eq!(
        (north.hand, north.want.clone()),
        (Handing::Use, Want::Item(42710))
    );
    assert_eq!(north.clears, [(42670, 4)]);
    assert_eq!(
        (north.repeat, north.stamps.as_slice()),
        (Repeat::Once, &[north.id.to_string()][..])
    );
    assert_eq!(cells(north), [0x8904_033B]);
    assert!(!north.has_unread() && north.needs.is_empty());
    // The centre asks its floor's four and sets AetheriaBitfield (322); the floor below asks it.
    let upper = row("efulcentermanafieldused", Kind::Item, "Aetheria Mana Field");
    assert!(upper.clears.is_empty() && upper.stamps.contains(&"int322=1".to_string()));
    assert_eq!(
        (upper.needs.len(), upper.gives.as_slice()),
        (4, &[(42645, 1)][..])
    );
    let middle = row("efmlcentermanafieldused", Kind::Item, "Aetheria Mana Field");
    assert_eq!(stat_need(&middle.needs[0]), Some((322, 1)));
    assert!(middle.stamps.contains(&"int322=3".to_string()));
    assert_eq!(stat_need("efulnorthmanafieldused"), None);
    assert!(stamped_by("int322=1").any(|r| r.id == upper.id));
    // The stone itself is asked of Cypher the Apprentice.
    assert!(sources_of(&Want::Item(42710)).any(|s| s.kind == Yield::Npc && s.wcid == 42716));
}

#[test]
fn kivik_lirs_sarcophagus_asks_its_fellowship_stamped_by_a_guardians_death() {
    // The use checks ReceivedKivikLirArmor, then the fellowship's KivikLirFinished (InqFellowQuest),
    // then the level ladder 60-79, 80-99, 100 up, read through the rungs failed on the way.
    let asks = |r: &&Row| {
        r.needs
            .iter()
            .any(|n| fellow_need(n) == Some("kiviklirfinished"))
    };
    let bands: Vec<(u32, u32)> = rows_of("receivedkiviklirarmor")
        .filter(asks)
        .map(|r| (r.min_level, r.max_level))
        .collect();
    assert_eq!(bands, [(60, 79), (80, 99), (100, 0)]);
    let gives: Vec<&[(u32, u32)]> = rows_of("receivedkiviklirarmor")
        .filter(asks)
        .map(|r| r.gives.as_slice())
        .collect();
    assert_eq!(gives, [&[(28337, 1)], &[(28338, 1)], &[(28339, 1)]]);
    for r in rows_of("receivedkiviklirarmor").filter(asks) {
        assert_eq!(
            (r.giver_wcid, r.kind, r.hand),
            (28416, Kind::Talk, Handing::Talk)
        );
        assert!(!r.has_unread(), "{:?}", r.unread);
        assert_eq!(r.repeat, Repeat::After(72_000));
    }
    // Any of three guardians' deaths stamps it on the killer's fellowship (Death sets, type 61).
    let by: Vec<&Source> = sources_of(&Want::Fellow("kiviklirfinished".into())).collect();
    assert!(by.iter().all(|s| s.kind == Yield::Kill), "{by:?}");
    let mut wcids: Vec<u32> = by.iter().map(|s| s.wcid).collect();
    wcids.sort_unstable();
    assert_eq!(wcids, [28381, 28382, 28384]);
    assert_eq!(fellow_need("kiviklirfinished"), None);
}

#[test]
fn ixir_zis_consort_comes_by_a_watch_on_the_eyes_the_guardian_feeds() {
    // The Temple Consort Controller's heartbeat starts TempleConsortSummon once its four summons
    // run (weenie 26575, out only while TempleConsortFeeder runs); each Eye of the Watcher starts
    // one while the feeder runs, which the Guardian of the High Matriarch starts for 40-69.
    let of = |e: &str| sources_of(&Want::Event(e.into())).collect::<Vec<_>>();
    let watch = of("templeconsortsummon");
    assert_eq!(watch.len(), 1);
    assert_eq!((watch[0].kind, watch[0].wcid), (Yield::Watch, 26575));
    let summons = (1..=4).map(|i| format!("templeconsortsummon{i}"));
    let mut asked = vec!["templeconsortfeeder".to_string()];
    asked.extend(summons.clone());
    assert_eq!(watch[0].needs, asked);
    for (e, eye) in summons.zip([26576, 26577, 26578, 26579]) {
        let s = of(&e);
        assert_eq!(s.len(), 1, "{e}");
        // Its use drains its user for 292 s (28 Death's Embraces, 10.5 s apart after 6 s).
        let drain = (s[0].kind, s[0].wcid, s[0].band, s[0].drain);
        assert_eq!(drain, (Yield::Start, eye, None, Some(292.0)));
        assert_eq!(s[0].needs, ["templeconsortfeeder"]);
    }
    let feeder = |e: &str| of(e).into_iter().next().unwrap_or_else(|| panic!("{e}"));
    let consort = feeder("templeconsortfeeder");
    assert_eq!((consort.kind, consort.wcid), (Yield::Start, 26564));
    assert_eq!((consort.band, consort.needs.len()), (Some((40, 69)), 0));
    assert_eq!(consort.drain, None);
    assert_eq!(feeder("templeapprenticefeeder").band, Some((70, 99)));
    let matriarch = feeder("templematriarchfeeder");
    assert_eq!(matriarch.band, Some((100, 0)));
    assert!(matriarch.fits_level(120) && !consort.fits_level(120) && consort.fits_level(40));
    // The Consort, whose death stamps the fellowship, comes only once her event is started.
    let kill = sources_of(&Want::Fellow("templekilledibrexijikti".into())).next();
    let kill = kill.expect("her death stamps it");
    assert_eq!(
        (kill.wcid, kill.event.as_deref()),
        (26517, Some("templeconsortsummon"))
    );
}

#[test]
fn cara_the_apprentices_hand_ins_ask_the_mana_fields_the_menhir_rings_count() {
    // Her Refuse emote asks MenhirResearchNPCCounter: twenty, 15-19, 10-14, then 5-9 solves,
    // else "Return to me when you've collected at least five" (InqQuest, InqQuestSolves).
    let counted = |r: &'static Row| {
        let need = r.needs.iter().find_map(|n| Solves::of(n));
        need.filter(|s| s.quest == "menhirresearchnpccounter")
    };
    let gives: Vec<&Row> = rows_of("mehirresearchcomplete0310")
        .filter(|r| r.hand == Handing::Give)
        .collect();
    assert_eq!(gives.len(), 4, "{gives:?}");
    for r in gives {
        let need = counted(r).unwrap_or_else(|| panic!("{r:?}"));
        assert!(
            need.lo >= 5 && !need.is_met(0) && !need.is_met(4),
            "{need:?}"
        );
    }
    assert_eq!(
        Solves::of("solves:menhirresearchnpccounter@15-19"),
        Some(Solves {
            quest: "menhirresearchnpccounter",
            lo: 15,
            hi: Some(19)
        })
    );
    assert!(Solves::of("solves:menhirresearchnpccounter@20-").is_some_and(|s| s.is_met(20)));
    assert_eq!(Solves::of("menhirresearchnpccounter"), None);
}
