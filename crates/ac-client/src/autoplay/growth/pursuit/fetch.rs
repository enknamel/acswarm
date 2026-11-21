//! A pursued item fetched, not hunted: bought on a town run through its buy line in the Quests
//! section (`section`), picked up off the floor, or taken out of a chest, a locked one opened with
//! its key first (UseWithTarget: `Key.cs:54-79`, `Lock.cs:119-193`), then emptied by the loot rules
//! as a corpse is, or made by using a carried item on a placed object (`RecipeManager.cs:43-145`).
//! A refused act drops that source for [`super::PURSUIT_RETRY`]; the next is worked.

use std::time::{Duration, Instant};

use ac_world::quests::{Source, Want, Yield};
use ac_world::Place;

use super::{Ask, PursuitLine, PursuitStep};
use crate::autoplay::hands::weapon::STANCE_CHANGE;
use crate::autoplay::Doing;
use crate::Client;

/// The walk to what is fetched ends this near it (metres, 3D): inside the server's use reach.
const FETCH_STOP: f32 = 1.5;
/// Further than this from it, the walk goes on (metres, 3D): a visit's talking reach.
const FETCH_REACH: f32 = crate::visit::REACH;
/// What is fetched stands this near its spot in the data (metres): a generator scatters a little.
const FOUND_NEAR: f32 = 20.0;
/// An act's answer is waited for this long before it counts as refused (guess).
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(5);
/// Floor drops a take of went unanswered, kept to leave lying (the Stockpile's scatter is nine).
const FLOOR_LEFT: usize = 16;
/// A take, key or item use the server never carried out (movement cancelled its walk:
/// `Player_Use.cs:157-163`, `Player_Inventory.cs:1014-1018`) is sent this many times.
pub(super) const UNLOCK_TRIES: u32 = 3;
/// A chest unlocked stays so this long: ACE resets it ResetInterval s on (weenie 27890: 20).
pub(crate) const UNLOCKED_FOR: Duration = Duration::from_secs(20);
/// ACE's LockAlreadyUnlocked: the chest opens all the same (`Lock.cs:174-176`).
const LOCK_ALREADY_UNLOCKED: u32 = 0x04AF;
/// ACE's YoureTooBusy: the key use turned away for an act of ours (`Player_Use.cs:152-156`).
const YOURE_TOO_BUSY: u32 = 0x001D;

/// How long a fetch's look at its source's spot waits for it: a floor item taken lately is put
/// back by its generator in its respawn (the Sacrificial Dagger's 180 s), else [`ANSWER_WAIT`].
fn look_for(key: (u32, u32)) -> Duration {
    let floor = ac_world::quests::sources_of(&Want::Item(key.0))
        .find(|s| s.kind == Yield::Floor && s.wcid == key.1)
        .and_then(|s| s.respawn);
    floor.map_or(ANSWER_WAIT, |secs| {
        ANSWER_WAIT.max(Duration::from_secs_f32(secs.max(0.0)))
    })
}

/// What the pursued fetch last did and when, for its answer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fetching {
    /// The wanted item and the source's weenie class: what a refusal drops.
    pub(crate) key: (u32, u32),
    /// The object acted on; 0 while it is looked for.
    pub(crate) guid: u32,
    pub(crate) act: Act,
    pub(crate) at: Instant,
    /// The key's or used item's weenie class: a key gone from the pack unlocked (`Lock.cs:69-90`).
    pub(crate) with: u32,
    /// How many times the key or item has been sent.
    pub(crate) tries: u32,
}

impl Fetching {
    /// Whether its act brings an item, still to come: a take, a talk, a key, a use or a chest.
    pub(crate) fn is_bringing(&self) -> bool {
        !matches!(self.act, Act::Look | Act::Peace)
    }
}

/// One act of a fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Standing at the spot, waiting for the thing to be sent.
    Look,
    /// Picking it up.
    Take,
    /// The key used on the chest.
    Unlock,
    /// The chest opened for the loot rules to empty.
    Open,
    /// The NPC used, who hands the item over on a use.
    Talk,
    /// Out of combat for a use, refused in any stance but peace (`RecipeManager.cs:51-57`).
    Peace,
    /// A carried item used on the object, which makes the wanted item.
    Use,
    /// A carried item handed to the NPC, which starts an event (GiveObjectRequest).
    Give,
    /// The object used, which starts an event: its use ends in a UseDone, else is taken as gone
    /// out once [`ANSWER_WAIT`] passes (a Sealed Valve answers only in a broadcast).
    Start,
}

/// How an act was answered.
enum Heard {
    Waiting,
    Done,
    Refused(String),
    /// No answer: sent again.
    Again,
}

