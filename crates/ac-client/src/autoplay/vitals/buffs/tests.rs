use super::*;

#[test]
fn an_urgent_buff_waits_for_the_fight_only_when_it_costs_the_weapon() {
    // The urgent pass runs as a reflex, ahead of loot and ahead of
    // the fight, and ignored `out_of_combat_only` outright: a buff
    // with a minute still on it was enough to put the sword away
    // mid-swing. Under god mode that cost throughput; for a mortal
    // character it is a fight fought bare-handed.
    let (sword, wand) = (false, true);
    let mut cfg = Buffs {
        never_below: 60.0,
        top_up_within: 300.0,
        out_of_combat_only: true,
        ..Buffs::default()
    };
    assert_eq!(
        buff_within(&cfg, true, true, sword),
        0.0,
        "only what has lapsed"
    );
    // A buff that is not up at all reads as nought seconds left, so
    // it still goes back up in the middle of a fight. That is what
    // "never below" is for.
    assert!(0.0 <= buff_within(&cfg, true, true, sword));
    // With a wand already in hand the recast costs a cast and
    // nothing else, so `never_below` holds. Answering nought here
    // meant a mortal caster's protections were put back only after
    // they had lapsed -- the very window the setting names.
    assert_eq!(
        buff_within(&cfg, true, true, wand),
        60.0,
        "a free recast was still made to wait for the fight"
    );
    // Out of the fight the urgent pass is unchanged, and so is the
    // quiet one either way.
    assert_eq!(buff_within(&cfg, true, false, sword), 60.0);
    assert_eq!(buff_within(&cfg, false, true, sword), 300.0);
    // And a player who has not asked for the restraint keeps the
    // old behaviour: buffs go back up mid-fight.
    cfg.out_of_combat_only = false;
    assert_eq!(buff_within(&cfg, true, true, sword), 60.0);
}

