//! The decider (docs/decider.md): what a character does this tick is decided here, once, from
//! the tick's facts alone. The rows of `steps::STEPS` only carry out what the plan lists; none
//! asks another row's state to decide whether it may act.

use std::time::{Duration, Instant};

use super::intent::Duty;
use crate::steps::{Layer, Step, STEPS};
use crate::Client;

/// What every decision this tick reads, gathered once before any row runs (`Client::gather_facts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// What its intent lets it do now (docs/squad-design.md section 12).
    pub duty: Duty,
    /// A mule standing to be given things: nothing but staying alive runs (`is_mule_holding`).
    pub mule_holding: bool,
    /// The player's hand on the movement keys: no goal sets a walk off under it.
    pub hand_on_keys: bool,
    /// Airborne or crossing a trap: nothing is planned from the air (docs/movement-plan.md).
    pub aloft: bool,
    /// The bodies the looting would go to (`Client::corpse_for_us`), each its life left and
    /// whether it is opened between casts (`Client::can_open_under_blows`).
    pub bodies: Vec<(Duration, bool)>,
    /// The fight as the goals weigh it.
    pub fight: FightFacts,
    /// The escort's job has him going or standing (`Client::escort_due`).
    pub escort_due: bool,
    /// The town run as the goals weigh it.
    pub run: RunFacts,
    /// A mule to load or fetch from.
    pub mule: MuleFacts,
}

/// The fight's facts: what `worth_fighting` read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FightFacts {
    /// Swung or cast at something alive (`is_fight_joined`).
    pub joined: bool,
    /// Something hit us lately (`under_attack`).
    pub under_attack: bool,
    /// Told to finish what it kills, and one of its bodies waits (`waits_for_a_corpse`).
    pub waits_for_corpse: bool,
    /// Metres to the nearest creature it would fight (`Autoplay.nearest_fight`).
    pub nearest: Option<f32>,
}

/// The town run's facts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunFacts {
    /// Town runs may happen at all: switched on, by hand at the panel, or a quest's call; never
    /// to sell or restock for a squad member let go to its errand, nor while a mule is loaded.
    pub allowed: bool,
    /// A run is under way (`town_run_under_way`).
    pub under_way: bool,
    /// The creature in hand is finished first (`fight_in_hand`).
    pub fight_in_hand: bool,
}

/// The mule row's facts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MuleFacts {
    /// Its host has said where to meet, or a fetch waits.
    pub wanted: bool,
    /// The meeting's journey is the mule row's.
    pub under_way: bool,
    /// The creature in hand is finished first.
    pub fight_in_hand: bool,
}

/// What the decider says this tick: the rows to try, in order; the first that acts has the tick.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The reflexes, in table order, ahead of everything.
    pub reflexes: Vec<&'static Step>,
    /// The goals the intent allows now, most pressing first, each with its rank.
    pub goals: Vec<(&'static Step, f32)>,
    /// Why no goal is tried at all, when none is.
    pub held: Option<&'static str>,
}

impl Plan {
    /// Whether the goal row called `name` is in the plan.
    pub fn has_goal(&self, name: &str) -> bool {
        self.goals.iter().any(|(s, _)| s.name == name)
    }

    /// The goals' names and ranks, for the log and the panel.
    pub fn ranking(&self) -> Vec<(&'static str, f32)> {
        self.goals.iter().map(|(s, r)| (s.name, *r)).collect()
    }
}

// The stage tables (docs/squad-design.md section 12): the goal rows each duty lets act.

/// The goal rows an escort may run leading his squad: gathering, on the road, fetching, halted
/// (docs/squad-design.md 12.2); his journey is the intent's, never resumed by another row.
const ESCORT_LEADING: &[&str] = &["escort", "team", "buffs"];
/// The goal rows an escort may run standing idle at his stage's place: the fight row, of what
/// attacks him only (`is_escort_standing`).
const ESCORT_STANDING: &[&str] = &["escort", "fight", "team", "buffs"];
/// The goal rows an escort may run on the errand's landblock, clearing it or standing by it.
const ESCORT_AT_ERRAND: &[&str] = &["escort", "fight", "summon", "loot", "team", "buffs"];
/// The goal rows a squad member may run standing at the stone, parked or halted (12.3): the follow
/// rows stand it there, and a town run between jobs when needed.
const MEMBER_STANDING: &[&str] = &[
    "catch up",
    "follow",
    "team",
    "buffs",
    "read scrolls",
    "town run",
];
/// The goal rows a squad member may run waiting, following or hovering; the follow rows do each.
const MEMBER_FOLLOWING: &[&str] = &["catch up", "follow", "team", "buffs"];
/// The goal rows a squad member may run at a hunt errand: it loots the bodies he opens.
const MEMBER_AT_HUNT: &[&str] = &["catch up", "follow", "loot", "team", "buffs"];
/// The goal rows a squad member may run let go to its own errand: its pursuit (`grow`) and the
/// giver's call (`town run`) do it; a visit to a giver, no row's, is resumed after a corpse.
const MEMBER_ON_ERRAND: &[&str] = &[
    "catch up",
    "follow",
    "loot",
    "grow",
    "town run",
    "resume the journey",
    "team",
    "buffs",
];

