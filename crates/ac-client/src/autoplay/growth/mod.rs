//! Keeping a character that plays on its own going for hours: the
//! rules of `crate::autoplay` fight, loot and buff, and these make sure
//! there is always something worth fighting, a pack to put the loot in,
//! and a character that grows with the experience it earns.
//!
//! Three rules. The first runs every tick as housekeeping (see
//! `Client::autoplay_spend_xp`); the other two when nothing more
//! pressing is going on (see [`Client::autoplay_grow`]):
//!
//! 1. **Spend experience.** The unassigned pool is spent the way a
//!    player would: the skills it fights with first (the weapon in hand,
//!    the defences, the magic it casts), the attributes those skills are
//!    built from next, then the rest. Each candidate rank is priced from
//!    the XpTable and weighed by how much it matters, and the best value
//!    is bought -- a rank to a message for what a kill brings in, and for
//!    a large pool as many ranks of it as buying a rank at a time would
//!    have given it, so the pool is spread as far in a few messages. When
//!    the best buy costs more than the pool holds, the pool saves for it
//!    rather than going on a worse buy that fits. One message at a time,
//!    no more often than the server can answer, in the middle of a walk or
//!    a fight -- except a rank that raises a maximum, which waits for the
//!    fight to be over with its share of the pool kept for it.
//! 2. **Go where the monsters are.** When nothing has been worth fighting
//!    for a while, a hunting ground that suits the character's level is
//!    picked from `ac_world::hunting` (the nearest, leaving out the one
//!    just hunted out and any that could not be reached) and travelled
//!    to. Fights on the way are fought; the journey is picked up again
//!    after each.
//! 3. **Run to town.** When the pack is full, or something the character
//!    lives on is short and cannot be made from what it carries
//!    (healing kits, arrows, spell components), it walks to the nearest
//!    vendor, sells the loot it has no use for, buys what it is short of,
//!    and goes back to its hunting ground. A run visits up to a few
//!    vendors of the same town, since no one shop buys everything or
//!    sells everything.
//!
//! What is sold is decided by searches in the inventory's own language,
//! the way loot is chosen (`Growth::sell`), with the things a character
//! cannot do without kept back whatever the searches say: what it
//! wears and wields, money, packs, components, ammunition, tools, the
//! items it keeps stocked, and weapons it could wield. A weapon it
//! cannot wield is loot.

use std::time::Instant;

use ac_agent::recent::Recent;
use glam::Vec2;

use crate::Client;

pub(crate) mod burden;
mod config;
mod hunt;
mod needs;
mod policy;
mod proven;
pub mod pursuit;
mod quest_bonus;
mod raise;
mod road;
mod sale;
mod supplies;
mod town_run;
mod xp;

pub use config::Growth;
use needs::Need;
use raise::Pending;
pub use raise::{batch_raise, choose_raise, Batch, Climb, Offer, Raise};
#[cfg(doc)]
use road::on_the_way;
pub use sale::Salable;
pub(crate) use town_run::calls::{GIVER_REACH, GIVE_BUSY_TRIES};
#[cfg(doc)]
use town_run::counter::on_opening;
#[cfg(doc)]
use town_run::panel::hand_has_let_go;
pub use town_run::panel::TownRunView;
pub use town_run::vendor::Forecast;
pub(crate) use town_run::COUNTER_REACH;
pub use town_run::{Driver, Turn};
use town_run::{Phase, Run, BUSY_ASKS};

/// A distance for a status line, in steps of fifty metres, so the line
/// changes (and is logged) now and then rather than every frame.
fn about(distance: f32) -> String {
    format!("{} m", ((distance / 50.0).ceil() * 50.0) as u32)
}

