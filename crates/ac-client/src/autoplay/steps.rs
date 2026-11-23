//! Everything a character might do, in the order it is considered.
//!
//! This was a chain of twenty `if this(now) { return }` lines. The
//! order was doing a great deal of work -- it silently settles a
//! hundred questions, such as whether a dying character heals or flees,
//! whether loot is taken before a leader is followed, whether the pack
//! is tidied before anything decides it is full -- and none of that was
//! readable, loggable or testable, because it was control flow.
//!
//! It is a table now. The same order, the same behaviour, but the order
//! is a thing the program has rather than a thing it is: a panel can
//! show it, the log can name the step that claimed a tick, and a test
//! can assert that healing comes before hunting.
//!
//! Two kinds of step, because they are not the same sort of thing (see
//! `docs/agent.md`):
//!
//! - [`Layer::Reflex`] is what must happen before anything is decided.
//!   A spell in the air, health at forty per cent. Fixed order, no
//!   scoring, and the cost is paid by every session on every tick.
//! - [`Layer::Goal`] is what the character does with its time when
//!   nothing is on fire. These are the ones whose fixed order will
//!   become utility scoring, and they are marked so that the change can
//!   be made to exactly them.
//!
//! [`Housekeeping`] is neither: a handful of things that run every tick
//! and never claim it -- a weapon into an empty hand, a quiver
//! restocked, loose stacks poured together, a rank bought with the
//! experience earned.

use crate::did::Did;
use crate::Client;
use std::time::Instant;

/// Which sort of step this is, and so what becomes of it later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Runs before anything is chosen, in this order, always.
    Reflex,
    /// What to do with the time. Ordered by hand today; scored later.
    Goal,
}

/// One thing a character might do.
pub struct Step {
    /// What it is called, in the log and in the panel.
    pub name: &'static str,
    pub layer: Layer,
    /// What this goal is worth when its scorer has no opinion. Written
    /// out so that adding or dropping a row moves nothing else.
    pub base: f32,
    /// Why it sits where it does. The reason the order matters, kept
    /// beside the order rather than in a comment above one branch of a
    /// chain.
    pub why: &'static str,
    /// What this is worth doing at this moment, for a goal. Higher
    /// wins. See [`Step::worth`].
    worth: fn(&Client, Instant) -> f32,
    pub(crate) run: fn(&mut Client, Instant) -> Did,
}

impl Step {
    pub fn run(&self, client: &mut Client, now: Instant) -> Did {
        (self.run)(client, now)
    }

    /// What this goal is worth right now, in a table where the first
    /// entry is worth most.
    ///
    /// Zero means there is nothing to do and the step is not even
    /// called, which is the one place this can be cheaper than the
    /// chain it replaces: asking "is there a corpse" is a good deal
    /// less work than the looting step deciding there is not.
    ///
    /// A goal that does not score gets its place in the table, so
    /// nothing moves until a curve is written on purpose.
    pub fn worth(&self, client: &Client, now: Instant) -> f32 {
        let base = self.base;
        let said = (self.worth)(client, now);
        if said == UNDECIDED {
            base
        } else if said <= 0.0 {
            0.0
        } else {
            said
        }
    }
}

/// What a step's scorer returns when it has no opinion.
const UNDECIDED: f32 = f32::NEG_INFINITY;

/// What an escort's job is worth: its place while the stage moves him or he stands by his squad;
/// nothing at the job's source with a fight to have there (`Client::escort_due`).
fn worth_escorting(client: &Client, now: Instant) -> f32 {
    if client.escort_due(now) {
        UNDECIDED
    } else {
        0.0
    }
}

/// The scorer for a step that has nothing to say about its own worth.
fn by_place(_: &Client, _: Instant) -> f32 {
    UNDECIDED
}

