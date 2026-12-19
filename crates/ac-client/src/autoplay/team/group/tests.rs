use super::*;
use crate::autoplay::{Mate, TeamView};
use crate::testkit;

fn member(name: &str, part: GroupPart) -> GroupMember {
    GroupMember {
        name: name.into(),
        part,
    }
}

/// Two groups: Alys escorts Bran and hunts beside Cole and a second escort, Dain; Aaron escorts
/// Edda, his squad told to wait in town.
fn two_groups() -> Groups {
    Groups {
        groups: vec![
            Group {
                name: "olthoi".into(),
                members: vec![
                    member("Dain", GroupPart::Escort),
                    member("Alys", GroupPart::Escort),
                    member("Bran", GroupPart::Leech),
                    member("Cole", GroupPart::Hunter),
                ],
                leeches: SquadIdle::HideAndLeech,
                jobs: None,
                fellows: None,
            },
            Group {
                name: "tuskers".into(),
                members: vec![
                    member("Aaron", GroupPart::Escort),
                    member("Edda", GroupPart::Leech),
                ],
                leeches: SquadIdle::WaitInTown,
                jobs: Some(vec!["olthoihunting6".into()]),
                fellows: None,
            },
        ],
    }
}

/// A session of `name`, seated as `groups` has it.
fn seated(groups: &Groups, name: &str) -> Client {
    let mut c = testkit::offline_client();
    c.world.stats.name = name.into();
    c.take_seat(groups.seat_of(name));
    c
}

/// What `c` says of itself on the board, as far as groups and leading go
/// (`ac_plugin::team::describe`).
fn said(c: &Client, guid: u32) -> Mate {
    let team = &c.autoplay.config.team;
    Mate {
        guid,
        role: team.role,
        leads: team.lead,
        following: team.enabled && team.follow && !team.lead,
        group: c.group_seat().map_or_else(String::new, |s| s.group.clone()),
        ..testkit::mate(guid, &c.world.stats.name)
    }
}

#[test]
fn an_escort_seat_leads_its_group_with_the_groups_order_for_its_leeches() {
    let groups = two_groups();
    let own = Team::default();
    assert!(!own.enabled && !own.lead, "the defaults lead nothing");
    let team = seated(&groups, "Aaron").autoplay.config.team;
    assert!(team.enabled && team.lead && !team.follow);
    assert_eq!(team.role, Role::Escort);
    assert_eq!(team.while_hunting, SquadIdle::WaitInTown, "the group's");
    assert!(!team.restock.together);
    let team = seated(&groups, "Alys").autoplay.config.team;
    assert_eq!(team.while_hunting, SquadIdle::HideAndLeech, "the group's");
}

#[test]
fn a_leech_seat_follows_as_a_squad_member_does() {
    let mut c = testkit::offline_client();
    c.world.stats.name = "Bran".into();
    // Its own settings say otherwise on every count.
    let team = &mut c.autoplay.config.team;
    (team.enabled, team.lead, team.follow) = (false, true, false);
    (team.fellowship, team.role) = (false, Role::Healer);
    c.take_seat(two_groups().seat_of("Bran"));
    let team = &c.autoplay.config.team;
    assert!(team.enabled && team.follow && !team.lead && team.fellowship);
    assert_eq!(team.role, Role::Fighter);
    assert!(!team.restock.together);
}

#[test]
fn a_hunter_seat_fights_on_the_board_and_follows_nobody() {
    let mut c = testkit::offline_client();
    c.world.stats.name = "Cole".into();
    c.autoplay.config.team.role = Role::Debuffer;
    c.autoplay.config.team.lead = true;
    c.take_seat(two_groups().seat_of("Cole"));
    let team = &c.autoplay.config.team;
    assert!(team.enabled && !team.lead && !team.follow);
    assert_eq!(team.role, Role::Fighter);
}

#[test]
fn a_character_in_no_group_keeps_its_own_team_settings() {
    let groups = two_groups();
    assert_eq!(groups.seat_of("Fenn"), None);
    let mut c = testkit::offline_client();
    c.world.stats.name = "Fenn".into();
    c.autoplay.config.team.role = Role::Healer;
    c.autoplay.config.team.follow_distance = 9.0;
    let own = c.autoplay.config.team.clone();
    c.take_seat(groups.seat_of("Fenn"));
    assert_eq!(c.autoplay.config.team, own);
    assert_eq!(c.group_seat(), None);
}