/// The running state of the growth rules.
#[derive(Default)]
pub struct State {
    /// The highest loot tier of creature this character has killed: what it is known to survive.
    pub(crate) proven_tier: u32,
    /// What the party is doing, as this session last worked it out from
    /// the roster. Every session reaches the same answer, so this is a
    /// cache of a shared decision rather than a vote of its own.
    pub mode: crate::logistics::GroupMode,
    /// When the mode last changed, and why, for the log and the UI.
    pub mode_since: Option<Instant>,
    pub mode_because: String,
    /// This character has given the quartermaster its sale loot and its
    /// order. Cleared whenever the mode changes.
    pub handed_over: bool,
    /// Something was actually bought on the run in progress.
    pub bought_anything: bool,
    /// How many trips the quartermaster has made this time out.
    pub round: u32,
    /// Stacks the server would not join, so the tidying does not ask
    /// for ever. Prismatic Tapers at a hundred and two hundred should
    /// merge and the asking should stop when they do not.
    pub(super) wont_merge: crate::did::Patience<(u32, u32)>,
    /// The shopping, as decided by `ac-vendor`. It holds what a
    /// snapshot cannot show: which phase the trip is in, what has been
    /// handed over and not yet answered for, and what has been refused.
    pub shop: ac_vendor::Run,
    /// The last thing the shopping rules said they were doing, for the
    /// log and the panel.
    pub last_saying: String,
    /// The character is underground. Worked out on the tick (it needs
    /// the block's collision, which is loaded lazily) and read by the
    /// rules that must not plan a walk out of a dungeon.
    pub in_dungeon: bool,
    /// The last run to town ended without buying or selling anything, or short of coin.
    /// Another one straight away would do the same, so it waits.
    pub run_was_futile: bool,
    /// The spendable coin when `run_was_futile` was set: more than this ends the wait.
    pub futile_purse: u32,
    /// The last counter sold nothing for want of a slot for its coin: no other counter can pay.
    pub unpaid: bool,
    /// The last run ended low on room or laden: what is left is the mule's (`is_mule_wanted`).
    pub left_full: bool,
    /// Why the run waiting on the mule goes: loaded, the pack may no longer read full.
    pub(crate) after_mule: Option<String>,
    /// The character has given up, in town. Out of money, with nothing
    /// left to sell and too short of supplies to go on hunting, it
    /// stops where the shops are -- which is where the money and the
    /// goods are, and where whoever is watching can put it right --
    /// rather than walk back to a hunting ground it cannot work.
    pub stopped_in_town: bool,
    /// When it last looked to see whether that had changed. Counting
    /// the pack is not free and it is standing still.
    stopped_looked: Option<Instant>,
    /// Why no run to town was started, as last logged. A run is decided
    /// once a frame and the answer is usually the same one; this keeps
    /// the log to the moments it changes.
    held_back: String,
    /// The frame a run was held back only by a clock: a pursued buy stands for it, no ground.
    run_waits: Option<Instant>,
    /// The tick `grow_settle` last read the world on: the town-run and grow steps share one reading.
    settled_at: Option<Instant>,
    last_raise: Option<Instant>,
    /// The raise last sent, until the server answers it or it is given up
    /// on.
    pending: Option<Pending>,
    /// The pool at which nothing was worth buying, whether the character
    /// was in a fight then, and when that was seen.
    nothing_at: Option<(i64, bool, Instant)>,
    /// Raises the server did not answer in time, and when they were given
    /// up on: refused, or only late.
    sulking: Vec<(Pending, Instant)>,
    /// What the character was last found short of, when, and whether the Quests section counted.
    needs_seen: Option<(Instant, bool, Vec<Need>)>,
    /// How many times the character has walked about the ground it is
    /// on looking for something to fight.
    roams: u32,
    /// The point a roam or patrol walks to (world xy), and what it says meanwhile.
    looking_to: Option<(Vec2, String)>,
    /// Since when there has been nothing here to fight, `None` while
    /// there is (see `Client::autoplay_watch_the_ground`).
    quiet_since: Option<Instant>,
    /// The ground being travelled to.
    bound: Option<(u32, Vec2, String)>,
    /// When the walk to that ground was last planned again after
    /// something else broke it off (see [`on_the_way`]).
    bound_walked_on: Option<Instant>,
    /// The ground the character hunts on, once it has arrived.
    pub hunting_at: Option<u32>,
    /// The pursued creature's spawn rooms in its dungeon gone round this time (cells).
    pub(super) spawns_walked: Vec<u32>,
    /// Grounds not to go to for a while, and since when.
    pub(super) skip: Recent<u32>,
    /// Portal flags whose NPC was lately set off to, by flag: not set off to again for a while.
    pub(crate) unlock_tried: Recent<String>,
    run: Option<Run>,
    /// The hand-in's giver was mid-emote: given again after this, and how many times so far.
    giver_busy: Option<(Instant, u32)>,
    /// The run in progress was asked for from the vendoring panel and
    /// is stepped from there, not by autoplay's tick (see
    /// [`Client::town_run_by_hand`]). Autoplay still counts it as the
    /// character being busy, and does not let it go for town runs being
    /// off: the panel is the one thing that runs the shopping with the
    /// rest of autoplay off. Left held for a while with autoplay
    /// running town runs, it is autoplay's again (see
    /// [`hand_has_let_go`]).
    by_hand: bool,
    /// When the panel last stepped the run.
    hand_stepped: Option<Instant>,
    /// A counter asked to open its window by a run that then ended
    /// before it did, and when. The window is closed if it comes within
    /// the time the run would have waited for it: opened after the run
    /// it was for, it would stand between the tidying and every pour,
    /// and the panel would show a counter open with nobody at it.
    window_unwanted: Option<(u32, Instant)>,
    last_run: Option<Instant>,
    /// Counters not to walk to for a while, keyed by where they stand
    /// rounded to the metre. A counter that could not be reached, or
    /// that came to nothing, is left alone and tried again later; each
    /// further disappointment doubles the wait.
    skip_vendors: crate::did::Patience<(i32, i32)>,
    /// Items no vendor will take. Refusals reach us after the item's
    /// kind and worth have already been checked against the counter,
    /// so what is left is the item saying no for itself -- the Academy
    /// bread, a quest token -- and no other counter will take it
    /// either. Remembered for the whole session, or the character
    /// offers the same loaf in every town.
    /// No run is started before this: a vendor that could not be
    /// reached is not tried again at once.
    next_run: Option<Instant>,
    /// No ground is chosen before this, for the same reason.
    next_hunt: Option<Instant>,
    /// What the character was short of when the run began, for the
    /// stops after the first.
    needs: Vec<Need>,
    /// Quest givers no journey reached, by giver class and cell, and since when.
    pub(crate) givers_refused: Recent<(u32, u32)>,
    /// The journey means (`Client::journey_means`) each giver no journey reached was refused with.
    pub(crate) givers_means: std::collections::BTreeMap<(u32, u32), u64>,
    /// Talks made to quest givers lately: by quest id, giver class, and whether it took the quest
    /// up (the hand-in to the same giver is another talk).
    pub(crate) talked: Recent<(String, u32, bool)>,
    /// The giver used for a talk, by guid, and when: its answer is waited for (`TALK_WAIT`).
    pub(crate) talk_wait: Option<(u32, Instant)>,
    /// Pursued quests passed over, by id: why, and since when (`Client::hold_pursuit`).
    pursuit_held: std::collections::BTreeMap<String, (String, Instant)>,
    /// The working pursued hunt's grounds, best first: landblock and where a journey ends.
    pursuit_grounds: Vec<(u32, ac_world::Place)>,
    /// Each of `pursuit_grounds`' droppers and pace there, in its order.
    pursuit_paces: Vec<pursuit::pace::Ground>,
    /// Gems pursued quests buy, each the only way to its ground (see `pursuit::gem_way`).
    pursuit_gems: Vec<pursuit::GemWanted>,
    /// Seconds on from a gem's exit to a goal, by the plan's inputs hashed, and when planned
    /// (see `pursuit::gem_way`): planned afresh each board, they froze the window 15 s.
    onward_memo: std::collections::HashMap<u64, (Option<f32>, std::time::Instant)>,
    /// Journey seconds to each way's place a pursuit chose, as planned (`pursuit::fastest`).
    pub(crate) journeys: pursuit::Journeys,
    /// Kill seconds by creature class, kept from board to board while their inputs stand
    /// (`pursuit::pace::Kept`): a board's worth at level 121 is over a second of the frame.
    kills_kept: Option<pursuit::pace::Kept>,
    /// The fastest-way choice last logged for each pursued line, by id (`pursuit::Choice`).
    fastest_said: std::collections::BTreeMap<String, pursuit::Choice>,
    /// Why each pursued line, by id, last could not start, as logged: said again on a change.
    unstarted_said: std::collections::BTreeMap<String, String>,
    /// The flag each pursued quest, by id, has first, the only way on (see `pursuit::flag_way`).
    pursuit_flags: std::collections::BTreeMap<String, String>,
    /// The event each pursued quest, by id, starts first: only its portal leads on (see
    /// `pursuit::event_way`).
    pursuit_events: std::collections::BTreeMap<String, String>,
    /// Camp-made portals pursued quests hunt, each the only way on (see `pursuit::portal_way`).
    pursuit_portals: Vec<pursuit::PortalWanted>,
    /// Whether the working pursuit's ground was reached by a journey from the landblock stood in,
    /// as things were: `(landblock, quest, reached)`, planned once per landblock.
    quest_road: Option<(u32, String, bool)>,
    /// The working pursued hunt's creatures, by weenie class: picked before a nearer namesake.
    pub(crate) pursuit_sought: Vec<u32>,
    /// Every creature the working hunt's item drops from that this character can kill: class,
    /// chance a kill and seconds a kill.
    pub(crate) pursuit_droppers: Vec<(u32, f32, f32)>,
    /// The working pursued hunt's items, by weenie class: taken off the floor where its creature fell.
    pub(crate) pursuit_items: Vec<u32>,
    /// Seconds to the item by the plan set off on, journey and ground; none once there.
    pub(crate) plan_secs: Option<f32>,
    /// Droppers met on the road a fight with saves time: fought like the sought ones.
    pub(crate) pursuit_road: Vec<u32>,
    /// Quest item sources a step at was refused, by wanted item and source class, and since when.
    pub(crate) sources_dropped: Recent<(u32, u32)>,
    /// A source's spot with no journey to it, `(source class, cell)`: its other spots are tried.
    pub(crate) places_dropped: Recent<(u32, u32)>,
    /// The pursued fetch's act sent, waiting on its answer.
    pub(crate) fetching: Option<pursuit::Fetching>,
    /// The key class the next unlock uses, and the sends of it so far (`Fetching::tries`).
    pub(crate) unlock_with: u32,
    pub(crate) unlock_tries: u32,
    /// Chests this character unlocked, by weenie class, and when: opened without a key a while.
    pub(crate) chests_unlocked: Recent<u32>,
    /// Server events taken for on, by name, and when started or last seen at work
    /// (`pursuit::events`).
    pub(crate) events_on: Recent<String>,
    /// Kills of ours an event's watcher heard while it was not taken for on, by event.
    pub(crate) event_deaths: std::collections::BTreeMap<String, u32>,
    /// When the drain of a starter we used runs out (`pursuit::drain`): the next waits till then.
    pub(crate) drained_until: Option<Instant>,
    /// The arena deed awaiting its answer (`pursuit::arena`).
    pub(crate) arena_deeding: Option<pursuit::arena::Deeding>,
    /// When this character's ticket was taken: its fellowship's arena access since.
    pub(crate) arena_access: Option<Instant>,
    /// The arena bells this character rang where it stands; none once out of every arena.
    pub(crate) arena_rung: Vec<u32>,
    /// Quests our killing blows stamped on the fellowship we are in, lower case: the client cannot
    /// read a fellowship's quests. Forgotten out of one (`pursuit::fellow_stamp`).
    pub(crate) fellow_earned: Vec<String>,
    /// Pursued grounds left for the next or to unload, and when the character was last in or
    /// beside each (`pursuit::sweep`).
    pub(crate) swept: Recent<u32>,
    /// The pursued ground with no spawn spot known being looked over, and since when.
    pub(crate) looking: Option<(u32, Instant)>,
    /// The pursued ground waited at with its creature absent, and till when before it is weighed again.
    pub(crate) staying: Option<(u32, Instant)>,
    /// The pursued ground left to unload, and the spot out of its reach it is waited out at.
    pub(crate) rotating: Option<(u32, ac_world::Place)>,
    /// Pursued grounds found with their creature absent, and when.
    pub(crate) found_empty: Recent<u32>,
    /// Pursued grounds waited at in vain, and when: camped as if it never came (`pace::Missed`).
    pub(crate) missed_stay: Recent<u32>,
    /// Pursued grounds absent again when come back to, and when: their load counted as none.
    pub(crate) missed_back: Recent<u32>,
    /// The pursued ground camped on: everything on it is fought (`Client::is_clearing_ground`).
    pub(crate) clearing: Option<u32>,
    /// Where and when a pursued hunt's creature fell: its body is stood by till emptied.
    pub(crate) sought_kill: Option<(glam::Vec3, Instant)>,
    /// Where and when each pursued hunt's creature fell lately: their bodies are opened under blows.
    pub(crate) sought_spots: Vec<(glam::Vec3, Instant)>,
    /// A sought kill's drop taken off the floor: guid, class, how many were carried, when sent.
    pub(crate) floor_take: Option<(u32, u32, u32, Instant)>,
    /// Floor drops whose take went unanswered (a pickup limit), by guid: left lying.
    pub(crate) floor_left: Vec<u32>,
    /// The sought creature a journey was set off to (`Client::chase_in_sight`), by guid.
    pub(crate) chased: Option<u32>,
    /// The pursued field stood in, for a stone used in it, and the uses sent (`pursuit::field`).
    pub(crate) using: Option<pursuit::Using>,
}

