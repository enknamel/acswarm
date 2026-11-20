//! The design's hand-made suits (docs/suit-builder-design.md §10), each with its known answer.

use std::sync::atomic::AtomicBool;

use ac_suit::{
    build_suits, Activation, Brief, Cut, Excluded, Gear, Rating, RatingGoal, Requirement, SetGoal,
    SkillLevel, Slots, SpellFact, SpellFacts, SpellGoal, SuitAnswer, Wearer, ARCANE_LORE,
};

const STRENGTH: u32 = 261;
const ENDURANCE: u32 = 263;
const COORDINATION: u32 = 265;
/// Spell ids for each family at minor, major, epic and legendary (powers 5, 15, 25, 35).
const A: [u32; 4] = [2583, 2576, 3965, 6107];
const B: [u32; 4] = [2584, 2577, 3966, 6108];
const C: [u32; 4] = [2585, 2578, 3967, 6109];
const POWERS: [u32; 4] = [5, 15, 25, 35];
const SUMMONER: u32 = 50;
const HEARTY: u32 = 51;
const COORD_SET: u32 = 52;

fn facts() -> SpellFacts {
    let mut facts = SpellFacts::default();
    for (ids, category) in [(A, STRENGTH), (B, ENDURANCE), (C, COORDINATION)] {
        for (id, power) in ids.into_iter().zip(POWERS) {
            facts.spells.insert(
                id,
                SpellFact {
                    category,
                    power,
                    on_wearer: true,
                },
            );
        }
    }
    facts.sets.insert(SUMMONER, vec![(2, vec![]), (5, vec![])]);
    facts.sets.insert(HEARTY, vec![(2, vec![])]);
    // The coordination set grants Legendary Coordination from three pieces.
    facts
        .sets
        .insert(COORD_SET, vec![(2, vec![C[0]]), (3, vec![C[3]])]);
    facts
}

fn legendary(category: u32) -> SpellGoal {
    SpellGoal {
        category,
        power: 35,
    }
}

fn me() -> Wearer {
    let mut w = Wearer {
        holder: "me".into(),
        level: 275,
        sigils: Slots::SIGILS,
        ..Wearer::default()
    };
    w.skills.insert(
        ARCANE_LORE,
        SkillLevel {
            base: 400,
            current: 450,
            training: 3,
        },
    );
    w
}

/// Armour with `valid` locations and `coverage`, loot-generated, held by the wearer.
fn armor(name: &str, valid: u32, coverage: u32, al: u32, spells: &[u32]) -> Gear {
    Gear {
        name: name.into(),
        holder: "me".into(),
        item_type: 2,
        valid_locations: valid,
        coverage,
        armor_level: al,
        spells: spells.to_vec(),
        loot: true,
        appraised: true,
        ..Gear::default()
    }
}

fn clothing(name: &str, valid: u32, coverage: u32, spells: &[u32]) -> Gear {
    Gear {
        item_type: 4,
        ..armor(name, valid, coverage, 0, spells)
    }
}

fn jewel(name: &str, valid: u32, spells: &[u32]) -> Gear {
    Gear {
        item_type: 8,
        coverage: 0,
        ..armor(name, valid, 0, 0, spells)
    }
}

fn ask(spells: &[SpellGoal]) -> Brief {
    Brief {
        spells: spells.to_vec(),
        ..Brief::default()
    }
}

fn build(gear: &[Gear], brief: &Brief) -> SuitAnswer {
    build_suits(gear, &me(), &facts(), brief, &AtomicBool::new(false))
}

/// The best suit's pieces as (gear name, slots, cuts), in slot order.
fn worn(gear: &[Gear], answer: &SuitAnswer) -> Vec<(String, Slots, Vec<Cut>)> {
    assert!(answer.proven, "search did not finish");
    let suit = answer.suits.first().expect("a suit");
    suit.pieces
        .iter()
        .map(|p| (gear[p.gear].name.clone(), p.slots, p.cuts.clone()))
        .collect()
}