#[test]
fn leaving_a_group_gives_back_its_own_settings_and_what_was_changed_under_the_seat() {
    let groups = two_groups();
    let mut c = testkit::offline_client();
    c.world.stats.name = "Bran".into();
    c.autoplay.config.team.role = Role::Healer;
    let own = c.autoplay.config.team.clone();
    assert!(!own.enabled);
    for _ in 0..3 {
        c.take_seat(groups.seat_of("Bran"));
    }
    assert!(c.autoplay.config.team.enabled, "seated tick after tick");
    // Another hand changes what no seat derives, and what this one does.
    c.autoplay.config.team.follow_distance = 12.0;
    c.autoplay.config.team.fellowship = false;
    c.take_seat(groups.seat_of("Bran"));
    assert!(c.autoplay.config.team.fellowship, "the seat still holds");
    assert_eq!(c.autoplay.config.team.follow_distance, 12.0);
    c.take_seat(None);
    let team = &c.autoplay.config.team;
    assert!(!team.enabled && team.role == Role::Healer, "its own again");
    assert_eq!(team.follow, own.follow);
    assert!(
        !team.fellowship,
        "the change made under the seat is its own"
    );
    assert_eq!(team.follow_distance, 12.0);
    assert_eq!(c.group_seat(), None);
}

#[test]
fn of_two_escorts_in_a_group_the_first_by_name_leads_and_the_second_hunts() {
    let groups = two_groups();
    assert_eq!(groups.groups[0].leader(), Some("Alys"), "listed second");
    let first = groups.seat_of("Alys").unwrap();
    let second = groups.seat_of("Dain").unwrap();
    assert_eq!(first.part, GroupPart::Escort);
    assert_eq!(second.part, GroupPart::Hunter);
    let team = seated(&groups, "Dain").autoplay.config.team;
    assert!(team.enabled && !team.lead && !team.follow);
    assert_eq!(team.role, Role::Fighter, "no second escort's stages");
    // The server's case and an admin's plus are the same character.
    assert_eq!(groups.seat_of("+alys"), Some(first));
}

#[test]
fn two_groups_on_one_board_each_see_only_their_own_mates() {
    let groups = two_groups();
    let names = ["Aaron", "Alys", "Bran", "Cole", "Dain", "Edda"];
    let sessions: Vec<Client> = names.iter().map(|n| seated(&groups, n)).collect();
    let board: Vec<Mate> = (sessions.iter().zip(1..))
        .map(|(c, guid)| said(c, guid))
        .collect();
    let view = |name: &str| {
        let me = board.iter().find(|m| m.name == name).unwrap();
        TeamView::seen_by(me, board.iter().cloned())
    };
    let seen = |v: &TeamView| -> Vec<String> { v.mates.iter().map(|m| m.name.clone()).collect() };

    // Aaron sorts first of all and asked to lead, yet he is another group's escort.
    let mut alys = seated(&groups, "Alys");
    alys.autoplay.team = view("Alys");
    assert_eq!(seen(&alys.autoplay.team), ["Bran", "Cole", "Dain"]);
    assert!(alys.autoplay.team.leader, "she leads her own group");
    assert_eq!(alys.autoplay.team.leader_mate(), None);
    let squad: Vec<&str> = alys.squad().iter().map(|m| m.name.as_str()).collect();
    assert_eq!(squad, ["Bran"], "her leech, not his, nor her hunters");

    let mut aaron = seated(&groups, "Aaron");
    aaron.autoplay.team = view("Aaron");
    assert!(aaron.autoplay.team.leader);
    let squad: Vec<&str> = aaron.squad().iter().map(|m| m.name.as_str()).collect();
    assert_eq!(squad, ["Edda"]);

    let bran = view("Bran");
    assert_eq!(bran.leader_mate().map(|m| m.name.as_str()), Some("Alys"));
    let edda = view("Edda");
    assert_eq!(edda.leader_mate().map(|m| m.name.as_str()), Some("Aaron"));

    // One in no group shares a board only with the others in none.
    let loner = Mate {
        leads: true,
        ..testkit::mate(9, "Aab")
    };
    let other = testkit::mate(10, "Zed");
    let all = || board.iter().cloned().chain([loner.clone(), other.clone()]);
    assert_eq!(seen(&TeamView::seen_by(&other, all())), ["Aab"]);
    assert_eq!(seen(&TeamView::seen_by(&board[1], all())).len(), 3);
}