/// A few names, and how many more there are. A caster short of every
/// component in the book has thirty-one of them, and a line of the log
/// is not the place to read all thirty-one.
fn a_few(names: &[&str]) -> String {
    const MOST: usize = 4;
    if names.is_empty() {
        return "nothing".to_string();
    }
    if names.len() <= MOST {
        return names.join(", ");
    }
    format!(
        "{} and {} more",
        names[..MOST].join(", "),
        names.len() - MOST
    )
}

/// `haystack` contains `needle`, ignoring ASCII case; `needle` is
/// already lowercase.
///
/// Written out rather than lowercasing both sides, which allocates:
/// choosing which shop to walk to compares every need against every
/// ware of a thousand counters.
fn contains_fold(haystack: &str, needle: &str) -> bool {
    let (h, n) = (haystack.as_bytes(), needle.as_bytes());
    if n.is_empty() || n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n).all(|(a, b)| a.eq_ignore_ascii_case(b)))
}

/// Whether an item is loot to sell. `ammo` says whether it goes in the
/// ammunition slot, which the stats do not carry.
///
/// The order matters, and it is: what cannot be sold, then what the
/// player said, then what the loot rules tagged, then the standing
/// searches. Anything the searches do not name is kept -- a character
/// that empties its pack into a vendor loses the suit it was building.
/// Things that never go over a counter, whatever any rule, profile or
/// tag says.
///
/// A rule is a policy and this is not: it is the difference between a
/// character that can be trusted with its own pack and one that has to
/// be watched. Tinkering is spent on an item and cannot be got back;
/// an inscription is somebody's writing; equipped gear is what the
/// character fights and lives in; and an item the server has flagged
/// unsellable will be refused anyway, so offering it is a wasted round
/// trip and, worse, a chance to get stuck on it.
pub use ac_loot::sale::{
    fate, never_sell, never_sell_because, never_sell_carried, offer_to_vendor, Fate,
};