fn names(gear: &[Gear], answer: &SuitAnswer) -> Vec<String> {
    worn(gear, answer)
        .into_iter()
        .map(|(name, _, _)| name)
        .collect()
}

const RING: u32 = 0xC_0000;
const WRIST: u32 = 0x3_0000;
const NECK: u32 = 0x8000;

#[test]
fn t1_one_ring_goes_on_the_left_finger() {
    let gear = [jewel("ring", RING, &[A[3]])];
    let answer = build(&gear, &ask(&[legendary(STRENGTH)]));
    assert_eq!(
        worn(&gear, &answer),
        vec![("ring".into(), Slots::FINGER_LEFT, vec![])]
    );
}

#[test]
fn t2_a_stronger_spell_of_the_family_covers_a_lower_tier() {
    let gear = [jewel("minor", RING, &[A[0]]), jewel("epic", RING, &[A[2]])];
    let answer = build(
        &gear,
        &ask(&[SpellGoal {
            category: STRENGTH,
            power: 15,
        }]),
    );
    assert_eq!(names(&gear, &answer), vec!["epic".to_string()]);
}

#[test]
fn t3_a_lower_tier_alone_is_no_suit() {
    let gear = [jewel("epic", RING, &[A[2]])];
    let answer = build(&gear, &ask(&[legendary(STRENGTH)]));
    assert!(answer.suits.is_empty());
    assert!(answer.proven);
    assert_eq!(
        answer.blocking,
        vec![Requirement::Spell(legendary(STRENGTH))]
    );
}

fn legs_and_girth() -> Vec<Gear> {
    vec![
        armor("leggings", 0x6400, 0xB00, 600, &[A[3]]),
        armor("girth", 0x400, 0x800, 500, &[B[3]]),
        armor("tassets", 0x2000, 0x100, 400, &[]),
    ]
}

#[test]
fn t4_leggings_cut_to_lower_legs_make_room_for_the_girth() {
    let gear = legs_and_girth();
    let answer = build(&gear, &ask(&[legendary(STRENGTH), legendary(ENDURANCE)]));
    assert_eq!(
        worn(&gear, &answer),
        vec![
            ("tassets".into(), Slots::UPPER_LEGS, vec![]),
            ("leggings".into(), Slots::LOWER_LEGS, vec![Cut::Lower]),
            ("girth".into(), Slots::ABDOMEN, vec![]),
        ]
    );
    let suit = &answer.suits[0];
    assert_eq!((suit.armor, suit.steps, suit.gives), (1500, 1, 0));
}

#[test]
fn t5_without_tailoring_the_leggings_and_girth_block_each_other() {
    let gear = legs_and_girth();
    let mut brief = ask(&[legendary(STRENGTH), legendary(ENDURANCE)]);
    brief.choices.tailoring = false;
    let answer = build(&gear, &brief);
    assert!(answer.suits.is_empty());
    assert_eq!(
        answer.blocking,
        vec![
            Requirement::Spell(legendary(STRENGTH)),
            Requirement::Spell(legendary(ENDURANCE)),
        ]
    );
}

#[test]
fn t6_a_coat_never_becomes_sleeves() {
    let gear = [
        armor("coat", 0x1A00, 0x3400, 500, &[A[3]]),
        armor("breastplate", 0x200, 0x400, 400, &[B[3]]),
    ];
    let answer = build(&gear, &ask(&[legendary(STRENGTH), legendary(ENDURANCE)]));
    assert!(answer.suits.is_empty());
    assert_eq!(answer.blocking.len(), 2);
    let alone = build(&gear, &ask(&[legendary(STRENGTH)]));
    for suit in &alone.suits {
        for piece in &suit.pieces {
            if gear[piece.gear].name == "coat" {
                assert!(piece.slots.meets(Slots::CHEST), "{:?}", piece.slots);
            }
        }
    }
}

