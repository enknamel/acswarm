use super::{
    next_invitee, rival_leader, sharing_fellows, HELD_OFF_FIRST, RECRUIT_AGAIN, RECRUIT_FLOOR,
    TEAM_OPTIONS, YIELD_AFTER,
};
use crate::autoplay::{Mate, TeamView};
use crate::did::Patience;
use crate::testkit::standing_in_the_field;
use crate::Client;
use ac_agent::recent::Recent;
use std::time::{Duration, Instant};

/// Nobody held off.
fn nobody() -> Patience<u32> {
    Patience::new()
}

/// The invitations already sent, as `next_invitee` reads them.
fn asked_at(rows: impl IntoIterator<Item = (u32, Instant)>) -> Recent<u32> {
    let mut asked = Recent::new();
    for (guid, when) in rows {
        asked.mark(guid, when);
    }
    asked
}

#[test]
fn a_recruit_answered_already_a_member_is_not_asked_again_within_the_hold() {
    // Two mates were "brought into the fellowship" ten times each and
    // never came: the server's answer was chat the client never
    // read, and `next_invitee` asked again every RECRUIT_AGAIN. Read,
    // the answer holds that mate off for a doubling wait while the
    // others are still asked.
    let start = Instant::now();
    let (lyn, oth) = (0x1001, 0x1002);
    let waiting = [(lyn, 3.0), (oth, 5.0)];
    let mut held = nobody();
    let mut asked = asked_at([(lyn, start)]);
    held.hold(lyn, HELD_OFF_FIRST, start);
    // The other is asked meanwhile.
    assert_eq!(
        next_invitee(&waiting, &asked, &held, Some(start), start + RECRUIT_FLOOR),
        Some(oth)
    );
    asked.mark(oth, start + RECRUIT_FLOOR);
    // RECRUIT_AGAIN later the held one would have been asked again;
    // now it waits out its hold.
    let again = start + RECRUIT_AGAIN;
    assert_eq!(
        next_invitee(&waiting, &asked, &nobody(), Some(start), again),
        Some(lyn)
    );
    assert_eq!(
        next_invitee(&waiting, &asked, &held, Some(start), again),
        None
    );
    let free = start + HELD_OFF_FIRST;
    assert_eq!(
        next_invitee(&waiting, &asked, &held, Some(start), free),
        Some(lyn)
    );
    // Refused again: twice the wait. (The other, long since asked,
    // is asked again meanwhile, so only this one is on the list.)
    let only_lyn = [(lyn, 3.0)];
    held.hold(lyn, HELD_OFF_FIRST, free);
    assert_eq!(
        next_invitee(&only_lyn, &asked, &held, Some(start), free + HELD_OFF_FIRST),
        None
    );
    assert_eq!(
        next_invitee(
            &only_lyn,
            &asked,
            &held,
            Some(start),
            free + HELD_OFF_FIRST * 2
        ),
        Some(lyn)
    );
}

#[test]
fn a_refusal_in_words_holds_off_the_mate_it_names_and_only_one_that_was_asked() {
    let t0 = Instant::now();
    let (lyn, oth) = (0x1001, 0x1002);
    let mut ap = super::Autoplay::default();
    ap.team.mates = vec![
        Mate {
            name: "+Brynlyn".into(),
            guid: lyn,
            ..Default::default()
        },
        Mate {
            name: "+Brynoth".into(),
            guid: oth,
            ..Default::default()
        },
    ];
    ap.recruited = asked_at([(lyn, t0)]);
    ap.hear_recruit_words("+Brynlyn is busy.", t0);
    assert!(ap.held_off.held(&lyn, t0 + RECRUIT_AGAIN));
    assert!(!ap.held_off.held(&lyn, t0 + HELD_OFF_FIRST));
    // The same words about a mate never invited are about something
    // else -- a patron busy with an oath says "is busy." too.
    ap.hear_recruit_words("+Brynoth is busy.", t0);
    assert!(!ap.held_off.held(&oth, t0));
    // And a stranger's name is nobody's.
    ap.hear_recruit_words("Ulgrim is already a member of a Fellowship.", t0);
    assert_eq!(ap.held_off.len(), 1);
}

/// An autoplay with two mates on its roster, and the first of them
/// just invited.
fn having_asked_lyn(t0: Instant) -> (super::Autoplay, u32, u32) {
    let (lyn, oth) = (0x1001, 0x1002);
    let mut ap = super::Autoplay::default();
    ap.team.mates = vec![
        Mate {
            name: "+Brynlyn".into(),
            guid: lyn,
            ..Default::default()
        },
        Mate {
            name: "+Brynoth".into(),
            guid: oth,
            ..Default::default()
        },
    ];
    ap.recruited = asked_at([(lyn, t0)]);
    (ap, lyn, oth)
}