impl Duty {
    /// The goal rows this duty lets act, `None` for every one.
    pub fn rows(self) -> Option<&'static [&'static str]> {
        match self {
            Duty::Free => None,
            Duty::EscortLeading => Some(ESCORT_LEADING),
            Duty::EscortStanding => Some(ESCORT_STANDING),
            Duty::EscortAtErrand => Some(ESCORT_AT_ERRAND),
            Duty::MemberStanding => Some(MEMBER_STANDING),
            Duty::MemberFollowing => Some(MEMBER_FOLLOWING),
            Duty::MemberAtHunt => Some(MEMBER_AT_HUNT),
            Duty::MemberOnErrand => Some(MEMBER_ON_ERRAND),
        }
    }

    /// Whether the goal row called `row` may act under this duty.
    pub fn allows(self, row: &str) -> bool {
        self.rows().is_none_or(|rows| rows.contains(&row))
    }
}

/// The plan for `facts`: a pure function, so a test runs it with no client, clock or server.
pub fn decide(facts: &Facts) -> Plan {
    let reflexes: Vec<&'static Step> = STEPS
        .iter()
        .filter(|s| s.layer == Layer::Reflex)
        .filter(|s| !facts.mule_holding || super::mule::MULE_REFLEXES.contains(&s.name))
        .collect();
    let held = if facts.mule_holding {
        Some("a mule holds what it is given")
    } else if facts.hand_on_keys {
        Some("the player is steering")
    } else if facts.aloft {
        Some("in the air")
    } else {
        None
    };
    if held.is_some() {
        return Plan {
            reflexes,
            goals: Vec::new(),
            held,
        };
    }
    let mut goals: Vec<(usize, &'static Step, f32)> = STEPS
        .iter()
        .enumerate()
        .filter(|(_, s)| s.layer == Layer::Goal && facts.duty.allows(s.name))
        .map(|(place, s)| (place, s, rank(s, facts)))
        .filter(|(.., r)| *r > 0.0)
        .collect();
    // Most pressing first; a tie keeps the table's order.
    goals.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    Plan {
        reflexes,
        goals: goals.into_iter().map(|(_, s, r)| (s, r)).collect(),
        held: None,
    }
}

/// How pressing the goal `step` is: its place in the table unless a rule below says otherwise;
/// nothing (left out) at zero or below.
fn rank(step: &Step, f: &Facts) -> f32 {
    let said = match step.name {
        "loot" => loot_rank(&f.bodies),
        "escort" => {
            if f.escort_due {
                UNDECIDED
            } else {
                0.0
            }
        }
        "town run" => run_rank(f),
        "mule" => mule_rank(&f.mule),
        "summon" | "fight" => fight_rank(&f.fight),
        _ => UNDECIDED,
    };
    if said == UNDECIDED {
        step.base
    } else {
        said.max(0.0)
    }
}

/// What a rule returns when it leaves the goal its place in the table.
pub(crate) const UNDECIDED: f32 = f32::NEG_INFINITY;

/// Looting: nothing with no body; more the older the oldest is and the more wait; over the fight
/// in hand for one opened between casts.
pub(crate) fn loot_rank(bodies: &[(Duration, bool)]) -> f32 {
    let worth = worth_of_bodies(bodies.iter().map(|b| b.0));
    if bodies.iter().any(|b| b.1) {
        worth.max(LOOT_UNDER_BLOWS)
    } else {
        worth
    }
}

/// Fighting: its place with a fight joined, hit, or one in reach; under a body at rest with a
/// body owed or the nearest fight to walk to.
fn fight_rank(f: &FightFacts) -> f32 {
    if f.joined || f.under_attack {
        return UNDECIDED;
    }
    fight_worth(false, f.waits_for_corpse, f.nearest.unwrap_or(f32::MAX))
}

/// The same judgement with the world left out, so it can be argued about on its own.
///
/// Every one of the three arguments has been got wrong in a live run: `engaged` read from a
/// target that had already died, which sent the character past the body it had just made;
/// `owes_a_body` not read at all, so bodies piled up; and `nearest` not read at all, so a fight
/// across the room outranked loot at the character's feet.
pub(crate) fn fight_worth(engaged: bool, owes_a_body: bool, nearest: f32) -> f32 {
    if engaged {
        return UNDECIDED;
    }
    if owes_a_body || nearest > IN_REACH_OF_A_FIGHT {
        WALK_TO_A_FIGHT
    } else {
        UNDECIDED
    }
}

/// A town run: one under way its place, hit or not; a new one nothing in a fight, just under
/// looting while bodies of ours wait, and its place otherwise; the row says whether one is due.
fn run_rank(f: &Facts) -> f32 {
    if !f.run.allowed {
        return 0.0;
    }
    if f.run.under_way {
        return RUN_UNDER_WAY;
    }
    if f.run.fight_in_hand {
        return 0.0;
    }
    town_run_worth(loot_rank(&f.bodies))
}

/// A new run with `loot` what looting is ranked this tick: just under it, never over its place.
pub(crate) fn town_run_worth(loot: f32) -> f32 {
    if loot > 0.0 {
        (loot - 1.0).min(TOWN_RUN)
    } else {
        UNDECIDED
    }
}

/// Loading a mule: set off once its host says where it stands; under way, carried on as a run is.
fn mule_rank(m: &MuleFacts) -> f32 {
    if !m.wanted {
        return 0.0;
    }
    if m.under_way {
        return RUN_UNDER_WAY;
    }
    if m.fight_in_hand {
        return 0.0;
    }
    TOWN_RUN - 1.0
}

/// What looting is worth with bodies waiting that each have `left` of their lives: nothing with
/// none, and otherwise more the older the oldest is and the more of them there are.
pub(crate) fn worth_of_bodies(left: impl Iterator<Item = Duration>) -> f32 {
    use crate::autoplay::{CORPSE_LIFE, CORPSE_URGENT};
    let mut best: Option<Duration> = None;
    let mut waiting = 0usize;
    for l in left {
        best = Some(best.map_or(l, |b| b.min(l)));
        waiting += 1;
    }
    let Some(left) = best else {
        return 0.0;
    };
    if left <= CORPSE_URGENT {
        // About to go: there is no second chance at it, and the fight will still be there.
        return WORTH_A_LOT;
    }
    // A character that only breaks off for a corpse about to rot never goes back for the older
    // ones: in a busy dungeon there is always another fight. So a body is worth a little more
    // every second it waits, and each one still on the floor adds to it; past the first third
    // of its life a body outranks starting another fight.
    let aged = 1.0 - left.as_secs_f32() / CORPSE_LIFE.as_secs_f32();
    let waiting = waiting.min(WAITING_COUNTS) as f32;
    LOOT_AT_REST + aged * AGE_IS_WORTH + waiting * EACH_BODY_IS_WORTH
}

/// What looting is worth with a body just dropped and nothing else waiting: below fighting,
/// because the fight is what made the body.
pub(crate) const LOOT_AT_REST: f32 = 45.0;
/// Looting a body opened under blows (`Client::can_open_under_blows`): over the fight in hand
/// (its place, 80), under summoning (90), so it is done between casts.
pub(crate) const LOOT_UNDER_BLOWS: f32 = 85.0;
/// How much a body's whole life is worth, spread across it. Enough that a body past the first
/// third of its life outranks fighting.
pub(crate) const AGE_IS_WORTH: f32 = 90.0;
/// What each body still on the floor adds.
pub(crate) const EACH_BODY_IS_WORTH: f32 = 12.0;
/// Past this many, another body says nothing new.
pub(crate) const WAITING_COUNTS: usize = 6;
/// More than any goal gets from its place in the table: what outranks everything for a moment.
pub(crate) const WORTH_A_LOT: f32 = 1_000.0;
/// Metres: near enough that a fight is happening rather than being gone to.
pub(crate) const IN_REACH_OF_A_FIGHT: f32 = 12.0;
/// A fight worth walking to: under a body at rest, so the floor is cleared before setting off.
pub(crate) const WALK_TO_A_FIGHT: f32 = LOOT_AT_REST - 5.0;
/// A town run's place: over starting any fight (summon 90, fight 80), under salvage and the team.
pub(crate) const TOWN_RUN: f32 = 95.0;
/// A run under way: under explore (20), which defers to it, and over grow (10), as when grow ran it.
pub(crate) const RUN_UNDER_WAY: f32 = 15.0;

impl Client {
    /// What the rows read off the world, kept current every tick before anything decides: each of
    /// these went stale while the one row that kept it stood aside (the tapers ran out on a job).
    pub(crate) fn perceive(&mut self, now: Instant) {
        // What arrived in the pack is tagged, and bags salvage made are noted: the salvage row's
        // alone, so on a job nothing was tagged.
        self.autoplay_tag_arrivals(now);
        self.note_bags_made(now);
        // Underground or not, the errands turned off, the party's mode: the town run's and grow's.
        let cfg = self.autoplay.config.growth.clone();
        self.grow_settle(now, &cfg);
        // What the buy list is short of (`supplies_seen`): the town run's alone.
        self.count_supplies(now);
    }

    /// This tick's facts, gathered once before any row runs and kept for the rows to read
    /// (`Autoplay.facts`). The perception that only some rows kept current is refreshed here.
    pub(crate) fn gather_facts(&mut self, now: Instant) -> Facts {
        let facts = Facts {
            duty: self.duty(now),
            mule_holding: self.is_mule_holding(),
            hand_on_keys: self.hand_on_keys,
            aloft: self.is_aloft(),
            bodies: self.bodies_waiting(now),
            fight: FightFacts {
                joined: self.is_fight_joined(),
                under_attack: self.under_attack(),
                waits_for_corpse: self.waits_for_a_corpse(),
                nearest: self.autoplay.nearest_fight,
            },
            escort_due: self.escort_due(now),
            run: self.run_facts(now),
            mule: MuleFacts {
                wanted: (self.autoplay.muling.loading && self.autoplay.muling.meet.is_some())
                    || self.autoplay.muling.fetch.is_some(),
                under_way: self.journey_row() == Some("mule"),
                fight_in_hand: self.fight_in_hand(),
            },
        };
        self.autoplay.facts = facts.clone();
        facts
    }

    /// The town run's facts (`RunFacts`).
    fn run_facts(&self, now: Instant) -> RunFacts {
        let growth = &self.autoplay.growth;
        // A pursued quest's call on its giver goes with town runs off.
        let for_quest = self.pursuit_call().is_some() || growth.is_quest_run();
        let switched = self.autoplay.config.growth.town_runs || growth.run_by_hand() || for_quest;
        // A squad member let go to its errand calls on its giver and nothing else: no sale or
        // restock on a job (docs/squad-design.md 12.3).
        let on_errand = !for_quest && self.duty(now) == Duty::MemberOnErrand;
        // A mule met first: the two took the journey from each other every few seconds
        // (a_run_stands_aside_for_the_mule).
        RunFacts {
            allowed: switched && !on_errand && !self.is_muling(),
            under_way: growth.town_run_under_way(),
            fight_in_hand: self.fight_in_hand(),
        }
    }

    /// The bodies the looting would go to, each its life left and whether it is opened between
    /// casts: exactly the ones `autoplay_loot` chooses among.
    fn bodies_waiting(&self, now: Instant) -> Vec<(Duration, bool)> {
        use crate::autoplay::CORPSE_LIFE;
        let room = self.room_for_loot();
        let Some(me) = self.my_position() else {
            return Vec::new();
        };
        // Hit lately, nothing is picked up but a body already open: the fight that came first, a
        // pile of bodies or one about to rot. The player's exceptions, each opened between casts
        // over the fight (`Client::can_open_under_blows`): a body close by, and a pursued quest
        // creature's, whose drop is the quest's (8 Diamond Golems, none opened).
        let sought = self.sought_body();
        let hit = self.under_attack() && self.world.open_container.is_none();
        let pressed = hit || self.is_fight_joined();
        // The body in hand, or the one being walked to: this character has it open on the
        // server or is most of the way there, and only the looting closes it.
        let in_hand = self.autoplay.corpse_claim(now).map(|(guid, _)| guid);
        // The player's choice: on the way somewhere, no new body but a pursued one.
        let passing = !self.autoplay.config.loot.on_the_road && self.on_its_way();
        self.world
            .objects
            .values()
            .filter(|o| !passing || in_hand == Some(o.guid) || sought == Some(o.guid))
            // Exactly the bodies the looting would go to: nine characters once stopped fighting
            // for a floor of bodies that were all somebody else's.
            .filter(|o| !hit || self.can_open_under_blows(o, me))
            .filter(|o| in_hand == Some(o.guid) || self.corpse_for_us(o, me, now, room))
            .map(|o| {
                // A corpse we never saw appear is taken as fresh, as the looting assumes too.
                let seen = self.autoplay.corpse_seen.since(&o.guid).unwrap_or(now);
                let left = CORPSE_LIFE.saturating_sub(now.duration_since(seen));
                (left, pressed && self.can_open_under_blows(o, me))
            })
            .collect()
    }
}

#[cfg(test)]
impl Client {
    /// How the decider ranks the goal row `name` from this tick's facts (0 for left out).
    pub(crate) fn rank_of(&mut self, name: &str, now: Instant) -> f32 {
        let facts = self.gather_facts(now);
        let step = crate::steps::named(name).expect("a row of that name");
        rank(step, &facts)
    }

    /// The plan the decider makes from this tick's facts.
    pub(crate) fn plan_now(&mut self, now: Instant) -> Plan {
        let facts = self.gather_facts(now);
        decide(&facts)
    }
}

#[cfg(test)]
mod tests;
