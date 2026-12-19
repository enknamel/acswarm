use super::*;
use crate::panels::fleet::{draw, AddForm, Fleet, Key};
use crate::panels::Source;

fn member(name: &str, part: GroupPart) -> GroupMember {
    GroupMember {
        name: name.into(),
        part,
    }
}

fn group(name: &str, members: &[(&str, GroupPart)]) -> Group {
    Group {
        name: name.into(),
        members: members.iter().map(|(n, p)| member(n, *p)).collect(),
        leeches: SquadIdle::HideAndLeech,
        jobs: None,
        fellows: None,
    }
}

fn playing(name: &str, session: usize) -> Row {
    Row {
        key: Key::new("local", session),
        local: true,
        active: false,
        name: name.into(),
        leader: false,
        level: 20,
        health: 1.0,
        stamina: 1.0,
        mana: 1.0,
        xp_per_hour: None,
        available_xp: 0,
        place: String::new(),
        to_leader: None,
        doing: String::new(),
        autoplay: true,
        following: false,
        flying: false,
        in_fellowship: false,
        role: None,
    }
}

/// Alys, Bran, Cole and Dain play; Edda is listed in a group and does not.
fn view() -> FleetView {
    FleetView {
        rows: ["Alys", "Bran", "Cole", "Dain"]
            .iter()
            .enumerate()
            .map(|(i, n)| playing(n, i))
            .collect(),
        groups: Groups {
            groups: vec![
                group(
                    "olthoi",
                    &[
                        ("Edda", GroupPart::Leech),
                        ("bran", GroupPart::Leech),
                        ("Alys", GroupPart::Escort),
                    ],
                ),
                group("empty", &[]),
            ],
        },
        ..Default::default()
    }
}

fn names<'a>(s: &Section<'a>) -> Vec<(&'a str, bool)> {
    s.lines.iter().map(|l| (l.name, l.row.is_some())).collect()
}

#[test]
fn the_rows_are_a_section_a_group_with_its_absent_members_and_the_rest_in_none() {
    let v = view();
    let sections = sections(&v);
    assert_eq!(sections.len(), 3);
    assert_eq!(sections[0].group, Some(0));
    // Its leading escort first, then the list's order; Edda is shown though she does not play.
    assert_eq!(
        names(&sections[0]),
        [("Alys", true), ("Edda", false), ("bran", true)]
    );
    assert_eq!((sections[1].group, sections[1].lines.len()), (Some(1), 0));
    assert_eq!(sections[2].group, None);
    assert_eq!(names(&sections[2]), [("Cole", true), ("Dain", true)]);
    assert_eq!(line_count(&v), 3 + 5, "three headers, five characters");

    // With no groups the table is the plain one: every row, no header.
    let plain = FleetView {
        groups: Groups::default(),
        ..view()
    };
    let sections = super::sections(&plain);
    assert_eq!(sections.len(), 1);
    assert_eq!((sections[0].group, sections[0].lines.len()), (None, 4));
    assert_eq!(line_count(&plain), 4);
}

#[test]
fn a_rows_group_choice_moves_its_character_in_one_action() {
    let groups = view().groups;
    // Into a group from none: the part its fleet role is nearest to.
    let g = moved(&groups, "Cole", Move::To(1), part_for(Some(Role::Squad)));
    assert_eq!(g.groups[1].members, [member("Cole", GroupPart::Leech)]);
    assert_eq!(part_for(Some(Role::Escort)), GroupPart::Escort);
    assert_eq!(part_for(Some(Role::Follower)), GroupPart::Hunter);
    assert_eq!(part_for(None), GroupPart::Hunter);
    // Between groups: out of the one, into the other, its part kept.
    let g = moved(&groups, "Alys", Move::To(1), GroupPart::Hunter);
    assert!(g.groups[0].members.iter().all(|m| m.name != "Alys"));
    assert_eq!(g.groups[1].members, [member("Alys", GroupPart::Escort)]);
    // Out of every group.
    let g = moved(&groups, "Bran", Move::Out, GroupPart::Hunter);
    assert_eq!(g.row_of("Bran"), None);
    assert_eq!(g.groups.len(), 2, "its group stays");
    // A new group, named at once.
    let g = moved(&groups, "Dain", Move::New, GroupPart::Hunter);
    assert_eq!(g.groups.len(), 3);
    assert_eq!(g.groups[2].name, "group 3");
    assert_eq!(g.groups[2].members, [member("Dain", GroupPart::Hunter)]);
}