#[test]
fn a_busy_mate_s_hold_does_not_outgrow_ten_seconds() {
    // The server's `fellow_busy_no_recruit` answers "is busy." for
    // a mate mid-use or mid-cast, which is over in seconds. Doubled
    // each time, a mage that happened to be casting at each of
    // eight asks was left out for hours; it is the same ten seconds
    // every time. "Already a member" is slower to change, and
    // doubles.
    let t0 = Instant::now();
    let (mut ap, lyn, _) = having_asked_lyn(t0);
    let mut now = t0;
    for _ in 0..8 {
        ap.recruited = asked_at([(lyn, now)]);
        ap.hear_recruit_words("+Brynlyn is busy.", now);
        assert_eq!(ap.held_off.waited(&lyn), Some(HELD_OFF_FIRST));
        now += HELD_OFF_FIRST * 2;
    }
    ap.recruited = asked_at([(lyn, now)]);
    ap.hear_recruit_words("+Brynlyn is already a member of a Fellowship.", now);
    assert_eq!(ap.held_off.waited(&lyn), Some(HELD_OFF_FIRST * 2));
}

#[test]
fn a_refusal_long_after_the_invitation_is_about_something_else() {
    // The list of the invited is pruned only on the next invitation.
    // "+Brynlyn is busy." ten minutes after the last invitation is
    // a patron who could not take an oath (ACE
    // `Player_Allegiance.cs`), not an answer to it.
    let t0 = Instant::now();
    let (mut ap, lyn, _) = having_asked_lyn(t0);
    let later = t0 + RECRUIT_AGAIN * 2;
    ap.hear_recruit_words("+Brynlyn is busy.", later);
    assert!(!ap.held_off.held(&lyn, later));
    assert_eq!(ap.held_off.len(), 0);
    // Within the wait for an answer, it is the answer.
    let soon = t0 + RECRUIT_AGAIN / 2;
    ap.hear_recruit_words("+Brynlyn is busy.", soon);
    assert!(ap.held_off.held(&lyn, soon));
}

#[test]
fn a_second_fellowship_is_given_up_by_the_leader_whose_name_does_not_sort_first() {
    // Two fellowships for one fleet: the one founded by the leader
    // that does not sort first goes, so the rightful leader can
    // recruit its members. The rival is read off two words that
    // have to agree -- the board's row says it is in a fellowship,
    // the world's record says not in this one.
    let me = 0x5000_0009;
    let rival = Mate {
        name: "+Brynith".into(),
        guid: 0x5000_0001,
        in_fellowship: true,
        leader: true,
        autoplay: true,
        ..Default::default()
    };
    let mine = [me, 0x5000_0005];
    let view = |m: Mate, settled: bool| TeamView {
        mates: vec![m],
        leader: false,
        settled,
        ..Default::default()
    };
    assert_eq!(
        rival_leader(&view(rival.clone(), true), &mine).map(|m| m.guid),
        Some(rival.guid)
    );
    // Not on a roster that has yet to settle: the rightful leader
    // may still be a frame away from being heard.
    assert!(rival_leader(&view(rival.clone(), false), &mine).is_none());
    // Nor while this character leads the team itself.
    let mut led = view(rival.clone(), true);
    led.leader = true;
    assert!(rival_leader(&led, &mine).is_none());
    // A rightful leader that let itself be recruited into this one
    // is a working party, not a rival.
    assert!(rival_leader(&view(rival.clone(), true), &[me, rival.guid]).is_none());
    // One in no fellowship at all is recruited, not yielded to.
    let free = Mate {
        in_fellowship: false,
        ..rival.clone()
    };
    assert!(rival_leader(&view(free, true), &mine).is_none());
    // A person standing in a fellowship of their own, with autoplay
    // off and not asking to lead, would recruit nobody: this one is
    // kept rather than given up to them.
    let person = Mate {
        autoplay: false,
        leads: false,
        ..rival.clone()
    };
    assert!(rival_leader(&view(person.clone(), true), &mine).is_none());
    let leads = Mate {
        leads: true,
        ..person
    };
    assert!(rival_leader(&view(leads, true), &mine).is_some());
}

#[test]
fn every_option_a_teammate_keeps_on_is_one_the_table_knows() {
    // The options are named in words and looked up by those words,
    // so a name that no longer matches the table is an option that
    // is silently never set -- which is how nine characters hunted
    // for ten minutes without loot sharing.
    for name in TEAM_OPTIONS {
        assert!(
            crate::options::option_by_name(name).is_some(),
            "no option called {name:?}"
        );
    }
}

#[test]
fn loot_sharing_is_the_option_ace_reads_off_the_founder() {
    // ACE takes `CharacterOption.ShareFellowshipLoot` (0x11, bit
    // 0x0010_0000 of the first word) off the leader in the
    // `Fellowship` constructor, and `Corpse.HasPermission` lets a
    // fellow open a fresh body through that clause alone.
    let o = crate::options::option_by_name("share fellowship loot").expect("no such option");
    assert_eq!(o.id, 0x11);
    assert_eq!(o.bit, 0x0010_0000);
    assert!(!o.inverted, "the bit means share, not ignore");
}