/// A fetched source of what is wanted: its step, where it is (none for a combine), or the keys
/// or items had first when one is missing (any one; `each` for a combine).
pub(super) struct Fetched {
    pub(super) source: &'static Source,
    pub(super) step: Option<PursuitStep>,
    pub(super) at: Option<Place>,
    pub(super) first: Vec<(u32, &'static str)>,
    pub(super) each: bool,
}

impl Ask<'_> {
    /// Every fetched source of `wants`: a shop, the floor, a chest open or with its key carried,
    /// an object with its item carried, or one whose key or item is had first (`fastest` ranks
    /// them). What only an event puts out goes in `events`.
    pub(super) fn fetch_ways(
        &self,
        wants: &[Want],
        more: u32,
        events: &mut Vec<&'static str>,
    ) -> Vec<Fetched> {
        let me = self.facts.me;
        let mut out: Vec<Fetched> = Vec::new();
        let keyed =
            |s: &'static Source, at: Option<Place>, first: Vec<(u32, &'static str)>| Fetched {
                source: s,
                step: None,
                at,
                each: at.is_none(),
                first,
            };
        let keys = |s: &'static Source| -> Vec<(u32, &'static str)> {
            s.keys.iter().map(|k| (k.0, k.1.as_str())).collect()
        };
        for want in wants {
            let wcid = match *want {
                Want::Item(w) => w,
                Want::Event(_) => 0,
                _ => continue,
            };
            let carried = |k: &u32| (self.asking.carried)(*k) > 0;
            // A give whose item is carried is the way: another's item is not had first (the
            // Ghost of Dylaeral takes either Sacrificial Dagger; the one held is given).
            let gives_held = self.chains.sources(want).iter().any(|s| {
                s.kind == Yield::Give && !(self.dropped)(s) && s.keys.iter().any(|k| carried(&k.0))
            });
            for s in self.chains.sources(want) {
                // A use asking another level band starts nothing for this character (the Guardian
                // of the High Matriarch starts a level 120's TempleMatriarchFeeder only).
                if s.kind.is_hunted() || (self.dropped)(s) || !s.fits_level(self.facts.level) {
                    continue;
                }
                // An NPC only an event puts out is gone to once the event is on; a give's item
                // is had first, as the event may not last.
                let off = s.event.as_deref().filter(|e| !(self.event_on)(e));
                let has_item = s.kind != Yield::Give || s.keys.iter().any(|k| carried(&k.0));
                if let Some(e) = off.filter(|_| has_item) {
                    if !events.contains(&e) {
                        events.push(e);
                    }
                    continue;
                }
                // A start whose use asks events running: those started first, in order.
                let unmet: Vec<&'static str> = s
                    .needs
                    .iter()
                    .map(String::as_str)
                    .filter(|e| !(self.event_on)(e))
                    .collect();
                if !unmet.is_empty() {
                    for e in unmet {
                        if !events.contains(&e) {
                            events.push(e);
                        }
                    }
                    continue;
                }
                // A watcher's event is had by its events alone (`Client::see_watches`): no act.
                if s.kind == Yield::Watch {
                    continue;
                }
                // A combine is made where the character stands: no place of its own.
                let here = Place {
                    at: me.unwrap_or_default(),
                    cell: 0,
                };
                let combine = (s.kind == Yield::Combine).then_some(here);
                // A spot with no journey to it lately is passed for the next: straight distance
                // between dungeons says nothing (Hizk Ri's Philter, in each band's copy).
                let open = |p: &Place| !(self.place_dropped)(s.wcid, p.cell);
                let Some(at) = s.nearest_open(me, open).or(combine) else {
                    continue;
                };
                // No way into its dungeon is in the game: no journey could ever end there.
                if ac_world::quest_chain::is_sealed(&at) {
                    continue;
                }
                let step = match s.kind {
                    Yield::Vendor => PursuitStep::Buy {
                        wcid,
                        name: ware_name(s, wcid).unwrap_or_else(|| format!("item {wcid}")),
                        vendor: s.name.clone(),
                        more,
                    },
                    Yield::Floor => PursuitStep::PickUp {
                        wcid,
                        name: s.name.clone(),
                        at,
                    },
                    Yield::Npc | Yield::Start => PursuitStep::AskFor { source: s, at },
                    Yield::Give => match s.keys.iter().map(|k| k.0).find(carried) {
                        Some(item) => PursuitStep::GiveTo {
                            source: s,
                            at,
                            item,
                        },
                        None if gives_held => continue,
                        None => {
                            out.push(keyed(s, Some(at), keys(s)));
                            continue;
                        }
                    },
                    Yield::Combine => {
                        // Both carried, the first used on the second; a missing one is had first.
                        let missing: Vec<_> = s
                            .keys
                            .iter()
                            .filter(|k| {
                                // One item used on another of its kind is two of it, never one on
                                // itself (ACE: "cannot be combined with itself").
                                let twice = s.keys.iter().filter(|o| o.0 == k.0).count();
                                (self.asking.carried)(k.0) < twice as u32
                            })
                            .collect();
                        match (missing.is_empty(), s.keys.as_slice()) {
                            (true, [with, on, ..]) => PursuitStep::Combine {
                                source: s,
                                with: with.0,
                                on: on.0,
                            },
                            _ => {
                                let missing = missing.iter().map(|k| (k.0, k.1.as_str()));
                                out.push(keyed(s, None, missing.collect()));
                                continue;
                            }
                        }
                    }
                    Yield::Use => match s.keys.iter().map(|k| k.0).find(carried) {
                        Some(with) => PursuitStep::UseOn {
                            source: s,
                            at,
                            with,
                        },
                        None => {
                            out.push(keyed(s, Some(at), keys(s)));
                            continue;
                        }
                    },
                    _ => {
                        let key = s.keys.iter().map(|k| k.0).find(carried);
                        if key.is_none() && !s.keys.is_empty() && !(self.unlocked)(s) {
                            out.push(keyed(s, Some(at), keys(s)));
                            continue;
                        }
                        PursuitStep::OpenChest { chest: s, at, key }
                    }
                };
                out.push(Fetched {
                    source: s,
                    step: Some(step),
                    at: combine.is_none().then_some(at),
                    first: Vec::new(),
                    each: false,
                });
            }
        }
        out
    }
}