/// One step-table tick: the urgent reflex first, the top-up goal only
/// when the reflex did not act, nothing else claiming the tick.
fn tick(c: &mut Client, now: Instant) -> bool {
    c.autoplay_buff(now, true) || c.autoplay_buff(now, false)
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_top_up_held_off_for_mana_does_not_keep_an_urgent_buff_down() {
    // Mana between the two reserves: the top-up (all of `keep_mana`)
    // holds off, the urgent recast (half of it) may go. With one clock
    // for both passes, the top-up looking every tick kept the urgent
    // pass from ever looking, and the buff stayed down.
    let now = Instant::now();
    let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(now);
    c.world.stats.vitals[2].base = 1000;
    c.autoplay.config.buffs.keep_mana = 0.6;
    assert!(!c.autoplay_buff(now, false), "the top-up spent the reserve");
    let sent = c.session.actions_sent();
    let step = Duration::from_millis(50);
    let mut then = now;
    while !tick(&mut c, then) {
        then += step;
        assert!(
            then.duration_since(now) <= BUFF_CHECK_EVERY + step,
            "the urgent buff was still down after {:?}",
            then.duration_since(now)
        );
    }
    assert!(c.session.actions_sent() > sent, "the cast did not go out");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_top_up_pass_looks_again_only_once_a_second() {
    // Working out what is due walks the whole spellbook, and the
    // top-up goal is reached on most ticks of a fighter's day.
    let now = Instant::now();
    let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(now);
    // No mana: the buff cannot be cast, so nothing is due.
    c.world.stats.vitals[2].current = 0;
    assert!(!c.autoplay_buff(now, false), "a cast with no mana");
    // The mana comes back: the pass sees it at its next look.
    c.world.stats.vitals[2].current = 500;
    let sent = c.session.actions_sent();
    for ms in [50, 500, 950] {
        let then = now + Duration::from_millis(ms);
        assert!(!c.autoplay_buff(then, false), "looked again after {ms} ms");
    }
    assert_eq!(c.session.actions_sent(), sent, "something went out");
    assert!(
        c.autoplay_buff(now + BUFF_CHECK_EVERY, false),
        "no look a second after the last"
    );
    assert!(c.session.actions_sent() > sent, "the cast did not go out");
}

#[test]
fn each_buff_pass_looks_once_a_second_on_its_own_clock() {
    // No game data: nothing is ever due, and each look is seen only on
    // its pass's clock.
    let mut c = crate::testkit::offline_client();
    let now = Instant::now();
    let later = now + Duration::from_millis(500);
    assert!(!c.autoplay_buff(now, false));
    assert_eq!(c.autoplay.top_ups_checked, Some(now), "no top-up look");
    assert!(!c.autoplay_buff(later, false));
    assert_eq!(
        c.autoplay.top_ups_checked,
        Some(now),
        "the top-up looked again within a second"
    );
    // The top-up's look half a second ago does not hold the urgent
    // pass back, and the urgent pass's own clock holds it.
    assert!(!c.autoplay_buff(later, true));
    assert_eq!(
        c.autoplay.urgent_buffs_checked,
        Some(later),
        "no urgent look"
    );
    assert!(!c.autoplay_buff(now + BUFF_CHECK_EVERY, true));
    assert_eq!(
        c.autoplay.urgent_buffs_checked,
        Some(later),
        "the urgent pass looked again within a second"
    );
    // A second on, the top-up looks again.
    assert!(!c.autoplay_buff(now + BUFF_CHECK_EVERY, false));
    assert_eq!(c.autoplay.top_ups_checked, Some(now + BUFF_CHECK_EVERY));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn counting_the_pack_once_answers_as_counting_it_for_every_spell() {
    use crate::magic::CastCheck;
    // Stocked for two buffs only, so most of the book is short of
    // something; every spell in the table in the book, and every
    // school's skill trained, a few beyond the caster's reach.
    let now = Instant::now();
    let (mut c, _) =
        crate::testkit::a_caster_knowing(now, &["Blade Protection Self I", "Strength Self I"]);
    let table = c.assets.spell_table().expect("the spell table");
    c.world.stats.spells = table.spells.iter().map(|(id, _)| *id).collect();
    for (skill, level) in [(32, 120), (34, 200), (43, 60)] {
        c.world.stats.skills.push(ac_world::stats::Skill {
            id: skill,
            advancement: ac_world::stats::sac::TRAINED,
            init_level: level,
            ..Default::default()
        });
    }
    let me = c.world.player_guid;
    let wand = c.wielded_caster().expect("a wand in hand");
    // As built; short of mana; with the Foci of Enchantment carried,
    // which turns the Creature formulas to scarabs; and with no wand.
    for state in ["as built", "no mana", "a focus", "no wand"] {
        match state {
            "no mana" => c.world.stats.vitals[2].current = 10,
            "a focus" => {
                c.world.stats.vitals[2].current = 500;
                c.world.objects.insert(
                    0x8000_0300,
                    ac_world::WorldObject {
                        guid: 0x8000_0300,
                        name: "Foci of Enchantment".into(),
                        weenie_class_id: 15268,
                        container: me,
                        ..Default::default()
                    },
                );
            }
            "no wand" => {
                let w = c.world.objects.get_mut(&wand).expect("the wand");
                w.wielder = None;
                w.container = me;
            }
            _ => {}
        }
        let carried = c.components();
        let mut answers = std::collections::BTreeMap::new();
        for &id in &c.world.stats.spells {
            let once = c.can_cast_from(id, Some(&carried));
            assert_eq!(once, c.can_cast(id), "{state}: spell {id}");
            // The answer's name, `MissingComponents` from `MissingComponents([..])`.
            let answer = format!("{once:?}");
            let kind = answer
                .split(['(', ' '])
                .next()
                .unwrap_or_default()
                .to_string();
            *answers.entry(kind).or_insert(0) += 1;
        }
        // The old wanted list, counting the pack for every spell.
        let per_spell =
            c.wanted_buffs_if(|id| matches!(c.can_cast(id), CastCheck::Ok | CastCheck::NoCaster));
        assert_eq!(c.wanted_buffs(), per_spell, "{state}");
        assert!(
            answers.len() > 1,
            "{state}: one answer for the whole book: {answers:?}"
        );
    }
}

#[test]
fn a_fighter_with_no_buff_due_is_not_held_back_between_swings() {
    // The pass booked the gap after the swing before it had looked for a buff at all, so a
    // character with nothing to cast had a swing held back on every look.
    let now = Instant::now();
    let mut c = Client::offline(crate::testkit::no_data());
    c.autoplay.config.buffs.auto = true;
    c.attack_pending = true;
    c.last_attack = now;
    assert!(c.mid_attack(), "the test needs a swing in the air");
    assert!(!c.autoplay_buff(now, true));
    assert!(
        !c.wants_the_hands,
        "a swing was held back for a buff that was never due"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_buff_weaker_than_one_up_is_layered_under_it_as_it_nears_its_end() {
    // A Buffbot's buffs all ran out within minutes, and Blargerton's own went up only after each
    // had lapsed (Coordination, Fealty, Summoning Mastery Self VI). Cast under the stronger one, a
    // weaker goes on the next layer and holds on after it (EnchantmentManager.cs:154-175).
    let now = Instant::now();
    let (mut c, spell) = crate::testkit::a_caster_with_a_buff_due(now);
    let sp = c.assets.spell_table().unwrap().get(spell).unwrap().clone();
    let up = |power: u32, duration: f64| ac_world::stats::Enchantment {
        spell_id: 1,
        category: sp.category as u16,
        power,
        start_time: 0.0,
        duration,
        received: Some(1000.0),
        ..Default::default()
    };
    c.world.stats.enchantments = vec![up(sp.power + 100, 3600.0)];
    assert_eq!(
        c.due_buff(300.0, now),
        None,
        "cast under a stronger one far from its end"
    );
    c.world.stats.enchantments = vec![up(sp.power + 100, 100.0)];
    assert_eq!(
        c.due_buff(300.0, now).map(|d| d.0),
        Some(spell),
        "not layered under a stronger one nearing its end"
    );
    c.world.stats.enchantments = vec![up(sp.power, 100.0)];
    assert_eq!(
        c.due_buff(300.0, now).map(|d| d.0),
        Some(spell),
        "its own level running out is topped up"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_item_buff_from_before_login_is_cast_again_and_a_weaker_one_not_under_a_stronger() {
    // Item enchantments come only in an appraisal of each piece, with no time left on them:
    // Blargerton logged in under last night's Frost Bane VI and never put it back up.
    let now = Instant::now();
    let (mut c, ids) = crate::testkit::a_caster_knowing(now, &["Frost Bane VI", "Frost Bane I"]);
    let me = c.world.player_guid.unwrap();
    const HELM: u32 = 0x8000_0600;
    crate::testkit::thing_in_the_pack(&mut c, HELM, "Pathwarden Helm", 1);
    let helm = c.world.objects.get_mut(&HELM).unwrap();
    helm.item_type = ac_world::item_type::ARMOR;
    // Worn: on the body, in no pack.
    helm.container = None;
    helm.wielder = Some(me);
    let (vi, i) = (ids[0], ids[1]);
    let wants = c.wanted_buffs();
    assert!(
        wants.iter().any(|w| w.spell == vi),
        "the bane is wanted: {wants:?}"
    );

    // Logged in: the pieces are asked about, and nothing is due until they answer.
    assert!(
        !c.autoplay_buff(now, false),
        "cast before the armour answered"
    );
    assert_eq!(c.autoplay.armour_looked, Some(now));
    // Frost Bane VI listed on the helm, for how long unknown: cast again.
    let mut a = ac_net::messages::Appraisal {
        guid: HELM,
        success: true,
        ..Default::default()
    };
    a.spells = vec![vi | ENCHANTMENT_BIT];
    c.appraisals.insert(HELM, a);
    let later = now + ARMOUR_ANSWERS;
    assert_eq!(
        c.due_buff(300.0, later).map(|d| d.0),
        Some(vi),
        "VI not put back"
    );
    // Short of what VI burns, I is all there is: under VI it would be surpassed for nothing.
    assert_eq!(
        c.due_buff_among(
            &[crate::buffs::Want {
                spell: i,
                category: c.spell(i).unwrap().category,
                power: c.spell(i).unwrap().power,
                target: crate::buffs::Target::Item(me),
            }],
            300.0,
            later
        ),
        None,
        "Frost Bane I cast under Frost Bane VI"
    );

    // Cast, and turned away busy as Blargerton's were just after login: still due.
    c.autoplay.cast_sent = None;
    assert!(c.autoplay_buff(later, false), "the bane is cast");
    assert_eq!(
        c.due_buff(300.0, later),
        None,
        "not cast twice while in the air"
    );
    c.hear_buff_answer(0x1D);
    assert_eq!(
        c.due_buff(300.0, later).map(|d| d.0),
        Some(vi),
        "refused, so due again"
    );
    // Cast again and fizzled: the fizzle comes ahead of a plain UseDone, and it is due again.
    let again = later + BUFF_EVERY;
    c.autoplay.cast_sent = None;
    assert!(c.autoplay_buff(again, false), "cast again");
    c.hear_buff_error(SPELL_FIZZLED);
    c.hear_buff_answer(0);
    assert_eq!(
        c.due_buff(300.0, again).map(|d| d.0),
        Some(vi),
        "fizzled, so due again"
    );
    // Landed: up for its duration.
    let third = again + BUFF_EVERY;
    c.autoplay.cast_sent = None;
    assert!(c.autoplay_buff(third, false), "cast a third time");
    c.hear_buff_answer(0);
    assert_eq!(c.due_buff(300.0, third), None, "landed, so up");
    // Unanswered past ITEM_BUFF_ANSWER: never landed, due.
    let mut lost = c.autoplay.item_buffs.clone();
    lost.clear();
    c.autoplay.item_buffs = lost;
    c.autoplay.item_buff_sent = Some((me, c.spell(vi).unwrap().category, third, 2700.0, false));
    assert_eq!(c.due_buff(300.0, third), None, "awaited");
    assert_eq!(
        c.due_buff(300.0, third + ITEM_BUFF_ANSWER).map(|d| d.0),
        Some(vi),
        "no answer, so due"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_second_item_buff_waits_for_the_first_to_be_answered() {
    // Blargerton sent Lightning Bane while Acid Bane was still going up; the busy answer to it was
    // taken for Acid Bane's, which landed unrecorded and was cast again and again.
    let now = Instant::now();
    let (mut c, ids) =
        crate::testkit::a_caster_knowing(now, &["Acid Bane III", "Lightning Bane III"]);
    let me = c.world.player_guid.unwrap();
    const HELM: u32 = 0x8000_0600;
    crate::testkit::thing_in_the_pack(&mut c, HELM, "Pathwarden Helm", 1);
    let helm = c.world.objects.get_mut(&HELM).unwrap();
    helm.item_type = ac_world::item_type::ARMOR;
    helm.container = None;
    helm.wielder = Some(me);
    let start = now + ARMOUR_ANSWERS;
    c.autoplay.armour_looked = Some(now);
    c.autoplay.cast_sent = None;
    assert!(c.autoplay_buff(start, false), "the first bane is cast");
    let first = c.autoplay.item_buff_sent.map(|s| s.1);
    assert!(first.is_some(), "an item buff in the air");
    // Every clock but the server's answer has run out: nothing more goes up.
    let mid = start + BUFF_EVERY + BUFF_CHECK_EVERY;
    assert!(
        !c.autoplay_buff(mid, false),
        "a second cast sent over the first"
    );
    assert_eq!(c.autoplay.item_buff_sent.map(|s| s.1), first);
    // It lands: up, and the other is cast next.
    c.hear_buff_answer(0);
    c.autoplay.cast_answered();
    let landed = c
        .autoplay
        .item_buffs
        .iter()
        .map(|b| b.1)
        .collect::<Vec<_>>();
    assert_eq!(
        landed,
        vec![first.unwrap()],
        "the first bane is not kept up"
    );
    let next = mid + BUFF_EVERY + BUFF_CHECK_EVERY;
    assert!(c.autoplay_buff(next, false), "the second bane is cast");
    let second = c.autoplay.item_buff_sent.map(|s| s.1);
    assert!(
        second.is_some() && second != first,
        "{second:?} after {first:?}"
    );
    let _ = ids;
}

#[test]
fn buffs_coming_due_together_are_started_soon_enough_to_all_go_back_up() {
    // Twenty buffs cast together come due together: at 4 s a cast, a two-minute window cannot
    // put them all back before the first lapses, and the last ones ran out.
    let twenty = [150.0; 20];
    assert_eq!(widened(120.0, &twenty), 200.0, "all twenty in, at 4 s each");
    assert!(150.0 <= widened(120.0, &twenty));
    // One alone at 150 s is not due yet; one inside the window widens it by its own cast.
    assert!(widened(120.0, &[150.0]) < 150.0);
    assert_eq!(widened(120.0, &[10.0, 2_000.0]), 124.0);
    // Off (a fight with no wand in hand waits for a lapse): left off.
    assert_eq!(widened(0.0, &twenty), 0.0);
}

/// A caster wearing a helm, knowing `banes`, the helm's answer in and nothing on it: every bane
/// lapsed, and the max mana with `base` 1000.
fn a_caster_with_banes_lapsed(now: Instant, banes: &[&str]) -> (Client, u32) {
    let (mut c, _) = crate::testkit::a_caster_knowing(now, banes);
    let me = c.world.player_guid.unwrap();
    const HELM: u32 = 0x8000_0600;
    crate::testkit::thing_in_the_pack(&mut c, HELM, "Pathwarden Helm", 1);
    let helm = c.world.objects.get_mut(&HELM).unwrap();
    helm.item_type = ac_world::item_type::ARMOR;
    helm.container = None;
    helm.wielder = Some(me);
    c.autoplay.armour_looked = Some(now - ARMOUR_ANSWERS);
    c.world.stats.vitals[2].base = 1000;
    c.autoplay.cast_sent = None;
    (c, me)
}

const FOUR_BANES: [&str; 4] = [
    "Acid Bane III",
    "Lightning Bane III",
    "Frost Bane III",
    "Blade Bane III",
];

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_fight_at_low_mana_puts_no_bane_back_and_leaves_the_heal_its_mana() {
    // Under attack at a third of its mana, a caster put four lapsed banes back one after another
    // on half the reserve, had none left to heal with, and died.
    let now = Instant::now();
    let (mut c, _) = a_caster_with_banes_lapsed(now, &FOUR_BANES);
    let max = c.vital_max_of(2);
    c.world.stats.vitals[2].current = max * 3 / 10;
    c.autoplay.last_hit_us = Some(Instant::now());
    assert!(c.in_a_fight(), "the test needs a fight");
    assert!(
        !c.has_urgent_buff_due(now),
        "a weapon waits on a bane held back"
    );
    let sent = c.session.actions_sent();
    assert!(!c.autoplay_buff(now, true), "a bane went up in the fight");
    assert_eq!(c.session.actions_sent(), sent, "something went out");
    // With the whole reserve to spare it goes up, fight or no fight.
    c.world.stats.vitals[2].current = max * 6 / 10;
    let later = now + BUFF_CHECK_EVERY;
    assert!(c.autoplay_buff(later, true), "no bane with mana to spare");
    assert!(c.session.actions_sent() > sent, "the cast did not go out");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn in_a_fight_the_urgent_window_pulls_the_queue_in_too() {
    // A buff never runs out, in a fight neither: those coming due together start in time. The
    // heal's mana is kept by the slider hold (a_fight_at_low_mana_puts_no_bane_back...).
    let now = Instant::now();
    let (mut c, me) = a_caster_with_banes_lapsed(now, &FOUR_BANES);
    c.autoplay.config.buffs.never_below = 5.0;
    let table = c.assets.spell_table().unwrap();
    let categories: Vec<u32> = c
        .world
        .stats
        .spells
        .iter()
        .map(|id| table.get(*id).unwrap().category)
        .collect();
    drop(table);
    // Four with 20 s left each: past 5 s, but inside 5 s and four casts of 4 s.
    let worn = c.worn_pieces();
    c.autoplay.item_buffs = (categories.iter())
        .map(|&k| (me, k, now, 20.0, worn.clone()))
        .collect();
    assert!(
        c.has_urgent_buff_due(now),
        "out of a fight the queue is pulled in"
    );
    c.autoplay.last_hit_us = Some(Instant::now());
    assert!(
        c.has_urgent_buff_due(now),
        "in a fight the queue is left to lapse"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_waits_for_a_buff_that_is_down() {
    // The player's rule: nothing sets off with a buff down that could go up; the urgent pass, a
    // reflex ahead of every row, puts it back while the journey waits.
    let now = Instant::now();
    let (mut c, spell) = crate::testkit::a_caster_with_a_buff_due(now);
    c.autoplay.config.enabled = true;
    let held = c.held_for_buffs(now);
    assert!(
        matches!(held, Some(crate::did::Did::Waiting(_))),
        "{held:?}"
    );
    assert!(tick(&mut c, now), "the urgent pass puts it back meanwhile");
    // A journey the player sets off by hand is theirs.
    c.autoplay.config.enabled = false;
    assert!(c.held_for_buffs(now).is_none());
    // One that never takes holds the journey only so long.
    c.autoplay.config.enabled = true;
    assert!(c.held_for_buffs(now + BUFFED_TO_LEAVE).is_none());
    // In place and running low (inside never_below) is no hold: in place, not refreshed.
    c.autoplay.buffing_to_leave = None;
    let sp = c.assets.spell_table().unwrap().get(spell).unwrap().clone();
    c.world.stats.enchantments = vec![ac_world::stats::Enchantment {
        spell_id: spell as u16,
        category: sp.category as u16,
        power: sp.power,
        start_time: 0.0,
        duration: 100.0,
        received: Some(1000.0),
        ..Default::default()
    }];
    assert!(c
        .due_buff(c.autoplay.config.buffs.never_below, now)
        .is_some());
    assert!(c.held_for_buffs(now).is_none());
}

#[test]
fn nothing_sets_off_before_the_server_clock_tells_what_is_up() {
    // Blargerton's rebuff after login ended in 18 ms: with no server clock yet nothing read as
    // due, and he ran three portals before his banes went up.
    let now = Instant::now();
    let mut c = crate::testkit::offline_client();
    c.autoplay.config.enabled = true;
    c.autoplay.config.buffs.spells = vec!["Strength Self I".into()];
    assert!(!c.has_buff_clock());
    assert!(c.buff_down(now).is_some());
    let held = c.held_for_buffs(now);
    assert!(
        matches!(held, Some(crate::did::Did::Waiting(_))),
        "{held:?}"
    );
    // Nothing wanted: nothing to wait for.
    c.autoplay.config.buffs.spells.clear();
    c.autoplay.config.buffs.auto = false;
    assert!(c.has_buff_clock());
    assert!(c.held_for_buffs(now).is_none());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_journey_sets_off_while_the_server_has_us_in_the_air() {
    // Flown back to a corpse in the Matriarch's dungeon, every buff was "in the air" (0x4eb) and
    // the journey stood a minute waiting for one: only moving lets the server find the floor.
    let now = Instant::now();
    let (mut c, _) = crate::testkit::a_caster_with_a_buff_due(now);
    c.autoplay.config.enabled = true;
    assert!(c.held_for_buffs(now).is_some(), "a buff down holds it");
    c.autoplay.cast_sent = Some(now);
    c.hear_airborne(crate::autoplay::cast::IN_THE_AIR, now);
    c.autoplay.cast_answered();
    assert!(c.held_for_buffs(now).is_none(), "held standing in the air");
    assert!(!tick(&mut c, now), "a buff cast in the air");
    let later = now + std::time::Duration::from_secs(11);
    assert!(
        c.held_for_buffs(later).is_some(),
        "the wait out, it holds again"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn no_journey_sets_off_before_the_worn_pieces_answer_or_with_a_piece_put_on_since_the_banes() {
    // Blargerton set off 10 s after login while his armour's answers were on their way, every
    // bane read as up, and cast all eight in the fight; the Vestment worn since had none at all.
    let now = Instant::now();
    let (mut c, me) = a_caster_with_banes_lapsed(now, &FOUR_BANES);
    c.autoplay.config.enabled = true;
    let worn = c.worn_pieces();
    let categories: Vec<u32> = c
        .wanted_buffs()
        .iter()
        .filter(|w| matches!(w.target, crate::buffs::Target::Item(_)))
        .map(|w| w.category)
        .collect();
    assert_eq!(categories.len(), FOUR_BANES.len());
    c.autoplay.item_buffs = (categories.iter())
        .map(|&k| (me, k, now, 2700.0, worn.clone()))
        .collect();
    assert_eq!(c.buff_down(now), None, "every bane up over what is worn");

    // A look just sent: not yet known, so held.
    c.autoplay.armour_looked = Some(now);
    let held = c.held_for_buffs(now);
    assert!(
        matches!(held, Some(crate::did::Did::Waiting(_))),
        "{held:?}"
    );
    let answered = now + ARMOUR_ANSWERS;
    assert_eq!(c.buff_down(answered), None, "answered");

    // A piece put on since: every bane cast before it is down again.
    const VEST: u32 = 0x8000_0601;
    crate::testkit::thing_in_the_pack(&mut c, VEST, "Ancient Armored Vestment", 1);
    let vest = c.world.objects.get_mut(&VEST).unwrap();
    vest.item_type = ac_world::item_type::ARMOR;
    vest.container = None;
    vest.wielder = Some(me);
    assert!(c.buff_down(answered).is_some(), "the vestment has none");
}
