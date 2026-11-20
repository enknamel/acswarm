//! The search against exhaustive enumeration on small random instances (design §10, T20), and a
//! timed run at a realistic size (T22, ignored).

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ac_suit::cut::{cut_coverage, reach_shapes};
use ac_suit::{
    build_suits, Brief, Gear, Rating, RatingGoal, SetGoal, Slots, SpellFact, SpellFacts, SpellGoal,
    Wearer,
};

/// A small fixed-seed generator, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Armour shapes from the world database (design §2.3): (ValidLocations, coverage).
const SHAPES: &[(u32, u32)] = &[
    (0x200, 0x400),
    (0x400, 0x800),
    (0x6400, 0xB00),
    (0x1800, 0x3000),
    (0x800, 0x1000),
    (0x1000, 0x2000),
    (0x1A00, 0x3400),
    (0x4000, 0x200),
    (0x2000, 0x100),
    (0x6000, 0x300),
];
const RING: u32 = 0xC_0000;
const SET: u32 = 7;

fn facts() -> SpellFacts {
    let mut facts = SpellFacts::default();
    for category in 1..=4u32 {
        for (tier, power) in [5u32, 15, 25, 35].into_iter().enumerate() {
            facts.spells.insert(
                category * 10 + tier as u32,
                SpellFact {
                    category,
                    power,
                    on_wearer: true,
                },
            );
        }
    }
    // Two pieces of the set grant category 4 at legendary.
    facts.sets.insert(SET, vec![(2, vec![43])]);
    facts
}

fn wearer() -> Wearer {
    Wearer {
        holder: "me".into(),
        level: 275,
        ..Wearer::default()
    }
}

fn random_gear(rng: &mut Rng, n: usize) -> Vec<Gear> {
    (0..n)
        .map(|i| {
            let spells: Vec<u32> = (0..rng.below(3))
                .map(|_| (1 + rng.below(4) as u32) * 10 + rng.below(4) as u32)
                .collect();
            let mut g = Gear {
                guid: i as u32,
                name: format!("g{i}"),
                holder: if rng.below(4) == 0 { "alt" } else { "me" }.into(),
                spells,
                loot: rng.below(3) != 0,
                appraised: true,
                ..Gear::default()
            };
            if rng.below(4) == 0 {
                g.item_type = 8;
                g.valid_locations = RING;
            } else {
                let (valid, coverage) = SHAPES[rng.below(SHAPES.len() as u64) as usize];
                g.item_type = 2;
                g.valid_locations = valid;
                g.coverage = coverage;
                g.armor_level = 100 * (1 + rng.below(5) as u32);
            }
            if rng.below(3) == 0 {
                g.ratings = vec![(Rating::Damage, 1 + rng.below(3) as i32)];
            }
            if rng.below(4) == 0 {
                g.set = SET;
                g.set_weight = 1;
            }
            g
        })
        .collect()
}

fn random_brief(rng: &mut Rng) -> Brief {
    let mut brief = Brief::default();
    for _ in 0..rng.below(3) {
        brief.spells.push(SpellGoal {
            category: 1 + rng.below(4) as u32,
            power: [5, 15, 25, 35][rng.below(4) as usize],
        });
    }
    if rng.below(2) == 0 {
        brief.ratings.push(RatingGoal {
            rating: Rating::Damage,
            min: 1 + rng.below(5) as i32,
        });
    }
    if rng.below(4) == 0 {
        brief.sets.push(SetGoal {
            set: SET,
            count: 1 + rng.below(2) as u32,
        });
    }
    brief.choices.tailoring = rng.below(4) != 0;
    brief.choices.alternatives = 1;
    brief
}

/// Every way to wear `g`: (slots, cuts).
fn ways(g: &Gear, tailoring: bool) -> Vec<(u64, u32)> {
    if g.coverage == 0 {
        return vec![(Slots::FINGER_LEFT.0, 0), (Slots::FINGER_RIGHT.0, 0)];
    }
    let mut out = vec![(g.coverage as u64, 0)];
    if tailoring && g.loot {
        for (shape, cuts) in reach_shapes(g.valid_locations) {
            out.push((cut_coverage(shape).0, cuts.len() as u32));
        }
    }
    out
}