/// The event the source a fetch step works needs, when it has one.
fn step_event(step: &PursuitStep) -> Option<&'static str> {
    match step {
        PursuitStep::GiveTo { source, .. } | PursuitStep::AskFor { source, .. } => {
            source.event.as_deref()
        }
        _ => None,
    }
}

/// The name the shop `s` sells `wcid` under.
pub(super) fn ware_name(s: &Source, wcid: u32) -> Option<String> {
    ware_of(s, wcid).map(|(_, w)| w.name.clone())
}

/// What the shop `s` charges for one `wcid`.
pub(super) fn ware_charge(s: &Source, wcid: u32) -> Option<u32> {
    ware_of(s, wcid).map(|(shop, w)| shop.charges_for(w))
}

/// The shop `s` and its ware `wcid`.
fn ware_of(
    s: &Source,
    wcid: u32,
) -> Option<(
    &'static ac_world::shops::Shop,
    &'static ac_world::shops::Ware,
)> {
    let cell = s.landblocks.first().map_or(0, |l| l.0);
    let shop = ac_world::shops::all()
        .iter()
        .find(|p| p.wcid == s.wcid && p.cell == cell)?;
    Some((shop, shop.sells.iter().find(|w| w.wcid == wcid)?))
}

/// The wanted item and the source a fetch step works.
fn fetch_key(step: &PursuitStep) -> Option<(u32, u32)> {
    match step {
        PursuitStep::PickUp { wcid, .. } => Some((*wcid, *wcid)),
        PursuitStep::GiveTo { source, item, .. } => Some((*item, source.wcid)),
        PursuitStep::OpenChest { chest: s, .. }
        | PursuitStep::UseOn { source: s, .. }
        | PursuitStep::AskFor { source: s, .. }
        | PursuitStep::Combine { source: s, .. } => match s.want {
            Want::Item(w) => Some((w, s.wcid)),
            // An event a use starts: keyed as `is_source_dropped` keys it, by no item.
            Want::Event(_) if s.kind == Yield::Start => Some((0, s.wcid)),
            _ => None,
        },
        _ => None,
    }
}

impl Client {
    /// Whether a step at source `s` was refused within [`Self::pursuit_retry`] of `now`.
    pub(crate) fn is_source_dropped(&self, s: &Source, now: Instant) -> bool {
        // A give is dropped by the item it is handed, as `fetch_key` keys it.
        let w = match s.want {
            Want::Item(w) => w,
            Want::Event(_) => s.keys.first().map_or(0, |k| k.0),
            _ => return false,
        };
        let dropped = &self.autoplay.growth.sources_dropped;
        dropped.within(&(w, s.wcid), now, self.pursuit_retry())
    }