#[test]
fn a_groups_header_warns_of_leeches_with_no_escort_and_names_the_escort_that_leads() {
    let leeches = group(
        "g",
        &[("Bran", GroupPart::Leech), ("Cole", GroupPart::Hunter)],
    );
    let (note, warns) = escort_note(&leeches).unwrap();
    assert!(warns && note.contains("no escort"), "{note}");
    let hunters = group("g", &[("Cole", GroupPart::Hunter)]);
    assert_eq!(escort_note(&hunters), None, "hunters need none");
    assert_eq!(escort_note(&group("g", &[])), None);
    let one = group(
        "g",
        &[("Alys", GroupPart::Escort), ("Bran", GroupPart::Leech)],
    );
    assert_eq!(escort_note(&one), Some(("Alys leads".into(), false)));
    let two = group(
        "g",
        &[("Dain", GroupPart::Escort), ("Alys", GroupPart::Escort)],
    );
    let (note, warns) = escort_note(&two).unwrap();
    assert!(
        !warns && note.contains("Alys leads") && note.starts_with("2 escorts"),
        "{note}"
    );
}

/// Draw the fleet window over `v` once, table or compact, and hand back what it asked.
fn drawn(v: &FleetView, compact: bool) -> Actions {
    let egui = egui::Context::default();
    let mut form = AddForm::default();
    let mut asked = Actions::default();
    let mut out = egui.run_ui(Default::default(), |_| {
        asked = draw(&egui, v, compact, true, &mut form);
    });
    out.textures_delta.clear();
    asked
}

#[test]
fn the_grouped_fleet_draws_as_a_table_and_as_lines_and_asks_nothing_untouched() {
    let v = view();
    assert_eq!(drawn(&v, false).groups, None);
    assert_eq!(drawn(&v, true).groups, None);
    let demo = match Fleet::demo().source {
        Source::Demo(v) => v,
        Source::Live => unreachable!(),
    };
    assert_eq!(demo.groups, demo_groups());
    assert!(escort_note(&demo.groups.groups[1]).is_some_and(|(_, warns)| warns));
    assert_eq!(drawn(&demo, false).groups, None);
    assert_eq!(drawn(&demo, true).groups, None);
}

#[test]
fn regroup_asks_only_the_characters_in_no_group() {
    let v = view();
    let asked: Vec<&str> = free_rows(&v).map(|r| r.name.as_str()).collect();
    assert_eq!(
        asked,
        ["Cole", "Dain"],
        "a grouped one follows as its part says"
    );
}

#[test]
fn a_groups_jobs_are_ticked_off_from_every_job_and_kept_in_their_order() {
    let mut g = group("g", &[("Aaron", GroupPart::Escort)]);
    assert_eq!(jobs_label(&g), "jobs: his own");
    let all = ac_client::autoplay::job_titles();
    // The first untick, on his own list, leaves every other job.
    let left = jobs_with(&g, "gottamiannote4award", false);
    assert_eq!(left.len(), all.len() - 1);
    assert!(!left.iter().any(|q| q == "gottamiannote4award"));
    g.jobs = Some(vec!["olthoihunting6".into()]);
    let both = jobs_with(&g, "gottamiannote4award", true);
    assert_eq!(
        both,
        ["gottamiannote4award", "olthoihunting6"],
        "best first"
    );
    g.jobs = Some(Vec::new());
    assert_eq!(jobs_label(&g), "jobs: none");
}

#[test]
fn a_groups_fellowship_is_ticked_off_from_every_member_and_holds_nine() {
    let members = (0..11).map(|n| GroupMember {
        name: format!("M{n:02}"),
        ..Default::default()
    });
    let mut g = Group {
        members: members.collect(),
        ..Default::default()
    };
    assert_eq!(fellows_label(&g), "fellowship: best XP");
    // One taken out of the best XP share: every other member, nine at most.
    let left = fellows_with(&g, "M00", false);
    assert_eq!(left.len(), 9);
    assert!(!left.contains(&"M00".to_string()));
    g.fellows = Some(vec!["M03".into()]);
    assert_eq!(fellows_with(&g, "M01", true), ["M01", "M03"]);
    assert_eq!(fellows_label(&g), "fellowship: 1");
}