/// What looting is worth: nothing at all when there is no body, its
/// usual place while the body will keep, and more than the next fight
/// once it will not.
///
/// This is the first thing said as a curve that was already being said
/// as an exception. `autoplay_loot` has always broken off a fight for a
/// corpse about to rot and left one alone otherwise, written as a
/// comparison buried in the middle of choosing a corpse. Here it is the
/// reason looting is chosen at all, where it can be read.
/// What fighting is worth: its place in the table when there is
/// something to hit here, less than a body on the floor when there is
/// not.
///
/// A fight you have to walk to is not worth leaving loot behind for.
/// The body is already dead, it is already yours, it rots on a clock,
/// and picking it up costs the few seconds it takes to bend down --
/// while the creature across the room will still be there afterwards
/// and is no further away for the wait. So a target that needs a walk
/// scores under [`LOOT_AT_REST`], and a body at rest outranks it; one
/// already in reach keeps its usual place and outranks the body, so a
/// character does not stop to loot with something swinging at it.
fn worth_fighting(client: &Client, _now: Instant) -> f32 {
    if client.my_position().is_none() {
        return UNDECIDED;
    }
    // Already swinging at something that is still alive: that is a
    // fight in hand whatever the distance, and it is not interrupted.
    //
    // Still *alive* is the whole of it. `attack_target` holds the
    // creature until another is chosen, so the moment after a kill it
    // names a corpse -- and reading that as "in a fight" sent the
    // character off to the next creature every time, past the body it
    // had just made. Which is exactly the complaint: it never loots if
    // there is anything at all nearby.
    // Swung or cast: the fight in sight's own `joined` (a caster's is `casting_at` alone).
    if client.is_fight_joined() {
        return UNDECIDED;
    }
    // Something is hitting the character: that fight has come to it,
    // and it is fought before anything is picked up.
    if client.under_attack() {
        return UNDECIDED;
    }
    // Told to finish what it kills: while one of its own bodies is
    // still unlooted -- or about to appear -- another fight can wait.
    if client.waits_for_a_corpse() {
        return fight_worth(false, true, 0.0);
    }
    // How far off the nearest fight is, measured once this tick by
    // `Client::autoplay_watch_the_ground` before anything is weighed
    // (`Client::nearest_fight`).
    //
    // That measurement asks `would_fight`, which is what the fight step
    // picks through, so the two agree about what a fight in reach is. A
    // few of that fn's predicates are not enough: a creature the server
    // has sent no health for, this character's own summoned creature,
    // another player and one it has given up reaching all stand at its
    // feet, and any of them pins this to nothing (see the tests below).
    let nearest = client.autoplay.nearest_fight.unwrap_or(f32::MAX);
    fight_worth(false, false, nearest)
}

/// The same judgement with the world left out, so it can be argued
/// about on its own.
///
/// Every one of the three arguments has been got wrong in a live run:
/// `engaged` read from a target that had already died, which sent the
/// character past the body it had just made; `owes_a_body` not read at
/// all, so bodies piled up; and `nearest` not read at all, so a fight
/// across the room outranked loot at the character's feet.
fn fight_worth(engaged: bool, owes_a_body: bool, nearest: f32) -> f32 {
    if engaged {
        return UNDECIDED;
    }
    if owes_a_body || nearest > IN_REACH_OF_A_FIGHT {
        WALK_TO_A_FIGHT
    } else {
        UNDECIDED
    }
}

/// What a town run is worth: one under way its place, hit or not; a new one nothing in a fight,
/// just under looting while bodies of ours wait, and its place otherwise; the step says whether
/// one is due (`grow_town_run`).
pub(crate) fn worth_town_run(client: &Client, now: Instant) -> f32 {
    let growth = &client.autoplay.growth;
    // A pursued quest's call on its giver goes with town runs off.
    let for_quest = client.pursuit_call().is_some() || growth.is_quest_run();
    if !client.autoplay.config.growth.town_runs && !growth.run_by_hand() && !for_quest {
        return 0.0;
    }
    // A squad member let go to its errand calls on its giver and nothing else: no sale or
    // restock on a job (docs/squad-design.md 12.3).
    if !for_quest && client.duty(now) == crate::autoplay::Duty::MemberOnErrand {
        return 0.0;
    }
    // One under way is carried on where the grow step carried it, so buffs go up on the walk and
    // a leader is followed (test: a_run_under_way_keeps_its_old_place). Hit on the road, it walks
    // on: the fight passes everything by there, and nothing else moves the legs
    // (a_run_under_way_walks_on_while_hit).
    // A mule met first, a run under way held till it is loaded: the two took the journey from each
    // other every few seconds and the recall never went up (test: a_run_stands_aside_for_the_mule).
    if client.is_muling() {
        return 0.0;
    }
    if growth.town_run_under_way() {
        return RUN_UNDER_WAY;
    }
    // The creature in hand is finished, then the run goes: what else is hitting us is walked past.
    if client.fight_in_hand() {
        return 0.0;
    }
    town_run_worth(worth_looting(client, now))
}