    /// Leave the source `key` (wanted item, source class) out for [`Self::pursuit_retry`], saying `why`;
    /// the board is worked out again at once, so the next source takes its turn.
    pub(crate) fn drop_source(&mut self, key: (u32, u32), why: String, now: Instant) {
        tracing::info!("pursuit: source {} of {} dropped: {why}", key.1, key.0);
        self.autoplay.note(format!("pursuit: {why}"), now);
        let st = &mut self.autoplay.growth;
        st.sources_dropped.mark(key, now);
        st.fetching = None;
        self.quest_board_at = None;
    }

    /// Every source's spot in `goal`'s dungeon, unreached from outside with nothing opening a way,
    /// left out as [`Self::drop_place`] leaves one: the trip planner joins a dungeon's every cell.
    fn drop_dungeon(&mut self, goal: Place, now: Instant) {
        let block = goal.cell >> 16;
        let here = self.player.as_ref().map(|p| p.cell >> 16);
        if !goal.is_indoors() || (here == Some(block) && self.underground()) {
            return;
        }
        let in_it = |p: &&Place| p.is_indoors() && p.cell >> 16 == block;
        let st = &mut self.autoplay.growth;
        for s in ac_world::quests::sources() {
            for p in s.places.iter().filter(in_it) {
                st.places_dropped.mark((s.wcid, p.cell), now);
            }
        }
    }

    /// Leave `source`'s spot `place`, with no journey to it, out for [`Self::pursuit_retry`]: true, the
    /// board worked out again, when another of its spots is left to try.
    fn drop_place(&mut self, source: u32, place: Place, now: Instant) -> bool {
        let retry = self.pursuit_retry();
        let st = &mut self.autoplay.growth;
        st.places_dropped.mark((source, place.cell), now);
        let open = |p: &Place| !st.places_dropped.within(&(source, p.cell), now, retry);
        let mut theirs = ac_world::quests::sources()
            .iter()
            .filter(|s| s.wcid == source);
        if !theirs.any(|s| s.places.iter().any(open)) {
            return false;
        }
        let to = ac_world::quest_chain::place_name(place.cell);
        tracing::info!("pursuit: source {source}: no way to it in {to}; another of its spots");
        st.fetching = None;
        self.quest_board_at = None;
        true
    }

