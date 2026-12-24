use super::*;
use crate::autoplay::growth::needs::NeedKind;
use crate::autoplay::growth::town_run::Errand;
use crate::testkit::{a_counter, standing_at};

/// A run on its way to a counter at `at`, set off at `now`.
pub(crate) fn run_to(at: Vec2, now: Instant) -> Run {
    Run {
        vendor: "Shopkeeper Renald the Elder".into(),
        at,
        phase: Phase::Going,
        since: now,
        last_sell: None,
        town: at,
        stops: 1,
        sold: 0,
        reason: "carrying as much as it means to".into(),
        errand: Errand::Sell,
        visited: vec![at],
        walked_on: None,
        short_ends: 0,
        walking_up: false,
        calls: Vec::new(),
        for_quest: false,
        short_with: None,
        stocked: Vec::new(),
        looked_from: None,
    }
}

impl State {
    /// A town run under way, as `run`: for tests outside growth.
    pub(crate) fn set_run(&mut self, run: Run) {
        self.run = Some(run);
    }
}

pub(super) fn need(kind: NeedKind, want: u32) -> Need {
    Need {
        name: "x".into(),
        want,
        have: 0,
        keep: want,
        urgent: true,
        buyable: true,
        from: None,
        kind,
    }
}

#[test]
fn the_grow_row_is_a_row_of_the_table() {
    assert!(crate::steps::named(GROW_ROW).is_some());
}

#[test]
fn a_long_list_is_cut_short() {
    assert_eq!(a_few(&[]), "nothing");
    assert_eq!(a_few(&["Myrrh"]), "Myrrh");
    assert_eq!(a_few(&["a", "b", "c", "d"]), "a, b, c, d");
    assert_eq!(a_few(&["a", "b", "c", "d", "e"]), "a, b, c, d and 1 more");
}