/// Loading a mule: set off once its host says where it stands; under way, carried on as a run is.
pub(crate) fn worth_muling(client: &Client, _now: Instant) -> f32 {
    let m = &client.autoplay.muling;
    if !(m.loading && m.meet.is_some()) && m.fetch.is_none() {
        return 0.0;
    }
    if client.journey_row() == Some("mule") {
        return RUN_UNDER_WAY;
    }
    if client.fight_in_hand() {
        return 0.0;
    }
    TOWN_RUN - 1.0
}

/// The same with the world left out: `loot` is what looting is worth this tick.
fn town_run_worth(loot: f32) -> f32 {
    if loot > 0.0 {
        (loot - 1.0).min(TOWN_RUN)
    } else {
        UNDECIDED
    }
}

pub(crate) fn worth_looting(client: &Client, now: Instant) -> f32 {
    use crate::autoplay::CORPSE_LIFE;
    let room = client.room_for_loot();
    let Some(me) = client.my_position() else {
        return 0.0;
    };
    // Hit lately, nothing is picked up but a body already open: the fight that came first, a pile
    // of bodies or one about to rot (21 Tusker Guards round corpses that never opened, the
    // health going). Catching up with a leader still outranks both. The player's exceptions, each
    // opened between casts over the fight (`Client::can_open_under_blows`): a body close by, and
    // a pursued quest creature's, whose drop is the quest's (8 Diamond Golems, none opened).
    let sought = client.sought_body();
    let hit = client.under_attack() && client.world.open_container.is_none();
    let pressed = hit || client.is_fight_joined();
    // The body in hand, or the one being walked to: whatever the board
    // says about it now, this character has it open on the server or is
    // most of the way there, and only the looting closes it. Scoring it
    // out would stop the looting on a held body and leave it open.
    let in_hand = client.autoplay.corpse_claim(now).map(|(guid, _)| guid);
    // The player's choice: on the way somewhere, no new body but a pursued one.
    let passing = !client.autoplay.config.loot.on_the_road && client.on_its_way();
    let waiting = client
        .world
        .objects
        .values()
        .filter(|o| !passing || in_hand == Some(o.guid) || sought == Some(o.guid))
        // Exactly the bodies the looting would go to (see
        // [`Client::corpse_for_us`]). A body the looting has finished
        // with, set aside, out of reach, or claimed by a teammate is not
        // one it will go to, and counting those ranked looting above the
        // next fight with nothing for it to do: nine characters stopped
        // fighting for a floor of bodies that were all somebody else's.
        .filter(|o| !hit || client.can_open_under_blows(o, me))
        .filter(|o| in_hand == Some(o.guid) || client.corpse_for_us(o, me, now, room))
        .map(|o| {
            // A corpse we never saw appear is taken as fresh, which is
            // what the looting step assumes too.
            let seen = client.autoplay.corpse_seen.since(&o.guid).unwrap_or(now);
            let left = CORPSE_LIFE.saturating_sub(now.duration_since(seen));
            (left, pressed && client.can_open_under_blows(o, me))
        })
        .collect::<Vec<_>>();
    let worth = worth_of_bodies(waiting.iter().map(|w| w.0));
    if waiting.iter().any(|w| w.1) {
        worth.max(LOOT_UNDER_BLOWS)
    } else {
        worth
    }
}