    /// The working pursuit's walk to what it fetches and its act there, from `grow_pursuit`.
    pub(super) fn grow_fetch(&mut self, line: &PursuitLine, now: Instant) -> Option<bool> {
        let key = fetch_key(&line.step)?;
        let (place, source, label) = match &line.step {
            PursuitStep::PickUp { wcid, name, at } => (*at, *wcid, name.clone()),
            PursuitStep::OpenChest { chest: s, at, .. }
            | PursuitStep::UseOn { source: s, at, .. }
            | PursuitStep::AskFor { source: s, at }
            | PursuitStep::GiveTo { source: s, at, .. } => (*at, s.wcid, s.name.clone()),
            PursuitStep::Combine { source: s, .. } => {
                let p = self.player.as_ref()?;
                let here = Place {
                    at: p.world_position(),
                    cell: p.cell,
                };
                (here, s.wcid, s.name.clone())
            }
            _ => return None,
        };
        // What a look waited for has come back: the look is over, and it is taken.
        let looking = self.autoplay.growth.fetching.as_ref();
        if looking.is_some_and(|f| f.key == key && f.act == Act::Look)
            && self.lying_near(source, place).is_some()
        {
            self.autoplay.growth.fetching = None;
        }
        if let Some(f) = self.autoplay.growth.fetching.clone() {
            if f.key != key {
                self.autoplay.growth.fetching = None;
            } else {
                match self.heard(&f, now) {
                    Heard::Waiting => return Some(true),
                    Heard::Again if f.tries < UNLOCK_TRIES => {
                        self.autoplay.growth.fetching = None;
                        self.autoplay.growth.unlock_tries = f.tries;
                    }
                    Heard::Again => {
                        let why = match f.act {
                            Act::Take => format!("{label}: would not come up"),
                            Act::Talk => format!("{label}: gave nothing"),
                            Act::Give => format!("{label}: would not take it"),
                            Act::Use | Act::Start => format!("{label}: no answer to the use"),
                            _ => format!("{label}: no answer to the key"),
                        };
                        self.drop_source(key, why, now);
                        return Some(false);
                    }
                    Heard::Refused(why) => {
                        // An NPC only an event puts out, not there: the event is over.
                        if let (Act::Look, Some(e)) = (f.act, step_event(&line.step)) {
                            self.forget_event(e);
                        }
                        self.drop_source(key, format!("{label}: {why}"), now);
                        return Some(false);
                    }
                    Heard::Done if f.act == Act::Give => {
                        if let PursuitStep::GiveTo { source, .. } = line.step {
                            self.note_given(source, now);
                        }
                        self.autoplay.growth.fetching = None;
                        self.quest_board_at = None;
                        return Some(true);
                    }
                    Heard::Done if f.act == Act::Start => {
                        if let PursuitStep::AskFor { source, .. } = line.step {
                            self.note_given(source, now);
                        }
                        self.autoplay.growth.fetching = None;
                        self.quest_board_at = None;
                        return Some(true);
                    }
                    // Taken or emptied: the board says what is next.
                    Heard::Done if f.act != Act::Unlock => {
                        self.autoplay.growth.fetching = None;
                        self.quest_board_at = None;
                        return Some(true);
                    }
                    Heard::Done => {
                        self.autoplay.growth.chests_unlocked.mark(source, now);
                    }
                }
            }
        }
        // Two carried items: the one used on is the target, and there is nowhere to walk.
        if let PursuitStep::Combine { on, .. } = line.step {
            let target = self
                .world
                .inventory()
                .find(|o| o.weenie_class_id == on && o.wielder.is_none())?
                .guid;
            if self.hands_busy(now) {
                return Some(true);
            }
            let act = self.fetch_act(&line.step, target, 0.0, now)?;
            self.fetch_sent(key, target, act, now);
            let said = format!("for {}: {}", line.title, line.step.words(0));
            self.autoplay.say(Doing::Looting, said);
            return Some(true);
        }
        let me = self.my_position()?;
        let found = self.lying_near(source, place);
        let goal = found.map_or(place, |(_, p)| p);
        if me.distance(goal.at) > FETCH_REACH {
            self.autoplay.growth.fetching = None;
            if self.journey_to(goal, FETCH_STOP) {
                let to = ac_world::quest_chain::place_name(goal.cell);
                let why = format!("for {}: on the way to {label} in {to}", line.title);
                self.autoplay.say(Doing::Traveling, why);
                return Some(true);
            }
            if self.want_way_to((&line.id, &line.title), &label, goal, now) {
                return Some(false);
            }
            self.drop_dungeon(goal, now);
            if self.drop_place(key.1, place, now) {
                return Some(false);
            }
            self.drop_source(key, format!("no way to {label}"), now);
            return Some(false);
        }
        let Some((guid, _)) = found else {
            if self.autoplay.growth.fetching.is_none() {
                self.fetch_sent(key, 0, Act::Look, now);
            }
            self.autoplay
                .say(Doing::Looting, format!("looking for {label}"));
            return Some(true);
        };
        // An event's starter is used stood in its reach, as a journey's NPC step's objects are: the
        // server walks a flying body no further (Xi Ru's Eyes, live).
        let starts =
            matches!(line.step, PursuitStep::AskFor { source, .. } if source.kind == Yield::Start);
        if let Some(crate::Goal::At { place, within }) =
            starts.then(|| self.approach_use(guid)).flatten()
        {
            // In reach, still moving: stopped before the use.
            if me.distance(place.at) <= within {
                return Some(true);
            }
            if self.journey_to(place, within) {
                self.autoplay.say(
                    Doing::Traveling,
                    format!("for {}: up to {label}", line.title),
                );
                return Some(true);
            }
        }
        // The server walks the character to what it takes or uses, and movement of ours ends that
        // walk cancelled (Player_Inventory.cs:1014-1018): the trip here stops a tick first.
        if self.traveling() || self.is_walking() {
            self.interrupt_travel("at the quest's source");
            self.stop_going(None, "at the quest's source");
            return Some(true);
        }
        if self.hands_busy(now) {
            return Some(true);
        }
        if let PursuitStep::AskFor { source, .. } = line.step {
            if let Some(e) = self.unsettled_need(source, now) {
                let why = format!("for {}: waiting for {e} to start", line.title);
                self.autoplay.say(Doing::Looting, why);
                return Some(true);
            }
            if let Some(why) = self.drain_wait(source, now) {
                self.autoplay
                    .say(Doing::Looting, format!("for {}: {why}", line.title));
                return Some(true);
            }
        }
        if !self.has_room_for(line, now) {
            return Some(false);
        }
        let act = self.fetch_act(&line.step, guid, me.distance(goal.at), now)?;
        self.fetch_sent(key, guid, act, now);
        self.autoplay
            .say(Doing::Looting, format!("for {}: {label}", line.title));
        Some(true)
    }