#[test]
fn the_others_are_asked_while_one_invitee_waits() {
    // The bug: one timer for the whole party, so nine characters
    // took forty-one seconds to join, at five seconds apart. Each
    // tick now asks somebody who has not been asked yet.
    let start = Instant::now();
    let waiting = [(0x1001, 3.0), (0x1002, 5.0), (0x1003, 9.0)];
    let first =
        next_invitee(&waiting, &Recent::new(), &nobody(), None, start).expect("nobody asked");
    assert_eq!(first, 0x1001, "the nearest is asked first");
    let asked = asked_at([(first, start)]);
    let then = start + RECRUIT_FLOOR;
    assert_eq!(
        next_invitee(&waiting, &asked, &nobody(), Some(start), then),
        Some(0x1002)
    );
}

#[test]
fn two_invitations_do_not_leave_in_the_same_breath() {
    // No rate limit on recruiting was found in ACE, but that is
    // read from the source and untested against a live server, so
    // the invitations keep a small gap.
    let start = Instant::now();
    let waiting = [(0x1001, 3.0), (0x1002, 5.0)];
    assert_eq!(
        next_invitee(&waiting, &Recent::new(), &nobody(), Some(start), start),
        None
    );
    let soon = start + RECRUIT_FLOOR / 2;
    assert_eq!(
        next_invitee(&waiting, &Recent::new(), &nobody(), Some(start), soon),
        None
    );
    assert!(next_invitee(
        &waiting,
        &Recent::new(),
        &nobody(),
        Some(start),
        start + RECRUIT_FLOOR
    )
    .is_some());
}

#[test]
fn an_invitee_that_never_came_is_asked_again_later() {
    // A member the server thought busy is refused with nothing the
    // client can act on, so the only way to tell "not yet" from
    // "never" is to ask again once the others have been asked.
    let start = Instant::now();
    let waiting = [(0x1001, 3.0)];
    let asked = asked_at([(0x1001, start)]);
    let soon = start + RECRUIT_AGAIN / 2;
    assert_eq!(
        next_invitee(&waiting, &asked, &nobody(), Some(start), soon),
        None
    );
    let later = start + RECRUIT_AGAIN;
    assert_eq!(
        next_invitee(&waiting, &asked, &nobody(), Some(start), later),
        Some(0x1001)
    );
}

#[test]
fn nine_are_all_asked_inside_ten_seconds() {
    // What the party is judged on: everyone in the fellowship soon
    // after they arrive, rather than the last one joining after the
    // first two minutes of every body's life have gone by.
    let start = Instant::now();
    let waiting: Vec<(u32, f32)> = (0..9).map(|i| (0x1000 + i, i as f32)).collect();
    let mut asked: Recent<u32> = Recent::new();
    let mut last = None;
    let mut now = start;
    while asked.len() < waiting.len() {
        match next_invitee(&waiting, &asked, &nobody(), last, now) {
            Some(guid) => {
                asked.mark(guid, now);
                last = Some(now);
            }
            None => now += RECRUIT_FLOOR / 4,
        }
        assert!(
            now.duration_since(start) < std::time::Duration::from_secs(10),
            "only {} of nine asked in ten seconds",
            asked.len()
        );
    }
}
#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_leader_that_does_not_sort_first_gives_up_the_fellowship_it_founded() {
    // Two fellowships for one fleet, and this character founded the
    // one whose leader does not sort first. Once the rightful leader
    // has been seen in a fellowship of its own for a few seconds,
    // this one is disbanded, so the rightful leader can recruit its
    // members and this character with them.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_in_the_field(20, holtburg, glam::Vec3::new(84.0, 84.0, 10.0));
    let t0 = Instant::now();
    let me = c.world.player_guid.unwrap();
    let member = 0x5000_0005;
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.fellowship = true;
    let fellow = |guid| ac_world::Fellow {
        guid,
        ..Default::default()
    };
    c.world.fellowship = Some(ac_world::Fellowship {
        name: "acreborn".into(),
        leader: me,
        members: vec![fellow(me), fellow(member)],
        ..Default::default()
    });
    c.autoplay.founded = Some(t0);
    c.autoplay.team = TeamView {
        mates: vec![
            Mate {
                name: "+Brynith".into(),
                guid: 0x5000_0002,
                in_fellowship: true,
                leader: true,
                autoplay: true,
                ..Default::default()
            },
            Mate {
                name: "+Brynwyn".into(),
                guid: member,
                in_fellowship: true,
                ..Default::default()
            },
        ],
        leader: false,
        settled: true,
        ..Default::default()
    };
    // The first sight starts the clock; the board's word on a mate
    // is up to a round old, so it is given a few rounds to agree
    // with the world's.
    assert!(!c.autoplay_fellowship(t0));
    assert!(!c.autoplay_fellowship(t0 + YIELD_AFTER / 2));
    assert!(c.autoplay_fellowship(t0 + YIELD_AFTER), "not given up");
    assert!(c.autoplay.founded.is_none());
    assert!(
        c.autoplay.status.contains("disbanding"),
        "{}",
        c.autoplay.status
    );
    // One this character did not found, of another name than the team's, is never given up,
    // whoever leads: the note on a fellowship "not founded by me" stands.
    c.autoplay.founded = None;
    c.autoplay.status.clear();
    c.autoplay.config.team.fellowship_name = "the team's".into();
    assert!(!c.autoplay_fellowship(t0 + YIELD_AFTER * 4));
    assert!(!c.autoplay_fellowship(t0 + YIELD_AFTER * 8));
    assert!(!c.autoplay.status.contains("disbanding"));
    // One of the team's own name is: the server handed it over when its founder logged off, and
    // back he founded another (live 2026-12-27, Squad I led eight and Blargerton stood alone).
    c.autoplay.config.team.fellowship_name = "acreborn".into();
    assert!(!c.autoplay_fellowship(t0 + YIELD_AFTER * 9));
    assert!(c.autoplay_fellowship(t0 + YIELD_AFTER * 10), "not given up");
    assert!(c.autoplay.status.contains("disbanding"));
    // Nor is one this character founded while it leads the team.
    c.autoplay.founded = Some(t0);
    c.autoplay.team.leader = true;
    assert!(!c.autoplay_fellowship(t0 + YIELD_AFTER * 12));
    assert!(c.autoplay.founded.is_some());
}