/// What looting is worth with bodies waiting that each have `left` of
/// their lives: nothing with none, and otherwise more the older the
/// oldest is and the more of them there are.
fn worth_of_bodies(left: impl Iterator<Item = std::time::Duration>) -> f32 {
    use crate::autoplay::{CORPSE_LIFE, CORPSE_URGENT};
    let mut best: Option<std::time::Duration> = None;
    let mut waiting = 0usize;
    for l in left {
        best = Some(best.map_or(l, |b| b.min(l)));
        waiting += 1;
    }
    let Some(left) = best else {
        // No body: do not even ask the looting step, which is the one
        // place weighing is cheaper than the chain it replaces.
        return 0.0;
    };
    if left <= CORPSE_URGENT {
        // About to go. Nothing outranks this: there is no second
        // chance at it, and the fight will still be there afterwards.
        return WORTH_A_LOT;
    }
    // Otherwise it grows as the body ages and as bodies pile up.
    //
    // A character that only breaks off for a corpse about to rot never
    // goes back for the older ones: in a busy dungeon there is always
    // another fight, and the pile behind it is never cleared. So a body
    // is worth a little more every second it waits, and each one still
    // on the floor adds to it. Somewhere past the first third of its
    // life a body outranks starting another fight, which is the
    // behaviour worth having and was impossible to say when the order
    // was fixed.
    let aged = 1.0 - left.as_secs_f32() / CORPSE_LIFE.as_secs_f32();
    let waiting = waiting.min(WAITING_COUNTS) as f32;
    LOOT_AT_REST + aged * AGE_IS_WORTH + waiting * EACH_BODY_IS_WORTH
}

/// What looting is worth with a body just dropped and nothing else
/// waiting: below fighting, because the fight is what made the body.
const LOOT_AT_REST: f32 = 45.0;
/// Looting a body opened under blows (`Client::can_open_under_blows`): over the fight in hand
/// (its place, 80), under summoning (90), so it is done between casts.
const LOOT_UNDER_BLOWS: f32 = 85.0;
/// How much a body's whole life is worth, spread across it. Enough that
/// a body past the first third of its life outranks fighting.
const AGE_IS_WORTH: f32 = 90.0;
/// What each body still on the floor adds.
const EACH_BODY_IS_WORTH: f32 = 12.0;
/// Past this many, another body says nothing new.
const WAITING_COUNTS: usize = 6;

/// More than any goal gets from its place in the table. For the few
/// things that genuinely outrank everything else for a moment.
const WORTH_A_LOT: f32 = 1_000.0;
/// Near enough that a fight is happening rather than being gone to.
const IN_REACH_OF_A_FIGHT: f32 = 12.0;
/// What a fight worth walking to scores: under a body at rest, so the
/// floor is cleared before the character sets off.
const WALK_TO_A_FIGHT: f32 = LOOT_AT_REST - 5.0;
/// A town run's place: over starting any fight (summon 90, fight 80), under salvage and the team.
const TOWN_RUN: f32 = 95.0;
/// A run under way: under explore (20), which defers to it, and over grow (10), as when grow ran it.
const RUN_UNDER_WAY: f32 = 15.0;

/// Wrap one of the old `-> bool` steps: true meant it claimed the tick.
///
/// Every step will say more than this in time (see `crate::did`); until
/// it does, "it acted" and "it did not" is exactly what the old chain
/// knew, so nothing is lost or invented in the meantime.
macro_rules! claimed {
    ($f:expr) => {
        |client: &mut Client, now: Instant| {
            if $f(client, now) {
                Did::Acting
            } else {
                Did::Done
            }
        }
    };
}

