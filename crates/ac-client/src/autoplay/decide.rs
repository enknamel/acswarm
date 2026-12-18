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
    /// What is under way that a row leaves to its owner.
    pub under_way: UnderWay,
    /// Following a leader, who walks for it (`is_led`).
    pub led: bool,
    /// A body held open or being opened (`Autoplay.corpse`).
    pub looting: bool,
    /// Its own gives under way (`Client.giving`).
    pub giving: bool,
    /// Dead.
    pub dead: bool,
    /// An escort with a job: his walks are the job's (`escort_job`).
    pub escort_job: bool,
    /// The pursued quest as the rows weigh it.
    pub pursuit: PursuitFacts,
    /// Where it stands against its ground and its area.
    pub place: PlaceFacts,
    /// What the recovery from a death has it do this tick (`Client::recovery_step`).
    pub recovery: RecoveryNeed,
}

/// What a recovery from a death asks of the plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecoveryNeed {
    /// Nothing of the plan's: none under way, or its own reflex does the step.
    #[default]
    Own,
    /// The buffs back before the walk back: the buffs row, nothing else.
    Buffs,
    /// Its body emptied: the loot row, nothing else.
    Empty,
    /// Walking back with a buff down: the urgent pass goes ahead of the recovery's reflex.
    TravelUnbuffed,
}

/// What is under way, and whose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UnderWay {
    /// A journey (`traveling`).
    pub traveling: bool,
    /// The row whose journey it is (`journey_row`).
    pub journey_row: Option<&'static str>,
    /// A visit's owner (`Visits.current`).
    pub visit: Option<crate::body::going::Owner>,
}

/// The pursued quest's facts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PursuitFacts {
    /// A quest is worked (`is_pursuing`).
    pub pursuing: bool,
    /// It is a hunt, and this landblock is one of its grounds.
    pub hunting_here: bool,
    /// The hunted creature's spawn spots here are known: grow goes round them.
    pub spawn_spots_here: bool,
    /// A line is being worked (`working_pursuit`).
    pub working: bool,
    /// Quests kept, and a stuck one waited on (`kept_waiting`).
    pub kept_waiting: bool,
}

/// Where it stands against its ground and area.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceFacts {
    /// Bound for a ground on another landblock (`growth.bound`).
    pub ground_elsewhere: bool,
    /// Its hunting area is an outline, or another landblock's dungeon: keeping to it takes over.
    pub area_elsewhere: bool,
    /// The leader it follows is inside its hunting area's dungeon: keeping to it goes in after.
    pub leader_in_area: bool,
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
    /// A target held, swung at or cast at, alive or not.
    pub targeted: bool,
    /// A target swung at, alive or not (`attack_target`).
    pub swinging: bool,
    /// A target held that is alive, or unknown to the world (still being fought).
    pub engaged: bool,
    /// Hit, or the creature fought alive within the fight radius (`in_a_fight`).
    pub in_a_fight: bool,
    /// On a road with everything walked past (`walk_past_on_the_way`): nothing is fought, hit or not.
    pub on_road: bool,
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
    /// A journey the growth rules did not plan (a leader's, a script's) holds a new run back; a
    /// walk to a ground, back to the area or to a quest's chest is dropped for it
    /// (a_due_run_leaves_the_walk_to_a_ground_for_town, a_due_run_leaves_a_quests_walk_for_town).
    pub others_journey: bool,
    /// A new run would start now (`Client::run_wanted`): every hold on one (the waits between
    /// runs, a quest under way, the party's mode, no slot for the money) is its.
    pub wanted: bool,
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

/// What the character's intent allows anywhere, whichever row acts: the one place each limit is
/// decided (`Client::limits`), read by the pickers (target, body, step) and the casts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    /// An escort clearing his errand outdoors (section 11): every step he takes for a shot, a
    /// stand or a body stays within `ON_ERRAND` of it, and what he fights within `CLEAR_RADIUS`.
    pub errand: Option<glam::Vec3>,
    /// A counter at hand outside a fight: every cast waits, a journey's buffs too; its name.
    pub no_cast: Option<String>,
    /// What it may pick to fight (`pick_target`).
    pub fight: FightScope,
    /// A follower fights beside its leader: what is past this many metres of where he stands is
    /// not its, bar what hits it.
    pub near_leader: Option<(glam::Vec3, f32)>,
}