    /// Whether the packs have a slot for what an act at the source brings: one with none would
    /// see the item go nowhere, so the quest is passed over until something has gone.
    fn has_room_for(&mut self, line: &PursuitLine, now: Instant) -> bool {
        let brings = match line.step {
            PursuitStep::AskFor { source, .. } => source.kind != Yield::Start,
            PursuitStep::PickUp { .. } | PursuitStep::OpenChest { .. } => true,
            _ => false,
        };
        if !brings || self.room_anywhere() > 0 {
            return true;
        }
        let why = format!("no room in the pack for {}", line.step.words(0));
        self.hold_pursuit(&line.id, why, now);
        false
    }

    /// Do the next act on `guid`, `away` metres off: pick it up, unlock it, open it, or use on it.
    fn fetch_act(&mut self, step: &PursuitStep, guid: u32, away: f32, now: Instant) -> Option<Act> {
        let unlocked = self
            .autoplay
            .growth
            .fetching
            .as_ref()
            .is_some_and(|f| f.guid == guid && f.act == Act::Unlock);
        match *step {
            PursuitStep::PickUp { .. } => {
                self.take(guid);
                Some(Act::Take)
            }
            PursuitStep::AskFor { source, .. } => {
                self.interact(guid);
                Some(if source.kind == Yield::Start {
                    Act::Start
                } else {
                    Act::Talk
                })
            }
            PursuitStep::GiveTo { item, .. } => {
                let held = self
                    .world
                    .inventory()
                    .find(|o| o.weenie_class_id == item && o.wielder.is_none())?
                    .guid;
                self.autoplay.growth.unlock_with = item;
                self.give(guid, held, Some(1)).then_some(Act::Give)
            }
            PursuitStep::OpenChest { key: Some(k), .. } if !unlocked => {
                let held = self
                    .world
                    .inventory()
                    .find(|o| o.weenie_class_id == k && o.wielder.is_none())?
                    .guid;
                self.autoplay.growth.unlock_with = k;
                self.use_on(held, guid).then_some(Act::Unlock)
            }
            PursuitStep::UseOn { with, .. } | PursuitStep::Combine { with, .. } => {
                if self.combat || self.magic {
                    self.leave_combat();
                    return Some(Act::Peace);
                }
                let held = self
                    .world
                    .inventory()
                    .find(|o| o.weenie_class_id == with && o.wielder.is_none() && o.guid != guid)?
                    .guid;
                self.autoplay.growth.unlock_with = with;
                self.use_on(held, guid).then_some(Act::Use)
            }
            PursuitStep::OpenChest { .. } => {
                // Emptied as a corpse is: the loot rules keep what the quest rule asks for.
                self.remember_journey();
                self.interact(guid);
                let allow = crate::autoplay::loot::walk::loot_wait(away);
                self.autoplay.take_up_corpse(guid, now, allow);
                Some(Act::Open)
            }
            _ => None,
        }
    }

    fn fetch_sent(&mut self, key: (u32, u32), guid: u32, act: Act, at: Instant) {
        // Answered with a UseDone, which frees the slot a cast would wait on (Player_Use.cs).
        if matches!(act, Act::Talk | Act::Unlock | Act::Use) {
            self.autoplay.cast_sent = Some(at);
        }
        let (with, tries) = match (act, &self.autoplay.growth.fetching) {
            (Act::Unlock | Act::Use | Act::Give, _) => {
                let tries = std::mem::take(&mut self.autoplay.growth.unlock_tries) + 1;
                (self.autoplay.growth.unlock_with, tries)
            }
            (Act::Take | Act::Talk, _) => (
                0,
                std::mem::take(&mut self.autoplay.growth.unlock_tries) + 1,
            ),
            (_, Some(f)) => (f.with, f.tries),
            // Kept for the use that follows: `unlock_tries` is taken by it.
            (Act::Peace, None) => (0, self.autoplay.growth.unlock_tries),
            _ => (0, 0),
        };
        self.autoplay.growth.fetching = Some(Fetching {
            key,
            guid,
            act,
            at,
            with,
            tries,
        });
    }

    /// The working fetch's key out on its chest, or item on its object: worked on ahead of every
    /// rule but healing, dodging and dying, until answered (`is_unlocking`). True while it holds.
    pub(crate) fn autoplay_unlock(&mut self, now: Instant) -> bool {
        if !self.is_unlocking() {
            return false;
        }
        let Some(line) = self
            .pursuit
            .iter()
            .find(|l| l.working && !self.is_awaiting_answer(&l.id))
            .cloned()
        else {
            self.autoplay.growth.fetching = None;
            return false;
        };
        self.grow_fetch(&line, now) == Some(true)
    }