/// The STEPS row that hunts (`steps::STEPS`): the walk to a ground is its errand, whoever set it off.
pub(crate) const GROW_ROW: &str = "grow";

impl State {
    /// Let go of any journey the growth rules were part-way through.
    /// Used when the player takes the character back (see
    /// `Client::stop_moving_by_itself`).
    pub fn let_go(&mut self) {
        self.bound = None;
        self.looking_to = None;
    }

    /// The landblock of the ground being walked to, if the growth rules are on the way to one.
    pub(crate) fn bound_landblock(&self) -> Option<u32> {
        self.bound.as_ref().map(|b| b.0)
    }

    /// Died: the ground hunted is not gone back to, and not chosen again for a while.
    pub(crate) fn leave_deadly_ground(&mut self, now: Instant) {
        if let Some(h) = self.hunting_at.take() {
            self.skip.mark(h, now);
        }
    }

    /// Let go of the walk to a ground: [`State::let_go`] less what would strand a run.
    pub(crate) fn drop_ground_walk(&mut self) {
        self.bound = None;
    }

    /// Whether a run to town is under way, from setting off to the last
    /// counter.
    pub(crate) fn town_run_under_way(&self) -> bool {
        self.run.is_some()
    }

    /// The server turned something away because the character was
    /// busy. Heard while a counter is being asked for its window, that
    /// is the Use being turned away for a cast of our own, and the run
    /// waits for the cast rather than for the counter (see
    /// [`on_opening`]). Past the asks a busy refusal earns, the
    /// refusals are the counter's own and the run is on the ordinary
    /// clock: kept, the refusal had the status promise an ask "once
    /// the cast lands" that was never coming.
    pub(crate) fn counter_said_busy(&mut self, now: Instant) {
        if let Some(Run {
            phase: Phase::Opening {
                busy, asked_over, ..
            },
            ..
        }) = self.run.as_mut()
        {
            if *asked_over < BUSY_ASKS {
                *busy = Some(now);
            }
        }
    }

