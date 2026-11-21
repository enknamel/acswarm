use super::*;
use crate::testkit::{
    character_of_level, game_data, mate, no_data, stand, tapers_in_the_pack, view_of,
    with_a_buy_list, with_a_pack,
};

/// The mate handed supplies in these tests.
const ESCORT: u32 = 0x5000_0002;

/// A character in Holtburg sharing supplies, `tapers` Prismatic Tapers in its pack, beside an
/// escort that is `short` of them.
fn beside_an_escort_short_of(tapers: u32, short: u32) -> Client {
    let mut c = character_of_level(no_data(), 1);
    with_a_pack(&mut c, 50);
    stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    tapers_in_the_pack(&mut c, 0x8000_0001, tapers);
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.share_supplies = true;
    let at = c.my_position().expect("on its feet");
    c.autoplay.team = view_of(vec![crate::autoplay::Mate {
        world: at + glam::Vec3::X,
        short_of: vec![("Prismatic Taper".into(), short)],
        ..mate(ESCORT, "Blargerton")
    }]);
    c
}

/// Every give queued, as (to, item, amount).
fn gives_queued(c: &Client) -> Vec<(u32, u32, u32)> {
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    c.session
        .queued()
        .iter()
        .filter(|(_, b)| b.len() >= 24 && word(b, 0) == 0xF7B1)
        .filter(|(_, b)| word(b, 8) == ac_net::messages::action::GIVE_OBJECT_REQUEST)
        .map(|(_, b)| (word(b, 12), word(b, 16), word(b, 20)))
        .collect()
}

#[test]
fn a_mate_three_tapers_short_is_handed_three_not_the_whole_stack() {
    // Seven of a squad once each gave the escort their hundred, three short of its thousand.
    let mut c = beside_an_escort_short_of(100, 3);
    assert!(c.autoplay_team(Instant::now()));
    assert_eq!(gives_queued(&c), [(ESCORT, 0x8000_0001, 3)]);
}

#[test]
fn a_giver_hands_over_only_what_its_own_buy_list_does_not_keep() {
    // Its own line keeps a hundred: with a hundred carried there is nothing to spare.
    let mut c = beside_an_escort_short_of(100, 50);
    with_a_buy_list(&mut c, &[("Prismatic Taper", 100, 25)]);
    assert!(!c.autoplay_team(Instant::now()), "it gave away its own");
    assert!(gives_queued(&c).is_empty());
    // A hundred and thirty: thirty spare, though the escort is fifty short.
    c.world.objects.get_mut(&0x8000_0001).unwrap().stack_size = 130;
    assert!(c.autoplay_team(Instant::now()));
    assert_eq!(gives_queued(&c), [(ESCORT, 0x8000_0001, 30)]);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn supplies_are_handed_over_from_the_stack_that_is_leaving_anyway() {
    // A mate short of tapers: the stack the player said to sell
    // goes first, and the one they said to keep only when it is
    // the only one.
    let mut c = character_of_level(game_data(), 20);
    let me = c.world.player_guid.unwrap();
    let tapers = |guid: u32, stack: u32| ac_world::WorldObject {
        guid,
        name: "Prismatic Taper".into(),
        weenie_class_id: 20631,
        item_type: ac_world::item_type::SPELL_COMPONENTS,
        value: stack,
        stack_size: stack,
        max_stack_size: 1_000,
        container: Some(me),
        ..Default::default()
    };
    c.world
        .objects
        .insert(0x8000_0001, tapers(0x8000_0001, 1_000));
    let kept = c.stats_of(0x8000_0001).unwrap();
    c.autoplay.tag(&kept, LootAction::Keep);
    assert_eq!(
        c.spare_for("prismatic taper", 1).map(|(g, _, _)| g),
        Some(0x8000_0001)
    );
    c.world.objects.insert(0x8000_0002, tapers(0x8000_0002, 40));
    assert_eq!(
        c.spare_for("prismatic taper", 1).map(|(g, _, _)| g),
        Some(0x8000_0002),
        "nothing decided about it beats a keeper"
    );
    c.world.objects.insert(0x8000_0003, tapers(0x8000_0003, 12));
    let to_sell = c.stats_of(0x8000_0003).unwrap();
    c.autoplay.tag(&to_sell, LootAction::Sell);
    assert_eq!(
        c.spare_for("prismatic taper", 1).map(|(g, _, _)| g),
        Some(0x8000_0003),
        "leaving anyway"
    );
    assert_eq!(c.spare_for("lead scarab", 1), None);
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_mate_no_walk_reaches_is_not_walked_at() {
    // The runner up on the Tusker ground's ledge (0x5C49): the money for it stays, the hand-over
    // is set aside at once and nothing walks at the ledge.
    let (mut c, ledge) = crate::testkit::under_the_ledge(20);
    c.autoplay.config.team.restock.share_money = true;
    c.autoplay.config.team.restock.float = 0;
    crate::testkit::coin_in_the_pack(&mut c, 0x8000_0201, 5_000);
    c.autoplay.team = crate::testkit::view_of(vec![crate::autoplay::Mate {
        world: ledge.at,
        cell: ledge.cell,
        ..crate::testkit::mate(0x5000_0002, "Runner")
    }]);
    let growth = crate::growth::Growth::default();
    let now = Instant::now();
    let sent = c.session.actions_sent();
    assert!(!c.load_the_quartermaster("Runner", &growth, now));
    assert!(c.autoplay.growth.handed_over, "the party is held up");
    assert!(!c.is_walking(), "it walks at the ledge");
    assert_eq!(c.session.actions_sent(), sent, "it handed over from below");
}
