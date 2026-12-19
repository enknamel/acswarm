use super::*;
use crate::Settings;
use ac_client::autoplay::{Group, GroupMember, GroupPart, Role, SquadIdle};
use ac_client::testkit;

/// A scratch file of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("acswarm-groups-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join(FILE_NAME)
}

fn one_group(members: &[(&str, GroupPart)]) -> Groups {
    Groups {
        groups: vec![Group {
            name: "olthoi".into(),
            members: (members.iter())
                .map(|(name, part)| GroupMember {
                    name: name.to_string(),
                    part: *part,
                })
                .collect(),
            leeches: SquadIdle::WaitInTown,
            jobs: None,
            fellows: None,
        }],
    }
}

/// One frame of `p` for `client` at `now` over `board`: its tick, then its turn in the windows.
fn frame_on(
    p: &mut GroupStore,
    board: &mut Blackboard,
    client: &mut ac_client::Client,
    now: Instant,
) {
    let mut settings = Settings::new();
    let mut icons = crate::IconCache::default();
    let mut cx = Ctx {
        clients: vec![client],
        index: 0,
        board,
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
    p.tick(&mut cx);
    p.ui(&mut cx, &egui::Context::default());
}

fn frame(p: &mut GroupStore, client: &mut ac_client::Client, now: Instant) {
    frame_on(p, &mut Blackboard::default(), client, now);
}

#[test]
fn the_groups_file_goes_out_and_comes_back() {
    let path = scratch("file");
    assert_eq!(load_at(&path).unwrap(), Groups::default(), "no file: none");
    let groups = one_group(&[("Alys", GroupPart::Escort), ("Bran", GroupPart::Leech)]);
    save_at(&path, &groups).unwrap();
    assert_eq!(load_at(&path).unwrap(), groups);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"WaitInTown\"") && text.contains("\"Leech\""));
    // One written by hand is tidied as it is read: a character sits once.
    std::fs::write(
        &path,
        r#"{"groups":[{"name":"a","members":[{"name":"Alys","part":"Escort"}]},
                      {"name":"a","members":[{"name":"alys","part":"Leech"}]}]}"#,
    )
    .unwrap();
    let read = load_at(&path).unwrap();
    assert_eq!(read.groups[1].name, "group 2");
    assert!(read.groups[1].members.is_empty());
    std::fs::write(&path, "not json").unwrap();
    assert!(load_at(&path).is_err());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_session_is_seated_from_the_file_and_again_when_the_file_changes() {
    let path = scratch("seat");
    save_at(&path, &one_group(&[("Bran", GroupPart::Leech)])).unwrap();
    let mut p = GroupStore::at(path.clone());
    let mut bran = testkit::offline_client();
    let own = bran.autoplay.config.team.clone();
    assert!(!own.enabled);
    let t0 = Instant::now();
    // Not in the world yet: nobody to seat.
    frame(&mut p, &mut bran, t0);
    assert_eq!(bran.group_seat(), None);
    bran.world.stats.name = "Bran".into();
    frame(&mut p, &mut bran, t0);
    let team = &bran.autoplay.config.team;
    assert!(team.enabled && team.follow && !team.lead, "a leech's");
    assert_eq!(bran.group_seat().map(|s| s.group.as_str()), Some("olthoi"));

    // Another process's window makes him the escort: read within the second, not before.
    save_at(&path, &one_group(&[("Bran", GroupPart::Escort)])).unwrap();
    frame(&mut p, &mut bran, t0 + Duration::from_millis(100));
    assert_eq!(
        bran.autoplay.config.team.role,
        Role::Fighter,
        "not looked at yet"
    );
    frame(&mut p, &mut bran, t0 + CHECK_EVERY);
    let team = &bran.autoplay.config.team;
    assert!(team.lead && team.role == Role::Escort);
    assert_eq!(team.while_hunting, SquadIdle::WaitInTown);

    // A file that will not parse leaves him seated as he was.
    std::fs::write(&path, "{").unwrap();
    frame(&mut p, &mut bran, t0 + 2 * CHECK_EVERY);
    assert_eq!(bran.autoplay.config.team.role, Role::Escort);

    // Out of every group: his own settings again.
    save_at(&path, &Groups::default()).unwrap();
    frame(&mut p, &mut bran, t0 + 3 * CHECK_EVERY);
    assert_eq!(bran.group_seat(), None);
    assert_eq!(bran.autoplay.config.team, own);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn an_edit_asked_on_the_board_is_written_at_once_and_seats_the_session_next_tick() {
    let path = scratch("edit");
    let mut p = GroupStore::at(path.clone());
    let mut board = Blackboard::default();
    let mut alys = testkit::offline_client();
    alys.world.stats.name = "Alys".into();
    let now = Instant::now();
    frame_on(&mut p, &mut board, &mut alys, now);
    assert_eq!(alys.group_seat(), None);
    assert_eq!(listed(&board), Groups::default());

    // A window asks: a nameless group, as the fleet's "new group" makes one.
    let mut edited = Groups {
        groups: vec![Group::default()],
    };
    edited.place(0, "Alys", GroupPart::Escort);
    ask_edit(&mut board, &edited);
    // With no session at all the edit is still kept, before the next frame is drawn.
    let (mut settings, mut icons) = (Settings::new(), crate::IconCache::default());
    let mut cx = Ctx {
        clients: Vec::new(),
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
    p.ui(&mut cx, &egui::Context::default());
    let kept = load_at(&path).unwrap();
    assert_eq!(kept.groups[0].name, "group 1", "named as it is kept");
    assert_eq!(listed(&board), kept, "what the windows draw next frame");
    assert!(board.get(EDIT_KEY).is_none_or(|v| v.is_null()), "taken");
    // Its own write is not read back as another's.
    assert_eq!(p.written, crate::lobby::store::changed_at(&path));

    // The running session takes its seat on its next tick, the same second, with no restart.
    frame_on(&mut p, &mut board, &mut alys, now);
    let team = &alys.autoplay.config.team;
    assert!(team.enabled && team.lead && team.role == Role::Escort);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_seated_session_says_its_group_on_the_board() {
    let mut c = testkit::standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.name = "Bran".into();
    assert_eq!(crate::team::describe(&c, 0).unwrap().group, "");
    c.take_seat(one_group(&[("Bran", GroupPart::Leech)]).seat_of("Bran"));
    let said = crate::team::describe(&c, 0).unwrap();
    assert_eq!(said.group, "olthoi");
    assert!(said.following && !said.leads);
}
