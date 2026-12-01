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
//!   nothing is on fire. Which goals run, and in what order, is the
//!   decider's (`autoplay::decide`, docs/decider.md); this table is
//!   only what each row is and does.
//!
//! [`Housekeeping`] is neither: a handful of things that run every tick
//! and never claim it -- a weapon into an empty hand, a quiver
//! restocked, loose stacks poured together, a rank bought with the
//! experience earned.

use crate::autoplay::decide::TOWN_RUN;
use crate::did::Did;
use crate::Client;
use std::time::Instant;

/// Which sort of step this is, and so what becomes of it later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Runs before anything is chosen, in this order, always.
    Reflex,
    /// What to do with the time, in the order the decider gives (`decide::decide`).
    Goal,
}

/// One thing a character might do.
pub struct Step {
    /// What it is called, in the log and in the panel.
    pub name: &'static str,
    pub layer: Layer,
    /// Its place: what the decider ranks this goal unless a rule of its says otherwise
    /// (`decide::rank`). Written out so that adding or dropping a row moves nothing else.
    pub base: f32,
    /// Why it sits where it does. The reason the order matters, kept
    /// beside the order rather than in a comment above one branch of a
    /// chain.
    pub why: &'static str,
    pub(crate) run: fn(&mut Client, Instant) -> Did,
}

impl std::fmt::Debug for Step {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl Step {
    pub fn run(&self, client: &mut Client, now: Instant) -> Did {
        (self.run)(client, now)
    }
}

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
        run: claimed!(Client::autoplay_survive),
    },
    Step {
        name: "dodge",
        layer: Layer::Reflex,
        base: 180.0,
        why: "a spell already in the air is stepped out of before anything but healing",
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
        run: claimed!(Client::autoplay_leave_trap),
    },
    Step {
        name: "recover",
        layer: Layer::Reflex,
        base: 170.0,
        why: "dead, or on the way back from it: nothing else until the corpse is dealt with",
        run: claimed!(Client::autoplay_recover),
    },
    Step {
        name: "academy",
        layer: Layer::Reflex,
        base: 160.0,
        why: "a new character finishes the tutorial before it is let loose on anything else",
        run: claimed!(Client::autoplay_academy),
    },
    Step {
        name: "unlock",
        layer: Layer::Reflex,
        base: 155.0,
        why: "a quest's key used on its chest is held to until the chest is open: a cast or a step cancels the server's use, and the chest locks again 20 s on with the key gone",
        run: claimed!(Client::autoplay_unlock),
    },
    Step {
        name: "urgent buffs",
        layer: Layer::Reflex,
        base: 150.0,
        why: "a buff about to lapse goes back up before anything else, fight or no fight",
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
        run: claimed!(Client::autoplay_vitals),
    },
    Step {
        name: "loot",
        layer: Layer::Goal,
        base: 130.0,
        why: "a corpse keeps for five minutes and rots; the leader and the shops do not",
        run: claimed!(Client::autoplay_loot),
    },
    Step {
        name: "catch up",
        layer: Layer::Goal,
        base: 120.0,
        why: "a leader that has got well away is caught up with before anything else is considered",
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
        run: claimed!(Client::autoplay_team),
    },
    Step {
        name: "salvage",
        layer: Layer::Goal,
        base: 100.0,
        why: "salvage sits between fights: left alone while anything is being fought",
        run: claimed!(Client::autoplay_salvage),
    },
    Step {
        name: "give",
        layer: Layer::Goal,
        base: 98.0,
        why: "a mule in reach is handed its items between fights, after salvage made the bags",
        run: claimed!(Client::autoplay_give),
    },
    Step {
        name: "read scrolls",
        layer: Layer::Goal,
        base: 97.0,
        why: "a scroll is read between fights, before the next is picked: a read stands the character still a few seconds, and a quiet moment never came in a dungeon (three read in 48 minutes)",
        run: claimed!(Client::autoplay_read_scrolls),
    },
    Step {
        name: "escort",
        layer: Layer::Goal,
        base: 96.0,
        why: "an escort on a job takes its squad where the job is, stands for one more than 20 m behind and fights nothing on the way; above a town run, its own grounds and any fight but one at the job's source",
        run: claimed!(Client::autoplay_escort),
    },
    Step {
        name: "town run",
        layer: Layer::Goal,
        base: TOWN_RUN,
        why: "short of supplies or loaded with loot, a recall to town comes before starting the next fight; a fight in hand and the bodies of ours on the floor come first, and a run under way is carried on below the other goals",
        run: claimed!(Client::autoplay_town_run),
    },
    Step {
        name: "mule",
        layer: Layer::Goal,
        base: TOWN_RUN - 1.0,
        why: "a run to sell, or a pack low on room with kept things, goes to the mule its host logged in first; under way it is carried on as a run is",
        run: claimed!(Client::autoplay_mule),
    },
    Step {
        name: "summon",
        layer: Layer::Goal,
        base: 90.0,
        why: "a summoned creature fights beside the character: called as a fight begins, and again whenever the last one is gone and an essence is ready",
        run: claimed!(Client::autoplay_summon),
    },
    Step {
        name: "fight",
        layer: Layer::Goal,
        base: 80.0,
        why: "what the character is mostly for",
        run: claimed!(Client::autoplay_fight),
    },
    Step {
        name: "keep to the area",
        layer: Layer::Goal,
        base: 70.0,
        why: "a hunting area is where the fights are to be had: outside it, with nothing to fight, go back",
        run: claimed!(Client::autoplay_keep_to_area),
    },
    Step {
        name: "buffs",
        layer: Layer::Goal,
        base: 60.0,
        why: "the buffs that were not urgent, once the fighting is done",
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
        run: claimed!(Client::autoplay_explore),
    },
    Step {
        name: "grow",
        layer: Layer::Goal,
        base: 10.0,
        why: "with nothing else to do: find monsters; a town run is a step of its own and experience is spent as housekeeping, since this is reached only on a tick nothing else wants",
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

/// The step of this name, for a log line or a panel row.
pub fn named(name: &str) -> Option<&'static Step> {
    STEPS.iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests;
