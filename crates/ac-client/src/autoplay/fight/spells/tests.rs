use super::*;
use crate::testkit::{a_weapon, game_data, mid_fight};

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn no_spell_is_sent_at_a_creature_that_has_already_died() {
    // 36 "Target not acquired" in a run, every one a cast at a
    // creature that had died since the tick that chose it: ACE looks
    // the target up before the windup and answers TargetNotAcquired.
    // The swing has always made this test; the cast never did.
    let (mut c, wand) = mid_fight(game_data());
    const MACE: u32 = 0x8000_0101;
    const CREATURE: u32 = 0x8000_0103;
    // Incantation of Lightning Vulnerability Other, one of the
    // softening spells the run cast.
    const VULNERABILITY: u32 = 4483;
    a_weapon(
        &mut c,
        MACE,
        ac_world::item_type::MELEE_WEAPON,
        "Mace",
        false,
    );
    a_weapon(&mut c, wand, ac_world::item_type::CASTER, "Wand", true);
    c.select(Some(CREATURE));
    assert_eq!(
        c.try_cast(VULNERABILITY),
        crate::magic::CastCheck::Ok,
        "it is alive and in view"
    );
    // Dead: the server replaces the creature with a corpse of
    // another guid, so its own simply goes.
    c.world.objects.remove(&CREATURE);
    assert_eq!(c.try_cast(VULNERABILITY), crate::magic::CastCheck::NoTarget);
    // And a cast that never went out earns no wait for an answer.
    // Refused, the server used to answer TargetNotAcquired with a
    // UseDone, which ended the wait; declined here, nothing comes
    // back at all, and the whole backstop would be spent standing
    // over a corpse the character was not allowed to take from.
    c.autoplay.cast_sent = None;
    c.cast_paced(VULNERABILITY, Instant::now());
    assert_eq!(c.autoplay.cast_sent, None, "nothing to wait for");
    assert!(!c.server_busy(Instant::now()));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_fights_spell_is_remembered_as_its_own_and_a_stop_takes_it_back() {
    let (mut c, wand) = mid_fight(game_data());
    const MACE: u32 = 0x8000_0101;
    const CREATURE: u32 = 0x8000_0103;
    // Incantation of Lightning Vulnerability Other, a targeted spell.
    const VULNERABILITY: u32 = 4483;
    a_weapon(
        &mut c,
        MACE,
        ac_world::item_type::MELEE_WEAPON,
        "Mace",
        false,
    );
    a_weapon(&mut c, wand, ac_world::item_type::CASTER, "Wand", true);
    let now = Instant::now();
    assert!(
        c.cast_fight_spell(VULNERABILITY, CREATURE, now),
        "a wand is wielded and the creature is there: it went out"
    );
    assert!(c.magic, "a cast enters magic mode");
    assert_eq!(c.autoplay.cast_sent, Some(now), "and waits for the answer");
    assert_eq!(
        c.autoplay.fight_cast,
        Some((CREATURE, now)),
        "the unanswered cast is the fight's own"
    );
    // The stop reaches it: ACE fails a cast still being wound up when
    // the combat mode changes (Player_Combat.cs:787-788).
    let before = c.session.actions_sent();
    c.let_go(Release::Stop);
    assert_eq!(
        c.session.actions_sent(),
        before + 1,
        "a spell was left to land after the stop"
    );
    assert!(c.magic, "the mode sent is the one already held");
    assert_eq!(c.autoplay.fight_cast, None, "nothing left to take back");
}

#[test]
fn a_target_the_server_cannot_find_is_forgotten() {
    // Blargerton cast Frost Arc III at a Drudge Servant the server no longer had near him: 44, 95
    // and 17 "Target not acquired" in a row, closing on it and backing off, a ghost on the screen.
    let now = Instant::now();
    let mut c = crate::testkit::offline_client();
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    let ghost = crate::testkit::standing_by(&mut c, 0x8000_0001, "Drudge Servant", 5.0);
    c.autoplay.casting_at = Some(ghost.guid);
    c.autoplay.fight_cast = Some((ghost.guid, now));
    // Busy is not gone.
    c.hear_cast_refused(crate::YOURE_TOO_BUSY, now);
    assert!(c.world.objects.contains_key(&ghost.guid));
    assert_eq!(c.autoplay.casting_at(), Some(ghost.guid));
    c.hear_cast_refused(TARGET_NOT_ACQUIRED, now);
    assert!(
        !c.world.objects.contains_key(&ghost.guid),
        "the ghost is still in the world"
    );
    assert_eq!(c.autoplay.casting_at(), None, "still casting at it");
    assert!(c.autoplay.given_up.since(&ghost.guid).is_some());
}

#[test]
fn casts_wait_while_the_server_has_us_in_the_air() {
    // After a flight Coldeve held Blargerton in the air: Lightning Bane VI went up every 1.5 s for
    // a minute, 44 times, each "You can't do that while in the air" (0x4eb).
    let now = Instant::now();
    let mut c = crate::testkit::offline_client();
    c.autoplay.cast_sent = Some(now);
    c.hear_airborne(crate::autoplay::cast::IN_THE_AIR, now);
    c.autoplay.cast_answered();
    let later = |s: u64| now + std::time::Duration::from_secs(s);
    assert!(c.autoplay.cast_in_flight(later(2)), "cast again at once");
    assert!(!c.autoplay.cast_in_flight(later(11)), "held past the wait");
    // Only an answer to a cast: a use refused the same way holds nothing.
    let mut c = crate::testkit::offline_client();
    c.hear_airborne(crate::autoplay::cast::IN_THE_AIR, now);
    assert!(!c.autoplay.cast_in_flight(later(1)));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_caster_with_nothing_castable_holds_no_fight() {
    // Out of components it claimed the fight's tick holding its target, doing nothing: the town
    // run that restocks them waited on that fight in hand, and the target was given up after 20 s.
    let mut c =
        crate::testkit::standing_in_the_field(20, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    crate::testkit::as_a_war_mage(&mut c);
    let it = crate::testkit::standing_by(&mut c, 0x8000_0103, "Drudge Skulker", 5.0).guid;
    let cfg = c.autoplay.config.fight.clone();
    let now = Instant::now();
    assert!(
        !c.autoplay_fight_with_spells(now, &cfg),
        "{}",
        c.autoplay.status
    );
    assert!(
        c.autoplay.status.starts_with("cannot cast at"),
        "{}",
        c.autoplay.status
    );
    assert_eq!(c.autoplay.casting_at(), None, "held {it:#x}");
    assert!(!c.fight_in_hand());
}

#[test]
fn a_wand_the_server_is_refusing_is_not_swapped_to() {
    // Blargerton put the Frost Baton away for a Fire Baton held off for 768 s and stood 100 s
    // with empty hands, unable to heal, until an Assailer killed him.
    let (mut c, guid) = mid_fight(crate::testkit::no_data());
    let wand = crate::autoplay::fight::kill::Wand {
        guid,
        name: "Fire Baton".into(),
        held: false,
        element: 0,
        elemental: 1.0,
        imbued: 0,
        cleave: None,
        crit_frequency: 0.0,
        crit_multiplier: 0.0,
    };
    assert!(c.can_swap_to(&wand), "the case: a wand to take up");
    c.hold_off_wield(guid, Instant::now());
    assert!(!c.can_swap_to(&wand), "left in the pack while refused");
}