/// A character leading a fellowship it founded, with `others` in
/// it besides itself, on a settled team.
fn leading_a_fellowship(c: &mut Client, others: &[u32], t0: Instant) {
    let me = c.world.player_guid.unwrap();
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.fellowship = true;
    let fellow = |guid| ac_world::Fellow {
        guid,
        ..Default::default()
    };
    c.world.fellowship = Some(ac_world::Fellowship {
        name: "acreborn".into(),
        leader: me,
        members: std::iter::once(me)
            .chain(others.iter().copied())
            .map(fellow)
            .collect(),
        ..Default::default()
    });
    c.autoplay.founded = Some(t0);
    c.autoplay.team.settled = true;
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn whoever_leads_the_fellowship_brings_in_the_rightful_leader_standing_outside() {
    // +Brynlyn founded and gathered the seven that came on with it;
    // +Brynith, first by name, came on a few seconds later. Every
    // roster's leader flipped to +Brynith the moment it was heard:
    // +Brynlyn stopped recruiting, since it led the team no longer,
    // and +Brynith, with nobody free to found with, founded
    // nothing. Seven in a fellowship and the team's leader outside
    // it for the life of the run. Whoever leads a fellowship brings
    // the team's mates into it, the rightful leader among them.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_in_the_field(20, holtburg, glam::Vec3::new(84.0, 84.0, 10.0));
    let t0 = Instant::now();
    let here = c.player.as_ref().unwrap().world_position();
    let (rightful, member) = (0x5000_0002, 0x5000_0005);
    leading_a_fellowship(&mut c, &[member], t0);
    c.autoplay.team.leader = false;
    c.autoplay.team.mates = vec![
        Mate {
            name: "+Brynith".into(),
            guid: rightful,
            in_fellowship: false,
            leader: true,
            autoplay: true,
            world: here,
            ..Default::default()
        },
        Mate {
            name: "+Brynwyn".into(),
            guid: member,
            in_fellowship: true,
            world: here,
            ..Default::default()
        },
    ];
    assert!(c.autoplay_fellowship(t0), "{}", c.autoplay.status);
    assert!(
        c.autoplay
            .status
            .contains("bringing +Brynith into the fellowship"),
        "{}",
        c.autoplay.status
    );
    assert_eq!(
        c.autoplay
            .recruited
            .iter()
            .map(|(g, _)| *g)
            .collect::<Vec<_>>(),
        vec![rightful]
    );
    // The other way about, nothing: a team leader that let itself
    // be recruited into a mate's fellowship cannot recruit into it
    // (the server answers 0x041D), and leaves the gathering to that
    // mate.
    c.autoplay.recruited = Recent::new();
    c.autoplay.last_recruit = None;
    c.world.fellowship.as_mut().unwrap().leader = member;
    c.autoplay.founded = None;
    c.autoplay.team.leader = true;
    c.autoplay.team.mates[0].leader = false;
    assert!(!c.autoplay_fellowship(t0 + RECRUIT_AGAIN));
    assert!(c.autoplay.recruited.is_empty());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_full_fellowship_asks_nobody_else() {
    // Nine in, a tenth on the team: the server answered 0x041E to
    // every ask and the tenth was asked every five seconds for the
    // life of the run. The count says so first, once; and the code,
    // should the server's count differ, holds off whoever was asked
    // last.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_in_the_field(20, holtburg, glam::Vec3::new(84.0, 84.0, 10.0));
    let t0 = Instant::now();
    let here = c.player.as_ref().unwrap().world_position();
    let eight: Vec<u32> = (0..8).map(|i| 0x5000_0010 + i).collect();
    leading_a_fellowship(&mut c, &eight, t0);
    c.autoplay.team.leader = true;
    let tenth = 0x5000_0030;
    c.autoplay.team.mates = eight
        .iter()
        .map(|&guid| Mate {
            name: format!("+Bryn{guid:x}"),
            guid,
            in_fellowship: true,
            world: here,
            ..Default::default()
        })
        .chain(std::iter::once(Mate {
            name: "+Brynzed".into(),
            guid: tenth,
            world: here,
            ..Default::default()
        }))
        .collect();
    // A hold on somebody no longer on the team goes with them.
    let gone = 0x5000_0099;
    c.autoplay.held_off.hold(gone, HELD_OFF_FIRST, t0);
    assert!(!c.autoplay_fellowship(t0));
    assert!(c.autoplay.recruited.is_empty(), "the tenth was asked");
    assert!(
        c.autoplay
            .noted
            .iter()
            .any(|(t, _)| t.contains("the fellowship is full at 9: 1 mate(s)")),
        "{:?}",
        c.autoplay.noted
    );
    assert!(!c.autoplay.held_off.held(&gone, t0));
    // The server's own word on it, about the last one asked.
    c.autoplay.recruited = asked_at([(tenth, t0)]);
    let soon = t0 + Duration::from_secs(1);
    c.autoplay.hear_fellowship_full(soon);
    assert!(c.autoplay.held_off.held(&tenth, soon));
    assert!(!c.autoplay.held_off.held(&tenth, soon + HELD_OFF_FIRST));
}

#[test]
fn an_escort_founds_no_fellowship_and_says_no_to_one() {
    // Levels more than 10 apart share nothing (Fellowship.cs:477-492): an escort among its squad's
    // fellows would end every share, so it founds none and turns down the one it is asked into.
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 120);
    c.autoplay.config.team.enabled = true;
    c.autoplay.config.team.role = crate::autoplay::Role::Escort;
    c.autoplay.team.leader = true;
    c.autoplay.team.settled = true;
    c.autoplay.team.mates = vec![crate::testkit::mate(0x5000_0002, "Squad A")];
    let t0 = Instant::now();
    assert!(!c.autoplay_fellowship(t0));
    assert!(c.autoplay.founded.is_none());
    c.world.confirmations.push(ac_world::Confirmation {
        kind: 4,
        context: 7,
        text: "Squad A invites you".into(),
    });
    c.autoplay_accept_invites();
    assert!(
        c.world.confirmations.is_empty(),
        "the invitation went unanswered"
    );
    let (_, said) = c.session.queued().last().expect("no answer went out");
    assert_eq!(
        said[said.len() - 4..],
        0i32.to_le_bytes(),
        "the invitation was taken"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_squad_s_fellowship_never_asks_its_escort_in() {
    let holtburg = 0xA9B4_0019;
    let mut c = standing_in_the_field(20, holtburg, glam::Vec3::new(84.0, 84.0, 10.0));
    let t0 = Instant::now();
    let here = c.player.as_ref().unwrap().world_position();
    leading_a_fellowship(&mut c, &[], t0);
    c.autoplay.team.leader = true;
    let (escort, squad) = (0x5000_0002, 0x5000_0003);
    c.autoplay.team.mates = vec![
        Mate {
            name: "Blargerton".into(),
            guid: escort,
            role: crate::autoplay::Role::Escort,
            world: here,
            ..Default::default()
        },
        Mate {
            name: "Squad B".into(),
            guid: squad,
            world: here,
            ..Default::default()
        },
    ];
    assert!(c.autoplay_fellowship(t0), "{}", c.autoplay.status);
    c.autoplay.last_recruit = None;
    assert!(!c.autoplay_fellowship(t0 + RECRUIT_FLOOR));
    let asked: Vec<u32> = c.autoplay.recruited.iter().map(|(g, _)| *g).collect();
    assert_eq!(asked, vec![squad]);
}

/// A level-5 squad member called `name` at the Holtburg lifestone, autoplay `on`, following its
/// escort Blargerton (the squad `parked` there by him, or on no job) with the rest of the squad
/// (`others`) beside it, on a settled board.
fn squad_member(name: &str, others: &[&str], on: bool, parked: bool) -> Client {
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 5);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = name.into();
    c.autoplay.config.enabled = on;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.follow = true;
    team.lead = false;
    team.fellowship = true;
    let here = c.my_position().unwrap();
    let mut escort = Mate {
        name: "Blargerton".into(),
        guid: 0x5000_0001,
        role: crate::autoplay::Role::Escort,
        leader: true,
        leads: true,
        world: here,
        ..Default::default()
    };
    // He names the first by name to found the squad's fellowship (`SquadWord::founder`).
    let first = std::iter::once(name)
        .chain(others.iter().copied())
        .min()
        .unwrap();
    escort.squad.founder = Some(first.into());
    if parked {
        escort.squad.job = Some(crate::autoplay::EscortJob {
            squad: std::iter::once(name)
                .chain(others.iter().copied())
                .map(String::from)
                .collect(),
            stage: crate::autoplay::JobStage::Park {
                cell: 0xA9B4_0019,
                at: here,
            },
            ..Default::default()
        });
    }
    let squad = (0x5000_0010..).zip(others).map(|(guid, n)| Mate {
        name: (*n).into(),
        guid,
        following: true,
        world: here,
        ..Default::default()
    });
    c.autoplay.team.mates = std::iter::once(escort).chain(squad).collect();
    c.autoplay.team.settled = true;
    c
}

/// The share-XP word of each FellowshipCreate queued (its body's last four bytes).
fn foundings(c: &Client) -> Vec<u32> {
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    c.session
        .queued()
        .iter()
        .filter(|(_, b)| b.len() >= 16 && word(b, 0) == 0xF7B1)
        .filter(|(_, b)| word(b, 8) == ac_net::messages::action::FELLOWSHIP_CREATE)
        .map(|(_, b)| word(b, b.len() - 4))
        .collect()
}

#[test]
fn the_first_of_a_squad_founds_its_xp_sharing_fellowship_and_the_rest_only_accept() {
    // The user's word: "The squad needs to form an xp sharing fellowship". Its escort leads the
    // team, founds none and is never asked in, so the squad's first founds it, autoplay on or off.
    let t0 = Instant::now();
    for (on, parked) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut a = squad_member("Blargerton Squad A", &["Blargerton Squad B"], on, parked);
        a.tick_autoplay(t0);
        let said = format!("autoplay on {on}, parked {parked}: {}", a.autoplay.status);
        assert_eq!(foundings(&a), [1], "Squad A, {said}");
        let mut b = squad_member("Blargerton Squad B", &["Blargerton Squad A"], on, parked);
        b.tick_autoplay(t0);
        assert!(foundings(&b).is_empty(), "Squad B founded one, {said}");
    }
    // Founded, it brings the rest in, its escort never.
    let mut a = squad_member("Blargerton Squad A", &["Blargerton Squad B"], true, true);
    leading_a_fellowship(&mut a, &[], t0);
    assert!(a.autoplay_fellowship(t0), "{}", a.autoplay.status);
    let asked: Vec<u32> = a.autoplay.recruited.iter().map(|(g, _)| *g).collect();
    assert_eq!(asked, vec![0x5000_0010]);
}

#[test]
fn a_squad_member_that_founded_a_second_fellowship_gives_it_up_to_the_first_by_name() {
    // After a restart Squad G founded before it heard A following, and kept G and H apart from
    // A's fellowship: the team's leader is the escort, in no fellowship, so nothing yielded.
    let t0 = Instant::now();
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 5);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = "Blargerton Squad G".into();
    let me = c.world.player_guid.unwrap();
    let h = 0x5000_0008;
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.fellowship = true;
    team.follow = true;
    team.lead = false;
    let fellow = |guid| ac_world::Fellow {
        guid,
        ..Default::default()
    };
    c.world.fellowship = Some(ac_world::Fellowship {
        name: "acreborn".into(),
        leader: me,
        members: vec![fellow(me), fellow(h)],
        ..Default::default()
    });
    c.autoplay.founded = Some(t0);
    let mut escort = crate::testkit::mate(0x5000_0001, "Blargerton");
    escort.role = crate::autoplay::Role::Escort;
    escort.leader = true;
    escort.leads = true;
    escort.squad.founder = Some("Blargerton Squad A".into());
    let mut a = crate::testkit::mate(0x5000_0002, "Blargerton Squad A");
    a.following = true;
    a.in_fellowship = true;
    let mut hm = crate::testkit::mate(h, "Blargerton Squad H");
    hm.following = true;
    hm.in_fellowship = true;
    c.autoplay.team = crate::testkit::view_of(vec![escort, a, hm]);
    c.autoplay.team.settled = true;
    assert!(!c.autoplay_fellowship(t0));
    assert!(c.autoplay_fellowship(t0 + YIELD_AFTER), "kept apart");
    assert!(c.autoplay.founded.is_none());
}