    /// Whether the working fetch has used its key on a chest not yet opened, or is using an item
    /// on an object: nothing acts between, as a cast cancels the server's use (`UNLOCKED_FOR`).
    pub(crate) fn is_unlocking(&self) -> bool {
        self.autoplay
            .growth
            .fetching
            .as_ref()
            .is_some_and(|f| matches!(f.act, Act::Unlock | Act::Peace | Act::Use))
    }

    /// How the server answered the act `f`: by its `UseDone` for a key, by what the pack holds
    /// once a take, a use or the loot rules are done.
    fn heard(&self, f: &Fetching, now: Instant) -> Heard {
        let waited = now.duration_since(f.at) >= ANSWER_WAIT;
        let has_item = self.carried_count(f.key.0) > 0;
        match f.act {
            Act::Look if now.duration_since(f.at) >= look_for(f.key) => {
                Heard::Refused("not there".to_string())
            }
            Act::Look => Heard::Waiting,
            Act::Take | Act::Talk if has_item => Heard::Done,
            Act::Take | Act::Talk if waited => Heard::Again,
            Act::Take | Act::Talk => Heard::Waiting,
            // A one-use key is used up by the unlock; a UseDone with no error is also what a
            // cancelled walk to the chest sends (`Player_Use.cs:157-163`), so it is not the answer.
            Act::Unlock if f.with != 0 && self.carried_count(f.with) == 0 => Heard::Done,
            Act::Unlock => match self.use_done.filter(|(_, at)| *at >= f.at) {
                Some((LOCK_ALREADY_UNLOCKED, _)) => Heard::Done,
                Some((err, _)) if err != 0 && err != YOURE_TOO_BUSY => {
                    let said = crate::weenie_errors::text(err).unwrap_or("refused");
                    Heard::Refused(said.to_string())
                }
                _ if waited => Heard::Again,
                _ => Heard::Waiting,
            },
            // The stance changed, the use goes out (`autoplay_craft_ammo` waits as long).
            Act::Peace if now.duration_since(f.at) >= STANCE_CHANGE => Heard::Again,
            Act::Peace => Heard::Waiting,
            // The made item comes before the UseDone (`RecipeManager.cs:135-143`).
            Act::Use if has_item => Heard::Done,
            Act::Use => match self.use_done.filter(|(_, at)| *at >= f.at) {
                Some((err, _)) if err != 0 && err != YOURE_TOO_BUSY => {
                    let said = crate::weenie_errors::text(err).unwrap_or("refused");
                    Heard::Refused(said.to_string())
                }
                _ if waited => Heard::Again,
                _ => Heard::Waiting,
            },
            // The item leaves the pack once the NPC takes it; a refusal hands it back.
            Act::Start => match self.use_done.filter(|(_, at)| *at >= f.at) {
                Some((err, _)) if err != 0 && err != YOURE_TOO_BUSY => {
                    let said = crate::weenie_errors::text(err).unwrap_or("refused");
                    Heard::Refused(said.to_string())
                }
                Some(_) => Heard::Done,
                None if waited => Heard::Done,
                None => Heard::Waiting,
            },
            Act::Give if self.carried_count(f.with) == 0 => Heard::Done,
            Act::Give if waited => Heard::Again,
            Act::Give => Heard::Waiting,
            Act::Open if self.autoplay.is_at_corpse(f.guid) => Heard::Waiting,
            Act::Open if has_item => Heard::Done,
            Act::Open => Heard::Refused("held nothing wanted".to_string()),
        }
    }