#[test]
fn a_character_placed_in_a_group_leaves_the_one_it_was_in() {
    let mut groups = two_groups();
    groups.place(1, "bran", GroupPart::Hunter);
    assert!(groups.groups[0].members.iter().all(|m| m.name != "Bran"));
    let (group, row) = groups.row_of("Bran").unwrap();
    assert_eq!(
        (group.name.as_str(), row.part),
        ("tuskers", GroupPart::Hunter)
    );
    groups.remove("Bran");
    assert_eq!(groups.row_of("Bran"), None);
    groups.place(7, "Bran", GroupPart::Leech);
    groups.place(0, "  ", GroupPart::Leech);
    assert_eq!(groups, {
        let mut g = two_groups();
        g.remove("Bran");
        g
    });
}

#[test]
fn a_tidied_list_names_each_group_apart_and_seats_a_character_once() {
    let mut groups = Groups {
        groups: vec![
            Group {
                name: " one ".into(),
                members: vec![
                    member(" Alys ", GroupPart::Escort),
                    member("", GroupPart::Leech),
                ],
                ..Default::default()
            },
            Group {
                name: "one".into(),
                members: vec![
                    member("alys", GroupPart::Leech),
                    member("Bran", GroupPart::Leech),
                ],
                ..Default::default()
            },
            Group::default(),
        ],
    };
    groups.tidy();
    let names: Vec<&str> = groups.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["one", "group 2", "group 3"]);
    assert_eq!(
        groups.groups[0].members,
        [member("Alys", GroupPart::Escort)]
    );
    assert_eq!(groups.groups[1].members, [member("Bran", GroupPart::Leech)]);
}

#[test]
fn the_groups_file_reads_back_and_an_older_one_reads_with_defaults() {
    let groups = two_groups();
    let text = serde_json::to_string(&groups).unwrap();
    assert!(!text.to_lowercase().contains("password"), "names only");
    assert_eq!(serde_json::from_str::<Groups>(&text).unwrap(), groups);
    let bare: Groups =
        serde_json::from_str(r#"{"groups":[{"name":"g","members":[{"name":"Alys"}]}]}"#).unwrap();
    assert_eq!(bare.groups[0].leeches, SquadIdle::HideAndLeech);
    assert_eq!(bare.groups[0].members[0].part, GroupPart::Hunter);
    assert_eq!(
        serde_json::from_str::<Groups>("{}").unwrap(),
        Groups::default()
    );
    // A mate said by a build that knew no groups is in none.
    let old: Mate = serde_json::from_str(r#"{"name":"Alys","guid":5}"#).unwrap();
    assert_eq!(old.group, "");
}

#[test]
fn an_escort_seat_runs_its_groups_jobs_and_his_own_with_none_set() {
    let groups = two_groups();
    let own = Team::default().jobs;
    assert!(own.len() > 1, "his own list is the default one");
    // Aaron's group lists one job, Alys's none of its own.
    let team = seated(&groups, "Aaron").autoplay.config.team;
    assert_eq!(team.jobs, ["olthoihunting6"], "the group's");
    let mut c = seated(&groups, "Aaron");
    c.take_seat(None);
    assert_eq!(
        c.autoplay.config.team.jobs, own,
        "his own again out of the group"
    );
    let mut bare = groups.clone();
    bare.groups.iter_mut().for_each(|g| g.jobs = None);
    assert_eq!(seated(&bare, "Aaron").autoplay.config.team.jobs, own);
}

#[test]
fn a_job_taken_off_the_list_is_put_down() {
    // The user, 2026-12-18: the note unticked in the fleet window, he hunts and they leech.
    use crate::autoplay::team::escort::{EscortJob, JobStage};
    let mut groups = two_groups();
    let mut c = seated(&groups, "Aaron");
    let working = |quest: &str| EscortJob {
        quest: quest.into(),
        squad: vec!["Edda".into()],
        stage: JobStage::Work,
    };
    c.autoplay.job = Some(working("olthoihunting6"));
    c.take_seat(groups.seat_of("Aaron"));
    assert!(c.autoplay.job.is_some(), "listed still: it goes on");
    groups.groups[1].jobs = Some(Vec::new());
    c.take_seat(groups.seat_of("Aaron"));
    assert_eq!(c.autoplay.job, None, "unticked: put down");
    // One that was never on the list (a body fetched) is no list's to end.
    c.autoplay.job = Some(working("a body"));
    c.take_seat(groups.seat_of("Aaron"));
    assert!(c.autoplay.job.is_some());
}