#[test]
fn the_squad_founder_is_the_one_its_escort_names_not_one_each_member_works_out() {
    // Two fellowships formed when members heard different boards; the group names one founder.
    let mut b = squad_member("Blargerton Squad B", &["Blargerton Squad C"], true, false);
    assert!(b.is_squad_founder(), "named by the escort");
    // Squad A is not yet on B's board, but the escort, who hears all, names A: B founds none.
    b.autoplay.team.mates[0].squad.founder = Some("Blargerton Squad A".into());
    assert!(!b.is_squad_founder(), "the escort names A");
    b.autoplay.team.mates[0].squad.founder = None;
    assert!(!b.is_squad_founder(), "none named yet: none founds");
}

#[test]
fn an_escort_takes_in_only_fellows_his_xp_is_still_shared_with() {
    // Fellowship.cs:453-492: shared with all at 50 up, or all within 10 levels of the leader; one
    // outside both switches it off for everyone. MaxFellows 9 (:26): he and eight.
    let at = |levels: &[u32]| -> Vec<(u32, u32)> { (1u32..).zip(levels.iter().copied()).collect() };
    assert_eq!(sharing_fellows(122, &at(&[1, 20, 49])), Vec::<u32>::new());
    assert_eq!(sharing_fellows(122, &at(&[50, 49, 75])), vec![1, 3]);
    assert_eq!(sharing_fellows(45, &at(&[36, 40, 55, 56])), vec![1, 2, 3]);
    // Both rules cannot hold at once: the one that takes more in.
    assert_eq!(sharing_fellows(55, &at(&[45, 46, 47, 70])), vec![1, 2, 3]);
    assert_eq!(sharing_fellows(55, &at(&[45, 60, 70])), vec![2, 3]);
    // Not yet heard (level 0): not asked.
    assert_eq!(sharing_fellows(5, &at(&[0, 3])), vec![2]);
    // Nine that would share: the highest is left out.
    let nine = at(&[50, 51, 52, 53, 99, 54, 55, 56, 57]);
    let taken = sharing_fellows(122, &nine);
    assert_eq!(taken.len(), 8);
    assert!(!taken.contains(&5), "the level 99 was taken: {taken:?}");
}