    /// Whether the run under way is the vendoring panel's to step.
    pub(crate) fn run_by_hand(&self) -> bool {
        self.by_hand && self.run.is_some()
    }

    /// Whether the run under way is a pursued quest's call on its giver.
    pub(crate) fn is_quest_run(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.for_quest)
    }

    /// Whether the growth rules have somewhere to be: a hunting ground to
    /// reach (`bound`) or counters to go round (`run`). That says why the
    /// character would be travelling, and nothing about whether it still
    /// is (see [`Client::on_its_way`]).
    fn has_an_errand(&self) -> bool {
        self.bound.is_some() || self.run.is_some()
    }

    /// Whether the run still walks to its call (counter or giver): the walk up past the journey's
    /// end is the road too (the_walk_up_to_a_counter_past_the_journeys_end_is_still_the_road).
    fn is_walking_to_call(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|r| matches!(r.phase, Phase::Going | Phase::ToGiver { .. }))
    }

    /// Let go of an errand whose setting has been turned off: a run with
    /// town runs off, a walk to a ground with grounds off and no hunting
    /// area. Nothing carries either on once its rule is no longer called,
    /// so left set it said an errand was under way for the rest of the
    /// session -- the character walked past what stood on its own ground
    /// on every patrol, and a run held open kept a follower from its
    /// leader.
    ///
    /// The run let go is handed back: its window, if it had one, is the
    /// client's to close (see [`Client::autoplay_grow`]).
    fn drop_what_is_turned_off(&mut self, town_runs: bool, grounds: bool) -> Option<Run> {
        // A run the panel is driving is not autoplay's to let go: town
        // runs being off is exactly when the panel is the thing running
        // one.
        let mut dropped = None;
        if !town_runs && !self.by_hand && !self.is_quest_run() {
            dropped = self.run.take();
            if dropped.is_some() {
                self.needs.clear();
            }
        }
        if !grounds {
            self.bound = None;
        }
        dropped
    }
}