    /// The working hunt's item lying where its creature `fell`: a creature with no corpse leaves
    /// its drop, or a generator scattering it, on the floor (`Creature_Death.cs:431-443`).
    pub(in crate::autoplay::growth) fn take_sought_drop(
        &mut self,
        fell: glam::Vec3,
        now: Instant,
    ) -> Option<bool> {
        use crate::autoplay::loot::owed::KILL_SPOT;
        if let Some((guid, wcid, had, sent)) = self.autoplay.growth.floor_take {
            let taken = self.carried_count(wcid) > had;
            let st = &mut self.autoplay.growth;
            if taken {
                st.floor_take = None;
                self.quest_board_at = None;
            } else if now.saturating_duration_since(sent) < ANSWER_WAIT {
                return Some(true);
            } else {
                // Its pickup limit held (`Player_Inventory.cs:1249-1262`): the next is tried.
                st.floor_take = None;
                st.floor_left.push(guid);
                let over = st.floor_left.len().saturating_sub(FLOOR_LEFT);
                st.floor_left.drain(..over);
            }
        }
        let me = self.my_position()?;
        let st = &self.autoplay.growth;
        let lying = self.world.objects.values().filter(|o| {
            st.pursuit_items.contains(&o.weenie_class_id)
                && !st.floor_left.contains(&o.guid)
                && o.container.is_none()
                && o.wielder.is_none()
        });
        let (guid, wcid, goal, name) = lying
            .filter_map(|o| {
                let at = o.world_pos()?;
                let cell = o.position?.cell;
                (at.truncate().distance(fell.truncate()) <= KILL_SPOT).then(|| {
                    (
                        o.guid,
                        o.weenie_class_id,
                        Place { at, cell },
                        o.name.clone(),
                    )
                })
            })
            .min_by(|a, b| a.2.at.distance(me).total_cmp(&b.2.at.distance(me)))?;
        if self.room_anywhere() == 0 {
            return None;
        }
        self.autoplay.growth.drop_ground_walk();
        if me.distance(goal.at) > FETCH_REACH {
            if !self.grow_travel(goal, FETCH_STOP) {
                return None;
            }
            let why = format!("to {name} where the quest creature fell");
            self.autoplay.say(Doing::Traveling, why);
            return Some(true);
        }
        // The server walks the character to it, and movement of ours cancels that walk.
        if self.traveling() || self.is_walking() {
            self.interrupt_travel("at the quest creature's drop");
            self.stop_going(None, "at the quest creature's drop");
            return Some(true);
        }
        if self.hands_busy(now) {
            return Some(true);
        }
        let had = self.carried_count(wcid);
        self.take(guid);
        self.autoplay.growth.floor_take = Some((guid, wcid, had, now));
        let why = format!("picking up {name} where the quest creature fell");
        self.autoplay.say(Doing::Looting, why);
        Some(true)
    }

    /// The nearest object of weenie class `wcid` lying in the world within [`FOUND_NEAR`] of
    /// `place`, and where it stands.
    pub(super) fn lying_near(&self, wcid: u32, place: Place) -> Option<(u32, Place)> {
        let me = self.world.player_guid;
        self.world
            .objects
            .values()
            .filter(|o| o.weenie_class_id == wcid && Some(o.guid) != me)
            .filter(|o| o.container.is_none() && o.wielder.is_none())
            .filter_map(|o| {
                let cell = o.position?.cell;
                Some((
                    o.guid,
                    Place {
                        at: o.world_pos()?,
                        cell,
                    },
                ))
            })
            .filter(|(_, p)| p.at.distance(place.at) <= FOUND_NEAR)
            .min_by(|a, b| {
                let d = |p: &Place| p.at.distance(place.at);
                d(&a.1).total_cmp(&d(&b.1))
            })
    }
}

impl Client {
    /// No journey reaches `goal` (`label` in words): what opens a way there is wanted first, as
    /// for a hunt's ground; false when nothing does.
    pub(crate) fn want_way_to(
        &mut self,
        (id, title): (&str, &str),
        label: &str,
        goal: Place,
        now: Instant,
    ) -> bool {
        // A portal asking a flag (the Sanatorium Chest, beyond the Singularity Caul's island): the
        // flag first; else a gem's exit (the Mistress' Chest on Ithaenc's island); else an event.
        let quests = self.travel.quests_done.clone();
        let place = [(goal.cell >> 16, goal)];
        use super::gem_way::GemWay;
        // Each planned off the frame (`trip_planner`): while one is, wanted, nothing yet.
        let Ok(flag) = self.flag_way(&place, &quests) else {
            return true;
        };
        let gem = match flag {
            Some(_) => GemWay::Nothing,
            None => self.gem_way(&place, &quests),
        };
        let event = match (&flag, &gem) {
            (None, GemWay::Nothing) => self.event_way(&place, &quests, now),
            _ => Ok(None),
        };
        let Ok(event) = event else {
            return true;
        };
        let first = if let Some(flag) = flag {
            self.autoplay.growth.want_flag(id, flag.clone());
            format!("the {flag} flag")
        } else if let GemWay::Found(gem) = gem {
            let name = gem.name.clone();
            self.autoplay.growth.want_gem(id, gem);
            name
        } else if gem == GemWay::Working {
            // Its plans go on next tick: wanted, nothing yet.
            return true;
        } else if let Some(e) = event {
            self.autoplay.growth.want_event(id, e.clone());
            format!("the {e} event")
        } else {
            let wanted = self.want_portal_way((id, title), label, &place, &quests, now);
            return wanted.unwrap_or(true);
        };
        let why = format!("for {title}: {first} first, to reach {label}");
        tracing::info!("pursuit: {id}: {why}");
        self.autoplay.note(why, now);
        self.quest_board_at = None;
        true
    }
}