#[test]
fn t7_loot_pauldrons_move_to_the_lower_arms() {
    let mut quest = armor("quest pauldrons", 0x800, 0x1000, 300, &[B[3]]);
    quest.loot = false;
    let gear = [armor("loot pauldrons", 0x800, 0x1000, 300, &[A[3]]), quest];
    let answer = build(&gear, &ask(&[legendary(STRENGTH), legendary(ENDURANCE)]));
    assert_eq!(
        worn(&gear, &answer),
        vec![
            ("quest pauldrons".into(), Slots::UPPER_ARMS, vec![]),
            ("loot pauldrons".into(), Slots::LOWER_ARMS, vec![Cut::Lower]),
        ]
    );
}

#[test]
fn t8_a_kimono_and_full_pants_never_share_a_suit() {
    let gear = [
        clothing("kimono", 0x1E, 0x78, &[A[3]]),
        clothing("pants", 0xC4, 0x16, &[B[3]]),
        jewel("necklace", NECK, &[B[3]]),
    ];
    let answer = build(&gear, &ask(&[legendary(STRENGTH), legendary(ENDURANCE)]));
    for suit in &answer.suits {
        let n: Vec<&str> = suit
            .pieces
            .iter()
            .map(|p| gear[p.gear].name.as_str())
            .collect();
        assert!(!(n.contains(&"kimono") && n.contains(&"pants")), "{n:?}");
    }
    let best = names(&gear, &answer);
    assert!(best.contains(&"kimono".to_string()) && best.contains(&"necklace".to_string()));
}

#[test]
fn t9_two_rings_and_a_bracelet() {
    let gear = [
        jewel("ring A", RING, &[A[3]]),
        jewel("ring B", RING, &[B[3]]),
        jewel("ring C", RING, &[C[3]]),
        jewel("bracelet C", WRIST, &[C[3]]),
    ];
    let answer = build(
        &gear,
        &ask(&[
            legendary(STRENGTH),
            legendary(ENDURANCE),
            legendary(COORDINATION),
        ]),
    );
    for suit in &answer.suits {
        let n: Vec<&str> = suit
            .pieces
            .iter()
            .map(|p| gear[p.gear].name.as_str())
            .collect();
        assert!(n.contains(&"ring A") && n.contains(&"ring B") && n.contains(&"bracelet C"));
    }
    assert!(!answer.suits.is_empty());
}

#[test]
fn t10_one_gear_is_worn_once() {
    let mut leggings = armor("leggings", 0x6400, 0xB00, 600, &[]);
    leggings.ratings = vec![(Rating::Damage, 3)];
    let gear = [leggings];
    let mut brief = ask(&[]);
    brief.ratings = vec![RatingGoal {
        rating: Rating::Damage,
        min: 6,
    }];
    let answer = build(&gear, &brief);
    assert!(answer.suits.is_empty());
    brief.ratings[0].min = 3;
    let answer = build(&gear, &brief);
    assert_eq!(
        worn(&gear, &answer),
        vec![("leggings".into(), Slots(0xB00), vec![])]
    );
}

#[test]
fn t11_wield_level_excludes_and_low_arcane_lore_silences_spells() {
    let mut high = jewel("level 180", NECK, &[A[3]]);
    high.wield = vec![(7, 0, 180)];
    let mut lore = armor("lore", 0x200, 0x400, 500, &[A[3]]);
    lore.activation = Activation {
        arcane_lore: 999,
        ..Activation::default()
    };
    let gear = [high, lore];
    let mut wearer = me();
    wearer.level = 150;
    let answer = build_suits(
        &gear,
        &wearer,
        &facts(),
        &ask(&[legendary(STRENGTH)]),
        &AtomicBool::new(false),
    );
    assert!(answer.suits.is_empty());
    assert!(answer.excluded.contains(&(0, Excluded::Wield(7, 0, 180))));
    let armour_only = build_suits(&gear, &wearer, &facts(), &ask(&[]), &AtomicBool::new(false));
    let piece = &armour_only.suits[0].pieces[0];
    assert_eq!(gear[piece.gear].name, "lore");
    assert!(piece.inactive);
}