impl Client {
    /// The growth rules: find monsters (experience is spent as housekeeping and town runs are their
    /// own step). Run when nothing more pressing claimed the tick; true when it did something.
    pub fn autoplay_grow(&mut self, now: Instant) -> bool {
        let cfg = self.autoplay.config.growth.clone();
        if self.world.player_guid.is_none() {
            return false;
        }
        let mode = self.grow_settle(now, &cfg);
        // A run holds the legs even on a tick its step gave to a fight.
        if self.autoplay.growth.run.is_some() {
            return false;
        }
        // A follower goes with its leader, not to a ground of its own (`grow_hunt`): a walk there
        // set meanwhile, as a town run's end sets one, is let go whatever the party's mode.
        // An escort on a job with the squad walks to no ground of its own: a tick the escort row
        // gives the fight row at the source is not one to set off for its own pursuit.
        if self.is_led() || self.escort_job().is_some() {
            self.autoplay.growth.drop_ground_walk();
            return false;
        }
        // A party that has stopped to restock does not wander off to a
        // new hunting ground in the middle of it, and nor does one that
        // has given up and stopped in town.
        //
        // A hunting area the player chose is walked about whether or not
        // the character is left to find grounds of its own: with that
        // off, a character that had cleared the Holtburg field it was
        // given stood in the middle of it for good.
        // Quests kept: a stuck pursuit is waited on here, nothing else taking the legs off.
        if let Some(why) = self.kept_waiting() {
            self.autoplay.growth.drop_ground_walk();
            if self.traveling() {
                self.cancel_travel();
            }
            let secs = pursuit::KEEP_RETRY.as_secs();
            let words = format!("quest kept, {why}; trying again within {secs} s");
            self.autoplay.say(crate::autoplay::Doing::Idle, words);
            return true;
        }
        let roams_an_area = self.autoplay.config.fight.area.is_some();
        (cfg.hunt_grounds || roams_an_area || self.is_pursuing())
            && mode.hunting()
            && !self.autoplay.growth.stopped_in_town
            && self.grow_hunt(now, &cfg)
    }

