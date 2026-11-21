use super::*;

fn tree(rank: u32) -> Tree {
    let mut t = Tree {
        host: "play.example:9000".into(),
        target: "Blargerton".into(),
        rank,
        ..Default::default()
    };
    t.fill();
    t
}

fn all(t: &mut Tree, made: bool, ready: bool, sworn: bool) {
    for m in &mut t.members {
        m.made = made;
        m.ready = ready;
        m.sworn = sworn;
    }
}

#[test]
fn rank_six_is_sixty_three_characters_on_six_accounts_and_seven_reuses_them_all() {
    let mut t = tree(6);
    assert_eq!(t.members.len(), 63);
    assert_eq!(
        t.accounts.len(),
        6,
        "21 on even depths, 42 on odd, 11 an account"
    );
    all(&mut t, true, true, true);
    assert_eq!(rank_at(&t, 1), 6);
    let six = t.members.clone();
    t.rank = 7;
    let made = t.fill();
    assert_eq!(t.members.len(), 127);
    assert_eq!(t.accounts.len(), 12);
    assert_eq!(made.len(), 6, "the new bottom row's accounts only");
    assert_eq!(
        &t.members[..63],
        &six[..],
        "the rank six tree stands as it was"
    );
    assert!(t.members[63..].iter().all(|m| m.slot >= 64 && !m.made));
    assert_eq!(rank_at(&t, 1), 6, "a row not yet sworn adds nothing");
    all(&mut t, true, true, true);
    assert_eq!(rank_at(&t, 1), 7);
}

#[test]
fn a_patron_and_its_vassal_are_never_on_one_account_nor_more_than_eleven_on_one() {
    let t = tree(7);
    let account = |slot: u32| &t.members.iter().find(|m| m.slot == slot).unwrap().account;
    for m in t.members.iter().filter(|m| m.slot > 1) {
        assert_ne!(&m.account, account(m.slot / 2), "slot {}", m.slot);
    }
    for a in &t.accounts {
        let n = t.members.iter().filter(|m| m.account == a.name).count();
        assert!(n <= PER_ACCOUNT, "{} holds {n}", a.name);
    }
    let names: std::collections::BTreeSet<_> = t.members.iter().map(|m| &m.character).collect();
    assert_eq!(names.len(), t.members.len());
    assert_eq!(t.members[0].character, "Blargerton Vassal A");
    assert_eq!(t.accounts[0].name, "blargertonvassal1");
}

#[test]
fn rank_follows_ace_one_vassal_keeps_the_rank_two_raise_it() {
    let mut t = tree(2);
    all(&mut t, true, true, false);
    assert_eq!(rank_at(&t, 1), 1, "no vassals: rank 1");
    t.members[1].sworn = true;
    assert_eq!(rank_at(&t, 1), 1, "one rank 1 vassal keeps rank 1");
    t.members[2].sworn = true;
    assert_eq!(rank_at(&t, 1), 2);
}

#[test]
fn the_academy_comes_first_then_oaths_then_the_root_swears_last() {
    let mut t = tree(2);
    let w = wanted(&t, &[]).online;
    let accounts: Vec<&str> = w
        .iter()
        .map(|s| {
            t.members
                .iter()
                .find(|m| m.slot == *s)
                .unwrap()
                .account
                .as_str()
        })
        .collect();
    assert_eq!(w, vec![1, 2], "one an account: slots 2 and 3 share one");
    assert_ne!(accounts[0], accounts[1]);
    all(&mut t, true, true, false);
    let p = wanted(&t, &[]);
    assert_eq!(
        (p.online, p.oaths),
        (vec![2, 1], vec![2]),
        "the first oath, to the root"
    );
    t.members[1].sworn = true;
    assert_eq!(wanted(&t, &[]).online, vec![3, 1]);
    t.members[2].sworn = true;
    let p = wanted(&t, &[]);
    assert_eq!(
        (p.online, p.oaths),
        (vec![1], vec![1]),
        "the root, to the target"
    );
    t.members[0].sworn = true;
    assert_eq!(wanted(&t, &[]), Plan::default(), "done: everyone logs off");
}

#[test]
fn one_still_in_the_academy_keeps_its_account_ahead_of_an_oath() {
    let mut t = tree(2);
    all(&mut t, true, true, false);
    t.members[2].ready = false;
    assert_eq!(
        wanted(&t, &[3]).online,
        vec![3],
        "3 shares 2's account and is online"
    );
    assert_eq!(wanted(&t, &[]).online, vec![2, 1]);
    assert_eq!(
        wanted(&t, &[1, 3]).online,
        vec![3, 1],
        "the root waits online for its vassal coming out of the Academy"
    );
    t.members[0].ready = true;
    t.members[1].sworn = true;
    assert_eq!(
        wanted(&t, &[2]).online,
        vec![3],
        "one with nothing owed logs off"
    );
}

#[test]
fn the_patron_accepts_an_oath_from_the_member_it_waits_for_only() {
    let mut c = Client::offline(std::rc::Rc::new(ac_scene::Assets::empty()));
    for (context, text) in [(7, "A Stranger"), (8, "Blargerton Vassal B")] {
        c.world.confirmations.push(ac_world::Confirmation {
            kind: 1,
            context,
            text: text.into(),
        });
    }
    assert!(!c.accept_oath_from(&["Blargerton Vassal C".into()]));
    assert!(c.accept_oath_from(&["blargerton vassal b".into()]));
    assert_eq!(c.world.confirmations.len(), 1);
    assert_eq!(c.world.confirmations[0].text, "A Stranger");
}