#[test]
fn t12_attuned_gear_on_a_mule_is_left_out() {
    let mut on_mule = jewel("mule ring", RING, &[A[3]]);
    on_mule.holder = "mule".into();
    on_mule.attuned = true;
    let mut mine = on_mule.clone();
    mine.name = "my ring".into();
    mine.holder = "me".into();
    let gear = [on_mule, mine];
    let answer = build(&gear, &ask(&[legendary(STRENGTH)]));
    assert_eq!(names(&gear, &answer), vec!["my ring".to_string()]);
    assert!(answer.excluded.contains(&(0, Excluded::AttunedElsewhere)));
}

#[test]
fn t13_extremity_clothing_waits_for_its_choice() {
    let gear = [clothing("cloth gloves", 0x20, 0x8000, &[A[3]])];
    let mut brief = ask(&[legendary(STRENGTH)]);
    assert!(build(&gear, &brief).suits.is_empty());
    brief.choices.extremity_clothing = true;
    assert_eq!(names(&gear, &build(&gear, &brief)), vec!["cloth gloves"]);
}

#[test]
fn t14_only_full_coverage_underclothes_count() {
    let gear = [
        clothing("tunic", 0xE, 0x28, &[A[3]]),
        clothing("shirt", 0x1E, 0x68, &[A[3]]),
        clothing("breeches", 0x44, 0x13, &[B[3]]),
        clothing("pants", 0xC4, 0x16, &[B[3]]),
    ];
    let answer = build(&gear, &ask(&[legendary(STRENGTH), legendary(ENDURANCE)]));
    let mut best = names(&gear, &answer);
    best.sort();
    assert_eq!(best, vec!["pants".to_string(), "shirt".to_string()]);
    assert!(answer.excluded.contains(&(0, Excluded::PartialCoverage)));
    assert!(answer.excluded.contains(&(2, Excluded::PartialCoverage)));
}

fn rated(name: &str, valid: u32, coverage: u32, damage: i32) -> Gear {
    let mut g = clothing(name, valid, coverage, &[]);
    g.ratings = vec![(Rating::Damage, damage)];
    g
}

#[test]
fn t15_rating_minimums_are_hard() {
    let mut cloak = rated("cloak", 0x800_0000, 0x20000, 2);
    cloak.item_type = 4;
    let gear = [
        rated("shirt 3", 0x1E, 0x68, 3),
        rated("shirt 1", 0x1E, 0x68, 1),
        rated("pants 2", 0xC4, 0x16, 2),
        cloak,
        armor("breastplate", 0x200, 0x400, 500, &[]),
    ];
    let mut brief = ask(&[]);
    brief.ratings = vec![RatingGoal {
        rating: Rating::Damage,
        min: 6,
    }];
    let answer = build(&gear, &brief);
    let suit = &answer.suits[0];
    let damage = suit
        .ratings
        .iter()
        .find(|(r, _)| *r == Rating::Damage)
        .unwrap()
        .1;
    assert!(damage >= 6, "{damage}");
    assert_eq!(suit.armor, 500);
    brief.ratings[0].min = 9;
    let answer = build(&gear, &brief);
    assert!(answer.suits.is_empty());
    assert_eq!(
        answer.blocking,
        vec![Requirement::Rating(RatingGoal {
            rating: Rating::Damage,
            min: 9
        })]
    );
}

fn in_set(mut g: Gear, set: u32) -> Gear {
    g.set = set;
    g.set_weight = 1;
    g
}