/// The best score (armour, -steps, -gives) over every suit, by enumeration; `None` for no suit.
fn exhaustive(gear: &[Gear], brief: &Brief, facts: &SpellFacts) -> Option<(u32, i64, i64)> {
    let options: Vec<Vec<(u64, u32)>> = gear
        .iter()
        .map(|g| ways(g, brief.choices.tailoring))
        .collect();
    let mut pick = vec![0usize; gear.len()];
    let mut best = None;
    loop {
        let mut used = 0u64;
        let mut fine = true;
        let (mut armor, mut steps, mut gives) = (0u32, 0i64, 0i64);
        let (mut damage, mut count) = (0i32, 0u32);
        let mut spells: Vec<u32> = Vec::new();
        for (i, &p) in pick.iter().enumerate() {
            if p == 0 {
                continue;
            }
            let (occ, cuts) = options[i][p - 1];
            if used & occ != 0 {
                fine = false;
                break;
            }
            used |= occ;
            let g = &gear[i];
            armor += g.armor_level * (occ & Slots::OUTER.0).count_ones();
            steps += cuts as i64;
            gives += i64::from(g.holder != "me");
            damage += g.ratings.iter().map(|r| r.1).sum::<i32>();
            count += u32::from(g.set == SET);
            spells.extend(&g.spells);
        }
        if fine {
            spells.extend(facts.set_spells(SET, count));
            let meets = brief
                .spells
                .iter()
                .all(|&goal| spells.iter().any(|&s| facts.meets_goal(s, goal)))
                && brief.ratings.iter().all(|r| damage >= r.min)
                && brief.sets.iter().all(|s| count >= s.count);
            let score = (armor, -steps, -gives);
            if meets && best.is_none_or(|b| score > b) {
                best = Some(score);
            }
        }
        let mut at = 0;
        loop {
            if at == pick.len() {
                return best;
            }
            pick[at] += 1;
            if pick[at] <= options[at].len() {
                break;
            }
            pick[at] = 0;
            at += 1;
        }
    }
}

#[test]
fn t20_the_search_agrees_with_enumeration() {
    let facts = facts();
    let mut rng = Rng(0x5eed_1234_abcd);
    for round in 0..400 {
        let n = 1 + rng.below(7) as usize;
        let gear = random_gear(&mut rng, n);
        let brief = random_brief(&mut rng);
        let answer = build_suits(&gear, &wearer(), &facts, &brief, &AtomicBool::new(false));
        assert!(answer.proven, "round {round}");
        let expected = exhaustive(&gear, &brief, &facts);
        let got = answer
            .suits
            .first()
            .map(|s| (s.armor, -(s.steps as i64), -(s.gives as i64)));
        assert_eq!(got, expected, "round {round}: {brief:?}\n{gear:#?}");
        if expected.is_none() {
            assert!(!answer.blocking.is_empty(), "round {round}");
        }
    }
}

/// Times one brief over 3000 synthetic gears and prints what came of it.
fn time_brief(power: u32, extra: Option<SpellGoal>) {
    let mut facts = facts();
    for category in 5..=40u32 {
        for (tier, power) in [5u32, 15, 25, 35].into_iter().enumerate() {
            facts.spells.insert(
                category * 10 + tier as u32,
                SpellFact {
                    category,
                    power,
                    on_wearer: true,
                },
            );
        }
    }
    let mut rng = Rng(0xfeed_beef_0042);
    let mut gear = random_gear(&mut rng, 3000);
    for g in &mut gear {
        g.spells = (0..rng.below(4))
            .map(|_| (1 + rng.below(40) as u32) * 10 + rng.below(4) as u32)
            .collect();
    }
    let mut brief = Brief::default();
    for category in [1, 2, 3, 5, 6, 7, 8, 9, 10, 11] {
        brief.spells.push(SpellGoal { category, power });
    }
    brief.spells.extend(extra);
    brief.ratings.push(RatingGoal {
        rating: Rating::Damage,
        min: 6,
    });
    brief.sets.push(SetGoal { set: SET, count: 2 });
    let start = Instant::now();
    let answer = build_suits(&gear, &wearer(), &facts, &brief, &AtomicBool::new(false));
    println!(
        "power {power}: {} suits, proven {}, {} nodes, {:?}, armour {:?}, blocking {:?}",
        answer.suits.len(),
        answer.proven,
        answer.nodes,
        start.elapsed(),
        answer.suits.first().map(|s| s.armor),
        answer.blocking
    );
    assert!(!answer.suits.is_empty() || !answer.blocking.is_empty());
}

#[test]
#[ignore = "timed: a realistic size"]
fn t22_three_thousand_gears_and_twelve_requirements() {
    time_brief(25, None);
    time_brief(35, None);
    time_brief(
        25,
        Some(SpellGoal {
            category: 99,
            power: 35,
        }),
    );
}