#[test]
fn a_request_is_taken_once_off_the_board() {
    let mut board = Blackboard::default();
    ask(&mut board, " Blargerton ", 6);
    ask(&mut board, "Other", 2);
    let asked: Vec<Request> =
        serde_json::from_value(board.get(BUILD_KEY).unwrap().clone()).unwrap();
    assert_eq!(
        asked,
        vec![
            Request {
                target: "Blargerton".into(),
                rank: 6,
                chain: Vec::new()
            },
            Request {
                target: "Other".into(),
                rank: 2,
                chain: Vec::new()
            }
        ]
    );
}

#[test]
fn a_member_works_no_quest_of_the_players() {
    // Given the player's saved rules, every vassal worked Blargerton's quests and wrote its own
    // copy of their Keep rules into the shared profile's Quests section.
    let mut c = Client::offline(std::rc::Rc::new(ac_scene::Assets::empty()));
    c.autoplay.config.quests.on = true;
    c.autoplay.config.quests.chosen.push("ishaqsmace".into());
    member_rules(&mut c);
    assert_eq!(c.autoplay.config.quests, Default::default());
}

fn squad(n: u32) -> Vec<Link> {
    (1..=n)
        .map(|i| Link {
            account: format!("rawrsquad{i}"),
            character: format!("Blargerton Squad {}", crate::mules::letters(i)),
        })
        .collect()
}

#[test]
fn a_chain_swears_each_member_to_the_one_before_and_the_first_to_the_target() {
    let mut t = Tree {
        shape: Shape::Chain,
        ..Default::default()
    };
    t.link(&squad(3));
    let patrons: Vec<u32> = t.members.iter().map(|m| t.patron_slot(m.slot)).collect();
    assert_eq!(patrons, vec![0, 1, 2], "A to the target, B to A, C to B");
    assert!(chain_oaths(&t).is_empty(), "nobody is out of the Academy");
    // B out first: its patron A is not, so B waits; A swears to the target as it comes out.
    t.members[1].ready = true;
    assert!(chain_oaths(&t).is_empty());
    t.members[0].ready = true;
    assert_eq!(
        chain_oaths(&t),
        vec![1, 2],
        "one vassal a patron: both at once"
    );
    t.members[0].sworn = true;
    assert_eq!(chain_oaths(&t), vec![2]);
}

#[test]
fn a_squad_made_again_keeps_what_its_chain_has_sworn() {
    let mut t = Tree {
        shape: Shape::Chain,
        ..Default::default()
    };
    t.link(&squad(2));
    t.members[0].made = true;
    t.members[0].ready = true;
    t.members[0].sworn = true;
    t.link(&squad(3));
    assert_eq!(t.members.len(), 3);
    assert!(t.members[0].sworn && !t.members[2].made);
    assert_eq!(t.members[2].slot, 3);
}

#[test]
fn a_chain_is_asked_for_on_the_board_beside_the_trees() {
    let mut board = Blackboard::default();
    ask(&mut board, "Blargerton", 6);
    ask_chain(&mut board, " Blargerton ", &squad(2));
    let asked: Vec<Request> =
        serde_json::from_value(board.get(BUILD_KEY).unwrap().clone()).unwrap();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].chain.is_empty());
    assert_eq!(asked[1].target, "Blargerton");
    assert_eq!(asked[1].chain, squad(2));
    // An older roster file, with no shape, reads as the trees it held.
    let old: Tree = serde_json::from_str(r#"{"target": "Blargerton", "rank": 3}"#).unwrap();
    assert_eq!(old.shape, Shape::Tree);
    assert_eq!(old.patron_slot(5), 2);
}

#[test]
fn a_chain_member_keeps_the_fleet_s_rules() {
    // A hosted account is given no saved rules and `member_rules` turns its team off; a squad
    // member that follows its escort keeps both.
    let mut chain = Tree {
        shape: Shape::Chain,
        ..Default::default()
    };
    chain.link(&squad(1));
    let trees = [chain, tree(1)];
    assert_eq!(
        hosted(&trees),
        vec![serde_json::json!({ "account": "blargertonvassal1" })]
    );
}

#[test]
fn a_member_sworn_in_the_roster_is_told_so_with_no_word_from_the_server() {
    // A process started again on a squad sworn the night before: ACE says nothing of an allegiance
    // at login, and the escort stood at the lifestone for good waiting for the squad to swear.
    let mut t = Tree {
        host: "127.0.0.1".into(),
        shape: Shape::Chain,
        ..Default::default()
    };
    t.link(&squad(2));
    t.members[0].sworn = true;
    let session = |i: usize| {
        let mut c = Client::offline(std::rc::Rc::new(ac_scene::Assets::empty()));
        c.config.host = "127.0.0.1".into();
        c.config.account = t.members[i].account.clone();
        c.config.character = Some(t.members[i].character.to_uppercase());
        c
    };
    let (mut a, mut b) = (session(0), session(1));
    assert!(a.world.allegiance.is_none() && !a.autoplay.roster_sworn);
    tell_sworn(&t, &mut [&mut a, &mut b]);
    assert!(a.autoplay.roster_sworn, "the roster's oath");
    assert!(!b.autoplay.roster_sworn, "not sworn yet");
}