/// The order. Reading down this table is reading what the character
/// cares about, most pressing first.
pub const STEPS: &[Step] = &[
    Step {
        name: "survive",
        layer: Layer::Reflex,
        base: 190.0,
        why: "healing comes before everything, a spell in the air included: a character that dodges well and dies is no better off",
        worth: by_place,
        run: claimed!(Client::autoplay_survive),
    },
    Step {
        name: "dodge",
        layer: Layer::Reflex,
        base: 180.0,
        why: "a spell already in the air is stepped out of before anything but healing",
        worth: by_place,
        // The step takes the legs only (`dodge_to`): a cast goes on while moving, so the tick is
        // never claimed (a_dodge_leaves_the_tick_to_the_cast).
        run: |client: &mut Client, now: Instant| {
            client.autoplay_dodge(now);
            Did::Done
        },
    },
    Step {
        name: "leave trap",
        layer: Layer::Reflex,
        base: 175.0,
        why: "standing in acid or fire, or on a trap plate, is walked out of before anything else is done",
        worth: by_place,
        run: claimed!(Client::autoplay_leave_trap),
    },
    Step {
        name: "recover",
        layer: Layer::Reflex,
        base: 170.0,
        why: "dead, or on the way back from it: nothing else until the corpse is dealt with",
        worth: by_place,
        run: claimed!(Client::autoplay_recover),
    },
    Step {
        name: "academy",
        layer: Layer::Reflex,
        base: 160.0,
        why: "a new character finishes the tutorial before it is let loose on anything else",
        worth: by_place,
        run: claimed!(Client::autoplay_academy),
    },
    Step {
        name: "unlock",
        layer: Layer::Reflex,
        base: 155.0,
        why: "a quest's key used on its chest is held to until the chest is open: a cast or a step cancels the server's use, and the chest locks again 20 s on with the key gone",
        worth: by_place,
        run: claimed!(Client::autoplay_unlock),
    },
    Step {
        name: "urgent buffs",
        layer: Layer::Reflex,
        base: 150.0,
        why: "a buff about to lapse goes back up before anything else, fight or no fight",
        worth: by_place,
        run: |c, now| {
            if c.autoplay_buff(now, true) {
                Did::Acting
            } else {
                Did::Done
            }
        },
    },
    Step {
        name: "vitals",
        layer: Layer::Reflex,
        base: 140.0,
        why: "mana and stamina are kept up between everything else",
        worth: by_place,
        run: claimed!(Client::autoplay_vitals),
    },
    Step {
        name: "loot",
        layer: Layer::Goal,
        base: 130.0,
        why: "a corpse keeps for five minutes and rots; the leader and the shops do not",
        worth: worth_looting,
        run: claimed!(Client::autoplay_loot),
    },
    Step {
        name: "catch up",
        layer: Layer::Goal,
        base: 120.0,
        why: "a leader that has got well away is caught up with before anything else is considered",
        worth: by_place,
        run: |c, now| {
            if c.autoplay_follow(now, true) {
                Did::Acting
            } else {
                Did::Done
            }
        },
    },
    Step {
        name: "team",
        layer: Layer::Goal,
        base: 110.0,
        why: "debuff the party's target, hand a teammate what it is short of, heal whoever is worst",
        worth: by_place,
        run: claimed!(Client::autoplay_team),
    },
    Step {
        name: "salvage",
        layer: Layer::Goal,
        base: 100.0,
        why: "salvage sits between fights: left alone while anything is being fought",
        worth: by_place,
        run: claimed!(Client::autoplay_salvage),
    },
    Step {
        name: "give",
        layer: Layer::Goal,
        base: 98.0,
        why: "a mule in reach is handed its items between fights, after salvage made the bags",
        worth: by_place,
        run: claimed!(Client::autoplay_give),
    },
    Step {
        name: "read scrolls",
        layer: Layer::Goal,
        base: 97.0,
        why: "a scroll is read between fights, before the next is picked: a read stands the character still a few seconds, and a quiet moment never came in a dungeon (three read in 48 minutes)",
        worth: by_place,
        run: claimed!(Client::autoplay_read_scrolls),
    },
    Step {
        name: "escort",
        layer: Layer::Goal,
        base: 96.0,
        why: "an escort on a job takes its squad where the job is, stands for one more than 20 m behind and fights nothing on the way; above a town run, its own grounds and any fight but one at the job's source",
        worth: worth_escorting,
        run: claimed!(Client::autoplay_escort),
    },
    Step {
        name: "town run",
        layer: Layer::Goal,
        base: TOWN_RUN,
        why: "short of supplies or loaded with loot, a recall to town comes before starting the next fight; a fight in hand and the bodies of ours on the floor come first, and a run under way is carried on below the other goals",
        worth: worth_town_run,
        run: claimed!(Client::autoplay_town_run),
    },
    Step {
        name: "mule",
        layer: Layer::Goal,
        base: TOWN_RUN - 1.0,
        why: "a run to sell, or a pack low on room with kept things, goes to the mule its host logged in first; under way it is carried on as a run is",
        worth: worth_muling,
        run: claimed!(Client::autoplay_mule),
    },
    Step {
        name: "summon",
        layer: Layer::Goal,
        base: 90.0,
        worth: worth_fighting,
        why: "a summoned creature fights beside the character: called as a fight begins, and again whenever the last one is gone and an essence is ready",
        run: claimed!(Client::autoplay_summon),
    },
    Step {
        name: "fight",
        layer: Layer::Goal,
        base: 80.0,
        worth: worth_fighting,
        why: "what the character is mostly for",
        run: claimed!(Client::autoplay_fight),
    },
    Step {
        name: "keep to the area",
        layer: Layer::Goal,
        base: 70.0,
        worth: by_place,
        why: "a hunting area is where the fights are to be had: outside it, with nothing to fight, go back",
        run: claimed!(Client::autoplay_keep_to_area),
    },
    Step {
        name: "buffs",
        layer: Layer::Goal,
        base: 60.0,
        why: "the buffs that were not urgent, once the fighting is done",
        worth: by_place,
        run: |c, now| {
            if c.autoplay_buff(now, false) {
                Did::Acting
            } else {
                Did::Done
            }
        },
    },
    Step {
        name: "follow",
        layer: Layer::Goal,
        base: 50.0,
        why: "a leader near at hand is followed once the fighting is done",
        worth: by_place,
        run: |c, now| {
            if c.autoplay_follow(now, false) {
                Did::Acting
            } else {
                Did::Done
            }
        },
    },
    Step {
        name: "resume the journey",
        layer: Layer::Goal,
        base: 40.0,
        why: "a walk broken off by a fight is picked up again",
        worth: by_place,
        run: |c, _| {
            if c.autoplay_resume_journey() {
                Did::Acting
            } else {
                Did::Done
            }
        },
    },
    Step {
        name: "explore",
        layer: Layer::Goal,
        base: 20.0,
        why: "a dungeon is described a room at a time, so a character that waits at the entrance waits in the one room that is empty; walk it before deciding the ground is dead",
        worth: by_place,
        run: claimed!(Client::autoplay_explore),
    },
    Step {
        name: "grow",
        layer: Layer::Goal,
        base: 10.0,
        why: "with nothing else to do: find monsters; a town run is a step of its own and experience is spent as housekeeping, since this is reached only on a tick nothing else wants",
        worth: by_place,
        run: claimed!(Client::autoplay_grow),
    },
];