#[test]
fn t16_set_counts_are_requirements() {
    let gear = [
        in_set(armor("s helm", 0x1, 0x4000, 100, &[]), SUMMONER),
        in_set(armor("s chest", 0x200, 0x400, 100, &[]), SUMMONER),
        in_set(armor("s girth", 0x400, 0x800, 100, &[]), SUMMONER),
        in_set(armor("s gloves", 0x20, 0x8000, 100, &[]), SUMMONER),
        in_set(armor("h boots", 0x100, 0x10000, 100, &[]), HEARTY),
        in_set(armor("h greaves", 0x4000, 0x200, 100, &[]), HEARTY),
        in_set(armor("h tassets", 0x2000, 0x100, 100, &[]), HEARTY),
    ];
    let mut brief = ask(&[]);
    brief.sets = vec![
        SetGoal {
            set: SUMMONER,
            count: 4,
        },
        SetGoal {
            set: HEARTY,
            count: 3,
        },
    ];
    assert_eq!(build(&gear, &brief).suits[0].pieces.len(), 7);
    brief.sets[0].count = 5;
    let answer = build(&gear, &brief);
    assert!(answer.suits.is_empty());
    assert_eq!(
        answer.blocking,
        vec![Requirement::Set(SetGoal {
            set: SUMMONER,
            count: 5
        })]
    );
}

#[test]
fn t17_a_set_bonus_covers_a_family() {
    let three = [
        in_set(armor("c helm", 0x1, 0x4000, 100, &[]), COORD_SET),
        in_set(armor("c chest", 0x200, 0x400, 100, &[]), COORD_SET),
        in_set(armor("c gloves", 0x20, 0x8000, 100, &[]), COORD_SET),
    ];
    let brief = ask(&[legendary(COORDINATION)]);
    let answer = build(&three, &brief);
    assert_eq!(answer.suits[0].pieces.len(), 3);
    assert_eq!(answer.suits[0].sets, vec![(COORD_SET, 3, vec![C[3]])]);
    let answer = build(&three[..2], &brief);
    assert!(answer.suits.is_empty());
    assert_eq!(
        answer.blocking,
        vec![Requirement::Spell(legendary(COORDINATION))]
    );
}

#[test]
fn t18_a_suit_may_use_few_slots() {
    let gear = [
        jewel("ring", RING, &[A[3]]),
        jewel("plain necklace", NECK, &[]),
    ];
    let answer = build(&gear, &ask(&[legendary(STRENGTH)]));
    assert_eq!(names(&gear, &answer), vec!["ring".to_string()]);
}

#[test]
fn t19_only_the_impossible_requirement_is_named() {
    let gear = [jewel("ring B", RING, &[B[3]])];
    let answer = build(&gear, &ask(&[legendary(STRENGTH), legendary(ENDURANCE)]));
    assert!(answer.suits.is_empty());
    assert_eq!(
        answer.blocking,
        vec![Requirement::Spell(legendary(STRENGTH))]
    );
}

#[test]
fn alternatives_differ_by_a_gear_and_come_best_first() {
    let gear = [
        armor("breastplate 500", 0x200, 0x400, 500, &[A[3]]),
        armor("breastplate 400", 0x200, 0x400, 400, &[A[3]]),
        jewel("ring", RING, &[A[3]]),
    ];
    let answer = build(&gear, &ask(&[legendary(STRENGTH)]));
    let armours: Vec<u32> = answer.suits.iter().map(|s| s.armor).collect();
    assert_eq!(armours[0], 500);
    assert!(armours.windows(2).all(|w| w[0] >= w[1]), "{armours:?}");
}

#[test]
fn identical_gear_is_pruned_to_what_fits() {
    let mut gear: Vec<Gear> = (0..300)
        .map(|i| jewel(&format!("ring {i}"), RING, &[A[0]]))
        .collect();
    gear.push(jewel("strong", RING, &[A[3]]));
    let answer = build(&gear, &ask(&[legendary(STRENGTH)]));
    assert_eq!(names(&gear, &answer), vec!["strong".to_string()]);
    assert!(answer.nodes < 2_000, "{} nodes", answer.nodes);
}

#[test]
fn gear_from_another_character_counts_as_a_give() {
    let mut theirs = armor("their breastplate", 0x200, 0x400, 500, &[]);
    theirs.holder = "alt".into();
    let mine = armor("my breastplate", 0x200, 0x400, 500, &[]);
    let gear = [theirs, mine];
    let answer = build(&gear, &ask(&[]));
    assert_eq!(names(&gear, &answer), vec!["my breastplate".to_string()]);
    assert_eq!(answer.suits[0].gives, 0);
}
