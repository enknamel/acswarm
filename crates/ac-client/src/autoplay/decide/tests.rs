use super::*;

/// The goals' names, in the plan's order.
fn goals(plan: &Plan) -> Vec<&'static str> {
    plan.goals.iter().map(|(s, _)| s.name).collect()
}

/// A free character with nothing about: every row at its place.
fn quiet() -> Facts {
    Facts {
        run: RunFacts {
            allowed: true,
            wanted: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn a_quiet_character_tries_every_goal_in_the_tables_order_less_what_has_nothing_to_do() {
    let plan = decide(&quiet());
    let order = goals(&plan);
    // No body, no mule, the escort not due: those rows are left out, not tried.
    for out in ["loot", "mule", "escort"] {
        assert!(!order.contains(&out), "{out} planned: {order:?}");
    }
    assert_eq!(order.first(), Some(&"catch up"));
    assert_eq!(order.last(), Some(&"grow"));
    assert!(plan.reflexes.iter().any(|s| s.name == "survive"));
}

#[test]
fn a_mule_standing_to_be_given_things_keeps_only_staying_alive() {
    let plan = decide(&Facts {
        mule_holding: true,
        ..quiet()
    });
    let reflexes: Vec<_> = plan.reflexes.iter().map(|s| s.name).collect();
    assert_eq!(reflexes, ["survive", "recover"]);
    assert!(plan.goals.is_empty());
    assert!(plan.held.is_some());
}

#[test]
fn no_goal_is_tried_under_the_players_hand_or_in_the_air() {
    for facts in [
        Facts {
            hand_on_keys: true,
            ..quiet()
        },
        Facts {
            aloft: true,
            ..quiet()
        },
    ] {
        let plan = decide(&facts);
        assert!(plan.goals.is_empty(), "{:?}", goals(&plan));
        assert!(plan.reflexes.len() > 2, "the reflexes run still");
    }
}

#[test]
fn an_escort_leading_his_squad_tries_only_his_stages_rows() {
    let plan = decide(&Facts {
        duty: Duty::EscortLeading,
        escort_due: true,
        ..quiet()
    });
    assert_eq!(goals(&plan), ["team", "escort", "buffs"]);
}

#[test]
fn an_escort_parked_for_his_town_run_has_it_over_the_walk_to_the_stone() {
    // Live (2026-11-30): out of tapers at the Master Mage he walked for the stone 4 km off and
    // the run never had a tick. Parked for an urgent supply the escort is not due: free.
    let plan = decide(&Facts {
        duty: Duty::Free,
        escort_due: false,
        ..quiet()
    });
    let order = goals(&plan);
    assert!(order.contains(&"town run") && !order.contains(&"escort"));
}

#[test]
fn a_body_about_to_rot_comes_before_everything_but_the_reflexes() {
    let plan = decide(&Facts {
        bodies: vec![(Duration::from_secs(10), false)],
        ..quiet()
    });
    assert_eq!(goals(&plan).first(), Some(&"loot"));
}

#[test]
fn a_town_run_under_way_holds_the_legs_from_exploring_and_grow() {
    let plan = decide(&Facts {
        run: RunFacts {
            allowed: true,
            under_way: true,
            ..Default::default()
        },
        ..quiet()
    });
    let order = goals(&plan);
    assert!(order.contains(&"town run"));
    assert!(!order.contains(&"explore"), "a room takes the run's tick");
    assert!(!order.contains(&"grow"), "a run holds the legs");
}

#[test]
fn a_walk_back_to_the_area_goes_on_under_blows() {
    // Hit on the walk into the Tusker Lacuna, the row was left out, its journey cancelled, and
    // with no road everything about was fought (2026-12-17); a pet is summoned to no road either.
    let hit = FightFacts {
        under_attack: true,
        in_a_fight: true,
        ..Default::default()
    };
    let plan = decide(&Facts {
        fight: FightFacts {
            on_road: true,
            ..hit
        },
        ..quiet()
    });
    assert!(plan.has_goal("keep to the area"), "{:?}", goals(&plan));
    assert!(!plan.has_goal("summon"), "{:?}", goals(&plan));
    // Stood off any road it is fought where it stands.
    let plan = decide(&Facts {
        fight: hit,
        ..quiet()
    });
    assert!(!plan.has_goal("keep to the area"));
    assert!(plan.has_goal("summon"));
}

#[test]
fn a_town_run_that_may_not_happen_is_never_tried() {
    let plan = decide(&Facts {
        run: RunFacts::default(),
        ..quiet()
    });
    assert!(!plan.has_goal("town run"));
}

#[test]
fn a_fight_to_walk_to_waits_behind_a_body_at_rest() {
    let plan = decide(&Facts {
        bodies: vec![(crate::autoplay::CORPSE_LIFE, false)],
        fight: FightFacts {
            nearest: Some(40.0),
            ..Default::default()
        },
        ..quiet()
    });
    let order = goals(&plan);
    let at = |n: &str| order.iter().position(|o| *o == n).expect(n);
    assert!(at("loot") < at("fight"), "{order:?}");
}

#[test]
#[ignore = "needs AC_DATA_DIR"]
fn a_squad_members_supplies_are_counted_every_tick_with_no_town_run_row_to_count_them() {
    // Only the town run row counted supplies, and a duty that leaves it out left the count stale:
    // on a job the tapers ran out unseen (2026-11-30).
    let now = Instant::now();
    let mut c =
        crate::testkit::standing_in_the_field(120, 0xA9B4_0019, glam::Vec3::new(84.0, 84.0, 94.0));
    crate::testkit::with_a_pack(&mut c, 20);
    crate::testkit::with_a_buy_list(&mut c, &[("Prismatic Taper", 1000, 200)]);
    crate::testkit::thing_in_the_pack(&mut c, 0x8000_0040, "Prismatic Taper", 2);
    c.autoplay.config.enabled = true;
    c.autoplay.config.growth.town_runs = false;
    assert!(c.supplies_seen(now).is_none());
    c.tick_autoplay(now);
    let (_, lines) = c.supplies_seen(now).expect("counted on the tick");
    assert!(lines.iter().any(|l| l.urgent), "{lines:?}");
}

#[test]
fn a_town_run_with_nothing_due_is_never_tried() {
    // The run's own holds (the waits between runs, a quest under way, the party's mode) are the
    // decider's fact: a run row tried only to say it is held took ticks for nothing.
    let plan = decide(&Facts {
        run: RunFacts {
            allowed: true,
            wanted: false,
            ..Default::default()
        },
        ..quiet()
    });
    assert!(!plan.has_goal("town run"));
}

#[test]
fn a_recovery_from_a_death_holds_every_goal_but_the_row_its_step_needs() {
    // Recovery called the buff, vitals and loot rows itself; the plan runs them now, whatever
    // the duty, and nothing else meanwhile.
    let rebuff = decide(&Facts {
        recovery: RecoveryNeed::Buffs,
        duty: Duty::MemberFollowing,
        ..quiet()
    });
    assert_eq!(goals(&rebuff), ["buffs"]);
    let empty = decide(&Facts {
        recovery: RecoveryNeed::Empty,
        duty: Duty::MemberFollowing,
        ..quiet()
    });
    assert_eq!(goals(&empty), ["loot"]);
    // Walking back with a buff down: the urgent pass goes ahead of the recovery's reflex.
    let back = decide(&Facts {
        recovery: RecoveryNeed::TravelUnbuffed,
        ..quiet()
    });
    let reflexes: Vec<_> = back.reflexes.iter().map(|s| s.name).collect();
    let at = |n: &str| reflexes.iter().position(|r| *r == n).expect(n);
    assert!(at("urgent buffs") < at("recover"), "{reflexes:?}");
    let own = decide(&quiet());
    let reflexes: Vec<_> = own.reflexes.iter().map(|s| s.name).collect();
    let at = |n: &str| reflexes.iter().position(|r| *r == n).expect(n);
    assert!(at("recover") < at("urgent buffs"), "{reflexes:?}");
}