/// The things that run every tick and never claim it: they put a
/// weapon in an empty hand, raise a shield, restock a quiver from the
/// pack. None of them is a reason to stop considering anything else.
pub struct Housekeeping {
    pub name: &'static str,
    run: fn(&mut Client, Instant),
}

impl Housekeeping {
    pub fn run(&self, client: &mut Client, now: Instant) {
        (self.run)(client, now)
    }
}

pub const HOUSEKEEPING: &[Housekeeping] = &[
    Housekeeping {
        name: "move the escort's job on",
        // What the squad says moves the job on before any row reads it (`team::escort`).
        run: Client::autoplay_escort_job,
    },
    Housekeeping {
        name: "take up the escort's job",
        // A squad member pursues its escort's quest once sworn, and lets it go when it parks.
        run: Client::autoplay_take_job,
    },
    Housekeeping {
        name: "take up a weapon",
        run: Client::autoplay_pending_wield,
    },
    Housekeeping {
        name: "shield",
        run: Client::autoplay_shield,
    },
    Housekeeping {
        name: "rearm",
        run: Client::autoplay_rearm,
    },
    Housekeeping {
        name: "restock from the pack",
        run: |c, _| c.autoplay_stock(),
    },
    Housekeeping {
        name: "claim the summoned creature's kills",
        run: Client::autoplay_claim_pet_kills,
    },
    Housekeeping {
        name: "keep worn things charged",
        // A stone's use is answered on the spot, fight or none: a worn thing run dry drops its
        // spells mid-fight. Filling a stone from junk waits for a quiet moment.
        run: Client::autoplay_mana_stones,
    },
    Housekeeping {
        name: "reveal aetheria",
        // The Aetheria Mana Stone on each Coalesced Aetheria carried, between fights: one use and a
        // clap, so it waits for no goal's turn.
        run: Client::autoplay_reveal_aetheria,
    },
    Housekeeping {
        name: "refill summoning essences",
        // One use on the spot between fights, as a pour is: as a goal it waited behind every
        // fight and walk, and the empty essence sat in the pack.
        run: Client::autoplay_refill_essences,
    },
    Housekeeping {
        name: "tidy the pack",
        // A pour of one carried stack into another is made on the spot:
        // no walk, no animation, nothing the server calls being busy.
        // So it costs no tick, and as a goal it never got one -- a
        // character that fights, loots and walks all afternoon is never
        // idle, and the pack filled with part stacks while tidying
        // waited its turn.
        run: Client::autoplay_tidy,
    },
    Housekeeping {
        name: "learn spell scrolls",
        // Keeps the learnable spells the loot rules read current, fight or no fight, and judges
        // again a scroll that has nothing left to teach; reading is the `read scrolls` row.
        run: Client::autoplay_learn_scrolls,
    },
    Housekeeping {
        name: "spend experience",
        // A rank is one message the server takes on the spot, fight or
        // no fight. It was the first thing the last goal did, and the
        // last goal is only reached when nothing else wants the tick:
        // exploring always had another room to walk to, and a character
        // given a hundred billion experience spent none of it.
        run: Client::autoplay_spend_xp,
    },
];