/// What a character may pick to fight, by its intent (docs/squad-design.md rule 1, section 11).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FightScope {
    /// Whatever its fight rules allow.
    #[default]
    Any,
    /// Nothing: an escort on a job's road heals instead.
    Nothing,
    /// What attacks it, nothing else: an escort standing idle for his squad.
    Attackers,
    /// An escort at his errand: the creatures it seeks (`source`), what is after the squad, and
    /// what is on him; at a pickup or hand-in (`pickup`), only what is on him or a member there.
    Errand { source: Vec<u32>, pickup: bool },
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
/// The goal rows a squad member may run waiting, following, hovering or hiding past the bounds of
/// the dungeon its escort hunts (section 13); the follow rows do each.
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
    let mut reflexes: Vec<&'static Step> = STEPS
        .iter()
        .filter(|s| s.layer == Layer::Reflex)
        .filter(|s| !facts.mule_holding || super::mule::MULE_REFLEXES.contains(&s.name))
        .collect();
    // A buff gone down on the walk back goes up first: the urgent pass ahead of the recovery,
    // which would otherwise never let it have the tick.
    if facts.recovery == RecoveryNeed::TravelUnbuffed {
        let at = |n: &str| reflexes.iter().position(|s| s.name == n);
        if let (Some(rec), Some(urgent)) = (at("recover"), at("urgent buffs")) {
            let step = reflexes.remove(urgent);
            reflexes.insert(rec, step);
        }
    }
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
    // A recovery from a death holds every goal but the one row its step needs, whatever the duty.
    let only = match facts.recovery {
        RecoveryNeed::Buffs => Some("buffs"),
        RecoveryNeed::Empty => Some("loot"),
        _ => None,
    };
    if let Some(row) = only.and_then(crate::steps::named) {
        return Plan {
            reflexes,
            goals: vec![(row, row.base)],
            held: None,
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
    if !allowed(step.name, f) {
        return 0.0;
    }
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

/// Whether the goal row `name` may act at all now, whatever it would find to do: what another
/// row has under way, and what the intent leaves to someone else.
fn allowed(name: &str, f: &Facts) -> bool {
    use crate::body::going::Owner;
    let u = &f.under_way;
    let others_visit = u
        .visit
        .is_some_and(|o| !matches!(o, Owner::Step(n) if n == name));
    match name {
        // Not on a journey (the hub, a dungeon crossed), another row's visit or a town run: a room
        // takes that row's tick (grows_visit_across_the_facility_hub_is_not_taken_exploring). Nor
        // for a follower: its leader walks the rooms. Nor while a quest step is worked but a hunt
        // here: the stone for the Vortex was carried round the Mines
        // (a_quest_step_elsewhere_is_not_taken_exploring); nor in a hunted creature's dungeon,
        // whose spawn rooms grow goes round
        // (a_pursued_creatures_spawn_rooms_are_gone_round_not_the_dungeon). Nor a dungeon crossed
        // on the way to a ground elsewhere
        // (a_dungeon_crossed_on_the_way_to_a_ground_is_not_explored_in_its_place), nor outside
        // the area: keeping to it takes it back.
        "explore" => {
            let p = &f.pursuit;
            !u.traveling
                && !others_visit
                && !f.run.under_way
                && !f.led
                && !(p.pursuing && !p.hunting_here)
                && !(p.hunting_here && p.spawn_spots_here)
                && !f.place.ground_elsewhere
                && !f.place.area_elsewhere
        }
        // Back to the area, never for a follower outside it (it goes with its leader; into the
        // area's dungeon after one already in it), a run to town or a mule (they leave on purpose:
        // a walk back took the character off its run), a pursued quest (back once done or passed
        // over: a_pursued_quest_leaves_the_area), another row's visit, a fight (fought where it
        // stands) or its own bodies (a body just outside walked him in and out by turns:
        // a_body_outside_the_area_is_looted_first).
        "keep to the area" => {
            let p = &f.pursuit;
            !(f.led && !f.place.leader_in_area)
                && !f.run.under_way
                && !p.working
                && !p.kept_waiting
                && !f.mule.wanted
                && !others_visit
                // On its road blows end no walk (the user: walk past, never cancel a journey;
                // a_walk_back_to_the_area_goes_on_under_blows).
                && (f.fight.on_road
                    || (!f.fight.under_attack && !f.fight.targeted && f.bodies.is_empty()))
        }
        // A run holds the legs, even on a tick it gave a fight. A follower goes with its leader,
        // and an escort on a job walks to no ground of its own.
        "grow" => !f.run.under_way && !f.led && !f.escort_job,
        // A follower's way is its leader's. Its own journey taken up walks on; another waits for
        // no journey and no target (the fight's own walk took it off the road).
        // Between fights, as a use of a giver or a counter while the server reads is dropped: no
        // target alive, nothing hitting, no body open, no visit or run, alive.
        "read scrolls" => {
            !f.fight.engaged
                && !f.fight.under_attack
                && !f.looting
                && u.visit.is_none()
                && !f.run.under_way
                && !f.dead
        }
        // Between fights, as the scroll reader reads it, and no body open.
        "salvage" => !f.fight.in_a_fight && !f.looting,
        // Its own gives go on; a new one waits for no target, no blows and no body open.
        "give" => f.giving || (!f.fight.swinging && !f.fight.under_attack && !f.looting),
        // The creature joins a fight, never starts one.
        "summon" => f.fight.in_a_fight && !f.fight.on_road,
        // On a journey the top-ups wait: every cast roots the character where it stands, and one
        // with a hundred buffs to put back would never leave town. What is about to run out still
        // goes back up on the way (the urgent reflex).
        "buffs" => !u.traveling,
        // A run under way that its duty lets act has the legs; the journey is the run's, not one
        // after the leader (a follower's walk to its own counter was ended each time it closed to
        // the following distance). Under an escort's word it would hold the member nowhere
        // (a_member_with_its_own_town_run_under_way_still_hovers_where_its_escort_sends_it).
        "catch up" | "follow" => !(f.run.under_way && f.duty.allows("town run")),
        "resume the journey" => {
            !f.led
                && (u.journey_row == Some("resume the journey")
                    || (!u.traveling && !f.fight.targeted))
        }
        _ => true,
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
    if f.run.fight_in_hand || f.run.others_journey || !f.run.wanted {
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
        // A follower's way is its leader's and an escort's is his job's: a ground walk set
        // meanwhile, as a town run's end sets one, is let go, and a follower's kept journey too.
        let led = self.is_led();
        if led || self.escort_job().is_some() {
            self.autoplay.growth.drop_ground_walk();
        }
        if led {
            self.autoplay.resume_trip = None;
        }
        // A run under way that its duty lets act has the legs: the way after the leader goes.
        if self.autoplay.growth.town_run_under_way() && self.duty(now).allows("town run") {
            self.autoplay.follow_trip = None;
        }
    }

    /// What its intent allows now, anywhere (`Limits`): asked when needed, so it is never a tick
    /// behind the job or the counter.
    pub(crate) fn limits(&self) -> Limits {
        // The errand an escort clears, a pickup or hand-in outdoors (the user: stick to the note,
        // not fight everything around the area).
        let errand = (self.job_errand())
            .filter(|e| e.is_pickup_outdoors())
            .map(|e| e.at);
        // A cast at a counter has it turn us away; in a fight the casts go on.
        let no_cast = (!self.in_a_fight())
            .then(|| self.counter_at_hand())
            .flatten();
        // An escort on a job fights nothing on the road; standing idle for the squad, what
        // attacks him; at his errand, its creatures and what is after the party.
        let fight = match self.escort_job() {
            None => FightScope::Any,
            Some(_) if self.is_at_source() => FightScope::Errand {
                source: self.job_errand().map(|e| e.hunt).unwrap_or_default(),
                pickup: self.job_errand().is_some_and(|e| e.hunt.is_empty()),
            },
            Some(_) if self.is_escort_standing() => FightScope::Attackers,
            Some(_) => FightScope::Nothing,
        };
        // Not in the academy, whose tasks come before following: the task's creature is the fight.
        let near_leader = (self.followed_leader())
            .filter(|_| !self.autoplay.academy.active)
            .map(|m| (m.world, self.autoplay.config.team.fight_radius.max(1.0)));
        Limits {
            errand,
            no_cast,
            fight,
            near_leader,
        }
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
                targeted: self.attack_target.is_some() || self.autoplay.casting_at().is_some(),
                swinging: self.attack_target.is_some(),
                engaged: [self.autoplay.casting_at(), self.attack_target]
                    .into_iter()
                    .flatten()
                    .any(|g| (self.world.objects.get(&g)).is_none_or(|o| o.alive_or_unknown())),
                in_a_fight: self.in_a_fight(),
                on_road: self.autoplay.config.fight.walk_past_on_the_way
                    && self.on_its_way()
                    && self.escort_job().is_none()
                    && !self.is_clearing_ground(),
            },
            escort_due: self.escort_due(now),
            run: self.run_facts(now),
            mule: MuleFacts {
                wanted: (self.autoplay.muling.loading && self.autoplay.muling.meet.is_some())
                    || self.autoplay.muling.fetch.is_some(),
                under_way: self.journey_row() == Some("mule"),
                fight_in_hand: self.fight_in_hand(),
            },
            under_way: UnderWay {
                traveling: self.traveling(),
                journey_row: self.journey_row(),
                visit: self.visits.current.as_ref().map(|v| v.owner),
            },
            led: self.is_led(),
            escort_job: self.escort_job().is_some(),
            looting: self.autoplay.corpse.is_some(),
            giving: self.giving.is_some(),
            dead: self.is_dead(),
            pursuit: self.pursuit_facts(),
            place: self.place_facts(),
            recovery: self.recovery_need(now),
        };
        self.autoplay.facts = facts.clone();
        facts
    }

    /// What the recovery's step this tick asks of the plan (`RecoveryNeed`).
    fn recovery_need(&mut self, now: Instant) -> RecoveryNeed {
        use crate::recovery::Action;
        if !self.autoplay.config.enabled {
            return RecoveryNeed::Own;
        }
        match self.recovery_step(now).map(|(a, _)| a) {
            Some(Action::Buff) => RecoveryNeed::Buffs,
            Some(Action::Empty(_)) => RecoveryNeed::Empty,
            Some(Action::Travel(_)) if self.buff_down(now).is_some() => {
                RecoveryNeed::TravelUnbuffed
            }
            _ => RecoveryNeed::Own,
        }
    }

    /// The pursued quest's facts (`PursuitFacts`).
    fn pursuit_facts(&self) -> PursuitFacts {
        let here = self.player.as_ref().map_or(0, |p| p.cell >> 16);
        let hunting_here = self.is_pursued_hunt() && self.pursued_place(here).is_some();
        PursuitFacts {
            pursuing: self.is_pursuing(),
            hunting_here,
            spawn_spots_here: hunting_here && self.hunts_spawn_spots(here),
            working: self.working_pursuit().is_some(),
            kept_waiting: self.kept_waiting().is_some(),
        }
    }

    /// Where it stands against its ground and area (`PlaceFacts`).
    fn place_facts(&self) -> PlaceFacts {
        let Some(cell) = self.player.as_ref().map(|p| p.cell) else {
            return PlaceFacts::default();
        };
        let ground_elsewhere =
            (self.autoplay.growth.bound_landblock()).is_some_and(|lb| lb != cell >> 16);
        let area_elsewhere = match self.hunting_area().map(|a| &a.shape) {
            None => false,
            Some(crate::hunt::Shape::Dungeon { landblock, .. }) => {
                cell & 0xFFFF_0000 != landblock & 0xFFFF_0000
            }
            Some(crate::hunt::Shape::Outline { .. }) => true,
        };
        let leader_in_area = match self.hunting_area().map(|a| &a.shape) {
            Some(crate::hunt::Shape::Dungeon { landblock, .. }) => {
                self.followed_leader().is_some_and(|m| {
                    m.cell & 0xFFFF >= 0x100 && m.cell & 0xFFFF_0000 == landblock & 0xFFFF_0000
                })
            }
            _ => false,
        };
        PlaceFacts {
            ground_elsewhere,
            area_elsewhere,
            leader_in_area,
        }
    }

    /// The town run's facts (`RunFacts`).
    fn run_facts(&mut self, now: Instant) -> RunFacts {
        let growth = &self.autoplay.growth;
        // A pursued quest's call on its giver goes with town runs off.
        let for_quest = self.pursuit_call().is_some() || growth.is_quest_run();
        let switched = self.autoplay.config.growth.town_runs || growth.run_by_hand() || for_quest;
        // A squad member let go to its errand calls on its giver and nothing else: no sale or
        // restock on a job (docs/squad-design.md 12.3).
        let on_errand = !for_quest && self.duty(now) == Duty::MemberOnErrand;
        // A mule met first: the two took the journey from each other every few seconds
        // (a_run_stands_aside_for_the_mule).
        let own_walk = growth.bound_landblock().is_some()
            || self.travel_about_the_ground()
            || matches!(self.journey_row(), Some("grow" | "keep to the area"));
        let allowed = switched && !on_errand && !self.is_muling();
        let under_way = growth.town_run_under_way();
        let fight_in_hand = self.fight_in_hand();
        let others_journey = self.traveling() && !own_walk;
        // Asked only when a new run could be planned: its holds are said once (`held_back`).
        let cfg = self.autoplay.config.growth.clone();
        let wanted = allowed
            && !under_way
            && !fight_in_hand
            && !others_journey
            && self.run_wanted(now, &cfg, true) != crate::autoplay::growth::RunWanted::Not;
        RunFacts {
            allowed,
            under_way,
            fight_in_hand,
            others_journey,
            wanted,
        }
    }

    /// The bodies the looting would go to, each its life left and whether it is opened between
    /// casts: exactly the ones `autoplay_loot` chooses among.
    fn bodies_waiting(&self, now: Instant) -> Vec<(Duration, bool)> {
        use crate::autoplay::CORPSE_LIFE;
        let Some(me) = self.my_position() else {
            return Vec::new();
        };
        // Between casts over the fight (`Client::can_open_under_blows`): a body close by, and a
        // pursued quest creature's, whose drop is the quest's (8 Diamond Golems, none opened).
        let hit = self.under_attack() && self.world.open_container.is_none();
        let pressed = hit || self.is_fight_joined();
        (self.corpses_to_open(me, now).into_iter())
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
        self.autoplay.plan = decide(&facts);
        self.autoplay.plan.clone()
    }
}

#[cfg(test)]
mod tests;