    /// What the growth rules read off the world once a tick, whichever of their steps runs first:
    /// whether it is underground, the errands whose setting was turned off, and the party's mode,
    /// which it answers.
    pub(super) fn grow_settle(
        &mut self,
        now: Instant,
        cfg: &Growth,
    ) -> crate::logistics::GroupMode {
        if self.autoplay.growth.settled_at == Some(now) {
            return self.autoplay.growth.mode;
        }
        self.autoplay.growth.settled_at = Some(now);
        // Whether we are underground decides what a journey may be made
        // of. Knowing needs the block's collision, which loads lazily,
        // so it is settled here once a tick rather than asked for in
        // the middle of a decision.
        let assets = self.assets.clone();
        self.autoplay.growth.in_dungeon = self
            .player
            .as_mut()
            .map(|pl| pl.is_indoors() && pl.in_dungeon(&assets))
            .unwrap_or(false);
        // An errand whose setting was turned off part-way is carried on by
        // nothing below, so it is let go here.
        let grounds = cfg.hunt_grounds || self.autoplay.config.fight.area.is_some();
        let dropped = self
            .autoplay
            .growth
            .drop_what_is_turned_off(cfg.town_runs, grounds || self.is_pursuing());
        // A run let go at its counter leaves its window behind, and the
        // window is ours: the server keeps none, so nothing closes it
        // but this client, and with town runs off no later run would.
        // Left open it read as a counter at hand for the rest of the
        // session (see [`Client::counter_at_hand`]).
        if let Some(run) = dropped {
            self.window_no_longer_wanted(&run);
            if self.world.open_vendor.is_some() {
                self.close_vendor();
            }
        }
        self.grow_mode(now, cfg)
    }
}

#[cfg(test)]
pub(crate) mod tests;