/// The reflexes, in their fixed order.
pub fn reflexes() -> impl Iterator<Item = &'static Step> {
    STEPS.iter().filter(|s| s.layer == Layer::Reflex)
}

/// The goals, worth most first.
///
/// Scoring happens once and the order is settled there; a goal that is
/// worth nothing is not scored again and not run at all. The list is
/// small and lives on the stack, because this runs for every session on
/// every tick.
pub fn weigh(client: &Client, now: Instant) -> Weighed {
    let mut order: Vec<(usize, f32)> = Vec::with_capacity(STEPS.len());
    for (place, step) in STEPS.iter().enumerate() {
        if step.layer != Layer::Goal {
            continue;
        }
        let worth = step.worth(client, now);
        if worth > 0.0 {
            order.push((place, worth));
        }
    }
    // Worth most first; ties keep their place in the table, which is
    // what makes a goal with no opinion behave exactly as it did.
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Weighed { order, next: 0 }
}

/// The goals of one tick, in the order they were judged worth doing.
pub struct Weighed {
    order: Vec<(usize, f32)>,
    next: usize,
}

impl Weighed {
    /// Keep only the goals `keep` allows by row name: a character's duty (`Client::weigh_duties`).
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.order.retain(|&(place, _)| keep(STEPS[place].name));
    }

    /// The next goal to try, and what it was worth.
    ///
    /// Takes the client because a goal that has become worthless since
    /// the weighing -- the corpse rotted while the fight was being had
    /// -- should not be run on a stale score.
    pub fn next(&mut self, client: &Client, now: Instant) -> Option<(&'static Step, f32)> {
        while let Some(&(place, worth)) = self.order.get(self.next) {
            self.next += 1;
            let step = &STEPS[place];
            if step.worth(client, now) > 0.0 {
                return Some((step, worth));
            }
        }
        None
    }

    /// Whether the row called `name` was weighed worth doing this tick.
    pub fn has_row(&self, name: &str) -> bool {
        self.order
            .iter()
            .any(|&(place, _)| STEPS[place].name == name)
    }

    /// What was weighed, worth most first, for the log and the panel.
    pub fn ranking(&self) -> Vec<(&'static str, f32)> {
        self.order
            .iter()
            .map(|&(place, worth)| (STEPS[place].name, worth))
            .collect()
    }
}

/// The step of this name, for a log line or a panel row.
pub fn named(name: &str) -> Option<&'static Step> {
    STEPS.iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests;
