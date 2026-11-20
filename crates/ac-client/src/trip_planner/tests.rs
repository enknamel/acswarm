use super::*;
use glam::Vec3;

/// A spot `x`, `y` metres into Holtburg's landblock (0xA9B4), on the map.
fn outdoors(x: f32, y: f32) -> Place {
    Place {
        at: ac_world::landblock_origin(0xA9B4_0001) + Vec3::new(x, y, 0.0),
        cell: 0xA9B4_0001,
    }
}

/// Ask until the planner threads answer, at most `secs`.
fn answered(p: &TripPlanner, q: &TripAsk<'_>, secs: u64) -> Option<Option<Trip>> {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if let Ok(t) = p.ask(q) {
            return Some(t);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
fn a_journey_asked_off_the_frame_is_working_then_answered_as_planned_in_place() {
    let prefs = [Prefs::default()];
    let q = TripAsk::bare(outdoors(10.0, 10.0), outdoors(60.0, 10.0), 20, &[], &prefs);
    let p = TripPlanner::default();
    assert_eq!(
        p.ask(&q),
        Err(Working),
        "sent to a planner thread, not planned here"
    );
    let routing = p.routing(Instant::now()).expect("one plan under way");
    assert_eq!(routing.plans, 1);
    let trip = answered(&p, &q, 10).expect("answered within 10 s");
    assert_eq!(trip, q.plan(), "the same plan as made in place");
    assert_eq!(
        p.ask(&q),
        Ok(q.plan()),
        "kept: asked again, answered at once"
    );
    p.tick();
    assert_eq!(
        p.routing(Instant::now()),
        None,
        "nothing under way once answered"
    );
}

#[test]
fn an_answer_is_shared_near_where_it_was_asked_and_not_far_from_it() {
    let prefs = [Prefs::default()];
    let goal = outdoors(500.0, 10.0);
    let here = TripAsk::bare(outdoors(10.0, 10.0), goal, 20, &[], &prefs);
    let near = TripAsk::bare(outdoors(12.0, 11.0), goal, 20, &[], &prefs);
    let far = TripAsk::bare(outdoors(150.0, 10.0), goal, 20, &[], &prefs);
    assert_eq!(here.key(), near.key(), "two metres off: the same question");
    assert_ne!(here.key(), far.key(), "140 m off: planned again from there");
    let mut p = TripPlanner::default();
    p.plan_in_place(true);
    assert!(
        p.ask(&here).is_ok() && p.ask(&far).is_ok(),
        "in place, answered at once"
    );
}

#[test]
fn routing_is_said_in_words_with_its_plans_and_seconds() {
    let r = Routing {
        plans: 3,
        for_secs: 4.7,
    };
    assert_eq!(r.words(), "routing 3 (4 s)");
}