/// An escort of level 60 named Blargerton, his squad on the board at `levels` (Squad A on, guids
/// from 0x5000_0010), each in the squad's own fellowship, ordered to hide.
fn escort_of_a_hidden_squad(levels: &[u32]) -> Client {
    let mut c = crate::testkit::character_of_level(crate::testkit::no_data(), 60);
    crate::testkit::stand(&mut c, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    c.world.stats.name = "Blargerton".into();
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    team.lead = true;
    team.fellowship = false;
    let squad = (0x5000_0010..)
        .zip(levels)
        .zip('A'..)
        .map(|((guid, level), letter)| {
            let mut m = crate::testkit::mate(guid, &format!("Squad {letter}"));
            m.following = true;
            m.in_fellowship = true;
            // Up past the dungeon's bounds, far from him.
            m.world = glam::Vec3::new(0.0, 0.0, 500.0);
            m.squad.level = *level;
            m
        });
    c.autoplay.team = crate::testkit::view_of(squad.collect());
    c.autoplay.team.leader = true;
    c.autoplay.team.settled = true;
    c.autoplay.squad_hide = Some(0x01F6_0000);
    c
}

/// The body of each `action` queued.
fn sent(c: &Client, action: u32) -> Vec<Vec<u8>> {
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    (c.session.queued().iter())
        .filter(|(_, b)| b.len() >= 12 && word(b, 0) == 0xF7B1 && word(b, 8) == action)
        .map(|(_, b)| b[12..].to_vec())
        .collect()
}

#[test]
fn an_escort_whose_squad_hides_founds_one_xp_sharing_fellowship_and_the_squads_own_comes_back() {
    // The user (2026-12-17): hidden in his dungeon the squad is "in an xp sharing fellowship with
    // the escort". Squad C, 30 levels under him, would switch the sharing off: never asked.
    let t0 = Instant::now();
    let mut c = escort_of_a_hidden_squad(&[55, 50, 30]);
    let (a, b, low) = (0x5000_0010, 0x5000_0011, 0x5000_0012);
    assert_eq!(c.leech_fellows(), vec![b, a]);
    // He names himself founder, so the squad's own gives way (`squad_rival`), and founds at once,
    // the squad still in its own.
    assert_eq!(c.squad_word().founder.as_deref(), Some("Blargerton"));
    assert!(c.is_fellowship_owed());
    assert!(c.autoplay_fellowship(t0), "{}", c.autoplay.status);
    assert_eq!(foundings(&c), [1], "share-XP asked at the founding");
    // His stands, the squad's is disbanded: each free member is asked, wherever it hides.
    leading_a_fellowship(&mut c, &[], t0);
    c.autoplay.config.team.fellowship = false;
    for m in &mut c.autoplay.team.mates {
        m.in_fellowship = false;
    }
    // Each is asked once the one before is in; with both in, nobody.
    let mut at = t0;
    for joined in [&[][..], &[a][..], &[a, b][..]] {
        at += RECRUIT_AGAIN;
        leading_a_fellowship(&mut c, joined, t0);
        c.autoplay.config.team.fellowship = false;
        c.autoplay_fellowship(at);
    }
    let recruit = ac_net::messages::action::FELLOWSHIP_RECRUIT;
    let asked: std::collections::BTreeSet<Vec<u8>> = sent(&c, recruit).into_iter().collect();
    let want = [a, b].map(|g: u32| g.to_le_bytes().to_vec());
    assert_eq!(asked, want.into_iter().collect(), "Squad C at 30 was asked");
    // One in it that he no longer shares with (levels gained) is dismissed.
    leading_a_fellowship(&mut c, &[a, b, low], at);
    c.autoplay.config.team.fellowship = false;
    c.autoplay.last_recruit = None;
    assert!(c.autoplay_fellowship(at));
    let dismiss = ac_net::messages::action::FELLOWSHIP_DISMISS;
    assert_eq!(sent(&c, dismiss), vec![low.to_le_bytes().to_vec()]);
    // The user (2026-12-19): "why are these 2 different things. It should be 1." A job taken,
    // the hide order over, his stays the squad's one fellowship: founder still, nothing quit.
    leading_a_fellowship(&mut c, &[a, b], at);
    c.autoplay.config.team.fellowship = false;
    c.autoplay.squad_hide = None;
    assert_eq!(c.squad_word().founder.as_deref(), Some("Blargerton"));
    c.autoplay_fellowship(at + RECRUIT_AGAIN);
    let quit = ac_net::messages::action::FELLOWSHIP_QUIT;
    assert!(sent(&c, quit).is_empty(), "his fellowship was disbanded");
    assert!(c.autoplay.founded.is_some());
}

#[test]
fn an_escort_names_no_founder_till_every_members_level_is_heard() {
    // A level unheard at login, the first member founded the squad's own, given up a moment on.
    let mut c = escort_of_a_hidden_squad(&[0, 0]);
    c.autoplay.squad_hide = None;
    assert_eq!(c.squad_word().founder, None);
    c.autoplay.team.mates[0].squad.level = 5;
    c.autoplay.team.mates[1].squad.level = 12;
    assert_eq!(c.squad_word().founder.as_deref(), Some("Squad A"));
}

#[test]
fn an_escort_whose_hidden_squad_would_share_nothing_leaves_it_its_own_fellowship() {
    let t0 = Instant::now();
    let mut c = escort_of_a_hidden_squad(&[5, 12]);
    assert!(c.leech_fellows().is_empty());
    assert_eq!(c.squad_word().founder.as_deref(), Some("Squad A"));
    assert!(!c.autoplay_fellowship(t0));
    assert!(foundings(&c).is_empty());
}

#[test]
fn a_hiding_squads_founder_gives_its_fellowship_up_to_its_escorts_on_its_own_tick() {
    // Parked, catch up holds its tick and it is the named founder no more: the housekeeping
    // still sees to the fellowship it leads (`is_fellowship_owed`).
    let t0 = Instant::now();
    let mut a = squad_member("Blargerton Squad A", &["Blargerton Squad B"], true, true);
    leading_a_fellowship(&mut a, &[0x5000_0010], t0);
    a.autoplay.team.mates[0].squad.founder = Some("Blargerton".into());
    a.autoplay.team.mates[0].in_fellowship = true;
    // His own guid: the builder's is the test character's (`testkit::ME`).
    a.autoplay.team.mates[0].guid = 0x5000_0099;
    a.autoplay.team.mates[1].in_fellowship = true;
    a.tick_autoplay(t0);
    a.tick_autoplay(t0 + YIELD_AFTER);
    let quit = ac_net::messages::action::FELLOWSHIP_QUIT;
    assert_eq!(
        sent(&a, quit),
        vec![1u32.to_le_bytes().to_vec()],
        "{}",
        a.autoplay.status
    );
    assert!(a.autoplay.founded.is_none());
}

#[test]
fn a_groups_fellowship_is_whoever_the_player_lists_with_the_escort_or_without() {
    // The user (2026-12-19): "I should be able to specify who is in the fellowship. Escort may
    // or may not be". Listed with A and the low C, he founds and asks both, sharing or not.
    let t0 = Instant::now();
    let mut c = escort_of_a_hidden_squad(&[55, 50, 30]);
    c.autoplay.squad_hide = None;
    let (a, low) = (0x5000_0010, 0x5000_0012);
    let list = |names: &[&str]| Some(names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
    c.autoplay.config.team.fellows = list(&["Blargerton", "Squad A", "Squad C"]);
    assert_eq!(c.leech_fellows(), vec![a, low]);
    assert_eq!(c.squad_word().founder.as_deref(), Some("Blargerton"));
    // Off the list himself, he founds none and names its first listed member.
    c.autoplay.config.team.fellows = list(&["Squad B", "Squad C"]);
    assert!(c.leech_fellows().is_empty());
    assert_eq!(c.squad_word().founder.as_deref(), Some("Squad B"));
    assert!(!c.autoplay_fellowship(t0));
    assert!(foundings(&c).is_empty());
}

#[test]
fn a_member_founding_by_the_players_list_asks_only_those_on_it() {
    let t0 = Instant::now();
    let mut a = squad_member(
        "Blargerton Squad A",
        &["Blargerton Squad B", "Blargerton Squad C"],
        true,
        true,
    );
    a.autoplay.config.team.fellows = Some(vec![
        "Blargerton Squad A".into(),
        "Blargerton Squad C".into(),
    ]);
    leading_a_fellowship(&mut a, &[], t0);
    a.autoplay.team.mates[0].squad.founder = Some("Blargerton Squad A".into());
    for m in &mut a.autoplay.team.mates {
        m.in_fellowship = false;
    }
    let mut at = t0;
    for _ in 0..3 {
        at += RECRUIT_AGAIN;
        a.autoplay_fellowship(at);
    }
    let recruit = ac_net::messages::action::FELLOWSHIP_RECRUIT;
    let asked: std::collections::BTreeSet<Vec<u8>> = sent(&a, recruit).into_iter().collect();
    let c = (a.autoplay.team.mates.iter())
        .find(|m| m.name.ends_with('C'))
        .unwrap()
        .guid;
    assert_eq!(asked, [c.to_le_bytes().to_vec()].into_iter().collect());
}