#[test]
fn case_folds_without_allocating() {
    assert!(contains_fold("Prismatic Taper", "taper"));
    assert!(contains_fold("PRISMATIC TAPER", "prismatic"));
    assert!(!contains_fold("Lead Scarab", "taper"));
    assert!(!contains_fold("Tap", "taper"));
    assert!(!contains_fold("anything", ""));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_errand_whose_setting_is_turned_off_is_let_go() {
    // Nothing carries a run on with town runs turned off, nor a walk
    // to a ground with grounds off, so neither was ever let go. The
    // errand read as under way for the rest of the session.
    let holtburg = 0xA9B4_0019;
    let mut c = standing_at(holtburg, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 20;
    c.world.player_guid = Some(0x5000_0001);
    let now = Instant::now();
    let to = Vec2::new(32_500.0, 34_500.0);
    let growth = &mut c.autoplay.config.growth;
    growth.auto_xp = false;
    growth.town_runs = false;
    growth.hunt_grounds = false;
    c.autoplay.growth.run = Some(run_to(to, now));
    c.autoplay.growth.bound = Some((0xA9B2, to, "Drudge".into()));
    c.autoplay_grow(now);
    assert!(!c.autoplay.growth.town_run_under_way(), "the run was kept");
    assert_eq!(c.autoplay.growth.bound, None, "the walk was kept");
}

/// A run standing at Archmage Cindrue's counter, the Use just
/// gone out: the counter in view where the character stands, and
/// the run in `phase` there.
pub(super) fn a_run_at_cindrue(c: &mut Client, phase: Phase, now: Instant) -> u32 {
    let me = c.player.as_ref().unwrap().world_position();
    let cindrue = 0x7a9b_4033;
    a_counter(
        c,
        cindrue,
        "Archmage Cindrue",
        glam::Vec3::new(84.0, 7.1, 94.0),
    );
    let mut run = run_to(Vec2::new(me.x, me.y), now);
    run.vendor = "Archmage Cindrue".into();
    run.phase = phase;
    c.autoplay.growth.run = Some(run);
    cindrue
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_refusal_past_the_busy_asks_is_the_counters_own() {
    // Past the asks a busy refusal earns the run is on the ordinary
    // clock, but a later refusal was still kept, and the status
    // promised an ask "once the cast lands" that was never coming.
    let now = Instant::now();
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(0x5000_0001);
    let cindrue = 0x7a9b_4033;
    a_run_at_cindrue(
        &mut c,
        Phase::Opening {
            guid: cindrue,
            tries: 1,
            busy: None,
            asked_over: BUSY_ASKS,
        },
        now,
    );
    c.autoplay.growth.counter_said_busy(now);
    assert!(
        matches!(
            c.autoplay.growth.run.as_ref().unwrap().phase,
            Phase::Opening { busy: None, .. }
        ),
        "a refusal past the cap was kept"
    );
    let saying = c.town_run_view(now).unwrap().saying;
    assert!(
        saying.contains("waiting for"),
        "the status still promises an ask: {saying}"
    );
    // Under the cap it is heard.
    a_run_at_cindrue(
        &mut c,
        Phase::Opening {
            guid: cindrue,
            tries: 1,
            busy: None,
            asked_over: BUSY_ASKS - 1,
        },
        now,
    );
    c.autoplay.growth.counter_said_busy(now);
    assert!(matches!(
        c.autoplay.growth.run.as_ref().unwrap().phase,
        Phase::Opening { busy: Some(_), .. }
    ));
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn the_spells_cast_count_the_pack_once_however_much_of_the_world_is_known() {
    // Blargerton, 35 hours in: the pack was counted over every known object once a buff, each
    // second, and the frame went to it.
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.player_guid = Some(crate::testkit::ME);
    crate::testkit::as_a_war_mage(&mut c);
    let table = c.assets.spell_table().unwrap();
    c.world.stats.spells = (1..6_500).filter(|id| table.get(*id).is_some()).collect();
    for skill in 1..60 {
        crate::testkit::trained_in(&mut c, skill, 400);
    }
    for guid in 0x7000_0000..0x7000_0000 + 200_000u32 {
        let stray = ac_world::WorldObject {
            guid,
            ..Default::default()
        };
        c.world.objects.insert(guid, stray);
    }
    let from = Instant::now();
    assert!(!c.spells_cast().is_empty());
    let took = from.elapsed();
    assert!(
        took < std::time::Duration::from_millis(250),
        "took {took:?}"
    );
}

#[test]
fn the_spells_cast_are_kept_a_second_and_worked_out_again_when_one_is_learned() {
    let mut c = Client::offline(crate::testkit::no_data());
    c.world.stats.spells = vec![1];
    let first = c.spells_cast();
    let when = |c: &Client| {
        c.autoplay
            .spells_cast_memo
            .borrow()
            .as_ref()
            .map(|m| (m.0, m.1))
    };
    let kept = when(&c);
    assert_eq!(c.spells_cast(), first);
    assert_eq!(when(&c), kept, "worked out again within the second");
    c.world.stats.spells.push(2);
    c.spells_cast();
    assert_eq!(
        when(&c).map(|w| w.1),
        Some(2),
        "a spell learned was not noticed"
    );
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_ground_no_journey_reaches_is_skipped_at_once() {
    // Bound for a ground, the journey's last walk (up to the Tusker ledge, which no walk reaches)
    // is refused on its first frame: the ground is skipped on the next turn, with no walk clock.
    // A body that may not fly: one that may flies the walk (a_walk_with_no_way_is_flown_by_a_body_that_may_fly).
    let (mut c, ledge) = crate::testkit::under_the_ledge(20);
    c.movement_rules = crate::player::MovementRules::ServerSafe;
    let ground = ac_world::hunting::all()
        .iter()
        .find(|g| g.landblock != 0x5C49 && !g.is_dungeon())
        .expect("a ground on the surface");
    let lb = ground.landblock;
    c.autoplay.growth.bound = Some((lb, ground.at, ground.name.clone()));
    let trip = ac_world::trip::Trip {
        steps: vec![ac_world::trip::Step::Walk(ledge)],
        seconds: 5.0,
    };
    let goal = crate::Goal::At {
        place: ledge,
        within: 1.5,
    };
    c.start_trip(crate::Owner::Step("grow"), trip, goal);
    let now = Instant::now();
    let walked = c.walk_journey(now);
    assert!(
        matches!(walked, Some(crate::did::Did::Blocked(_))),
        "{walked:?}"
    );
    assert!(!c.traveling(), "the journey was not refused");
    c.autoplay.running = Some("grow");
    c.grow_hunt(now, &Growth::default());
    assert_eq!(c.autoplay.growth.bound, None, "still bound for it");
    assert!(c.autoplay.growth.skip.since(&lb).is_some(), "not skipped");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn an_escort_on_a_job_walks_to_no_ground_of_its_own() {
    // A tick the escort row gives the fight row is no tick for his own pursuit's ground: the two
    // rows would walk him back and forth.
    use crate::autoplay::team::escort::{EscortJob, JobStage};
    let mut c = standing_at(0xA9B4_0019, glam::Vec3::new(84.0, 7.1, 94.0));
    c.world.stats.level = 120;
    c.world.player_guid = Some(0x5000_0001);
    c.autoplay.config.enabled = true;
    c.autoplay.config.growth.town_runs = false;
    c.autoplay.config.growth.hunt_grounds = true;
    let me = c.my_position().expect("on its feet");
    let at = Vec2::new(me.x + 250.0, me.y);
    let lb = (((at.x / 192.0) as u32) << 8) | (at.y / 192.0) as u32;
    assert!(
        c.grow_travel(ac_world::Place::on_map(at), crate::travel::ARRIVE),
        "no way to the ground"
    );
    c.autoplay.growth.bound = Some((lb, at, "Drudge".into()));
    c.interrupt_travel("the escort row took the legs");
    let team = &mut c.autoplay.config.team;
    team.enabled = true;
    team.role = crate::autoplay::Role::Escort;
    c.autoplay.job = Some(EscortJob {
        quest: "gottamiannote4award".into(),
        squad: vec!["A".into()],
        stage: JobStage::Work,
    });
    let now = Instant::now();
    c.perceive(now);
    assert!(!c.plan_now(now).has_goal("grow"), "grow planned on a job");
    assert!(!c.traveling(), "he set off for his own ground");
    assert_eq!(
        c.autoplay.growth.bound, None,
        "the walk to his own ground was kept"
    );
}
